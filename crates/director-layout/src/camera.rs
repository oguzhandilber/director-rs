use crate::{LayoutError, ResolvedNode3d};
use director_ir::{CameraIr, CameraRecipe};
use glam::{Mat4, Vec3};
use parry3d::math::{Pose, Vector};
use parry3d::query::{Ray, RayCast};
use parry3d::shape::Cuboid;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct CameraState {
    pub eye: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub fov_y_rad: f32,
    pub view: Mat4,
    pub proj: Mat4,
    pub view_proj: Mat4,
}

/// Evaluates analytical auto-framed camera state at normalized shot progress `u` in `[0.0, 1.0]`.
pub fn eval_camera_at(
    cam: &CameraIr,
    nodes: &[ResolvedNode3d],
    aspect: f32,
    u: f32,
) -> Result<CameraState, LayoutError> {
    let u = u.clamp(0.0, 1.0);

    // Compute union AABB of target nodes (fallback to all hero nodes or origin)
    let mut min_pt = Vec3::splat(f32::MAX);
    let mut max_pt = Vec3::splat(f32::MIN);
    let mut count = 0usize;

    for node in nodes {
        let targeted = cam.target_nodes.iter().any(|id| id == &node.id);
        if targeted {
            min_pt = min_pt.min(node.position - node.half_extents);
            max_pt = max_pt.max(node.position + node.half_extents);
            count += 1;
        }
    }

    if count == 0 {
        if let Some(first) = nodes.first() {
            min_pt = first.position - first.half_extents;
            max_pt = first.position + first.half_extents;
        } else {
            min_pt = Vec3::splat(-0.5);
            max_pt = Vec3::splat(0.5);
        }
    }

    let center = (min_pt + max_pt) * 0.5;
    let radius = ((max_pt - min_pt) * 0.5).length().max(0.5);

    let fov_y = cam.fov_y_deg.clamp(10.0, 90.0).to_radians();
    let half_v = fov_y * 0.5;
    let half_h = (aspect * half_v.tan()).atan();

    let fill = cam.fill_ratio.clamp(0.2, 0.9);
    let base_dist = (radius / (half_v.sin() * fill))
        .max(radius / (half_h.sin() * fill))
        * cam.shot_size.multiplier();

    let (az_deg, dist) = match cam.recipe {
        CameraRecipe::Static => (cam.azimuth_deg, base_dist),
        CameraRecipe::DollyIn => {
            let frac = cam.motion_amount.clamp(-0.4, 0.45);
            (cam.azimuth_deg, base_dist * (1.0 - frac * u))
        }
        CameraRecipe::Orbit => {
            let sweep = cam.motion_amount * 45.0;
            (cam.azimuth_deg + sweep * (u - 0.5), base_dist)
        }
    };

    let az = az_deg.to_radians();
    let el = cam.elevation_deg.clamp(2.0, 80.0).to_radians();

    let orbit_dir = Vec3::new(el.cos() * az.sin(), el.sin(), el.cos() * az.cos()).normalize();
    let base_eye = center + orbit_dir * dist;

    // Apply rule-of-thirds screen_bias shift along camera right/up axes
    let forward = (center - base_eye).normalize();
    let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
    let cam_up = right.cross(forward).normalize();

    let frustum_h = 2.0 * dist * half_v.tan();
    let frustum_w = frustum_h * aspect;
    // Negative screen_bias[0] shifts look-at target RIGHT, placing the hero in the LEFT region
    // so a right-side 2D card does not overlap the subject.
    let target_shift =
        right * (-cam.screen_bias[0] * frustum_w * 0.5) + cam_up * (-cam.screen_bias[1] * frustum_h * 0.5);
    let target = center + target_shift;
    let eye = base_eye + target_shift * 0.35;

    let view = glam::camera::rh::view::look_at_mat4(eye, target, Vec3::Y);
    let proj = glam::camera::rh::proj::directx::perspective(fov_y, aspect, 0.1, 120.0);
    let view_proj = proj * view;

    Ok(CameraState {
        eye,
        target,
        up: Vec3::Y,
        fov_y_rad: fov_y,
        view,
        proj,
        view_proj,
    })
}

/// Checks if a non-target 3D prop blocks the sightline between camera eye and target center.
pub fn check_sightline(
    cam: &CameraState,
    nodes: &[ResolvedNode3d],
    target_nodes: &[String],
) -> Option<String> {
    let dir_vec = cam.target - cam.eye;
    let max_dist = dir_vec.length();
    if max_dist < 1e-3 {
        return None;
    }
    let ray = Ray::new(
        Vector::new(cam.eye.x, cam.eye.y, cam.eye.z),
        Vector::new(
            dir_vec.x / max_dist,
            dir_vec.y / max_dist,
            dir_vec.z / max_dist,
        ),
    );

    for node in nodes {
        if target_nodes.iter().any(|id| id == &node.id) {
            continue;
        }
        let pose = Pose::from_parts(
            Vector::new(node.position.x, node.position.y, node.position.z),
            parry3d::math::Rotation::from_xyzw(
                node.rotation.x,
                node.rotation.y,
                node.rotation.z,
                node.rotation.w,
            ),
        );
        let cuboid = Cuboid::new(Vector::new(
            node.half_extents.x,
            node.half_extents.y,
            node.half_extents.z,
        ));
        if let Some(toi) = cuboid.cast_ray(&pose, &ray, max_dist * 0.92, true) {
            if toi > 0.05 {
                return Some(node.id.clone());
            }
        }
    }
    None
}
