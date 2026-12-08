use crate::{LayoutError, ResolvedCue, shape_half_extents};
use director_ir::{
    FacingConstraint, MaterialSpec, PrimitiveShape, RelativeSide, RoomWall, SceneIr, ShotIr,
    SpatialRelation3D, SurfaceAlign,
};
use glam::{Quat, Vec3};
use parry3d::math::{Pose, Vector};
use parry3d::query::contact;
use parry3d::shape::Cuboid;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize)]
pub struct ResolvedNode3d {
    pub dense_id: u32,
    pub id: String,
    pub is_hero: bool,
    pub shape: PrimitiveShape,
    pub half_extents: Vec3,
    pub position: Vec3,
    pub rotation: Quat,
    pub base_color_linear: [f32; 4],
    pub emissive_linear: [f32; 3],
    pub paper_grain: f32,
    pub facing: Option<FacingConstraint>,
    pub enter_resolved: Option<ResolvedCue>,
}

pub fn solve_nodes_3d(scene: &SceneIr, shot: &ShotIr) -> Result<Vec<ResolvedNode3d>, LayoutError> {
    let mut idx_by_id: HashMap<&str, usize> = HashMap::new();
    for (i, n) in shot.nodes_3d.iter().enumerate() {
        idx_by_id.insert(n.id.as_str(), i);
    }

    // 1. Topological sort over spatial + facing dependencies
    let order = topo_sort(&shot.nodes_3d, &idx_by_id)?;
    let room_half = shot.environment.room_half_extent;

    let mut positions = vec![Vec3::ZERO; shot.nodes_3d.len()];
    let mut rotations = vec![Quat::IDENTITY; shot.nodes_3d.len()];
    let mut half_extents = vec![Vec3::ZERO; shot.nodes_3d.len()];
    let mut pinned_wall = vec![false; shot.nodes_3d.len()];
    let mut support_tier = vec![0usize; shot.nodes_3d.len()];

    for &i in &order {
        let node = &shot.nodes_3d[i];
        let he = shape_half_extents(&node.shape);
        half_extents[i] = he;

        match &node.placement {
            SpatialRelation3D::OnFloor { x, z } => {
                positions[i] = Vec3::new(*x, he.y, *z);
                support_tier[i] = 0;
            }
            SpatialRelation3D::AgainstWall {
                wall,
                margin,
                along_wall_offset,
            } => {
                pinned_wall[i] = true;
                support_tier[i] = 0;
                let (x, z, yaw) = match wall {
                    RoomWall::North => (
                        *along_wall_offset,
                        -room_half[1] + he.z + *margin,
                        0.0_f32,
                    ),
                    RoomWall::South => (
                        *along_wall_offset,
                        room_half[1] - he.z - *margin,
                        std::f32::consts::PI,
                    ),
                    RoomWall::East => (
                        room_half[0] - he.x - *margin,
                        *along_wall_offset,
                        -std::f32::consts::FRAC_PI_2,
                    ),
                    RoomWall::West => (
                        -room_half[0] + he.x + *margin,
                        *along_wall_offset,
                        std::f32::consts::FRAC_PI_2,
                    ),
                };
                positions[i] = Vec3::new(x, he.y, z);
                rotations[i] = Quat::from_rotation_y(yaw);
            }
            SpatialRelation3D::OnTopOf {
                target_id,
                align,
                margin,
            } => {
                let tidx = *idx_by_id
                    .get(target_id.as_str())
                    .ok_or_else(|| LayoutError::MissingNode {
                        source_id: node.id.clone(),
                        target_id: target_id.clone(),
                    })?;
                let tpos = positions[tidx];
                let the = half_extents[tidx];
                let (ox, oz) = match align {
                    SurfaceAlign::Center => (0.0, 0.0),
                    SurfaceAlign::FrontLeft => (-(the.x - he.x).max(0.0) * 0.6, (the.z - he.z).max(0.0) * 0.6),
                    SurfaceAlign::FrontRight => ((the.x - he.x).max(0.0) * 0.6, (the.z - he.z).max(0.0) * 0.6),
                    SurfaceAlign::BackLeft => (-(the.x - he.x).max(0.0) * 0.6, -(the.z - he.z).max(0.0) * 0.6),
                    SurfaceAlign::BackRight => ((the.x - he.x).max(0.0) * 0.6, -(the.z - he.z).max(0.0) * 0.6),
                };
                positions[i] = Vec3::new(tpos.x + ox, tpos.y + the.y + *margin + he.y, tpos.z + oz);
                support_tier[i] = support_tier[tidx] + 1;
            }
            SpatialRelation3D::NextTo {
                target_id,
                side,
                gap,
            } => {
                let tidx = *idx_by_id
                    .get(target_id.as_str())
                    .ok_or_else(|| LayoutError::MissingNode {
                        source_id: node.id.clone(),
                        target_id: target_id.clone(),
                    })?;
                let tpos = positions[tidx];
                let the = half_extents[tidx];
                let (dx, dz) = match side {
                    RelativeSide::Left => (-(the.x + he.x + *gap), 0.0),
                    RelativeSide::Right => (the.x + he.x + *gap, 0.0),
                    RelativeSide::Front => (0.0, the.z + he.z + *gap),
                    RelativeSide::Back => (0.0, -(the.z + he.z + *gap)),
                };
                positions[i] = Vec3::new(tpos.x + dx, he.y, tpos.z + dz);
                support_tier[i] = support_tier[tidx];
            }
        }
    }

    // 2. Facing resolution before OBB separation
    for &i in &order {
        if let Some(facing) = &shot.nodes_3d[i].facing {
            match facing {
                FacingConstraint::YawDegrees { degrees } => {
                    rotations[i] = Quat::from_rotation_y(degrees.to_radians());
                }
                FacingConstraint::LookAtNode { target_id } => {
                    let tidx = *idx_by_id.get(target_id.as_str()).ok_or_else(|| {
                        LayoutError::MissingNode {
                            source_id: shot.nodes_3d[i].id.clone(),
                            target_id: target_id.clone(),
                        }
                    })?;
                    let dir = positions[tidx] - positions[i];
                    let yaw = dir.x.atan2(dir.z);
                    rotations[i] = Quat::from_rotation_y(yaw);
                }
                FacingConstraint::LookAtCamera => {}
            }
        }
    }

    // 3. Iterative XZ penetration resolution via parry3d::query::contact_cuboid_cuboid
    let min_gap = 0.02_f32;
    for _pass in 0..16 {
        let mut moved = false;
        for a in 0..shot.nodes_3d.len() {
            for b in (a + 1)..shot.nodes_3d.len() {
                if support_tier[a] != support_tier[b] {
                    continue;
                }
                let pa = positions[a];
                let pb = positions[b];
                let pose_a = Pose::from_parts(
                    Vector::new(pa.x, pa.y, pa.z),
                    parry3d::math::Rotation::from_xyzw(
                        rotations[a].x,
                        rotations[a].y,
                        rotations[a].z,
                        rotations[a].w,
                    ),
                );
                let pose_b = Pose::from_parts(
                    Vector::new(pb.x, pb.y, pb.z),
                    parry3d::math::Rotation::from_xyzw(
                        rotations[b].x,
                        rotations[b].y,
                        rotations[b].z,
                        rotations[b].w,
                    ),
                );
                let cub_a = Cuboid::new(Vector::new(
                    half_extents[a].x,
                    half_extents[a].y,
                    half_extents[a].z,
                ));
                let cub_b = Cuboid::new(Vector::new(
                    half_extents[b].x,
                    half_extents[b].y,
                    half_extents[b].z,
                ));

                if let Ok(Some(c)) = contact(&pose_a, &cub_a, &pose_b, &cub_b, min_gap) {
                    let depth = min_gap - c.dist;
                    if depth > 1e-4 {
                        let mut push_xz = Vec3::new(c.normal1.x, 0.0, c.normal1.z);
                        if push_xz.length_squared() < 1e-6 {
                            push_xz = Vec3::X;
                        }
                        let dir = push_xz.normalize();
                        match (pinned_wall[a], pinned_wall[b]) {
                            (true, true) => {}
                            (true, false) => {
                                positions[b] += dir * depth;
                                moved = true;
                            }
                            (false, true) => {
                                positions[a] -= dir * depth;
                                moved = true;
                            }
                            (false, false) => {
                                positions[a] -= dir * (depth * 0.5);
                                positions[b] += dir * (depth * 0.5);
                                moved = true;
                            }
                        }
                    }
                }
            }
        }
        if !moved {
            break;
        }
    }

    // 4. Build final ResolvedNode3d list in original scene order
    let mut resolved = Vec::with_capacity(shot.nodes_3d.len());
    for (i, node) in shot.nodes_3d.iter().enumerate() {
        let (base_color_linear, emissive_linear, paper_grain) = match &node.material {
            MaterialSpec::PaperCel { color, grain } => {
                let c = scene
                    .theme
                    .resolve_linear(color)
                    .map_err(LayoutError::InvalidColor)?;
                (c, [0.0, 0.0, 0.0], *grain)
            }
            MaterialSpec::EmissiveCel { color, intensity } => {
                let c = scene
                    .theme
                    .resolve_linear(color)
                    .map_err(LayoutError::InvalidColor)?;
                (
                    c,
                    [c[0] * intensity, c[1] * intensity, c[2] * intensity],
                    0.0,
                )
            }
        };

        let enter_resolved = match &node.enter {
            Some(c) => {
                let start_ms = match &c.at {
                    director_ir::TimeAnchor::AtMs { ms } => *ms,
                    _ => 0,
                };
                Some(ResolvedCue {
                    start_ms,
                    curve: c.curve.clone(),
                })
            }
            None => None,
        };

        resolved.push(ResolvedNode3d {
            dense_id: (i as u32) + 1,
            id: node.id.clone(),
            is_hero: node.is_hero,
            shape: node.shape.clone(),
            half_extents: half_extents[i],
            position: positions[i],
            rotation: rotations[i],
            base_color_linear,
            emissive_linear,
            paper_grain,
            facing: node.facing.clone(),
            enter_resolved,
        });
    }

    Ok(resolved)
}

fn topo_sort(
    nodes: &[director_ir::Node3dIr],
    idx_by_id: &HashMap<&str, usize>,
) -> Result<Vec<usize>, LayoutError> {
    let mut visiting = HashSet::new();
    let mut visited = HashSet::new();
    let mut order = Vec::with_capacity(nodes.len());

    fn visit(
        i: usize,
        nodes: &[director_ir::Node3dIr],
        idx_by_id: &HashMap<&str, usize>,
        visiting: &mut HashSet<usize>,
        visited: &mut HashSet<usize>,
        order: &mut Vec<usize>,
    ) -> Result<(), LayoutError> {
        if visited.contains(&i) {
            return Ok(());
        }
        if !visiting.insert(i) {
            return Err(LayoutError::RelationCycle(nodes[i].id.clone()));
        }

        let dep_id = match &nodes[i].placement {
            SpatialRelation3D::OnTopOf { target_id, .. }
            | SpatialRelation3D::NextTo { target_id, .. } => Some(target_id.as_str()),
            _ => None,
        };
        if let Some(tid) = dep_id {
            let tidx = *idx_by_id.get(tid).ok_or_else(|| LayoutError::MissingNode {
                source_id: nodes[i].id.clone(),
                target_id: tid.to_string(),
            })?;
            visit(tidx, nodes, idx_by_id, visiting, visited, order)?;
        }

        visiting.remove(&i);
        visited.insert(i);
        order.push(i);
        Ok(())
    }

    for i in 0..nodes.len() {
        visit(i, nodes, idx_by_id, &mut visiting, &mut visited, &mut order)?;
    }

    Ok(order)
}

#[cfg(test)]
mod tests {
    use super::*;
    use director_ir::*;

    fn test_scene(nodes_3d: Vec<Node3dIr>) -> SceneIr {
        let mut palette = std::collections::BTreeMap::new();
        palette.insert("bg_paper".into(), "#EFE9DC".into());
        palette.insert("floor_matte".into(), "#D9D2C5".into());
        palette.insert("ink".into(), "#22242C".into());
        palette.insert("accent".into(), "#E56B24".into());

        SceneIr {
            schema_version: SchemaVersion::V1,
            canvas: CanvasSpec {
                aspect: AspectPreset::Landscape16x9,
                safe_zone: SafeZonePreset::StandardBroadcast,
                fps: FrameRatePreset::Fps60,
            },
            theme: ThemeTokens {
                style_pack: StylePackPreset::PaperDioramaV1,
                palette,
            },
            shots: vec![ShotIr {
                id: "s1".into(),
                start: TimeAnchor::AtMs { ms: 0 },
                end: TimeAnchor::AtMs { ms: 3000 },
                environment: EnvironmentSpec {
                    room_half_extent: [4.0, 3.0],
                    background: "bg_paper".into(),
                    floor_color: "floor_matte".into(),
                    key_light_azimuth_deg: 40.0,
                    key_light_elevation_deg: 50.0,
                },
                nodes_3d,
                camera: CameraIr {
                    recipe: CameraRecipe::Static,
                    target_nodes: vec!["table".into()],
                    shot_size: ShotSize::Medium,
                    fill_ratio: 0.55,
                    screen_bias: [0.0, 0.0],
                    azimuth_deg: 25.0,
                    elevation_deg: 20.0,
                    fov_y_deg: 24.0,
                    motion_amount: 0.0,
                },
                overlays_2d: vec![],
            }],
        }
    }

    #[test]
    fn stacks_on_top_and_separates_xz_collisions() {
        let nodes = vec![
            Node3dIr {
                id: "table".into(),
                is_hero: true,
                shape: PrimitiveShape::Box { size: [2.0, 1.0, 1.2] },
                material: MaterialSpec::PaperCel { color: "ink".into(), grain: 0.04 },
                placement: SpatialRelation3D::OnFloor { x: 0.0, z: 0.0 },
                facing: None,
                enter: None,
            },
            Node3dIr {
                id: "box_top".into(),
                is_hero: false,
                shape: PrimitiveShape::Box { size: [0.4, 0.4, 0.4] },
                material: MaterialSpec::PaperCel { color: "accent".into(), grain: 0.04 },
                placement: SpatialRelation3D::OnTopOf {
                    target_id: "table".into(),
                    align: SurfaceAlign::Center,
                    margin: 0.0,
                },
                facing: None,
                enter: None,
            },
            Node3dIr {
                id: "overlapping_prop".into(),
                is_hero: false,
                shape: PrimitiveShape::Box { size: [1.0, 1.0, 1.0] },
                material: MaterialSpec::PaperCel { color: "accent".into(), grain: 0.04 },
                placement: SpatialRelation3D::OnFloor { x: 0.2, z: 0.0 },
                facing: None,
                enter: None,
            },
        ];
        let scene = test_scene(nodes);
        let resolved = solve_nodes_3d(&scene, &scene.shots[0]).unwrap();
        // box_top center Y should sit at table height (1.0) + half box height (0.2) = 1.2
        assert!((resolved[1].position.y - 1.2).abs() < 1e-4);
        // table (half_x = 1.0) and overlapping_prop (half_x = 0.5) should be separated >= 1.5
        let dx = (resolved[2].position.x - resolved[0].position.x).abs();
        assert!(dx >= 1.5 - 1e-3, "Expected separation >= 1.5, got {dx}");
    }
}
