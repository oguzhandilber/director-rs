# Technical Research & Ecosystem Analysis (December 2026)

This document synthesizes deep research across the late-2026 Rust GPU/2D/3D crate ecosystem, video encoding and audio pipelines, AI Scene IR + GPU diagnostic techniques, and 8 competing programmatic video/3D engines.

---

## 1. Verified Rust Crate Matrix & Version Alignment

A critical finding from crate verification is version coupling around **`wgpu`** and **`glam`**:
1. **`wgpu` vs. `vello` alignment:** As of December 2026, crates.io `wgpu` is at **`31.0.1`**, whereas Linebender's GPU 2D crates (`vello 0.12.1` and `vello_gpu 0.5.0`) pin **`wgpu ^30.0.0`**. Because Rust treats `wgpu 30` and `wgpu 31` as distinct incompatible types, `director-rs` standardizes on **`wgpu = "30"`** (`30.0.2`) so 3D diorama passes, GPU semantic critic passes, compute `RGBA -> NV12`, and `vello` 2D overlays share one `Device`, `Queue`, and texture graph with zero CPU roundtrips. *(For Rust 1.92 compatibility, `parley` is pinned to `=0.13.0` with `parlance =0.1.1`, as `parley 0.14.0` / `parlance 0.1.2` bumped MSRV to Rust 1.96.)*
2. **`glam` alignment:** `parry3d 0.31.1` migrated from `nalgebra` to `glam` (via `glamx ^0.3`, currently targeting `glam 0.34.x`), while latest `glam` is `0.35.0`. `director-rs` pins **`glam = "0.34"`** (`0.34.3`) so scene math, camera splines, and `parry3d` collision queries share identical `Vec3`/`Quat`/`Mat4` types.

| Subsystem | Crate | Verified Version (Late 2026) | Role in `director-rs` | Alignment / Caveats |
| :--- | :--- | :--- | :--- | :--- |
| **GPU HAL & Compute** | `wgpu` | `30.0.2` (latest `31.0.1`) | Offscreen 3D, critic compute, NV12 compute | Pinned to `30` to match `vello 0.12.1`; `TexelCopyTextureInfo` / `PollType` modern API |
| **2D Vector GPU** | `vello` | `0.12.1` | Compute-shader 2D motion graphics & captions | Renders into `Rgba8Unorm` (`STORAGE_BINDING`) on shared `wgpu 30` device |
| **2D Text Shaping** | `parley` | `=0.13.0` (`parlance =0.1.1`) | Rich text layout, HarfRust shaping, Fontique | Shares `peniko`/`kurbo` primitives natively with `vello::Scene::draw_glyphs` |
| **Font Introspection** | `skrifa` | `0.50.0` | Font metrics & glyph outlines | Used internally by `parley` and `vello` |
| **SVG Lowering** | `usvg` | `0.50.0` | Parse/simplify SVGs to vector paths | Use `usvg` without `resvg` CPU rasterization; draw paths on GPU via `vello` |
| **2D Layout Solver** | `taffy` | `0.16.1` | Flexbox & CSS Grid for cards, charts, HUDs | Uses `compute_layout_with_measure` + `parley` text measurement |
| **3D Math** | `glam` | `0.34.3` | Vectors, quaternions, matrices, splines | Matched to `parry3d 0.31.1`; uses `glam::camera::rh::proj::directx` for WebGPU NDC |
| **3D Collision / Raycast** | `parry3d` | `0.31.1` | OBB separation, `RayCast`, `cast_shape` sweeps | Supports `enhanced-determinism` (`glamx/scalar-math`) across arm64/x86_64 |
| **3D Asset Loader** | `gltf` | `1.4.1` | glTF 2.0 / GLB mesh, material & anim loading | Industry-standard Rust loader |
| **Schema & Validation** | `schemars` / `jsonschema` | `1.2.3` / `0.65.0` | Draft 2020-12 JSON Schema & multi-error lint | `default-features = false` avoids `reqwest`/`rustls`; `#[serde(deny_unknown_fields)]` catches hallucinated keys |
| **Audio Decode / Resample** | `symphonia` / `rubato` / `hound` | `0.6.1` / `5.0.1` / `3.5.1` | Pure-Rust audio decode, `48 kHz` resample, WAV | Note: `symphonia` `0.6.1` AAC lacks gapless priming trim; prefer WAV/FLAC/MP3 stems |
| **Content Hashing** | `blake3` | `1.8.3` | Canonical SceneIR subtree & chunk caching | GB/s hashing; paired with atomic `.tmp` + `rename` |
| **MCP Server SDK** | `rmcp` | `3.12.1` | Official Rust MCP SDK (`stdio` + Axum HTTP) | Uses `#[tool_router]` + `schemars` |

---

## 2. Architecture Decisions & Alternatives Evaluated

### 2.1 Custom `wgpu` (`v30`) + `vello` (`0.11`) vs. `bevy` (`0.20`) vs. `rend3`
- **`rend3` — Rejected:** Effectively in maintenance mode (`0.1.x` pins legacy `wgpu 0.11–0.13`, incompatible with `vello 0.11`).
- **Headless `bevy` (`0.20`) — Rejected:** Although Bevy `0.20` runs on `wgpu 30.0.1`, it brings heavy compile times, 30–60+ MB default binaries, global `App` lifecycle coupling, and an async Main-to-Render-world ECS extraction loop that fights pure stateless `Frame = render(SceneIR, t)` evaluation and temporal sub-frame accumulation.
- **Custom `wgpu` + `vello` — Selected:** Lean ~5–15 MB CLI/MCP binary, sub-2s incremental builds, exact single-command-encoder control over shadow/SSAO/NPR/motion-blur/Object-ID/Vello passes, and zero global ECS state.

### 2.2 `parley` (`0.13.0`) vs. `cosmic-text` (`0.19.0`) vs. `skia-safe` (`0.158.0`)
- **`parley` + `vello`:** Shares `peniko` types directly, keeping typography resolution-independent on the GPU under arbitrary camera zoom and kinetic transforms.
- **`cosmic-text`:** Uses CPU `swash` rasterization; only advantageous for custom glyph-atlas quad renderers.
- **`skia-safe`:** Links C++ Skia Ganesh/Graphite; cannot cleanly share a `wgpu::Device` or textures without OS-specific interop.

### 2.3 Video Encoding Path: WGSL `RGBA -> NV12` + `ffmpeg` Pipe vs. C-API vs. Zero-Copy
At **1080p60**, raw `RGBA` is **497.66 MB/s**, whereas **NV12** (semi-planar YUV 4:2:0, 1.5 B/px) is **186.62 MB/s** (**−62.5% bandwidth**, 2.67× less I/O). Even on Apple M4 Pro Unified Memory, piping raw `RGBA` forces FFmpeg's CPU `libswscale` to run RGB→YUV conversion and chroma downsampling before `VideoToolbox` (300–500+ fps 1080p capable) can encode.

| Path | Mechanism | Readback @ 1080p60 | Risk / Complexity | Milestone |
| :--- | :--- | :--- | :--- | :--- |
| **Path A (Selected for v0.1)** | WGSL compute shader converts `RGBA -> NV12` into linear `wgpu::Buffer` (`array<u32>`), 3-slot `map_async` ring writes to `ffmpeg` `stdin` | **186.62 MB/s** | Zero `unsafe`/FFI, zero 256-byte texture row padding, zero Homebrew `bindgen` breakage | **v0.1** |
| **Path B (`rsmpeg` / `ffmpeg-next`)** | Direct C-API bindings (`ffmpeg-next 9.1.0`, `rsmpeg 0.18.0+ffmpeg.8.0`) | 186.62 MB/s | High macOS Homebrew `ffmpeg@8` keg-only & `libavcodec 62` build/distribution friction without zero-copy gain | Skip |
| **Path C (Zero-Copy Hardware)** | `IOSurface` + `CVPixelBufferPool` + `VTCompressionSession` (`objc2-* 0.3.2`) / Linux `VK_KHR_video_encode_queue` + DMA-BUF | **0 MB/s** | High `unsafe` HAL/fence + MP4 muxing complexity | **v0.4+** |

**Critical Encoding & Concat Findings:**
- Always tag **both** `ffmpeg` demuxer input and encoder output explicitly with `-color_range tv -colorspace bt709 -color_primaries bt709 -color_trc bt709` plus `-allow_sw 0 -realtime 0` on VideoToolbox to prevent washed-out macOS gray blacks.
- When `wgpu` renders into `Rgba8UnormSrgb`, `textureLoad` linearizes values automatically—read via an `Rgba8Unorm` view (or apply `linear_to_srgb` in WGSL) before multiplying by the BT.709 limited-range matrix.
- For parallel chunked rendering + `-f concat -c copy`, **never concat AAC audio** (AAC priming samples ~2,112/chunk cause audible boundary clicks). Render **video-only chunks (`-an`)** with closed GOPs starting on frame 0 (`-g <chunk_frames>`, identical `-video_track_timescale 60000`, `-avoid_negative_ts make_zero`), concat video with `-c:v copy`, and mux Rust's continuous `master.wav` in a single final `-c:a aac` pass.

---

## 3. Competitor Teardown & `director-rs` Differentiation

| System | Core Architecture | What `director-rs` Adopts | Where `director-rs` Diverges |
| :--- | :--- | :--- | :--- |
| **`sjkim1127/rust-motion`** | Rust + `tiny-skia` + `taffy` + `cosmic-text` + `rhai` + Dioxus | Browserless pure `f(frame)` determinism + native `taffy` layout | Replaces 2D-only CPU `tiny-skia` / split `wgpu` maintenance with one unified 2D+3D `wgpu` pipeline |
| **`wrong-nebula/forma` (`sculta`)** | 1.5 MB Rust B-Rep + `LineageId` selectors + 4-tool CoW MCP (`eval`, `inspect`, `tx`, `export`) | Compact CoW transactional MCP + semantic selectors instead of brittle raw indices | Extends semantic addressing into 4D time, cameras, lighting, PBR/NPR look-dev, 2D HUDs, and audio |
| **`OpenCut-app/OpenCut`** | Rust 2024 + `gpui` + React/WASM + planned MCP | Single Rust media/timeline core | Headless IR-first directorial engine rather than an interactive CapCut NLE UI rewrite |
| **`heygen-com/hyperframes`** | HTML/GSAP + Puppeteer + `@hyperframes/lint` + `check` + `snapshot` | Integer-frame seek contract + built-in static/visual QA gates before encode | Drops Chromium RAM/startup/software-GPU tax and CSS/GSAP footguns entirely |
| **`Vincentwei1021/video-shotcraft`** | Remotion + Playwright + 124–152+ Shot Recipe Cards + beat-sync SFX | Typed, parameterized Shot Recipe Cards with pitfall guards | Replaces flat CSS-tilted DOM screenshots with real 3D diorama geometry, shadows, and DoF |
| **`rendergl/headless-three-webgpu`** | Node 24+ + Three.js `WebGPURenderer` + Google Dawn | Browserless native WebGPU rendering | Zero Node/Dawn/TSL runtime baggage; adds SceneIR, timeline, 2D typography, audio, and GPU critic |
| **`Remotion` / `Motion Canvas`** | React/Chromium vs. imperative `yield*` Canvas 2D | Remotion's stateless `f(frame)` parallel chunking | Rejects Chromium overhead (`Remotion`) and imperative `yield*` seek barriers (`Motion Canvas`) |

---

## 4. Reference Sources

- `wgpu` & Linebender stack: [crates.io/crates/wgpu](https://crates.io/crates/wgpu), [docs.rs/wgpu](https://docs.rs/wgpu), [docs.rs/vello](https://docs.rs/vello/latest/vello/struct.Renderer.html), [docs.rs/parley](https://docs.rs/parley/latest/parley/struct.RangedBuilder.html), [github.com/linebender/resvg](https://github.com/linebender/resvg/releases)
- Layout, 3D & Schema crates: [crates.io/crates/taffy](https://crates.io/crates/taffy), [crates.io/crates/parry3d](https://crates.io/crates/parry3d), [crates.io/crates/glam](https://crates.io/crates/glam), [crates.io/crates/schemars](https://crates.io/crates/schemars), [crates.io/crates/jsonschema](https://crates.io/crates/jsonschema)
- Audio, Hash & MCP: [crates.io/crates/symphonia](https://crates.io/crates/symphonia), [crates.io/crates/rubato](https://crates.io/crates/rubato), [crates.io/crates/hound](https://crates.io/crates/hound), [crates.io/crates/blake3](https://crates.io/crates/blake3), [github.com/modelcontextprotocol/rust-sdk](https://github.com/modelcontextprotocol/rust-sdk), [agentskills.io](https://agentskills.io)
- Video & STT specs: [ffmpeg.org](https://ffmpeg.org), [elevenlabs.io/docs](https://elevenlabs.io/docs), [github.com/ggml-org/whisper.cpp](https://github.com/ggml-org/whisper.cpp), [github.com/SYSTRAN/faster-whisper](https://github.com/SYSTRAN/faster-whisper)
- Competing engines: [rust-motion](https://github.com/sjkim1127/rust-motion), [sculta (forma)](https://github.com/wrong-nebula/sculta), [OpenCut](https://github.com/OpenCut-app/OpenCut), [hyperframes](https://github.com/heygen-com/hyperframes), [video-shotcraft](https://github.com/Vincentwei1021/video-shotcraft), [headless-three-webgpu](https://github.com/rendergl/headless-three-webgpu), [remotion](https://github.com/remotion-dev/remotion), [motion-canvas](https://github.com/motion-canvas/motion-canvas)
