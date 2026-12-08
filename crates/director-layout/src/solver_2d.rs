use crate::{LayoutError, resolve_anchor_ms};
use director_ir::{
    BarDatumIr, CardChildIr, MotionCurve, Overlay2dIr, SceneIr, ScreenAnchor, ShotIr,
};
use serde::Serialize;
use std::collections::HashMap;
use taffy::prelude::*;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ResolvedRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolvedTextBlock {
    pub dense_id: u32,
    pub id: String,
    pub text: String,
    pub rect: ResolvedRect,
    pub font_size: f32,
    pub bold: bool,
    pub color_srgba: [f32; 4],
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolvedBar {
    pub label: String,
    pub normalized_value: f32,
    pub track_rect: ResolvedRect,
    pub label_rect: ResolvedRect,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolvedBarChart {
    pub rect: ResolvedRect,
    pub accent_srgba: [f32; 4],
    pub label_color_srgba: [f32; 4],
    pub bars: Vec<ResolvedBar>,
    pub animate_start_ms: u64,
    pub animate_curve: Option<MotionCurve>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolvedOverlay2d {
    pub card_dense_id: u32,
    pub id: String,
    pub kind: OverlayKind2d,
    pub rect: ResolvedRect,
    pub surface_srgba: [f32; 4],
    pub accent_srgba: [f32; 4],
    pub drop_shadow: bool,
    pub scrim: bool,
    pub enter_start_ms: u64,
    pub enter_curve: Option<MotionCurve>,
    pub text_blocks: Vec<ResolvedTextBlock>,
    pub bar_chart: Option<ResolvedBarChart>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum OverlayKind2d {
    PaperCard,
    LowerThird,
    Caption,
}

pub fn solve_overlays_2d(
    scene: &SceneIr,
    shot: &ShotIr,
    cue_map: &HashMap<String, (u64, u64)>,
    shot_start_ms: u64,
    canvas_w: u32,
    canvas_h: u32,
) -> Result<Vec<ResolvedOverlay2d>, LayoutError> {
    let (top_f, right_f, bottom_f, left_f) = scene.canvas.safe_zone_fractions();
    let pad_top = canvas_h as f32 * top_f;
    let pad_right = canvas_w as f32 * right_f;
    let pad_bottom = canvas_h as f32 * bottom_f;
    let pad_left = canvas_w as f32 * left_f;

    let mut out = Vec::with_capacity(shot.overlays_2d.len());
    let mut next_dense_id = 1u32;

    for overlay in &shot.overlays_2d {
        let card_dense_id = next_dense_id;
        next_dense_id += 1;

        match overlay {
            Overlay2dIr::PaperCard {
                id,
                anchor,
                max_width_pct,
                surface,
                drop_shadow,
                enter,
                children,
            } => {
                let surface_srgba = scene
                    .theme
                    .resolve_srgba(surface)
                    .map_err(LayoutError::InvalidColor)?;
                let (enter_start_ms, enter_curve) = match enter {
                    Some(c) => (resolve_anchor_ms(&c.at, cue_map, shot_start_ms)?, Some(c.curve.clone())),
                    None => (shot_start_ms, None),
                };

                let card_w = (canvas_w as f32 * max_width_pct.clamp(0.18, 0.75)).round();
                let mut taffy: TaffyTree<()> = TaffyTree::new();
                let mut child_nodes = Vec::new();
                let mut child_kinds = Vec::new();

                for child in children {
                    match child {
                        CardChildIr::Heading { text, .. } => {
                            let lines = ((text.len() as f32 * 18.0) / (card_w - 48.0)).ceil().max(1.0);
                            let h = lines * 38.0 + 6.0;
                            let n = taffy
                                .new_leaf(Style {
                                    size: Size {
                                        width: Dimension::percent(1.0),
                                        height: Dimension::length(h),
                                    },
                                    ..Default::default()
                                })
                                .map_err(|e| LayoutError::Taffy(format!("{e:?}")))?;
                            child_nodes.push(n);
                            child_kinds.push(0u8);
                        }
                        CardChildIr::BodyText { text, .. } => {
                            let lines = ((text.len() as f32 * 13.0) / (card_w - 48.0)).ceil().max(1.0);
                            let h = lines * 28.0 + 4.0;
                            let n = taffy
                                .new_leaf(Style {
                                    size: Size {
                                        width: Dimension::percent(1.0),
                                        height: Dimension::length(h),
                                    },
                                    ..Default::default()
                                })
                                .map_err(|e| LayoutError::Taffy(format!("{e:?}")))?;
                            child_nodes.push(n);
                            child_kinds.push(1u8);
                        }
                        CardChildIr::BarChart { bars, .. } => {
                            let h = (bars.len().max(1) as f32) * 52.0 + 16.0;
                            let n = taffy
                                .new_leaf(Style {
                                    size: Size {
                                        width: Dimension::percent(1.0),
                                        height: Dimension::length(h),
                                    },
                                    ..Default::default()
                                })
                                .map_err(|e| LayoutError::Taffy(format!("{e:?}")))?;
                            child_nodes.push(n);
                            child_kinds.push(2u8);
                        }
                    }
                }

                let card_node = taffy
                    .new_with_children(
                        Style {
                            display: Display::Flex,
                            flex_direction: FlexDirection::Column,
                            gap: Size {
                                width: LengthPercentage::length(0.0),
                                height: LengthPercentage::length(18.0),
                            },
                            padding: Rect {
                                left: LengthPercentage::length(28.0),
                                right: LengthPercentage::length(28.0),
                                top: LengthPercentage::length(26.0),
                                bottom: LengthPercentage::length(26.0),
                            },
                            size: Size {
                                width: Dimension::length(card_w),
                                height: Dimension::auto(),
                            },
                            ..Default::default()
                        },
                        &child_nodes,
                    )
                    .map_err(|e| LayoutError::Taffy(format!("{e:?}")))?;

                let root = build_anchor_root(
                    &mut taffy,
                    card_node,
                    *anchor,
                    canvas_w as f32,
                    canvas_h as f32,
                    pad_top,
                    pad_right,
                    pad_bottom,
                    pad_left,
                )?;

                taffy
                    .compute_layout(
                        root,
                        Size {
                            width: AvailableSpace::Definite(canvas_w as f32),
                            height: AvailableSpace::Definite(canvas_h as f32),
                        },
                    )
                    .map_err(|e| LayoutError::Taffy(format!("{e:?}")))?;

                let card_layout = taffy
                    .layout(card_node)
                    .map_err(|e| LayoutError::Taffy(format!("{e:?}")))?;
                let card_rect = ResolvedRect {
                    x: card_layout.location.x,
                    y: card_layout.location.y,
                    width: card_layout.size.width,
                    height: card_layout.size.height,
                };

                let mut text_blocks = Vec::new();
                let mut bar_chart = None;

                for (idx, child) in children.iter().enumerate() {
                    let cl = taffy
                        .layout(child_nodes[idx])
                        .map_err(|e| LayoutError::Taffy(format!("{e:?}")))?;
                    let abs_rect = ResolvedRect {
                        x: card_rect.x + cl.location.x,
                        y: card_rect.y + cl.location.y,
                        width: cl.size.width,
                        height: cl.size.height,
                    };
                    match child {
                        CardChildIr::Heading { id: cid, text, color } => {
                            let tid = next_dense_id;
                            next_dense_id += 1;
                            text_blocks.push(ResolvedTextBlock {
                                dense_id: tid,
                                id: cid.clone(),
                                text: text.clone(),
                                rect: abs_rect,
                                font_size: 30.0,
                                bold: true,
                                color_srgba: scene
                                    .theme
                                    .resolve_srgba(color)
                                    .map_err(LayoutError::InvalidColor)?,
                            });
                        }
                        CardChildIr::BodyText { id: cid, text, color } => {
                            let tid = next_dense_id;
                            next_dense_id += 1;
                            text_blocks.push(ResolvedTextBlock {
                                dense_id: tid,
                                id: cid.clone(),
                                text: text.clone(),
                                rect: abs_rect,
                                font_size: 21.0,
                                bold: false,
                                color_srgba: scene
                                    .theme
                                    .resolve_srgba(color)
                                    .map_err(LayoutError::InvalidColor)?,
                            });
                        }
                        CardChildIr::BarChart {
                            accent,
                            label_color,
                            bars,
                            animate_bars,
                            ..
                        } => {
                            let accent_srgba = scene
                                .theme
                                .resolve_srgba(accent)
                                .map_err(LayoutError::InvalidColor)?;
                            let label_color_srgba = scene
                                .theme
                                .resolve_srgba(label_color)
                                .map_err(LayoutError::InvalidColor)?;
                            let max_val = bars
                                .iter()
                                .map(|b| b.value)
                                .fold(1.0_f32, f32::max);
                            let mut resolved_bars = Vec::with_capacity(bars.len());
                            let row_h = 52.0;
                            let label_w = 88.0;
                            for (bi, BarDatumIr { label, value }) in bars.iter().enumerate() {
                                let y = abs_rect.y + 8.0 + (bi as f32) * row_h;
                                resolved_bars.push(ResolvedBar {
                                    label: label.clone(),
                                    normalized_value: (value / max_val).clamp(0.0, 1.0),
                                    label_rect: ResolvedRect {
                                        x: abs_rect.x,
                                        y: y + 4.0,
                                        width: label_w,
                                        height: 28.0,
                                    },
                                    track_rect: ResolvedRect {
                                        x: abs_rect.x + label_w + 12.0,
                                        y: y + 6.0,
                                        width: (abs_rect.width - label_w - 12.0).max(40.0),
                                        height: 24.0,
                                    },
                                });
                            }
                            let (animate_start_ms, animate_curve) = match animate_bars {
                                Some(c) => (
                                    resolve_anchor_ms(&c.at, cue_map, shot_start_ms)?,
                                    Some(c.curve.clone()),
                                ),
                                None => (enter_start_ms, None),
                            };
                            bar_chart = Some(ResolvedBarChart {
                                rect: abs_rect,
                                accent_srgba,
                                label_color_srgba,
                                bars: resolved_bars,
                                animate_start_ms,
                                animate_curve,
                            });
                        }
                    }
                }

                out.push(ResolvedOverlay2d {
                    card_dense_id,
                    id: id.clone(),
                    kind: OverlayKind2d::PaperCard,
                    rect: card_rect,
                    surface_srgba,
                    accent_srgba: [0.0; 4],
                    drop_shadow: *drop_shadow,
                    scrim: false,
                    enter_start_ms,
                    enter_curve,
                    text_blocks,
                    bar_chart,
                });
            }
            Overlay2dIr::LowerThird {
                id,
                anchor,
                title,
                subtitle,
                surface,
                text_color,
                accent,
                enter,
            } => {
                let surface_srgba = scene
                    .theme
                    .resolve_srgba(surface)
                    .map_err(LayoutError::InvalidColor)?;
                let text_srgba = scene
                    .theme
                    .resolve_srgba(text_color)
                    .map_err(LayoutError::InvalidColor)?;
                let accent_srgba = scene
                    .theme
                    .resolve_srgba(accent)
                    .map_err(LayoutError::InvalidColor)?;
                let (enter_start_ms, enter_curve) = match enter {
                    Some(c) => (resolve_anchor_ms(&c.at, cue_map, shot_start_ms)?, Some(c.curve.clone())),
                    None => (shot_start_ms, None),
                };

                let w = (title.len().max(subtitle.len()) as f32 * 16.5 + 80.0)
                    .clamp(320.0, canvas_w as f32 * 0.45);
                let h = 96.0;
                let mut taffy: TaffyTree<()> = TaffyTree::new();
                let card_node = taffy
                    .new_leaf(Style {
                        size: Size {
                            width: Dimension::length(w),
                            height: Dimension::length(h),
                        },
                        ..Default::default()
                    })
                    .map_err(|e| LayoutError::Taffy(format!("{e:?}")))?;
                let root = build_anchor_root(
                    &mut taffy,
                    card_node,
                    *anchor,
                    canvas_w as f32,
                    canvas_h as f32,
                    pad_top,
                    pad_right,
                    pad_bottom,
                    pad_left,
                )?;
                taffy
                    .compute_layout(
                        root,
                        Size {
                            width: AvailableSpace::Definite(canvas_w as f32),
                            height: AvailableSpace::Definite(canvas_h as f32),
                        },
                    )
                    .map_err(|e| LayoutError::Taffy(format!("{e:?}")))?;
                let cl = taffy
                    .layout(card_node)
                    .map_err(|e| LayoutError::Taffy(format!("{e:?}")))?;
                let rect = ResolvedRect {
                    x: cl.location.x,
                    y: cl.location.y,
                    width: cl.size.width,
                    height: cl.size.height,
                };
                let t1 = next_dense_id;
                let t2 = next_dense_id + 1;
                next_dense_id += 2;
                out.push(ResolvedOverlay2d {
                    card_dense_id,
                    id: id.clone(),
                    kind: OverlayKind2d::LowerThird,
                    rect,
                    surface_srgba,
                    accent_srgba,
                    drop_shadow: true,
                    scrim: false,
                    enter_start_ms,
                    enter_curve,
                    text_blocks: vec![
                        ResolvedTextBlock {
                            dense_id: t1,
                            id: format!("{id}_title"),
                            text: title.clone(),
                            rect: ResolvedRect {
                                x: rect.x + 24.0,
                                y: rect.y + 14.0,
                                width: rect.width - 36.0,
                                height: 36.0,
                            },
                            font_size: 28.0,
                            bold: true,
                            color_srgba: text_srgba,
                        },
                        ResolvedTextBlock {
                            dense_id: t2,
                            id: format!("{id}_subtitle"),
                            text: subtitle.clone(),
                            rect: ResolvedRect {
                                x: rect.x + 24.0,
                                y: rect.y + 52.0,
                                width: rect.width - 36.0,
                                height: 28.0,
                            },
                            font_size: 20.0,
                            bold: false,
                            color_srgba: text_srgba,
                        },
                    ],
                    bar_chart: None,
                });
            }
            Overlay2dIr::Caption {
                id,
                anchor,
                text,
                text_color,
                scrim,
                scrim_color,
                enter,
            } => {
                let text_srgba = scene
                    .theme
                    .resolve_srgba(text_color)
                    .map_err(LayoutError::InvalidColor)?;
                let surface_srgba = if *scrim {
                    if let Some(sc) = scrim_color {
                        scene
                            .theme
                            .resolve_srgba(sc)
                            .map_err(LayoutError::InvalidColor)?
                    } else {
                        [0.06, 0.07, 0.09, 0.86]
                    }
                } else {
                    [0.0, 0.0, 0.0, 0.0]
                };
                let (enter_start_ms, enter_curve) = match enter {
                    Some(c) => (resolve_anchor_ms(&c.at, cue_map, shot_start_ms)?, Some(c.curve.clone())),
                    None => (shot_start_ms, None),
                };
                let est_w = (text.len() as f32 * 17.5 + 48.0).clamp(240.0, canvas_w as f32 * 0.78);
                let est_h = 62.0;

                let mut taffy: TaffyTree<()> = TaffyTree::new();
                let cap_node = taffy
                    .new_leaf(Style {
                        size: Size {
                            width: Dimension::length(est_w),
                            height: Dimension::length(est_h),
                        },
                        ..Default::default()
                    })
                    .map_err(|e| LayoutError::Taffy(format!("{e:?}")))?;
                let root = build_anchor_root(
                    &mut taffy,
                    cap_node,
                    *anchor,
                    canvas_w as f32,
                    canvas_h as f32,
                    pad_top,
                    pad_right,
                    pad_bottom,
                    pad_left,
                )?;
                taffy
                    .compute_layout(
                        root,
                        Size {
                            width: AvailableSpace::Definite(canvas_w as f32),
                            height: AvailableSpace::Definite(canvas_h as f32),
                        },
                    )
                    .map_err(|e| LayoutError::Taffy(format!("{e:?}")))?;
                let cl = taffy
                    .layout(cap_node)
                    .map_err(|e| LayoutError::Taffy(format!("{e:?}")))?;
                let rect = ResolvedRect {
                    x: cl.location.x,
                    y: cl.location.y,
                    width: cl.size.width,
                    height: cl.size.height,
                };
                let tid = next_dense_id;
                next_dense_id += 1;
                out.push(ResolvedOverlay2d {
                    card_dense_id,
                    id: id.clone(),
                    kind: OverlayKind2d::Caption,
                    rect,
                    surface_srgba,
                    accent_srgba: [0.0; 4],
                    drop_shadow: *scrim,
                    scrim: *scrim,
                    enter_start_ms,
                    enter_curve,
                    text_blocks: vec![ResolvedTextBlock {
                        dense_id: tid,
                        id: id.clone(),
                        text: text.clone(),
                        rect: ResolvedRect {
                            x: rect.x + 20.0,
                            y: rect.y + 12.0,
                            width: rect.width - 40.0,
                            height: rect.height - 24.0,
                        },
                        font_size: 32.0,
                        bold: true,
                        color_srgba: text_srgba,
                    }],
                    bar_chart: None,
                });
            }
        }
    }

    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn build_anchor_root(
    taffy: &mut TaffyTree<()>,
    child: NodeId,
    anchor: ScreenAnchor,
    canvas_w: f32,
    canvas_h: f32,
    pad_top: f32,
    pad_right: f32,
    pad_bottom: f32,
    pad_left: f32,
) -> Result<NodeId, LayoutError> {
    let (justify_content, align_items) = match anchor {
        ScreenAnchor::TopLeft => (AlignContent::FLEX_START, AlignItems::FLEX_START),
        ScreenAnchor::TopCenter => (AlignContent::CENTER, AlignItems::FLEX_START),
        ScreenAnchor::TopRight => (AlignContent::FLEX_END, AlignItems::FLEX_START),
        ScreenAnchor::MiddleLeft => (AlignContent::FLEX_START, AlignItems::CENTER),
        ScreenAnchor::Center => (AlignContent::CENTER, AlignItems::CENTER),
        ScreenAnchor::MiddleRight => (AlignContent::FLEX_END, AlignItems::CENTER),
        ScreenAnchor::BottomLeft => (AlignContent::FLEX_START, AlignItems::FLEX_END),
        ScreenAnchor::BottomCenter => (AlignContent::CENTER, AlignItems::FLEX_END),
        ScreenAnchor::BottomRight => (AlignContent::FLEX_END, AlignItems::FLEX_END),
    };

    taffy
        .new_with_children(
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                justify_content,
                align_items,
                padding: Rect {
                    top: LengthPercentage::length(pad_top),
                    right: LengthPercentage::length(pad_right),
                    bottom: LengthPercentage::length(pad_bottom),
                    left: LengthPercentage::length(pad_left),
                },
                size: Size {
                    width: Dimension::length(canvas_w),
                    height: Dimension::length(canvas_h),
                },
                ..Default::default()
            },
            &[child],
        )
        .map_err(|e| LayoutError::Taffy(format!("{e:?}")))
}
