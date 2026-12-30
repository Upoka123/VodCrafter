//! The non-destructive timeline document.
//!
//! All times are integer microseconds. Clip-local values (keyframes, caption words) are relative
//! to the clip start, so moving a clip never touches its animation. Source media is only ever
//! referenced by id + in-point; nothing here modifies media files.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Us = i64;
pub const SEC: Us = 1_000_000;

pub fn secs(s: f64) -> Us {
    (s * SEC as f64).round() as Us
}
pub fn to_secs(us: Us) -> f64 {
    us as f64 / SEC as f64
}
pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..12].to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    #[serde(default = "black")]
    pub background: String,
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub markers: Vec<Marker>,
}

fn black() -> String {
    "#000000".into()
}

impl Default for Timeline {
    fn default() -> Self {
        Timeline {
            width: 1920,
            height: 1080,
            fps_num: 60,
            fps_den: 1,
            background: black(),
            tracks: vec![
                Track::new(TrackKind::Video, "Video 1"),
                Track::new(TrackKind::Text, "Captions"),
                Track::new(TrackKind::Audio, "Audio 1"),
            ],
            markers: vec![],
        }
    }
}

impl Timeline {
    pub fn fps(&self) -> f64 {
        self.fps_num as f64 / self.fps_den.max(1) as f64
    }
    pub fn duration(&self) -> Us {
        self.tracks.iter().flat_map(|t| &t.clips).map(Clip::end).max().unwrap_or(0)
    }
    pub fn frame_to_us(&self, frame: i64) -> Us {
        (frame as i128 * SEC as i128 * self.fps_den as i128 / self.fps_num as i128) as Us
    }
    /// Nearest frame boundary.
    pub fn snap(&self, t: Us) -> Us {
        let f = (t as f64 * self.fps_num as f64 / (self.fps_den as f64 * SEC as f64)).round() as i64;
        self.frame_to_us(f)
    }
    pub fn track(&self, id: &str) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }
    pub fn find_clip(&self, id: &str) -> Option<(usize, usize)> {
        self.tracks
            .iter()
            .enumerate()
            .find_map(|(ti, t)| t.clips.iter().position(|c| c.id == id).map(|ci| (ti, ci)))
    }
    pub fn clip(&self, id: &str) -> Option<&Clip> {
        self.find_clip(id).map(|(t, c)| &self.tracks[t].clips[c])
    }
    pub fn media_ids(&self) -> std::collections::BTreeSet<String> {
        self.tracks
            .iter()
            .flat_map(|t| &t.clips)
            .filter_map(|c| match &c.source {
                Source::Media { media, .. } => Some(media.clone()),
                _ => None,
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    Video,
    Text,
    Audio,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    #[serde(default = "new_id")]
    pub id: String,
    pub kind: TrackKind,
    pub name: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub muted: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub solo: bool,
    /// Linear gain applied to the whole track.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub volume: f64,
    /// When > 0 the track is lowered by this many dB while other tracks carry sound (music ducking).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub duck_db: f64,
    #[serde(default)]
    pub clips: Vec<Clip>,
}

impl Track {
    pub fn new(kind: TrackKind, name: &str) -> Self {
        Track {
            id: new_id(),
            kind,
            name: name.into(),
            hidden: false,
            locked: false,
            muted: false,
            solo: false,
            volume: 1.0,
            duck_db: 0.0,
            clips: vec![],
        }
    }
    pub fn sort(&mut self) {
        self.clips.sort_by_key(|c| c.start);
    }
    pub fn is_free(&self, start: Us, end: Us, ignore: &[String]) -> bool {
        !self.clips.iter().any(|c| !ignore.contains(&c.id) && c.start < end && c.end() > start)
    }
    pub fn accepts(&self, source: &Source) -> bool {
        match self.kind {
            TrackKind::Audio => matches!(source, Source::Media { .. }),
            TrackKind::Video => true,
            TrackKind::Text => matches!(source, Source::Text { .. } | Source::Shape { .. }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    #[serde(default = "new_id")]
    pub id: String,
    pub t: Us,
    #[serde(default)]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    #[serde(default = "new_id")]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub start: Us,
    pub duration: Us,
    pub source: Source,
    /// Animatable numeric properties; anything absent uses the default from [`PROPS`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub props: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Fit::is_default")]
    pub fit: Fit,
    #[serde(default, skip_serializing_if = "Blend::is_default")]
    pub blend: Blend,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
    /// Blends from the previous adjacent clip (or from nothing) over the first `duration` µs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_in: Option<Transition>,
    /// Blends to nothing over the last `duration` µs. Ignored when the next clip transitions in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_out: Option<Transition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anim_in: Option<Anim>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anim_out: Option<Anim>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub disabled: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub muted: bool,
    #[serde(default, skip_serializing_if = "is_zero_us")]
    pub fade_in: Us,
    #[serde(default, skip_serializing_if = "is_zero_us")]
    pub fade_out: Us,
    #[serde(default, skip_serializing_if = "is_false")]
    pub denoise: bool,
    /// High-pass + presence + gentle compression for speech.
    #[serde(default, skip_serializing_if = "is_false")]
    pub voice_enhance: bool,
    /// Why the planner placed this clip (story role, event description).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl Clip {
    pub fn new(source: Source, start: Us, duration: Us) -> Self {
        Clip {
            id: new_id(),
            name: String::new(),
            start,
            duration,
            source,
            props: BTreeMap::new(),
            fit: Fit::Contain,
            blend: Blend::Normal,
            effects: vec![],
            transition_in: None,
            transition_out: None,
            anim_in: None,
            anim_out: None,
            disabled: false,
            muted: false,
            fade_in: 0,
            fade_out: 0,
            denoise: false,
            voice_enhance: false,
            note: None,
        }
    }
    pub fn end(&self) -> Us {
        self.start + self.duration
    }
    pub fn set(&mut self, prop: &str, v: impl Into<Value>) -> &mut Self {
        self.props.insert(prop.into(), v.into());
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Source {
    Media {
        media: String,
        /// Original media timestamp shown at the clip start.
        #[serde(rename = "in")]
        in_us: Us,
        #[serde(default, skip_serializing_if = "is_zero_u32")]
        audio_stream: u32,
    },
    Text {
        text: String,
        #[serde(default)]
        style: TextStyle,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        words: Vec<Word>,
    },
    Shape {
        shape: ShapeKind,
        /// Size in pixels on a 1080-line canvas.
        w: f64,
        h: f64,
        #[serde(default = "white")]
        fill: String,
        #[serde(default)]
        stroke_color: String,
        #[serde(default)]
        stroke_width: f64,
        #[serde(default)]
        radius: f64,
    },
    Solid {
        color: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeKind {
    Rect,
    Ellipse,
    Triangle,
    Arrow,
    Star,
    Ring,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub t: Us,
    pub d: Us,
    pub text: String,
}

/// Lengths are pixels on a 1080-line canvas and scale with the output resolution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextStyle {
    pub font: String,
    pub size: f64,
    pub weight: u16,
    pub italic: bool,
    pub color: String,
    pub stroke_color: String,
    pub stroke_width: f64,
    pub shadow_color: String,
    pub shadow_x: f64,
    pub shadow_y: f64,
    pub shadow_blur: f64,
    /// Empty string = no background box.
    pub bg_color: String,
    pub bg_pad: f64,
    pub bg_radius: f64,
    pub align: Align,
    pub line_height: f64,
    pub letter_spacing: f64,
    /// Wrap width as a fraction of the canvas width.
    pub max_width: f64,
    pub uppercase: bool,
    pub reveal: Reveal,
    pub highlight_color: String,
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            font: "Segoe UI".into(),
            size: 72.0,
            weight: 700,
            italic: false,
            color: "#ffffff".into(),
            stroke_color: "#000000".into(),
            stroke_width: 0.0,
            shadow_color: "#000000a0".into(),
            shadow_x: 0.0,
            shadow_y: 3.0,
            shadow_blur: 8.0,
            bg_color: String::new(),
            bg_pad: 18.0,
            bg_radius: 12.0,
            align: Align::Center,
            line_height: 1.2,
            letter_spacing: 0.0,
            max_width: 0.8,
            uppercase: false,
            reveal: Reveal::None,
            highlight_color: "#ffd23f".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reveal {
    None,
    /// The word being spoken takes the highlight colour.
    Highlight,
    /// Words take the highlight colour and keep it (karaoke fill).
    Fill,
    /// Words appear as they are spoken.
    Words,
    /// Characters appear over the first part of the clip.
    Typewriter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    #[default]
    Contain,
    Cover,
    Stretch,
}
impl Fit {
    pub fn is_default(&self) -> bool {
        *self == Fit::Contain
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    #[default]
    Normal,
    Add,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    Difference,
    SoftLight,
}
impl Blend {
    pub fn is_default(&self) -> bool {
        *self == Blend::Normal
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Effect {
    #[serde(default = "new_id")]
    pub id: String,
    pub kind: String,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, Value>,
}

impl Effect {
    pub fn new(kind: &str) -> Self {
        Effect { id: new_id(), kind: kind.into(), enabled: true, params: BTreeMap::new() }
    }
    pub fn with(mut self, k: &str, v: impl Into<Value>) -> Self {
        self.params.insert(k.into(), v.into());
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub kind: String,
    pub duration: Us,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Anim {
    pub kind: AnimKind,
    pub duration: Us,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimKind {
    Fade,
    Pop,
    SlideUp,
    SlideDown,
    SlideLeft,
    SlideRight,
    Zoom,
    Spin,
}

/// A parameter: a constant, an animated number, or a colour/choice/toggle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Num(f64),
    Bool(bool),
    Str(String),
    Keyed { k: Vec<Keyframe> },
}

impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Num(v)
    }
}
impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::Str(v.into())
    }
}
impl From<Vec<Keyframe>> for Value {
    fn from(k: Vec<Keyframe>) -> Self {
        Value::Keyed { k }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    pub t: Us,
    pub v: f64,
    /// Easing from this keyframe to the next.
    #[serde(default, skip_serializing_if = "Ease::is_default")]
    pub e: Ease,
}

pub fn kf(t: Us, v: f64, e: Ease) -> Keyframe {
    Keyframe { t, v, e }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ease {
    #[default]
    Linear,
    Hold,
    In,
    Out,
    InOut,
    /// Overshoots before settling.
    Back,
}
impl Ease {
    pub fn is_default(&self) -> bool {
        *self == Ease::Linear
    }
}

pub struct PropSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub default: f64,
    pub min: f64,
    pub max: f64,
}

/// Every animatable clip property. `x`/`y` are offsets from the canvas centre as a fraction of
/// canvas width/height; `scale` 1 = fitted size; crops are fractions of the source.
pub const PROPS: &[PropSpec] = &[
    PropSpec { id: "x", name: "Position X", default: 0.0, min: -3.0, max: 3.0 },
    PropSpec { id: "y", name: "Position Y", default: 0.0, min: -3.0, max: 3.0 },
    PropSpec { id: "scale", name: "Scale", default: 1.0, min: 0.0, max: 20.0 },
    PropSpec { id: "rotation", name: "Rotation", default: 0.0, min: -3600.0, max: 3600.0 },
    PropSpec { id: "opacity", name: "Opacity", default: 1.0, min: 0.0, max: 1.0 },
    PropSpec { id: "crop_l", name: "Crop left", default: 0.0, min: 0.0, max: 0.99 },
    PropSpec { id: "crop_t", name: "Crop top", default: 0.0, min: 0.0, max: 0.99 },
    PropSpec { id: "crop_r", name: "Crop right", default: 0.0, min: 0.0, max: 0.99 },
    PropSpec { id: "crop_b", name: "Crop bottom", default: 0.0, min: 0.0, max: 0.99 },
    PropSpec { id: "volume", name: "Volume", default: 1.0, min: 0.0, max: 8.0 },
    PropSpec { id: "pan", name: "Pan", default: 0.0, min: -1.0, max: 1.0 },
    PropSpec { id: "speed", name: "Speed", default: 1.0, min: 0.1, max: 16.0 },
];

pub fn prop_spec(id: &str) -> Option<&'static PropSpec> {
    PROPS.iter().find(|p| p.id == id)
}

fn is_false(b: &bool) -> bool {
    !*b
}
fn is_true(b: &bool) -> bool {
    *b
}
fn yes() -> bool {
    true
}
fn one() -> f64 {
    1.0
}
fn is_one(v: &f64) -> bool {
    *v == 1.0
}
fn is_zero(v: &f64) -> bool {
    *v == 0.0
}
fn is_zero_us(v: &Us) -> bool {
    *v == 0
}
fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}
fn white() -> String {
    "#ffffff".into()
}
