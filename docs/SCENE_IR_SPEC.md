# Scene IR Specification (`v1`) & Diagnostic Output Contract

`SceneIR` is the single source of truth consumed by `director-rs`. It is designed to be **LLM-proof**:
- **Zero raw pixel or 3D coordinates by default** (`#[serde(deny_unknown_fields)]` rejects hallucinated keys immediately).
- **Strong discriminated enums** (`#[serde(tag = "kind", rename_all = "snake_case")]`) exported as **JSON Schema Draft 2020-12** via `schemars 1.2.3`.
- **Audio-master timing** (`at_word`, `after_beat`, `relative_to`) decoupled from hardcoded frame indices.
- **Typed Shot Recipe presets** for cinematography (`diorama_tilt_shift`, `dolly_in`, `whip_pan`) and 2D motion graphics (`paper_card`, `bar_chart`, `lower_third`, `word_captions`).

---

## 1. Core Top-Level Schema

```json
{
  "schema_version": "v1",
  "canvas": {
    "aspect": "landscape_16x9",
    "safe_zone": "standard_broadcast",
    "fps": "fps60"
  },
  "audio_master": {
    "voiceover": {
      "id": "vo_main",
      "audio_path": "assets/narration.wav",
      "transcript_path": "assets/narration_scribe.json",
      "transcript_format": "elevenlabs_scribe"
    },
    "bgm": {
      "id": "bgm_doc",
      "audio_path": "assets/tension_pad.flac",
      "gain_db": -14.0,
      "duck_db": -12.0,
      "bpm": 110.0
    }
  },
  "theme": {
    "style_pack": "paper_diorama_v1",
    "palette": {
      "bg_paper": "#F4EFE6",
      "ink_charcoal": "#1C1A1F",
      "accent_amber": "#E07A2E",
      "card_surface": "#16181D",
      "text_primary": "#F8F6F2"
    }
  },
  "shots": [ ]
}
```

---

## 2. Full Example: *Fern / Paper Billions* Hybrid Diorama + Animated Chart Shot

Below is a complete, realistic `SceneIR` shot combining a **3D miniature server-room diorama** (`on_floor`, `on_top_of`, `against_wall`), a **rule-of-thirds auto-framed dolly camera**, an **animated 2D Taffy/Vello bar chart**, and **word-synced captions** anchored to `vo_main`:

```json
{
  "schema_version": "v1",
  "canvas": {
    "aspect": "landscape_16x9",
    "safe_zone": "standard_broadcast",
    "fps": "fps60"
  },
  "audio_master": {
    "voiceover": {
      "id": "vo_main",
      "audio_path": "assets/gpu_boom_vo.wav",
      "transcript_path": "assets/gpu_boom_scribe.json",
      "transcript_format": "elevenlabs_scribe"
    },
    "bgm": {
      "id": "bgm_pulse",
      "audio_path": "assets/documentary_pulse.wav",
      "gain_db": -15.0,
      "duck_db": -11.0,
      "bpm": 116.0
    }
  },
  "theme": {
    "style_pack": "paper_diorama_v1",
    "palette": {
      "bg_paper": "#EFE9DC",
      "ink_charcoal": "#1A181D",
      "accent_amber": "#E56B24",
      "card_surface": "#181A20",
      "text_primary": "#FAF8F5"
    }
  },
  "shots": [
    {
      "id": "shot_01_server_surge",
      "start": { "kind": "at_word", "track_id": "vo_main", "word_index": 0, "offset_ms": -120 },
      "end": { "kind": "at_word", "track_id": "vo_main", "word_index": 24, "offset_ms": 300 },
      "environment": {
        "preset": "miniature_tabletop_studio",
        "room_half_extent": [4.0, 3.0],
        "key_light": "warm_golden_45deg",
        "tilt_shift": { "enabled": true, "band_width": 0.22, "max_blur": 0.85 },
        "outline": "charcoal_sobel_subtle"
      },
      "nodes_3d": [
        {
          "id": "hero_rack",
          "is_hero": true,
          "asset": { "kind": "primitive_or_glb", "source": "presets/server_rack.glb" },
          "material": { "kind": "paper_cel", "tint": "ink_charcoal", "grain": 0.04 },
          "placement": { "relation": "on_floor", "x": -0.6, "z": 0.0 },
          "facing": { "mode": "yaw_degrees", "degrees": 20.0 }
        },
        {
          "id": "desk_prop",
          "is_hero": false,
          "asset": { "kind": "primitive_or_glb", "source": "presets/oak_desk.glb" },
          "material": { "kind": "paper_cel", "tint": "bg_paper", "grain": 0.03 },
          "placement": { "relation": "against_wall", "wall": "north", "margin": 0.15, "along_wall_offset": -1.2 }
        },
        {
          "id": "monitor_prop",
          "is_hero": false,
          "asset": { "kind": "primitive_or_glb", "source": "presets/crt_monitor.glb" },
          "placement": { "relation": "on_top_of", "target_id": "desk_prop", "align": "center", "margin": 0.0 },
          "facing": { "mode": "look_at_node", "target_id": "hero_rack" }
        },
        {
          "id": "energy_spike_orb",
          "is_hero": false,
          "asset": { "kind": "primitive", "shape": "icosphere", "radius": 0.22 },
          "material": { "kind": "emissive_cel", "color": "accent_amber", "intensity": 2.4 },
          "placement": { "relation": "on_top_of", "target_id": "hero_rack", "align": "center", "margin": 0.08 },
          "enter": {
            "at": { "kind": "at_word", "track_id": "vo_main", "word_index": 8, "offset_ms": 0 },
            "curve": { "kind": "spring", "preset": "bouncy" }
          }
        }
      ],
      "camera": {
        "recipe": "dolly_in",
        "target_nodes": ["hero_rack", "energy_spike_orb"],
        "shot_size": "medium",
        "fill_ratio": 0.58,
        "screen_bias": [-0.18, 0.0],
        "azimuth_deg": 32.0,
        "elevation_deg": 24.0,
        "fov_y_deg": 20.0,
        "dolly_fraction": 0.12
      },
      "overlays_2d": [
        {
          "id": "card_compute_chart",
          "kind": "paper_card",
          "anchor": "middle_right",
          "max_width_pct": 0.38,
          "surface": "card_surface",
          "drop_shadow": true,
          "enter": {
            "at": { "kind": "at_word", "track_id": "vo_main", "word_index": 6, "offset_ms": 0 },
            "curve": { "kind": "spring", "preset": "snappy" }
          },
          "children": [
            {
              "id": "chart_title",
              "kind": "heading",
              "text": "Compute Demand (2022–2026)",
              "color": "text_primary"
            },
            {
              "id": "chart_bars",
              "kind": "bar_chart",
              "accent": "accent_amber",
              "bars": [
                { "label": "2022", "value": 18.0 },
                { "label": "2024", "value": 54.0 },
                { "label": "2026", "value": 100.0 }
              ],
              "animate_bars_at": { "kind": "at_word", "track_id": "vo_main", "word_index": 11, "offset_ms": 0 }
            }
          ]
        },
        {
          "id": "word_captions_01",
          "kind": "word_captions",
          "track_id": "vo_main",
          "anchor": "bottom_center",
          "highlight_color": "accent_amber",
          "scrim": true
        }
      ],
      "sfx_cues": [
        {
          "at": { "kind": "at_word", "track_id": "vo_main", "word_index": 6, "offset_ms": -40 },
          "preset": "paper_whoosh_soft",
          "gain_db": -6.0
        },
        {
          "at": { "kind": "at_word", "track_id": "vo_main", "word_index": 11, "offset_ms": 0 },
          "preset": "data_pop_warm",
          "gain_db": -8.0
        }
      ]
    }
  ]
}
```

---

## 3. Timing & Spatial Resolution Contracts

| Concept | Authoring Form | Resolved Engine Representation |
| :--- | :--- | :--- |
| **Time Anchor** | `at_word` / `after_beat` / `relative_to` | Absolute `f64` seconds resolved against `WordToken[]` + BPM before frame evaluation |
| **3D Placement** | `on_floor`, `on_top_of`, `against_wall`, `next_to` | Topologically sorted `glam::Vec3` + `Quat`, validated via `parry3d` OBB separation |
| **Camera** | `shot_size`, `fill_ratio`, `screen_bias`, `recipe` | Analytical sphere-fit distance + centripetal Catmull-Rom spline + `parry3d` sightline sweep |
| **2D Overlays** | `anchor`, `max_width_pct`, `paper_card`, `bar_chart` | `taffy 0.16` Flexbox/Grid + `parley 0.13` shaped glyphs inside `SafeZonePreset` |

---

## 4. Machine-Readable Diagnostic Report (`director inspect` / `diagnose_scene`)

When the spatial solver or GPU `semantic_critic.wgsl` compute pass detects composition, contrast, or pacing defects, `director-rs` emits a structured JSON report for automatic self-repair:

```json
{
  "status": "needs_revision",
  "shot_id": "shot_01_server_surge",
  "evaluated_timestamps_ms": [240, 1480, 2950],
  "worst_frame_ms": 1480,
  "metrics": {
    "hero_coverage_pct": 26.8,
    "hero_occlusion_pct": 29.4,
    "gpu_critic_time_us": 580
  },
  "diagnostics": [
    {
      "code": "TEXT_OVER_SUBJECT",
      "severity": "error",
      "node_ids": ["card_compute_chart", "hero_rack"],
      "measured": { "overlap_pct_of_subject": 22.1 },
      "suggestion": "Increase negative camera screen_bias from [-0.18, 0.0] to [-0.26, 0.0] or reduce card max_width_pct to 0.32."
    },
    {
      "code": "WCAG_CONTRAST_FAIL",
      "severity": "error",
      "node_ids": ["word_captions_01"],
      "measured": { "worst_contrast_ratio": 2.91, "required_ratio": 4.5 },
      "suggestion": "Increase scrim opacity on 'word_captions_01' or switch highlight_color to a higher-luminance token."
    },
    {
      "code": "STATIC_HOLD_TOO_LONG",
      "severity": "warning",
      "node_ids": ["shot_01_server_surge"],
      "measured": { "static_duration_sec": 4.8, "limit_sec": 4.5 },
      "suggestion": "Increase dolly_fraction or trigger a bar highlight beat before +4.5s."
    }
  ]
}
```

### Standard Diagnostic Codes
- **Schema & DAG:** `SCHEMA_VIOLATION`, `RELATION_CYCLE`, `MISSING_ASSET`, `MISSING_WORD_INDEX`
- **3D Spatial & Camera:** `SPATIAL_CROWDING`, `CAMERA_WALL_CLIP`, `CAMERA_SIGHTLINE_BLOCKED`, `SUBJECT_EDGE_CLIPPED`, `SUBJECT_TOO_SMALL`
- **2D Layout & Accessibility:** `TEXT_OVER_SUBJECT`, `SAFE_ZONE_VIOLATION`, `CARD_OVERFLOW`, `WCAG_CONTRAST_FAIL`
- **Editorial Pacing:** `STATIC_HOLD_TOO_LONG` (`> 4.5s`), `CUT_TOO_FAST` (`< 0.8s`), `READING_TIME_DEFICIT` (`> 20 chars/sec`)
