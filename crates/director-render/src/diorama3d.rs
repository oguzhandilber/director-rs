use crate::mesh::{GpuMesh, Vertex};
use bytemuck::{Pod, Zeroable};
use director_layout::{ResolvedShot, eval_camera_at, node_world_matrix};
use glam::{Mat4, Vec3};

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct LightUniform {
    light_view_proj: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct FrameUniform {
    view_proj: [[f32; 4]; 4],
    light_view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    key_light_dir: [f32; 4],
    bg_color: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct ModelUniform {
    model: [[f32; 4]; 4],
    normal_mat: [[f32; 4]; 4],
    base_color: [f32; 4],
    emissive_grain: [f32; 4],
    node_id: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
}

pub struct DioramaPipelines {
    shadow_pipeline: wgpu::RenderPipeline,
    diorama_pipeline: wgpu::RenderPipeline,
    post_pipeline: wgpu::RenderPipeline,
    light_bgl: wgpu::BindGroupLayout,
    frame_bgl: wgpu::BindGroupLayout,
    model_bgl: wgpu::BindGroupLayout,
    post_bgl: wgpu::BindGroupLayout,
    shadow_sampler: wgpu::Sampler,
}

impl DioramaPipelines {
    pub fn new(device: &wgpu::Device) -> Self {
        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Shadow WGSL"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/shadow.wgsl").into()),
        });
        let diorama_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Diorama WGSL"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/diorama.wgsl").into()),
        });
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Post ACES WGSL"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/post_aces.wgsl").into()),
        });

        let light_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Light BGL"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let frame_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Frame BGL"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });

        let model_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Model BGL"),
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

        let post_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Post ACES BGL"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });

        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Shadow Layout"),
            bind_group_layouts: &[Some(&light_bgl), Some(&model_bgl)],
            immediate_size: 0,
        });

        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Shadow Pipeline"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shadow_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(Vertex::desc())],
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 1.5,
                    clamp: 0.01,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let diorama_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Diorama Layout"),
            bind_group_layouts: &[Some(&frame_bgl), Some(&model_bgl)],
            immediate_size: 0,
        });

        let diorama_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Diorama Pipeline"),
            layout: Some(&diorama_layout),
            vertex: wgpu::VertexState {
                module: &diorama_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(Vertex::desc())],
            },
            fragment: Some(wgpu::FragmentState {
                module: &diorama_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba16Float,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::R32Uint,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                ],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let post_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Post Layout"),
            bind_group_layouts: &[Some(&post_bgl)],
            immediate_size: 0,
        });

        let post_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Post ACES Pipeline"),
            layout: Some(&post_layout),
            vertex: wgpu::VertexState {
                module: &post_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &post_shader,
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

        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Shadow Comparison Sampler"),
            compare: Some(wgpu::CompareFunction::LessEqual),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        Self {
            shadow_pipeline,
            diorama_pipeline,
            post_pipeline,
            light_bgl,
            frame_bgl,
            model_bgl,
            post_bgl,
            shadow_sampler,
        }
    }

    pub fn create_post_bind_group(
        &self,
        device: &wgpu::Device,
        hdr_view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Post ACES BG"),
            layout: &self.post_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(hdr_view),
            }],
        })
    }
}

pub struct ShotGpuCache {
    pub floor_mesh: GpuMesh,
    pub node_meshes: Vec<GpuMesh>,
    pub model_buffers: Vec<wgpu::Buffer>,
    pub model_bind_groups: Vec<wgpu::BindGroup>,
    pub light_buf: wgpu::Buffer,
    pub light_bg: wgpu::BindGroup,
    pub frame_buf: wgpu::Buffer,
    pub frame_bg: wgpu::BindGroup,
}

impl ShotGpuCache {
    pub fn build(
        device: &wgpu::Device,
        pipelines: &DioramaPipelines,
        shot: &ResolvedShot,
        shadow_view: &wgpu::TextureView,
    ) -> Self {
        let floor_mesh = GpuMesh::floor_plane(
            device,
            shot.room_half_extent[0] * 3.0,
            shot.room_half_extent[1] * 3.0,
        );
        let node_meshes: Vec<GpuMesh> = shot
            .nodes_3d
            .iter()
            .map(|n| GpuMesh::from_shape(device, &n.shape))
            .collect();

        // 0 = floor + 1..=N = nodes
        let total_models = 1 + shot.nodes_3d.len();
        let mut model_buffers = Vec::with_capacity(total_models);
        let mut model_bind_groups = Vec::with_capacity(total_models);
        for _ in 0..total_models {
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Model Uniform"),
                size: std::mem::size_of::<ModelUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Model BG"),
                layout: &pipelines.model_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buf.as_entire_binding(),
                }],
            });
            model_buffers.push(buf);
            model_bind_groups.push(bg);
        }

        let light_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Light Uniform"),
            size: std::mem::size_of::<LightUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let light_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Light BG"),
            layout: &pipelines.light_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: light_buf.as_entire_binding(),
            }],
        });

        let frame_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Frame Uniform"),
            size: std::mem::size_of::<FrameUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let frame_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Frame BG"),
            layout: &pipelines.frame_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: frame_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&pipelines.shadow_sampler),
                },
            ],
        });

        Self {
            floor_mesh,
            node_meshes,
            model_buffers,
            model_bind_groups,
            light_buf,
            light_bg,
            frame_buf,
            frame_bg,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn encode_diorama_passes(
    queue: &wgpu::Queue,
    encoder: &mut wgpu::CommandEncoder,
    pipelines: &DioramaPipelines,
    cache: &ShotGpuCache,
    post_bg: &wgpu::BindGroup,
    shadow_view: &wgpu::TextureView,
    hdr_view: &wgpu::TextureView,
    id_3d_view: &wgpu::TextureView,
    depth_view: &wgpu::TextureView,
    beauty_view: &wgpu::TextureView,
    shot: &ResolvedShot,
    width: u32,
    height: u32,
    time_ms: u64,
) -> anyhow::Result<()> {
    let u = director_ir::eval_timeline_progress(shot.start_ms, shot.end_ms, time_ms);
    let cam = eval_camera_at(&shot.camera_ir, &shot.nodes_3d, width as f32 / height as f32, u)?;

    let light_dir = Vec3::from_array(shot.key_light_dir).normalize();
    let light_pos = light_dir * 16.0;
    let light_view = glam::camera::rh::view::look_at_mat4(light_pos, Vec3::ZERO, Vec3::Y);
    let light_proj = glam::camera::rh::proj::directx::orthographic(-9.0, 9.0, -9.0, 9.0, 0.5, 40.0);
    let light_vp = light_proj * light_view;

    queue.write_buffer(
        &cache.light_buf,
        0,
        bytemuck::bytes_of(&LightUniform {
            light_view_proj: light_vp.to_cols_array_2d(),
        }),
    );

    queue.write_buffer(
        &cache.frame_buf,
        0,
        bytemuck::bytes_of(&FrameUniform {
            view_proj: cam.view_proj.to_cols_array_2d(),
            light_view_proj: light_vp.to_cols_array_2d(),
            camera_pos: [cam.eye.x, cam.eye.y, cam.eye.z, 1.0],
            key_light_dir: [light_dir.x, light_dir.y, light_dir.z, 0.0],
            bg_color: shot.background_linear,
        }),
    );

    // Update floor uniform (index 0, node_id = 0)
    queue.write_buffer(
        &cache.model_buffers[0],
        0,
        bytemuck::bytes_of(&ModelUniform {
            model: Mat4::IDENTITY.to_cols_array_2d(),
            normal_mat: Mat4::IDENTITY.to_cols_array_2d(),
            base_color: shot.floor_linear,
            emissive_grain: [0.0, 0.0, 0.0, 0.03],
            node_id: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }),
    );

    // Update node uniforms (index 1..=N)
    for (idx, node) in shot.nodes_3d.iter().enumerate() {
        let model = node_world_matrix(node, time_ms);
        let normal_mat = model.inverse().transpose();
        queue.write_buffer(
            &cache.model_buffers[idx + 1],
            0,
            bytemuck::bytes_of(&ModelUniform {
                model: model.to_cols_array_2d(),
                normal_mat: normal_mat.to_cols_array_2d(),
                base_color: node.base_color_linear,
                emissive_grain: [
                    node.emissive_linear[0],
                    node.emissive_linear[1],
                    node.emissive_linear[2],
                    node.paper_grain,
                ],
                node_id: node.dense_id,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            }),
        );
    }

    // Pass 1: Shadow Map
    {
        let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Shadow Pass"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: shadow_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rpass.set_pipeline(&pipelines.shadow_pipeline);
        rpass.set_bind_group(0, &cache.light_bg, &[]);
        for (idx, mesh) in cache.node_meshes.iter().enumerate() {
            rpass.set_bind_group(1, &cache.model_bind_groups[idx + 1], &[]);
            rpass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
            rpass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            rpass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }
    }

    // Pass 2: Diorama Main + 3D Object-ID MRT
    {
        let bg = shot.background_linear;
        let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Diorama MRT Pass"),
            color_attachments: &[
                Some(wgpu::RenderPassColorAttachment {
                    view: hdr_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: bg[0] as f64,
                            g: bg[1] as f64,
                            b: bg[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                }),
                Some(wgpu::RenderPassColorAttachment {
                    view: id_3d_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                }),
            ],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rpass.set_pipeline(&pipelines.diorama_pipeline);
        rpass.set_bind_group(0, &cache.frame_bg, &[]);

        // Floor
        rpass.set_bind_group(1, &cache.model_bind_groups[0], &[]);
        rpass.set_vertex_buffer(0, cache.floor_mesh.vertex_buffer.slice(..));
        rpass.set_index_buffer(cache.floor_mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        rpass.draw_indexed(0..cache.floor_mesh.index_count, 0, 0..1);

        // Props & Hero
        for (idx, mesh) in cache.node_meshes.iter().enumerate() {
            rpass.set_bind_group(1, &cache.model_bind_groups[idx + 1], &[]);
            rpass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
            rpass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            rpass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }
    }

    // Pass 3: ACES Filmic Tone Map + Linear->sRGB into beauty_underlay_tex
    {
        let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Post ACES Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: beauty_view,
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
        rpass.set_pipeline(&pipelines.post_pipeline);
        rpass.set_bind_group(0, post_bg, &[]);
        rpass.draw(0..3, 0..1);
    }

    Ok(())
}
