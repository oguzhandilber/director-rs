struct NodeStats {
    visible_3d_pixels: atomic<u32>,
    occluded_by_2d_pixels: atomic<u32>,
    edge_clipped_pixels: atomic<u32>,
    screen_min_x: atomic<u32>,
    screen_min_y: atomic<u32>,
    screen_max_x: atomic<u32>,
    screen_max_y: atomic<u32>,
    bg_min_lum_fp: atomic<u32>,
    bg_max_lum_fp: atomic<u32>,
    bg_pixel_count: atomic<u32>,
};

struct TextMeta {
    parent_card_surface: vec4<f32>, // sRGB + alpha (0 if bare text over 3D scene)
};

@group(0) @binding(0) var id_3d_tex: texture_2d<u32>;
@group(0) @binding(1) var id_2d_tex: texture_2d<u32>;
@group(0) @binding(2) var depth_3d_tex: texture_depth_2d;
@group(0) @binding(3) var beauty_underlay_tex: texture_2d<f32>;
@group(0) @binding(4) var<storage, read_write> stats: array<NodeStats>;
@group(0) @binding(5) var<uniform> text_meta: array<TextMeta, 64>;

fn srgb_to_linear(c: f32) -> f32 {
    if (c <= 0.04045) {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn wcag_relative_luminance(rgb: vec3<f32>) -> f32 {
    let r = srgb_to_linear(rgb.r);
    let g = srgb_to_linear(rgb.g);
    let b = srgb_to_linear(rgb.b);
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(id_3d_tex);
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }

    let coords = vec2<i32>(i32(gid.x), i32(gid.y));
    let id_3d = textureLoad(id_3d_tex, coords, 0).r;
    let id_2d_packed = textureLoad(id_2d_tex, coords, 0).r;
    let id_2d = id_2d_packed & 0x00FFFFFFu;
    let role_2d = id_2d_packed >> 24u;
    let _depth = textureLoad(depth_3d_tex, coords, 0);

    let on_border = (gid.x == 0u || gid.y == 0u || gid.x == dims.x - 1u || gid.y == dims.y - 1u);

    if (id_3d > 0u && id_3d < 128u) {
        atomicAdd(&stats[id_3d].visible_3d_pixels, 1u);
        atomicMin(&stats[id_3d].screen_min_x, gid.x);
        atomicMin(&stats[id_3d].screen_min_y, gid.y);
        atomicMax(&stats[id_3d].screen_max_x, gid.x);
        atomicMax(&stats[id_3d].screen_max_y, gid.y);

        if (on_border) {
            atomicAdd(&stats[id_3d].edge_clipped_pixels, 1u);
        }
        if (id_2d > 0u) {
            atomicAdd(&stats[id_3d].occluded_by_2d_pixels, 1u);
        }
    }

    if (id_2d > 0u && id_2d < 64u && role_2d == 2u) {
        let scene_bg = textureLoad(beauty_underlay_tex, coords, 0).rgb;
        let card_bg = text_meta[id_2d].parent_card_surface;
        let effective_bg = card_bg.rgb * card_bg.a + scene_bg * (1.0 - card_bg.a);
        let lum_fp = u32(clamp(wcag_relative_luminance(effective_bg), 0.0, 1.0) * 1000000.0);
        atomicMin(&stats[id_2d].bg_min_lum_fp, lum_fp);
        atomicMax(&stats[id_2d].bg_max_lum_fp, lum_fp);
        atomicAdd(&stats[id_2d].bg_pixel_count, 1u);
    }
}
