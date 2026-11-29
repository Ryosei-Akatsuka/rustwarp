//! Focus registration and keyboard navigation for the app-shell surfaces.
//!
//! Every clickable custom-painted rectangle the app shell owns (tabs, stage canvas, sprite tiles,
//! stage selector tile, monitors) registers a [`rw_vim::FocusNode`] each frame. The app-level
//! dispatcher walks them in registration order with `Tab`, spatially with `hjkl`, and activates
//! the focused node with `Enter`.

use egui::{Context, Id, Rect};
use rw_core::{AppState, EditorTab};
use rw_vim::{Direction, FocusId, FocusKind, FocusNode, Scope, VimState};

use super::stage;

const TAB_CACHE_ID: &str = "rw-vim-tabs";
const STAGE_RECT_ID: &str = "rw-vim-stage-rect";
const PENDING_FOCUS_ID: &str = "rw-vim-autofocus";

/// One rendered editor tab, cached for keyboard activation after the tab bar draws.
#[derive(Clone, Debug)]
pub struct TabTarget {
    pub tab: EditorTab,
    pub label: String,
    pub rect: Rect,
}

impl TabTarget {
    fn focus_id(&self, index: usize) -> FocusId {
        FocusId::item(Scope::Tabs, format!("tab:{index}"))
    }
}

/// Called by `tabs_bar::show` once the tab rects are known.
pub fn register_tabs(ctx: &Context, selected: EditorTab, tabs: &[TabTarget]) {
    let _ = selected;
    let mut vim = rw_vim::take_state(ctx);
    if vim.enabled {
        for (index, tab) in tabs.iter().enumerate() {
            vim.focus.register(FocusNode::new(
                tab.focus_id(index),
                tab.rect,
                FocusKind::Tab,
                tab.label.clone(),
                index,
            ));
        }
    }
    rw_vim::set_state(ctx, vim);
    ctx.data_mut(|data| data.insert_temp(Id::unique(TAB_CACHE_ID), tabs.to_vec()));
}

/// The tabs drawn this frame, in order.
pub fn tab_targets(ctx: &Context) -> Vec<TabTarget> {
    ctx.data(|data| data.get_temp::<Vec<TabTarget>>(Id::unique(TAB_CACHE_ID)))
        .unwrap_or_default()
}

/// The stage canvas rect recorded by [`register_stage`] for the keyboard pointer.
pub fn cached_stage_rect(ctx: &Context) -> Option<Rect> {
    ctx.data(|data| data.get_temp::<Rect>(Id::unique(STAGE_RECT_ID)))
}

/// Register the stage canvas, stage selector tile, sprite tiles and visible monitors.
///
/// Called from the editor layout after `rw_gui::target_pane::show` has filled
/// `state.block_drop_targets` for this frame.
pub fn register_stage(ctx: &Context, state: &AppState, stage_rect: Rect) {
    let mut vim = rw_vim::take_state(ctx);
    if vim.enabled && stage_rect.is_positive() {
        let mut order = 0;
        vim.focus.register(FocusNode::new(
            FocusId::Scope(Scope::Stage),
            stage_rect,
            FocusKind::Canvas,
            "stage",
            order,
        ));
        order += 1;

        let stage_id = state
            .targets
            .iter()
            .find(|target| target.is_stage)
            .map(|target| target.id.as_str());
        let mut sprites = 0;
        for (id, rect) in &state.block_drop_targets {
            let rect =
                Rect::from_min_max(egui::pos2(rect[0], rect[1]), egui::pos2(rect[2], rect[3]));
            if !rect.is_positive() || !stage_rect.is_positive() {
                continue;
            }
            let label = state
                .targets
                .iter()
                .find(|target| &target.id == id)
                .map(|target| target.name.clone())
                .unwrap_or_else(|| id.clone());
            if stage_id == Some(id.as_str()) {
                vim.focus.register(FocusNode::new(
                    FocusId::item(Scope::StageSelector, id.clone()),
                    rect,
                    FocusKind::ListItem,
                    format!("backdrop: {label}"),
                    order,
                ));
                order += 1;
            } else {
                vim.focus.register(FocusNode::new(
                    FocusId::item(Scope::SpriteList, id.clone()),
                    rect,
                    FocusKind::ListItem,
                    label,
                    order + sprites,
                ));
                sprites += 1;
            }
        }
        order += sprites;

        for monitor in stage::cached_monitors(ctx) {
            vim.focus.register(FocusNode::new(
                FocusId::item(Scope::Stage, format!("monitor:{}", monitor.id)),
                monitor.rect,
                monitor.focus_kind(),
                monitor.label.clone(),
                order,
            ));
            order += 1;
        }
    }
    rw_vim::set_state(ctx, vim);
    ctx.data_mut(|data| data.insert_temp(Id::unique(STAGE_RECT_ID), stage_rect));
}

/// Move focus to the first node in `scope` and make that scope active.
///
/// This wrapper is for callers outside [`super::dispatch`] (the `:` commands). Inside the frame
/// router the state is already taken out of egui, so use [`focus_scope_in`] instead.
pub fn focus_scope(ctx: &Context, scope: Scope) {
    let found = rw_vim::with_state(ctx, |vim| focus_scope_in(vim, scope));
    if found {
        let _ = take_pending_focus(ctx);
    } else {
        // The pane has not drawn its items yet (a tab change runs after the frame). Keep the
        // request so the first frame that shows the pane also moves the focus ring into it.
        remember_pending_focus(ctx, scope);
    }
}

/// [`focus_scope`] for a state the caller already owns (the frame router).
///
/// Returns whether a focus target was found. Changing scope clears the previous pane's status and
/// any half-finished key sequence: a block operator or a paint prefix must not leak into the pane
/// the user just moved to.
pub fn focus_scope_in(vim: &mut VimState, scope: Scope) -> bool {
    set_scope_in(vim, scope);
    if let Some(id) = first_item_in(vim, scope).or_else(|| {
        vim.focus
            .nodes()
            .iter()
            .find(|node| node.enabled && node.id == FocusId::Scope(scope))
            .map(|node| node.id.clone())
    }) {
        vim.focus.focus(id);
        true
    } else {
        false
    }
}

/// Change the active scope without growing the stack for a no-op move.
fn set_scope_in(vim: &mut VimState, scope: Scope) {
    if vim.scope != scope {
        if vim.scope_stack.len() < 32 {
            vim.scope_stack.push(vim.scope);
        }
        vim.scope = scope;
        vim.status.clear();
        vim.message = None;
        vim.clear_pending();
    }
}

fn first_item_in(vim: &VimState, scope: Scope) -> Option<FocusId> {
    vim.focus
        .nodes()
        .iter()
        .find(|node| {
            node.enabled && node.id.scope() == scope && !matches!(node.id, FocusId::Scope(_))
        })
        .map(|node| node.id.clone())
}

fn focus_first_item_in(vim: &mut VimState, scope: Scope) -> bool {
    if let Some(id) = first_item_in(vim, scope) {
        vim.focus.focus(id);
        true
    } else {
        false
    }
}

fn remember_pending_focus(ctx: &Context, scope: Scope) {
    ctx.data_mut(|data| data.insert_temp(Id::unique(PENDING_FOCUS_ID), scope));
}

fn take_pending_focus(ctx: &Context) -> Option<Scope> {
    ctx.data_mut(|data| data.remove_temp::<Scope>(Id::unique(PENDING_FOCUS_ID)))
}

/// Focus the tab's main pane once its adapter has registered a focusable item.
///
/// A tab switch changes `AppState::tab` after the frame has already drawn the old tab, so the new
/// pane's nodes only exist on the next frame. Until then the request is kept; if the user moved to
/// another scope in the meantime it is dropped rather than stealing focus.
pub fn resolve_pending_focus(ctx: &Context, vim: &mut VimState) {
    let Some(scope) = take_pending_focus(ctx) else {
        return;
    };
    if vim.scope == scope && !focus_first_item_in(vim, scope) {
        remember_pending_focus(ctx, scope);
    }
}

/// Next/previous editor tab, wrapping. Returns whether a tab was activated.
pub fn cycle_tab(ctx: &Context, vim: &mut VimState, state: &mut AppState, delta: isize) -> bool {
    let tabs = tab_targets(ctx);
    if tabs.is_empty() {
        return false;
    }
    let current = tabs
        .iter()
        .position(|tab| tab.tab == state.tab)
        .unwrap_or(0) as isize;
    let len = tabs.len() as isize;
    let next = (current + delta).rem_euclid(len) as usize;
    activate_tab_index(ctx, vim, state, next)
}

/// `1`..`4` / `gg` / `gt`: select a tab by its position in the tab list and move focus into its
/// main pane (Code → workspace, Costumes → paint, Sounds → sound). The tab bar itself is only the
/// destination of an explicit `:tabs` or `Ctrl+w t`.
pub fn activate_tab_index(
    ctx: &Context,
    vim: &mut VimState,
    state: &mut AppState,
    index: usize,
) -> bool {
    let Some(tab) = tab_targets(ctx).get(index).cloned() else {
        return false;
    };
    state.tab = tab.tab;
    let target = rw_vim::scope_for_tab(tab.tab);
    set_scope_in(vim, target);
    if focus_first_item_in(vim, target) {
        // The pane was already drawn once; no need to wait for the next frame.
        let _ = take_pending_focus(ctx);
    } else {
        remember_pending_focus(ctx, target);
    }
    ctx.request_repaint();
    true
}

/// `Enter` on a tab focus node (`tab:<n>`).
pub fn activate_tab_key(
    ctx: &Context,
    vim: &mut VimState,
    state: &mut AppState,
    key: &str,
) -> bool {
    let Some(index) = key.strip_prefix("tab:").and_then(|n| n.parse().ok()) else {
        return false;
    };
    activate_tab_index(ctx, vim, state, index)
}

/// Registration-order focus movement, restricted to the current scope.
pub fn move_order_in_scope(vim: &mut VimState, delta: isize, scope: Scope) -> bool {
    let in_scope: Vec<usize> = vim
        .focus
        .nodes()
        .iter()
        .enumerate()
        .filter(|(_, node)| node.enabled && node.id.scope() == scope)
        .map(|(index, _)| index)
        .collect();
    if in_scope.is_empty() {
        // Nothing in this scope: fall back to the whole graph so Tab never goes dead.
        return vim.focus.move_order(delta);
    }
    let current = vim.focus.active_id().and_then(|id| {
        in_scope
            .iter()
            .position(|&index| &vim.focus.nodes()[index].id == id)
    });
    let next = match current {
        Some(index) => (index as isize + delta).rem_euclid(in_scope.len() as isize) as usize,
        None if delta < 0 => in_scope.len() - 1,
        None => 0,
    };
    let id = vim.focus.nodes()[in_scope[next]].id.clone();
    vim.focus.focus(id);
    true
}

/// Spatial `hjkl` movement restricted to `scope`.
pub fn move_spatial_in_scope(vim: &mut VimState, direction: Direction, scope: Scope) -> bool {
    let nodes: Vec<(FocusId, Rect)> = vim
        .focus
        .nodes()
        .iter()
        .filter(|node| node.enabled && node.id.scope() == scope)
        .map(|node| (node.id.clone(), node.rect))
        .collect();
    if nodes.is_empty() {
        return false;
    }
    let Some(current) = vim.focus.active_id().cloned() else {
        vim.focus.focus(nodes[0].0.clone());
        return true;
    };
    let Some(origin) = nodes
        .iter()
        .find(|(id, _)| id == &current)
        .map(|(_, rect)| rect.center())
    else {
        vim.focus.focus(nodes[0].0.clone());
        return true;
    };
    let mut best: Option<(f32, FocusId)> = None;
    for (id, rect) in &nodes {
        if id == &current {
            continue;
        }
        let center = rect.center();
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
        let score = primary + secondary * 0.5;
        if best
            .as_ref()
            .is_none_or(|(best_score, _)| score < *best_score)
        {
            best = Some((score, id.clone()));
        }
    }
    if let Some((_, id)) = best {
        vim.focus.focus(id);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Pos2;
    use rw_vim::VimSettings;

    fn node(scope: Scope, key: &str, rect: Rect) -> FocusNode {
        FocusNode::new(FocusId::item(scope, key), rect, FocusKind::Tab, key, 0)
    }

    #[test]
    fn scoped_focus_order_wraps_and_skips_disabled_nodes() {
        let mut vim = VimState {
            enabled: true,
            ..Default::default()
        };
        vim.focus.register(node(
            Scope::Tabs,
            "tab:0",
            Rect::from_min_size(Pos2::ZERO, egui::vec2(10.0, 10.0)),
        ));
        vim.focus.register(node(
            Scope::Tabs,
            "tab:1",
            Rect::from_min_size(egui::pos2(20.0, 0.0), egui::vec2(10.0, 10.0)),
        ));
        vim.focus.register(
            FocusNode::new(
                FocusId::item(Scope::Tabs, "tab:2"),
                Rect::from_min_size(egui::pos2(40.0, 0.0), egui::vec2(10.0, 10.0)),
                FocusKind::Tab,
                "tab:2",
                2,
            )
            .disabled(),
        );
        assert!(move_order_in_scope(&mut vim, 1, Scope::Tabs));
        assert_eq!(
            vim.focus.active_id(),
            Some(&FocusId::item(Scope::Tabs, "tab:0"))
        );
        move_order_in_scope(&mut vim, 1, Scope::Tabs);
        assert_eq!(
            vim.focus.active_id(),
            Some(&FocusId::item(Scope::Tabs, "tab:1"))
        );
        move_order_in_scope(&mut vim, 1, Scope::Tabs);
        assert_eq!(
            vim.focus.active_id(),
            Some(&FocusId::item(Scope::Tabs, "tab:0"))
        );
        move_order_in_scope(&mut vim, -1, Scope::Tabs);
        assert_eq!(
            vim.focus.active_id(),
            Some(&FocusId::item(Scope::Tabs, "tab:1"))
        );
    }

    #[test]
    fn spatial_focus_stays_inside_the_requested_scope() {
        let mut vim = VimState::default();
        vim.focus.register(node(
            Scope::SpriteList,
            "cat",
            Rect::from_min_size(Pos2::ZERO, egui::vec2(10.0, 10.0)),
        ));
        vim.focus.register(node(
            Scope::SpriteList,
            "dog",
            Rect::from_min_size(egui::pos2(0.0, 30.0), egui::vec2(10.0, 10.0)),
        ));
        // A node below the sprites in another scope must never win the `j` motion.
        vim.focus.register(node(
            Scope::Stage,
            "monitor:1",
            Rect::from_min_size(egui::pos2(0.0, 60.0), egui::vec2(10.0, 10.0)),
        ));
        vim.focus.focus(FocusId::item(Scope::SpriteList, "cat"));
        assert!(move_spatial_in_scope(
            &mut vim,
            Direction::Down,
            Scope::SpriteList
        ));
        assert_eq!(
            vim.focus.active_id(),
            Some(&FocusId::item(Scope::SpriteList, "dog"))
        );
        assert!(!move_spatial_in_scope(
            &mut vim,
            Direction::Down,
            Scope::SpriteList
        ));
    }

    #[test]
    fn tab_registration_records_the_activation_order() {
        let ctx = Context::default();
        rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));
        let tabs = vec![
            TabTarget {
                tab: EditorTab::Code,
                label: "Code".into(),
                rect: Rect::from_min_size(Pos2::ZERO, egui::vec2(80.0, 40.0)),
            },
            TabTarget {
                tab: EditorTab::Costumes,
                label: "Costumes".into(),
                rect: Rect::from_min_size(egui::pos2(80.0, 0.0), egui::vec2(80.0, 40.0)),
            },
            TabTarget {
                tab: EditorTab::Sounds,
                label: "Sounds".into(),
                rect: Rect::from_min_size(egui::pos2(160.0, 0.0), egui::vec2(80.0, 40.0)),
            },
        ];
        register_tabs(&ctx, EditorTab::Code, &tabs);
        assert_eq!(tab_targets(&ctx).len(), 3);
        let ids: Vec<String> = rw_vim::with_state(&ctx, |vim| {
            vim.focus
                .nodes()
                .iter()
                .filter(|node| node.id.scope() == Scope::Tabs)
                .map(|node| match &node.id {
                    FocusId::Item { key, .. } => key.clone(),
                    _ => String::new(),
                })
                .collect()
        });
        assert_eq!(ids, ["tab:0", "tab:1", "tab:2"]);

        let mut state = AppState::default();
        let mut vim = rw_vim::take_state(&ctx);
        // No pane items are registered in this test, so the scope still changes but the active
        // ring stays wherever it was until the pane draws its items on the next frame.
        assert!(cycle_tab(&ctx, &mut vim, &mut state, 1));
        assert_eq!(state.tab, EditorTab::Costumes);
        assert_eq!(vim.scope, Scope::Paint);
        assert!(cycle_tab(&ctx, &mut vim, &mut state, 1));
        assert_eq!(state.tab, EditorTab::Sounds);
        assert_eq!(vim.scope, Scope::Sound);
        assert!(cycle_tab(&ctx, &mut vim, &mut state, 1));
        assert_eq!(state.tab, EditorTab::Code);
        assert_eq!(vim.scope, Scope::Workspace);
        assert!(cycle_tab(&ctx, &mut vim, &mut state, -1));
        assert_eq!(state.tab, EditorTab::Sounds);
        assert_eq!(vim.scope, Scope::Sound);

        assert!(activate_tab_index(&ctx, &mut vim, &mut state, 0));
        assert_eq!(state.tab, EditorTab::Code);
        assert_eq!(vim.scope, Scope::Workspace);
        assert!(activate_tab_key(&ctx, &mut vim, &mut state, "tab:2"));
        assert_eq!(state.tab, EditorTab::Sounds);
        assert_eq!(vim.scope, Scope::Sound);
        assert!(!activate_tab_key(&ctx, &mut vim, &mut state, "nope"));
    }

    #[test]
    fn tab_activation_focuses_the_new_pane_and_defers_until_it_draws() {
        let ctx = Context::default();
        rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));
        let tabs = vec![
            TabTarget {
                tab: EditorTab::Code,
                label: "Code".into(),
                rect: Rect::from_min_size(Pos2::ZERO, egui::vec2(80.0, 40.0)),
            },
            TabTarget {
                tab: EditorTab::Costumes,
                label: "Costumes".into(),
                rect: Rect::from_min_size(egui::pos2(80.0, 0.0), egui::vec2(80.0, 40.0)),
            },
            TabTarget {
                tab: EditorTab::Sounds,
                label: "Sounds".into(),
                rect: Rect::from_min_size(egui::pos2(160.0, 0.0), egui::vec2(80.0, 40.0)),
            },
        ];
        register_tabs(&ctx, EditorTab::Code, &tabs);
        let mut state = AppState::default();
        let mut vim = rw_vim::take_state(&ctx);

        // The paint adapter has not registered anything yet: remember where focus should go.
        assert!(activate_tab_index(&ctx, &mut vim, &mut state, 1));
        assert_eq!(vim.scope, Scope::Paint);
        assert!(vim.focus.active_id().is_none());

        vim.focus.register(FocusNode::new(
            FocusId::item(Scope::Paint, "brush"),
            Rect::from_min_size(Pos2::ZERO, egui::vec2(20.0, 20.0)),
            FocusKind::Button,
            "brush",
            0,
        ));
        resolve_pending_focus(&ctx, &mut vim);
        assert_eq!(
            vim.focus.active_id(),
            Some(&FocusId::item(Scope::Paint, "brush"))
        );

        // The sound pane has registered an item: focus it immediately.
        vim.focus.register(FocusNode::new(
            FocusId::item(Scope::Sound, "waveform"),
            Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 80.0)),
            FocusKind::Canvas,
            "waveform",
            0,
        ));
        assert!(activate_tab_index(&ctx, &mut vim, &mut state, 2));
        assert_eq!(vim.scope, Scope::Sound);
        assert_eq!(
            vim.focus.active_id(),
            Some(&FocusId::item(Scope::Sound, "waveform"))
        );

        // Switching scopes clears the previous pane's tool status.
        vim.status = "paint: Brush 481,361".into();
        assert!(activate_tab_index(&ctx, &mut vim, &mut state, 0));
        assert_eq!(vim.scope, Scope::Workspace);
        assert!(vim.status.is_empty());
    }

    #[test]
    fn explicit_focus_leaves_focus_on_the_tab_bar() {
        let ctx = Context::default();
        rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));
        let tabs = vec![TabTarget {
            tab: EditorTab::Code,
            label: "Code".into(),
            rect: Rect::from_min_size(Pos2::ZERO, egui::vec2(80.0, 40.0)),
        }];
        register_tabs(&ctx, EditorTab::Code, &tabs);
        focus_scope(&ctx, Scope::Tabs);
        assert_eq!(rw_vim::with_state(&ctx, |vim| vim.scope), Scope::Tabs);
        assert_eq!(
            rw_vim::with_state(&ctx, |vim| vim.focus.active_id().cloned()),
            Some(FocusId::item(Scope::Tabs, "tab:0"))
        );
    }
}
