struct LightUniform {
    light_view_proj: mat4x4<f32>,
};

struct ModelUniform {
    model: mat4x4<f32>,
    normal_mat: mat4x4<f32>,
    base_color: vec4<f32>,
    emissive_grain: vec4<f32>,
    node_id: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
};

@group(0) @binding(0) var<uniform> light_u: LightUniform;
@group(1) @binding(0) var<uniform> model_u: ModelUniform;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

@vertex
fn vs_main(v: VsIn) -> @builtin(position) vec4<f32> {
    let world_pos = model_u.model * vec4<f32>(v.pos, 1.0);
    return light_u.light_view_proj * world_pos;
}
