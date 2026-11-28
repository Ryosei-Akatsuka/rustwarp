// SPDX-License-Identifier: GPL-3.0-only
//! Sprite dragging on the stage for the desktop editor.
//!
//! Port of `reference/scratch-gui/src/containers/stage.jsx`:
//!
//! - a press starts a 400 ms drag timer (`DRAG_DELAY`),
//! - moving more than 3 px (`DRAG_THRESHOLD`) starts the drag immediately,
//! - the sprite under the cursor is picked through scratch-render's `pick`,
//! - dragging is allowed when the editor is in drag style or the target is `draggable`,
//! - the dragged sprite is brought to the front and hidden while the pointer moves; on release
//!   it reappears at the new position.
//!
//! The editor is player-mode aware: outside the editor only `draggable` sprites move, which is
//! what `containers/stage.jsx` `mapStateToProps` computes from the mode.

use rw_core::TargetId;
use serde_json::{Value, json};

/// `containers/stage.jsx:23` `dragThreshold = 3` (the block drag threshold).
pub const DRAG_THRESHOLD: f32 = 3.0;
/// `containers/stage.jsx:353` `setTimeout(…, 400)`.
pub const DRAG_DELAY_SECS: f64 = 0.4;

/// One press that may become a sprite drag.
#[derive(Clone, Debug)]
pub struct StagePress {
    /// Pointer position in stage CSS pixels at press time.
    pub origin: [f32; 2],
    /// Pointer position in stage CSS pixels this frame.
    pub position: [f32; 2],
    /// Seconds since the press started.
    pub held_for: f64,
}

impl StagePress {
    pub fn new(position: [f32; 2]) -> Self {
        Self {
            origin: position,
            position,
            held_for: 0.0,
        }
    }

    /// Move the press and return whether it crossed the drag threshold.
    pub fn moved(&mut self, position: [f32; 2], dt: f64) -> bool {
        self.position = position;
        self.held_for += dt;
        self.exceeded_threshold()
    }

    pub fn exceeded_threshold(&self) -> bool {
        let dx = self.position[0] - self.origin[0];
        let dy = self.position[1] - self.origin[1];
        (dx * dx + dy * dy).sqrt() > DRAG_THRESHOLD
    }

    pub fn timed_out(&self) -> bool {
        self.held_for >= DRAG_DELAY_SECS
    }
}

/// A drawable picked under the pointer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickedTarget {
    pub target: TargetId,
    pub drawable_id: i32,
}

/// An in-progress sprite drag.
#[derive(Clone, Debug)]
pub struct SpriteDrag {
    pub target: TargetId,
    /// Scratch-space offset from the pointer to the sprite origin.
    pub offset: [f64; 2],
    /// The editor hides the real sprite and paints the extracted image instead.
    pub preview: bool,
}

/// Active drag plus press tracking.
#[derive(Default)]
pub struct StageDrag {
    press: Option<StagePress>,
    drag: Option<SpriteDrag>,
}

impl StageDrag {
    pub fn press(&self) -> Option<&StagePress> {
        self.press.as_ref()
    }

    pub fn drag(&self) -> Option<&SpriteDrag> {
        self.drag.as_ref()
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn begin_press(&mut self, position: [f32; 2]) {
        self.press = Some(StagePress::new(position));
    }

    pub fn cancel_press(&mut self) {
        self.press = None;
    }

    pub fn update_pointer(&mut self, position: [f32; 2], dt: f64) -> bool {
        self.press
            .as_mut()
            .is_some_and(|press| press.moved(position, dt))
    }

    /// Decide whether the drag should start.
    ///
    /// `picked` is the sprite under the press position, `draggable` is the target's drag state and
    /// `editor_drag_style` mirrors `useEditorDragStyle` (`containers/stage.jsx:500`).
    pub fn should_start(picked: Option<&PickedTarget>, draggable: bool, editor_drag_style: bool) -> bool {
        picked.is_some() && (editor_drag_style || draggable)
    }

    /// Start dragging `picked` with the press origin converted to Scratch coordinates.
    pub fn start(
        &mut self,
        picked: PickedTarget,
        sprite: [f64; 2],
        scratch_pointer: [f64; 2],
        preview: bool,
    ) -> SpriteDrag {
        self.press = None;
        let drag = SpriteDrag {
            target: picked.target,
            offset: [sprite[0] - scratch_pointer[0], -(sprite[1] + scratch_pointer[1])],
            preview,
        };
        self.drag = Some(drag.clone());
        drag
    }

    /// Pointer movement while dragging: new Scratch-space sprite position.
    pub fn update_drag(&self, scratch_pointer: [f64; 2]) -> Option<[f64; 2]> {
        let drag = self.drag.as_ref()?;
        Some([
            scratch_pointer[0] + drag.offset[0],
            -(scratch_pointer[1] + drag.offset[1]),
        ])
    }

    /// Finish the drag, returning the target that was dragged.
    pub fn finish(&mut self) -> Option<SpriteDrag> {
        self.press = None;
        self.drag.take()
    }
}

/// `containers/stage.jsx` `getScratchCoords`: stage CSS pixels -> Scratch coordinates.
pub fn scratch_coords(position: [f32; 2], stage: [f32; 2], native: [f64; 2]) -> [f64; 2] {
    let width = f64::from(stage[0].max(1.0));
    let height = f64::from(stage[1].max(1.0));
    [
        (native[0] / width) * (f64::from(position[0]) - width / 2.0),
        (native[1] / height) * (f64::from(position[1]) - height / 2.0),
    ]
}

/// `containers/stage.jsx` `onStopDrag`: only reposition when the pointer is still on the stage.
pub fn release_inside(position: [f32; 2], stage: [f32; 2]) -> bool {
    position[0] > 0.0 && position[0] < stage[0] && position[1] > 0.0 && position[1] < stage[1]
}

/// `vm.postSpriteInfo` payload for a dragged target.
pub fn post_sprite_info(x: f64, y: f64, visible: bool) -> Value {
    json!({ "x": x, "y": y, "force": true, "visible": visible })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_and_delay_match_stage_jsx() {
        let mut press = StagePress::new([100.0, 100.0]);
        assert!(!press.moved([102.0, 102.0], 0.1));
        assert!(press.moved([104.0, 100.0], 0.1));
        assert!(!press.timed_out());
        let mut press = StagePress::new([0.0, 0.0]);
        press.moved([0.0, 0.0], DRAG_DELAY_SECS);
        assert!(press.timed_out());
    }

    #[test]
    fn editor_style_drags_any_sprite_but_player_only_drags_draggable_ones() {
        let picked = PickedTarget {
            target: "cat".into(),
            drawable_id: 3,
        };
        assert!(StageDrag::should_start(Some(&picked), false, true));
        assert!(StageDrag::should_start(Some(&picked), true, false));
        assert!(!StageDrag::should_start(Some(&picked), false, false));
        assert!(!StageDrag::should_start(None, true, true));
    }

    #[test]
    fn scratch_coordinates_center_the_stage() {
        assert_eq!(scratch_coords([240.0, 180.0], [480.0, 360.0], [480.0, 360.0]), [0.0, 0.0]);
        // Canvas y grows downwards; `containers/stage.jsx` negates it for Scratch space.
        assert_eq!(
            scratch_coords([0.0, 0.0], [480.0, 360.0], [480.0, 360.0]),
            [-240.0, -180.0]
        );
    }

    #[test]
    fn drag_keeps_the_press_offset_and_reports_the_final_position() {
        let mut drag = StageDrag::default();
        drag.begin_press([100.0, 100.0]);
        assert!(!drag.update_pointer([101.0, 100.0], 0.016));
        assert!(drag.update_pointer([120.0, 100.0], 0.016));
        let picked = PickedTarget {
            target: "cat".into(),
            drawable_id: 1,
        };
        // The sprite is 10 px to the right of the pointer before the drag starts.
        let started = drag.start(picked.clone(), [20.0, -10.0], [10.0, 10.0], true);
        assert_eq!(started.offset, [10.0, 0.0]);
        assert!(started.preview);
        // Moving the pointer by 5/5 in Scratch space moves the sprite by the same delta.
        assert_eq!(drag.update_drag([15.0, 15.0]), Some([25.0, -15.0]));
        let finished = drag.finish().unwrap();
        assert_eq!(finished.target, "cat");
        assert!(!drag.is_dragging());
        assert!(drag.press().is_none());
    }

    #[test]
    fn release_only_repositions_inside_the_stage() {
        assert!(release_inside([10.0, 10.0], [480.0, 360.0]));
        assert!(!release_inside([480.0, 10.0], [480.0, 360.0]));
        assert!(!release_inside([-1.0, 10.0], [480.0, 360.0]));
    }

    #[test]
    fn post_sprite_info_forces_the_position() {
        assert_eq!(
            post_sprite_info(12.0, -8.0, true),
            json!({"x": 12.0, "y": -8.0, "force": true, "visible": true})
        );
    }
}
