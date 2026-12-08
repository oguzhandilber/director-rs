use bytemuck::{Pod, Zeroable};
use director_ir::eval_curve;
use director_layout::{OverlayKind2d, ResolvedOverlay2d, ResolvedRect, ResolvedShot};
use parley::{FontContext, LayoutContext, PositionedLayoutItem, StyleProperty};
use vello::kurbo::{Affine, Rect, RoundedRect};
use vello::peniko::{Color, Fill};
use vello::{AaConfig, RenderParams, RendererOptions, Scene};

#[derive(Clone, Copy, PartialEq, Debug)]
struct TextBrush(Color);

impl Default for TextBrush {
    fn default() -> Self {
        Self(Color::WHITE)
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct QuadUniform {
    rect_px: [f32; 4],
    canvas_px: [f32; 2],
    packed_id: u32,
    _pad: u32,
}

pub struct Overlay2dPipeline {
    vello_renderer: vello::Renderer,
    font_cx: FontContext,
    layout_cx: LayoutContext<TextBrush>,
    id_pipeline: wgpu::RenderPipeline,
    id_bgl: wgpu::BindGroupLayout,
    composite_pipeline: wgpu::RenderPipeline,
    composite_bgl: wgpu::BindGroupLayout,
}

impl Overlay2dPipeline {
    pub fn new(device: &wgpu::Device) -> anyhow::Result<Self> {
        let vello_renderer = vello::Renderer::new(device, RendererOptions::default())
            .map_err(|e| anyhow::anyhow!("Vello Renderer init failed: {e:?}"))?;

        let id_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Overlay ID WGSL"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/overlay_id.wgsl").into()),
        });
        let composite_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Composite WGSL"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/composite.wgsl").into()),
        });

        let id_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Overlay ID BGL"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let id_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Overlay ID Layout"),
            bind_group_layouts: &[Some(&id_bgl)],
            immediate_size: 0,
        });

        let id_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Overlay ID Pipeline"),
            layout: Some(&id_layout),
            vertex: wgpu::VertexState {
                module: &id_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &id_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::R32Uint,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let composite_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Composite BGL"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        let composite_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Composite Layout"),
            bind_group_layouts: &[Some(&composite_bgl)],
            immediate_size: 0,
        });

        let composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Composite Pipeline"),
            layout: Some(&composite_layout),
            vertex: wgpu::VertexState {
                module: &composite_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &composite_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Ok(Self {
            vello_renderer,
            font_cx: FontContext::new(),
            layout_cx: LayoutContext::new(),
            id_pipeline,
            id_bgl,
            composite_pipeline,
            composite_bgl,
        })
    }

    pub fn create_composite_bind_group(
        &self,
        device: &wgpu::Device,
        beauty_view: &wgpu::TextureView,
        overlay_view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Composite BG"),
            layout: &self.composite_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(beauty_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(overlay_view),
                },
            ],
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_2d_and_composite(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        overlay_view: &wgpu::TextureView,
        id_2d_view: &wgpu::TextureView,
        final_view: &wgpu::TextureView,
        composite_bg: &wgpu::BindGroup,
        shot: &ResolvedShot,
        width: u32,
        height: u32,
        time_ms: u64,
    ) -> anyhow::Result<()> {
        let mut scene = Scene::new();
        let mut id_quads: Vec<(u32, ResolvedRect)> = Vec::new();

        for overlay in &shot.overlays_2d {
            let enter_u = eval_overlay_enter(overlay, time_ms);
            if enter_u <= 0.005 {
                continue;
            }
            let slide_y = (1.0 - enter_u) * 24.0;
            let shift_rect = |r: ResolvedRect| ResolvedRect {
                x: r.x,
                y: r.y + slide_y,
                width: r.width,
                height: r.height,
            };

            let card_rect = shift_rect(overlay.rect);
            match overlay.kind {
                OverlayKind2d::PaperCard => {
                    if overlay.drop_shadow {
                        let shadow_rr = RoundedRect::new(
                            card_rect.x as f64 + 6.0,
                            card_rect.y as f64 + 10.0,
                            (card_rect.x + card_rect.width) as f64 + 6.0,
                            (card_rect.y + card_rect.height) as f64 + 10.0,
                            18.0,
                        );
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            Color::new([0.0, 0.0, 0.0, 0.35 * enter_u]),
                            None,
                            &shadow_rr,
                        );
                    }
                    let rr = RoundedRect::new(
                        card_rect.x as f64,
                        card_rect.y as f64,
                        (card_rect.x + card_rect.width) as f64,
                        (card_rect.y + card_rect.height) as f64,
                        18.0,
                    );
                    let mut surf = overlay.surface_srgba;
                    surf[3] *= enter_u;
                    scene.fill(Fill::NonZero, Affine::IDENTITY, Color::new(surf), None, &rr);
                    id_quads.push(((1u32 << 24) | overlay.card_dense_id, card_rect));
                }
                OverlayKind2d::LowerThird => {
                    let rr = RoundedRect::new(
                        card_rect.x as f64,
                        card_rect.y as f64,
                        (card_rect.x + card_rect.width) as f64,
                        (card_rect.y + card_rect.height) as f64,
                        12.0,
                    );
                    let mut surf = overlay.surface_srgba;
                    surf[3] *= enter_u;
                    scene.fill(Fill::NonZero, Affine::IDENTITY, Color::new(surf), None, &rr);

                    let accent_bar = Rect::new(
                        card_rect.x as f64,
                        card_rect.y as f64,
                        card_rect.x as f64 + 10.0,
                        (card_rect.y + card_rect.height) as f64,
                    );
                    let mut acc = overlay.accent_srgba;
                    acc[3] *= enter_u;
                    scene.fill(Fill::NonZero, Affine::IDENTITY, Color::new(acc), None, &accent_bar);
                    id_quads.push(((1u32 << 24) | overlay.card_dense_id, card_rect));
                }
                OverlayKind2d::Caption => {
                    if overlay.scrim {
                        let rr = RoundedRect::new(
                            card_rect.x as f64,
                            card_rect.y as f64,
                            (card_rect.x + card_rect.width) as f64,
                            (card_rect.y + card_rect.height) as f64,
                            14.0,
                        );
                        let mut surf = overlay.surface_srgba;
                        surf[3] *= enter_u;
                        scene.fill(Fill::NonZero, Affine::IDENTITY, Color::new(surf), None, &rr);
                        id_quads.push(((1u32 << 24) | overlay.card_dense_id, card_rect));
                    }
                }
            }

            if let Some(chart) = &overlay.bar_chart {
                let bar_u = match &chart.animate_curve {
                    Some(c) if time_ms > chart.animate_start_ms => {
                        let el = (time_ms - chart.animate_start_ms) as f32 / 1000.0;
                        eval_curve(c, el).clamp(0.0, 1.0)
                    }
                    Some(_) => 0.0,
                    None => enter_u,
                };
                for bar in &chart.bars {
                    let tr = shift_rect(bar.track_rect);
                    let lr = shift_rect(bar.label_rect);
                    // Track background
                    let track_rr = RoundedRect::new(
                        tr.x as f64,
                        tr.y as f64,
                        (tr.x + tr.width) as f64,
                        (tr.y + tr.height) as f64,
                        8.0,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        Color::new([1.0, 1.0, 1.0, 0.10 * enter_u]),
                        None,
                        &track_rr,
                    );
                    // Filled bar
                    let fill_w = (tr.width * bar.normalized_value * bar_u).max(4.0);
                    let fill_rr = RoundedRect::new(
                        tr.x as f64,
                        tr.y as f64,
                        (tr.x + fill_w) as f64,
                        (tr.y + tr.height) as f64,
                        8.0,
                    );
                    let mut acc = chart.accent_srgba;
                    acc[3] *= enter_u;
                    scene.fill(Fill::NonZero, Affine::IDENTITY, Color::new(acc), None, &fill_rr);

                    // Bar label text
                    let mut lc = chart.label_color_srgba;
                    lc[3] *= enter_u;
                    draw_parley_text(
                        &mut scene,
                        &mut self.font_cx,
                        &mut self.layout_cx,
                        &bar.label,
                        lr,
                        19.0,
                        true,
                        Color::new(lc),
                    );
                }
            }

            for tb in &overlay.text_blocks {
                let tr = shift_rect(tb.rect);
                let mut tc = tb.color_srgba;
                tc[3] *= enter_u;
                draw_parley_text(
                    &mut scene,
                    &mut self.font_cx,
                    &mut self.layout_cx,
                    &tb.text,
                    tr,
                    tb.font_size,
                    tb.bold,
                    Color::new(tc),
                );
                // Register role = 2 (TextGlyph) for WCAG and TEXT_OVER_SUBJECT checks
                id_quads.push(((2u32 << 24) | tb.dense_id, tr));
            }
        }

        // Pass 4: Vello renders 2D overlay into Rgba8Unorm STORAGE_BINDING texture
        self.vello_renderer
            .render_to_texture(
                device,
                queue,
                &scene,
                overlay_view,
                &RenderParams {
                    base_color: Color::TRANSPARENT,
                    width,
                    height,
                    antialiasing_method: AaConfig::Msaa16,
                },
            )
            .map_err(|e| anyhow::anyhow!("Vello render_to_texture failed: {e:?}"))?;

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("2D ID + Composite Encoder"),
        });

        // Pass 5: 2D Overlay-ID R32Uint pass
        // Prepare uniform buffers outside pass borrow
        let quad_bgs: Vec<(wgpu::Buffer, wgpu::BindGroup)> = id_quads
            .iter()
            .map(|(packed_id, rect)| {
                let u = QuadUniform {
                    rect_px: [rect.x, rect.y, rect.width, rect.height],
                    canvas_px: [width as f32, height as f32],
                    packed_id: *packed_id,
                    _pad: 0,
                };
                let buf = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("QuadID Uniform"),
                    size: std::mem::size_of::<QuadUniform>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                queue.write_buffer(&buf, 0, bytemuck::bytes_of(&u));
                let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("QuadID BG"),
                    layout: &self.id_bgl,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buf.as_entire_binding(),
                    }],
                });
                (buf, bg)
            })
            .collect();

        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Overlay ID Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: id_2d_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rpass.set_pipeline(&self.id_pipeline);
            for (_buf, bg) in &quad_bgs {
                rpass.set_bind_group(0, bg, &[]);
                rpass.draw(0..6, 0..1);
            }
        }

        // Pass 6: Composite overlay_2d_tex over beauty_underlay_tex -> final_rgba_tex
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Final Composite Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: final_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rpass.set_pipeline(&self.composite_pipeline);
            rpass.set_bind_group(0, composite_bg, &[]);
            rpass.draw(0..3, 0..1);
        }

        queue.submit(Some(encoder.finish()));
        Ok(())
    }
}

pub fn eval_overlay_enter(overlay: &ResolvedOverlay2d, time_ms: u64) -> f32 {
    let Some(curve) = &overlay.enter_curve else {
        return 1.0;
    };
    if time_ms <= overlay.enter_start_ms {
        return 0.0;
    }
    let elapsed = (time_ms - overlay.enter_start_ms) as f32 / 1000.0;
    eval_curve(curve, elapsed).clamp(0.0, 1.0)
}

#[allow(clippy::too_many_arguments)]
fn draw_parley_text(
    scene: &mut Scene,
    font_cx: &mut FontContext,
    layout_cx: &mut LayoutContext<TextBrush>,
    text: &str,
    rect: ResolvedRect,
    font_size: f32,
    bold: bool,
    color: Color,
) {
    let mut builder = layout_cx.ranged_builder(font_cx, text, 1.0, true);
    builder.push_default(StyleProperty::FontSize(font_size));
    builder.push_default(StyleProperty::FontFamily(parley::FontFamily::Source(
        std::borrow::Cow::Borrowed("sans-serif"),
    )));
    if bold {
        builder.push_default(StyleProperty::FontWeight(parley::FontWeight::BOLD));
    }
    builder.push_default(StyleProperty::Brush(TextBrush(color)));
    let mut layout = builder.build(text);
    layout.break_all_lines(Some(rect.width.max(32.0)));

    for line in layout.lines() {
        for item in line.items() {
            if let PositionedLayoutItem::GlyphRun(glyph_run) = item {
                let run = glyph_run.run();
                let brush_color = glyph_run.style().brush.0;
                let glyphs = glyph_run.positioned_glyphs().map(|g| vello::Glyph {
                    id: g.id as u32,
                    x: g.x,
                    y: g.y,
                });
                scene
                    .draw_glyphs(run.font())
                    .font_size(run.font_size())
                    .transform(Affine::translate((rect.x as f64, rect.y as f64)))
                    .brush(brush_color)
                    .draw(Fill::NonZero, glyphs);
            }
        }
    }
}
