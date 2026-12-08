# Implementation Roadmap (`v0.1` → `v1.0`)

Each milestone produces a **testable, runnable deliverable** verified on macOS Apple Silicon (M4 Pro Metal + VideoToolbox, FFmpeg 8.1) with Linux Vulkan CI parity.

---

## Milestone `v0.1` — Headless `wgpu` Core, NV12 Hardware Export & Object-ID Critic *(Completed)*

**Goal:** Prove the end-to-end zero-browser pipeline on a single compiling Cargo workspace—rendering a stylized 3D miniature + crisp `vello` 2D overlay into a hardware-encoded 1080p60 MP4 and returning real `R32Uint` GPU diagnostics.

### Scope
- **Workspace bootstrap:** `director-ir`, `director-layout`, `director-render`, `director-critic`, `director-encode`, `director-cli` pinned to `wgpu = "30"` (`30.0.2`), `vello = "0.12.1"`, `parley = "=0.13.0"` (`parlance = "=0.1.1"`), `taffy = "0.16.1"`, `glam = "0.34.3"`, `parry3d = "0.31.1"`, `schemars = "1.2.3"`, `jsonschema = "0.65.0"`.
- **`director-ir`:** Core `SceneIR` `v1` structs/enums (`CanvasSpec`, `ShotIr`, `MotionCurve`, `TimeAnchor::AtMs`), `schemars 1.2.3` Draft 2020-12 export (`director schema`), and `jsonschema 0.60` pre-flight validator.
- **`director-render`:**
  - `winit`-free headless `wgpu` initialization (Metal/Vulkan/DX12).
  - Basic 3D primitive diorama renderer (ground plane, boxes/cylinders/spheres, directional shadow map with slope bias, soft cel/paper-craft shader, ACES Filmic tone mapping).
  - `vello 0.11` + `parley 0.13` 2D overlay pass composited onto `Rgba8Unorm`.
- **`director-critic`:**
  - `R32Uint` 3D Object-ID + 2D Overlay-ID + `Depth32Float` targets.
  - `semantic_critic.wgsl` compute reduction emitting `< 8 KB` `NodeStats` (`visible_3d_pixels`, `occluded_by_2d_pixels`, `edge_clipped_pixels`, screen bounding boxes, WCAG min/max luminance).
- **`director-encode` & `director-cli`:**
  - WGSL `RGBA -> NV12` compute shader writing tightly packed `array<u32>` into a 3-slot `map_async` ring buffer.
  - Child `ffmpeg` pipe (`hevc_videotoolbox` / `h264_videotoolbox` on macOS, `h264_nvenc` / `libx264` fallback) with explicit BT.709 limited-range color tags.
  - CLI commands: `director schema`, `director validate`, `director diagnose`, `director snapshot`, `director render`.

### Verification Benchmarks (`v0.1`)
- `cargo test --workspace` passes (schema validation, `MotionCurve` seek determinism, `RGBA -> NV12` color accuracy).
- Renders a 5-second `1920x1080 @ 60 fps` (300 frames) hybrid 3D+2D scene on Apple M4 Pro significantly faster than real-time (`> 60 fps` effective export) with zero Chromium/node processes and valid BT.709 color (`ffprobe` verified).
- `director diagnose` reliably detects an intentionally overlapping 2D label (`TEXT_OVER_SUBJECT`) and low-contrast caption (`WCAG_CONTRAST_FAIL`) in `< 5 ms` GPU+CPU time.

---

## Milestone `v0.2` — *Fern / Paper Billions* Diorama Aesthetics, Spatial Solver & Audio-Master Sync

**Goal:** Deliver production-ready hybrid 2.5D/3D diorama + animated 2D data-chart aesthetics and sample-accurate narration/music synchronization.

### Scope
- **`director-layout`:**
  - Full 4-pass 3D diorama solver (`OnFloor`, `OnTopOf`, `AgainstWall`, `NextTo`, `FacingConstraint`) + `parry3d 0.31.1` OBB XZ separation.
  - Analytical auto-framing camera directives (`ShotSize`, `fill_ratio`, `screen_bias`), centripetal Catmull-Rom splines, and `parry3d` `Ball`/`RayCast` wall-clipping & sightline verification.
  - `taffy 0.16.1` + `parley 0.13` 2D archetypes (`paper_card`, `lower_third`, `bar_chart`, `line_chart`, `word_captions`) + `usvg 0.50` vector icon rendering via `vello`.
- **`director-render`:**
  - `gltf 1.4.1` GLB prop loading with paper-cel material overrides.
  - View-space SSAO + bilateral blur, Sobel depth+normal outlines, tilt-shift bokeh DoF, and multi-sample sub-frame temporal motion blur.
  - 2.5D parallax image/cutout cards (`PNG`/`JPEG` + alpha drop shadows) and decoded video plate textures.
- **`director-audio`:**
  - Pure-Rust `48 kHz` stereo `f32` deterministic mixer (`symphonia 0.6.1`, `rubato 5.0.1`, `hound 3.5.1`).
  - `WordToken` adapters for ElevenLabs Scribe (`scribe_v2`/`v3`), OpenAI Whisper / `faster-whisper`, and `whisper.cpp`.
  - Transcript-driven voiceover ducking, beat-triggered SFX presets, `-1.0 dBFS` limiter, and single-pass AAC muxing.
- **`director-critic`:** Temporal pacing linter (`STATIC_HOLD_TOO_LONG`, `CUT_TOO_FAST`, `READING_TIME_DEFICIT`).

### Verification Benchmarks (`v0.2`)
- Full 60-second multi-shot *Fern / Paper Billions*-style explainer renders cleanly with word-synced captions, voiceover ducking, animated bar chart, and zero spatial/sightline violations.

---

## Milestone `v0.3` — Transactional MCP (`rmcp`), `SKILL.md`, Auto-Reframe & `blake3` Caching

**Goal:** Make `director-rs` effortless for AI coding agents (Claude Code, Antigravity, Cursor, Codex) and fast to iterate on 5–15 minute YouTube videos.

### Scope
- **`director-mcp` (`rmcp 3.12.1`):**
  - Dual `stdio` + Axum `StreamableHttpService` (`/mcp`).
  - Compact CoW transactional toolset (`tx`, `solve`, `inspect`, `render`) + `director://schema/scene-ir.json` resource + `io.modelcontextprotocol/skills` support.
- **Agent Skill (`skills/director-rs/SKILL.md`):** Progressive-disclosure directing guide + `scene-ir-patterns.md` + `critic-remediation.md`.
- **Auto-Reframe Solver:** Optional `auto_fix` mode in `director-layout` that automatically nudges `screen_bias` or pulls camera orbit angles when `TEXT_OVER_SUBJECT` or `CAMERA_SIGHTLINE_BLOCKED` occurs.
- **`blake3 1.8.3` Chunk Cache & Parallel Render:**
  - Canonical `SceneIR` subtree + asset hashing with atomic `.tmp` + `rename`.
  - 2–4 parallel video-only (`-an`) closed-GOP chunk workers + lossless `-f concat -c:v copy` + single-pass `master.wav` AAC mux.

### Verification Benchmarks (`v0.3`)
- Editing a 10-second shot inside a 10-minute timeline hits >90% chunk cache reuse and re-exports in seconds without AAC boundary clicks.
- An AI agent driven solely via `director-mcp` + `SKILL.md` builds and self-repairs a 3-shot scene to `0` critic errors within 2 diagnostic iterations.

---

## Milestone `v0.4` — Procedural SDF Shaders, Style Packs & Zero-Copy Encode

**Goal:** Unlock infinite procedural 3D shapes without mesh artifacts, reusable community style packs, and 4K60 zero-copy hardware acceleration.

### Scope
- **Procedural SDF Raymarching Pass:** Smooth booleans (`smooth_union`, `bevel`, `carve`), architectural blocks, terrain/maps, and organic props composited with depth-buffer parity into the diorama G-buffer.
- **Pluggable Style Packs:** Bundled themes (`paper_diorama_v1`, `retro_comic_v1`, `dark_tech_data_v1`, `blueprint_iso_v1`) plus Shot Recipe presets.
- **Zero-Copy Hardware Encode (Path C):**
  - macOS: `IOSurface` + `CVPixelBufferPool` + `VTCompressionSession` (`objc2-video-toolbox` / `objc2-io-surface` / `objc2-core-video` + `wgpu::hal::api::Metal` fences).
  - Linux: `VK_KHR_video_encode_queue` + DMA-BUF evaluation for cloud GPU nodes.

---

## Milestone `v1.0` — Ecosystem Stability, 3DGS Pass & Thin Previewer

- **3D Gaussian Splatting (3DGS)** pass for mixing AI-generated/scanned real-world 3D environments with stylized props and 2D motion graphics.
- **Optional Thin Live Previewer (`winit` / `director preview`)** consuming the exact same immutable `SceneIR` evaluator for human fine-tuning alongside agent edits.
- **Cross-Platform CI & Release Binaries** (macOS arm64, Linux x86_64/arm64 Vulkan + Lavapipe software fallback, Windows DX12) and published crates.
