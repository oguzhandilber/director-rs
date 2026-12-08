use bytemuck::{Pod, Zeroable};
use director_ir::PrimitiveShape;
use std::f32::consts::TAU;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

impl Vertex {
    pub fn desc() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 24,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x2,
                },
            ],
        }
    }
}

pub struct GpuMesh {
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub index_count: u32,
}

impl GpuMesh {
    pub fn from_shape(device: &wgpu::Device, shape: &PrimitiveShape) -> Self {
        let (verts, indices) = match shape {
            PrimitiveShape::Box { size } => build_box(size[0], size[1], size[2]),
            PrimitiveShape::Cylinder {
                radius,
                height,
                segments,
            } => build_cylinder(*radius, *height, (*segments).max(8)),
            PrimitiveShape::Sphere { radius } => build_sphere(*radius, 24, 16),
            PrimitiveShape::Plane { size } => build_plane(size[0], size[1]),
        };

        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Mesh VB"),
            contents: bytemuck::cast_slice(&verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Mesh IB"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        Self {
            vertex_buffer,
            index_buffer,
            index_count: indices.len() as u32,
        }
    }

    pub fn floor_plane(device: &wgpu::Device, width: f32, depth: f32) -> Self {
        let (verts, indices) = build_plane(width, depth);
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Floor VB"),
            contents: bytemuck::cast_slice(&verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Floor IB"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        Self {
            vertex_buffer,
            index_buffer,
            index_count: indices.len() as u32,
        }
    }
}

fn build_plane(w: f32, d: f32) -> (Vec<Vertex>, Vec<u32>) {
    let hw = w * 0.5;
    let hd = d * 0.5;
    let n = [0.0, 1.0, 0.0];
    let verts = vec![
        Vertex { pos: [-hw, 0.0, hd], normal: n, uv: [0.0, 1.0] },
        Vertex { pos: [hw, 0.0, hd], normal: n, uv: [1.0, 1.0] },
        Vertex { pos: [hw, 0.0, -hd], normal: n, uv: [1.0, 0.0] },
        Vertex { pos: [-hw, 0.0, -hd], normal: n, uv: [0.0, 0.0] },
    ];
    let indices = vec![0, 1, 2, 0, 2, 3];
    (verts, indices)
}

fn build_box(sx: f32, sy: f32, sz: f32) -> (Vec<Vertex>, Vec<u32>) {
    let hx = sx * 0.5;
    let hy = sy * 0.5;
    let hz = sz * 0.5;
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        ([0.0, 0.0, 1.0], [[-hx, -hy, hz], [hx, -hy, hz], [hx, hy, hz], [-hx, hy, hz]]),
        ([0.0, 0.0, -1.0], [[hx, -hy, -hz], [-hx, -hy, -hz], [-hx, hy, -hz], [hx, hy, -hz]]),
        ([1.0, 0.0, 0.0], [[hx, -hy, hz], [hx, -hy, -hz], [hx, hy, -hz], [hx, hy, hz]]),
        ([-1.0, 0.0, 0.0], [[-hx, -hy, -hz], [-hx, -hy, hz], [-hx, hy, hz], [-hx, hy, -hz]]),
        ([0.0, 1.0, 0.0], [[-hx, hy, hz], [hx, hy, hz], [hx, hy, -hz], [-hx, hy, -hz]]),
        ([0.0, -1.0, 0.0], [[-hx, -hy, -hz], [hx, -hy, -hz], [hx, -hy, hz], [-hx, -hy, hz]]),
    ];
    let mut verts = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);
    for (f_idx, (n, pts)) in faces.iter().enumerate() {
        let base = (f_idx * 4) as u32;
        let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        for i in 0..4 {
            verts.push(Vertex {
                pos: pts[i],
                normal: *n,
                uv: uvs[i],
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (verts, indices)
}

fn build_cylinder(radius: f32, height: f32, segments: u32) -> (Vec<Vertex>, Vec<u32>) {
    let hy = height * 0.5;
    let mut verts = Vec::new();
    let mut indices = Vec::new();

    // Side ring
    for i in 0..=segments {
        let u = i as f32 / segments as f32;
        let ang = u * TAU;
        let (s, c) = ang.sin_cos();
        let n = [c, 0.0, s];
        verts.push(Vertex {
            pos: [radius * c, -hy, radius * s],
            normal: n,
            uv: [u, 1.0],
        });
        verts.push(Vertex {
            pos: [radius * c, hy, radius * s],
            normal: n,
            uv: [u, 0.0],
        });
    }
    for i in 0..segments {
        let base = i * 2;
        indices.extend_from_slice(&[base, base + 2, base + 3, base, base + 3, base + 1]);
    }

    // Top cap
    let top_center = verts.len() as u32;
    verts.push(Vertex {
        pos: [0.0, hy, 0.0],
        normal: [0.0, 1.0, 0.0],
        uv: [0.5, 0.5],
    });
    for i in 0..=segments {
        let ang = (i as f32 / segments as f32) * TAU;
        let (s, c) = ang.sin_cos();
        verts.push(Vertex {
            pos: [radius * c, hy, radius * s],
            normal: [0.0, 1.0, 0.0],
            uv: [0.5 + 0.5 * c, 0.5 + 0.5 * s],
        });
    }
    for i in 0..segments {
        indices.extend_from_slice(&[top_center, top_center + 1 + i + 1, top_center + 1 + i]);
    }

    // Bottom cap
    let bot_center = verts.len() as u32;
    verts.push(Vertex {
        pos: [0.0, -hy, 0.0],
        normal: [0.0, -1.0, 0.0],
        uv: [0.5, 0.5],
    });
    for i in 0..=segments {
        let ang = (i as f32 / segments as f32) * TAU;
        let (s, c) = ang.sin_cos();
        verts.push(Vertex {
            pos: [radius * c, -hy, radius * s],
            normal: [0.0, -1.0, 0.0],
            uv: [0.5 + 0.5 * c, 0.5 + 0.5 * s],
        });
    }
    for i in 0..segments {
        indices.extend_from_slice(&[bot_center, bot_center + 1 + i, bot_center + 1 + i + 1]);
    }

    (verts, indices)
}

fn build_sphere(radius: f32, sectors: u32, stacks: u32) -> (Vec<Vertex>, Vec<u32>) {
    let mut verts = Vec::new();
    let mut indices = Vec::new();

    for st in 0..=stacks {
        let v = st as f32 / stacks as f32;
        let phi = v * std::f32::consts::PI;
        let (sin_p, cos_p) = phi.sin_cos();

        for se in 0..=sectors {
            let u = se as f32 / sectors as f32;
            let theta = u * TAU;
            let (sin_t, cos_t) = theta.sin_cos();
            let nx = sin_p * cos_t;
            let ny = cos_p;
            let nz = sin_p * sin_t;
            verts.push(Vertex {
                pos: [radius * nx, radius * ny, radius * nz],
                normal: [nx, ny, nz],
                uv: [u, v],
            });
        }
    }

    let stride = sectors + 1;
    for st in 0..stacks {
        for se in 0..sectors {
            let i0 = st * stride + se;
            let i1 = i0 + stride;
            indices.extend_from_slice(&[i0, i1, i0 + 1, i0 + 1, i1, i1 + 1]);
        }
    }

    (verts, indices)
}
