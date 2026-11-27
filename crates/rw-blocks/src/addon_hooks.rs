use super::*;
use rw_addons::{
    Addons, SettingsStore,
    blocks::{BlockAddons, BlockChoice, FindItem, Location, Procedure},
};

impl Editor {
    pub(crate) fn refresh_addon_options(&mut self, ui: &egui::Ui, categories: Rect, flyout: Rect) {
        let settings = Addons::settings_for(ui.ctx());
        let changed = match (&self.addon_settings, &settings) {
            (Some(old), Some(new)) => !Arc::ptr_eq(old, new),
            (None, None) => false,
            _ => true,
        };
        if changed {
            self.layout_dirty = true;
            self.flyout_dirty = true;
        }
        self.addon_settings = settings;
        self.options.clone_from(&self.base_options);
        let Some(settings) = self.addon_settings.as_deref() else {
            return;
        };
        if let Some(zoom) = settings.custom_zoom() {
            self.options.min_zoom = zoom.min;
            self.options.max_zoom = zoom.max;
            self.options.start_zoom = zoom.start;
            self.options.zoom_step = 1.0 + 0.2 * zoom.speed_multiplier;
            self.options.show_zoom_controls &= !zoom.autohide
                || ui
                    .ctx()
                    .pointer_hover_pos()
                    .is_some_and(|pointer| pointer.distance(ui.max_rect().right_bottom()) < 180.0);
        }
        self.zoom = self.zoom.clamp(self.min_zoom(), self.max_zoom());

        if !settings.enabled("hide-flyout") {
            self.flyout_lock = None;
            return;
        }
        let mode = settings.string_setting("hide-flyout", "toggle");
        let locked = self
            .flyout_lock
            .get_or_insert_with(|| settings.bool_setting("hide-flyout", "lockLoad"));
        let pointer = ui.ctx().pointer_hover_pos();
        let over_categories = pointer.is_some_and(|point| categories.contains(point));
        let over_flyout = pointer.is_some_and(|point| flyout.contains(point));
        let was_visible = self.flyout_visible;
        let in_categories = over_categories
            && pointer.is_some_and(|point| point.y < categories.bottom() - input::EXTENSION_HEIGHT);
        if mode == "category" {
            if in_categories && ui.input(|input| input.pointer.primary_pressed()) {
                *locked = !*locked
                    || self
                        .flyout
                        .categories
                        .iter()
                        .enumerate()
                        .any(|(i, category)| {
                            let row = (pointer.unwrap().y - categories.top()
                                + self.category_scroll)
                                / input::CATEGORY_ROW;
                            i == row.floor() as usize
                                && (category.y * START_SCALE - self.flyout_scroll).abs() > 1.0
                        });
            }
            self.options.show_flyout &= *locked;
        } else {
            self.options.show_flyout &= *locked
                || (self.drag.is_none()
                    && (over_categories || over_flyout && (mode == "hover" || was_visible)));
        }
        self.flyout_visible = self.options.show_flyout;
    }

    pub(crate) fn block_gesture(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        workspace: Rect,
    ) -> bool {
        let trigger = response.clicked_by(PointerButton::Middle)
            || response.clicked_by(PointerButton::Primary)
                && ui.input(|input| input.modifiers.shift);
        if !trigger {
            return false;
        }
        let Some(settings) = self.addon_settings.as_deref() else {
            return false;
        };
        let Some(pointer) = response
            .interact_pointer_pos()
            .filter(|point| workspace.contains(*point))
        else {
            return false;
        };
        let world = self.view(workspace).world(pointer);
        if let Some(block) = self.layout.hit(world) {
            let mut cursor = Some(block.id.as_str());
            let parents = self.workspace.parents();
            while let Some(id) = cursor {
                let source = &self.workspace.blocks[id];
                if source.opcode == "procedures_call" {
                    let code = source
                        .mutation
                        .as_ref()
                        .and_then(|mutation| mutation.attr("proccode"));
                    let definitions: Vec<_> = self
                        .workspace
                        .blocks
                        .iter()
                        .filter(|(_, block)| block.opcode == "procedures_definition")
                        .filter_map(|(id, block)| {
                            let child = block.inputs.get("custom_block")?.visible()?;
                            let code = self
                                .workspace
                                .blocks
                                .get(child)?
                                .mutation
                                .as_ref()?
                                .attr("proccode")?;
                            Some(Procedure { code, block_id: id })
                        })
                        .collect();
                    if let Some(id) = settings
                        .jump_to_definition(true, code, &definitions)
                        .map(str::to_owned)
                    {
                        self.focus_block(&id);
                        self.press = None;
                        return true;
                    }
                    break;
                }
                cursor = parents.get(id).map(|socket| socket.parent().as_str());
            }
        } else if settings.enabled("middle-click-popup") {
            self.insert_at = Some(pointer);
            self.press = None;
            return true;
        }
        false
    }

    pub fn show_insert(
        &mut self,
        ctx: &Context,
        settings: &SettingsStore,
        tools: &mut BlockAddons,
        rt: &mut dyn Runtime,
    ) {
        if !settings.enabled("middle-click-popup") {
            tools.show_insert(ctx, settings, self.workspace_rect, &[]);
            return;
        }
        if let Some(at) = self.insert_at.take() {
            tools.open_insert(settings, at);
        }
        if !tools.needs_insert_choices(ctx) {
            return;
        }
        let mut seen = BTreeSet::new();
        let choices: Vec<_> = self
            .flyout
            .workspace
            .roots
            .iter()
            .filter_map(|id| {
                let block = self.flyout.workspace.blocks.get(id)?;
                let key = flyout_key(block);
                if !seen.insert(key.clone()) {
                    return None;
                }
                let definition = definitions::definition(&self.definitions, &block.opcode);
                Some(BlockChoice {
                    label: self
                        .flyout
                        .layout
                        .block(id)
                        .map(|block| block_label(block, &key))
                        .unwrap_or_else(|| key.clone()),
                    opcode: key,
                    category: definition
                        .map(|def| def.category.clone())
                        .unwrap_or_default(),
                })
            })
            .collect();
        let Some(insert) = tools.show_insert(ctx, settings, self.workspace_rect, &choices) else {
            return;
        };
        let Some(root) = self
            .flyout
            .workspace
            .roots
            .iter()
            .find(|id| flyout_key(&self.flyout.workspace.blocks[*id]) == insert.opcode)
            .cloned()
        else {
            return;
        };
        let before = self.workspace.clone();
        let source = self.flyout.workspace.clone();
        let mut workspace = std::mem::take(&mut self.workspace);
        let position =
            settings.snap_script(self.view(self.workspace_rect).world(insert.screen_position));
        self.selected_block = workspace.import(&source, &root, position, true, || self.new_id());
        self.workspace = workspace;
        self.finish(before, rt);
    }

    pub fn find_items(&self, state: &AppState) -> Vec<FindItem> {
        let mut items = Vec::new();
        if let Some(target) = state.editing() {
            items.extend(
                self.layout
                    .scripts
                    .iter()
                    .flat_map(|script| &script.blocks)
                    .filter(|block| {
                        self.workspace
                            .blocks
                            .get(&block.id)
                            .is_some_and(|source| !source.shadow)
                    })
                    .map(|block| FindItem {
                        label: block_label(block, &self.workspace.blocks[&block.id].opcode),
                        detail: target.name.clone(),
                        location: Location::Block {
                            target: target.id.clone(),
                            block: block.id.clone(),
                        },
                    }),
            );
        }
        for target in &state.targets {
            items.extend(
                target
                    .costumes
                    .iter()
                    .enumerate()
                    .map(|(index, item)| FindItem {
                        label: item.name.clone(),
                        detail: target.name.clone(),
                        location: Location::Costume {
                            target: target.id.clone(),
                            index,
                        },
                    }),
            );
            items.extend(
                target
                    .sounds
                    .iter()
                    .enumerate()
                    .map(|(index, item)| FindItem {
                        label: item.name.clone(),
                        detail: target.name.clone(),
                        location: Location::Sound {
                            target: target.id.clone(),
                            index,
                        },
                    }),
            );
        }
        items
    }

    pub fn focus_block(&mut self, id: &str) -> bool {
        let Some(block) = self.layout.block(id) else {
            return false;
        };
        self.pan = self.workspace_rect.size() * 0.35 - block.at.to_vec2() * self.zoom;
        self.selected_block = Some(id.to_owned());
        true
    }

    pub fn current_target(&self) -> Option<&str> {
        self.target.as_deref()
    }
}

fn flyout_key(block: &model::Block) -> String {
    block
        .mutation
        .as_ref()
        .and_then(|mutation| mutation.attr("proccode"))
        .map(str::to_owned)
        .unwrap_or_else(|| block.opcode.clone())
}

fn block_label(block: &layout::PlacedBlock, fallback: &str) -> String {
    let label = block
        .measure
        .decorations
        .iter()
        .filter_map(|decoration| match decoration {
            layout::Visual::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ");
    if label.is_empty() {
        fallback.replace('_', " ")
    } else {
        label
    }
}

impl Editor {
    pub(crate) fn cleanup_plus(&mut self, make_space: Option<&str>, rt: &mut dyn Runtime) {
        use rw_addons::blocks::{ScriptBounds, clean_up};
        let bounds: Vec<_> = self
            .layout
            .scripts
            .iter()
            .map(|script| {
                let root = &self.workspace.blocks[&script.root];
                let comments = self.workspace.comments.values().filter(|comment| {
                    comment
                        .block
                        .as_deref()
                        .is_some_and(|id| script.blocks.iter().any(|block| block.id == id))
                });
                let width_with_comments = comments
                    .map(|comment| comment.at.x + comment.size.x - root.at.x)
                    .fold(script.bounds.width(), f32::max);
                ScriptBounds {
                    id: &script.root,
                    position: root.at,
                    size: script.bounds.size(),
                    width_with_comments,
                    orphan_reporter: root.shape(&self.definitions).reporter(),
                }
            })
            .collect();
        let root = make_space.and_then(|id| {
            self.layout
                .scripts
                .iter()
                .find(|script| script.blocks.iter().any(|block| block.id == id))
                .map(|script| script.root.as_str())
        });
        let plan = clean_up(&bounds, root, true);
        let before = self.workspace.clone();
        for (root, position) in plan.moves {
            let original = self.workspace.blocks[root].at;
            let script: BTreeSet<_> = self
                .workspace
                .descendants(root)
                .into_iter()
                .map(str::to_owned)
                .collect();
            for comment in self.workspace.comments.values_mut() {
                if comment
                    .block
                    .as_deref()
                    .is_some_and(|id| script.contains(id))
                {
                    comment.at += position - original;
                }
            }
            if let Some(block) = self.workspace.blocks.get_mut(root) {
                block.at = position;
            }
        }
        self.finish(before, rt);
    }

    pub(crate) fn paste_clipboard_at(&mut self, position: Pos2, rt: &mut dyn Runtime) {
        if let Some((source, id, orig, include_next)) = self.clipboard.take() {
            let before = self.workspace.clone();
            let mut workspace = std::mem::take(&mut self.workspace);
            self.selected_block =
                workspace.import(&source, &id, position, include_next, || self.new_id());
            self.workspace = workspace;
            self.clipboard = Some((source, id, orig, include_next));
            self.finish(before, rt);
        }
    }

    pub(crate) fn switch_block(
        &mut self,
        id: &str,
        rule: &rw_addons::switches::BlockSwitch,
        rt: &mut dyn Runtime,
    ) {
        if rule.is_noop {
            return;
        }
        let before = self.workspace.clone();
        let parent = before.parents().get(id).cloned();
        let at = self
            .layout
            .block(id)
            .map_or(self.context_at, |block| block.at);
        let mut source = before.clone();
        let Some(mut block) = source.blocks.remove(id) else {
            return;
        };
        for name in &rule.split_inputs {
            if let Some(input) = block.inputs.remove(name) {
                if let Some(shadow) = input.shadow {
                    source.remove_tree(&shadow);
                }
                if let Some(active) = input.active.filter(|id| source.blocks.contains_key(id)) {
                    let at = self
                        .layout
                        .block(&active)
                        .map_or(at + vec2(48.0, 48.0), |block| block.at);
                    source.detach(&active, at);
                }
            }
        }
        for (name, opcode) in &rule.remap_shadow_type {
            if let Some(shadow) = block
                .inputs
                .get(name)
                .and_then(|input| input.shadow.as_ref())
                .and_then(|id| source.blocks.get_mut(id))
            {
                let text = shadow
                    .fields
                    .values()
                    .next()
                    .map(|field| field.text.clone())
                    .unwrap_or_default();
                shadow.fields.clear();
                let field = match opcode.as_str() {
                    "text" => "TEXT",
                    "colour_picker" => "COLOUR",
                    _ => "NUM",
                };
                shadow.fields.insert(
                    field.to_owned(),
                    model::Field {
                        text,
                        ..Default::default()
                    },
                );
                shadow.opcode.clone_from(opcode);
            }
        }
        for (old, new) in &rule.remap_input_name {
            if let Some(input) = block.inputs.remove(old) {
                block.inputs.insert(new.clone(), input);
            }
            if let Some(field) = block.fields.remove(old) {
                block.fields.insert(new.clone(), field);
            }
        }
        for (name, values) in &rule.map_field_values {
            let name = rule.remap_input_name.get(name).unwrap_or(name);
            if let Some(field) = block.fields.get_mut(name)
                && let Some(value) = values.get(&field.text)
            {
                field.text.clone_from(value);
            }
        }
        if let Some(opcode) = &rule.opcode {
            block.opcode.clone_from(opcode);
        }
        if let Some(value) = &rule.field_value
            && let Some(field) = block.fields.get_mut("VALUE")
        {
            field.text.clone_from(value);
        }
        if !rule.mutate.is_empty() {
            let mutation = block
                .mutation
                .get_or_insert_with(|| model::Xml::new("mutation"));
            for (key, value) in &rule.mutate {
                mutation
                    .attrs
                    .insert(key.clone(), definitions::value_text(value));
            }
        }
        for (name, input) in &rule.create_inputs {
            if block.inputs.contains_key(name) {
                continue;
            }
            let id = self.new_id();
            let random_rgb = (self.sequence as u32).wrapping_mul(0x4b1d_a867);
            let text = definitions::value_text(&input.resolve(random_rgb));
            source.blocks.insert(
                id.clone(),
                model::Block {
                    opcode: input.shadow_type.clone(),
                    shadow: true,
                    fields: BTreeMap::from([(
                        input.field().to_owned(),
                        model::Field {
                            text,
                            ..Default::default()
                        },
                    )]),
                    ..Default::default()
                },
            );
            block.inputs.insert(
                name.clone(),
                model::Input {
                    shadow: Some(id),
                    ..Default::default()
                },
            );
        }
        source.blocks.insert(id.to_owned(), block);
        let mut workspace = source.clone();
        workspace.remove_tree(id);
        let Some(replacement) = workspace.import(&source, id, at, true, || self.new_id()) else {
            return;
        };
        if let Some(parent) = parent {
            let statement = match &parent {
                model::Socket::Next(_) => true,
                model::Socket::Input(parent, name) => before.blocks[parent].inputs[name].statement,
            };
            workspace.connect(&replacement, &parent, statement, at);
        }
        self.selected_block = Some(replacement);
        self.workspace = workspace;
        self.finish(before, rt);
    }
}

impl Editor {
    pub(crate) fn draw_flyout_lock(&mut self, ui: &egui::Ui, flyout: Rect, theme: &Theme) {
        let Some(settings) = self.addon_settings.as_deref() else {
            return;
        };
        if !settings.enabled("hide-flyout")
            || settings.string_setting("hide-flyout", "toggle") == "category"
        {
            return;
        }
        let Some(locked) = self.flyout_lock.as_mut() else {
            return;
        };
        let rect = Rect::from_min_size(flyout.right_top() + vec2(-47.0, 3.0), vec2(32.0, 32.0));
        let button = ui
            .interact(rect, ui.scope_id().with("flyout-lock"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if *locked {
                "Unlock palette"
            } else {
                "Lock palette"
            });
        let (fill, stroke) = if *locked {
            (theme.looks_secondary, theme.looks_secondary_dark)
        } else {
            (theme.ui_white, theme.ui_black_transparent)
        };
        ui.painter().rect(
            rect,
            4.0,
            fill,
            egui::Stroke::new(1.0, stroke),
            egui::StrokeKind::Inside,
        );
        rw_addons::blocks::flyout_lock_icon(*locked)
            .paint_at(ui, Rect::from_center_size(rect.center(), vec2(20.0, 20.0)));
        if button.clicked() {
            *locked = !*locked;
            ui.ctx().request_repaint();
        }
    }

    pub(crate) fn draw_comment_preview(&mut self, ui: &egui::Ui, canvas: Rect, view: View) {
        let Some(settings) = self.addon_settings.as_deref().filter(|settings| {
            settings.enabled("editor-comment-previews")
                && settings.bool_setting("editor-comment-previews", "hover-view")
        }) else {
            self.comment_hover = None;
            return;
        };
        let pointer = ui
            .ctx()
            .pointer_hover_pos()
            .filter(|point| canvas.contains(*point) && self.drag.is_none());
        let found = pointer.and_then(|point| {
            let world = view.world(point);
            if let Some((id, comment)) = self.workspace.comments.iter().find(|(_, comment)| {
                comment.minimized && input::comment_header(comment).contains(world)
            }) {
                let delay = match settings.string_setting("editor-comment-previews", "delay") {
                    "none" => 0.0,
                    "long" => 0.5,
                    _ => 0.3,
                };
                return Some((
                    id,
                    comment,
                    view.rect(input::comment_header(comment)),
                    delay,
                ));
            }
            let placed = self.layout.hit(world)?;
            let block = self.workspace.blocks.get(&placed.id)?;
            let direct = self
                .workspace
                .comments
                .iter()
                .find(|(_, comment)| comment.block.as_ref() == Some(&placed.id));
            if let Some((id, comment)) = direct
                && let Some(delay) = settings.comment_delay(false)
            {
                return Some((id, comment, view.rect(placed.bounds), delay));
            }
            let delay = settings.comment_delay(true)?;
            if block.opcode != "procedures_call" {
                return None;
            }
            let code = block.mutation.as_ref()?.attr("proccode")?;
            let (definition, _) = self.workspace.blocks.iter().find(|(_, def)| {
                def.opcode == "procedures_definition"
                    && def
                        .inputs
                        .get("custom_block")
                        .and_then(model::Input::visible)
                        .and_then(|id| self.workspace.blocks.get(id))
                        .and_then(|block| block.mutation.as_ref())
                        .and_then(|mutation| mutation.attr("proccode"))
                        == Some(code)
            })?;
            let (id, comment) = self
                .workspace
                .comments
                .iter()
                .find(|(_, comment)| comment.block.as_ref() == Some(definition))?;
            Some((id, comment, view.rect(placed.bounds), delay))
        });
        let Some((id, comment, mut anchor, delay)) =
            found.filter(|(_, comment, _, _)| !comment.text.is_empty())
        else {
            self.comment_hover = None;
            return;
        };
        let time = ui.input(|input| input.time);
        let entry = self.comment_hover.get_or_insert_with(|| (id.clone(), time));
        if entry.0 != *id {
            *entry = (id.clone(), time);
        }
        let remaining = f64::from(delay) - (time - entry.1);
        if remaining > 0.0 {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(remaining));
            return;
        }
        if settings.bool_setting("editor-comment-previews", "follow-mouse")
            && let Some(point) = pointer
        {
            anchor = Rect::from_pos(point + vec2(0.0, 12.0));
        }
        rw_addons::blocks::paint_comment_preview(
            ui,
            anchor,
            &comment.text,
            settings.bool_setting("editor-comment-previews", "reduce-transparency"),
        );
    }
}
