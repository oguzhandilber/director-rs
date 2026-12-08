use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Top-level immutable Scene Intermediate Representation consumed by `director-rs`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SceneIr {
    pub schema_version: SchemaVersion,
    pub canvas: CanvasSpec,
    pub theme: ThemeTokens,
    pub shots: Vec<ShotIr>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SchemaVersion {
    V1,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CanvasSpec {
    pub aspect: AspectPreset,
    pub safe_zone: SafeZonePreset,
    pub fps: FrameRatePreset,
}

impl CanvasSpec {
    pub fn dimensions(&self) -> (u32, u32) {
        match self.aspect {
            AspectPreset::Landscape16x9 => (1920, 1080),
            AspectPreset::Vertical9x16 => (1080, 1920),
            AspectPreset::Square1x1 => (1080, 1080),
            AspectPreset::Portrait4x5 => (1080, 1350),
        }
    }

    pub fn fps_u32(&self) -> u32 {
        match self.fps {
            FrameRatePreset::Fps24 => 24,
            FrameRatePreset::Fps30 => 30,
            FrameRatePreset::Fps60 => 60,
        }
    }

    /// Returns `(top, right, bottom, left)` safe-zone inset fractions in `[0.0, 0.5)`.
    pub fn safe_zone_fractions(&self) -> (f32, f32, f32, f32) {
        match self.safe_zone {
            SafeZonePreset::StandardBroadcast => (0.05, 0.05, 0.05, 0.05),
            SafeZonePreset::ShortsHud => (0.08, 0.12, 0.18, 0.05),
            SafeZonePreset::None => (0.0, 0.0, 0.0, 0.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum AspectPreset {
    #[serde(rename = "landscape_16x9")]
    Landscape16x9,
    #[serde(rename = "vertical_9x16")]
    Vertical9x16,
    #[serde(rename = "square_1x1")]
    Square1x1,
    #[serde(rename = "portrait_4x5")]
    Portrait4x5,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SafeZonePreset {
    StandardBroadcast,
    ShortsHud,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FrameRatePreset {
    Fps24,
    Fps30,
    Fps60,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ThemeTokens {
    pub style_pack: StylePackPreset,
    /// Named hex colors (e.g. `"#F4EFE6"`, `"#1C1A1FE6"`).
    pub palette: BTreeMap<String, String>,
}

impl ThemeTokens {
    /// Resolve a token name or direct `#RRGGBB` / `#RRGGBBAA` hex string into sRGB `[f32; 4]`.
    pub fn resolve_srgba(&self, token_or_hex: &str) -> Result<[f32; 4], String> {
        let hex = self
            .palette
            .get(token_or_hex)
            .map(String::as_str)
            .unwrap_or(token_or_hex);
        parse_hex_srgba(hex)
    }

    /// Resolve a token name or hex string into linear RGB + straight alpha `[f32; 4]`.
    pub fn resolve_linear(&self, token_or_hex: &str) -> Result<[f32; 4], String> {
        let [r, g, b, a] = self.resolve_srgba(token_or_hex)?;
        Ok([
            srgb_channel_to_linear(r),
            srgb_channel_to_linear(g),
            srgb_channel_to_linear(b),
            a,
        ])
    }
}

pub fn parse_hex_srgba(hex: &str) -> Result<[f32; 4], String> {
    let raw = hex.strip_prefix('#').ok_or_else(|| {
        format!("Color token or hex '{hex}' must resolve to a '#RRGGBB' or '#RRGGBBAA' string")
    })?;
    let bytes = match raw.len() {
        6 => {
            let r = u8::from_str_radix(&raw[0..2], 16).map_err(|e| e.to_string())?;
            let g = u8::from_str_radix(&raw[2..4], 16).map_err(|e| e.to_string())?;
            let b = u8::from_str_radix(&raw[4..6], 16).map_err(|e| e.to_string())?;
            [r, g, b, 255]
        }
        8 => {
            let r = u8::from_str_radix(&raw[0..2], 16).map_err(|e| e.to_string())?;
            let g = u8::from_str_radix(&raw[2..4], 16).map_err(|e| e.to_string())?;
            let b = u8::from_str_radix(&raw[4..6], 16).map_err(|e| e.to_string())?;
            let a = u8::from_str_radix(&raw[6..8], 16).map_err(|e| e.to_string())?;
            [r, g, b, a]
        }
        _ => {
            return Err(format!(
                "Invalid hex color '#{raw}': expected 6 or 8 hex digits"
            ));
        }
    };
    Ok([
        bytes[0] as f32 / 255.0,
        bytes[1] as f32 / 255.0,
        bytes[2] as f32 / 255.0,
        bytes[3] as f32 / 255.0,
    ])
}

pub fn srgb_channel_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StylePackPreset {
    PaperDioramaV1,
    DarkTechDataV1,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShotIr {
    pub id: String,
    pub start: TimeAnchor,
    pub end: TimeAnchor,
    pub environment: EnvironmentSpec,
    pub nodes_3d: Vec<Node3dIr>,
    pub camera: CameraIr,
    #[serde(default)]
    pub overlays_2d: Vec<Overlay2dIr>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentSpec {
    #[serde(default = "default_room_half_extent")]
    pub room_half_extent: [f32; 2],
    #[serde(default = "default_bg_token")]
    pub background: String,
    #[serde(default = "default_floor_token")]
    pub floor_color: String,
    #[serde(default = "default_key_azimuth")]
    pub key_light_azimuth_deg: f32,
    #[serde(default = "default_key_elevation")]
    pub key_light_elevation_deg: f32,
}

fn default_room_half_extent() -> [f32; 2] {
    [4.0, 3.0]
}
fn default_bg_token() -> String {
    "bg_paper".to_string()
}
fn default_floor_token() -> String {
    "floor_matte".to_string()
}
fn default_key_azimuth() -> f32 {
    42.0
}
fn default_key_elevation() -> f32 {
    52.0
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Node3dIr {
    pub id: String,
    #[serde(default)]
    pub is_hero: bool,
    pub shape: PrimitiveShape,
    pub material: MaterialSpec,
    pub placement: SpatialRelation3D,
    #[serde(default)]
    pub facing: Option<FacingConstraint>,
    #[serde(default)]
    pub enter: Option<CueMotion>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PrimitiveShape {
    Box {
        size: [f32; 3],
    },
    Cylinder {
        radius: f32,
        height: f32,
        #[serde(default = "default_segments")]
        segments: u32,
    },
    Sphere {
        radius: f32,
    },
    Plane {
        size: [f32; 2],
    },
}

fn default_segments() -> u32 {
    24
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MaterialSpec {
    PaperCel {
        color: String,
        #[serde(default = "default_grain")]
        grain: f32,
    },
    EmissiveCel {
        color: String,
        #[serde(default = "default_emissive_intensity")]
        intensity: f32,
    },
}

fn default_grain() -> f32 {
    0.04
}
fn default_emissive_intensity() -> f32 {
    2.0
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "relation", rename_all = "snake_case", deny_unknown_fields)]
pub enum SpatialRelation3D {
    OnFloor {
        #[serde(default)]
        x: f32,
        #[serde(default)]
        z: f32,
    },
    OnTopOf {
        target_id: String,
        #[serde(default)]
        align: SurfaceAlign,
        #[serde(default)]
        margin: f32,
    },
    AgainstWall {
        wall: RoomWall,
        #[serde(default)]
        margin: f32,
        #[serde(default)]
        along_wall_offset: f32,
    },
    NextTo {
        target_id: String,
        side: RelativeSide,
        #[serde(default = "default_gap")]
        gap: f32,
    },
}

fn default_gap() -> f32 {
    0.25
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceAlign {
    #[default]
    Center,
    FrontLeft,
    FrontRight,
    BackLeft,
    BackRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RoomWall {
    North,
    South,
    East,
    West,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RelativeSide {
    Left,
    Right,
    Front,
    Back,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum FacingConstraint {
    YawDegrees { degrees: f32 },
    LookAtNode { target_id: String },
    LookAtCamera,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CameraIr {
    pub recipe: CameraRecipe,
    pub target_nodes: Vec<String>,
    pub shot_size: ShotSize,
    #[serde(default = "default_fill_ratio")]
    pub fill_ratio: f32,
    #[serde(default)]
    pub screen_bias: [f32; 2],
    #[serde(default = "default_azimuth")]
    pub azimuth_deg: f32,
    #[serde(default = "default_elevation")]
    pub elevation_deg: f32,
    #[serde(default = "default_fov")]
    pub fov_y_deg: f32,
    #[serde(default = "default_motion_amount")]
    pub motion_amount: f32,
}

fn default_fill_ratio() -> f32 {
    0.55
}
fn default_azimuth() -> f32 {
    32.0
}
fn default_elevation() -> f32 {
    24.0
}
fn default_fov() -> f32 {
    22.0
}
fn default_motion_amount() -> f32 {
    0.12
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CameraRecipe {
    Static,
    DollyIn,
    Orbit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ShotSize {
    CloseUp,
    Medium,
    FullBody,
    WideEstablishing,
}

impl ShotSize {
    pub fn multiplier(&self) -> f32 {
        match self {
            ShotSize::CloseUp => 0.72,
            ShotSize::Medium => 1.0,
            ShotSize::FullBody => 1.35,
            ShotSize::WideEstablishing => 1.85,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Overlay2dIr {
    PaperCard {
        id: String,
        anchor: ScreenAnchor,
        #[serde(default = "default_card_width_pct")]
        max_width_pct: f32,
        surface: String,
        #[serde(default = "default_true")]
        drop_shadow: bool,
        #[serde(default)]
        enter: Option<CueMotion>,
        children: Vec<CardChildIr>,
    },
    LowerThird {
        id: String,
        anchor: ScreenAnchor,
        title: String,
        subtitle: String,
        surface: String,
        text_color: String,
        accent: String,
        #[serde(default)]
        enter: Option<CueMotion>,
    },
    Caption {
        id: String,
        anchor: ScreenAnchor,
        text: String,
        text_color: String,
        #[serde(default)]
        scrim: bool,
        #[serde(default)]
        scrim_color: Option<String>,
        #[serde(default)]
        enter: Option<CueMotion>,
    },
}

fn default_card_width_pct() -> f32 {
    0.36
}
fn default_true() -> bool {
    true
}

impl Overlay2dIr {
    pub fn id(&self) -> &str {
        match self {
            Overlay2dIr::PaperCard { id, .. }
            | Overlay2dIr::LowerThird { id, .. }
            | Overlay2dIr::Caption { id, .. } => id,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CardChildIr {
    Heading {
        id: String,
        text: String,
        color: String,
    },
    BodyText {
        id: String,
        text: String,
        color: String,
    },
    BarChart {
        id: String,
        accent: String,
        label_color: String,
        bars: Vec<BarDatumIr>,
        #[serde(default)]
        animate_bars: Option<CueMotion>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BarDatumIr {
    pub label: String,
    pub value: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScreenAnchor {
    TopLeft,
    TopCenter,
    TopRight,
    MiddleLeft,
    Center,
    MiddleRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CueMotion {
    pub at: TimeAnchor,
    pub curve: MotionCurve,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TimeAnchor {
    AtMs {
        ms: u64,
    },
    RelativeTo {
        node_id: String,
        edge: LifecycleEdge,
        #[serde(default)]
        offset_ms: i32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleEdge {
    EnterStart,
    EnterEnd,
    ExitStart,
    ExitEnd,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MotionCurve {
    Spring {
        preset: SpringPreset,
    },
    CustomSpring {
        #[schemars(range(min = 20.0, max = 800.0))]
        stiffness: f32,
        #[schemars(range(min = 2.0, max = 80.0))]
        damping: f32,
        #[schemars(range(min = 0.1, max = 10.0))]
        mass: f32,
    },
    Ease {
        curve: EaseCurve,
        duration_ms: u32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpringPreset {
    Snappy,
    Bouncy,
    Gentle,
    Heavy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EaseCurve {
    Linear,
    CubicOut,
    CubicInOut,
    ExpoOut,
    BackOut,
}
