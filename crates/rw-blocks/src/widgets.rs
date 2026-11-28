mod procedure_dialog;

use super::*;
use egui::{Align2, FontId, Frame, Margin, Response, Stroke, StrokeKind};
use model::{Block, Comment, Field, Input, Variable, Xml};
use rw_theme::text::{Font, TextStyle, Weight};

pub(super) enum Dialog {
    Variable {
        request: Option<u64>,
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
    pub(super) editing: Option<String>,
    return_kind: Option<String>,
    focus_part: Option<usize>,
    /// Persists the focused/selected part across mousedown -> mouseup on `<`/`>` arrows and Add cards.
    selected_part: Option<usize>,
    pan: Vec2,
}

impl Default for Procedure {
    fn default() -> Self {
        Self {
            parts: vec![Part::Label("block name".into())],
            warp: false,
            editing: None,
            return_kind: None,
            focus_part: Some(0),
            selected_part: Some(0),
            pan: Vec2::ZERO,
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
        let focus_part = parts.len().checked_sub(1);
        Self {
            parts,
            focus_part,
            selected_part: focus_part,
            pan: Vec2::ZERO,
            warp: mutation.attr("warp") == Some("true"),
            editing: Some(code.to_owned()),
            return_kind: mutation.attr("return").map(str::to_owned),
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
    JumpToDefinition(Id),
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
        state: &mut AppState,
        _rt: &mut dyn Runtime,
        theme: &Theme,
        palette: Palette,
    ) {
        let painter = ui.painter();
        painter.rect_filled(workspace, 0.0, palette.get("workspace"));
        let view = self.view(workspace);
        let wp = painter.with_clip_rect(painter.clip_rect().intersect(workspace));
        let grid_size = self
            .addon_settings
            .as_deref()
            .and_then(rw_addons::SettingsStore::script_grid)
            .unwrap_or(40.0);
        let workspace_grid = (self.options.show_grid && workspace.is_positive()).then_some(
            render::GridSpec {
                color: palette.get("gridColor"),
                size: grid_size,
                view,
            },
        );
        let preview = self.drag.as_ref().and_then(|drag| drag.preview.as_ref());
        let skip_script = preview.and_then(|p| p.hidden_script);
        render::draw(
            painter,
            &self.layout,
            workspace,
            view,
            self.format,
            WidgetId::unique((&self.instance_key, "workspace")),
            workspace_grid,
            skip_script,
        );
        if let Some(preview) = preview {
            render::draw(
                painter,
                &preview.overlay,
                workspace,
                view,
                self.format,
                WidgetId::unique((&self.instance_key, "preview")),
                None,
                None,
            );
        }
        let now = ui.input(|i| i.time);
        if let Some(pending_id) = self.flash_pending.take() {
            self.flash = Some((pending_id, now));
        }
        for id in &self.highlights {
            let b = preview
                .and_then(|p| p.overlay.block(id))
                .or_else(|| self.layout.block(id));
            if let Some(b) = b {
                let outline = b
                    .measure
                    .outline
                    .points()
                    .into_iter()
                    .map(|p| view.point(b.at + p.to_vec2()))
                    .collect();
                wp.add(egui::Shape::closed_line(
                    outline,
                    Stroke::new(4.0 * view.zoom, palette.get("stackGlow")),
                ));
            }
        }
        if let Some(color) = self
            .addon_settings
            .as_deref()
            .filter(|settings| settings.enabled("editor-stepping"))
            .and_then(|settings| settings.color_setting("editor-stepping", "highlight-color"))
        {
            let halo = color.gamma_multiply(0.45);
            for id in &self.executing_blocks {
                if let Some(block) = self.layout.block(id) {
                    let pts: Vec<Pos2> = block
                        .measure
                        .outline
                        .points()
                        .into_iter()
                        .map(|point| view.point(block.at + point.to_vec2()))
                        .collect();
                    wp.add(egui::Shape::closed_line(
                        pts.clone(),
                        Stroke::new(8.0 * view.zoom, halo),
                    ));
                    wp.add(egui::Shape::closed_line(
                        pts,
                        Stroke::new(3.5 * view.zoom, color),
                    ));
                }
            }
        }
        if let Some((flash_id, started)) = self.flash.clone() {
            let elapsed = now - started;
            if elapsed < 0.9 {
                let pulse = (((elapsed * std::f64::consts::TAU * 2.0).sin() * 0.5 + 0.5) as f32)
                    .max(0.25)
                    * (1.0 - (elapsed / 0.9) as f32);
                if let Some(block) = self.layout.block(&flash_id) {
                    let pts: Vec<Pos2> = block
                        .measure
                        .outline
                        .points()
                        .into_iter()
                        .map(|point| view.point(block.at + point.to_vec2()))
                        .collect();
                    let flash_color = Color32::from_rgb(0xFF, 0xCC, 0x00).gamma_multiply(pulse);
                    wp.add(egui::Shape::closed_line(
                        pts.clone(),
                        Stroke::new(10.0 * view.zoom, flash_color.gamma_multiply(0.45)),
                    ));
                    wp.add(egui::Shape::closed_line(
                        pts,
                        Stroke::new(4.0 * view.zoom, flash_color),
                    ));
                }
                ui.ctx().request_repaint();
            } else {
                self.flash = None;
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
            let flyout_bg = blend_srgb(palette.get("flyout"), 0.8, palette.get("workspace"));
            fp.rect_filled(flyout, 0.0, flyout_bg);
            let flyout_grid = self.options.show_grid.then(|| render::GridSpec {
                color: blend_srgb(palette.get("flyout"), 0.8, palette.get("gridColor")),
                size: grid_size,
                view,
            });
            let view = self.flyout_view(flyout);
            render::draw(
                painter,
                &self.flyout.layout,
                flyout,
                view,
                self.format,
                WidgetId::unique((&self.instance_key, "flyout")),
                flyout_grid,
                None,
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
                        StrokeKind::Middle,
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
        self.draw_categories(ui, category_rect, state, palette, theme);
        if self.options.show_flyout {
            let stroke = Stroke::new(1.0, theme.ui_black_transparent);
            painter.rect_filled(
                Rect::from_min_max(
                    flyout.left_top(),
                    pos2(flyout.left() + 1.0, flyout.bottom()),
                ),
                0.0,
                palette.get("toolbox"),
            );
            painter.vline(flyout.left() + 0.5, flyout.y_range(), stroke);
            painter.vline(flyout.right() + 0.5, flyout.y_range(), stroke);
            self.draw_flyout_lock(ui, flyout, theme);
        }
        for bar in self.scrollbars(workspace, flyout) {
            let hover = ui
                .ctx()
                .pointer_hover_pos()
                .is_some_and(|p| bar.track.contains(p));
            let color = palette.get(if hover { "scrollbarHover" } else { "scrollbar" });
            painter.rect_filled(bar.handle, 3.0, color);
        }
        if self.options.show_zoom_controls && workspace.width() >= 72.0 {
            let icons = if theme.mode == rw_theme::Mode::Dark {
                [
                    "zoom-in-dark.svg",
                    "zoom-out-dark.svg",
                    "zoom-reset-dark.svg",
                ]
            } else {
                ["zoom-in.svg", "zoom-out.svg", "zoom-reset.svg"]
            };
            for (rect, image) in input::zoom_buttons(workspace).into_iter().zip(icons) {
                render::paint_media(&wp, image, rect);
            }
        }
        if let Some(drag) = &self.drag {
            if drag.preview.is_none()
                && let Some(connect::Dock::At(socket, _)) =
                    drag.snap.as_ref().map(|snap| &snap.dock)
            {
                let outline = if let Some(block) =
                    connect::occupant(&self.workspace, socket).and_then(|id| self.layout.block(id))
                {
                    Some((block.measure.outline.points(), block.at))
                } else {
                    self.layout.block(socket.parent()).and_then(|block| {
                        let port = block
                            .measure
                            .ports
                            .iter()
                            .find(|port| port.socket == *socket)?;
                        let (shape, offset) =
                            block.measure.empty.iter().find(|(shape, offset)| {
                                pos2(offset.x, offset.y + shape.size.y / 2.0).distance(port.at)
                                    < 0.01
                            })?;
                        Some((shape.points(), block.at + *offset))
                    })
                };
                if let Some((points, at)) = outline {
                    let points = points
                        .into_iter()
                        .map(|point| view.point(at + point.to_vec2()))
                        .collect();
                    wp.add(egui::Shape::closed_line(
                        points,
                        Stroke::new(4.0 * view.zoom, palette.get("replacementGlow")),
                    ));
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
                        .outline
                        .points()
                        .into_iter()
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
                    None,
                    None,
                );
            }
        }
    }

    fn draw_categories(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        state: &mut AppState,
        palette: Palette,
        theme: &Theme,
    ) {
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
            let colors = self
                .addon_settings
                .as_deref()
                .and_then(|settings| settings.block_colors(&category.id, None));
            inner.rect(
                Rect::from_center_size(center, Vec2::splat(20.0)),
                10.0,
                colors.map_or(category.color[0], |custom| custom.icon_background),
                Stroke::new(
                    1.0,
                    colors.map_or(category.color[1], |custom| custom.icon_border),
                ),
                StrokeKind::Inside,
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
                state.modals.open_library(rw_core::LibraryKind::Extension);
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
        palette: Palette,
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
            if let Some(id) = &mut self.context_block {
                let parents = self.workspace.parents();
                let mut visited = BTreeSet::new();
                while let Some(block) = self.workspace.blocks.get(id.as_str())
                    && (block.shadow || block.opcode == "procedures_prototype")
                    && visited.insert(id.clone())
                    && let Some(parent) = parents.get(id.as_str())
                {
                    *id = parent.parent().clone();
                }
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
            let model_block = self.workspace.blocks.get(id)?;
            Some(BlockView {
                id,
                opcode: &model_block.opcode,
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
        let mut entries = Vec::new();
        let mut entry = |enabled, label: &str, action| {
            entries.push((enabled, label.to_owned(), action));
        };
        if let Some(id) = &self.context_block
            && let Some(block) = self.workspace.blocks.get(id)
        {
            if block.attrs.get("deletable").is_none_or(|v| v != "false") {
                let attached = self
                    .workspace
                    .comments
                    .values()
                    .any(|c| c.block.as_ref() == Some(id));
                if block.opcode != "procedures_prototype" {
                    entry(true, "Duplicate", MenuAction::Duplicate(id.clone()));
                }
                entry(
                    true,
                    if attached {
                        "Remove Comment"
                    } else {
                        "Add Comment"
                    },
                    MenuAction::ToggleComment(id.clone()),
                );
                entry(
                    self.can_delete_stack(&self.workspace, id, false),
                    "Delete Block",
                    MenuAction::Delete(id.clone()),
                );
            }
            if matches!(block.opcode.as_str(), "data_variable" | "data_listcontents")
                && let Some(var) = block.fields.values().find_map(|f| f.id.clone())
            {
                let list = block.opcode == "data_listcontents";
                entry(
                    true,
                    if list {
                        "Rename list"
                    } else {
                        "Rename variable"
                    },
                    MenuAction::Rename(var.clone()),
                );
                entry(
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
                entry(true, "Edit", MenuAction::EditProcedure(id.clone()));
            }
            if block.opcode == "procedures_call"
                && settings
                    .as_deref()
                    .is_some_and(|s| s.enabled("jump-to-def"))
            {
                entry(true, "Jump to definition", MenuAction::JumpToDefinition(id.clone()));
            }
        } else {
            entry(!self.history.undo.is_empty(), "Undo", MenuAction::Undo);
            entry(!self.history.redo.is_empty(), "Redo", MenuAction::Redo);
            entry(
                self.workspace.roots.len() > 1,
                "Clean up Blocks",
                MenuAction::Cleanup,
            );
            entry(true, "Add Comment", MenuAction::Comment);
            let count = self.block_count();
            let label = if count == 1 {
                "Delete Block".into()
            } else {
                format!("Delete {count} Blocks")
            };
            entry(count > 0, &label, MenuAction::DeleteAll);
        }
        if let Some(settings) = settings.as_deref() {
            if let Some(block) = block.filter(|block| !block.shadow) {
                let procedure = block
                    .mutation
                    .as_ref()
                    .and_then(|mutation| mutation.attr("proccode"));
                for rule in settings.block_switches(&block.opcode, procedure) {
                    let label = rule.msg.clone().unwrap_or_else(|| {
                        rule.opcode
                            .as_deref()
                            .and_then(|opcode| definitions::definition(&self.definitions, opcode))
                            .and_then(|definition| definition.rows.first())
                            .map(|(label, _, _)| label.clone())
                            .unwrap_or_else(|| block.opcode.replace('_', " "))
                    });
                    entry(true, &label, MenuAction::Switch(rule));
                }
            }
            for action in settings.block_menu(menu) {
                if !matches!(
                    action,
                    BlockAction::CopyReporter
                        | BlockAction::SaveImage
                        | BlockAction::RenameMessage
                ) {
                    entry(true, action.label(), MenuAction::BlockAddon(action));
                }
            }
        }
        for item in items {
            entry(item.enabled, &item.label, MenuAction::Addon(item.id));
        }
        let text_style = TextStyle::gui(13.0);
        let width = entries
            .iter()
            .map(|(_, label, _)| rw_theme::text::measure(ui.ctx(), label, text_style).x)
            .fold(0.0_f32, f32::max)
            + 28.0
            + 91.0;
        let (menu_fill, menu_border) = menu_colors.map_or_else(
            || {
                (
                    palette.get("contextMenuBackground"),
                    palette.get("contextMenuBorder"),
                )
            },
            |[fill, _, border]| (fill, border),
        );
        let frame = Frame::NONE
            .inner_margin(Margin::symmetric(0, 4))
            .fill(menu_fill)
            .corner_radius(4)
            .stroke(Stroke::new(1.0, menu_border));
        popup.frame(frame).width(width).show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for (enabled, label, action) in entries {
                let (rect, response) = ui.allocate_exact_size(
                    vec2(width, 23.0),
                    if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                if enabled && (response.hovered() || response.has_focus()) {
                    ui.painter()
                        .rect_filled(rect, 0.0, palette.get("contextMenuActiveBackground"));
                }
                let text_color = if menu_colors.is_some() {
                    if enabled {
                        Color32::WHITE
                    } else {
                        Color32::from_white_alpha(150)
                    }
                } else {
                    palette.get(if enabled {
                        "contextMenuForeground"
                    } else {
                        "contextMenuDisabledForeground"
                    })
                };
                render::paint_text(
                    ui.painter(),
                    rect.left_center() + vec2(28.0, 0.0),
                    Align2::LEFT_CENTER,
                    &label,
                    text_style,
                    text_color,
                );
                if response.clicked() {
                    chosen = Some(action);
                    ui.close();
                }
            }
        });
        match chosen {
            Some(MenuAction::Duplicate(id)) => {
                if let Some(block) = self.layout.block(&id) {
                    self.paste_blocks(&self.workspace.clone(), &id, block.at, rt);
                }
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
            Some(MenuAction::JumpToDefinition(id)) => {
                self.jump_to_definition_of(&id);
            }
            Some(MenuAction::BlockAddon(action)) => {
                match action {
                    BlockAction::Paste => self.paste_clipboard_at(self.context_at, rt),
                    BlockAction::CleanUpPlus => self.cleanup_plus(None, rt),
                    BlockAction::MakeSpace => {
                        self.cleanup_plus(self.context_block.clone().as_deref(), rt)
                    }
                    BlockAction::CopyAll | BlockAction::CopyBlock | BlockAction::CutBlock => {
                        if let Some(id) = self.context_block.clone() {
                            let at = self
                                .layout
                                .block(&id)
                                .map_or(self.context_at, |block| block.at);
                            self.clipboard = Some((
                                self.workspace.clone(),
                                id.clone(),
                                at,
                                action == BlockAction::CopyAll,
                            ));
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
                request: None,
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
        workspace: Rect,
        flyout: Rect,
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
                    self.commit_field(ui.ctx(), state, palette, edit, color.clone(), color, rt);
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
                let rect =
                    Rect::from_center_size(sample.point + vec2(56.0, -56.0), vec2(80.0, 80.0));
                painter.image(
                    texture.id(),
                    rect,
                    Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                painter.rect_stroke(
                    rect,
                    0.0,
                    Stroke::new(2.0, Color32::BLACK),
                    StrokeKind::Outside,
                );
                painter.rect_stroke(
                    Rect::from_center_size(rect.center(), vec2(6.0, 6.0)),
                    0.0,
                    Stroke::new(1.0, Color32::BLACK),
                    StrokeKind::Outside,
                );
                ui.ctx().data_mut(|data| {
                    data.insert_temp(egui::Id::unique("stage-eyedropper-texture"), texture)
                });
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
        if menu && edit.cached_options.is_none() {
            let mut opts = toolbox::menu_options(&self.workspace, state, block, arg);
            if let Some(settings) = settings.as_deref() {
                settings.add_extra_keys(&block.opcode, &mut opts);
            }
            edit.cached_options = Some(opts);
        }
        let dropdown = menu || color || matrix || note || touch;
        let bounds = ui.max_rect().intersect(ui.ctx().content_rect());
        let now = ui.input(|input| input.time);
        let opened_at = *edit.opened_at.get_or_insert(now);
        let animation = ((now - opened_at) / 0.25).clamp(0.0, 1.0) as f32;
        let progress = 1.0 - (1.0 - animation).powi(3);
        if dropdown && animation < 1.0 {
            ui.ctx().request_repaint();
        }
        let size = edit
            .popup_size
            .unwrap_or(vec2(170.0, if touch { 320.0 } else { 200.0 }));
        let above = dropdown
            && edit.anchor.bottom() + size.y > bounds.bottom()
            && edit.anchor.top() - size.y >= bounds.top();
        let anchor = if dropdown {
            let x = (edit.anchor.center().x - size.x / 2.0)
                .clamp(bounds.left(), (bounds.right() - size.x).max(bounds.left()));
            let y = if above {
                edit.anchor.top() - size.y - 12.0 * progress
            } else {
                edit.anchor.bottom() + 12.0 * progress
            };
            pos2(x, y)
        } else {
            edit.anchor.left_top()
        };
        let [primary, secondary, tertiary] = definitions::definition(&self.definitions, &block.opcode)
            .map(|definition| palette.block(definition))
            .unwrap_or_else(|| palette.category("more"));
        // Only shadow blocks (e.g. sound_sounds_menu, math_number) inherit their parent input
        // block's color. Non-shadow blocks (e.g. event_whenkeypressed, or a block stacked under
        // an Events hat via `next`) must always use their own block color!
        let keypad_colors = if block.shadow {
            model
                .parents()
                .get(edit.block.as_str())
                .and_then(|parent| model.blocks.get(parent.parent()))
                .and_then(|parent| definitions::definition(&self.definitions, &parent.opcode))
                .map_or([primary, secondary, tertiary], |definition| {
                    palette.block(definition)
                })
        } else {
            [primary, secondary, tertiary]
        };
        let (dd_fill, dd_border, dd_text) = if color {
            (
                palette.get("valueReportBackground"),
                palette.get("valueReportBorder"),
                palette.get("valueReportForeground"),
            )
        } else {
            (keypad_colors[0], keypad_colors[2], palette.get("text"))
        };
        let style = if dropdown {
            theme_frame(palette)
                .fill(dd_fill)
                .stroke(Stroke::new(1.0, dd_border))
        } else {
            theme_frame(palette)
        };
        // Consume Tab before egui focus navigation steals it while editing an inline text/number field.
        let tab_dir = if !menu || numeric || note {
            ui.input_mut(|input| {
                if input.consume_key(egui::Modifiers::SHIFT, Key::Tab) {
                    Some(false)
                } else if input.consume_key(egui::Modifiers::NONE, Key::Tab) {
                    Some(true)
                } else {
                    None
                }
            })
        } else {
            None
        };
        let area = egui::Area::new(WidgetId::unique((&self.instance_key, "field")))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor)
            .fade_in(false)
            .constrain(true)
            .show(ui.ctx(), |ui| {
                if dropdown {
                    ui.multiply_opacity(progress);
                    // Scratch Blocks uses a 16 px square rotated by 45 degrees with 12 px edge padding.
                    let half_diagonal = 8.0 * std::f32::consts::SQRT_2;
                    let pad = 12.0 + half_diagonal;
                    let x = edit.anchor.center().x.clamp(
                        anchor.x + pad,
                        (anchor.x + size.x - pad).max(anchor.x + pad),
                    );
                    let edge = anchor.y + if above { size.y } else { 0.0 };
                    let direction = if above { 1.0 } else { -1.0 };
                    let points = vec![
                        pos2(x - half_diagonal, edge),
                        pos2(x, edge + direction * half_diagonal),
                        pos2(x + half_diagonal, edge),
                        pos2(x, edge - direction),
                    ];
                    ui.painter().add(egui::Shape::convex_polygon(
                        points,
                        dd_fill,
                        Stroke::new(1.0, dd_border),
                    ));
                    ui.visuals_mut().override_text_color = Some(dd_text);
                }
                style.show(ui, |ui| {
                    let mut enter_committed = false;
                    if menu {
                        let all_options = edit.cached_options.as_deref().unwrap_or(&[]);
                        let max_label_w = all_options
                            .iter()
                            .take(64)
                            .map(|(label, _)| {
                                rw_theme::text::measure(ui.ctx(), label, TextStyle::gui(13.0)).x
                            })
                            .fold(0.0_f32, f32::max);
                        let min_menu_w = edit
                            .anchor
                            .width()
                            .max(max_label_w + 44.0)
                            .clamp(150.0, 260.0);
                        ui.set_width(min_menu_w);
                        let filtered: Option<Vec<(String, String)>> = if let Some(settings) = settings
                            .as_deref()
                            .filter(|settings| settings.enabled("editor-searchable-dropdowns"))
                            && all_options.len() > 1
                        {
                            let field_bg = palette.get("textField");
                            let field_fg = if field_bg.r() > 128 {
                                Color32::from_gray(24)
                            } else {
                                palette.get("textFieldText")
                            };
                            let hint_fg = if field_bg.r() > 128 {
                                Color32::from_gray(165)
                            } else {
                                Color32::from_gray(150)
                            };
                            let search_resp = ui
                                .scope(|ui| {
                                    ui.visuals_mut().override_text_color = None;
                                    ui.visuals_mut().extreme_bg_color = field_bg;
                                    ui.add(
                                        egui::TextEdit::singleline(&mut edit.search)
                                            .desired_width(min_menu_w)
                                            .text_color(field_fg)
                                            .hint_text(egui::RichText::new("Search").color(hint_fg)),
                                    )
                                })
                                .inner;
                            if edit.fresh && arg.kind != "field_numberdropdown" {
                                search_resp.request_focus();
                            }
                            if search_resp.changed() {
                                edit.highlighted = Some(0);
                            }
                            if edit.search.is_empty() {
                                None
                            } else {
                                Some(
                                    settings
                                        .filter_dropdown(
                                            &edit.search,
                                            all_options
                                                .iter()
                                                .map(|(label, value)| (value.clone(), label.clone())),
                                        )
                                        .into_iter()
                                        .map(|(value, label)| (label, value))
                                        .collect(),
                                )
                            }
                        } else {
                            None
                        };
                        let visible_options = filtered.as_deref().unwrap_or(all_options);
                        if visible_options.is_empty() {
                            edit.highlighted = None;
                        } else if let Some(idx) = edit.highlighted
                            && idx >= visible_options.len()
                        {
                            edit.highlighted = Some(visible_options.len() - 1);
                        }

                        // Keyboard navigation (ArrowDown / ArrowUp / Enter) across dropdown options.
                        let mut scroll_to_highlighted = false;
                        if !visible_options.is_empty() {
                            let nav = ui.input_mut(|input| {
                                if input.consume_key(egui::Modifiers::NONE, Key::ArrowDown) {
                                    Some(1_isize)
                                } else if input.consume_key(egui::Modifiers::NONE, Key::ArrowUp) {
                                    Some(-1_isize)
                                } else {
                                    None
                                }
                            });
                            if let Some(dir) = nav {
                                let len = visible_options.len() as isize;
                                let start = edit.highlighted.or_else(|| {
                                    visible_options
                                        .iter()
                                        .position(|(_, value)| *value == edit.value)
                                });
                                let next = match start {
                                    Some(cur) => (cur as isize + dir).rem_euclid(len) as usize,
                                    None if dir > 0 => 0,
                                    None => (len - 1) as usize,
                                };
                                edit.highlighted = Some(next);
                                scroll_to_highlighted = true;
                            }
                            if arg.kind != "field_numberdropdown"
                                && ui.input_mut(|input| {
                                    input.consume_key(egui::Modifiers::NONE, Key::Enter)
                                })
                            {
                                let pick_idx = edit.highlighted.or_else(|| {
                                    (!edit.search.is_empty()).then_some(0)
                                });
                                if let Some((label, value)) =
                                    pick_idx.and_then(|i| visible_options.get(i))
                                {
                                    let record = sound_menu
                                        && value == definitions::CALLBACK_OPTION_VALUE
                                        && label == "record...";
                                    if record {
                                        raw(rt, "recordSound", json!([]));
                                        close = true;
                                    } else {
                                        selected = Some((label.clone(), value.clone()));
                                    }
                                    enter_committed = true;
                                }
                            }
                        }

                        let row_h = 26.0;
                        let mut render_option =
                            |ui: &mut egui::Ui,
                             idx: usize,
                             label: &str,
                             value: &str,
                             close: &mut bool| {
                                let record = sound_menu
                                    && value == definitions::CALLBACK_OPTION_VALUE
                                    && label == "record...";
                                let is_active = !record && edit.value == value;
                                let is_highlighted = edit.highlighted == Some(idx);
                                let row_w = min_menu_w;
                                let (rect, resp) = ui.allocate_exact_size(
                                    vec2(row_w, row_h),
                                    Sense::click(),
                                );
                                if scroll_to_highlighted && is_highlighted {
                                    resp.scroll_to_me(Some(egui::Align::Center));
                                }
                                if resp.hovered() {
                                    edit.highlighted = Some(idx);
                                }
                                if resp.hovered() || is_highlighted {
                                    ui.painter().rect_filled(
                                        rect,
                                        0.0,
                                        Color32::from_black_alpha(51),
                                    );
                                }
                                if is_active {
                                    render::paint_text(
                                        ui.painter(),
                                        pos2(rect.left() + 12.0, rect.center().y),
                                        Align2::CENTER_CENTER,
                                        "✓",
                                        TextStyle::gui(13.0).bold(),
                                        dd_text,
                                    );
                                }
                                render::paint_text(
                                    ui.painter(),
                                    pos2(rect.left() + 24.0, rect.center().y),
                                    Align2::LEFT_CENTER,
                                    label,
                                    TextStyle::gui(13.0),
                                    dd_text,
                                );
                                if resp.clicked() {
                                    if record {
                                        raw(rt, "recordSound", json!([]));
                                        *close = true;
                                    } else {
                                        selected = Some((label.to_owned(), value.to_owned()));
                                    }
                                }
                            };
                        let mut render_var_actions = |ui: &mut egui::Ui, close: &mut bool| {
                            if arg.kind == "field_variable" {
                                let kind = toolbox::variable_kind(arg);
                                let item = if kind == "list" { "list" } else { "variable" };
                                if kind == "broadcast_msg" {
                                    if ui.button("New message").clicked() {
                                        action = Some(Dialog::Variable {
                                            request: None,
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
                                        *close = true;
                                    }
                                } else if self.workspace.variables.contains_key(&edit.value) {
                                    if ui.button(format!("Rename {item}")).clicked() {
                                        self.rename_dialog(edit.value.clone());
                                        *close = true;
                                    }
                                    if ui.button(format!("Delete {item}")).clicked() {
                                        action =
                                            Some(Dialog::DeleteVariable(edit.value.clone()));
                                    }
                                }
                            }
                        };
                        ui.spacing_mut().item_spacing.y = 0.0;
                        if visible_options.len() > 24 && !scroll_to_highlighted {
                            egui::ScrollArea::vertical()
                                .max_height(240.0)
                                .auto_shrink([false, true])
                                .show_rows(ui, row_h, visible_options.len(), |ui, range| {
                                    ui.set_min_width(min_menu_w);
                                    for (offset, (label, value)) in
                                        visible_options[range.clone()].iter().enumerate()
                                    {
                                        render_option(
                                            ui,
                                            range.start + offset,
                                            label,
                                            value,
                                            &mut close,
                                        );
                                    }
                                });
                            render_var_actions(ui, &mut close);
                        } else {
                            egui::ScrollArea::vertical()
                                .max_height(240.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    ui.set_min_width(min_menu_w);
                                    for (idx, (label, value)) in
                                        visible_options.iter().enumerate()
                                    {
                                        render_option(ui, idx, label, value, &mut close);
                                    }
                                    render_var_actions(ui, &mut close);
                                });
                        }
                    }
                    let _ = enter_committed;
                    if matrix {
                        crate::special_fields::edit_matrix(
                            ui,
                            &mut edit.value,
                            &mut edit.matrix_painting,
                            matrix_off,
                        );
                    } else if note {
                        ui.scope(|ui| {
                            ui.visuals_mut().override_text_color =
                                Some(palette.get("textFieldText"));
                            ui.visuals_mut().extreme_bg_color = palette.get("textField");
                            ui.add(
                                egui::TextEdit::singleline(&mut edit.value)
                                    .desired_width(64.0)
                                    .text_color(palette.get("textFieldText")),
                            );
                        });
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
                            edit.value = format!(
                                "#{:02x}{:02x}{:02x}",
                                color.r(),
                                color.g(),
                                color.b()
                            );
                            edit.hsv = None;
                        }
                        ui.add_space(4.0);
                        let (btn_rect, btn) = ui.allocate_exact_size(
                            vec2(ui.available_width().max(150.0), 28.0),
                            Sense::click(),
                        );
                        ui.painter().rect(
                            btn_rect,
                            4.0,
                            if btn.hovered() {
                                Color32::from_black_alpha(18)
                            } else {
                                Color32::TRANSPARENT
                            },
                            Stroke::new(1.0, dd_border),
                            StrokeKind::Inside,
                        );
                        let icon_rect = Rect::from_center_size(
                            btn_rect.center(),
                            Vec2::splat(20.0),
                        );
                        render::paint_media(ui.painter(), "eyedropper.svg", icon_rect);
                        if btn.on_hover_text("Pick color from stage").clicked() {
                            edit.eyedropper = true;
                            raw(rt, "stageEyedropper.start", json!([]));
                        }
                    } else if !menu || arg.kind == "field_numberdropdown" {
                        let edit_id =
                            ui.make_persistent_id(("rw_block_field_edit", &edit.block, &edit.field.arg.name));
                        let had_focus = ui.memory(|m| m.has_focus(edit_id));
                        if had_focus
                            && let Some(settings) = settings.as_deref()
                            && settings.step_number(ui, &mut edit.value)
                        {
                            if numeric {
                                restrict_number_input(&mut edit.value, arg);
                            }
                            if let Some(mut edit_state) =
                                egui::TextEdit::load_state(ui.ctx(), edit_id)
                            {
                                let len = edit.value.chars().count();
                                edit_state.cursor.set_char_range(Some(
                                    egui::text::CCursorRange::one(egui::text::CCursor::new(len)),
                                ));
                                egui::TextEdit::store_state(ui.ctx(), edit_id, edit_state);
                            }
                        }
                        let response = ui
                            .scope(|ui| {
                                ui.visuals_mut().override_text_color =
                                    Some(palette.get("textFieldText"));
                                ui.visuals_mut().extreme_bg_color = palette.get("textField");
                                ui.add(
                                    egui::TextEdit::singleline(&mut edit.value)
                                        .id(edit_id)
                                        .desired_width(edit.anchor.width().max(if numeric {
                                            48.0
                                        } else {
                                            56.0
                                        }))
                                        .text_color(palette.get("textFieldText"))
                                        .font(FontId::proportional(12.0)),
                                )
                            })
                            .inner;
                        if numeric && response.changed() {
                            restrict_number_input(&mut edit.value, arg);
                        }
                        if edit.fresh {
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
                            crate::special_fields::edit_keypad(
                                ui,
                                &mut edit.value,
                                response.id,
                                arg,
                                keypad_colors,
                                palette.get("numPadText"),
                            );
                        }
                    }
                })
            });
        edit.popup_size = Some(area.response.rect.size());
        let (escape, enter, clicked_out, wheel_out) = ui.input(|input| {
            let pos = input.pointer.interact_pos();
            let outside_popup = pos.is_some_and(|p| !area.response.rect.contains(p));
            let wheel_event = input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::MouseWheel { .. }));
            (
                input.key_pressed(Key::Escape),
                input.key_pressed(Key::Enter),
                input.pointer.button_pressed(PointerButton::Primary)
                    && pos.is_some_and(|p| {
                        !area.response.rect.contains(p) && !edit.anchor.contains(p)
                    }),
                wheel_event && outside_popup,
            )
        });
        if let Some(action) = action {
            self.dialog = Some(action);
            return;
        }
        if escape || close {
            return;
        }
        let commit_now = enter || clicked_out || wheel_out || tab_dir.is_some();
        if selected.is_none() && commit_now && (!menu || numeric) {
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
        let from_flyout = edit.from_flyout;
        let current_block = edit.block.clone();
        let current_field_name = edit.field.arg.name.clone();
        let touch_mode = edit.touch;
        if let Some((label, value)) = selected {
            self.commit_field(ui.ctx(), state, palette, edit, label, value, rt);
        } else if !commit_now {
            edit.fresh = false;
            self.field = Some(edit);
        }
        if let Some(forward) = tab_dir {
            self.open_tab_neighbour(
                ui.ctx(),
                workspace,
                flyout,
                from_flyout,
                &current_block,
                &current_field_name,
                forward,
                touch_mode,
                state,
                palette,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn open_tab_neighbour(
        &mut self,
        ctx: &Context,
        workspace: Rect,
        flyout: Rect,
        from_flyout: bool,
        block_id: &str,
        field_name: &str,
        forward: bool,
        touch: bool,
        state: &AppState,
        palette: Palette,
    ) {
        if !from_flyout && self.layout_dirty {
            let choices = |b: &model::Block, arg: &definitions::Arg| {
                toolbox::menu_options(&self.workspace, state, b, arg)
            };
            self.layout =
                Layout::build(ctx, &self.workspace, &self.definitions, palette, None, choices);
            self.layout_dirty = false;
        }
        let (model, layout, view) = if from_flyout {
            (
                &self.flyout.workspace,
                &self.flyout.layout,
                self.flyout_view(flyout),
            )
        } else {
            (&self.workspace, &self.layout, self.view(workspace))
        };
        let Some(script) = layout
            .scripts
            .iter()
            .find(|s| s.blocks.iter().any(|b| b.id == block_id))
        else {
            return;
        };
        let list = tab_fields(model, layout, &script.root);
        let Some(idx) = list
            .iter()
            .position(|(id, hit)| id == block_id && hit.arg.name == field_name)
        else {
            return;
        };
        let next_idx = if forward {
            idx.checked_add(1).filter(|&i| i < list.len())
        } else {
            idx.checked_sub(1)
        };
        let Some((next_block_id, next_field)) = next_idx.map(|i| list[i].clone()) else {
            return;
        };
        let Some(placed) = layout.block(&next_block_id) else {
            return;
        };
        let value = model.blocks[&next_block_id]
            .fields
            .get(&next_field.arg.name)
            .map(|f| f.id.as_ref().unwrap_or(&f.text).clone())
            .unwrap_or_else(|| next_field.arg.default_value());
        self.field = Some(FieldEdit {
            block: next_block_id,
            from_flyout,
            field: next_field.clone(),
            value,
            search: String::new(),
            highlighted: None,
            anchor: view.rect(next_field.rect.translate(placed.at.to_vec2())),
            fresh: true,
            touch,
            popup_size: None,
            opened_at: None,
            hsv: None,
            eyedropper: false,
            matrix_painting: None,
            cached_options: None,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn commit_field(
        &mut self,
        ctx: &Context,
        state: &AppState,
        palette: Palette,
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
        let target_root = {
            let parents = self.workspace.parents();
            let mut cur = edit.block.as_str();
            while let Some(parent) = parents.get(cur) {
                cur = parent.parent().as_str();
            }
            cur.to_owned()
        };
        let layout = Layout::build(
            ctx,
            &self.workspace,
            &self.definitions,
            palette,
            None,
            |b, a| toolbox::menu_options(&self.workspace, state, b, a),
        );
        connect::bump_neighbours(&mut self.workspace, &layout, &self.definitions, &target_root);
        self.finish(previous, rt);
    }

    pub(super) fn show_dialog(
        &mut self,
        ui: &egui::Ui,
        state: &mut AppState,
        rt: &mut dyn Runtime,
        theme: &Theme,
    ) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        if matches!(dialog, Dialog::Variable { .. }) {
            self.show_variable_dialog(dialog, state, rt);
            return;
        }
        if let Dialog::Procedure(procedure) = &mut dialog {
            let (accepted, cancelled) = self.show_procedure_dialog(ui, theme, procedure);
            if !cancelled && (!accepted || !self.submit_dialog(&dialog, state, rt)) {
                self.dialog = Some(dialog);
            }
            return;
        }
        let mut accepted = false;
        let mut cancel = false;
        let title = match &dialog {
            Dialog::Variable { .. } | Dialog::Procedure(_) => return,
            Dialog::DeleteVariable(_) => "Delete Variable",
            Dialog::Comment { .. } => "Edit Comment",
            Dialog::DeleteAll => "Delete Blocks",
        };
        let popup_id = WidgetId::unique((&self.instance_key, "dialog"));
        let result = egui::Modal::new(popup_id)
            .backdrop_color(theme.ui_modal_overlay)
            .show(ui.ctx(), |ui| {
                ui.set_width(ui.ctx().content_rect().width().min(360.0) - 24.0);
                ui.heading(title);
                ui.add_space(8.0);
                match &mut dialog {
                    Dialog::Variable { .. } | Dialog::Procedure(_) => {}
                    Dialog::DeleteVariable(id) => {
                        let name = self.workspace.variables.get(id).map_or("", |var| &var.name);
                        ui.label(format!("Delete {name}?"));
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
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    cancel = ui.button("Cancel").clicked();
                    accepted |= ui.button("OK").clicked();
                });
            });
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

    fn show_variable_dialog(
        &mut self,
        mut dialog: Dialog,
        state: &mut AppState,
        rt: &mut dyn Runtime,
    ) {
        use rw_core::{PromptKind, PromptRequest, VariableScope};

        let Dialog::Variable {
            request,
            kind,
            id,
            value,
            local,
            cloud,
            ..
        } = &mut dialog
        else {
            return;
        };
        if let Some(request_id) = *request {
            if let Some(outcome) = state.modals.take_prompt_result_matching(request_id) {
                *request = None;
                *value = outcome.value;
                if id.is_none() {
                    *local = outcome.scope == VariableScope::Local;
                    *cloud = outcome.is_cloud;
                }
                if !self.submit_dialog(&dialog, state, rt) {
                    self.dialog = Some(dialog);
                }
            } else if state
                .modals
                .prompt
                .as_ref()
                .is_some_and(|prompt| prompt.id == request_id)
            {
                self.dialog = Some(dialog);
            }
            return;
        }

        let (title, label) = match (kind.as_str(), id.is_some()) {
            ("broadcast_msg", _) => ("New Message", "New message name:"),
            ("list", true) => ("Rename List", "New list name:"),
            ("list", false) => ("New List", "New list name:"),
            (_, true) => ("Rename Variable", "New variable name:"),
            (_, false) => ("New Variable", "New variable name:"),
        };
        let options = id.is_none() && kind != "broadcast_msg";
        let prompt = if options {
            let mut prompt = PromptRequest::variable(0, title, label);
            prompt.value.clone_from(value);
            prompt.default_value.clone_from(value);
            prompt.global_selected = !*local;
            prompt.cloud_selected = *cloud;
            let cloud_count = self
                .workspace
                .variables
                .values()
                .filter(|variable| variable.cloud)
                .count();
            prompt.kind = PromptKind::Variable {
                show_variable_options: true,
                is_stage: state.editing().is_some_and(|target| target.is_stage),
                show_list_message: kind == "list",
                show_cloud_option: kind.is_empty(),
                can_add_cloud_variable: true,
                is_adding_cloud_variable_scratch_safe: cloud_count < 10,
            };
            prompt
        } else {
            PromptRequest::text(0, title, label, value.clone())
        };
        *request = Some(state.modals.request_prompt(prompt));
        self.dialog = Some(dialog);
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
                ..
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
                        if let Some(next) = self
                            .workspace
                            .blocks
                            .get(&block)
                            .and_then(|b| b.next.clone())
                        {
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
            let Some((prototype, old_inputs)) = self.workspace.blocks.get(&id).map(|block| {
                let prototype = block.opcode == "procedures_prototype";
                let old_inputs: Vec<_> = block
                    .inputs
                    .iter()
                    .filter(|(name, _)| !inputs.iter().any(|(_, _, arg_id)| arg_id == *name))
                    .map(|(name, input)| (name.clone(), input.clone()))
                    .collect();
                (prototype, old_inputs)
            }) else {
                continue;
            };
            let mut next = mutation.clone();
            if !prototype {
                next.attrs.remove("argumentnames");
                next.attrs.remove("argumentdefaults");
            }
            for (name, input) in old_inputs {
                if let Some(active) = input.active {
                    let at = self.layout.block(&id).map_or(Pos2::ZERO, |b| b.at) + vec2(48.0, 48.0);
                    self.workspace.detach(&active, at);
                }
                if let Some(shadow) = input.shadow {
                    self.workspace.blocks.remove(&shadow);
                }
                if let Some(block) = self.workspace.blocks.get_mut(&id) {
                    block.inputs.remove(&name);
                }
            }
            for (kind, name, arg) in &inputs {
                let existing = self
                    .workspace
                    .blocks
                    .get(&id)
                    .and_then(|block| block.inputs.get(arg))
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
                    if let Some(block) = self.workspace.blocks.get_mut(&id) {
                        block.inputs.entry(arg.clone()).or_default().shadow = Some(sid);
                    }
                }
            }
            if let Some(block) = self.workspace.blocks.get_mut(&id) {
                block.mutation = Some(next);
            }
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

pub(crate) fn restrict_number_input(value: &mut String, arg: &definitions::Arg) {
    let negative = arg.min.is_none_or(|min| min < 0.0);
    let decimal = arg.precision.is_none_or(|precision| precision < 1.0);
    let mut out = String::with_capacity(value.len());
    let mut seen_decimal = false;
    let mut seen_exp = false;
    for ch in value.chars() {
        let ch = if ch == ',' && decimal { '.' } else { ch };
        match ch {
            '0'..='9' => out.push(ch),
            '-' if negative => {
                if out.is_empty() || out.ends_with(['e', 'E']) {
                    out.push(ch);
                }
            }
            '+' if decimal && out.ends_with(['e', 'E']) => out.push(ch),
            '.' if decimal && !seen_decimal && !seen_exp => {
                seen_decimal = true;
                out.push(ch);
            }
            'e' | 'E' if decimal && !seen_exp && !out.is_empty() => {
                seen_exp = true;
                out.push(ch);
            }
            _ => {}
        }
    }
    *value = out;
}

fn is_tab_field(arg: &definitions::Arg) -> bool {
    matches!(
        arg.kind.as_str(),
        "field_input" | "field_number" | "field_numberdropdown" | "field_angle" | "field_note"
    )
}

pub(crate) fn tab_fields(
    workspace: &Workspace,
    layout: &Layout,
    root_id: &str,
) -> Vec<(Id, layout::FieldHit)> {
    fn visit(
        workspace: &Workspace,
        layout: &Layout,
        id: &str,
        out: &mut Vec<(Id, layout::FieldHit)>,
    ) {
        let Some(placed) = layout.block(id) else {
            return;
        };
        let Some(block) = workspace.blocks.get(id) else {
            return;
        };
        // Collect this block's inline text/number fields and value-input children sorted left-to-right.
        let mut items: Vec<(f32, Result<layout::FieldHit, Id>)> = Vec::new();
        for field in &placed.measure.fields {
            if is_tab_field(&field.arg) {
                items.push((field.rect.left(), Ok(field.clone())));
            }
        }
        for port in &placed.measure.ports {
            if !port.statement
                && let model::Socket::Input(_, name) = &port.socket
                && let Some(child) = block.inputs.get(name).and_then(Input::visible)
            {
                items.push((port.at.x, Err(child.clone())));
            }
        }
        items.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, item) in items {
            match item {
                Ok(hit) => out.push((id.to_owned(), hit)),
                Err(child) => visit(workspace, layout, &child, out),
            }
        }
        for port in &placed.measure.ports {
            if port.statement
                && let model::Socket::Input(_, name) = &port.socket
                && let Some(child) = block.inputs.get(name).and_then(Input::visible)
            {
                visit(workspace, layout, child, out);
            }
        }
        if let Some(next) = block.next.as_deref() {
            visit(workspace, layout, next, out);
        }
    }
    let mut out = Vec::new();
    visit(workspace, layout, root_id, &mut out);
    out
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

fn blend_srgb(fg: Color32, alpha: f32, bg: Color32) -> Color32 {
    let mix = |a: u8, b: u8| -> u8 {
        (f32::from(a) * alpha + f32::from(b) * (1.0 - alpha))
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(mix(fg.r(), bg.r()), mix(fg.g(), bg.g()), mix(fg.b(), bg.b()))
}
