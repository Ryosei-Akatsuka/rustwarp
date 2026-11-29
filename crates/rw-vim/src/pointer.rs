//! Keyboard pointer fallback. When a surface has no semantic binding (freehand paint, a drag,
//! an unfamiliar popup), the user can drive a virtual pointer with the keyboard. The host app
//! injects the queued events at the start of the next frame via `raw_input_hook`.

use egui::{PointerButton, Pos2, Vec2};

#[derive(Clone, Debug, PartialEq)]
pub enum PointerEvent {
    Move(Pos2),
    Button {
        pos: Pos2,
        button: PointerButton,
        pressed: bool,
    },
    Scroll(Vec2),
}

#[derive(Clone, Debug)]
pub struct PointerState {
    pub visible: bool,
    pub pos: Pos2,
    pub down: bool,
    pub step: f32,
    pub pending: Vec<PointerEvent>,
}

impl Default for PointerState {
    fn default() -> Self {
        Self {
            visible: false,
            pos: Pos2::ZERO,
            down: false,
            step: 1.0,
            pending: Vec::new(),
        }
    }
}

impl PointerState {
    pub fn enter(&mut self, at: Pos2) {
        self.visible = true;
        self.pos = at;
        self.pending.clear();
        self.pending.push(PointerEvent::Move(at));
    }

    pub fn exit(&mut self) {
        if self.down {
            self.release();
        }
        self.visible = false;
        self.pending.clear();
    }

    pub fn move_by(&mut self, delta: Vec2) {
        if !self.visible {
            return;
        }
        self.pos += delta;
        self.pending.push(PointerEvent::Move(self.pos));
    }

    pub fn move_to(&mut self, pos: Pos2) {
        if !self.visible {
            return;
        }
        self.pos = pos;
        self.pending.push(PointerEvent::Move(pos));
    }

    pub fn press(&mut self) {
        if !self.visible || self.down {
            return;
        }
        self.down = true;
        self.pending.push(PointerEvent::Button {
            pos: self.pos,
            button: PointerButton::Primary,
            pressed: true,
        });
    }

    pub fn release(&mut self) {
        if !self.down {
            return;
        }
        self.down = false;
        self.pending.push(PointerEvent::Button {
            pos: self.pos,
            button: PointerButton::Primary,
            pressed: false,
        });
    }

    pub fn click(&mut self) {
        self.press();
        self.release();
    }

    pub fn scroll(&mut self, delta: Vec2) {
        self.pending.push(PointerEvent::Scroll(delta));
    }

    pub fn take_events(&mut self) -> Vec<PointerEvent> {
        std::mem::take(&mut self.pending)
    }

    /// Effective step for a modifier set. Shift accelerates, Ctrl slows down for pixel work.
    pub fn step_for(&self, shift: bool, ctrl: bool) -> f32 {
        if ctrl {
            0.1
        } else if shift {
            10.0
        } else {
            self.step.max(1.0)
        }
    }
}
