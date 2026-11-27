use super::*;
use egui::{Align2, FontId, Frame, Margin, Response, Stroke, StrokeKind};
use model::{Block, Comment, Field, Input, Variable, Xml};
use rw_theme::text::{Font, TextStyle, Weight};

pub(super) enum Dialog {
    Variable {
        kind: String,
        id: Option<Id>,
        value: String,
        local: bool,
        cloud: bool,
        target_block: Option<(Id, String)>,
    },
    DeleteVariable(Id),
    Procedure(Procedure),
    Comment {
        id: Id,
        value: String,
    },
    DeleteAll,
    Extensions,
}

#[derive(Clone)]
enum Part {
    Label(String),
    Input {
        kind: char,
        name: String,
        id: String,
    },
}

pub(super) struct Procedure {
    parts: Vec<Part>,
    warp: bool,
    editing: Option<String>,
    return_kind: Option<String>,
    active_part: Option<usize>,
}

impl Default for Procedure {
    fn default() -> Self {
        Self {
            parts: vec![Part::Label("block name".into())],
            warp: false,
            editing: None,
            return_kind: None,
            active_part: None,
        }
    }
}

impl Procedure {
    fn from_mutation(mutation: &Xml) -> Self {
        let code = mutation.attr("proccode").unwrap_or_default();
        let mut ids = mutation
            .attr("argumentids")
            .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
            .unwrap_or_default()
            .into_iter();
        let mut names = mutation
            .attr("argumentnames")
            .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
            .unwrap_or_default()
            .into_iter();
        let mut parts = Vec::new();
        let mut rest = code;
        while let Some((text, tail)) = rest.split_once('%') {
            if !text.trim().is_empty() {
                parts.push(Part::Label(text.trim().to_owned()));
            }
            if let Some(kind) = tail.chars().next().filter(|c| matches!(c, 'n' | 's' | 'b')) {
                if let (Some(id), Some(name)) = (ids.next(), names.next()) {
                    parts.push(Part::Input { kind, name, id });
                }
                rest = &tail[1..];
            } else {
                parts.push(Part::Label("%".into()));
                rest = tail;
            }
        }
        if !rest.trim().is_empty() {
            parts.push(Part::Label(rest.trim().to_owned()));
        }
        Self {
            parts,
            warp: mutation.attr("warp") == Some("true"),
            editing: Some(code.to_owned()),
            return_kind: mutation.attr("return").map(str::to_owned),
            active_part: None,
        }
    }

    fn mutation(&self) -> Xml {
        let mut mutation = Xml::new("mutation");
        let mut ids = Vec::new();
        let mut names = Vec::new();
        let mut defaults = Vec::new();
        let mut code = Vec::new();
        for part in &self.parts {
            match part {
                Part::Label(text) if !text.trim().is_empty() => code.push(text.trim().to_owned()),
                Part::Label(_) => {}
                Part::Input { kind, name, id } => {
                    code.push(format!("%{kind}"));
                    ids.push(id);
                    names.push(name);
                    defaults.push(if *kind == 'b' { "false" } else { "" });
                }
            }
        }
        mutation.attrs.extend([
            ("proccode".into(), code.join(" ")),
            ("argumentids".into(), json!(ids).to_string()),
            ("argumentnames".into(), json!(names).to_string()),
            ("argumentdefaults".into(), json!(defaults).to_string()),
            ("warp".into(), self.warp.to_string()),
        ]);
        if let Some(value) = &self.return_kind {
            mutation.attrs.insert("return".into(), value.clone());
        }
        mutation
    }
}

#[derive(Clone)]
enum MenuAction {
    Duplicate(Id),
    Delete(Id),
    ToggleComment(Id),
    Comment,
    Cleanup,
    Undo,
    Redo,
    DeleteAll,
    Rename(Id),
    DeleteVariable(Id),
    EditProcedure(Id),
    BlockAddon(rw_addons::blocks::BlockAction),
    Switch(&'static rw_addons::switches::BlockSwitch),
    Addon(String),
}

impl Editor {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        workspace: Rect,
        flyout: Rect,
        category_rect: Rect,
        _state: &AppState,
        _rt: &mut dyn Runtime,
        theme: &Theme,
        palette: Palette,
    ) {
        let painter = ui.painter();
        if self.options.show_flyout {
            painter.rect_filled(workspace.union(flyout), 0.0, palette.get("workspace"));
        } else {
            painter.rect_filled(workspace, 0.0, palette.get("workspace"));
        }
        let view = self.view(workspace);
        let wp = painter.with_clip_rect(painter.clip_rect().intersect(workspace));
        if self.options.show_grid && workspace.is_positive() {
            let grid_rect = if self.options.show_flyout {
                workspace.union(flyout)
            } else {
                workspace
            };
            let grid_painter = painter.with_clip_rect(painter.clip_rect().intersect(grid_rect));
            let grid_size = self.addon_settings.as_deref().and_then(rw_addons::SettingsStore::script_grid).unwrap_or(40.0);
            grid(&grid_painter, grid_rect, view, palette.get("gridColor"), grid_size);
        }
        render::draw(
            painter,
            &self.layout,
            workspace,
            view,
            self.format,
            WidgetId::unique((&self.instance_key, "workspace")),
        );
        for id in &self.highlights {
            if let Some(b) = self.layout.block(id) {
                let outline = b
                    .measure
                    .path
                    .iter()
                    .map(|p| view.point(b.at + p.to_vec2()))
                    .collect();
                wp.add(egui::Shape::closed_line(
                    outline,
                    Stroke::new(4.0 * view.zoom, palette.get("stackGlow")),
                ));
            }
        }
        if let Some(color) = self.addon_settings.as_deref()
            .filter(|settings| settings.enabled("editor-stepping"))
            .and_then(|settings| settings.color_setting("editor-stepping", "highlight-color"))
        {
            for id in &self.executing_blocks {
                if let Some(block) = self.layout.block(id) {
                    wp.add(egui::Shape::closed_line(
                        block.measure.path.iter().map(|point| view.point(block.at + point.to_vec2())).collect(),
                        Stroke::new(4.0 * view.zoom, color),
                    ));
                }
            }
        }
        self.draw_comments(&wp, view);
        self.draw_comment_preview(ui, workspace, view);
        if let Some(hooks) = &self.hooks {
            hooks.overlay(
                WorkspaceView {
                    rect: workspace,
                    origin: view.origin,
                    zoom: view.zoom,
                },
                &wp,
            );
        }
        if let Some((id, text)) = &self.report
            && let Some(block) = self.layout.block(id)
        {
            let location = view.rect(block.bounds).center_bottom() + vec2(0.0, 3.0);
            let text = if text.chars().count() > 120 {
                text.chars().take(120).chain(['…']).collect::<String>()
            } else {
                text.clone()
            };
            let size = vec2(
                (layout::text_width(ui.ctx(), &text, 12.0) + 16.0).min(workspace.width()),
                24.0,
            );
            let rect = Rect::from_center_size(location + vec2(0.0, 12.0), size);
            wp.rect(
                rect,
                4.0,
                palette.get("valueReportBackground"),
                Stroke::new(1.0, palette.get("valueReportBorder")),
                StrokeKind::Inside,
            );
            wp.text(
                rect.center(),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(12.0),
                palette.get("valueReportForeground"),
            );
        }
        if self.options.show_flyout && flyout.is_positive() {
            let fp = painter.with_clip_rect(painter.clip_rect().intersect(flyout));
            fp.rect_filled(flyout, 0.0, palette.get("flyout").gamma_multiply(0.8));
            let view = self.flyout_view(flyout);
            render::draw(
                painter,
                &self.flyout.layout,
                flyout,
                view,
                self.format,
                WidgetId::unique((&self.instance_key, "flyout")),
            );
            let pointer = ui.ctx().pointer_hover_pos();
            for label in &self.flyout.labels {
                let rect = view.rect(label.rect);
                if !rect.expand(1.0).intersects(flyout) {
                    continue;
                }
                if label.action.is_some() {
                    let fill = if pointer.is_some_and(|p| rect.contains(p)) {
                        palette.get("buttonActiveBackground")
                    } else {
                        Color32::TRANSPARENT
                    };
                    fp.rect(
                        rect,
                        4.0 * view.zoom,
                        fill,
                        Stroke::new(view.zoom, palette.get("buttonBorder")),
                        StrokeKind::Inside,
                    );
                    render::paint_text(
                        &fp,
                        rect.center(),
                        Align2::CENTER_CENTER,
                        &label.text,
                        TextStyle::new(Font::Blocks, 16.0 * view.zoom).weight(Weight::Medium),
                        palette.get("buttonForeground"),
                    );
                } else {
                    render::paint_text(
                        &fp,
                        rect.left_center(),
                        Align2::LEFT_CENTER,
                        &label.text,
                        TextStyle::new(Font::Blocks, (56.0 / 3.0) * view.zoom).bold(),
                        palette.get("flyoutLabelColor"),
                    );
                }
            }
            for checkbox in &self.flyout.checkboxes {
                let rect = view.rect(checkbox.rect);
                if !rect.intersects(flyout) {
                    continue;
                }
                let checked = self.monitors.contains(&checkbox.displayed_id);
                let (fill, border) = if checked {
                    (
                        palette.get("checkboxActiveBackground"),
                        palette.get("checkboxActiveBorder"),
                    )
                } else {
                    (
                        palette.get("checkboxInactiveBackground"),
                        palette.get("checkboxInactiveBorder"),
                    )
                };
                fp.rect(
                    rect,
                    5.0 * view.zoom,
                    fill,
                    Stroke::new(view.zoom, border),
                    StrokeKind::Inside,
                );
                if checked {
                    let pts = [
                        (1.0 / 4.0, 1.0 / 2.0),
                        (5.0 / 12.0, 2.0 / 3.0),
                        (3.0 / 4.0, 1.0 / 3.0),
                    ];
                    fp.add(egui::Shape::line(
                        pts.iter()
                            .map(|(x, y)| rect.min + vec2(rect.width() * x, rect.height() * y))
                            .collect(),
                        Stroke::new(4.0 * view.zoom, palette.get("checkboxCheck")),
                    ));
                }
            }
        }
        self.draw_categories(ui, category_rect, palette, theme);
        if self.options.show_flyout {
            let stroke = Stroke::new(1.0, theme.ui_black_transparent);
            painter.vline(flyout.left() + 0.5, flyout.y_range(), stroke);
            painter.vline(flyout.right() + 0.5, flyout.y_range(), stroke);
            self.draw_flyout_lock(ui, flyout, theme);
        }
        for bar in self.scrollbars(workspace, flyout) {
            let hover = ui
                .ctx()
                .pointer_hover_pos()
                .is_some_and(|p| bar.track.contains(p));
            let color = if bar.flyout {
                Color32::from_gray(if hover { 170 } else { 187 })
            } else {
                palette.get(if hover { "scrollbarHover" } else { "scrollbar" })
            };
            painter.rect_filled(bar.handle, 4.0, color);
        }
        if self.options.show_zoom_controls && workspace.width() >= 72.0 {
            for (rect, image) in input::zoom_buttons(workspace).into_iter().zip([
                "zoom-in.svg",
                "zoom-out.svg",
                "zoom-reset.svg",
            ]) {
                render::paint_media(&wp, image, rect);
            }
        }
        if let Some(drag) = &self.drag {
            if let Some(snap) = &drag.snap
                && let Some(root) = drag.layout.block(&drag.root)
            {
                let occupied_reporter =
                    if let connect::Dock::At(model::Socket::Input(id, name), false) = &snap.dock {
                        self.workspace.blocks[id]
                            .inputs
                            .get(name)
                            .and_then(Input::visible)
                            .and_then(|id| self.layout.block(id))
                    } else {
                        None
                    };
                if let Some(reporter) = occupied_reporter {
                    let path = reporter
                        .measure
                        .path
                        .iter()
                        .map(|p| view.point(reporter.at + p.to_vec2()))
                        .collect();
                    wp.add(egui::Shape::closed_line(
                        path,
                        Stroke::new(2.0 * view.zoom, palette.get("replacementGlow")),
                    ));
                } else {
                    let color = palette.get("insertionMarker").gamma_multiply(0.2);
                    let mut mesh = egui::Mesh::default();
                    let path: Vec<_> = root
                        .measure
                        .path
                        .iter()
                        .map(|p| view.point(snap.at + p.to_vec2()))
                        .collect();
                    layout::tessellate(&mut mesh, &path, Vec2::ZERO, color, Stroke::NONE);
                    wp.add(egui::Shape::mesh(mesh));
                }
            }
            let editor_rect = category_rect.union(workspace);
            if editor_rect.is_positive() {
                let origin = view.point(drag.at);
                let shadow_painter =
                    painter.with_clip_rect(painter.clip_rect().intersect(editor_rect));
                for block in drag.layout.scripts.iter().flat_map(|s| &s.blocks) {
                    let path = block
                        .measure
                        .path
                        .iter()
                        .map(|p| {
                            origin + (p.to_vec2() + block.at.to_vec2()) * self.zoom + vec2(2.0, 4.0)
                        })
                        .collect::<Vec<_>>();
                    shadow_painter.add(egui::Shape::closed_line(
                        path,
                        Stroke::new(5.0, Color32::from_black_alpha(52)),
                    ));
                }
                render::draw(
                    painter,
                    &drag.layout,
                    editor_rect,
                    View {
                        origin,
                        zoom: view.zoom,
                    },
                    self.format,
                    WidgetId::unique((&self.instance_key, "drag")),
                );
            }
        }
    }

    fn draw_categories(&mut self, ui: &egui::Ui, rect: Rect, palette: Palette, theme: &Theme) {
        if !rect.is_positive() {
            return;
        }
        let cp = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
        let extension = Rect::from_min_max(
            pos2(
                rect.left(),
                (rect.bottom() - input::EXTENSION_HEIGHT).max(rect.top()),
            ),
            rect.max,
        );
        cp.rect_filled(rect, 0.0, palette.get("toolbox"));
        let inner = cp.with_clip_rect(
            cp.clip_rect()
                .intersect(Rect::from_min_max(rect.min, extension.right_top())),
        );
        let selected = self
            .flyout
            .categories
            .iter()
            .rposition(|c| c.y * START_SCALE <= self.flyout_scroll + 1.0)
            .unwrap_or(0);
        let pointer = ui.ctx().pointer_hover_pos();
        for (i, category) in self.flyout.categories.iter().enumerate() {
            let row = Rect::from_min_size(
                rect.min + vec2(0.0, i as f32 * input::CATEGORY_ROW - self.category_scroll),
                vec2(rect.width(), input::CATEGORY_ROW),
            );
            if !row.intersects(inner.clip_rect()) {
                continue;
            }
            let hover = pointer.is_some_and(|p| row.contains(p));
            if i == selected {
                inner.rect_filled(row, 0.0, palette.get("toolboxSelected"));
            }
            let center = pos2(row.center().x, row.top() + 16.0);
            let colors = self.addon_settings.as_deref().and_then(|settings| settings.block_colors(&category.id, None));
            inner.circle(
                center,
                9.5,
                colors.map_or(category.color[0], |custom| custom.icon_background),
                Stroke::new(1.0, colors.map_or(category.color[1], |custom| custom.icon_border)),
            );
            if let Some(icon) = self.addon_settings.as_deref().and_then(|settings| settings.palette_icon(&category.id)) {
                egui::Image::new(icon).paint_at(ui, Rect::from_center_size(center, vec2(12.0, 12.0)));
            }
            render::paint_text(
                &inner,
                pos2(center.x, row.top() + 34.0),
                Align2::CENTER_CENTER,
                &category.name,
                TextStyle::gui(10.4),
                palette.get(if hover { "toolboxHover" } else { "toolboxText" }),
            );
        }
        cp.rect_filled(extension, 0.0, theme.looks_secondary);
        let fade_height = 15.0;
        let fade = Rect::from_min_max(
            extension.left_top() - vec2(0.0, fade_height),
            extension.right_top(),
        );
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(fade.left_top(), Color32::TRANSPARENT);
        mesh.colored_vertex(fade.right_top(), Color32::TRANSPARENT);
        mesh.colored_vertex(fade.right_bottom(), Color32::from_black_alpha(38));
        mesh.colored_vertex(fade.left_bottom(), Color32::from_black_alpha(38));
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        cp.add(egui::Shape::mesh(mesh));
        image(
            &cp,
            rw_theme::gui_asset!("components/gui/icon--extensions.svg"),
            Rect::from_center_size(extension.center(), Vec2::splat(28.0)),
        );
        if pointer.is_some_and(|p| extension.contains(p)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if ui.input(|input| input.pointer.button_clicked(PointerButton::Primary))
                && ui.rect_contains_pointer(extension)
                && self.field.is_none()
                && self.drag.is_none()
            {
                self.dialog = Some(Dialog::Extensions);
            }
        }
    }

    fn draw_comments(&self, painter: &Painter, view: View) {
        let paper = Color32::from_rgb(254, 244, 156);
        let border = Color32::from_rgb(188, 169, 3);
        for (id, comment) in &self.workspace.comments {
            let pointer = painter.ctx().pointer_interact_pos();
            let mut temporary;
            let comment = match (&self.press, pointer) {
                (Some(Press::Comment { id: moving, at, .. }), Some(pointer)) if moving == id => {
                    temporary = comment.clone();
                    temporary.at += view.world(pointer) - *at;
                    &temporary
                }
                (
                    Some(Press::ResizeComment {
                        id: resized,
                        at,
                        size,
                    }),
                    Some(pointer),
                ) if resized == id => {
                    temporary = comment.clone();
                    temporary.size = (*size + (view.world(pointer) - *at)).max(vec2(64.0, 54.0));
                    &temporary
                }
                _ => comment,
            };
            let rect = view.rect(input::comment_rect(comment));
            let header = view.rect(input::comment_header(comment));
            if !rect.intersects(painter.clip_rect()) {
                continue;
            }
            if let Some(block) = comment.block.as_ref().and_then(|id| self.layout.block(id)) {
                painter.line_segment(
                    [view.rect(block.bounds).right_center(), header.left_center()],
                    Stroke::new(2.0 * view.zoom, border),
                );
            }
            painter.rect(
                rect,
                4.0 * view.zoom,
                paper,
                Stroke::new(view.zoom, border),
                StrokeKind::Inside,
            );
            painter.rect_filled(header.shrink(view.zoom), 1.0, Color32::from_black_alpha(26));
            if comment.minimized {
                let label: String = comment
                    .text
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(20)
                    .collect();
                painter
                    .with_clip_rect(header.shrink2(vec2(32.0, 0.0) * view.zoom))
                    .text(
                        header.center(),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(16.0 * view.zoom),
                        Color32::BLACK,
                    );
            }
            let icon_size = Vec2::splat(32.0 * view.zoom);
            render::paint_media(
                painter,
                if comment.minimized {
                    "comment-arrow-down.svg"
                } else {
                    "comment-arrow-up.svg"
                },
                Rect::from_min_size(header.min, icon_size),
            );
            render::paint_media(
                painter,
                "delete-x.svg",
                Rect::from_min_size(header.right_top() - vec2(icon_size.x, 0.0), icon_size),
            );
            if !comment.minimized {
                let body = Rect::from_min_max(pos2(rect.left(), header.bottom()), rect.max)
                    .shrink(12.0 * view.zoom);
                let body_painter = painter.with_clip_rect(painter.clip_rect().intersect(body));
                let (body_text, text_color) = if comment.text.is_empty() {
                    ("Say something...", Color32::from_black_alpha(128))
                } else {
                    (comment.text.as_str(), Color32::BLACK)
                };
                let galley = painter.layout(
                    body_text.to_owned(),
                    FontId::proportional(16.0 * view.zoom),
                    text_color,
                    body.width().max(1.0),
                );
                body_painter.galley(body.min, galley, text_color);
                let corner = rect.right_bottom() - Vec2::splat(2.0 * view.zoom);
                for offset in [5.0, 10.0] {
                    painter.line_segment(
                        [
                            corner - vec2(offset * view.zoom, 0.0),
                            corner - vec2(0.0, offset * view.zoom),
                        ],
                        Stroke::new(view.zoom, Color32::from_gray(136)),
                    );
                }
            }
        }
    }

    pub(super) fn context_menu(
        &mut self,
        ui: &egui::Ui,
        response: &Response,
        workspace: Rect,
        rt: &mut dyn Runtime,
    ) {
        if self.dialog.is_some() || self.field.is_some() || self.drag.is_some() {
            return;
        }
        if response.secondary_clicked() {
            let Some(pointer) = ui
                .ctx()
                .pointer_interact_pos()
                .filter(|pos| workspace.contains(*pos))
            else {
                return;
            };
            self.report = None;
            let world = self.view(workspace).world(pointer);
            self.context_at = world;
            self.context_block = self.layout.hit(world).map(|b| b.id.clone());
            if let Some(id) = &mut self.context_block
                && self.workspace.blocks[id].shadow
                && let Some(parent) = self.workspace.parents().get(id.as_str())
            {
                *id = parent.parent().clone();
            }
        }
        if self.capture_context.is_none()
            && !response.secondary_clicked()
            && !response.context_menu_opened()
        {
            return;
        }
        let block_view = self.context_block.as_ref().and_then(|id| {
            let block = self.layout.block(id)?;
            Some(BlockView {
                id,
                opcode: &self.workspace.blocks[id].opcode,
                position: block.at,
                screen_rect: self.view(workspace).rect(block.bounds),
            })
        });
        let mut items = Vec::new();
        if let Some(hooks) = &self.hooks {
            hooks.context_menu(block_view, &mut items);
        }
        use rw_addons::blocks::{BlockAction, Menu};
        let settings = self.addon_settings.clone();
        let block = self.context_block.as_deref().and_then(|id| self.workspace.blocks.get(id));
        let menu = block.map_or(Menu::Workspace { has_clipboard: self.clipboard.is_some() }, |block| Menu::Block {
            is_shadow: block.shadow,
            at_root: self.context_block.as_ref().is_some_and(|id| self.workspace.roots.contains(id)),
            is_reporter: block.shape(&self.definitions).reporter(),
        });
        let mut popup = egui::Popup::context_menu(response);
        let menu_colors = settings.as_deref().filter(|settings| settings.enabled("editor-colored-context-menus"))
            .and_then(|_| self.context_block.as_deref()).and_then(|id| self.layout.block(id))
            .map(|block| block.measure.colors);
        if let Some([fill, _, border]) = menu_colors {
            popup = popup.frame(egui::Frame::popup(ui.style()).fill(fill).stroke(Stroke::new(1.0, border)));
        }
        let mut chosen = None;
        let popup = if let Some(point) = self.capture_context {
            popup.open(true).anchor(point)
        } else {
            popup
        };
        popup.show(|ui| {
            if menu_colors.is_some() {
                ui.visuals_mut().override_text_color = Some(Color32::WHITE);
            }
            let mut entry = |ui: &mut egui::Ui, enabled, label: &str, action| {
                if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                    chosen = Some(action);
                    ui.close();
                }
            };
            if let Some(id) = &self.context_block {
                let block = &self.workspace.blocks[id];
                if self.workspace.blocks[id]
                    .attrs
                    .get("deletable")
                    .is_none_or(|v| v != "false")
                {
                    let attached = self
                        .workspace
                        .comments
                        .values()
                        .any(|c| c.block.as_ref() == Some(id));
                    entry(ui, true, "Duplicate", MenuAction::Duplicate(id.clone()));
                    entry(
                        ui,
                        true,
                        if attached {
                            "Remove Comment"
                        } else {
                            "Add Comment"
                        },
                        MenuAction::ToggleComment(id.clone()),
                    );
                    entry(ui, true, "Delete Block", MenuAction::Delete(id.clone()));
                }
                if matches!(block.opcode.as_str(), "data_variable" | "data_listcontents")
                    && let Some(var) = block.fields.values().find_map(|f| f.id.clone())
                {
                    let list = block.opcode == "data_listcontents";
                    entry(
                        ui,
                        true,
                        if list {
                            "Rename list"
                        } else {
                            "Rename variable"
                        },
                        MenuAction::Rename(var.clone()),
                    );
                    entry(
                        ui,
                        true,
                        if list {
                            "Delete list"
                        } else {
                            "Delete variable"
                        },
                        MenuAction::DeleteVariable(var),
                    );
                }
                if matches!(
                    block.opcode.as_str(),
                    "procedures_definition" | "procedures_call"
                ) {
                    entry(ui, true, "Edit", MenuAction::EditProcedure(id.clone()));
                }
            } else {
                entry(ui, !self.history.undo.is_empty(), "Undo", MenuAction::Undo);
                entry(ui, !self.history.redo.is_empty(), "Redo", MenuAction::Redo);
                entry(
                    ui,
                    self.workspace.roots.len() > 1,
                    "Clean up Blocks",
                    MenuAction::Cleanup,
                );
                entry(ui, true, "Add Comment", MenuAction::Comment);
                let count = self.block_count();
                let label = if count == 1 {
                    "Delete Block".into()
                } else {
                    format!("Delete {count} Blocks")
                };
                entry(ui, count > 0, &label, MenuAction::DeleteAll);
            }
            if let Some(settings) = settings.as_deref() {
                if let Some(block) = block.filter(|block| !block.shadow) {
                    let procedure = block.mutation.as_ref().and_then(|mutation| mutation.attr("proccode"));
                    for rule in settings.block_switches(&block.opcode, procedure) {
                        let label = rule.msg.clone().unwrap_or_else(|| {
                            rule.opcode.as_deref().and_then(|opcode| definitions::definition(&self.definitions, opcode))
                                .and_then(|definition| definition.rows.first())
                                .map(|(label, _)| label.clone())
                                .unwrap_or_else(|| block.opcode.replace('_', " "))
                        });
                        entry(ui, true, &label, MenuAction::Switch(rule));
                    }
                }
                for action in settings.block_menu(menu) {
                    if !matches!(action, BlockAction::CopyReporter | BlockAction::SaveImage | BlockAction::RenameMessage) {
                        entry(ui, true, action.label(), MenuAction::BlockAddon(action));
                    }
                }
            }
            for item in items {
                entry(ui, item.enabled, &item.label, MenuAction::Addon(item.id));
            }
        });
        match chosen {
            Some(MenuAction::Duplicate(id)) => {
                self.duplicate(&id, self.context_at + vec2(16.0, 16.0), true, rt)
            }
            Some(MenuAction::Delete(id)) => self.remove_block(&id, true, rt),
            Some(MenuAction::ToggleComment(id)) => {
                if let Some(existing) = self
                    .workspace
                    .comments
                    .iter()
                    .find(|(_, c)| c.block.as_ref() == Some(&id))
                    .map(|(id, _)| id.clone())
                {
                    let before = self.workspace.clone();
                    self.workspace.comments.remove(&existing);
                    self.finish(before, rt);
                } else {
                    let at = self
                        .layout
                        .block(&id)
                        .map_or(self.context_at, |b| b.bounds.right_top())
                        + vec2(24.0, 0.0);
                    self.add_comment(at, Some(id), rt);
                }
            }
            Some(MenuAction::Comment) => self.add_comment(self.context_at, None, rt),
            Some(MenuAction::Cleanup) => {
                let old = self.workspace.clone();
                let mut roots = self.workspace.roots.clone();
                roots.sort_by(|a, b| old.blocks[a].at.y.total_cmp(&old.blocks[b].at.y));
                let mut y = 0.0;
                for id in roots {
                    if let Some(block) = self.layout.block(&id) {
                        self.workspace
                            .blocks
                            .get_mut(&id)
                            .expect("cleanup block exists")
                            .at = pos2(0.0, y);
                        y += block.measure.stack_height + geometry::STACK_HEIGHT;
                    }
                }
                self.finish(old, rt);
            }
            Some(MenuAction::Undo) => self.history(false, rt),
            Some(MenuAction::Redo) => self.history(true, rt),
            Some(MenuAction::DeleteAll) => self.dialog = Some(Dialog::DeleteAll),
            Some(MenuAction::Rename(id)) => self.rename_dialog(id),
            Some(MenuAction::DeleteVariable(id)) => self.dialog = Some(Dialog::DeleteVariable(id)),
            Some(MenuAction::EditProcedure(id)) => {
                let block = &self.workspace.blocks[&id];
                let mutation = if block.opcode == "procedures_definition" {
                    block
                        .inputs
                        .get("custom_block")
                        .and_then(|i| i.visible())
                        .and_then(|id| self.workspace.blocks[id].mutation.as_ref())
                } else {
                    let code = block.mutation.as_ref().and_then(|m| m.attr("proccode"));
                    self.workspace
                        .blocks
                        .values()
                        .filter(|b| b.opcode == "procedures_prototype")
                        .filter_map(|b| b.mutation.as_ref())
                        .find(|m| m.attr("proccode") == code)
                };
                if let Some(mutation) = mutation {
                    self.dialog = Some(Dialog::Procedure(Procedure::from_mutation(mutation)));
                }
            }
            Some(MenuAction::BlockAddon(action)) => {
                match action {
                    BlockAction::Paste => self.paste_blocks(self.context_at, rt),
                    BlockAction::CleanUpPlus => self.cleanup_plus(None, rt),
                    BlockAction::MakeSpace => self.cleanup_plus(self.context_block.clone().as_deref(), rt),
                    BlockAction::CopyAll | BlockAction::CopyBlock | BlockAction::CutBlock => {
                        if let Some(id) = self.context_block.clone() {
                            self.clipboard = Some((self.workspace.clone(), id.clone(), action == BlockAction::CopyAll));
                            if action == BlockAction::CutBlock {
                                self.remove_block(&id, true, rt);
                            }
                        }
                    }
                    _ => {}
                }
            }
            Some(MenuAction::Switch(rule)) => {
                if let Some(id) = self.context_block.clone() {
                    self.switch_block(&id, rule, rt);
                }
            }
            Some(MenuAction::Addon(id)) => self.addon_actions.push(AddonAction {
                id,
                block_id: self.context_block.clone(),
                position: self.context_at,
            }),
            None => {}
        }
    }

    fn add_comment(&mut self, at: Pos2, block: Option<Id>, rt: &mut dyn Runtime) {
        let before = self.workspace.clone();
        let id = self.new_id();
        self.workspace.comments.insert(
            id,
            Comment {
                block,
                text: String::new(),
                at,
                size: vec2(200.0, 200.0),
                minimized: false,
            },
        );
        self.finish(before, rt);
    }

    fn rename_dialog(&mut self, id: Id) {
        if let Some(var) = self.workspace.variables.get(&id) {
            self.dialog = Some(Dialog::Variable {
                kind: var.kind.clone(),
                id: Some(id),
                value: var.name.clone(),
                local: var.local,
                cloud: var.cloud,
                target_block: None,
            });
        }
    }

    pub(super) fn show_field(
        &mut self,
        ui: &egui::Ui,
        state: &AppState,
        rt: &mut dyn Runtime,
        palette: Palette,
    ) {
        let Some(mut edit) = self.field.take() else {
            return;
        };
        if edit.eyedropper {
            if let Some(sample) = &self.stage_color {
                if sample.selected {
                    let [r, g, b, _] = sample.rgba;
                    let color = format!("#{r:02x}{g:02x}{b:02x}");
                    self.stage_color = None;
                    self.commit_field(edit, color.clone(), color, rt);
                    return;
                }
                let texture = ui.ctx().load_texture(
                    "stage-eyedropper",
                    sample.image.clone(),
                    egui::TextureOptions::NEAREST,
                );
                let painter = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Tooltip,
                    egui::Id::unique("stage-eyedropper"),
                ));
                let rect = Rect::from_center_size(sample.point + vec2(56.0, -56.0), vec2(80.0, 80.0));
                painter.image(
                    texture.id(),
                    rect,
                    Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                painter.rect_stroke(rect, 0.0, Stroke::new(2.0, Color32::BLACK), StrokeKind::Outside);
                painter.rect_stroke(
                    Rect::from_center_size(rect.center(), vec2(6.0, 6.0)),
                    0.0,
                    Stroke::new(1.0, Color32::BLACK),
                    StrokeKind::Outside,
                );
                ui.ctx().data_mut(|data| data.insert_temp(egui::Id::unique("stage-eyedropper-texture"), texture));
            }
            self.field = Some(edit);
            return;
        }
        let model = if edit.from_flyout {
            &self.flyout.workspace
        } else {
            &self.workspace
        };
        let Some(block) = model.blocks.get(&edit.block) else {
            return;
        };
        let arg = &edit.field.arg;
        let mut selected = None;
        let mut close = false;
        let mut commit = false;
        let mut action = None;
        let menu = layout::is_menu(arg);
        let color = arg.kind == "field_colour_slider";
        let matrix = arg.kind == "field_matrix";
        let note = arg.kind == "field_note";
        let note_extension = note.then(|| {
            model
                .blocks
                .values()
                .find(|parent| parent.children().any(|child| child == &edit.block))
                .and_then(|parent| parent.opcode.split_once('_'))
                .map_or("music", |(extension, _)| extension)
                .to_owned()
        });
        let sound_menu = block.opcode == "sound_sounds_menu";
        let matrix_off = definitions::definition(&self.definitions, &block.opcode)
            .map(|definition| palette.block(definition)[2])
            .unwrap_or_else(|| palette.category("more")[2]);
        let numeric = matches!(
            arg.kind.as_str(),
            "field_number" | "field_numberdropdown" | "field_angle"
        );
        let settings = self.addon_settings.clone();
        let touch = numeric && (edit.touch || settings.as_deref().is_some_and(|settings| settings.enabled("number-pad")));
        let mut options = if menu {
            toolbox::menu_options(&self.workspace, state, block, arg)
        } else {
            Vec::new()
        };
        if let Some(settings) = settings.as_deref() {
            settings.add_extra_keys(&block.opcode, &mut options);
        }
        let anchor = if menu || color || matrix {
            edit.anchor.left_bottom()
        } else {
            edit.anchor.left_top()
        };
        let style = theme_frame(palette);
        let area = egui::Area::new(WidgetId::unique((&self.instance_key, "field")))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor)
            .constrain(true)
            .show(ui.ctx(), |ui| {
                style.show(ui, |ui| {
                    if menu {
                        let options = if let Some(settings) = settings.as_deref().filter(|settings| settings.enabled("editor-searchable-dropdowns"))
                            && options.len() > 1
                        {
                            let search = ui.add(egui::TextEdit::singleline(&mut edit.search).hint_text("Search"));
                            if edit.fresh && arg.kind != "field_numberdropdown" { search.request_focus(); }
                            settings.filter_dropdown(&edit.search, options.into_iter().map(|(label, value)| (value, label)))
                                .into_iter().map(|(value, label)| (label, value)).collect()
                        } else { options };
                        egui::ScrollArea::vertical()
                            .max_height(240.0)
                            .show(ui, |ui| {
                                for (label, value) in options {
                                    let record = sound_menu && value.is_empty() && label == "record...";
                                    if ui.selectable_label(!record && edit.value == value, &label).clicked() {
                                        if record {
                                            raw(rt, "recordSound", json!([]));
                                            close = true;
                                        } else {
                                            selected = Some((label, value));
                                        }
                                    }
                                }
                                if arg.kind == "field_variable" {
                                    let kind = toolbox::variable_kind(arg);
                                    let item = if kind == "list" { "list" } else { "variable" };
                                    if kind == "broadcast_msg" {
                                        if ui.button("New message").clicked() {
                                            action = Some(Dialog::Variable {
                                                kind: kind.into(),
                                                id: None,
                                                value: String::new(),
                                                cloud: false,
                                                local: false,
                                                target_block: (!edit.from_flyout).then(|| {
                                                    (edit.block.clone(), arg.name.clone())
                                                }),
                                            });
                                        }
                                        if self.workspace.variables.contains_key(&edit.value)
                                            && settings.as_deref().is_some_and(|settings| settings.enabled("rename-broadcasts"))
                                            && ui.button("Rename message").clicked()
                                        {
                                            self.rename_dialog(edit.value.clone());
                                            close = true;
                                        }
                                    } else if self.workspace.variables.contains_key(&edit.value) {
                                        if ui.button(format!("Rename {item}")).clicked() {
                                            self.rename_dialog(edit.value.clone());
                                            close = true;
                                        }
                                        if ui.button(format!("Delete {item}")).clicked() {
                                            action =
                                                Some(Dialog::DeleteVariable(edit.value.clone()));
                                        }
                                    }
                                }
                            });
                    }
                    if matrix {
                        crate::special_fields::edit_matrix(
                            ui,
                            &mut edit.value,
                            &mut edit.matrix_painting,
                            matrix_off,
                        );
                    } else if note {
                        ui.add(egui::TextEdit::singleline(&mut edit.value).desired_width(64.0));
                        if let Some(pitch) = crate::special_fields::edit_note(ui, &mut edit.value) {
                            raw(rt, "playNote", json!([pitch, note_extension]));
                        }
                    } else if color {
                        let rgb = definitions::parse_color(&edit.value).unwrap_or(Color32::RED);
                        let mut hsv = edit.hsv.unwrap_or_else(|| {
                            egui::ecolor::Hsva::from_rgb(
                                [rgb.r(), rgb.g(), rgb.b()].map(|v| f32::from(v) / 255.0),
                            )
                        });
                        if color_sliders(ui, &mut hsv, palette) {
                            let [r, g, b, _] = hsv
                                .to_rgba_unmultiplied()
                                .map(|v| (v * 255.0).round() as u8);
                            edit.value = format!("#{r:02x}{g:02x}{b:02x}");
                            edit.hsv = Some(hsv);
                        }
                        if let Some(color) = settings
                            .as_deref()
                            .and_then(|settings| rw_addons::blocks::hex_color_input(ui, settings, rgb))
                        {
                            edit.value = format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b());
                            edit.hsv = None;
                        }
                        if ui.button("Pick color from stage").clicked() {
                            edit.eyedropper = true;
                            raw(rt, "stageEyedropper.start", json!([]));
                        }
                    } else if !menu || arg.kind == "field_numberdropdown" {
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut edit.value)
                                .desired_width(edit.anchor.width().max(if numeric {
                                    48.0
                                } else {
                                    56.0
                                }))
                                .font(FontId::proportional(12.0)),
                        );
                        if edit.fresh && !touch {
                            response.request_focus();
                            if let Some(mut edit_state) =
                                egui::TextEdit::load_state(ui.ctx(), response.id)
                            {
                                edit_state.cursor.set_char_range(Some(
                                    egui::text::CCursorRange::two(
                                        egui::text::CCursor::new(0),
                                        egui::text::CCursor::new(edit.value.chars().count()),
                                    ),
                                ));
                                egui::TextEdit::store_state(ui.ctx(), response.id, edit_state);
                            }
                        }
                        if numeric && response.has_focus() && let Some(settings) = settings.as_deref() {
                            settings.step_number(ui, &mut edit.value);
                        }
                        if arg.kind == "field_angle" {
                            let mut angle: f32 = edit.value.parse().unwrap_or(0.0);
                            let (rect, dial) =
                                ui.allocate_exact_size(vec2(104.0, 104.0), Sense::click_and_drag());
                            let center = rect.center();
                            ui.painter().circle_stroke(
                                center,
                                48.0,
                                Stroke::new(1.0, Color32::GRAY),
                            );
                            let display = angle.to_radians();
                            ui.painter().line_segment(
                                [center, center + vec2(display.sin(), -display.cos()) * 42.0],
                                Stroke::new(2.0, Color32::WHITE),
                            );
                            if let Some(at) = dial
                                .interact_pointer_pos()
                                .filter(|_| dial.dragged() || dial.clicked())
                            {
                                let delta = at - center;
                                angle = delta.x.atan2(-delta.y).to_degrees();
                                edit.value = angle.round().to_string();
                            }
                        }
                        if touch {
                            for keys in [
                                ["7", "8", "9"],
                                ["4", "5", "6"],
                                ["1", "2", "3"],
                                ["-", "0", "."],
                            ] {
                                ui.horizontal(|ui| {
                                    for key in keys {
                                        let enabled = match key {
                                            "." => arg
                                                .precision
                                                .is_none_or(|precision| precision < 1.0),
                                            "-" => arg.min.is_none_or(|min| min < 0.0),
                                            _ => true,
                                        };
                                        if ui
                                            .add_enabled(
                                                enabled,
                                                egui::Button::new(key).min_size(vec2(48.0, 40.0)),
                                            )
                                            .clicked()
                                        {
                                            if !edit.keypad_started {
                                                edit.value.clear();
                                                edit.keypad_started = true;
                                            }
                                            if key == "-" {
                                                if edit.value.starts_with('-') {
                                                    edit.value.remove(0);
                                                } else {
                                                    edit.value.insert(0, '-');
                                                }
                                            } else if key != "." || !edit.value.contains('.') {
                                                edit.value.push_str(key);
                                            }
                                        }
                                    }
                                });
                            }
                            ui.horizontal(|ui| {
                                if ui.button("⌫").clicked() {
                                    edit.value.pop();
                                }
                                commit |= ui.button("OK").clicked();
                            });
                        }
                    }
                })
            });
        let (escape, enter, clicked_out) = ui.input(|input| {
            (
                input.key_pressed(Key::Escape),
                input.key_pressed(Key::Enter),
                input.pointer.button_pressed(PointerButton::Primary)
                    && input.pointer.interact_pos().is_some_and(|p| {
                        !area.response.rect.contains(p) && !edit.anchor.contains(p)
                    }),
            )
        });
        if let Some(action) = action {
            self.dialog = Some(action);
            return;
        }
        if escape || close {
            return;
        }
        if selected.is_none() && (commit || enter || clicked_out) && (!menu || numeric) {
            let valid = if numeric {
                normalize_number(&edit.value, arg)
            } else if note {
                edit.value
                    .trim()
                    .parse::<i32>()
                    .ok()
                    .map(|value| value.clamp(0, 130).to_string())
            } else if color {
                definitions::parse_color(&edit.value).map(|_| edit.value.clone())
            } else {
                Some(edit.value.clone())
            };
            if let Some(value) = valid {
                selected = Some((value.clone(), value));
            }
        }
        if let Some((label, value)) = selected {
            self.commit_field(edit, label, value, rt);
        } else if !clicked_out && !enter && !commit {
            edit.fresh = false;
            self.field = Some(edit);
        }
    }

    fn commit_field(
        &mut self,
        edit: FieldEdit,
        label: String,
        value: String,
        rt: &mut dyn Runtime,
    ) {
        let name = edit.field.arg.name;
        let variable = edit.field.arg.kind == "field_variable";
        let field = Field {
            text: if variable { label } else { value.clone() },
            id: variable.then(|| value.clone()),
            variable_type: variable.then(|| {
                self.workspace
                    .variables
                    .get(&value)
                    .map(|var| var.kind.clone())
                    .unwrap_or_default()
            }),
        };
        if edit.from_flyout {
            self.flyout_fields.insert((edit.block, name), field);
            self.flyout_dirty = true;
            return;
        }
        let previous = self.workspace.clone();
        if let Some(block) = self.workspace.blocks.get_mut(&edit.block) {
            if block.opcode == "control_stop" && name == "STOP_OPTION" {
                let has_next = value.starts_with("other scripts");
                let mut mutation = Xml::new("mutation");
                mutation
                    .attrs
                    .insert("hasnext".into(), has_next.to_string());
                block.mutation = Some(mutation);
                if !has_next && let Some(next) = block.next.clone() {
                    let at =
                        self.layout.block(&next).map_or(Pos2::ZERO, |b| b.at) + vec2(48.0, 0.0);
                    self.workspace.detach(&next, at);
                }
            }
            self.workspace
                .blocks
                .get_mut(&edit.block)
                .expect("edited block exists")
                .fields
                .insert(name, field);
        }
        self.finish(previous, rt);
    }

    pub(super) fn show_dialog(
        &mut self,
        ui: &egui::Ui,
        state: &AppState,
        rt: &mut dyn Runtime,
        theme: &Theme,
    ) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut accepted = false;
        let mut cancel = false;
        let mut extension_id = None;
        let procedure_title = rw_i18n::t("gui.customProcedures.myblockModalTitle", "Make a Block");
        let title = match &dialog {
            Dialog::Variable { kind, id, .. } => match (kind.as_str(), id.is_some()) {
                ("broadcast_msg", false) => "New Message",
                ("broadcast_msg", true) => "Rename Message",
                ("list", false) => "New List",
                ("list", true) => "Rename List",
                (_, false) => "New Variable",
                (_, true) => "Rename Variable",
            },
            Dialog::DeleteVariable(_) => "Delete Variable",
            Dialog::Procedure(_) => procedure_title.as_str(),
            Dialog::Comment { .. } => "Edit Comment",
            Dialog::DeleteAll => "Delete Blocks",
            Dialog::Extensions => "Choose an Extension",
        };
        let popup_id = WidgetId::unique((&self.instance_key, "dialog"));
        let mut modal = egui::Modal::new(popup_id).backdrop_color(theme.ui_modal_overlay);
        if matches!(dialog, Dialog::Procedure(_)) {
            modal = modal.area(
                egui::Modal::default_area(popup_id).anchor(Align2::CENTER_TOP, vec2(0.0, 50.0)),
            );
        }
        let result = modal.show(
            ui.ctx(),
            |ui| {
                ui.set_width(
                    ui.ctx().content_rect().width().min(
                        if matches!(dialog, Dialog::Procedure(_)) {
                            700.0
                        } else {
                            360.0
                        },
                    ) - 24.0,
                );
                ui.heading(title);
                ui.add_space(8.0);
                match &mut dialog {
                    Dialog::Variable {
                        kind,
                        id,
                        value,
                        local,
                        cloud,
                        ..
                    } => {
                        ui.label(if kind == "broadcast_msg" {
                            "New message name:"
                        } else if kind == "list" {
                            "List name:"
                        } else {
                            "Variable name:"
                        });
                        let response = ui.add(
                            egui::TextEdit::singleline(value)
                                .id(WidgetId::unique((&self.instance_key, "variable-name")))
                                .desired_width(f32::INFINITY),
                        );
                        if !ui.memory(|m| m.focused().is_some_and(|focused| focused == response.id))
                            && !ui.input(|i| i.pointer.any_pressed())
                        {
                            response.request_focus();
                        }
                        if id.is_none() && kind != "broadcast_msg" {
                            if state.editing().is_some_and(|target| target.is_stage) {
                                ui.label(if kind == "list" {
                                    "This list will be available to all sprites."
                                } else {
                                    "This variable will be available to all sprites."
                                });
                            } else {
                                ui.radio_value(local, false, "For all sprites");
                                ui.add_enabled_ui(!*cloud, |ui| {
                                    ui.radio_value(local, true, "For this sprite only");
                                });
                            }
                            if kind.is_empty()
                                && ui
                                    .checkbox(cloud, "Cloud variable (stored on server)")
                                    .changed()
                                && *cloud
                            {
                                *local = false;
                            }
                        }
                        accepted |=
                            response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    }
                    Dialog::DeleteVariable(id) => {
                        let name = self.workspace.variables.get(id).map_or("", |var| &var.name);
                        ui.label(format!("Delete {name}?"));
                    }
                    Dialog::Procedure(procedure) => {
                        let settings = self.addon_settings.clone();
                        let reorder = settings.as_deref().filter(|settings| settings.enabled("reorder-custom-inputs"));
                        let (preview, _) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 200.0), Sense::hover());
                        ui.painter().rect_filled(preview, 0.0, theme.ui_primary);
                        ui.scope_builder(
                            egui::UiBuilder::new().max_rect(preview.shrink(16.0)),
                            |ui| {
                                ui.centered_and_justified(|ui| {
                                    Frame::new()
                                        .fill(Color32::from_rgb(255, 102, 128))
                                        .inner_margin(8)
                                        .corner_radius(4)
                                        .show(ui, |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                let mut remove = None;
                                                let mut move_part = None;
                                                let count = procedure.parts.len();
                                                for (index, part) in
                                                    procedure.parts.iter_mut().enumerate()
                                                {
                                                    let name = match part {
                                                        Part::Label(name)
                                                        | Part::Input { name, .. } => name,
                                                    };
                                                    let width =
                                                        layout::text_width(ui.ctx(), name, 16.0)
                                                            .clamp(64.0, 180.0);
                                                    let response = ui.add(
                                                        egui::TextEdit::singleline(name)
                                                            .desired_width(width),
                                                    );
                                                    if response.has_focus() {
                                                        procedure.active_part = Some(index);
                                                    }
                                                    if reorder.is_some() && procedure.active_part == Some(index) {
                                                        if index > 0 && ui.small_button("←").clicked() {
                                                            move_part = Some((index, index - 1));
                                                        }
                                                        if index + 1 < count && ui.small_button("→").clicked() {
                                                            move_part = Some((index, index + 1));
                                                        }
                                                    }
                                                    if index > 0 && ui.small_button("×").clicked()
                                                    {
                                                        remove = Some(index);
                                                    }
                                                }
                                                if let Some(index) = remove {
                                                    procedure.parts.remove(index);
                                                    procedure.active_part = None;
                                                } else if let Some(settings) = reorder
                                                    && let Some((from, to)) = move_part
                                                    && settings.update_procedure_order(&mut procedure.parts, from, to)
                                                {
                                                    procedure.active_part = Some(to);
                                                }
                                            });
                                        });
                                });
                            },
                        );
                        let (card_strip, _) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 116.0), Sense::hover());
                        let width = ((card_strip.width() - 32.0) / 3.0).max(1.0);
                        for (i, (heading, subtitle, icon)) in [
                            (
                                "Add an input",
                                "number or text",
                                rw_theme::gui_asset!(
                                    "components/custom-procedures/icon--text-input.svg"
                                ),
                            ),
                            (
                                "Add an input",
                                "boolean",
                                rw_theme::gui_asset!(
                                    "components/custom-procedures/icon--boolean-input.svg"
                                ),
                            ),
                            (
                                "Add a label",
                                "",
                                rw_theme::gui_asset!(
                                    "components/custom-procedures/icon--label.svg"
                                ),
                            ),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            let rect = Rect::from_min_size(
                                card_strip.min + vec2(i as f32 * (width + 16.0), 0.0),
                                vec2(width, 116.0),
                            );
                            let response = ui.interact(
                                rect,
                                WidgetId::unique((&self.instance_key, "procedure-card", i)),
                                Sense::click(),
                            );
                            let border = if response.hovered() {
                                theme.looks_secondary
                            } else {
                                theme.ui_black_transparent
                            };
                            ui.painter().rect(
                                rect,
                                8.0,
                                theme.ui_white,
                                Stroke::new(2.0, border),
                                StrokeKind::Inside,
                            );
                            image(
                                ui.painter(),
                                icon,
                                Rect::from_center_size(
                                    rect.center_top() + vec2(0.0, 40.0),
                                    vec2(84.0, 48.0),
                                ),
                            );
                            ui.painter().text(
                                rect.center_top() + vec2(0.0, 79.0),
                                Align2::CENTER_CENTER,
                                heading,
                                FontId::proportional(16.0),
                                theme.text_primary,
                            );
                            if !subtitle.is_empty() {
                                ui.painter().text(
                                    rect.center_top() + vec2(0.0, 99.0),
                                    Align2::CENTER_CENTER,
                                    subtitle,
                                    FontId::proportional(14.0),
                                    theme.text_primary,
                                );
                            }
                            if response.clicked() {
                                let index = reorder
                                    .filter(|settings| settings.bool_setting("reorder-custom-inputs", "InsertInputsAfter"))
                                    .and(procedure.active_part)
                                    .map_or(procedure.parts.len(), |index| index + 1);
                                procedure.parts.insert(index, match i {
                                    0 | 1 => Part::Input {
                                        kind: if i == 0 { 's' } else { 'b' },
                                        name: if i == 0 { "number or text" } else { "boolean" }
                                            .into(),
                                        id: self.new_id(),
                                    },
                                    _ => Part::Label("label text".into()),
                                });
                                procedure.active_part = Some(index);
                            }
                        }
                        ui.add_space(16.0);
                        ui.checkbox(&mut procedure.warp, "Run without screen refresh");
                    }
                    Dialog::Comment { value, .. } => {
                        ui.add(
                            egui::TextEdit::multiline(value)
                                .desired_rows(4)
                                .desired_width(f32::INFINITY),
                        );
                    }
                    Dialog::DeleteAll => {
                        ui.label(format!("Delete all {} blocks?", self.block_count()));
                    }
                    Dialog::Extensions => {
                        for (label, id) in [
                            ("Music", "music"),
                            ("Pen", "pen"),
                            ("Video Sensing", "videoSensing"),
                            ("Text to Speech", "text2speech"),
                            ("Translate", "translate"),
                            ("Makey Makey", "makeymakey"),
                            ("micro:bit", "microbit"),
                            ("LEGO MINDSTORMS EV3", "ev3"),
                            ("BOOST", "boost"),
                            ("WeDo 2.0", "wedo2"),
                            ("Go Direct Force & Acceleration", "gdxfor"),
                            ("TurboWarp", "tw"),
                        ] {
                            if ui.button(label).clicked() {
                                extension_id = Some(id);
                            }
                        }
                    }
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    cancel = ui.button("Cancel").clicked();
                    if !matches!(dialog, Dialog::Extensions) {
                        accepted |= ui.button("OK").clicked();
                    }
                });
            },
        );
        if let Some(id) = extension_id {
            raw(rt, "loadExtensionURL", json!([id]));
            return;
        }
        if result.should_close() || cancel {
            return;
        }
        if accepted {
            if !self.submit_dialog(&dialog, state, rt) {
                self.dialog = Some(dialog);
            }
        } else {
            self.dialog = Some(dialog);
        }
    }

    fn submit_dialog(&mut self, dialog: &Dialog, state: &AppState, rt: &mut dyn Runtime) -> bool {
        let before = self.workspace.clone();
        match dialog {
            Dialog::Variable {
                kind,
                id,
                value,
                local,
                cloud,
                target_block,
            } => {
                let name = value.trim();
                if kind == "broadcast_msg" && !name.is_empty()
                    && let Some(id) = id.as_deref()
                    && let Some(token) = self.addon_settings.as_deref().and_then(|settings| settings.rename_broadcast_in_vm(id, name))
                {
                    let limit = (80_000 / self.workspace.blocks.len().max(1)).clamp(4, 64);
                    self.history.push_undo(UndoEntry::Broadcast(token), limit);
                    return true;
                }
                if name.is_empty()
                    || self.workspace.variables.iter().any(|(other, var)| {
                        Some(other) != id.as_ref()
                            && var.kind == *kind
                            && var.name.eq_ignore_ascii_case(name)
                    })
                {
                    return false;
                }
                let name = if *cloud && !name.starts_with('☁') {
                    format!("☁ {name}")
                } else {
                    name.to_owned()
                };
                let var_id = if let Some(id) = id {
                    if let Some(var) = self.workspace.variables.get_mut(id) {
                        var.name.clone_from(&name);
                    }
                    for field in self
                        .workspace
                        .blocks
                        .values_mut()
                        .flat_map(|block| block.fields.values_mut())
                    {
                        if field.id.as_ref() == Some(id) {
                            field.text.clone_from(&name);
                        }
                    }
                    id.clone()
                } else {
                    let id = self.new_id();
                    self.workspace.variables.insert(
                        id.clone(),
                        Variable {
                            name: name.clone(),
                            kind: kind.clone(),
                            local: *local && !state.editing().is_some_and(|t| t.is_stage),
                            cloud: *cloud,
                        },
                    );
                    id
                };
                if let Some((block, field)) = target_block
                    && let Some(block) = self.workspace.blocks.get_mut(block)
                {
                    block.fields.insert(
                        field.clone(),
                        Field {
                            text: name,
                            id: Some(var_id),
                            variable_type: Some(kind.clone()),
                        },
                    );
                }
            }
            Dialog::DeleteVariable(id) => {
                let affected: Vec<_> = before
                    .blocks
                    .iter()
                    .filter(|(_, block)| {
                        block
                            .fields
                            .values()
                            .any(|field| field.id.as_ref() == Some(id))
                    })
                    .map(|(id, _)| id.clone())
                    .collect();
                for block in affected {
                    if self.workspace.blocks.get(&block).is_some_and(|b| !b.shadow) {
                        let at = self.layout.block(&block).map_or(Pos2::ZERO, |b| b.at);
                        let parent = self.workspace.parents().get(block.as_str()).cloned();
                        if let Some(next) = self.workspace.blocks[&block].next.clone() {
                            self.workspace.detach(&next, at);
                            if let Some(parent) = parent {
                                self.workspace.connect(&next, &parent, true, at);
                            }
                        }
                        self.workspace.remove_tree(&block);
                    }
                }
                self.workspace.variables.remove(id);
            }
            Dialog::Procedure(procedure) => {
                let mutation = procedure.mutation();
                let code = mutation.attr("proccode").unwrap_or_default();
                if !procedure
                    .parts
                    .iter()
                    .any(|part| matches!(part, Part::Label(text) if !text.trim().is_empty()))
                    || self
                        .workspace
                        .blocks
                        .values()
                        .filter(|b| b.opcode == "procedures_prototype")
                        .any(|b| {
                            let old = b.mutation.as_ref().and_then(|m| m.attr("proccode"));
                            old == Some(code) && old != procedure.editing.as_deref()
                        })
                {
                    return false;
                }
                self.save_procedure(procedure, mutation);
            }
            Dialog::Comment { id, value } => {
                if let Some(comment) = self.workspace.comments.get_mut(id) {
                    comment.text.clone_from(value);
                }
            }
            Dialog::DeleteAll => {
                self.workspace.roots.clear();
                self.workspace.blocks.clear();
                self.workspace
                    .comments
                    .retain(|_, comment| comment.block.is_none());
            }
            Dialog::Extensions => {}
        }
        self.finish(before, rt);
        true
    }

    fn save_procedure(&mut self, procedure: &Procedure, mutation: Xml) {
        let inputs: Vec<_> = procedure
            .parts
            .iter()
            .filter_map(|part| match part {
                Part::Input { kind, name, id } => Some((*kind, name.clone(), id.clone())),
                _ => None,
            })
            .collect();
        let mut prototypes = Vec::new();
        if let Some(old) = procedure.editing.as_deref() {
            prototypes.extend(
                self.workspace
                    .blocks
                    .iter()
                    .filter(|(_, block)| {
                        matches!(
                            block.opcode.as_str(),
                            "procedures_prototype" | "procedures_call"
                        ) && block.mutation.as_ref().and_then(|m| m.attr("proccode")) == Some(old)
                    })
                    .map(|(id, _)| id.clone()),
            );
        } else {
            let def_id = self.new_id();
            let proto_id = self.new_id();
            let at = self.layout.bounds.map_or(pos2(24.0, 24.0), |rect| {
                pos2(rect.left(), rect.bottom() + 48.0)
            });
            self.workspace.roots.push(def_id.clone());
            self.workspace.blocks.insert(
                def_id,
                Block {
                    opcode: "procedures_definition".into(),
                    at,
                    inputs: BTreeMap::from([(
                        "custom_block".into(),
                        Input {
                            statement: true,
                            shadow: Some(proto_id.clone()),
                            ..Input::default()
                        },
                    )]),
                    ..Block::default()
                },
            );
            self.workspace.blocks.insert(
                proto_id.clone(),
                Block {
                    opcode: "procedures_prototype".into(),
                    shadow: true,
                    ..Block::default()
                },
            );
            prototypes.push(proto_id);
        }
        for id in prototypes {
            let mut next = mutation.clone();
            let prototype = self.workspace.blocks[&id].opcode == "procedures_prototype";
            if !prototype {
                next.attrs.remove("argumentnames");
                next.attrs.remove("argumentdefaults");
            }
            let old_inputs: Vec<_> = self.workspace.blocks[&id]
                .inputs
                .iter()
                .filter(|(name, _)| !inputs.iter().any(|(_, _, arg_id)| arg_id == *name))
                .map(|(name, input)| (name.clone(), input.clone()))
                .collect();
            for (name, input) in old_inputs {
                if let Some(active) = input.active {
                    let at = self.layout.block(&id).map_or(Pos2::ZERO, |b| b.at) + vec2(48.0, 48.0);
                    self.workspace.detach(&active, at);
                }
                if let Some(shadow) = input.shadow {
                    self.workspace.blocks.remove(&shadow);
                }
                self.workspace
                    .blocks
                    .get_mut(&id)
                    .expect("procedure exists")
                    .inputs
                    .remove(&name);
            }
            for (kind, name, arg) in &inputs {
                let existing = self.workspace.blocks[&id]
                    .inputs
                    .get(arg)
                    .and_then(|i| i.shadow.clone());
                if let Some(existing) = existing {
                    if prototype
                        && let Some(field) = self
                            .workspace
                            .blocks
                            .get_mut(&existing)
                            .and_then(|b| b.fields.get_mut("VALUE"))
                    {
                        field.text.clone_from(name);
                    }
                } else if prototype || *kind != 'b' {
                    let sid = self.new_id();
                    let (opcode, field, text) = if prototype {
                        (
                            if *kind == 'b' {
                                "argument_reporter_boolean"
                            } else {
                                "argument_reporter_string_number"
                            },
                            "VALUE",
                            name.as_str(),
                        )
                    } else if *kind == 'n' {
                        ("math_number", "NUM", "1")
                    } else {
                        ("text", "TEXT", "")
                    };
                    self.workspace.blocks.insert(
                        sid.clone(),
                        Block {
                            opcode: opcode.into(),
                            shadow: true,
                            fields: BTreeMap::from([(
                                field.into(),
                                Field {
                                    text: text.to_owned(),
                                    ..Field::default()
                                },
                            )]),
                            ..Block::default()
                        },
                    );
                    self.workspace
                        .blocks
                        .get_mut(&id)
                        .expect("procedure exists")
                        .inputs
                        .entry(arg.clone())
                        .or_default()
                        .shadow = Some(sid);
                }
            }
            self.workspace
                .blocks
                .get_mut(&id)
                .expect("procedure exists")
                .mutation = Some(next);
        }
    }
}

fn color_sliders(ui: &mut egui::Ui, hsv: &mut egui::ecolor::Hsva, palette: Palette) -> bool {
    let original = *hsv;
    for (index, label) in ["Color", "Saturation", "Brightness"]
        .into_iter()
        .enumerate()
    {
        let current = [hsv.h, hsv.s, hsv.v][index];
        let text = palette.get("valueReportForeground");
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(format!("{label}    {}", (current * 100.0).floor()))
                .size(10.4)
                .color(text),
        );
        let (rect, response) = ui.allocate_exact_size(vec2(166.0, 26.0), Sense::click_and_drag());
        let track = Rect::from_center_size(rect.center(), vec2(150.0, 22.0));
        let from_rect = ui.painter().with_clip_rect(ui.clip_rect().intersect(track));
        let mut mesh = egui::Mesh::default();
        let segments = 18;
        for i in 0..=segments {
            let fraction = i as f32 / segments as f32;
            let mut sample = *hsv;
            match index {
                0 => sample.h = fraction,
                1 => sample.s = fraction,
                _ => sample.v = fraction,
            }
            let [r, g, b, _] = sample
                .to_rgba_unmultiplied()
                .map(|v| (v * 255.0).round() as u8);
            let color = Color32::from_rgb(r, g, b);
            let x = egui::lerp(track.x_range(), fraction);
            mesh.colored_vertex(pos2(x, track.top()), color);
            mesh.colored_vertex(pos2(x, track.bottom()), color);
            if i > 0 {
                let v = i * 2;
                mesh.add_triangle(v - 2, v, v + 1);
                mesh.add_triangle(v - 2, v + 1, v - 1);
            }
        }
        from_rect.add(egui::Shape::mesh(mesh));
        let thumb = pos2(egui::lerp(track.x_range(), current), track.center().y);
        ui.painter()
            .circle_filled(thumb, 17.0, Color32::from_black_alpha(38));
        ui.painter().circle_filled(thumb, 13.0, Color32::WHITE);
        if let Some(pointer) = response
            .interact_pointer_pos()
            .filter(|_| response.dragged() || response.clicked())
        {
            let value = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
            match index {
                0 => hsv.h = value,
                1 => hsv.s = value,
                _ => hsv.v = value,
            }
        }
        ui.add_space(12.0);
    }
    *hsv != original
}

fn normalize_number(value: &str, arg: &definitions::Arg) -> Option<String> {
    let mut number = value.trim().parse::<f64>().ok().filter(|n| n.is_finite())?;
    if arg.kind == "field_angle" {
        number = (number + 180.0).rem_euclid(360.0) - 180.0;
    }
    if let Some(min) = arg.min {
        number = number.max(min);
    }
    if let Some(max) = arg.max {
        number = number.min(max);
    }
    if let Some(precision) = arg.precision.filter(|p| *p > 0.0) {
        number = (number / precision).round() * precision;
    }
    Some(if number == 0.0 {
        "0".to_owned()
    } else {
        number.to_string()
    })
}

fn image(painter: &Painter, asset: egui::ImageSource<'static>, rect: Rect) {
    if let Ok(egui::load::TexturePoll::Ready { texture }) =
        egui::Image::new(asset).load_for_size(painter.ctx(), rect.size())
    {
        painter.image(
            texture.id,
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

fn theme_frame(palette: Palette) -> Frame {
    Frame::new()
        .inner_margin(Margin::same(4))
        .corner_radius(4)
        .fill(palette.get("contextMenuBackground"))
        .stroke(Stroke::new(1.0, palette.get("contextMenuBorder")))
}

fn grid(painter: &Painter, rect: Rect, view: View, color: Color32, grid_size: f32) {
    let spacing = grid_size * view.zoom;
    let extent = 2.0 * view.zoom;
    let offset = (grid_size * 0.5 + 0.5) * view.zoom;
    let mut x = rect.left() + (view.origin.x - rect.left() + offset).rem_euclid(spacing);
    let start_y = rect.top() + (view.origin.y - rect.top() + offset).rem_euclid(spacing);
    while x < rect.right() {
        let mut y = start_y;
        while y < rect.bottom() {
            painter.line_segment(
                [pos2(x - extent / 2.0, y), pos2(x + extent / 2.0, y)],
                Stroke::new(view.zoom, color),
            );
            painter.line_segment(
                [pos2(x, y - extent / 2.0), pos2(x, y + extent / 2.0)],
                Stroke::new(view.zoom, color),
            );
            y += spacing;
        }
        x += spacing;
    }
}
