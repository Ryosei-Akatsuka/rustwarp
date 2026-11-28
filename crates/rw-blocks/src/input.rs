use super::*;
use egui::Response;

impl Editor {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn input(
        &mut self,
        ui: &egui::Ui,
        response: &Response,
        workspace: Rect,
        flyout: Rect,
        categories: Rect,
        state: &AppState,
        rt: &mut dyn Runtime,
        palette: Palette,
    ) {
        let (pointer, pressed, released, down, zoom, wheel, escape) = ui.input(|input| {
            (
                input.pointer.interact_pos(),
                input.pointer.button_pressed(PointerButton::Primary),
                input.pointer.button_released(PointerButton::Primary),
                input.pointer.button_down(PointerButton::Primary),
                input.zoom_delta(),
                input.smooth_scroll_delta(),
                input.key_pressed(Key::Escape),
            )
        });
        if escape && (self.drag.is_some() || self.press.is_some()) {
            self.cancel_drag();
            return;
        }
        if self.dialog.is_some()
            || self.field.is_some()
            || response.context_menu_opened()
            || state.modals.blocks_input()
        {
            return;
        }
        let Some(pointer) = pointer else {
            if !down {
                self.cancel_drag();
            }
            return;
        };
        let inside = response.rect.contains(pointer) && ui.rect_contains_pointer(response.rect);
        let in_flyout = self.options.show_flyout && flyout.contains(pointer);
        let wheel_event = ui.input(|input| {
            input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::MouseWheel { .. }))
        });
        if inside
            && (workspace.contains(pointer) || in_flyout)
            && (wheel_event || zoom != 1.0)
            && (self.drag.is_some() || self.press.is_some())
        {
            // Blockly ends the active gesture on wheel events (dropping a dragged
            // block in place rather than reverting it) before scrolling/zooming.
            if self.drag.is_some() {
                self.finish_drag(
                    ui.ctx(),
                    pointer,
                    workspace,
                    in_flyout,
                    categories,
                    response,
                    state,
                    rt,
                    palette,
                );
            } else {
                self.press = None;
            }
        }
        if inside && self.drag.is_none() {
            if categories.contains(pointer) {
                self.category_scroll -= wheel.y;
            } else if in_flyout {
                if wheel.y != 0.0 {
                    self.flyout_scroll_target = None;
                    self.flyout_scroll -= wheel.y;
                }
            } else if workspace.contains(pointer) {
                if zoom != 1.0 {
                    self.zoom_to(pointer, workspace, self.zoom * zoom);
                } else {
                    self.pan += wheel;
                }
            }
        }
        if let Some(target) = self.flyout_scroll_target {
            let target = target.min(self.flyout_limit(flyout));
            let remaining = target - self.flyout_scroll;
            if remaining.abs() < 1.0 {
                self.flyout_scroll = target;
                self.flyout_scroll_target = None;
            } else {
                self.flyout_scroll += remaining * 0.3;
                ui.ctx().request_repaint();
            }
        }
        self.clamp_scroll(workspace, flyout, categories);
        if pressed && inside {
            self.flyout_scroll_target = None;
            response.request_focus();
            if self.options.show_zoom_controls {
                let buttons = zoom_buttons(workspace);
                if let Some(index) = buttons.iter().position(|rect| rect.contains(pointer)) {
                    let next = match index {
                        0 => self.zoom * self.options.zoom_step,
                        1 => self.zoom / self.options.zoom_step,
                        _ => self.options.start_zoom,
                    };
                    self.zoom_to(workspace.center(), workspace, next);
                    if index == 2 {
                        self.center_workspace(workspace);
                    }
                    return;
                }
            }
            if let Some(bar) = self
                .scrollbars(workspace, flyout)
                .into_iter()
                .find(|bar| bar.track.contains(pointer))
            {
                let position = if bar.horizontal {
                    pointer.x - bar.handle.left()
                } else {
                    pointer.y - bar.handle.top()
                };
                let length = if bar.horizontal {
                    bar.handle.width()
                } else {
                    bar.handle.height()
                };
                self.press = Some(Press::Scrollbar {
                    track: bar.track,
                    horizontal: bar.horizontal,
                    flyout: bar.flyout,
                    grab: if (0.0..=length).contains(&position) {
                        position
                    } else {
                        length / 2.0
                    },
                });
            } else if categories.contains(pointer) {
                let index = ((pointer.y - categories.top() + self.category_scroll) / CATEGORY_ROW)
                    .floor() as usize;
                if pointer.y < categories.bottom() - EXTENSION_HEIGHT
                    && let Some(category) = self.flyout.categories.get(index)
                {
                    self.flyout_scroll_target = Some(category.y * START_SCALE);
                    ui.ctx().request_repaint();
                }
            } else if in_flyout {
                let at = self.flyout_view(flyout).world(pointer);
                self.press = Some(if let Some(block) = self.flyout.layout.hit(at) {
                    Press::Block {
                        id: if self.flyout.workspace.blocks[&block.id].shadow {
                            self.flyout
                                .layout
                                .scripts
                                .iter()
                                .find(|s| s.blocks.iter().any(|b| b.id == block.id))
                                .map_or_else(|| block.id.clone(), |s| s.root.clone())
                        } else {
                            block.id.clone()
                        },
                        from_flyout: true,
                        at: pointer,
                    }
                } else {
                    Press::FlyoutScroll {
                        start: pointer.y,
                        scroll: self.flyout_scroll,
                    }
                });
            } else if workspace.contains(pointer) {
                let at = self.view(workspace).world(pointer);
                self.press = Some(
                    if let Some((id, comment)) = self
                        .workspace
                        .comments
                        .iter()
                        .rev()
                        .find(|(_, c)| comment_header(c).contains(at))
                    {
                        Press::Comment {
                            id: id.clone(),
                            at,
                            original: comment.at,
                        }
                    } else if let Some((id, comment)) = self
                        .workspace
                        .comments
                        .iter()
                        .rev()
                        .find(|(_, c)| !c.minimized && comment_resize(c).contains(at))
                    {
                        Press::ResizeComment {
                            id: id.clone(),
                            at,
                            size: comment.size,
                        }
                    } else if let Some(block) = self.layout.hit(at) {
                        Press::Block {
                            id: block.id.clone(),
                            from_flyout: false,
                            at: pointer,
                        }
                    } else {
                        Press::Pan {
                            start: pointer,
                            pan: self.pan,
                        }
                    },
                );
            }
        }
        if down && let Some(press) = self.press.take() {
            match press {
                Press::Block {
                    id,
                    from_flyout,
                    at,
                } => {
                    let delta = pointer - at;
                    let threshold = if from_flyout { 10.0 } else { 3.0 };
                    if delta.length() <= threshold {
                        self.press = Some(Press::Block {
                            id,
                            from_flyout,
                            at,
                        });
                    } else if from_flyout
                        && self.flyout_limit(flyout) > 0.0
                        && delta.y.atan2(delta.x).to_degrees().abs() >= 70.0
                    {
                        self.flyout_scroll -= delta.y;
                        self.press = Some(Press::FlyoutScroll {
                            start: at.y,
                            scroll: self.flyout_scroll + delta.y,
                        });
                    } else if let Some(id) = self.drag_target(id, from_flyout) {
                        self.start_drag(
                            ui.ctx(),
                            id,
                            from_flyout,
                            at,
                            workspace,
                            flyout,
                            state,
                            palette,
                        );
                        if self.layout_dirty {
                            let choices = |b: &model::Block, a: &definitions::Arg| {
                                toolbox::menu_options(&self.workspace, state, b, a)
                            };
                            self.layout = Layout::build(
                                ui.ctx(),
                                &self.workspace,
                                &self.definitions,
                                palette,
                                None,
                                choices,
                            );
                            self.layout_dirty = false;
                        }
                    }
                }
                Press::Pan { start, pan } => {
                    self.pan = pan + (pointer - start);
                    self.press = Some(Press::Pan { start, pan });
                }
                Press::FlyoutScroll { start, scroll } => {
                    self.flyout_scroll = scroll + start - pointer.y;
                    self.press = Some(Press::FlyoutScroll { start, scroll });
                }
                Press::Scrollbar {
                    track,
                    horizontal,
                    flyout: is_flyout,
                    grab,
                } => {
                    if let Some(bar) = self
                        .scrollbars(workspace, flyout)
                        .into_iter()
                        .find(|bar| bar.horizontal == horizontal && bar.flyout == is_flyout)
                    {
                        let value = if horizontal {
                            (pointer.x - track.left() - grab)
                                / (track.width() - bar.handle.width()).max(1.0)
                        } else {
                            (pointer.y - track.top() - grab)
                                / (track.height() - bar.handle.height()).max(1.0)
                        };
                        let t = value.clamp(0.0, 1.0);
                        if is_flyout {
                            self.flyout_scroll = t * self.flyout_limit(flyout);
                        } else {
                            let (min, max) = self.pan_limits(workspace);
                            if horizontal {
                                self.pan.x = egui::lerp(max.x..=min.x, t);
                            } else {
                                self.pan.y = egui::lerp(max.y..=min.y, t);
                            }
                        }
                    }
                    self.press = Some(Press::Scrollbar {
                        track,
                        horizontal,
                        flyout: is_flyout,
                        grab,
                    });
                }
                press @ (Press::Comment { .. } | Press::ResizeComment { .. }) => {
                    self.press = Some(press)
                }
            }
        }
        let drag_at = self.view(workspace).world(pointer);
        if let Some(drag) = &mut self.drag {
            drag.at = drag_at - drag.offset;
            let snap = if workspace.contains(pointer) {
                connect::find(
                    &self.layout,
                    &drag.layout,
                    &self.workspace,
                    &drag.workspace,
                    &self.definitions,
                    &drag.root,
                    drag.at,
                    drag.snap.as_ref(),
                )
            } else {
                None
            };
            if drag.snap.as_ref().map(|snap| &snap.dock) != snap.as_ref().map(|snap| &snap.dock) {
                drag.preview = snap.as_ref().and_then(|snap| {
                    connect::preview(
                        ui.ctx(),
                        &self.workspace,
                        &self.layout,
                        drag,
                        snap,
                        &self.definitions,
                        palette,
                        state,
                    )
                });
            }
            drag.snap = snap;
        }
        if released {
            if self.script_drop_zone.is_some_and(|zone| zone.contains(pointer))
                && let Some(drag) = &self.drag
            {
                if drag.before.is_some()
                    && let Some(script) = drag.layout.scripts.first()
                {
                    self.script_drop = Some(ScriptDrop {
                        block: drag.root.clone(),
                        block_ids: drag.workspace.blocks.keys().cloned().collect(),
                        thumbnail: export::script_svg(script),
                    });
                }
                self.cancel_drag();
                return;
            }
            if self.drag.is_some() {
                self.finish_drag(
                    ui.ctx(),
                    pointer,
                    workspace,
                    in_flyout,
                    categories,
                    response,
                    state,
                    rt,
                    palette,
                );
            } else {
                let press = self.press.take();
                match press {
                    Some(Press::Block {
                        from_flyout, at, ..
                    }) if (pointer - at).length() <= if from_flyout { 10.0 } else { 3.0 } => {
                        let touch = ui.input(|input| {
                            input.any_touches()
                                || input
                                    .events
                                    .iter()
                                    .any(|event| matches!(event, egui::Event::Touch { .. }))
                        });
                        self.click_block(pointer, workspace, flyout, from_flyout, touch, rt);
                    }
                    Some(Press::FlyoutScroll { start, .. })
                        if (pointer.y - start).abs() <= 3.0 && in_flyout =>
                    {
                        self.click_flyout(pointer, flyout, rt);
                    }
                    Some(Press::Comment { id, at, original }) => {
                        let before = self.workspace.clone();
                        let click = self.view(workspace).world(pointer);
                        if let Some(comment) = self.workspace.comments.get_mut(&id) {
                            let delta = click - at;
                            if delta.length() >= 3.0 {
                                comment.at = original + delta;
                                if self.addon_settings.as_deref().is_some_and(|settings| settings.enabled("tw-straighten-comments"))
                                    && let Some(block) = comment.block.as_deref().and_then(|id| self.layout.block(id))
                                {
                                    comment.at.y = block.at.y;
                                }
                            } else if click.x < comment.at.x + 32.0 {
                                comment.minimized = !comment.minimized;
                            } else if click.x > comment_header(comment).right() - 32.0 {
                                self.workspace.comments.remove(&id);
                            }
                        }
                        self.finish(before, rt);
                    }
                    Some(Press::ResizeComment { id, at, size }) => {
                        let before = self.workspace.clone();
                        let delta = self.view(workspace).world(pointer) - at;
                        if let Some(comment) = self.workspace.comments.get_mut(&id) {
                            comment.size = (size + delta).max(vec2(64.0, 54.0));
                        }
                        self.finish(before, rt);
                    }
                    Some(Press::Pan { start, .. }) if (pointer - start).length() <= 3.0 => {
                        self.selected_block = None;
                        let at = self.view(workspace).world(pointer);
                        if let Some((id, comment)) = self
                            .workspace
                            .comments
                            .iter()
                            .rev()
                            .find(|(_, c)| comment_rect(c).contains(at))
                        {
                            self.dialog = Some(widgets::Dialog::Comment {
                                id: id.clone(),
                                value: comment.text.clone(),
                            });
                        }
                    }
                    _ => {}
                }
            }
            self.press = None;
        }
        if self.drag.is_none()
            && !state.fullscreen
            && !state.modals.blocks_input()
            && self.field.is_none()
            && self.dialog.is_none()
            && !ui.ctx().text_edit_focused()
        {
            self.shortcuts(ui, rt);
        }
        self.clamp_scroll(workspace, flyout, categories);
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_drag(
        &mut self,
        ctx: &Context,
        pointer: Pos2,
        workspace: Rect,
        in_flyout: bool,
        categories: Rect,
        response: &Response,
        state: &AppState,
        rt: &mut dyn Runtime,
        palette: Palette,
    ) {
        if let Some(drag) = &self.drag
            && !workspace.contains(pointer)
        {
            let over_delete =
                response.rect.contains(pointer) && (in_flyout || categories.contains(pointer));
            let deletable = drag.before.as_ref().map_or_else(
                || self.can_delete_stack(&drag.workspace, &drag.root, false),
                |before| self.can_delete_stack(before, &drag.root, false),
            );
            if !(over_delete && deletable) {
                self.cancel_drag();
                return;
            }
        }
        let Some(drag) = self.drag.take() else {
            return;
        };
        let before = drag.before.unwrap_or_else(|| self.workspace.clone());
        if workspace.contains(pointer) {
            let at = self
                .addon_settings
                .as_deref()
                .map_or(drag.at, |settings| settings.snap_script(drag.at));
            let delta = drag.snap.as_ref().map_or(at, |snap| snap.at)
                - before
                    .blocks
                    .get(&drag.root)
                    .map_or(drag.at, |block| block.at);
            let mut moving = drag.workspace;
            for comment in moving.comments.values_mut() {
                comment.at += delta;
            }
            connect::drop(
                &mut self.workspace,
                moving,
                &drag.root,
                at,
                drag.snap,
                &self.layout,
                &self.definitions,
            );
            let target_root = {
                let mut cur = drag.root.clone();
                while let Some(parent) = self.workspace.parent_of(&cur) {
                    cur = parent.parent().clone();
                }
                cur
            };
            let mut layout = Layout::build(
                ctx,
                &self.workspace,
                &self.definitions,
                palette,
                None,
                |b, a| toolbox::menu_options(&self.workspace, state, b, a),
            );
            let bumps =
                connect::bump_neighbours(&mut self.workspace, &layout, &self.definitions, &target_root);
            if !bumps.is_empty() {
                for (script_idx, delta) in bumps {
                    layout.translate_script(script_idx, delta);
                }
                layout.rebuild_spatial_index();
            }
            self.selected_block = Some(drag.root);
            self.finish(before, rt);
            self.layout = layout;
            self.layout_dirty = false;
            self.press = None;
            return;
        } else {
            self.selected_block = None;
        }
        self.finish(before, rt);
        self.press = None;
    }

    fn drag_target(&self, mut id: Id, from_flyout: bool) -> Option<Id> {
        if from_flyout {
            let block = self.flyout.workspace.blocks.get(&id)?;
            return block
                .attrs
                .get("disabled")
                .is_none_or(|value| value != "true")
                .then_some(id);
        }
        let block = self.workspace.blocks.get(&id)?;
        if block.shadow && !block.opcode.starts_with("argument_reporter_") {
            id = self.workspace.parent_of(id.as_str())?.parent().clone();
        }
        self.workspace.blocks[&id]
            .attrs
            .get("movable")
            .is_none_or(|value| value != "false")
            .then_some(id)
    }

    fn click_block(
        &mut self,
        pointer: Pos2,
        workspace: Rect,
        flyout: Rect,
        from_flyout: bool,
        touch: bool,
        rt: &mut dyn Runtime,
    ) {
        let (layout, model, view) = if from_flyout {
            (
                &self.flyout.layout,
                &self.flyout.workspace,
                self.flyout_view(flyout),
            )
        } else {
            (&self.layout, &self.workspace, self.view(workspace))
        };
        let at = view.world(pointer);
        let Some(block) = layout.hit(at) else { return };
        let offset = at - block.at.to_vec2();
        if let Some(field) = block
            .measure
            .fields
            .iter()
            .find(|f| f.rect.contains(offset))
        {
            let value = model.blocks[&block.id]
                .fields
                .get(&field.arg.name)
                .map(|f| f.id.as_ref().unwrap_or(&f.text).clone())
                .unwrap_or_else(|| field.arg.default_value());
            self.field = Some(FieldEdit {
                search: String::new(),
                highlighted: None,
                block: block.id.clone(),
                from_flyout,
                field: field.clone(),
                value,
                anchor: view.rect(field.rect.translate(block.at.to_vec2())),
                fresh: true,
                touch,
                popup_size: None,
                opened_at: None,
                hsv: None,
                eyedropper: false,
                matrix_painting: None,
                cached_options: None,
            });
        } else if !from_flyout {
            self.selected_block = Some(block.id.clone());
            send(
                rt,
                json!({"type":"ui","element":"stackclick","blockId":block.id}),
            );
        }
    }

    fn click_flyout(&mut self, pointer: Pos2, flyout: Rect, rt: &mut dyn Runtime) {
        let point = self.flyout_view(flyout).world(pointer);
        if let Some(action) = self
            .flyout
            .labels
            .iter()
            .find(|label| label.rect.contains(point))
            .and_then(|l| l.action.clone())
        {
            match action {
                toolbox::FlyoutAction::Variable(kind) => {
                    self.dialog = Some(widgets::Dialog::Variable {
                        request: None,
                        kind,
                        id: None,
                        value: String::new(),
                        local: false,
                        cloud: false,
                        target_block: None,
                    })
                }
                toolbox::FlyoutAction::Procedure => {
                    self.dialog = Some(widgets::Dialog::Procedure(widgets::Procedure::default()))
                }
                toolbox::FlyoutAction::Extension(key) => {
                    raw(rt, "handleExtensionButtonPress", json!([key]))
                }
            }
        } else if let Some(checkbox) = self
            .flyout
            .checkboxes
            .iter()
            .find(|c| c.rect.expand(3.0).contains(point))
        {
            let (id, source) = (checkbox.id.clone(), checkbox.source.clone());
            let displayed_id = checkbox.displayed_id.clone();
            let enabled = !self.monitors.contains(&displayed_id);
            let flyout = &self.flyout.workspace;
            let (xml, mut ids) = flyout.block_xml(&source, |_| true);
            if let Some(root) = ids.first_mut() {
                root.clone_from(&id);
            }
            let mut source_attr = String::new();
            model::escape(&mut source_attr, &source);
            let mut id_attr = String::new();
            model::escape(&mut id_attr, &id);
            let (search, replace) = (format!("id=\"{source_attr}\""), format!("id=\"{id_attr}\""));
            if self.monitor_specs.get(&id) != Some(&xml) {
                send(
                    rt,
                    json!({"type":"create","listener":"flyout","blockId":id,"ids":ids,"xml":xml.replacen(&search, &replace, 1)}),
                );
                for (name, field) in &flyout.blocks[&source].fields {
                    let value = field.id.as_ref().unwrap_or(&field.text);
                    send(
                        rt,
                        json!({"type":"change","listener":"flyout","blockId":id,"element":"field","name":name,"newValue":value}),
                    );
                }
                self.monitor_specs.insert(id.clone(), xml);
            }
            send(
                rt,
                json!({"type":"change","listener":"flyout","blockId":id,"element":"checkbox","newValue":enabled}),
            );
            if enabled {
                self.monitors.insert(displayed_id);
            } else {
                self.monitors.remove(&displayed_id);
            }
        }
    }

    fn shortcuts(&mut self, ui: &egui::Ui, rt: &mut dyn Runtime) {
        let (undo, redo, copy, cut, paste, delete) = ui.input_mut(|input| {
            let command = egui::Modifiers::COMMAND;
            let shift_command = command | egui::Modifiers::SHIFT;
            let redo =
                input.consume_key(shift_command, Key::Z) || input.consume_key(command, Key::Y);
            (
                input.consume_key(command, Key::Z),
                redo,
                input.consume_key(command, Key::C),
                input.consume_key(command, Key::X),
                input.consume_key(command, Key::V),
                input.consume_key(egui::Modifiers::NONE, Key::Delete)
                    || input.consume_key(egui::Modifiers::NONE, Key::Backspace),
            )
        });
        if redo || undo {
            self.history(redo, rt);
        } else if let Some(id) = self.selected_block.clone() {
            let movable = self.workspace.blocks.get(&id).is_some_and(|block| {
                block
                    .attrs
                    .get("movable")
                    .is_none_or(|value| value != "false")
            });
            let deletable = self.can_delete_stack(&self.workspace, &id, true);
            if (copy || cut)
                && movable
                && deletable
                && let Some(block) = self.layout.block(&id)
            {
                self.clipboard = Some((self.workspace.clone(), id.clone(), block.at, true));
            }
            if (delete || cut && movable) && deletable {
                self.remove_block(&id, true, rt);
            }
        }
        if paste && let Some((source, id, at, include_next)) = self.clipboard.take() {
            if include_next {
                self.paste_blocks(&source, &id, at, rt);
            } else {
                let old = self.workspace.clone();
                let mut target = std::mem::take(&mut self.workspace);
                self.selected_block = target.import(&source, &id, at, false, || self.new_id());
                self.workspace = target;
                self.finish(old, rt);
            }
            self.clipboard = Some((source, id, at, include_next));
        }
    }

    pub(super) fn center_workspace(&mut self, rect: Rect) {
        self.pan = self.layout.bounds.map_or(Vec2::ZERO, |bounds| {
            rect.size() / 2.0 - bounds.center().to_vec2() * self.zoom
        });
    }

    pub(super) fn flyout_limit(&self, rect: Rect) -> f32 {
        if !rect.is_positive() {
            return 0.0;
        }
        let last = self
            .flyout
            .categories
            .last()
            .map_or(0.0, |category| category.y * START_SCALE);
        (self.flyout.scroll_height * START_SCALE - rect.height()).max(last)
    }

    fn clamp_scroll(&mut self, workspace: Rect, flyout: Rect, categories: Rect) {
        self.flyout_scroll = self.flyout_scroll.clamp(0.0, self.flyout_limit(flyout));
        self.category_scroll = self.category_scroll.clamp(
            0.0,
            (CATEGORY_ROW * self.flyout.categories.len() as f32
                - (categories.height() - EXTENSION_HEIGHT).max(0.0))
            .max(0.0),
        );
        let (min, max) = self.pan_limits(workspace);
        self.pan = self.pan.clamp(min, max);
    }

    fn pan_limits(&self, rect: Rect) -> (Vec2, Vec2) {
        let bounds = self.layout.bounds.unwrap_or(Rect::from_pos(Pos2::ZERO));
        scroll_limits(bounds * self.zoom, rect.size())
    }

    pub(super) fn scrollbars(&self, workspace: Rect, flyout: Rect) -> Vec<Scrollbar> {
        let mut bars = Vec::new();
        if workspace.width() >= 18.0 && workspace.height() >= 18.0 {
            let (min, max) = self.pan_limits(workspace);
            let range = max - min;
            for horizontal in [true, false] {
                let (track, length, visible, scroll) = if horizontal {
                    (
                        Rect::from_min_max(
                            workspace.left_bottom() + vec2(0.5, -11.5),
                            workspace.right_bottom() - vec2(11.5, 0.5),
                        ),
                        range.x,
                        workspace.width(),
                        max.x - self.pan.x,
                    )
                } else {
                    (
                        Rect::from_min_max(
                            workspace.right_top() + vec2(-11.5, 0.5),
                            workspace.right_bottom() - vec2(0.5, 11.5),
                        ),
                        range.y,
                        workspace.height(),
                        max.y - self.pan.y,
                    )
                };
                bars.push(Scrollbar::new(
                    track, horizontal, false, length, visible, scroll,
                ));
            }
        }
        let limit = self.flyout_limit(flyout);
        if self.options.show_flyout && limit > 0.0 {
            let track = Rect::from_min_max(
                flyout.right_top() - vec2(13.5, -2.5),
                flyout.right_bottom() - vec2(2.5, 2.5),
            );
            bars.push(Scrollbar::new(
                track,
                false,
                true,
                limit,
                flyout.height(),
                self.flyout_scroll,
            ));
        }
        bars
    }
}

/// Reserve at least half a viewport around the blocks, as Scratch Blocks does.
pub(super) fn scroll_limits(bounds: Rect, view: Vec2) -> (Vec2, Vec2) {
    let lo = bounds.min.to_vec2();
    let hi = bounds.max.to_vec2();
    let content_lo = (lo - view / 2.0).min(hi - view);
    let content_hi = (hi + view / 2.0).max(lo + view);
    (view - content_hi, -content_lo)
}

pub(super) const EXTENSION_HEIGHT: f32 = 54.0;
pub(super) const CATEGORY_ROW: f32 = 46.0;

pub(super) struct Scrollbar {
    pub track: Rect,
    pub handle: Rect,
    pub horizontal: bool,
    pub flyout: bool,
}

impl Scrollbar {
    pub(super) fn new(
        track: Rect,
        horizontal: bool,
        flyout: bool,
        limit: f32,
        view: f32,
        scroll: f32,
    ) -> Self {
        let extent = if horizontal {
            track.width()
        } else {
            track.height()
        };
        let size = (extent * view / (view + limit).max(1.0))
            .max(12.0)
            .min(extent);
        let start = (extent - size) * (scroll / limit.max(1.0)).clamp(0.0, 1.0);
        let handle = if horizontal {
            Rect::from_min_size(track.min + vec2(start, 2.5), vec2(size, 6.0))
        } else {
            Rect::from_min_size(track.min + vec2(2.5, start), vec2(6.0, size))
        };
        Self {
            track,
            handle,
            horizontal,
            flyout,
        }
    }
}

pub(super) fn zoom_buttons(rect: Rect) -> [Rect; 3] {
    core::array::from_fn(|i| {
        Rect::from_min_size(
            rect.right_bottom() - vec2(59.0, 147.0 - 44.0 * i as f32),
            vec2(36.0, 36.0),
        )
    })
}

pub(super) fn comment_rect(comment: &model::Comment) -> Rect {
    let size = if comment.minimized {
        vec2(200.0, 32.0)
    } else {
        comment.size.max(vec2(64.0, 54.0))
    };
    Rect::from_min_size(comment.at, size)
}

pub(super) fn comment_header(comment: &model::Comment) -> Rect {
    Rect::from_min_size(comment.at, vec2(comment_rect(comment).width(), 32.0))
}

fn comment_resize(comment: &model::Comment) -> Rect {
    let corner = comment_rect(comment).right_bottom();
    Rect::from_min_max(corner - Vec2::splat(16.0), corner + Vec2::splat(4.0))
}
