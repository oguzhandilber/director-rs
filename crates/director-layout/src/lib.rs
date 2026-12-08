pub mod camera;
pub mod solver_2d;
pub mod solver_3d;

use director_ir::{
    CameraIr, CueMotion, Overlay2dIr, PrimitiveShape, SceneIr, ShotIr, TimeAnchor,
    curve::curve_duration_sec, eval_curve,
};
use glam::{Mat4, Quat, Vec3};
use serde::Serialize;
use std::collections::HashMap;
use thiserror::Error;

pub use camera::{CameraState, eval_camera_at};
pub use solver_2d::{OverlayKind2d, ResolvedOverlay2d, ResolvedRect, solve_overlays_2d};
pub use solver_3d::ResolvedNode3d;

#[derive(Debug, Error)]
pub enum LayoutError {
    #[error("Unknown node id referenced in '{source_id}': '{target_id}'")]
    MissingNode {
        source_id: String,
        target_id: String,
    },
    #[error("Cycle detected in 3D spatial relations involving '{0}'")]
    RelationCycle(String),
    #[error("Spatial crowding in shot '{shot_id}': '{a}' and '{b}' still overlap after separation")]
    SpatialCrowding {
        shot_id: String,
        a: String,
        b: String,
    },
    #[error("Camera sightline blocked in shot '{shot_id}' by '{blocker_id}'")]
    CameraSightlineBlocked { shot_id: String, blocker_id: String },
    #[error("Invalid color token/hex: {0}")]
    InvalidColor(String),
    #[error("Invalid time anchor reference '{0}'")]
    InvalidAnchor(String),
    #[error("2D Taffy layout error: {0}")]
    Taffy(String),
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolvedShot {
    pub id: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub background_linear: [f32; 4],
    pub floor_linear: [f32; 4],
    pub room_half_extent: [f32; 2],
    pub key_light_dir: [f32; 3],
    pub nodes_3d: Vec<ResolvedNode3d>,
    pub camera_ir: CameraIr,
    pub overlays_2d: Vec<ResolvedOverlay2d>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolvedScene {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub shots: Vec<ResolvedShot>,
}

pub fn solve_scene(scene: &SceneIr) -> Result<ResolvedScene, LayoutError> {
    let (width, height) = scene.canvas.dimensions();
    let fps = scene.canvas.fps_u32();
    let mut resolved_shots = Vec::with_capacity(scene.shots.len());

    for shot in &scene.shots {
        resolved_shots.push(solve_shot(scene, shot, width, height)?);
    }

    Ok(ResolvedScene {
        width,
        height,
        fps,
        shots: resolved_shots,
    })
}

pub fn solve_shot(
    scene: &SceneIr,
    shot: &ShotIr,
    width: u32,
    height: u32,
) -> Result<ResolvedShot, LayoutError> {
    let cue_map = build_cue_map(shot)?;
    let start_ms = resolve_anchor_ms(&shot.start, &cue_map, 0)?;
    let end_ms = resolve_anchor_ms(&shot.end, &cue_map, start_ms)?;

    let background_linear = scene
        .theme
        .resolve_linear(&shot.environment.background)
        .map_err(LayoutError::InvalidColor)?;
    let floor_linear = scene
        .theme
        .resolve_linear(&shot.environment.floor_color)
        .map_err(LayoutError::InvalidColor)?;

    let az = shot.environment.key_light_azimuth_deg.to_radians();
    let el = shot.environment.key_light_elevation_deg.to_radians();
    let key_light_dir = Vec3::new(el.cos() * az.sin(), el.sin(), el.cos() * az.cos()).normalize();

    let mut nodes_3d = solver_3d::solve_nodes_3d(scene, shot)?;
    // Apply initial camera look-at for FacingConstraint::LookAtCamera using static framing
    let cam_initial = camera::eval_camera_at(
        &shot.camera,
        &nodes_3d,
        width as f32 / height as f32,
        0.0,
    )?;
    for node in &mut nodes_3d {
        if let Some(director_ir::FacingConstraint::LookAtCamera) = node.facing {
            let dir = cam_initial.eye - node.position;
            let yaw = dir.x.atan2(dir.z);
            node.rotation = Quat::from_rotation_y(yaw);
        }
    }

    // Verify camera sightline at start, mid, and end
    let aspect = width as f32 / height as f32;
    for u in [0.0_f32, 0.5, 1.0] {
        let cam = camera::eval_camera_at(&shot.camera, &nodes_3d, aspect, u)?;
        if let Some(blocker) = camera::check_sightline(&cam, &nodes_3d, &shot.camera.target_nodes) {
            return Err(LayoutError::CameraSightlineBlocked {
                shot_id: shot.id.clone(),
                blocker_id: blocker,
            });
        }
    }

    let overlays_2d = solver_2d::solve_overlays_2d(scene, shot, &cue_map, start_ms, width, height)?;

    Ok(ResolvedShot {
        id: shot.id.clone(),
        start_ms,
        end_ms,
        background_linear,
        floor_linear,
        room_half_extent: shot.environment.room_half_extent,
        key_light_dir: key_light_dir.to_array(),
        nodes_3d,
        camera_ir: shot.camera.clone(),
        overlays_2d,
    })
}

fn build_cue_map(shot: &ShotIr) -> Result<HashMap<String, (u64, u64)>, LayoutError> {
    let mut cues: HashMap<String, (u64, u64)> = HashMap::new();
    let mut pending: Vec<(String, CueMotion)> = Vec::new();

    for n in &shot.nodes_3d {
        if let Some(c) = &n.enter {
            pending.push((n.id.clone(), c.clone()));
        }
    }
    for o in &shot.overlays_2d {
        match o {
            Overlay2dIr::PaperCard { id, enter: Some(c), .. }
            | Overlay2dIr::LowerThird { id, enter: Some(c), .. }
            | Overlay2dIr::Caption { id, enter: Some(c), .. } => {
                pending.push((id.clone(), c.clone()));
            }
            _ => {}
        }
    }

    // Iteratively resolve RelativeTo chains
    for _ in 0..8 {
        if pending.is_empty() {
            break;
        }
        let mut next = Vec::new();
        for (id, cue) in pending {
            if let Ok(ms) = resolve_anchor_ms(&cue.at, &cues, 0) {
                let dur = (curve_duration_sec(&cue.curve) * 1000.0).round() as u64;
                cues.insert(id, (ms, ms + dur));
            } else {
                next.push((id, cue));
            }
        }
        pending = next;
    }

    if let Some((id, _)) = pending.first() {
        return Err(LayoutError::InvalidAnchor(id.clone()));
    }
    Ok(cues)
}

pub fn resolve_anchor_ms(
    anchor: &TimeAnchor,
    cues: &HashMap<String, (u64, u64)>,
    default_start_ms: u64,
) -> Result<u64, LayoutError> {
    match anchor {
        TimeAnchor::AtMs { ms } => Ok(*ms),
        TimeAnchor::RelativeTo {
            node_id,
            edge,
            offset_ms,
        } => {
            let (s, e) = cues
                .get(node_id)
                .ok_or_else(|| LayoutError::InvalidAnchor(node_id.clone()))?;
            let base = match edge {
                director_ir::LifecycleEdge::EnterStart | director_ir::LifecycleEdge::ExitStart => *s,
                director_ir::LifecycleEdge::EnterEnd | director_ir::LifecycleEdge::ExitEnd => *e,
            };
            let shifted = (base as i64 + *offset_ms as i64).max(default_start_ms as i64);
            Ok(shifted as u64)
        }
    }
}

pub fn shape_half_extents(shape: &PrimitiveShape) -> Vec3 {
    match shape {
        PrimitiveShape::Box { size } => Vec3::new(size[0] * 0.5, size[1] * 0.5, size[2] * 0.5),
        PrimitiveShape::Cylinder { radius, height, .. } => Vec3::new(*radius, *height * 0.5, *radius),
        PrimitiveShape::Sphere { radius } => Vec3::splat(*radius),
        PrimitiveShape::Plane { size } => Vec3::new(size[0] * 0.5, 0.01, size[1] * 0.5),
    }
}

pub fn eval_node_enter_scale(node: &ResolvedNode3d, time_ms: u64) -> f32 {
    let Some(enter) = &node.enter_resolved else {
        return 1.0;
    };
    if time_ms <= enter.start_ms {
        return 0.0;
    }
    let elapsed = (time_ms - enter.start_ms) as f32 / 1000.0;
    eval_curve(&enter.curve, elapsed).max(0.0)
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolvedCue {
    pub start_ms: u64,
    pub curve: director_ir::MotionCurve,
}

pub fn node_world_matrix(node: &ResolvedNode3d, time_ms: u64) -> Mat4 {
    let scale = eval_node_enter_scale(node, time_ms);
    Mat4::from_scale_rotation_translation(Vec3::splat(scale.max(0.0001)), node.rotation, node.position)
}
