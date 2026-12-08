struct FrameUniform {
    view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    key_light_dir: vec4<f32>,
    bg_color: vec4<f32>,
};

struct ModelUniform {
    model: mat4x4<f32>,
    normal_mat: mat4x4<f32>,
    base_color: vec4<f32>,
    emissive_grain: vec4<f32>, // xyz = emissive, w = paper_grain
    node_id: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
};

@group(0) @binding(0) var<uniform> frame_u: FrameUniform;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;

@group(1) @binding(0) var<uniform> model_u: ModelUniform;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) shadow_pos: vec4<f32>,
};

@vertex
fn vs_main(v: VsIn) -> VsOut {
    let wp = model_u.model * vec4<f32>(v.pos, 1.0);
    let wn = normalize((model_u.normal_mat * vec4<f32>(v.normal, 0.0)).xyz);
    var out: VsOut;
    out.clip_pos = frame_u.view_proj * wp;
    out.world_pos = wp.xyz;
    out.world_normal = wn;
    out.shadow_pos = frame_u.light_view_proj * wp;
    return out;
}

const POISSON_16: array<vec2<f32>, 16> = array<vec2<f32>, 16>(
    vec2(-0.94201624, -0.39906216), vec2( 0.94558609, -0.76890725),
    vec2(-0.09418410, -0.92938870), vec2( 0.34495938,  0.29387760),
    vec2(-0.91588581,  0.45771432), vec2(-0.81544232, -0.87912464),
    vec2(-0.38277543,  0.27676845), vec2( 0.97484398,  0.75648379),
    vec2( 0.44323325, -0.97511554), vec2( 0.53742981, -0.47373420),
    vec2(-0.26496911, -0.41893023), vec2( 0.79197514,  0.19090188),
    vec2(-0.24188840,  0.99706507), vec2(-0.81409955,  0.91437590),
    vec2( 0.19984126,  0.78641367), vec2( 0.14383161, -0.14100790)
);

fn sample_pcf_soft(shadow_pos: vec4<f32>) -> f32 {
    let proj = shadow_pos.xyz / max(shadow_pos.w, 0.0001);
    // WebGPU/DirectX NDC: X in [-1,1], Y in [-1,1] (Y-up -> texture UV Y-down), Z in [0,1]
    let uv = vec2<f32>(proj.x * 0.5 + 0.5, 0.5 - proj.y * 0.5);
    let receiver_z = proj.z;
    let in_bounds = uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0 && receiver_z >= 0.0 && receiver_z <= 1.0;

    let filter_radius_uv = 0.0022;
    var sum = 0.0;
    for (var i = 0; i < 16; i++) {
        let offset = POISSON_16[i] * filter_radius_uv;
        sum += textureSampleCompare(shadow_map, shadow_sampler, clamp(uv + offset, vec2(0.0), vec2(1.0)), receiver_z - 0.0006);
    }
    return select(1.0, sum / 16.0, in_bounds);
}

fn paper_grain_hash(p: vec2<f32>) -> f32 {
    let p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    let p3_dot = p3 + dot(p3, p3.yzx + 33.33);
    return fract((p3_dot.x + p3_dot.y) * p3_dot.z);
}

struct FsOut {
    @location(0) hdr_color: vec4<f32>,
    @location(1) id_3d: u32,
};

@fragment
fn fs_main(in: VsOut) -> FsOut {
    let n = normalize(in.world_normal);
    let l = normalize(frame_u.key_light_dir.xyz);
    let v = normalize(frame_u.camera_pos.xyz - in.world_pos);
    let shadow = sample_pcf_soft(in.shadow_pos);

    // Wrapped cel lighting tuned for miniature paper/clay diorama look
    let ndotl = dot(n, l);
    let cel_band = smoothstep(-0.10, 0.14, ndotl) * 0.65 + smoothstep(0.32, 0.58, ndotl) * 0.35;
    let lit = cel_band * shadow;

    let key_color = vec3<f32>(1.22, 1.12, 0.98);
    let sky_fill = vec3<f32>(0.26, 0.31, 0.42);
    let bounce_fill = vec3<f32>(0.10, 0.08, 0.07) * max(-n.y * 0.5 + 0.5, 0.0);

    // Subtle procedural paper fiber micro-grain (multiplicative so dark surfaces stay velvety)
    let grain = (paper_grain_hash(floor((in.world_pos.xz + in.world_pos.y * 0.37) * 160.0)) - 0.5) * model_u.emissive_grain.w * 2.5;
    let rim = pow(1.0 - max(dot(n, v), 0.0), 4.0) * 0.16 * (0.35 + 0.65 * shadow);

    let albedo = clamp(model_u.base_color.rgb * (1.0 + grain), vec3<f32>(0.0), vec3<f32>(1.0));
    let lit_color = albedo * (key_color * lit + sky_fill + bounce_fill) + vec3<f32>(rim) + model_u.emissive_grain.xyz;

    // Gentle distance fog blending floor edge cleanly into backdrop
    let dist = length(frame_u.camera_pos.xyz - in.world_pos);
    let fog_t = smoothstep(14.0, 32.0, dist) * 0.65;
    let final_hdr = mix(lit_color, frame_u.bg_color.rgb, fog_t);

    var out: FsOut;
    out.hdr_color = vec4<f32>(final_hdr, 1.0);
    out.id_3d = model_u.node_id;
    return out;
}
