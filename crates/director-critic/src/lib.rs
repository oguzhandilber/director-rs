use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use director_ir::srgb_channel_to_linear;
use director_layout::ResolvedShot;
use director_render::{DirectorRenderer, FrameTargets};
use serde::Serialize;
use std::sync::mpsc;
use std::time::Instant;

const MAX_NODES: usize = 128;
const MAX_TEXT_META: usize = 64;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct NodeStatsRaw {
    visible_3d_pixels: u32,
    occluded_by_2d_pixels: u32,
    edge_clipped_pixels: u32,
    screen_min_x: u32,
    screen_min_y: u32,
    screen_max_x: u32,
    screen_max_y: u32,
    bg_min_lum_fp: u32,
    bg_max_lum_fp: u32,
    bg_pixel_count: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct TextMetaUniform {
    parent_card_surface: [f32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticItem {
    pub code: String,
    pub severity: Severity,
    pub node_ids: Vec<String>,
    pub measured: serde_json::Value,
    pub suggestion: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ShotMetrics {
    pub hero_coverage_pct: f32,
    pub hero_occlusion_pct: f32,
    pub gpu_critic_time_us: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticReport {
    pub status: String,
    pub shot_id: String,
    pub evaluated_timestamps_ms: Vec<u64>,
    pub metrics: ShotMetrics,
    pub diagnostics: Vec<DiagnosticItem>,
}

pub struct GpuCritic {
    pipeline: wgpu::ComputePipeline,
    bgl: wgpu::BindGroupLayout,
    stats_buf: wgpu::Buffer,
    staging_buf: wgpu::Buffer,
    text_meta_buf: wgpu::Buffer,
}

impl GpuCritic {
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Semantic Critic WGSL"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!("shaders/semantic_critic.wgsl").into(),
            ),
        });

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Semantic Critic BGL"),
            entries: &[
                tex_u32_entry(0),
                tex_u32_entry(1),
                tex_depth_entry(2),
                tex_float_entry(3),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Semantic Critic Layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });

        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Semantic Critic Pipeline"),
            layout: Some(&layout),
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });

        let stats_size = (MAX_NODES * std::mem::size_of::<NodeStatsRaw>()) as u64;
        let stats_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Critic Stats Storage"),
            size: stats_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let staging_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Critic Stats Staging"),
            size: stats_size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let text_meta_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Critic TextMeta Uniform"),
            size: (MAX_TEXT_META * std::mem::size_of::<TextMetaUniform>()) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            pipeline,
            bgl,
            stats_buf,
            staging_buf,
            text_meta_buf,
        }
    }

    pub fn evaluate_frame(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        targets: &FrameTargets,
        shot: &ResolvedShot,
    ) -> Result<(Vec<NodeStatsRaw>, u64)> {
        let t0 = Instant::now();

        let init_stats = vec![
            NodeStatsRaw {
                visible_3d_pixels: 0,
                occluded_by_2d_pixels: 0,
                edge_clipped_pixels: 0,
                screen_min_x: u32::MAX,
                screen_min_y: u32::MAX,
                screen_max_x: 0,
                screen_max_y: 0,
                bg_min_lum_fp: u32::MAX,
                bg_max_lum_fp: 0,
                bg_pixel_count: 0,
            };
            MAX_NODES
        ];
        queue.write_buffer(&self.stats_buf, 0, bytemuck::cast_slice(&init_stats));

        let mut text_metas = [TextMetaUniform {
            parent_card_surface: [0.0, 0.0, 0.0, 0.0],
        }; MAX_TEXT_META];
        for overlay in &shot.overlays_2d {
            for tb in &overlay.text_blocks {
                if (tb.dense_id as usize) < MAX_TEXT_META {
                    text_metas[tb.dense_id as usize] = TextMetaUniform {
                        parent_card_surface: overlay.surface_srgba,
                    };
                }
            }
        }
        queue.write_buffer(&self.text_meta_buf, 0, bytemuck::cast_slice(&text_metas));

        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Semantic Critic BG"),
            layout: &self.bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&targets.id_3d_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&targets.id_2d_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&targets.depth_3d_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&targets.beauty_underlay_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: self.stats_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: self.text_meta_buf.as_entire_binding(),
                },
            ],
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Semantic Critic Encoder"),
        });
        {
            let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Semantic Critic Compute"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.pipeline);
            cpass.set_bind_group(0, &bg, &[]);
            cpass.dispatch_workgroups(
                targets.width.div_ceil(16),
                targets.height.div_ceil(16),
                1,
            );
        }
        encoder.copy_buffer_to_buffer(
            &self.stats_buf,
            0,
            &self.staging_buf,
            0,
            (MAX_NODES * std::mem::size_of::<NodeStatsRaw>()) as u64,
        );

        let sub_idx = queue.submit(Some(encoder.finish()));
        let slice = self.staging_buf.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(sub_idx),
                timeout: None,
            })
            .context("Critic poll failed")?;
        rx.recv().context("Critic channel closed")??;

        let out = {
            let view = slice
                .get_mapped_range()
                .context("Failed to map critic stats buffer")?;
            bytemuck::cast_slice::<u8, NodeStatsRaw>(&view).to_vec()
        };
        self.staging_buf.unmap();
        Ok((out, t0.elapsed().as_micros() as u64))
    }
}

pub fn diagnose_shot(
    renderer: &mut DirectorRenderer,
    critic: &GpuCritic,
    shot: &ResolvedShot,
) -> Result<DiagnosticReport> {
    let cache = renderer.prepare_shot(shot);
    let dur = shot.end_ms.saturating_sub(shot.start_ms);
    let timestamps = vec![
        shot.start_ms + (dur / 4).min(900),
        shot.start_ms + dur / 2,
        shot.end_ms.saturating_sub(200).max(shot.start_ms),
    ];

    let total_pixels = (renderer.targets.width * renderer.targets.height) as f32;
    let mut worst_hero_cov = 100.0_f32;
    let mut worst_hero_occ = 0.0_f32;
    let mut total_critic_us = 0u64;
    let mut diagnostics = Vec::new();
    let mut seen_codes = std::collections::HashSet::new();

    for &t_ms in &timestamps {
        renderer.render_frame(shot, &cache, t_ms)?;
        let (stats, us) = critic.evaluate_frame(
            &renderer.gpu.device,
            &renderer.gpu.queue,
            &renderer.targets,
            shot,
        )?;
        total_critic_us += us;

        // 1. Check 3D hero nodes
        for node in &shot.nodes_3d {
            if !node.is_hero || (node.dense_id as usize) >= stats.len() {
                continue;
            }
            let st = stats[node.dense_id as usize];
            let vis = st.visible_3d_pixels as f32;
            let unocc = st.visible_3d_pixels.saturating_sub(st.occluded_by_2d_pixels) as f32;
            let cov_pct = (unocc / total_pixels) * 100.0;
            let occ_pct = if vis > 1.0 {
                (st.occluded_by_2d_pixels as f32 / vis) * 100.0
            } else {
                100.0
            };
            worst_hero_cov = worst_hero_cov.min(cov_pct);
            worst_hero_occ = worst_hero_occ.max(occ_pct);

            if occ_pct > 10.0 && seen_codes.insert(format!("TEXT_OVER_SUBJECT:{}", node.id)) {
                diagnostics.push(DiagnosticItem {
                    code: "TEXT_OVER_SUBJECT".into(),
                    severity: Severity::Error,
                    node_ids: vec![node.id.clone()],
                    measured: serde_json::json!({
                        "overlap_pct_of_subject": (occ_pct * 10.0).round() / 10.0,
                        "timestamp_ms": t_ms
                    }),
                    suggestion: "Adjust camera screen_bias away from the 2D overlay or move the card to an unobstructed ScreenAnchor.".into(),
                });
            }

            if st.edge_clipped_pixels > 0 && seen_codes.insert(format!("SUBJECT_EDGE_CLIPPED:{}", node.id)) {
                diagnostics.push(DiagnosticItem {
                    code: "SUBJECT_EDGE_CLIPPED".into(),
                    severity: Severity::Warning,
                    node_ids: vec![node.id.clone()],
                    measured: serde_json::json!({
                        "edge_clipped_pixels": st.edge_clipped_pixels,
                        "timestamp_ms": t_ms
                    }),
                    suggestion: "Increase ShotSize or reduce fill_ratio so the hero clears the viewport borders.".into(),
                });
            }

            if cov_pct < 3.0 && seen_codes.insert(format!("SUBJECT_TOO_SMALL:{}", node.id)) {
                diagnostics.push(DiagnosticItem {
                    code: "SUBJECT_TOO_SMALL".into(),
                    severity: Severity::Warning,
                    node_ids: vec![node.id.clone()],
                    measured: serde_json::json!({
                        "viewport_coverage_pct": (cov_pct * 100.0).round() / 100.0,
                        "timestamp_ms": t_ms
                    }),
                    suggestion: "Decrease ShotSize (e.g. Medium or CloseUp) or increase fill_ratio.".into(),
                });
            }
        }

        // 2. Check WCAG 2.1 contrast on every visible text block
        for overlay in &shot.overlays_2d {
            for tb in &overlay.text_blocks {
                if (tb.dense_id as usize) >= stats.len() {
                    continue;
                }
                let st = stats[tb.dense_id as usize];
                if st.bg_pixel_count == 0 {
                    continue;
                }
                let fg_lum = 0.2126 * srgb_channel_to_linear(tb.color_srgba[0])
                    + 0.7152 * srgb_channel_to_linear(tb.color_srgba[1])
                    + 0.0722 * srgb_channel_to_linear(tb.color_srgba[2]);
                let bg_min = st.bg_min_lum_fp as f32 / 1_000_000.0;
                let bg_max = st.bg_max_lum_fp as f32 / 1_000_000.0;
                let ratio_min = contrast_ratio(fg_lum, bg_min);
                let ratio_max = contrast_ratio(fg_lum, bg_max);
                let worst_ratio = ratio_min.min(ratio_max);
                let required = if tb.font_size >= 24.0 || (tb.bold && tb.font_size >= 18.7) {
                    3.0
                } else {
                    4.5
                };

                if worst_ratio < required && seen_codes.insert(format!("WCAG_CONTRAST_FAIL:{}", tb.id)) {
                    diagnostics.push(DiagnosticItem {
                        code: "WCAG_CONTRAST_FAIL".into(),
                        severity: Severity::Error,
                        node_ids: vec![tb.id.clone()],
                        measured: serde_json::json!({
                            "worst_contrast_ratio": (worst_ratio * 100.0).round() / 100.0,
                            "required_ratio": required,
                            "timestamp_ms": t_ms
                        }),
                        suggestion: "Enable scrim: true on the caption/overlay or choose a higher-contrast palette token.".into(),
                    });
                }
            }
        }
    }

    // 3. Temporal pacing lint
    if dur > 4500 && matches!(shot.camera_ir.recipe, director_ir::CameraRecipe::Static) {
        diagnostics.push(DiagnosticItem {
            code: "STATIC_HOLD_TOO_LONG".into(),
            severity: Severity::Warning,
            node_ids: vec![shot.id.clone()],
            measured: serde_json::json!({
                "static_duration_sec": (dur as f32 / 1000.0),
                "limit_sec": 4.5
            }),
            suggestion: "Switch camera recipe from 'static' to 'dolly_in' or 'orbit' to sustain viewer retention.".into(),
        });
    }

    let has_errors = diagnostics.iter().any(|d| d.severity == Severity::Error);
    Ok(DiagnosticReport {
        status: if has_errors {
            "needs_revision".into()
        } else {
            "ok".into()
        },
        shot_id: shot.id.clone(),
        evaluated_timestamps_ms: timestamps,
        metrics: ShotMetrics {
            hero_coverage_pct: if worst_hero_cov > 99.0 { 0.0 } else { (worst_hero_cov * 10.0).round() / 10.0 },
            hero_occlusion_pct: (worst_hero_occ * 10.0).round() / 10.0,
            gpu_critic_time_us: total_critic_us / 3,
        },
        diagnostics,
    })
}

fn contrast_ratio(l1: f32, l2: f32) -> f32 {
    let (hi, lo) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

fn tex_u32_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Uint,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn tex_depth_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Depth,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn tex_float_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}
