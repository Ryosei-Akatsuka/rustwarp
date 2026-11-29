//! A tiny accessibility/focus graph. Custom-painted egui surfaces have no intrinsic focus order, so
//! each surface registers its clickable rectangles every frame. Vim motions then navigate the
//! graph spatially or in registration order, and `Enter` activates the focused node.

use egui::{Pos2, Rect};
use serde::{Deserialize, Serialize};

use crate::state::Scope;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FocusKind {
    Button,
    Toggle,
    Text,
    Range,
    ListItem,
    Tab,
    Canvas,
    Block,
    Field,
    MenuItem,
    Custom,
}

impl FocusKind {
    pub const fn is_text(self) -> bool {
        matches!(self, Self::Text)
    }

    pub const fn is_range(self) -> bool {
        matches!(self, Self::Range)
    }
}

/// Stable identity of a focusable element across frames.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FocusId {
    Scope(Scope),
    Item { scope: Scope, key: String },
}

impl FocusId {
    pub fn item(scope: Scope, key: impl Into<String>) -> Self {
        Self::Item {
            scope,
            key: key.into(),
        }
    }

    pub fn scope(&self) -> Scope {
        match self {
            Self::Scope(scope) | Self::Item { scope, .. } => *scope,
        }
    }
}

#[derive(Clone, Debug)]
pub struct FocusNode {
    pub id: FocusId,
    pub rect: Rect,
    pub kind: FocusKind,
    pub label: String,
    pub order: usize,
    pub enabled: bool,
}

impl FocusNode {
    pub fn new(
        id: FocusId,
        rect: Rect,
        kind: FocusKind,
        label: impl Into<String>,
        order: usize,
    ) -> Self {
        Self {
            id,
            rect,
            kind,
            label: label.into(),
            order,
            enabled: true,
        }
    }

    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
}

/// Registered focusables for the current frame.
#[derive(Clone, Debug, Default)]
pub struct FocusRegistry {
    /// Nodes registered during the current draw pass.
    nodes: Vec<FocusNode>,
    /// Nodes from the previous draw pass. Key dispatch runs before drawing, so it navigates this
    /// snapshot; the current pass then rebuilds `nodes` with the new active id.
    previous: Vec<FocusNode>,
    active: Option<FocusId>,
}

impl FocusRegistry {
    /// Move the last frame's registrations into the input snapshot and start a new draw pass.
    pub fn begin_frame(&mut self) {
        self.previous.clear();
        self.previous.append(&mut self.nodes);
    }

    pub fn clear(&mut self) {
        self.nodes.clear();
        self.previous.clear();
    }

    fn input_nodes(&self) -> &[FocusNode] {
        if self.previous.is_empty() {
            &self.nodes
        } else {
            &self.previous
        }
    }

    pub fn register(&mut self, node: FocusNode) {
        self.nodes.push(node);
    }

    pub fn nodes(&self) -> &[FocusNode] {
        &self.nodes
    }

    pub fn active_id(&self) -> Option<&FocusId> {
        self.active.as_ref()
    }

    pub fn active(&self) -> Option<&FocusNode> {
        let id = self.active.as_ref()?;
        self.nodes
            .iter()
            .find(|node| &node.id == id && node.enabled)
    }

    pub fn focus(&mut self, id: FocusId) {
        if self
            .nodes
            .iter()
            .chain(self.previous.iter())
            .any(|node| node.id == id && node.enabled)
        {
            self.active = Some(id);
        }
    }

    pub fn focus_first(&mut self) {
        self.active = self
            .nodes
            .iter()
            .chain(self.previous.iter())
            .find(|node| node.enabled)
            .map(|node| node.id.clone());
    }

    /// Ensure the active id still exists; otherwise fall back to the first enabled node.
    pub fn validate(&mut self) {
        if self.active().is_none() {
            self.focus_first();
        }
    }

    pub fn activate(&mut self) -> Option<FocusId> {
        self.validate();
        self.active()
            .filter(|node| node.enabled)
            .map(|node| node.id.clone())
    }

    /// Move focus in registration order. Wraps around, skipping disabled nodes.
    pub fn move_order(&mut self, delta: isize) -> bool {
        let nodes = self.input_nodes();
        if nodes.is_empty() {
            return false;
        }
        let enabled: Vec<usize> = nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.enabled)
            .map(|(index, _)| index)
            .collect();
        if enabled.is_empty() {
            return false;
        }
        let current = self
            .active
            .as_ref()
            .and_then(|id| enabled.iter().position(|&i| &nodes[i].id == id));
        let next = match current {
            Some(index) => {
                let len = enabled.len() as isize;
                (index as isize + delta).rem_euclid(len) as usize
            }
            None if delta < 0 => enabled.len() - 1,
            None => 0,
        };
        self.active = Some(nodes[enabled[next]].id.clone());
        true
    }

    /// Spatial `hjkl` navigation between the registered rectangles.
    pub fn move_spatial(&mut self, direction: Direction) -> bool {
        self.validate();
        let Some(current) = self.active().cloned() else {
            return self.move_order(1);
        };
        let origin = current.rect.center();
        let mut best: Option<(f32, FocusId)> = None;
        for node in self.input_nodes() {
            if !node.enabled || node.id == current.id {
                continue;
            }
            let center = node.rect.center();
            let delta = center - origin;
            let (primary, secondary) = match direction {
                Direction::Up => (-delta.y, delta.x.abs()),
                Direction::Down => (delta.y, delta.x.abs()),
                Direction::Left => (-delta.x, delta.y.abs()),
                Direction::Right => (delta.x, delta.y.abs()),
            };
            if primary <= 0.5 {
                continue;
            }
            // Prefer the nearest node in the requested direction, with a mild penalty for
            // horizontal misalignment so `j` from a wide block lands on the block below it.
            let score = primary + secondary * 0.5;
            if best
                .as_ref()
                .is_none_or(|(best_score, _)| score < *best_score)
            {
                best = Some((score, node.id.clone()));
            }
        }
        if let Some((_, id)) = best {
            self.active = Some(id);
            true
        } else {
            false
        }
    }

    /// Focus the first enabled node belonging to `scope`, falling back to its scope rectangle.
    pub fn focus_scope(&mut self, scope: Scope) -> bool {
        // Prefer a real item in the pane; the scope rectangle is only a fallback (and is what
        // `move_scope` uses for geometry).
        let target = self
            .input_nodes()
            .iter()
            .find(|node| {
                node.enabled && node.id.scope() == scope && !matches!(node.id, FocusId::Scope(_))
            })
            .or_else(|| {
                self.input_nodes()
                    .iter()
                    .find(|node| node.enabled && node.id == FocusId::Scope(scope))
            })
            .map(|node| node.id.clone());
        if let Some(id) = target {
            self.active = Some(id);
            true
        } else {
            false
        }
    }

    /// Move to the nearest pane in `direction` using the registered `FocusId::Scope` rectangles.
    pub fn move_scope(&mut self, direction: Direction) -> bool {
        let current_scope = self.active().map(|node| node.id.scope());
        let Some(current_scope) = current_scope else {
            return self.focus_scope(Scope::Workspace);
        };
        let rect_of = |scope: Scope| {
            self.input_nodes()
                .iter()
                .find(|node| node.id == FocusId::Scope(scope))
                .map(|node| node.rect)
                .or_else(|| {
                    self.input_nodes()
                        .iter()
                        .filter(|node| node.id.scope() == scope)
                        .map(|node| node.rect)
                        .reduce(|a, b| a.union(b))
                })
        };
        let Some(origin) = rect_of(current_scope).map(|rect| rect.center()) else {
            return false;
        };
        let mut best: Option<(f32, Scope)> = None;
        for &scope in Scope::PANES {
            if scope == current_scope {
                continue;
            }
            let Some(rect) = rect_of(scope) else {
                continue;
            };
            let delta = rect.center() - origin;
            let (primary, secondary) = match direction {
                Direction::Up => (-delta.y, delta.x.abs()),
                Direction::Down => (delta.y, delta.x.abs()),
                Direction::Left => (-delta.x, delta.y.abs()),
                Direction::Right => (delta.x, delta.y.abs()),
            };
            if primary <= 0.5 {
                continue;
            }
            // A full-width menu bar above the workspace must not win a "right" move: only
            // consider panes that are mostly in the requested direction.
            if primary <= secondary {
                continue;
            }
            // Weight the perpendicular offset strongly so a pane directly to the side wins over
            // a wide pane that is mostly above/below.
            let score = primary + secondary * 4.0;
            if best
                .as_ref()
                .is_none_or(|(best_score, _)| score < *best_score)
            {
                best = Some((score, scope));
            }
        }
        if let Some((_, scope)) = best {
            self.focus_scope(scope)
        } else {
            false
        }
    }

    /// Cycle editor panes in `Scope::PANES` order.
    pub fn cycle_scope(&mut self, delta: isize) -> bool {
        let Some(current) = self.active().map(|node| node.id.scope()) else {
            return self.focus_scope(Scope::Workspace);
        };
        let Some(index) = Scope::PANES.iter().position(|scope| *scope == current) else {
            return self.focus_scope(Scope::Workspace);
        };
        let count = Scope::PANES.len() as isize;
        for step in 1..=count {
            let next = (index as isize + delta * step).rem_euclid(count) as usize;
            if self.focus_scope(Scope::PANES[next]) {
                return true;
            }
        }
        false
    }

    /// Nearest registered node to a pointer position, used to sync mouse clicks into Vim focus.
    pub fn nearest(&self, pos: Pos2, max_distance: f32) -> Option<&FocusNode> {
        self.nodes
            .iter()
            .filter(|node| node.enabled)
            .filter(|node| node.rect.expand(max_distance).contains(pos))
            .min_by(|a, b| {
                a.rect
                    .center()
                    .distance_sq(pos)
                    .total_cmp(&b.rect.center().distance_sq(pos))
            })
    }
}
