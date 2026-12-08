@group(0) @binding(0) var beauty_tex: texture_2d<f32>;
@group(0) @binding(1) var overlay_tex: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var out: VsOut;
    let x = f32(i32(idx) & 1) * 4.0 - 1.0;
    let y = f32(i32(idx >> 1u) & 1) * 4.0 - 1.0;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let dims = vec2<i32>(textureDimensions(beauty_tex));
    let px = clamp(vec2<i32>(in.uv * vec2<f32>(dims)), vec2<i32>(0), dims - vec2<i32>(1));
    let bg = textureLoad(beauty_tex, px, 0).rgb;
    let fg = textureLoad(overlay_tex, px, 0);
    // Vello writes premultiplied RGBA into Rgba8Unorm
    let rgb = fg.rgb + bg * (1.0 - fg.a);
    return vec4<f32>(rgb, 1.0);
}
