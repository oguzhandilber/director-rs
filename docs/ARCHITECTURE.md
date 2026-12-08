# System Architecture

`director-rs` is designed around one invariant: **every rendered frame is a pure, deterministic function of an immutable `SceneIR` and timestamp `t`**:

```text
Frame = render(SceneIR, t)
```

There is no mutable simulation state, no `requestAnimationFrame` clock drift, no browser DOM, and no manual pixel coordinates required from the AI agent.

---

## 1. Cargo Workspace Layout

```text
director-rs/
├── Cargo.toml                  # Workspace resolver = "2", edition = "2024", shared pins (wgpu 30, glam 0.34)
└── crates/
    ├── director-ir/            # SceneIR structs/enums, schemars Draft 2020-12 schema, jsonschema validation, WordToken IR
    ├── director-layout/        # 2D Taffy + Parley layout solver; 3D glam + parry3d diorama & camera spline solver
    ├── director-render/        # Headless wgpu (v30) Context, 3D Diorama PBR/NPR + SDF passes, Vello 2D pass, post-FX
    ├── director-critic/        # R32Uint/Depth32Float/WCAG WGSL compute reduction & temporal pacing linter
    ├── director-audio/         # Deterministic 48 kHz stereo f32 mixer (symphonia + rubato + ducking + hound WAV)
    ├── director-encode/        # WGSL RGBA->NV12 compute pass, 3-slot MAP_READ ring, FFmpeg pipe, blake3 chunk cache
    ├── director-cli/           # `director` CLI binary (`schema`, `solve`, `diagnose`, `snapshot`, `render`)
    └── director-mcp/           # `rmcp 3.12` MCP server (stdio + Streamable HTTP) with CoW `tx` + embedded SKILL.md
```

---

## 2. Unified `wgpu` Render Graph

All 3D diorama geometry, 2.5D parallax/video planes, post-processing, 2D motion graphics (`vello` + `parley`), GPU semantic diagnostics, and `NV12` encoding execute on a **single shared `wgpu::Device` (`v30`) and `wgpu::Queue`**:

```mermaid
flowchart TD
    IR["SceneIR JSON + WordToken Master"] --> Solve["director-layout: Taffy 2D + parry3d 3D + Camera Spline"]
    Solve --> Eval["Pure Frame Evaluator f(SceneIR, t)"]

    subgraph GPU["Single wgpu (v30) Headless Pipeline"]
        Shadow["1. Shadow Map Pass (Depth32Float, slope bias)"]
        GBuf["2. Diorama 3D HDR + Normals + 3D ObjectID (R32Uint)"]
        SSAO["3. View-Space SSAO + Bilateral Blur (R8Unorm)"]
        Shade["4. Cel / Paper-Craft Composite + Sub-Frame Motion Blur Accum"]
        Post["5. Tilt-Shift CoC DoF -> Sobel Outlines -> ACES Filmic -> Rgba8Unorm"]
        Vello2D["6. Vello (0.11) + Parley 2D Motion Graphics + 2D OverlayID (R32Uint)"]
        Critic["7. Critic Compute Shader (WGSL atomic reduction -> < 8 KB JSON)"]
        NV12["8. Compute Pass: Rgba8Unorm -> Packed NV12 Linear Storage Buffer"]

        Shadow --> GBuf --> SSAO --> Shade --> Post --> Vello2D
        Vello2D --> Critic
        Vello2D --> NV12
    end

    Eval --> Shadow
    NV12 -->|"3-slot map_async ring (186.6 MB/s @ 1080p60)"| FFmpeg["FFmpeg VideoToolbox / NVENC / VAAPI -> video_only.mp4"]
    Audio["director-audio: 48 kHz f32 Mixer -> master.wav"] --> Mux["Single-Pass FFmpeg Mux (-c:v copy -c:a aac +faststart)"]
    FFmpeg --> Mux --> Out["final_output.mp4"]
```

### Why This Ordering Matters (*Fern / Paper Billions* Look)
1. **3D Depth Before 2D Clarity:** Tilt-shift bokeh DoF, Sobel depth+normal charcoal outlines, and ACES Filmic tone mapping run *before* `vello` renders 2D typography and chart cards. As a result, miniature 3D scenes get warm cinematic depth while UI labels stay razor-sharp and color-accurate.
2. **Temporal Sub-Frame Motion Blur:** When a shot uses fast camera sweeps (`whip_pan`), passes 1–4 evaluate deterministically at $N$ sub-frame timestamps $t_i$ and accumulate in `Rgba16Float`—eliminating screen-space velocity-buffer ghosting.
3. **Zero 256-Byte Alignment Overhead on Encode:** Converting `Rgba8Unorm` to packed `NV12` inside a linear `wgpu::Buffer` (`array<u32>`) via WGSL compute bypasses `wgpu::COPY_BYTES_PER_ROW_ALIGNMENT` padding on 1920-wide Y planes and reduces 1080p60 readback bandwidth by **62.5%** (`497.66 MB/s -> 186.62 MB/s`).

---

## 3. Spatial Constraint Solvers (`director-layout`)

### 3.1 2D Motion-Graphics Layout (`taffy 0.16.1` + `parley 0.13.0`)
- All lower-thirds, paper-cutout cards, callout badges, and animated chart grids resolve through a `TaffyTree<NodeContext>` constrained inside `SafeZonePreset` margins (`StandardBroadcast` 5% or `ShortsHud`).
- Intrinsic text wrapping uses `compute_layout_with_measure` backed by `parley::LayoutContext` so copy never truncates or overflows.
- **Rest-Pose vs. Motion Separation:** Taffy computes stable bounding boxes once per shot/state; `MotionCurve` (`Spring` / `Ease`) applies seek-safe transforms (`translate`, `scale`, `clip_rect`) post-layout so text never jitters or re-wraps mid-animation.

### 3.2 3D Diorama & Camera Solver (`glam 0.34` + `parry3d 0.31.1`)
1. **Relational DAG Topological Sort:** Validates `OnFloor`, `OnTopOf`, `AgainstWall`, `NextTo`, and `LookAtNode` relations and rejects cycles before GPU allocation.
2. **Exact Surface Snapping (Y-Pass):** Places objects flush on floor/table top surfaces via local AABBs.
3. **XZ Penetration Separation:** Runs up to 16 Gauss-Seidel passes using `parry3d::query::contact` on rotated `Cuboid` OBBs, pushing movable props out of collisions in XZ while keeping Y grounded.
4. **Analytical Auto-Framing & Collision-Free Camera Spline:** Computes camera distance from target union bounding sphere `(C, R)`, viewport aspect, and `fill_ratio`, applies `screen_bias` (rule-of-thirds room for 2D cards), interpolates via centripetal Catmull-Rom splines, and sweeps a `Ball(0.25)` + `RayCast` via `parry3d` to catch wall clipping or sightline occlusion.

---

## 4. Engine-Native GPU Semantic Critic (`director-critic`)

During `director diagnose` (or MCP `inspect`/`diagnose_scene`), key timestamps (`EnterEnd`, beat cuts, midpoints) render lightweight diagnostic buffers:
- **`id_3d_tex` (`R32Uint`)**: dense `node_id` (`1..N`)
- **`id_2d_tex` (`R32Uint`)**: packed `(role_tag << 24) | node_id` (distinguishing `Card` vs. `TextGlyph`)
- **`depth_3d_tex` (`Depth32Float`)** + **`beauty_underlay_tex`** (pre-text composite for exact WCAG luminance sampling)

A single **WGSL compute reduction** (`semantic_critic.wgsl`) reads those textures via `textureLoad` and accumulates `visible_3d_pixels`, `occluded_by_2d_pixels`, `edge_clipped_pixels`, screen bounding boxes, and `bg_min_lum_fp`/`bg_max_lum_fp` into a `< 8 KB` storage buffer. No multi-megabyte ID textures are read back to CPU.

Combined with temporal timeline checks (`STATIC_HOLD_TOO_LONG > 4.5s`, `READING_TIME_DEFICIT > 20 chars/sec`), the critic emits structured JSON diagnostics with concrete remediation suggestions in **< 2 ms per evaluated frame**.

---

## 5. Audio-Master Pipeline & `blake3` Chunk Caching

### 5.1 Pure-Rust Offline Mixer (`director-audio`)
- Decodes audio stems with `symphonia 0.6.1`, resamples deterministically with `rubato 5.0.1` (`SincFixedIn`) to **`48 kHz` Stereo planar `f32`**, and writes `master.wav` via `hound 3.5.1`.
- Addresses all cues with integer sample indices (`floor(t_sec * 48000 + 0.5)`), applying transcript-driven voiceover ducking (merged `WordToken` speech regions + lookahead ramps), beat-triggered SFX, and a `-1.0 dBFS` peak limiter.

### 5.2 Content-Addressed Caching & Concat (`director-encode`)
- Each shot/chunk is hashed with **`blake3 1.8.3`** over canonicalized `SceneIR` subtrees (`BTreeMap` ordering, normalized `-0.0`, asset content hashes, and shader/profile salt) and committed atomically via `.tmp` + `rename`.
- Long timelines render as **video-only (`-an`) chunks** with closed GOPs starting on frame 0 (`-video_track_timescale 60000`, `-avoid_negative_ts make_zero`), join via `ffmpeg -f concat -c:v copy`, and mux `master.wav` in one `-c:a aac -movflags +faststart` pass—completely eliminating AAC priming boundary clicks.

---

## 6. Agent Interface (`director-mcp` + `SKILL.md`)

Inspired by `forma`/`sculta`'s ultra-compact Copy-on-Write MCP pattern and `HyperFrames`' pre-render QA gates, `director-mcp` uses **`rmcp 3.12.1`** (`stdio` + Axum `StreamableHttpService`) exposing a lean transactional workflow:
1. `tx` — Copy-on-Write workspace snapshots, undo, and rollback across edits.
2. `solve` / `eval` — Schema validation (`jsonschema 0.60`) + 2D/3D spatial solving (`taffy` + `parry3d`).
3. `inspect` / `diagnose` — GPU `R32Uint` + WCAG + pacing report + optional sub-second keyframe `snapshot`.
4. `render` / `export` — Chunk-cached GPU → NV12 → MP4 export.

An embedded **`SKILL.md`** (compatible with `agentskills.io` and `io.modelcontextprotocol/skills`) teaches agents the closed-loop rule: **never call `render` until `solve` and `diagnose` report `errors == 0`.**
