//! Scratch 3.0 Pen extension (`pen`).
//!
//! Ported from `reference/scratch-vm/src/extensions/scratch3_pen/index.js`,
//! `reference/scratch-vm/src/util/color.js`, and `reference/scratch-vm/src/util/math-util.js`.
//!
//! License: GPL-3.0-only (ported from LLK/TurboWarp scratch-vm).

use std::collections::HashMap;

use rw_stage_render::{DrawableId, PenAttributes, SkinId, StageRenderer};
use serde::{Deserialize, Serialize};

/// Target custom-state key (`scratch3_pen/index.js:116-120`).
pub const PEN_STATE_KEY: &str = "Scratch.pen";

/// Minimum allowed pen diameter when miscLimits is enabled (`scratch3_pen/index.js:108-110`).
pub const PEN_SIZE_MIN: f64 = 1.0;

/// Maximum allowed pen diameter when miscLimits is enabled (`scratch3_pen/index.js:108-110`).
pub const PEN_SIZE_MAX: f64 = 1200.0;

/// Default pen hue in Scratch's 0..100 color space (`scratch3_pen/index.js:89`).
pub const DEFAULT_PEN_COLOR: f64 = 66.66;

/// Default pen saturation in 0..100 (`scratch3_pen/index.js:90`).
pub const DEFAULT_PEN_SATURATION: f64 = 100.0;

/// Default pen brightness in 0..100 (`scratch3_pen/index.js:91`).
pub const DEFAULT_PEN_BRIGHTNESS: f64 = 100.0;

/// Default pen transparency in 0..100 where 0 is opaque and 100 is transparent
/// (`scratch3_pen/index.js:92, 278-281`).
pub const DEFAULT_PEN_TRANSPARENCY: f64 = 0.0;

/// Default legacy Scratch 2 shade (`scratch3_pen/index.js:93`).
pub const DEFAULT_PEN_SHADE: f64 = 50.0;

/// Default pen diameter in Scratch stage pixels (`scratch3_pen/index.js:96`).
pub const DEFAULT_PEN_DIAMETER: f64 = 1.0;

/// Pen layer group name matching `StageLayering.PEN_LAYER` and `rw-stage-render`
/// (`scratch3_pen/index.js:152`, `rw-stage-render/src/renderer.rs:34`).
pub const PEN_LAYER_GROUP: &str = "pen";

/// Pen color parameter menu values (`scratch3_pen/index.js:33-38`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PenColorParam {
    Color,
    Saturation,
    Brightness,
    Transparency,
}

impl PenColorParam {
    /// Parse a Scratch block parameter string (`scratch3_pen/index.js:33-38`).
    pub fn from_scratch_str(s: &str) -> Option<Self> {
        match s {
            "color" => Some(Self::Color),
            "saturation" => Some(Self::Saturation),
            "brightness" => Some(Self::Brightness),
            "transparency" => Some(Self::Transparency),
            _ => None,
        }
    }

    /// Canonical Scratch string value (`scratch3_pen/index.js:33-38`).
    pub const fn as_scratch_str(self) -> &'static str {
        match self {
            Self::Color => "color",
            Self::Saturation => "saturation",
            Self::Brightness => "brightness",
            Self::Transparency => "transparency",
        }
    }
}

/// Scratch's `MathUtil.wrapClamp` (`scratch-vm/src/util/math-util.js:42-45`).
#[inline]
pub fn wrap_clamp(n: f64, min: f64, max: f64) -> f64 {
    let range = (max - min) + 1.0;
    n - (((n - min) / range).floor() * range)
}

/// Wrap a pen color hue into `0..=100` (`scratch3_pen/index.js:220-222`).
#[inline]
pub fn wrap_color(value: f64) -> f64 {
    wrap_clamp(value, 0.0, 100.0)
}

/// Clamp a pen color parameter (`saturation`, `brightness`, `transparency`) to `0..=100`
/// (`scratch3_pen/index.js:273-275`).
#[inline]
pub fn clamp_color_param(value: f64) -> f64 {
    value.clamp(0.0, 100.0)
}

/// Convert alpha `0..=1` to Scratch pen transparency `0..=100` (`scratch3_pen/index.js:285-287`).
#[inline]
pub fn alpha_to_transparency(alpha: f64) -> f64 {
    (1.0 - alpha) * 100.0
}

/// Convert Scratch pen transparency `0..=100` to alpha `0..=1` (`scratch3_pen/index.js:297-299`).
#[inline]
pub fn transparency_to_alpha(transparency: f64) -> f64 {
    1.0 - (transparency / 100.0)
}

/// Clamp a requested pen diameter (`scratch3_pen/index.js:128-140`).
///
/// When `misc_limits` is `true` (default Scratch behavior), clamps to `1..=1200`.
/// When `misc_limits` is `false` (TurboWarp unlimited / high-quality pen), clamps to `>= 0`.
#[inline]
pub fn clamp_pen_size(requested_size: f64, misc_limits: bool) -> f64 {
    if !misc_limits {
        return requested_size.max(0.0);
    }
    requested_size.clamp(PEN_SIZE_MIN, PEN_SIZE_MAX)
}

/// Convert HSV (`h` in `[0, 360)`, `s` in `[0, 1]`, `v` in `[0, 1]`) to integer RGB `[0..=255]`
/// matching `Color.hsvToRgb` (`scratch-vm/src/util/color.js:117-176`).
pub fn hsv_to_rgb_u8(h_deg: f64, s: f64, v: f64) -> [u8; 3] {
    let mut h = h_deg;
    if !(0.0..360.0).contains(&h) {
        h %= 360.0;
        if h < 0.0 {
            h += 360.0;
        }
    }
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);

    let i = (h / 60.0).floor() as i32;
    let f = (h / 60.0) - (i as f64);
    let p = v * (1.0 - s);
    let q = v * (1.0 - (s * f));
    let t = v * (1.0 - (s * (1.0 - f)));

    let (r, g, b) = match i {
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        5 => (v, p, q),
        _ => (v, t, p),
    };

    [
        (r * 255.0).floor().clamp(0.0, 255.0) as u8,
        (g * 255.0).floor().clamp(0.0, 255.0) as u8,
        (b * 255.0).floor().clamp(0.0, 255.0) as u8,
    ]
}

/// Convert RGB `[0..=255]` (float channels for `mix_rgb` precision) to HSV
/// `(h in [0, 360), s in [0, 1], v in [0, 1])` matching `Color.rgbToHsv`
/// (`scratch-vm/src/util/color.js:183-203`).
pub fn rgb_to_hsv(r: f64, g: f64, b: f64) -> [f64; 3] {
    let rf = r / 255.0;
    let gf = g / 255.0;
    let bf = b / 255.0;

    let x = rf.min(gf).min(bf);
    let v = rf.max(gf).max(bf);

    let mut h = 0.0;
    let mut s = 0.0;
    if (x - v).abs() > f64::EPSILON {
        let f = if (rf - x).abs() <= f64::EPSILON {
            gf - bf
        } else if (gf - x).abs() <= f64::EPSILON {
            bf - rf
        } else {
            rf - gf
        };
        let i = if (rf - x).abs() <= f64::EPSILON {
            3.0
        } else if (gf - x).abs() <= f64::EPSILON {
            5.0
        } else {
            1.0
        };
        h = (i - (f / (v - x))) * 60.0;
        if (h - 360.0).abs() <= 1e-9 || h >= 360.0 {
            h = 0.0;
        }
        s = (v - x) / v;
    }

    [h, s, v]
}

/// Linearly interpolate two RGB triples (`scratch-vm/src/util/color.js:212-221`).
fn mix_rgb(rgb0: [f64; 3], rgb1: [f64; 3], fraction1: f64) -> [f64; 3] {
    if fraction1 <= 0.0 {
        return rgb0;
    }
    if fraction1 >= 1.0 {
        return rgb1;
    }
    let fraction0 = 1.0 - fraction1;
    [
        fraction0 * rgb0[0] + fraction1 * rgb1[0],
        fraction0 * rgb0[1] + fraction1 * rgb1[1],
        fraction0 * rgb0[2] + fraction1 * rgb1[2],
    ]
}

/// Parse a `#RGB` or `#RRGGBB` hex string matching `Color.hexToRgb`
/// (`scratch-vm/src/util/color.js:58-83`).
pub fn hex_to_rgb(hex: &str) -> Option<[u8; 3]> {
    let stripped = hex.strip_prefix('#').unwrap_or(hex);
    let parsed = u32::from_str_radix(stripped, 16).ok()?;
    match stripped.len() {
        6 => Some([
            ((parsed >> 16) & 0xff) as u8,
            ((parsed >> 8) & 0xff) as u8,
            (parsed & 0xff) as u8,
        ]),
        3 => {
            let r = ((parsed >> 8) & 0xf) as u8;
            let g = ((parsed >> 4) & 0xf) as u8;
            let b = (parsed & 0xf) as u8;
            Some([(r << 4) | r, (g << 4) | g, (b << 4) | b])
        }
        _ => None,
    }
}

/// Convert Scratch HSVA (`color`, `saturation`, `brightness`, `transparency` in `0..=100`)
/// into straight `[r, g, b, a]` in `0.0..=1.0` (`scratch3_pen/index.js:667-677`).
pub fn scratch_hsva_to_rgba4f(color_hsv: [f64; 3], transparency: f64) -> [f32; 4] {
    let rgb = hsv_to_rgb_u8(
        color_hsv[0] * 360.0 / 100.0,
        color_hsv[1] / 100.0,
        color_hsv[2] / 100.0,
    );
    let alpha = transparency_to_alpha(clamp_color_param(transparency));
    [
        (rgb[0] as f64 / 255.0) as f32,
        (rgb[1] as f64 / 255.0) as f32,
        (rgb[2] as f64 / 255.0) as f32,
        alpha as f32,
    ]
}

/// Per-target pen state (`scratch3_pen/index.js:40-46, 86-99`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PenState {
    /// Whether the pen draws lines as the target moves (`scratch3_pen/index.js:88`).
    pub pen_down: bool,
    /// `[color, saturation, brightness]` in Scratch `0..=100` space (`scratch3_pen/index.js:89-91`).
    pub color_hsv: [f64; 3],
    /// Transparency in `0..=100`, where `0` is opaque and `100` is transparent
    /// (`scratch3_pen/index.js:92`).
    pub transparency: f64,
    /// Pen diameter in stage pixels (`scratch3_pen/index.js:96`).
    pub diameter: f64,
    /// Associated pen layer skin ID in `rw_stage_render::StageRenderer`, if bound.
    pub pen_skin_id: Option<SkinId>,
    /// Cached straight-alpha RGBA color matching `penAttributes.color4f`
    /// (`scratch3_pen/index.js:95, 667-677`).
    color4f: [f32; 4],
    /// Legacy Scratch 2.0 shade value in `0..200` (`scratch3_pen/index.js:93, 796-860`).
    shade: f64,
}

impl Default for PenState {
    fn default() -> Self {
        // scratch3_pen/index.js:86-99
        Self {
            pen_down: false,
            color_hsv: [
                DEFAULT_PEN_COLOR,
                DEFAULT_PEN_SATURATION,
                DEFAULT_PEN_BRIGHTNESS,
            ],
            transparency: DEFAULT_PEN_TRANSPARENCY,
            diameter: DEFAULT_PEN_DIAMETER,
            pen_skin_id: None,
            color4f: [0.0, 0.0, 1.0, 1.0],
            shade: DEFAULT_PEN_SHADE,
        }
    }
}

impl PenState {
    /// Create a default per-target pen state (`scratch3_pen/index.js:86-99`).
    pub fn new() -> Self {
        Self::default()
    }

    /// Create a pen state bound to an existing `StageRenderer` pen skin.
    pub fn with_pen_skin(pen_skin_id: SkinId) -> Self {
        Self {
            pen_skin_id: Some(pen_skin_id),
            ..Self::default()
        }
    }

    /// Current straight RGBA color `[r, g, b, a]` in `0.0..=1.0`.
    pub const fn color4f(&self) -> [f32; 4] {
        self.color4f
    }

    /// Convert to `rw_stage_render::PenAttributes` for rendering calls.
    pub fn pen_attributes(&self) -> PenAttributes {
        PenAttributes {
            color4f: self.color4f,
            diameter: self.diameter as f32,
        }
    }

    /// Recompute cached `color4f` from `color_hsv` and `transparency`
    /// (`scratch3_pen/index.js:667-677`).
    pub fn update_pen_color(&mut self) {
        self.color4f = scratch_hsva_to_rgba4f(self.color_hsv, self.transparency);
    }

    /// Set a single Scratch pen color parameter (`scratch3_pen/index.js:687-705, 728-731`).
    pub fn set_color_param(&mut self, param: PenColorParam, value: f64) {
        match param {
            PenColorParam::Color => self.color_hsv[0] = wrap_color(value),
            PenColorParam::Saturation => self.color_hsv[1] = clamp_color_param(value),
            PenColorParam::Brightness => self.color_hsv[2] = clamp_color_param(value),
            PenColorParam::Transparency => self.transparency = clamp_color_param(value),
        }
        self.update_pen_color();
    }

    /// Change a single Scratch pen color parameter by `delta`
    /// (`scratch3_pen/index.js:687-705, 715-718`).
    pub fn change_color_param(&mut self, param: PenColorParam, delta: f64) {
        match param {
            PenColorParam::Color => self.color_hsv[0] = wrap_color(self.color_hsv[0] + delta),
            PenColorParam::Saturation => {
                self.color_hsv[1] = clamp_color_param(self.color_hsv[1] + delta)
            }
            PenColorParam::Brightness => {
                self.color_hsv[2] = clamp_color_param(self.color_hsv[2] + delta)
            }
            PenColorParam::Transparency => {
                self.transparency = clamp_color_param(self.transparency + delta)
            }
        }
        self.update_pen_color();
    }

    /// Set pen color from a `#RGB` / `#RRGGBB` hex string (`scratch3_pen/index.js:610-658`).
    /// Invalid hex strings resolve to opaque black, matching upstream lines 616-622.
    pub fn set_color_hex(&mut self, hex: &str) {
        let [r, g, b] = hex_to_rgb(hex).unwrap_or([0, 0, 0]);
        self.transparency = 0.0;
        self.apply_rgb_to_hsv(r, g, b);
    }

    /// Set pen color from a Scratch 24-bit RGB or 32-bit ARGB integer
    /// (`scratch3_pen/index.js:623-658`).
    pub fn set_color_decimal(&mut self, decimal: i64) {
        let a = ((decimal >> 24) & 0xff) as u8;
        let r = ((decimal >> 16) & 0xff) as u8;
        let g = ((decimal >> 8) & 0xff) as u8;
        let b = (decimal & 0xff) as u8;
        let effective_alpha = if a > 0 { a } else { 255 };
        self.transparency = 100.0 * (1.0 - (effective_alpha as f64 / 255.0));
        self.apply_rgb_to_hsv(r, g, b);
    }

    fn apply_rgb_to_hsv(&mut self, r: u8, g: u8, b: u8) {
        let [h, s, v] = rgb_to_hsv(r as f64, g as f64, b as f64);
        self.color_hsv = [(h / 360.0) * 100.0, s * 100.0, v * 100.0];
        // Set legacy shade the same way Scratch 2 did (scratch3_pen/index.js:655-656)
        self.shade = self.color_hsv[2] / 2.0;
        self.update_pen_color();
    }

    /// Set pen diameter, clamped to `1..=1200` (`scratch3_pen/index.js:753-759`).
    pub fn set_size(&mut self, size: f64) {
        self.set_size_with_limits(size, true);
    }

    /// Set pen diameter with configurable `misc_limits` (`scratch3_pen/index.js:128-140`).
    pub fn set_size_with_limits(&mut self, size: f64, misc_limits: bool) {
        self.diameter = clamp_pen_size(size, misc_limits);
    }

    /// Change pen diameter by `delta`, clamped to `1..=1200` (`scratch3_pen/index.js:739-745`).
    pub fn change_size(&mut self, delta: f64) {
        self.change_size_with_limits(delta, true);
    }

    /// Change pen diameter by `delta` with configurable `misc_limits`
    /// (`scratch3_pen/index.js:128-140, 742-745`).
    pub fn change_size_with_limits(&mut self, delta: f64, misc_limits: bool) {
        self.diameter = clamp_pen_size(self.diameter + delta, misc_limits);
    }

    /// Legacy Scratch 2.0 `set pen color to [HUE]` (`scratch3_pen/index.js:768-777`).
    pub fn set_legacy_hue(&mut self, hue: f64) {
        self.set_color_param(PenColorParam::Color, hue / 2.0);
        self.set_color_param(PenColorParam::Transparency, 0.0);
        self.legacy_update_pen_color();
    }

    /// Legacy Scratch 2.0 `change pen color by [HUE]` (`scratch3_pen/index.js:785-794`).
    pub fn change_legacy_hue(&mut self, delta: f64) {
        self.change_color_param(PenColorParam::Color, delta / 2.0);
        self.legacy_update_pen_color();
    }

    /// Legacy Scratch 2.0 `set pen shade to [SHADE]` (`scratch3_pen/index.js:805-820`).
    pub fn set_legacy_shade(&mut self, shade: f64) {
        let mut new_shade = shade % 200.0;
        if new_shade < 0.0 {
            new_shade += 200.0;
        }
        self.shade = new_shade;
        self.legacy_update_pen_color();
    }

    /// Legacy Scratch 2.0 `change pen shade by [SHADE]` (`scratch3_pen/index.js:829-836`).
    pub fn change_legacy_shade(&mut self, delta: f64) {
        self.set_legacy_shade(self.shade + delta);
    }

    /// Update HSV & RGB from legacy hue + shade (`scratch3_pen/index.js:843-860`).
    fn legacy_update_pen_color(&mut self) {
        let base = hsv_to_rgb_u8(self.color_hsv[0] * 360.0 / 100.0, 1.0, 1.0);
        let base_f = [base[0] as f64, base[1] as f64, base[2] as f64];
        let shade = if self.shade > 100.0 {
            200.0 - self.shade
        } else {
            self.shade
        };
        let mixed = if shade < 50.0 {
            mix_rgb([0.0, 0.0, 0.0], base_f, (10.0 + shade) / 60.0)
        } else {
            mix_rgb(base_f, [255.0, 255.0, 255.0], (shade - 50.0) / 60.0)
        };
        let [h, s, v] = rgb_to_hsv(mixed[0], mixed[1], mixed[2]);
        self.color_hsv = [100.0 * h / 360.0, 100.0 * s, 100.0 * v];
        self.update_pen_color();
    }

    /// Direct helper: clear the pen skin bound to this state (`scratch3_pen/index.js:530-536`).
    pub fn pen_clear(&self, renderer: &mut StageRenderer) -> bool {
        if let Some(skin_id) = self.pen_skin_id {
            renderer.pen_clear(skin_id);
            true
        } else {
            false
        }
    }

    /// Direct helper: draw a single rounded pen dot at `(x, y)` (`scratch3_pen/index.js:570-574`).
    pub fn pen_point(&self, renderer: &mut StageRenderer, x: f64, y: f64) -> bool {
        if let Some(skin_id) = self.pen_skin_id {
            renderer.pen_point(skin_id, self.pen_attributes(), x, y);
            true
        } else {
            false
        }
    }

    /// Direct helper: draw a pen line segment from `(x0, y0)` to `(x1, y1)`
    /// (`scratch3_pen/index.js:208`).
    pub fn pen_line(
        &self,
        renderer: &mut StageRenderer,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
    ) -> bool {
        if let Some(skin_id) = self.pen_skin_id {
            renderer.pen_line(skin_id, self.pen_attributes(), x0, y0, x1, y1);
            true
        } else {
            false
        }
    }

    /// Direct helper: stamp a drawable onto this pen skin (`scratch3_pen/index.js:546-552`).
    pub fn pen_stamp(&self, renderer: &mut StageRenderer, stamp_drawable_id: DrawableId) -> bool {
        if let Some(skin_id) = self.pen_skin_id {
            renderer.pen_stamp(skin_id, stamp_drawable_id);
            true
        } else {
            false
        }
    }
}

/// Extension manager coordinating the shared stage pen layer and per-target [`PenState`]s
/// (`scratch3_pen/index.js:53-80`).
#[derive(Clone, Debug)]
pub struct PenExtension {
    pen_skin_id: Option<SkinId>,
    pen_drawable_id: Option<DrawableId>,
    targets: HashMap<String, PenState>,
    misc_limits: bool,
}

impl Default for PenExtension {
    fn default() -> Self {
        Self::new()
    }
}

impl PenExtension {
    /// Create a new Pen extension controller with standard Scratch limits enabled.
    pub fn new() -> Self {
        Self {
            pen_skin_id: None,
            pen_drawable_id: None,
            targets: HashMap::new(),
            misc_limits: true,
        }
    }

    /// Configure whether Scratch `miscLimits` (`1..=1200` pen size cap) are enforced.
    pub fn set_misc_limits(&mut self, enabled: bool) {
        self.misc_limits = enabled;
    }

    /// Return the currently allocated pen layer skin ID, if created.
    pub const fn pen_skin_id(&self) -> Option<SkinId> {
        self.pen_skin_id
    }

    /// Return the currently allocated pen layer drawable ID, if created.
    pub const fn pen_drawable_id(&self) -> Option<DrawableId> {
        self.pen_drawable_id
    }

    /// Lazily create and attach the pen layer skin + drawable in `StageRenderer`
    /// (`scratch3_pen/index.js:148-159`).
    pub fn ensure_pen_layer(&mut self, renderer: &mut StageRenderer) -> SkinId {
        if let Some(skin_id) = self.pen_skin_id {
            return skin_id;
        }
        let skin_id = renderer.create_pen_skin();
        if let Some(drawable_id) = renderer.create_drawable(PEN_LAYER_GROUP) {
            renderer.mark_drawable_as_noninteractive(drawable_id);
            renderer.update_drawable_skin_id(drawable_id, skin_id);
            self.pen_drawable_id = Some(drawable_id);
        }
        self.pen_skin_id = Some(skin_id);
        for state in self.targets.values_mut() {
            state.pen_skin_id = Some(skin_id);
        }
        skin_id
    }

    /// Get or initialize a target's [`PenState`] (`scratch3_pen/index.js:166-173`).
    pub fn target_state_mut(&mut self, target_id: &str) -> &mut PenState {
        let skin_id = self.pen_skin_id;
        self.targets
            .entry(target_id.to_owned())
            .or_insert_with(|| PenState {
                pen_skin_id: skin_id,
                ..PenState::default()
            })
    }

    /// Read a target's [`PenState`] if it exists.
    pub fn target_state(&self, target_id: &str) -> Option<&PenState> {
        self.targets.get(target_id)
    }

    /// Clone a source target's pen state to a newly cloned target (`scratch3_pen/index.js:182-192`).
    pub fn clone_target_state(&mut self, source_id: &str, new_id: &str) {
        if let Some(src) = self.targets.get(source_id).cloned() {
            self.targets.insert(new_id.to_owned(), src);
        }
    }

    /// Remove a destroyed target's pen state.
    pub fn remove_target_state(&mut self, target_id: &str) {
        self.targets.remove(target_id);
    }

    /// Execute `pen_clear` (`erase all`, `scratch3_pen/index.js:530-536`).
    pub fn pen_clear(&mut self, renderer: &mut StageRenderer) {
        let skin_id = self.ensure_pen_layer(renderer);
        renderer.pen_clear(skin_id);
    }

    /// Execute `pen_stamp` (`stamp`, `scratch3_pen/index.js:543-552`).
    pub fn pen_stamp(&mut self, stamp_drawable_id: DrawableId, renderer: &mut StageRenderer) {
        let skin_id = self.ensure_pen_layer(renderer);
        renderer.pen_stamp(skin_id, stamp_drawable_id);
    }

    /// Execute `pen_penDown` (`pen down`, `scratch3_pen/index.js:559-575`).
    pub fn pen_down(&mut self, target_id: &str, x: f64, y: f64, renderer: &mut StageRenderer) {
        let skin_id = self.ensure_pen_layer(renderer);
        let state = self.target_state_mut(target_id);
        state.pen_down = true;
        state.pen_skin_id = Some(skin_id);
        let attrs = state.pen_attributes();
        renderer.pen_point(skin_id, attrs, x, y);
    }

    /// Execute `pen_penUp` (`pen up`, `scratch3_pen/index.js:582-592`).
    pub fn pen_up(&mut self, target_id: &str) {
        let state = self.target_state_mut(target_id);
        state.pen_down = false;
    }

    /// Direct helper to draw a pen point using the target's current pen attributes.
    pub fn pen_point(&mut self, target_id: &str, x: f64, y: f64, renderer: &mut StageRenderer) {
        let skin_id = self.ensure_pen_layer(renderer);
        let attrs = self.target_state_mut(target_id).pen_attributes();
        renderer.pen_point(skin_id, attrs, x, y);
    }

    /// Direct helper to draw a pen line using the target's current pen attributes.
    pub fn pen_line(
        &mut self,
        target_id: &str,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        renderer: &mut StageRenderer,
    ) {
        let skin_id = self.ensure_pen_layer(renderer);
        let attrs = self.target_state_mut(target_id).pen_attributes();
        renderer.pen_line(skin_id, attrs, x0, y0, x1, y1);
    }

    /// Handle sprite movement (`scratch3_pen/index.js:202-212`).
    /// Draws a pen line only when the target's pen is down and `is_force` is `false`.
    #[allow(clippy::too_many_arguments)]
    pub fn on_target_moved(
        &mut self,
        target_id: &str,
        old_x: f64,
        old_y: f64,
        new_x: f64,
        new_y: f64,
        is_force: bool,
        renderer: &mut StageRenderer,
    ) {
        if is_force {
            return;
        }
        let Some(state) = self.targets.get(target_id) else {
            return;
        };
        if !state.pen_down {
            return;
        }
        let attrs = state.pen_attributes();
        let skin_id = self.ensure_pen_layer(renderer);
        renderer.pen_line(skin_id, attrs, old_x, old_y, new_x, new_y);
    }

    /// Set a pen color parameter on a target (`scratch3_pen/index.js:728-731`).
    pub fn set_color_param(&mut self, target_id: &str, param: PenColorParam, value: f64) {
        self.target_state_mut(target_id)
            .set_color_param(param, value);
    }

    /// Change a pen color parameter on a target (`scratch3_pen/index.js:715-718`).
    pub fn change_color_param(&mut self, target_id: &str, param: PenColorParam, delta: f64) {
        self.target_state_mut(target_id)
            .change_color_param(param, delta);
    }

    /// Set a target's pen size respecting `misc_limits` (`scratch3_pen/index.js:753-759`).
    pub fn set_size(&mut self, target_id: &str, size: f64) {
        let limits = self.misc_limits;
        self.target_state_mut(target_id)
            .set_size_with_limits(size, limits);
    }

    /// Change a target's pen size respecting `misc_limits` (`scratch3_pen/index.js:739-745`).
    pub fn change_size(&mut self, target_id: &str, delta: f64) {
        let limits = self.misc_limits;
        self.target_state_mut(target_id)
            .change_size_with_limits(delta, limits);
    }
}
