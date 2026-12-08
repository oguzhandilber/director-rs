# director-rs

An AI-native GPU video & cinematography engine in **Rust (`wgpu`)** for hybrid **2.5D/3D dioramas + 2D motion graphics**, built from the ground up for AI coding agents.

> Status: Architecture & Technical Research Phase (pre-v0.1).

## Why `director-rs`?

Existing video tools (Blender, Three.js, Remotion) were built for human GUIs or browser DOMs, causing AI agents to suffer from spatial coordinate hallucinations, Chromium memory crashes on long videos, and visual blindness. `director-rs` replaces fragile raw coordinates and headless browsers with:

- **Semantic Scene IR + Spatial Solver** (`on_floor`, `against_wall`, `facing`, `taffy` 2D layout)
- **Cinematography Grammar** (shot presets, collision-free camera splines, ACES color pipeline)
- **Unified `wgpu` Render Graph** (3D diorama + 2.5D parallax + 2D vector/typography + post-processing)
- **Engine-Native Semantic Critic** (GPU Object-ID & Depth passes returning occlusion/clipping JSON diagnostics)
- **Audio-Master Timeline** (ASR word-timestamp sync & hardware-accelerated MP4 export)

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
