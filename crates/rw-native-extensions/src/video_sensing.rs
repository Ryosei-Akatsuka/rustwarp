//! Scratch 3.0 Video Sensing extension (`videoSensing`).
//!
//! Ported formula-for-formula from:
//! - `reference/scratch-vm/src/extensions/scratch3_video_sensing/index.js`
//! - `reference/scratch-vm/src/extensions/scratch3_video_sensing/library.js`
//! - `reference/scratch-vm/src/extensions/scratch3_video_sensing/math.js`
//! - `reference/scratch-vm/src/io/video.js`
//!
//! License: GPL-3.0-only (ported from LLK/TurboWarp scratch-vm).

use std::collections::HashMap;
use std::f64::consts::PI;

use rw_stage_render::{DrawableId, Rectangle, StageRenderer};
use serde::{Deserialize, Serialize};

/// Target custom-state key (`scratch3_video_sensing/index.js:136-138`).
pub const VIDEO_SENSING_STATE_KEY: &str = "Scratch.videoSensing";

/// Analysis frame width (`scratch3_video_sensing/library.js:16`, `index.js:129`).
pub const ANALYSIS_WIDTH: u32 = 480;

/// Analysis frame height (`scratch3_video_sensing/library.js:22`, `index.js:129`).
pub const ANALYSIS_HEIGHT: u32 = 360;

/// Minimum interval between frame analyses in milliseconds
/// (`scratch3_video_sensing/index.js:119-121`).
pub const ANALYSIS_INTERVAL_MS: u64 = 33;

/// Default video preview transparency (`scratch3_video_sensing/index.js:162, 412`).
pub const DEFAULT_VIDEO_TRANSPARENCY: f64 = 50.0;

/// Global motion magnitude scale (`scratch3_video_sensing/library.js:32`).
pub const AMOUNT_SCALE: f64 = 100.0;

/// Local (per-sprite) motion magnitude scale (`scratch3_video_sensing/library.js:44`).
pub const LOCAL_AMOUNT_SCALE: f64 = AMOUNT_SCALE * 2e-4;

/// Minimum motion amount required to update global motion direction
/// (`scratch3_video_sensing/library.js:51`).
pub const MOTION_THRESHOLD: f64 = 10.0;

/// Analysis window radius (`scratch3_video_sensing/library.js:58`).
pub const WINSIZE: usize = 8;

/// Maximum motion amount ceiling (`scratch3_video_sensing/library.js:65`).
pub const MAX_MOTION_AMOUNT: f64 = 100.0;

/// Minimum motion amount required to update local sprite motion direction
/// (`scratch3_video_sensing/library.js:72`).
pub const LOCAL_MOTION_THRESHOLD: f64 = MOTION_THRESHOLD / 3.0;

/// Radian-to-degree multiplier (`scratch3_video_sensing/math.js:5`).
const TO_DEGREE: f64 = 180.0 / PI;

/// Video preview / capture state (`scratch3_video_sensing/index.js:57-66`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VideoState {
    /// Video turned off (`"off"`).
    #[default]
    Off,
    /// Video turned on with default horizontal mirroring (`"on"`).
    On,
    /// Video turned on without horizontal mirroring (`"on-flipped"`).
    OnFlipped,
}

impl VideoState {
    /// Parse a Scratch block `VIDEO_STATE` string (`scratch3_video_sensing/index.js:57-66`).
    pub fn from_scratch_str(s: &str) -> Option<Self> {
        match s {
            "off" => Some(Self::Off),
            "on" => Some(Self::On),
            "on-flipped" => Some(Self::OnFlipped),
            _ => None,
        }
    }

    /// Canonical Scratch string value (`scratch3_video_sensing/index.js:57-66`).
    pub const fn as_scratch_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::On => "on",
            Self::OnFlipped => "on-flipped",
        }
    }

    /// Whether the video feed is active.
    pub const fn is_enabled(self) -> bool {
        !matches!(self, Self::Off)
    }

    /// Whether the video feed is mirrored (`scratch3_video_sensing/index.js:584`).
    pub const fn is_mirrored(self) -> bool {
        matches!(self, Self::On)
    }
}

/// Attribute reported by `video [ATTRIBUTE] on [SUBJECT]`
/// (`scratch3_video_sensing/index.js:31-37`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SensingAttribute {
    Motion,
    Direction,
}

impl SensingAttribute {
    /// Parse a Scratch block attribute string (`scratch3_video_sensing/index.js:31-37`).
    pub fn from_scratch_str(s: &str) -> Option<Self> {
        match s {
            "motion" => Some(Self::Motion),
            "direction" => Some(Self::Direction),
            _ => None,
        }
    }
}

/// Subject queried by `video [ATTRIBUTE] on [SUBJECT]`
/// (`scratch3_video_sensing/index.js:44-50`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SensingSubject {
    Stage,
    Sprite,
}

impl SensingSubject {
    /// Parse a Scratch block subject string (`scratch3_video_sensing/index.js:44-50`).
    pub fn from_scratch_str(s: &str) -> Option<Self> {
        match s {
            "Stage" => Some(Self::Stage),
            "this sprite" => Some(Self::Sprite),
            _ => None,
        }
    }
}

/// Raw RGBA8 video frame (`scratch-vm/src/io/video.js:44-59`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    /// Top-down RGBA8 pixel bytes (`len() == width * height * 4`).
    pub rgba: Vec<u8>,
}

impl VideoFrame {
    /// Construct a new RGBA8 frame after validating its byte length.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        if rgba.len() != expected {
            return None;
        }
        Some(Self {
            width,
            height,
            rgba,
        })
    }
}

/// Thin platform trait supplying webcam / video frames on Native and Web (`wasm32`)
/// (`scratch-vm/src/io/video.js:7-15, 74-121`).
pub trait VideoFrameProvider {
    /// Request camera / video capture activation. Returns `true` when ready.
    fn enable_video(&mut self) -> bool;

    /// Disable video capture and release camera resources.
    fn disable_video(&mut self);

    /// Update mirroring state (`true` for `VideoState::On`, `false` for `VideoState::OnFlipped`).
    fn set_mirror(&mut self, mirror: bool);

    /// Update preview transparency (`0..=100`, where `0` is opaque and `100` is invisible).
    fn set_transparency(&mut self, transparency: f64);

    /// Fetch the most recent frame at the requested dimensions.
    /// Return unmirrored pixels. The detector and preview apply the orientation.
    fn get_frame(&mut self, width: u32, height: u32, mirror: bool) -> Option<VideoFrame>;

    /// Device failure, if capture could not start or the stream stopped.
    fn failure(&self) -> Option<&str> {
        None
    }
}

/// Deterministic queue-backed [`VideoFrameProvider`] for tests and headless verification.
#[derive(Clone, Debug, Default)]
pub struct MockVideoFrameProvider {
    pub enabled: bool,
    pub mirror: bool,
    pub transparency: f64,
    frames: Vec<VideoFrame>,
    cursor: usize,
}

impl MockVideoFrameProvider {
    /// Create a mock provider preloaded with a sequence of frames.
    pub fn new(frames: Vec<VideoFrame>) -> Self {
        Self {
            enabled: false,
            mirror: true,
            transparency: DEFAULT_VIDEO_TRANSPARENCY,
            frames,
            cursor: 0,
        }
    }

    /// Push an additional frame into the mock queue.
    pub fn push_frame(&mut self, frame: VideoFrame) {
        self.frames.push(frame);
    }
}

impl VideoFrameProvider for MockVideoFrameProvider {
    fn enable_video(&mut self) -> bool {
        self.enabled = true;
        true
    }

    fn disable_video(&mut self) {
        self.enabled = false;
    }

    fn set_mirror(&mut self, mirror: bool) {
        self.mirror = mirror;
    }

    fn set_transparency(&mut self, transparency: f64) {
        self.transparency = transparency.clamp(0.0, 100.0);
    }

    fn get_frame(&mut self, _width: u32, _height: u32, _mirror: bool) -> Option<VideoFrame> {
        if !self.enabled || self.cursor >= self.frames.len() {
            return None;
        }
        let frame = self.frames[self.cursor].clone();
        self.cursor += 1;
        Some(frame)
    }
}

/// Solve the 2×2 Lucas-Kanade optical flow system via Cramer's rule with singular fallback.
/// Exact port of `motionVector` (`scratch3_video_sensing/math.js:25-49`).
#[inline]
pub fn motion_vector(a2: f64, a1b2: f64, b1: f64, c2: f64, c1: f64) -> (f64, f64) {
    let delta = (a1b2 * a1b2) - (a2 * b1);
    if delta != 0.0 {
        // Non-singular system — solve by Cramer's rule (math.js:29-34)
        let delta_x = -((c1 * a1b2) - (c2 * b1));
        let delta_y = -((a1b2 * c2) - (a2 * c1));
        let inv_delta = 8.0 / delta;
        (delta_x * inv_delta, delta_y * inv_delta)
    } else {
        // Singular system — optical flow in gradient direction (math.js:36-46)
        let norm = ((a1b2 + a2) * (a1b2 + a2)) + ((b1 + a1b2) * (b1 + a1b2));
        if norm != 0.0 {
            let inv_grad_norm = 8.0 / norm;
            let temp = -(c1 + c2) * inv_grad_norm;
            ((a1b2 + a2) * temp, (b1 + a1b2) * temp)
        } else {
            (0.0, 0.0)
        }
    }
}

/// Convert standard atan2 degrees (`-180..=180`) to Scratch direction degrees (`-180..=180`,
/// where `0` = up, `90` = right, `±180` = down, `-90` = left).
/// Exact port of `scratchDegrees` (`scratch3_video_sensing/math.js:57-59`).
#[inline]
pub fn scratch_degrees(degrees: f64) -> f64 {
    (degrees + 270.0).rem_euclid(360.0) - 180.0
}

/// Scratch-direction `atan2(y, x)` (`scratch3_video_sensing/math.js:68-70`).
#[inline]
pub fn scratch_atan2(y: f64, x: f64) -> f64 {
    scratch_degrees(y.atan2(x) * TO_DEGREE)
}

/// Per-target cached motion state (`scratch3_video_sensing/index.js:144-150`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TargetMotionState {
    pub motion_frame_number: u64,
    pub motion_amount: f64,
    pub motion_direction: f64,
}

/// Scratch 3.0 optical-flow video motion detector operating on a `480×360` analysis grid.
/// Exact port of `VideoMotion` (`scratch3_video_sensing/library.js:80-382`).
#[derive(Clone, Debug)]
pub struct VideoMotion {
    frame_number: u64,
    last_analyzed_frame: u64,
    motion_amount: f64,
    motion_direction: f64,
    has_curr: bool,
    has_prev: bool,
    /// Red-channel (`pixel & 0xff` on little-endian RGBA) `480×360` current frame buffer
    /// (`scratch3_video_sensing/library.js:132, 172-174`).
    curr: Vec<u8>,
    /// Red-channel `480×360` previous frame buffer (`scratch3_video_sensing/library.js:139`).
    prev: Vec<u8>,
}

impl Default for VideoMotion {
    fn default() -> Self {
        Self::new()
    }
}

impl VideoMotion {
    /// Create a new `480×360` optical-flow motion detector (`library.js:81-140`).
    pub fn new() -> Self {
        let len = (ANALYSIS_WIDTH as usize) * (ANALYSIS_HEIGHT as usize);
        Self {
            frame_number: 0,
            last_analyzed_frame: 0,
            motion_amount: 0.0,
            motion_direction: 0.0,
            has_curr: false,
            has_prev: false,
            curr: vec![0u8; len],
            prev: vec![0u8; len],
        }
    }

    /// Clear previous frames and reset motion state (`library.js:146-151`).
    pub fn reset(&mut self) {
        self.frame_number = 0;
        self.last_analyzed_frame = 0;
        self.motion_amount = 0.0;
        self.motion_direction = 0.0;
        self.has_curr = false;
        self.has_prev = false;
    }

    /// Number of frames ingested since construction or reset.
    pub const fn frame_number(&self) -> u64 {
        self.frame_number
    }

    /// Latest global stage motion amount (`-1` if fewer than 2 frames, otherwise `0..=100`).
    pub const fn motion_amount(&self) -> f64 {
        self.motion_amount
    }

    /// Latest global stage motion direction in Scratch degrees (`-180..=180`, or `-1` before 2 frames).
    pub const fn motion_direction(&self) -> f64 {
        self.motion_direction
    }

    /// Ingest an RGBA8 frame, resampling to the `480×360` analysis grid and optionally mirroring
    /// horizontally (`library.js:158-175`).
    pub fn add_frame_rgba(&mut self, width: u32, height: u32, rgba: &[u8], mirror: bool) -> bool {
        let Some(expected) = (width as usize).checked_mul(height as usize).and_then(|n| n.checked_mul(4)) else {
            return false;
        };
        if width == 0 || height == 0 || rgba.len() != expected {
            return false;
        }

        self.frame_number += 1;
        std::mem::swap(&mut self.prev, &mut self.curr);
        self.has_prev = self.has_curr;
        self.has_curr = true;

        let dst_w = ANALYSIS_WIDTH as usize;
        let dst_h = ANALYSIS_HEIGHT as usize;

        if width == ANALYSIS_WIDTH && height == ANALYSIS_HEIGHT && !mirror {
            // Fast path matching `this._curr[i] = this.curr[i] & 0xff` (red byte of RGBA)
            // (`scratch3_video_sensing/library.js:172-174`).
            for (i, dst) in self.curr.iter_mut().enumerate() {
                *dst = rgba[i * 4];
            }
        } else {
            let src_w = width as usize;
            let src_h = height as usize;
            for y in 0..dst_h {
                let sy = (y * src_h) / dst_h;
                let src_row = sy * src_w;
                let dst_row = y * dst_w;
                for x in 0..dst_w {
                    let sx = if mirror {
                        src_w - 1 - ((x * src_w) / dst_w)
                    } else {
                        (x * src_w) / dst_w
                    };
                    self.curr[dst_row + x] = rgba[(src_row + sx) * 4];
                }
            }
        }

        true
    }

    /// Ingest a [`VideoFrame`] (`library.js:158-175`).
    pub fn add_frame(&mut self, frame: &VideoFrame, mirror: bool) -> bool {
        self.add_frame_rgba(frame.width, frame.height, &frame.rgba, mirror)
    }

    /// Analyze the current frame against the previous frame on the `480×360` grid to compute
    /// global motion amount (`0..=100`) and direction (`-180..=180` Scratch degrees).
    /// Exact port of `VideoMotion.analyzeFrame` (`scratch3_video_sensing/library.js:181-270`).
    pub fn analyze_frame(&mut self) {
        if !self.has_curr || !self.has_prev {
            self.motion_amount = -1.0;
            self.motion_direction = -1.0;
            return;
        }
        if self.last_analyzed_frame == self.frame_number {
            return;
        }
        self.last_analyzed_frame = self.frame_number;

        let width = ANALYSIS_WIDTH as usize;
        let height = ANALYSIS_HEIGHT as usize;
        let win_step = (WINSIZE * 2) + 1;
        let wmax = width - WINSIZE - 1;
        let hmax = height - WINSIZE - 1;
        let win_step_f = win_step as f64;

        let mut uu = 0.0;
        let mut vv = 0.0;
        let mut n = 0usize;

        let mut i = WINSIZE + 1;
        while i < hmax {
            let mut j = WINSIZE + 1;
            while j < wmax {
                let mut a2 = 0.0;
                let mut a1b2 = 0.0;
                let mut b1 = 0.0;
                let mut c1 = 0.0;
                let mut c2 = 0.0;

                // Block-matching spatial & temporal gradient accumulation (library.js:221-244)
                for y in (i - WINSIZE)..=(i + WINSIZE) {
                    let row = y * width;
                    for x in (j - WINSIZE)..=(j + WINSIZE) {
                        let addr = row + x;
                        let grad_t = self.prev[addr] as f64 - self.curr[addr] as f64;
                        let grad_x = self.curr[addr - 1] as f64 - self.curr[addr + 1] as f64;
                        let grad_y =
                            self.curr[addr - width] as f64 - self.curr[addr + width] as f64;

                        a2 += grad_x * grad_x;
                        a1b2 += grad_x * grad_y;
                        b1 += grad_y * grad_y;
                        c2 += grad_x * grad_t;
                        c1 += grad_y * grad_t;
                    }
                }

                let (u, v) = motion_vector(a2, a1b2, b1, c2, c1);
                if -win_step_f < u && u < win_step_f && -win_step_f < v && v < win_step_f {
                    uu += u;
                    vv += v;
                    n += 1;
                }

                j += win_step;
            }
            i += win_step;
        }

        if n > 0 {
            uu /= n as f64;
            vv /= n as f64;
        }

        // Scale magnitude and clamp to 0..=100 (library.js:265-269)
        self.motion_amount = (AMOUNT_SCALE * uu.hypot(vv))
            .round()
            .clamp(0.0, MAX_MOTION_AMOUNT);
        if self.motion_amount > MOTION_THRESHOLD {
            self.motion_direction = scratch_atan2(vv, uu);
        }
    }

    /// Compute local motion inside a Scratch-coordinate bounding rectangle with an optional
    /// per-pixel mask predicate `is_touching(scratch_x, scratch_y)`.
    /// Exact port of `VideoMotion.getLocalMotion` (`scratch3_video_sensing/library.js:278-381`).
    pub fn get_local_motion_in_bounds<F>(
        &self,
        bounds: Rectangle,
        state: &mut TargetMotionState,
        mut is_touching: F,
    ) where
        F: FnMut(f64, f64) -> bool,
    {
        if !self.has_curr || !self.has_prev {
            state.motion_amount = -1.0;
            state.motion_direction = -1.0;
            return;
        }
        if state.motion_frame_number == self.frame_number {
            return;
        }

        let width = ANALYSIS_WIDTH as usize;
        let height = ANALYSIS_HEIGHT as usize;
        let half_w = ANALYSIS_WIDTH as f64 / 2.0;
        let half_h = ANALYSIS_HEIGHT as f64 / 2.0;

        // Transform Scratch bounding box to [1..WIDTH-1, 1..HEIGHT-1] (library.js:302-305)
        let xmin = ((bounds.left + half_w).floor() as isize).clamp(1, width as isize - 1) as usize;
        let xmax = ((bounds.right + half_w).floor() as isize).clamp(1, width as isize - 1) as usize;
        let ymin = ((half_h - bounds.top).floor() as isize).clamp(1, height as isize - 1) as usize;
        let ymax =
            ((half_h - bounds.bottom).floor() as isize).clamp(1, height as isize - 1) as usize;

        let mut a2 = 0.0;
        let mut a1b2 = 0.0;
        let mut b1 = 0.0;
        let mut c1 = 0.0;
        let mut c2 = 0.0;
        let mut active_pixels = 0usize;

        for y in ymin..ymax {
            let scratch_y = half_h - (y as f64);
            let row = y * width;
            for x in xmin..xmax {
                let scratch_x = (x as f64) - half_w;
                if is_touching(scratch_x, scratch_y) {
                    let addr = row + x;
                    let grad_t = self.prev[addr] as f64 - self.curr[addr] as f64;
                    let grad_x = self.curr[addr - 1] as f64 - self.curr[addr + 1] as f64;
                    let grad_y = self.curr[addr - width] as f64 - self.curr[addr + width] as f64;

                    a2 += grad_x * grad_x;
                    a1b2 += grad_x * grad_y;
                    b1 += grad_y * grad_y;
                    c2 += grad_x * grad_t;
                    c1 += grad_y * grad_t;
                    active_pixels += 1;
                }
            }
        }

        let (mut u, mut v) = motion_vector(a2, a1b2, b1, c2, c1);
        if active_pixels > 0 {
            let window_area = (2 * WINSIZE * 2 * WINSIZE) as f64;
            let scale_factor = (active_pixels as f64) / window_area;
            u /= scale_factor;
            v /= scale_factor;
        }

        let amount = (LOCAL_AMOUNT_SCALE * (active_pixels as f64) * u.hypot(v))
            .round()
            .clamp(0.0, MAX_MOTION_AMOUNT);
        state.motion_amount = amount;
        if state.motion_amount > LOCAL_MOTION_THRESHOLD {
            state.motion_direction = scratch_atan2(v, u);
        }
        state.motion_frame_number = self.frame_number;
    }

    /// Compute local motion overlapped by a `StageRenderer` drawable
    /// (`scratch3_video_sensing/index.js:518-523`, `library.js:278-381`).
    pub fn get_local_motion_for_drawable(
        &self,
        renderer: &mut StageRenderer,
        drawable_id: DrawableId,
        state: &mut TargetMotionState,
    ) {
        let Some(bounds) = renderer.get_bounds(drawable_id) else {
            return;
        };
        self.get_local_motion_in_bounds(bounds, state, |sx, sy| {
            renderer.drawable_touching_point(drawable_id, sx, sy)
        });
    }
}

/// Extension manager coordinating video capture state, transparency, frame ingestion,
/// and per-target local motion caching (`scratch3_video_sensing/index.js:73-600`).
#[derive(Clone, Debug)]
pub struct VideoSensingExtension {
    video_state: VideoState,
    transparency: f64,
    last_update_ms: Option<u64>,
    detector: VideoMotion,
    target_states: HashMap<String, TargetMotionState>,
    privacy_restricted: bool,
}

impl Default for VideoSensingExtension {
    fn default() -> Self {
        Self::new()
    }
}

impl VideoSensingExtension {
    /// Create a new Video Sensing extension initialized to `Off` and transparency `50`
    /// (`scratch3_video_sensing/index.js:162, 185`).
    pub fn new() -> Self {
        Self {
            video_state: VideoState::Off,
            transparency: DEFAULT_VIDEO_TRANSPARENCY,
            last_update_ms: None,
            detector: VideoMotion::new(),
            target_states: HashMap::new(),
            privacy_restricted: false,
        }
    }

    /// Current video toggle state.
    pub const fn video_state(&self) -> VideoState {
        self.video_state
    }

    /// Current video preview transparency (`0..=100`, default `50`).
    pub const fn transparency(&self) -> f64 {
        self.transparency
    }

    /// Enable or disable privacy restrictions (`videoOn` returns `-1`, hat returns `false`)
    /// (`scratch3_video_sensing/index.js:534-536, 561-563`).
    pub fn set_privacy_restricted(&mut self, restricted: bool) {
        self.privacy_restricted = restricted;
    }

    /// Access the underlying [`VideoMotion`] optical-flow detector.
    pub const fn detector(&self) -> &VideoMotion {
        &self.detector
    }

    /// Mutable access to the underlying [`VideoMotion`] optical-flow detector.
    pub fn detector_mut(&mut self) -> &mut VideoMotion {
        &mut self.detector
    }

    /// Reset detector and per-target motion states (`scratch3_video_sensing/index.js:213-224`).
    pub fn reset(&mut self) {
        self.detector.reset();
        self.last_update_ms = None;
        for state in self.target_states.values_mut() {
            state.motion_amount = 0.0;
            state.motion_direction = 0.0;
            state.motion_frame_number = 0;
        }
    }

    /// Execute `turn video [VIDEO_STATE]` (`scratch3_video_sensing/index.js:576-586`).
    pub fn set_video_state(
        &mut self,
        state: VideoState,
        provider: Option<&mut dyn VideoFrameProvider>,
    ) {
        self.video_state = state;
        if let Some(p) = provider {
            if state == VideoState::Off {
                p.disable_video();
            } else {
                p.enable_video();
                p.set_mirror(state.is_mirrored());
            }
        }
    }

    /// Execute `set video transparency to [TRANSPARENCY]` (`scratch3_video_sensing/index.js:595-599`).
    pub fn set_video_transparency(
        &mut self,
        transparency: f64,
        provider: Option<&mut dyn VideoFrameProvider>,
    ) {
        let clamped = if transparency.is_finite() {
            transparency.clamp(0.0, 100.0)
        } else {
            DEFAULT_VIDEO_TRANSPARENCY
        };
        self.transparency = clamped;
        if let Some(p) = provider {
            p.set_transparency(clamped);
        }
    }

    /// Poll the [`VideoFrameProvider`] if at least `ANALYSIS_INTERVAL_MS` (33ms) has elapsed
    /// (`scratch3_video_sensing/index.js:231-251`). Returns `true` if a new frame was ingested.
    pub fn step_frame(
        &mut self,
        now_ms: u64,
        provider: &mut dyn VideoFrameProvider,
    ) -> bool {
        self.capture_frame(now_ms, provider).is_some()
    }

    /// Sample once for both motion analysis and the preview layer.
    pub fn capture_frame(
        &mut self,
        now_ms: u64,
        provider: &mut dyn VideoFrameProvider,
    ) -> Option<VideoFrame> {
        if !self.video_state.is_enabled() {
            return None;
        }
        if let Some(last) = self.last_update_ms
            && now_ms.saturating_sub(last) <= ANALYSIS_INTERVAL_MS
        {
            return None;
        }
        let mirror = self.video_state.is_mirrored();
        let frame = provider.get_frame(ANALYSIS_WIDTH, ANALYSIS_HEIGHT, mirror)?;
        if self.detector.add_frame(&frame, mirror) {
            self.last_update_ms = Some(now_ms);
            return Some(frame);
        }
        None
    }

    /// Query `video [ATTRIBUTE] on Stage` (`scratch3_video_sensing/index.js:533-549`).
    pub fn video_on_stage(&mut self, attribute: SensingAttribute) -> f64 {
        if self.privacy_restricted {
            return -1.0;
        }
        self.detector.analyze_frame();
        match attribute {
            SensingAttribute::Motion => self.detector.motion_amount(),
            SensingAttribute::Direction => self.detector.motion_direction(),
        }
    }

    /// Query `video [ATTRIBUTE] on [this sprite]` using a `StageRenderer` drawable
    /// (`scratch3_video_sensing/index.js:518-549`).
    pub fn video_on_sprite(
        &mut self,
        target_id: &str,
        drawable_id: DrawableId,
        attribute: SensingAttribute,
        renderer: &mut StageRenderer,
    ) -> f64 {
        if self.privacy_restricted || !self.detector.has_prev {
            return -1.0;
        }
        self.detector.analyze_frame();
        let state = self.target_states.entry(target_id.to_owned()).or_default();
        self.detector
            .get_local_motion_for_drawable(renderer, drawable_id, state);
        match attribute {
            SensingAttribute::Motion => state.motion_amount,
            SensingAttribute::Direction => state.motion_direction,
        }
    }

    /// Evaluate hat `when video motion > [REFERENCE]` for a sprite
    /// (`scratch3_video_sensing/index.js:560-568`).
    pub fn when_motion_greater_than(
        &mut self,
        target_id: &str,
        drawable_id: DrawableId,
        reference: f64,
        renderer: &mut StageRenderer,
    ) -> bool {
        if self.privacy_restricted {
            return false;
        }
        let motion = self.video_on_sprite(
            target_id,
            drawable_id,
            SensingAttribute::Motion,
            renderer,
        );
        motion >= 0.0 && motion > reference
    }
}
