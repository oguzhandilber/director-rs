struct QuadUniform {
    rect_px: vec4<f32>,    // x, y, w, h
    canvas_px: vec2<f32>,  // canvas_w, canvas_h
    packed_id: u32,
    _pad: u32,
};

@group(0) @binding(0) var<uniform> q: QuadUniform;

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    var corner = vec2<f32>(0.0, 0.0);
    if (idx == 1u || idx == 4u) {
        corner = vec2<f32>(1.0, 0.0);
    } else if (idx == 2u || idx == 3u) {
        corner = vec2<f32>(0.0, 1.0);
    } else if (idx == 5u) {
        corner = vec2<f32>(1.0, 1.0);
    }

    let px = q.rect_px.xy + corner * q.rect_px.zw;
    let ndc_x = (px.x / q.canvas_px.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (px.y / q.canvas_px.y) * 2.0;
    return vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) u32 {
    return q.packed_id;
}
