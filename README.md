# director-rs

An AI-native GPU video & cinematography engine in **Rust (`wgpu`)** for hybrid **2.5D/3D dioramas + 2D motion graphics**, built from the ground up for AI coding agents.

[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
[![Status](https://img.shields.io/badge/status-v0.1%20working%20prototype-brightgreen.svg)](docs/ROADMAP.md)

---

## Quickstart (`v0.1`)

Requires **Rust 1.92+** and **FFmpeg** (`h264_videotoolbox` / `hevc_videotoolbox` on macOS, or `libx264` fallback).

```bash
cargo test --workspace
cargo build --release -p director-cli

# 1. Inspect Draft 2020-12 JSON Schema
./target/release/director schema | head -n 30

# 2. Validate & run GPU R32Uint + WCAG semantic critic
./target/release/director diagnose examples/diorama_demo.json
./target/release/director diagnose examples/diorama_broken.json

# 3. Render a single 1080p PNG frame or full 1080p60 BT.709 MP4
./target/release/director snapshot examples/diorama_demo.json --time-ms 2500 -o out/snap.png
./target/release/director render examples/diorama_demo.json -o out/demo.mp4
```

Measured on **Apple M4 Pro (24 GB, Metal + `hevc_videotoolbox`)**: `300` frames (`1920x1080 @ 60 fps`, 5.0s hybrid 3D diorama + Vello/Parley 2D chart) exported in **`1.47s` (`204.1 fps`)**, with GPU critic diagnostics evaluating in **`~3.6–4.4 ms`**.

---

## Why `director-rs`?

Existing video and 3D tools were designed for human GUIs (Blender, After Effects) or web browser DOMs (Remotion, HyperFrames, Three.js). When AI coding agents try to produce 5–15 minute YouTube documentaries or explainers with them, they consistently hit the same structural failures:

1. **Spatial coordinate hallucinations:** Guessing raw `(x, y, z)` coordinates causes overlapping props, floating furniture, and cameras clipping through walls.
2. **Chromium & IPC bottlenecks:** Spinning up headless browser tabs for 1080p60/4K long-form renders burns gigabytes of RAM, crashes mid-render, and pays `RGBA` CPU readback + `swscale` penalties.
3. **Visual blindness:** Agents cannot tell if a subtitle overlaps a hero character's face or fails contrast checks without slow, expensive vision-model screenshot loops.
4. **Imperative timeline fragility:** Relative offsets and stateful animation generators drift out of sync with narration and break parallel chunk rendering.

**`director-rs`** solves these at the engine core:

- **LLM-Proof Semantic `SceneIR`:** Typed enums and Schema Draft 2020-12 (`schemars`) with audio-master timing (`at_word`, `after_beat`)—zero raw coordinate guessing.
- **Deterministic Spatial Solvers:** 2D Flexbox/Grid layout (`taffy` + `parley`) paired with a 3D diorama relation solver (`on_floor`, `on_top_of`, `against_wall`, `facing`) and collision-free camera splines (`glam` + `parry3d`).
- **Unified `wgpu` Render Graph:** Stylized miniature 3D dioramas (soft PCF/PCSS shadows, SSAO, cel/paper-craft shading, tilt-shift DoF, Sobel outlines, ACES Filmic) composited in the same GPU pipeline with crisp vector/text motion graphics (`vello` + `parley`)—no Chromium, no Node.js.
- **Engine-Native GPU Semantic Critic:** Renders `R32Uint` Object-ID + `Depth32Float` + underlay luminance buffers and reduces them via WGSL compute shaders into `< 8 KB` diagnostic JSON (`hero_occlusion_pct`, `TEXT_OVER_SUBJECT`, `WCAG_CONTRAST_FAIL`, `STATIC_HOLD_TOO_LONG`) in milliseconds.
- **High-Throughput Hardware Export & Audio Mixing:** GPU compute `RGBA -> NV12` readback piped directly to hardware encoders (`hevc_videotoolbox` / `h264_nvenc` / `h264_vaapi`), pure-Rust `48 kHz` `f32` deterministic audio mixing (`symphonia` + `rubato`), and `blake3` content-addressed shot caching.
- **Compact Transactional MCP + Agent Skill:** Built on `rmcp` (stdio & Streamable HTTP) with Copy-on-Write transactions (`tx`) and an `agentskills.io` `SKILL.md` closed-loop workflow.

---

## Planned Cargo Workspace

```text
director-rs/
├── crates/
│   ├── director-ir/       # SceneIR AST, JSON Schema (schemars 1.2), WordToken adapters
│   ├── director-layout/   # 2D Taffy + Parley layout & 3D glam + parry3d diorama/camera solver
│   ├── director-render/   # Headless wgpu (v30) unified 3D diorama + Vello 2D pipeline
│   ├── director-critic/   # R32Uint/Depth WGSL compute reduction & temporal pacing linter
│   ├── director-audio/    # Deterministic 48kHz f32 mixer (symphonia + rubato + ducking)
│   ├── director-encode/   # WGSL RGBA->NV12 compute pass, ring readback, FFmpeg / concat
│   ├── director-cli/      # `director` CLI (validate, solve, inspect, snapshot, render)
│   └── director-mcp/      # `rmcp` MCP server (stdio + Streamable HTTP) + embedded SKILL.md
└── docs/
    ├── RESEARCH.md        # Late-2026 crate verification, benchmarks & competitor teardown
    ├── ARCHITECTURE.md    # Workspace architecture, unified render graph & caching model
    ├── SCENE_IR_SPEC.md   # v0.1 SceneIR schema, Fern/Paper-style example & critic JSON
    └── ROADMAP.md         # Phased execution milestones (v0.1 -> v1.0)
```

---

## Target Aesthetic (v0.1 Focus)

`director-rs` prioritizes **Hybrid 2.5D/3D Dioramas + 2D Motion Graphics** (inspired by *Fern* and *Paper Billions* documentary/explainer productions):
- Tactile miniature 3D environments with warm key lighting, soft contact shadows, SSAO grounding, paper/clay surface micro-grain, and tilt-shift depth of field.
- Razor-sharp animated charts, callout cards, lower-thirds, and word-synced captions composited cleanly *after* 3D DoF and tone mapping.

---

## Documentation

- [Technical Research & Crate Matrix](docs/RESEARCH.md)
- [System Architecture & Render Graph](docs/ARCHITECTURE.md)
- [Scene IR Specification & Diagnostics](docs/SCENE_IR_SPEC.md)
- [Implementation Roadmap (v0.1 – v1.0)](docs/ROADMAP.md)

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
