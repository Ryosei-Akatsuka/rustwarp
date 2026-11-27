use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Vec2, pos2, vec2,
};
use rw_i18n::t;
use rw_theme::Theme;

use crate::{
    canvas,
    editor::{Action, ColorField, Editor, Mode},
    fonts,
    vector::{Gradient, Paint, color_css, color_hex},
};

macro_rules! asset {
    ($file:literal) => {
        Icon {
            name: $file,
            svg: include_str!(concat!("../assets/icons/", $file)),
        }
    };
}

const ROW: f32 = 45.6;
const SMALL_BUTTON: f32 = 32.2;
const CARET: Icon = asset!("dropdown/dropdown-caret.svg");
const UNDO: Icon = asset!("fixed-tools/icons/undo.svg");
const REDO: Icon = asset!("fixed-tools/icons/redo.svg");
const TRANSPARENT: Icon = asset!("color-button/no-fill.svg");

pub(crate) fn name_id() -> Id {
    Id::unique("paint-costume-name")
}

#[derive(Clone, Copy)]
struct Icon {
    name: &'static str,
    svg: &'static str,
}

impl Icon {
    fn paint(self, ui: &Ui, rect: Rect, accent: Option<Color32>, alpha: u8) {
        let source = if let Some(accent) = accent {
            let replaced = if accent == Color32::WHITE {
                self.svg
                    .replace("#575E75", "#FFFFFF")
                    .replace("#575e75", "#FFFFFF")
            } else {
                self.svg
                    .replace("#855CD6", &color_hex(accent))
                    .replace("#855cd6", &color_hex(accent))
            };
            egui::Image::from_bytes(
                // URI に `#` を入れると以降がフラグメント扱いになり、拡張子で SVG と判定されなくなる。
                format!(
                    "bytes://rw-paint/{}/{}",
                    color_hex(accent).trim_start_matches('#'),
                    self.name
                ),
                replaced.into_bytes(),
            )
        } else {
            egui::Image::from_bytes(
                format!("bytes://rw-paint/{}", self.name),
                self.svg.as_bytes(),
            )
        };
        source
            .tint(Color32::from_white_alpha(alpha))
            .show_loading_spinner(false)
            .paint_at(ui, rect);
    }
}

pub(crate) fn show(
    editor: &mut Editor, ui: &mut Ui, theme: &Theme,
    onion: Option<(&rw_addons::SettingsStore, &mut rw_addons::paint::PaintAddons)>,
) {
    let area = ui.available_rect_before_wrap();
    if area.width() <= 0.0 || area.height() <= 0.0 {
        return;
    }
    ui.allocate_rect(area, Sense::hover());
    let wide_modes = ui.ctx().content_rect().width() > 1256.0;
    let wide_fixed = ui.ctx().content_rect().width() >= 1274.0;
    let pad = if wide_modes { 12.0 } else { 4.0 };
    let editor_rect = area.shrink2(vec2(pad, 12.0));
    let mut body = ui.new_child(egui::UiBuilder::new().max_rect(editor_rect));
    body.set_clip_rect(area);
    body.spacing_mut().item_spacing = Vec2::ZERO;
    body.painter().rect_filled(area, 0.0, theme.ui_white);
    let first = Rect::from_min_size(editor_rect.min, vec2(editor_rect.width(), ROW));
    let second = first.translate(vec2(0.0, ROW + 8.0));
    let rule_y = second.bottom() + 8.5;
    fixed(editor, &mut body, first, theme, wide_fixed);
    options(editor, &mut body, second, theme, wide_modes);
    dashed(
        body.painter(),
        pos2(editor_rect.left(), rule_y),
        pos2(editor_rect.right(), rule_y),
        theme,
    );
    let y = rule_y + 20.5;
    modes(
        editor,
        &body,
        pos2(editor_rect.left(), y),
        theme,
        wide_modes,
    );

    let tools = if wide_modes { 120.0 } else { 40.0 };
    let gap = if wide_modes { 8.0 } else { 4.0 };
    let left = editor_rect.left() + tools + gap;
    let right = (editor_rect.right() - gap).max(left + 1.0);
    let bottom = (editor_rect.bottom() - 40.0).max(y + 1.0);
    let canvas_rect = Rect::from_min_max(pos2(left, y), pos2(right, bottom));
    if canvas_rect.width() > 3.0 {
        let controls = Rect::from_min_max(pos2(left, bottom + 4.0), pos2(right, bottom + 40.0));
        canvas_controls(editor, &body, controls, theme);
        if let Some((settings, tools)) = onion.filter(|(settings, _)| settings.enabled("onion-skinning")) {
            let size = vec2(64.0, 32.0);
            let anchor = controls.right_top() + vec2(-4.0 * SMALL_BUTTON - size.x - 16.0, 2.0);
            let mut buttons = body.new_child(egui::UiBuilder::new().id_salt("onion-controls").max_rect(Rect::from_min_size(anchor, size)));
            tools.show_onion_controls(&mut buttons, settings, theme);
        }
        canvas::show(editor, &mut body, canvas_rect, theme);
    }
    editor.keys(&mut body);
}

struct ButtonSpec {
    icon: Icon,
    label: String,
    enabled: bool,
    selected: bool,
}

impl ButtonSpec {
    fn new(icon: Icon, label: impl Into<String>) -> Self {
        Self {
            icon,
            label: label.into(),
            enabled: true,
            selected: false,
        }
    }

    fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

fn button(ui: &Ui, rect: Rect, spec: &ButtonSpec, theme: &Theme) -> Response {
    let response = ui.interact(
        rect,
        ui.scope_id().with(("paint-control", spec.icon.name)),
        if spec.enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if spec.selected || (spec.enabled && response.is_pointer_button_down_on()) {
        ui.painter().rect_filled(rect, 4.0, theme.looks_transparent);
    }
    if spec.enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

fn group(
    ui: &Ui,
    start: Pos2,
    buttons: &[ButtonSpec],
    theme: &Theme,
    recolor: bool,
) -> Option<usize> {
    let mut clicked = None;
    let total = Rect::from_min_size(
        start,
        vec2(SMALL_BUTTON * buttons.len() as f32, SMALL_BUTTON),
    );
    ui.painter().rect_stroke(
        total,
        4.0,
        Stroke::new(1.0, theme.ui_black_transparent),
        StrokeKind::Inside,
    );
    for (index, spec) in buttons.iter().enumerate() {
        let rect = Rect::from_min_size(
            start + vec2(SMALL_BUTTON * index as f32, 0.0),
            vec2(SMALL_BUTTON, SMALL_BUTTON),
        );
        let response = button(ui, rect, spec, theme).on_hover_text(&spec.label);
        if index != 0 {
            ui.painter().line_segment(
                [rect.left_top(), rect.left_bottom()],
                Stroke::new(1.0, theme.ui_black_transparent),
            );
        }
        spec.icon.paint(
            ui,
            Rect::from_center_size(rect.center(), Vec2::splat(20.0)),
            recolor.then_some(theme.looks_secondary),
            if spec.enabled { 255 } else { 128 },
        );
        if response.clicked() && spec.enabled {
            clicked = Some(index);
        }
    }
    clicked
}

fn labeled(ui: &Ui, start: Pos2, spec: &ButtonSpec, theme: &Theme, recolor: bool) -> (f32, bool) {
    let galley = ui.painter().layout_no_wrap(
        spec.label.clone(),
        FontId::proportional(10.0),
        theme.text_primary,
    );
    let width = (galley.size().x + 10.4).max(48.0);
    let rect = Rect::from_min_size(start, vec2(width, ROW));
    let response = button(ui, rect, spec, theme).on_hover_text(&spec.label);
    let alpha = if spec.enabled { 255 } else { 128 };
    spec.icon.paint(
        ui,
        Rect::from_center_size(pos2(rect.center().x, rect.top() + 16.0), Vec2::splat(24.0)),
        recolor.then_some(theme.looks_secondary),
        alpha,
    );
    ui.painter().galley(
        pos2(rect.center().x - galley.size().x / 2.0, rect.top() + 31.0),
        galley,
        theme.text_primary.gamma_multiply(f32::from(alpha) / 255.0),
    );
    (width, response.clicked() && spec.enabled)
}

fn fixed(editor: &mut Editor, ui: &mut Ui, row: Rect, theme: &Theme, wide: bool) {
    let mut x = row.left();
    if wide {
        x += label(
            ui,
            pos2(x, row.center().y),
            &t("paint.paintEditor.costume", "Costume"),
            theme,
            10.0,
        ) + 8.0;
    }
    let name = Rect::from_min_size(pos2(x, row.center().y - 16.0), vec2(128.0, 32.0));
    if editor.ready() {
        input(ui, name, name_id(), &mut editor.name, theme, false);
    } else {
        input_frame(ui, name, name_id(), theme);
        ui.painter().text(
            name.left_center() + vec2(12.0, 0.0),
            Align2::LEFT_CENTER,
            &editor.name,
            FontId::proportional(12.0),
            theme.text_primary,
        );
    }
    x += 144.0;
    let undo = ButtonSpec::new(UNDO, t("paint.paintEditor.undo", "Undo"))
        .enabled(editor.can(Action::Undo));
    let redo = ButtonSpec::new(REDO, t("paint.paintEditor.redo", "Redo"))
        .enabled(editor.can(Action::Redo));
    if let Some(index) = group(
        ui,
        pos2(x, row.center().y - SMALL_BUTTON / 2.0),
        &[undo, redo],
        theme,
        true,
    ) {
        editor.action(if index == 0 {
            Action::Undo
        } else {
            Action::Redo
        });
    }
    x += SMALL_BUTTON * 2.0 + 8.0;
    if editor.document.is_bitmap() {
        return;
    }

    for tools in [
        [
            (
                asset!("fixed-tools/icons/group.svg"),
                t("paint.paintEditor.group", "Group"),
                Action::Group,
            ),
            (
                asset!("fixed-tools/icons/ungroup.svg"),
                t("paint.paintEditor.ungroup", "Ungroup"),
                Action::Ungroup,
            ),
        ],
        [
            (
                asset!("fixed-tools/icons/send-forward.svg"),
                t("paint.paintEditor.forward", "Forward"),
                Action::Order {
                    forward: true,
                    end: false,
                },
            ),
            (
                asset!("fixed-tools/icons/send-backward.svg"),
                t("paint.paintEditor.backward", "Backward"),
                Action::Order {
                    forward: false,
                    end: false,
                },
            ),
        ],
    ] {
        for (icon, title, action) in tools {
            let spec = ButtonSpec::new(icon, title).enabled(editor.can(action));
            let (width, chosen) = labeled(ui, pos2(x, row.top()), &spec, theme, true);
            x += width;
            if chosen {
                editor.action(action);
            }
        }
        x = divider(ui, row, x, theme);
    }

    let endpoints = [
        (
            asset!("fixed-tools/icons/send-front.svg"),
            t("paint.paintEditor.front", "Front"),
            Action::Order {
                forward: true,
                end: true,
            },
        ),
        (
            asset!("fixed-tools/icons/send-back.svg"),
            t("paint.paintEditor.back", "Back"),
            Action::Order {
                forward: false,
                end: true,
            },
        ),
    ];
    if wide && x + 96.0 <= row.right() {
        for (icon, title, action) in endpoints {
            let spec = ButtonSpec::new(icon, title).enabled(editor.can(action));
            let (width, chosen) = labeled(ui, pos2(x, row.top()), &spec, theme, true);
            x += width;
            if chosen {
                editor.action(action);
            }
        }
    } else {
        let response = dropdown(
            ui,
            Rect::from_min_size(pos2(x, row.center().y - 16.0), vec2(65.0, 32.0)),
            "paint-more",
            &t("paint.paintEditor.more", "More"),
            theme,
        );
        popup(&response, theme, false).show(|ui| {
            for (icon, title, action) in endpoints {
                if menu_item(ui, &title, Some(icon), editor.can(action), theme) {
                    editor.action(action);
                }
            }
        });
    }
}

fn options(editor: &mut Editor, ui: &mut Ui, row: Rect, theme: &Theme, wide: bool) {
    let bitmap = editor.document.is_bitmap();
    let mut x = color_indicator(editor, ui, row, row.left(), ColorField::Fill, wide, theme);
    if !bitmap {
        x = color_indicator(editor, ui, row, x + 8.0, ColorField::Stroke, wide, theme);
        let rect = Rect::from_min_size(pos2(x, field_y(row, wide)), vec2(48.0, 32.0));
        if let Some(width) = number(
            ui,
            rect,
            "paint-outline-width",
            editor.stroke_width,
            0.0,
            color_enabled(editor, ColorField::Stroke),
            theme,
        ) {
            editor.outline_width(width);
        }
        x += 48.0;
    }
    x = divider(ui, row, x, theme);
    let center = row.center().y - 16.0;
    match editor.mode {
        Mode::Select => {
            for (index, (icon, label, action)) in [
                (
                    asset!("mode-tools/icons/copy.svg"),
                    t("paint.modeTools.copy", "Copy"),
                    Action::Copy,
                ),
                (
                    asset!("mode-tools/icons/paste.svg"),
                    t("paint.modeTools.paste", "Paste"),
                    Action::Paste,
                ),
                (
                    asset!("mode-tools/icons/delete.svg"),
                    t("paint.modeTools.delete", "Delete"),
                    Action::Delete,
                ),
                (
                    asset!("mode-tools/icons/flip-horizontal.svg"),
                    t("paint.modeTools.flipHorizontal", "Flip Horizontal"),
                    Action::Flip(true),
                ),
                (
                    asset!("mode-tools/icons/flip-vertical.svg"),
                    t("paint.modeTools.flipVertical", "Flip Vertical"),
                    Action::Flip(false),
                ),
            ]
            .into_iter()
            .enumerate()
            {
                if index == 2 || index == 3 {
                    x = divider(ui, row, x, theme);
                }
                let enabled = if matches!(action, Action::Copy | Action::Delete) {
                    editor.ready()
                } else {
                    editor.can(action)
                };
                let (width, chosen) = labeled(
                    ui,
                    pos2(x, row.top()),
                    &ButtonSpec::new(icon, label).enabled(enabled),
                    theme,
                    true,
                );
                x += width;
                if chosen {
                    editor.action(action);
                }
            }
        }
        Mode::Reshape => {
            for (icon, label, action) in [
                (
                    asset!("mode-tools/icons/curved-point.svg"),
                    t("paint.modeTools.curved", "Curved"),
                    Action::Curve(true),
                ),
                (
                    asset!("mode-tools/icons/straight-point.svg"),
                    t("paint.modeTools.pointed", "Pointed"),
                    Action::Curve(false),
                ),
                (
                    asset!("mode-tools/icons/delete.svg"),
                    t("paint.modeTools.delete", "Delete"),
                    Action::Delete,
                ),
            ] {
                if matches!(action, Action::Delete) {
                    x = divider(ui, row, x, theme);
                }
                let spec = ButtonSpec::new(icon, label).enabled(editor.can(action));
                let (width, chosen) = labeled(ui, pos2(x, row.top()), &spec, theme, true);
                x += width;
                if chosen {
                    editor.action(action);
                }
            }
        }
        Mode::Brush | Mode::Eraser | Mode::Line if bitmap || editor.mode != Mode::Line => {
            let eraser = editor.mode == Mode::Eraser;
            let icon = tool_icon(editor.mode, bitmap);
            icon.paint(
                ui,
                Rect::from_min_size(pos2(x, center), Vec2::splat(32.0)),
                None,
                255,
            );
            let value = match (bitmap, eraser) {
                (false, false) => &mut editor.vector_brush,
                (false, true) => &mut editor.vector_eraser,
                (true, false) => &mut editor.bitmap_brush,
                (true, true) => &mut editor.bitmap_eraser,
            };
            if let Some(next) = number(
                ui,
                Rect::from_min_size(pos2(x + 32.0, center), vec2(64.0, 32.0)),
                "paint-brush-width",
                *value,
                1.0,
                true,
                theme,
            ) {
                *value = next;
            }
        }
        Mode::Rectangle | Mode::Oval if bitmap => {
            let outline = if editor.mode == Mode::Oval {
                asset!("bit-oval-mode/oval-outlined.svg")
            } else {
                asset!("bit-rect-mode/rectangle-outlined.svg")
            };
            for (icon, text, filled) in [
                (
                    tool_icon(editor.mode, true),
                    t("paint.modeTools.filled", "Filled"),
                    true,
                ),
                (outline, t("paint.modeTools.outlined", "Outlined"), false),
            ] {
                let spec = ButtonSpec::new(icon, text).selected(filled == editor.filled);
                let (width, chosen) = labeled(ui, pos2(x, row.top()), &spec, theme, false);
                x += width + 8.0;
                if chosen {
                    editor.filled = filled;
                }
            }
            if !editor.filled {
                x += label(
                    ui,
                    pos2(x, row.center().y),
                    &t("paint.modeTools.thickness", "Thickness"),
                    theme,
                    10.0,
                ) + 8.0;
                if let Some(next) = number(
                    ui,
                    Rect::from_min_size(pos2(x, center), vec2(64.0, 32.0)),
                    "paint-bitmap-outline",
                    editor.bitmap_brush,
                    1.0,
                    true,
                    theme,
                ) {
                    editor.bitmap_brush = next;
                }
            }
        }
        Mode::Text => {
            let response = dropdown(
                ui,
                Rect::from_min_size(pos2(x, center), vec2(136.0, 32.0)),
                "paint-font",
                fonts::FAMILIES[editor.font],
                theme,
            );
            popup(&response, theme, false).show(|ui| {
                for (i, font) in fonts::FAMILIES.iter().enumerate() {
                    if menu_item(ui, font, None, true, theme) {
                        editor.set_font(i);
                    }
                }
            });
        }
        _ => {}
    }
}

fn tool_icon(mode: Mode, bitmap: bool) -> Icon {
    match (mode, bitmap) {
        (Mode::Select, false) => asset!("select-mode/select.svg"),
        (Mode::Reshape, _) => asset!("reshape-mode/reshape.svg"),
        (Mode::Brush, false) => asset!("brush-mode/brush.svg"),
        (Mode::Eraser, false) => asset!("eraser-mode/eraser.svg"),
        (Mode::Fill, false) => asset!("fill-mode/fill.svg"),
        (Mode::Text, false) => asset!("text-mode/text.svg"),
        (Mode::Line, false) => asset!("line-mode/line.svg"),
        (Mode::Oval, false) => asset!("oval-mode/oval.svg"),
        (Mode::Rectangle, false) => asset!("rect-mode/rectangle.svg"),
        (Mode::Select, true) => asset!("bit-select-mode/marquee.svg"),
        (Mode::Brush, true) => asset!("bit-brush-mode/brush.svg"),
        (Mode::Eraser, true) => asset!("bit-eraser-mode/eraser.svg"),
        (Mode::Fill, true) => asset!("bit-fill-mode/fill.svg"),
        (Mode::Text, true) => asset!("bit-text-mode/text.svg"),
        (Mode::Line, true) => asset!("bit-line-mode/line.svg"),
        (Mode::Oval, true) => asset!("bit-oval-mode/oval.svg"),
        (Mode::Rectangle, true) => asset!("bit-rect-mode/rectangle.svg"),
    }
}

fn modes(editor: &mut Editor, ui: &Ui, start: Pos2, theme: &Theme, wide: bool) {
    let bitmap = editor.document.is_bitmap();
    let order: &[Mode] = if bitmap {
        &[
            Mode::Brush,
            Mode::Line,
            Mode::Oval,
            Mode::Rectangle,
            Mode::Text,
            Mode::Fill,
            Mode::Eraser,
            Mode::Select,
        ]
    } else {
        &[
            Mode::Select,
            Mode::Reshape,
            Mode::Brush,
            Mode::Eraser,
            Mode::Fill,
            Mode::Text,
            Mode::Line,
            Mode::Oval,
            Mode::Rectangle,
        ]
    };
    for (index, &mode) in order.iter().enumerate() {
        let (column, row, stride, offset) = if wide {
            (index % 2, index / 2, 48.0, 4.0)
        } else {
            (0, index, 40.0, 0.0)
        };
        let x = start.x + if column == 0 { offset } else { 76.0 };
        let rect = Rect::from_min_size(
            pos2(x, start.y + offset + row as f32 * stride),
            Vec2::splat(40.0),
        );
        let icon = tool_icon(mode, bitmap);
        let text = match mode {
            Mode::Select => t("paint.mode.select", "Select"),
            Mode::Reshape => t("paint.mode.reshape", "Reshape"),
            Mode::Brush => t("paint.mode.brush", "Brush"),
            Mode::Eraser => t("paint.mode.eraser", "Eraser"),
            Mode::Fill => t("paint.mode.fill", "Fill"),
            Mode::Text => t("paint.mode.text", "Text"),
            Mode::Line => t("paint.mode.line", "Line"),
            Mode::Oval => t("paint.mode.oval", "Circle"),
            Mode::Rectangle => t("paint.mode.rect", "Rectangle"),
        };
        let response = ui
            .interact(
                rect,
                ui.scope_id().with(("paint-mode", index)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(text);
        if response.clicked() {
            editor.set_mode(mode);
        }
        let selected = editor.mode == mode;
        if selected {
            ui.painter().rect_filled(rect, 4.0, theme.looks_secondary);
        }
        icon.paint(
            ui,
            rect.shrink(4.0),
            selected.then_some(Color32::WHITE),
            255,
        );
    }
}

fn canvas_controls(editor: &mut Editor, ui: &Ui, rect: Rect, theme: &Theme) {
    let buttons = [
        ButtonSpec::new(asset!("paint-editor/icons/zoom-out.svg"), "Zoom Out"),
        ButtonSpec::new(asset!("paint-editor/icons/zoom-reset.svg"), "Zoom Reset"),
        ButtonSpec::new(asset!("paint-editor/icons/zoom-in.svg"), "Zoom In"),
    ];
    let right = rect.right() - SMALL_BUTTON;
    let y = rect.top() + (36.0 - SMALL_BUTTON) / 2.0;
    if let Some(index) = group(
        ui,
        pos2(right - 8.0 - 3.0 * SMALL_BUTTON, y),
        &buttons,
        theme,
        false,
    ) {
        canvas::zoom(editor, index as i8 - 1);
    }
    let theme_button = ButtonSpec::new(asset!("paint-editor/icons/theme.svg"), "Change theme");
    if group(ui, pos2(right, y), &[theme_button], theme, false).is_some() {
        let dark = editor.dark.unwrap_or(theme.mode == rw_theme::Mode::Dark);
        editor.dark = Some(!dark);
    }
    let icon = asset!("paint-editor/icons/bitmap.svg");
    let text = if editor.document.is_bitmap() {
        t("paint.paintEditor.vector", "Convert to Vector")
    } else {
        t("paint.paintEditor.bitmap", "Convert to Bitmap")
    };
    let galley =
        ui.painter()
            .layout_no_wrap(text.clone(), FontId::proportional(12.0), Color32::WHITE);
    let convert = Rect::from_min_size(rect.min, vec2(galley.size().x + 44.0, 36.0));
    let response = button(
        ui,
        convert,
        &ButtonSpec::new(icon, text).enabled(editor.ready()),
        theme,
    );
    ui.painter()
        .rect_filled(convert, 5.0, theme.looks_secondary);
    icon.paint(
        ui,
        Rect::from_center_size(convert.left_center() + vec2(18.0, 0.0), Vec2::splat(20.0)),
        None,
        255,
    );
    ui.painter().galley(
        pos2(
            convert.left() + 36.0,
            convert.center().y - galley.size().y / 2.0,
        ),
        galley,
        Color32::WHITE,
    );
    if response.clicked() {
        editor.action(Action::Convert);
    }
}

fn field_y(row: Rect, wide: bool) -> f32 {
    if wide {
        row.center().y - 16.0
    } else {
        row.bottom() - 32.0
    }
}

fn color_enabled(editor: &Editor, field: ColorField) -> bool {
    editor.ready()
        && match field {
            ColorField::Fill => {
                editor.mode != Mode::Eraser
                    && (!editor.document.is_bitmap() || editor.mode != Mode::Select)
            }
            ColorField::Stroke => !matches!(editor.mode, Mode::Text | Mode::Brush | Mode::Fill),
        }
}

fn color_indicator(
    editor: &mut Editor,
    ui: &Ui,
    row: Rect,
    mut x: f32,
    field: ColorField,
    wide: bool,
    theme: &Theme,
) -> f32 {
    let enabled = color_enabled(editor, field);
    let outline = field == ColorField::Stroke;
    let title = if outline {
        t("paint.paintEditor.stroke", "Outline")
    } else {
        t("paint.paintEditor.fill", "Fill")
    };
    let y = field_y(row, wide);
    if !outline || wide {
        let w = label(
            ui,
            pos2(x, if wide { row.center().y } else { y - 8.0 }),
            &title,
            theme,
            10.0,
        );
        if wide {
            x += w + 8.0;
        }
    } else {
        label(ui, pos2(x, y - 8.0), &title, theme, 10.0);
    }
    let rect = Rect::from_min_size(pos2(x, y), vec2(48.0, 32.0));
    let swatch = Rect::from_min_size(rect.min, vec2(32.0, 32.0));
    let paint = if outline { editor.stroke } else { editor.fill };
    let mixed = if outline {
        editor.stroke_mixed
    } else {
        editor.fill_mixed
    };
    let opacity = if enabled { 1.0 } else { 0.3 };
    let id = ui.scope_id().with(if outline {
        "paint-stroke"
    } else {
        "paint-fill"
    });
    let response = ui.interact(
        rect,
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if enabled {
        response.clone().on_hover_cursor(CursorIcon::PointingHand);
    }
    ui.painter().rect_filled(rect, 4.0, theme.ui_white);
    if !mixed {
        swatch_paint(ui, swatch.shrink(1.0), paint, 3.0, opacity);
    }
    if outline && (mixed || paint.colors[0].is_some()) {
        ui.painter().rect(
            Rect::from_center_size(swatch.center(), Vec2::splat(14.0)),
            0.0,
            theme.ui_white,
            Stroke::new(1.0, Color32::from_black_alpha(64)),
            StrokeKind::Inside,
        );
    }
    if mixed {
        asset!("color-button/mixed-fill.svg").paint(
            ui,
            swatch.shrink(2.0),
            None,
            (opacity * 255.0) as u8,
        );
    } else if paint.colors[0].is_none() && paint.gradient == Gradient::Solid {
        TRANSPARENT.paint(ui, swatch.shrink(2.0), None, (opacity * 255.0) as u8);
    }
    ui.painter().rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0, theme.ui_black_transparent.gamma_multiply(opacity)),
        StrokeKind::Inside,
    );
    ui.painter().line_segment(
        [swatch.right_top(), swatch.right_bottom()],
        Stroke::new(1.0, theme.ui_black_transparent),
    );
    triangle(
        ui,
        pos2(rect.right() - 8.0, rect.center().y),
        theme.text_primary.gamma_multiply(opacity),
    );
    if enabled {
        let popup = popup(&response, theme, true);
        let popup = if editor.capture_picker == Some(field) {
            popup.open(true)
        } else {
            popup
        };
        popup.show(|ui| picker(editor, ui, field, theme));
    }
    x + 48.0
}

fn swatch_paint(ui: &Ui, rect: Rect, paint: Paint, radius: f32, opacity: f32) {
    let color = |index: usize| {
        paint.colors[index]
            .unwrap_or(Color32::TRANSPARENT)
            .gamma_multiply(opacity)
    };
    if paint.gradient == Gradient::Solid {
        ui.painter().rect_filled(rect, radius, color(0));
        return;
    }
    let strip_count = 24;
    if paint.gradient == Gradient::Radial {
        ui.painter().rect_filled(rect, radius, color(1));
        let painter = ui.painter().with_clip_rect(rect);
        for i in (1..=strip_count).rev() {
            let t = i as f32 / strip_count as f32;
            painter.circle_filled(
                rect.center(),
                rect.width().min(rect.height()) * t * 0.5,
                mix(color(0), color(1), t),
            );
        }
    } else {
        for i in 0..strip_count {
            let a = i as f32 / strip_count as f32;
            let b = (i + 1) as f32 / strip_count as f32;
            let strip = if paint.gradient == Gradient::Horizontal {
                Rect::from_x_y_ranges(
                    rect.left() + a * rect.width()..=rect.left() + b * rect.width(),
                    rect.y_range(),
                )
            } else {
                Rect::from_x_y_ranges(
                    rect.x_range(),
                    rect.top() + a * rect.height()..=rect.top() + b * rect.height(),
                )
            };
            ui.painter()
                .rect_filled(strip, 0.0, mix(color(0), color(1), (a + b) / 2.0));
        }
    }
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let a = a.to_array();
    let b = b.to_array();
    let [r, g, b, alpha] = std::array::from_fn(|i| {
        (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round() as u8
    });
    Color32::from_rgba_premultiplied(r, g, b, alpha)
}

fn picker(editor: &mut Editor, ui: &mut Ui, field: ColorField, theme: &Theme) {
    let mut paint = if field == ColorField::Fill {
        editor.fill
    } else {
        editor.stroke
    };
    let id = ui.scope_id().with("gradient-stop");
    let mut stop = ui
        .ctx()
        .data(|data| data.get_temp::<usize>(id).unwrap_or(0));
    let left = ui.cursor().min.x + 8.0;
    let top = ui.cursor().min.y + 8.0;
    let mut y = top;
    for (i, (kind, icon, title)) in [
        (
            Gradient::Solid,
            asset!("color-picker/icons/fill-solid-enabled.svg"),
            "Solid",
        ),
        (
            Gradient::Horizontal,
            asset!("color-picker/icons/fill-horz-gradient-enabled.svg"),
            "Horizontal gradient",
        ),
        (
            Gradient::Vertical,
            asset!("color-picker/icons/fill-vert-gradient-enabled.svg"),
            "Vertical gradient",
        ),
        (
            Gradient::Radial,
            asset!("color-picker/icons/fill-radial-enabled.svg"),
            "Radial gradient",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = Rect::from_min_size(pos2(left + 12.0 + i as f32 * 33.0, y), Vec2::splat(25.0));
        icon.paint(
            ui,
            rect,
            None,
            if paint.gradient == kind { 255 } else { 128 },
        );
        if button(ui, rect, &ButtonSpec::new(icon, title), theme)
            .on_hover_text(title)
            .clicked()
        {
            if paint.gradient == Gradient::Solid
                && kind != Gradient::Solid
                && paint.colors[1].is_none()
            {
                paint.colors[1] = Some(secondary_color(paint.colors[0]));
            }
            paint.gradient = kind;
            if kind == Gradient::Solid {
                stop = 0;
            }
        }
    }
    y += 36.0;
    if paint.gradient != Gradient::Solid {
        for (i, x) in [left + 26.0, left + 90.0].into_iter().enumerate() {
            let rect = Rect::from_min_size(pos2(x, y), Vec2::splat(32.0));
            swatch_paint(ui, rect, Paint::solid(paint.colors[i]), 4.0, 1.0);
            ui.painter().rect_stroke(
                rect,
                4.0,
                Stroke::new(
                    1.0,
                    if stop == i {
                        theme.looks_secondary
                    } else {
                        theme.ui_black_transparent
                    },
                ),
                StrokeKind::Inside,
            );
            if paint.colors[i].is_none() {
                TRANSPARENT.paint(ui, rect.shrink(2.0), None, 255);
            }
            if ui.interact(rect, id.with(i), Sense::click()).clicked() {
                stop = i;
            }
        }
        let swap = asset!("color-picker/icons/swap.svg");
        let rect = Rect::from_min_size(pos2(left + 62.0, y + 4.0), Vec2::splat(24.0));
        swap.paint(ui, rect, None, 255);
        if button(ui, rect, &ButtonSpec::new(swap, "Swap colors"), theme)
            .on_hover_text("Swap colors")
            .clicked()
        {
            paint.colors.swap(0, 1);
        }
        y += 43.0;
    }
    let active = paint.colors[stop].unwrap_or(Color32::BLACK);
    let mut hsv = egui::ecolor::HsvaGamma::from(active);
    let saved_hue = id.with(("hue", field == ColorField::Stroke, stop));
    let two_dimensional = editor.addon_settings.as_deref().is_some_and(|settings| settings.enabled("2d-color-picker"));
    if hsv.s == 0.0 {
        hsv.h = ui
            .ctx()
            .data(|data| data.get_temp::<f32>(saved_hue).unwrap_or(hsv.h));
    }
    for (i, title) in [
        t("paint.paintEditor.hue", "Color"),
        t("paint.paintEditor.saturation", "Saturation"),
        t("paint.paintEditor.brightness", "Brightness"),
        t("tw.paint.alpha", "Opacity"),
    ]
    .into_iter()
    .enumerate()
    {
        if two_dimensional && matches!(i, 1 | 2) {
            if i == 1 {
                let title = rw_i18n::addon_msg_or("2d-color-picker/shade", "Shade");
                let width = label(ui, pos2(left, y), title, theme, 10.4);
                label(ui, pos2(left + width + 10.0, y), &format!("{:.0}, {:.0}", hsv.s * 100.0, hsv.v * 100.0), theme, 10.4);
                let rect = Rect::from_min_size(pos2(left, y + 14.0), Vec2::splat(150.0));
                if shade_picker(ui, rect, id.with("shade"), &mut hsv) {
                    paint.colors[stop] = Some(Color32::from(hsv));
                }
                y += 172.0;
            }
            continue;
        }
        let value = [hsv.h, hsv.s, hsv.v, hsv.a][i];
        let width = label(ui, pos2(left, y), &title, theme, 10.4);
        label(
            ui,
            pos2(left + width + 4.0, y),
            &format!("{}", (value * 100.0).round()),
            theme,
            10.4,
        );
        y += 12.0;
        let rect = Rect::from_min_size(pos2(left, y), vec2(150.0, 22.0));
        let response = ui
            .interact(rect, id.with(("slider", i)), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::PointingHand);
        let gradient = |value| {
            let mut next = hsv;
            match i {
                0 => {
                    next.h = value;
                    next.s = 1.0;
                    next.v = 1.0;
                }
                1 => next.s = value,
                2 => next.v = value,
                _ => next.a = value,
            }
            if i < 3 {
                next.a = 1.0;
            }
            Color32::from(next)
        };
        let mut mesh = egui::Mesh::default();
        const STEPS: usize = 36;
        for step in 0..=STEPS {
            let t = step as f32 / STEPS as f32;
            let x = rect.left() + rect.width() * t;
            let to_edge = (x - rect.left()).min(rect.right() - x);
            let dx = (11.0 - to_edge).max(0.0);
            let inset = 11.0 - (121.0 - dx * dx).max(0.0).sqrt();
            let color = gradient(t);
            mesh.colored_vertex(pos2(x, rect.top() + inset), color);
            mesh.colored_vertex(pos2(x, rect.bottom() - inset), color);
            if step > 0 {
                let i = (2 * step) as u32;
                mesh.add_triangle(i - 2, i, i - 1);
                mesh.add_triangle(i - 1, i, i + 1);
            }
        }
        ui.painter().add(mesh);
        let handle = pos2(
            rect.left() + 13.0 + value * (rect.width() - 26.0),
            rect.center().y,
        );
        ui.painter()
            .circle_filled(handle, 17.0, Color32::from_black_alpha(38));
        ui.painter().circle_filled(handle, 13.0, Color32::WHITE);
        if (response.clicked() || response.dragged() || response.is_pointer_button_down_on())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let value = ((pointer.x - rect.left() - 13.0) / (rect.width() - 26.0)).clamp(0.0, 1.0);
            match i {
                0 => hsv.h = value,
                1 => hsv.s = value,
                2 => hsv.v = value,
                _ => hsv.a = value,
            }
            paint.colors[stop] = Some(Color32::from(hsv));
            ui.ctx().data_mut(|data| data.insert_temp(saved_hue, hsv.h));
        }
        y += 38.0;
    }
    dashed(
        ui.painter(),
        pos2(left, y - 4.0),
        pos2(left + 150.0, y - 4.0),
        theme,
    );
    for (i, (icon, title)) in [
        (TRANSPARENT, "No fill"),
        (asset!("color-picker/icons/eye-dropper.svg"), "Eyedropper"),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = Rect::from_min_size(pos2(left + i as f32 * 34.0, y + 6.0), Vec2::splat(26.0));
        ui.painter().rect_stroke(
            rect,
            4.0,
            Stroke::new(1.0, theme.ui_black_transparent),
            StrokeKind::Inside,
        );
        icon.paint(ui, rect.shrink(1.0), None, 255);
        if button(ui, rect, &ButtonSpec::new(icon, title), theme)
            .on_hover_text(title)
            .clicked()
        {
            if i == 0 {
                paint.colors[stop] = None;
            } else {
                editor.eyedropper = Some((field, stop));
                ui.close();
            }
        }
    }
    let hex_id = id.with(("hex", stop));
    let mut hex = if ui.memory(|memory| memory.focused()) == Some(hex_id) {
        ui.ctx().data(|data| {
            data.get_temp::<String>(hex_id)
                .unwrap_or_else(|| color_css(active))
        })
    } else {
        color_css(active)
    };
    let rect = Rect::from_min_size(pos2(left + 70.0, y + 3.0), vec2(80.0, 32.0));
    let response = input(ui, rect, hex_id, &mut hex, theme, true);
    if response.changed() {
        ui.ctx()
            .data_mut(|data| data.insert_temp(hex_id, hex.clone()));
        if let Ok(color) = hex.parse::<svgtypes::Color>() {
            paint.colors[stop] = Some(Color32::from_rgba_unmultiplied(
                color.red,
                color.green,
                color.blue,
                color.alpha,
            ));
        }
    }
    ui.ctx().data_mut(|data| data.insert_temp(id, stop));
    ui.allocate_rect(
        Rect::from_min_max(ui.cursor().min, pos2(left + 158.0, y + 43.0)),
        Sense::hover(),
    );
    let previous = if field == ColorField::Fill {
        editor.fill
    } else {
        editor.stroke
    };
    if previous != paint {
        editor.style(field, paint);
    }
}

fn shade_picker(ui: &Ui, rect: Rect, id: egui::Id, hsv: &mut egui::ecolor::HsvaGamma) -> bool {
    let response = ui.interact(rect, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().rect_filled(rect, 8, Color32::from(egui::ecolor::HsvaGamma { h: hsv.h, s: 1.0, v: 1.0, a: 1.0 }));
    rw_addons::paint::shade_gradient().paint_at(ui, rect);
    let mut changed = false;
    if (response.is_pointer_button_down_on() || response.clicked() || response.drag_stopped())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let limit = |pos: Pos2| pos.clamp(rect.min, rect.max);
        let mut value = limit(pointer);
        if let Some(origin) = ui.input(|input| input.modifiers.shift.then(|| input.pointer.press_origin()).flatten()) {
            let origin = limit(origin);
            let delta = value - origin;
            if delta.x.abs() > delta.y.abs() { value.y = origin.y; } else { value.x = origin.x; }
        }
        hsv.s = (value.x - rect.left()) / rect.width();
        hsv.v = 1.0 - (value.y - rect.top()) / rect.height();
        changed = true;
    }
    let handle = pos2(rect.left() + hsv.s * rect.width(), rect.bottom() - hsv.v * rect.height());
    ui.painter().circle_filled(handle, 11.0, Color32::from_black_alpha(38));
    ui.painter().circle_filled(handle, 8.0, Color32::WHITE);
    changed
}

fn secondary_color(first: Option<Color32>) -> Color32 {
    let Some(first) = first.filter(|color| color.a() != 0) else {
        return Color32::from_rgb(153, 102, 255);
    };
    let mut hsv = egui::ecolor::HsvaGamma::from(first);
    let desaturated = hsv.s <= 0.15;
    if desaturated || hsv.v <= 0.4 {
        hsv.v = if hsv.v < 0.55 { 1.0 } else { 0.1 };
    }
    if !desaturated {
        hsv.h = (hsv.h - 0.2).rem_euclid(1.0);
    }
    Color32::from(hsv)
}

fn input_frame(ui: &Ui, rect: Rect, id: Id, theme: &Theme) {
    let focused = ui.memory(|memory| memory.focused()) == Some(id);
    if focused {
        ui.painter()
            .rect_filled(rect.expand(4.0), 20.0, theme.looks_transparent);
    }
    ui.painter().rect(
        rect,
        16.0,
        theme.ui_white,
        Stroke::new(
            1.0,
            if focused || ui.rect_contains_pointer(rect) {
                theme.looks_secondary
            } else {
                theme.ui_black_transparent
            },
        ),
        StrokeKind::Inside,
    );
}

fn input(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    value: &mut String,
    theme: &Theme,
    centered: bool,
) -> Response {
    input_frame(ui, rect, id, theme);
    let margin = if centered { 4.0 } else { 12.0 };
    let rect = rect.shrink2(vec2(margin, 0.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.add_sized(
        rect.size(),
        egui::TextEdit::singleline(value)
            .id(id)
            .frame(egui::Frame::NONE)
            .font(FontId::proportional(12.0))
            .text_color(theme.text_primary)
            .margin(egui::Margin::ZERO)
            .align(if centered {
                Align2::CENTER_CENTER
            } else {
                Align2::LEFT_CENTER
            }),
    )
}

fn number(
    ui: &mut Ui,
    rect: Rect,
    key: &str,
    value: f64,
    minimum: f64,
    enabled: bool,
    theme: &Theme,
) -> Option<f64> {
    let id = ui.scope_id().with(key);
    if !enabled {
        ui.painter().rect(
            rect,
            16.0,
            theme.ui_white,
            Stroke::new(1.0, theme.ui_black_transparent.gamma_multiply(0.3)),
            StrokeKind::Inside,
        );
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            format!("{value:.0}"),
            FontId::proportional(12.0),
            theme.text_primary.gamma_multiply(0.3),
        );
        return None;
    }
    let mut text = if ui.memory(|memory| memory.focused()) == Some(id) {
        ui.ctx().data(|data| {
            data.get_temp::<String>(id)
                .unwrap_or_else(|| format!("{value:.0}"))
        })
    } else {
        format!("{value:.0}")
    };
    let response = input(ui, rect, id, &mut text, theme, true);
    if response.changed() {
        ui.ctx().data_mut(|data| data.insert_temp(id, text.clone()));
        return text
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .map(|value| value.clamp(minimum, 100.0));
    }
    None
}

fn label(ui: &Ui, center_left: Pos2, text: &str, theme: &Theme, size: f32) -> f32 {
    ui.painter()
        .text(
            center_left,
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(size),
            theme.text_primary,
        )
        .width()
}

fn divider(ui: &Ui, row: Rect, x: f32, theme: &Theme) -> f32 {
    dashed(
        ui.painter(),
        pos2(x + 8.5, row.top()),
        pos2(x + 8.5, row.bottom()),
        theme,
    );
    x + 17.0
}

fn dashed(painter: &egui::Painter, from: Pos2, to: Pos2, theme: &Theme) {
    let distance = from.distance(to);
    if distance <= 0.0 {
        return;
    }
    let direction = (to - from) / distance;
    let mut d = 0.0;
    while d < distance {
        painter.line_segment(
            [
                from + direction * d,
                from + direction * (d + 3.0).min(distance),
            ],
            Stroke::new(1.0, theme.ui_black_transparent),
        );
        d += 5.0;
    }
}

fn dropdown(ui: &Ui, rect: Rect, key: &str, title: &str, theme: &Theme) -> Response {
    let response = ui
        .interact(rect, ui.scope_id().with(key), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().rect_stroke(
        rect,
        5.0,
        Stroke::new(1.0, theme.ui_black_transparent),
        StrokeKind::Inside,
    );
    label(ui, rect.left_center() + vec2(8.0, 0.0), title, theme, 12.8);
    CARET.paint(
        ui,
        Rect::from_center_size(rect.right_center() - vec2(12.0, 0.0), Vec2::splat(8.0)),
        Some(theme.looks_secondary),
        255,
    );
    response
}

fn triangle(ui: &Ui, pos: Pos2, color: Color32) {
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            pos + vec2(-3.0, -1.5),
            pos + vec2(3.0, -1.5),
            pos + vec2(0.0, 1.5),
        ],
        color,
        Stroke::NONE,
    ));
}

fn popup<'a>(response: &Response, theme: &Theme, keep_open: bool) -> egui::Popup<'a> {
    let frame = egui::Frame::new()
        .inner_margin(4)
        .corner_radius(CornerRadius::same(4))
        .fill(theme.ui_white)
        .stroke(Stroke::new(1.0, theme.ui_black_transparent))
        .shadow(egui::Shadow {
            offset: [0, 0],
            blur: 8,
            spread: 1,
            color: theme.ui_black_transparent,
        });
    egui::Popup::menu(response)
        .frame(frame)
        .close_behavior(if keep_open {
            egui::PopupCloseBehavior::CloseOnClickOutside
        } else {
            egui::PopupCloseBehavior::CloseOnClick
        })
}

fn menu_item(ui: &mut Ui, title: &str, icon: Option<Icon>, enabled: bool, theme: &Theme) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        vec2(136.0, 36.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if response.hovered() && enabled {
        ui.painter().rect_filled(rect, 0.0, theme.looks_transparent);
    }
    let mut left = rect.left() + 8.0;
    if let Some(icon) = icon {
        icon.paint(
            ui,
            Rect::from_center_size(pos2(left + 10.0, rect.center().y), Vec2::splat(20.0)),
            Some(theme.looks_secondary),
            if enabled { 255 } else { 128 },
        );
        left += 28.0;
    }
    ui.painter().text(
        pos2(left, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(12.8),
        theme
            .text_primary
            .gamma_multiply(if enabled { 1.0 } else { 0.5 }),
    );
    response.clicked() && enabled
}
