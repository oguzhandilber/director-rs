struct EncodeDims {
    width: u32,
    height: u32,
}

@group(0) @binding(0) var rgba_tex: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> nv12_out: array<u32>;
@group(0) @binding(2) var<uniform> dims: EncodeDims;

// BT.709 Limited-Range (Studio Swing: Y in [16, 235], UV in [16, 240])
// Input rgba_tex is Rgba8Unorm holding already sRGB-encoded values in [0, 1].
fn rgb_to_yuv_bt709_tv(rgb: vec3<f32>) -> vec3<u32> {
    let y  = 16.0  + ( 47.001 * rgb.r + 157.243 * rgb.g +  15.876 * rgb.b);
    let cb = 128.0 + (-25.765 * rgb.r -  86.197 * rgb.g + 111.962 * rgb.b);
    let cr = 128.0 + (111.962 * rgb.r - 101.677 * rgb.g -  10.285 * rgb.b);
    return vec3<u32>(
        clamp(u32(round(y)),  16u, 235u),
        clamp(u32(round(cb)), 16u, 240u),
        clamp(u32(round(cr)), 16u, 240u),
    );
}

// Each invocation processes a 4x2 pixel tile so both Y (4 bytes/row -> 1 u32)
// and UV (2 chroma pairs -> 1 u32) pack into 32-bit aligned writes with zero races.
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x0 = gid.x * 4u;
    let y0 = gid.y * 2u;
    if (x0 >= dims.width || y0 >= dims.height) {
        return;
    }

    let y_stride_u32 = dims.width / 4u;
    let uv_base_u32 = (dims.width * dims.height) / 4u;

    var y_row0 = 0u;
    var y_row1 = 0u;
    var uv0_sum = vec2<f32>(0.0, 0.0);
    var uv1_sum = vec2<f32>(0.0, 0.0);

    for (var dx = 0u; dx < 4u; dx++) {
        let px = i32(min(x0 + dx, dims.width - 1u));
        let py0 = i32(y0);
        let py1 = i32(min(y0 + 1u, dims.height - 1u));

        let c0 = textureLoad(rgba_tex, vec2<i32>(px, py0), 0).rgb;
        let c1 = textureLoad(rgba_tex, vec2<i32>(px, py1), 0).rgb;

        let yuv0 = rgb_to_yuv_bt709_tv(c0);
        let yuv1 = rgb_to_yuv_bt709_tv(c1);

        y_row0 |= (yuv0.x & 0xFFu) << (dx * 8u);
        y_row1 |= (yuv1.x & 0xFFu) << (dx * 8u);

        if (dx < 2u) {
            uv0_sum += vec2<f32>(f32(yuv0.y + yuv1.y), f32(yuv0.z + yuv1.z));
        } else {
            uv1_sum += vec2<f32>(f32(yuv0.y + yuv1.y), f32(yuv0.z + yuv1.z));
        }
    }

    nv12_out[y0 * y_stride_u32 + gid.x] = y_row0;
    if (y0 + 1u < dims.height) {
        nv12_out[(y0 + 1u) * y_stride_u32 + gid.x] = y_row1;
    }

    let u0 = u32(round(uv0_sum.x * 0.25)) & 0xFFu;
    let v0 = u32(round(uv0_sum.y * 0.25)) & 0xFFu;
    let u1 = u32(round(uv1_sum.x * 0.25)) & 0xFFu;
    let v1 = u32(round(uv1_sum.y * 0.25)) & 0xFFu;

    let uv_word = u0 | (v0 << 8u) | (u1 << 16u) | (v1 << 24u);
    nv12_out[uv_base_u32 + gid.y * y_stride_u32 + gid.x] = uv_word;
}
