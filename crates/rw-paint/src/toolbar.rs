use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind,
    Ui, Vec2,
    ecolor::{Hsva, hsv_from_rgb, rgb_from_hsv},
    pos2, vec2,
};
use rw_i18n::t;
use rw_theme::{
    TextInput, Theme,
    text::{self, TextStyle},
};

use crate::{
    canvas,
    editor::{Action, ColorField, Editor, Mode},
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

const LABELED_HEIGHT: f32 = 46.0;
const OPTIONS_HEIGHT: f32 = 48.0;
const SMALL_BUTTON: f32 = 32.1875;
pub(crate) const FORMAT_ROW_DELTA: f32 = LABELED_HEIGHT - (SMALL_BUTTON + 1.0);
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
    if area.width() <= 1.0 || area.height() <= 0.0 {
        return;
    }
    ui.allocate_rect(area, Sense::hover());
    // Preserve the 1px left detail-area border painted by rw-gui::asset_list.
    let content = Rect::from_min_max(pos2(area.left() + 1.0, area.top()), area.max);
    let wide_modes = ui.ctx().content_rect().width() > 1256.0;
    let wide_fixed = ui.ctx().content_rect().width() >= 1274.0;
    let pad = if wide_modes { 12.0 } else { 4.0 };
    let editor_rect = content.shrink2(vec2(pad, 12.0));
    let mut body = ui.new_child(egui::UiBuilder::new().max_rect(editor_rect));
    body.set_clip_rect(content);
    body.spacing_mut().item_spacing = Vec2::ZERO;
    body.painter().rect_filled(content, 0.0, theme.ui_white);
    let fixed_height = if editor.document.is_bitmap() {
        SMALL_BUTTON + 1.0
    } else {
        LABELED_HEIGHT
    };
    let first = Rect::from_min_size(editor_rect.min, vec2(editor_rect.width(), fixed_height));
    let second = Rect::from_min_size(
        first.left_bottom() + vec2(0.0, 8.0),
        vec2(editor_rect.width(), OPTIONS_HEIGHT),
    );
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
    let height = SMALL_BUTTON + 1.0;
    let mut cursor_x = start.x;
    for (index, spec) in buttons.iter().enumerate() {
        let is_first = index == 0;
        let is_last = index + 1 == buttons.len();
        let width = if is_first {
            SMALL_BUTTON + 1.0
        } else {
            SMALL_BUTTON
        };
        let rect = Rect::from_min_size(pos2(cursor_x, start.y), vec2(width, height));
        let response = button(ui, rect, spec, theme).on_hover_text(&spec.label);
        let border_alpha = if spec.enabled { 1.0 } else { 0.5 };
        let border = Stroke::new(1.0, theme.ui_black_transparent.gamma_multiply(border_alpha));
        let corner = CornerRadius {
            nw: if is_first { 4 } else { 0 },
            sw: if is_first { 4 } else { 0 },
            ne: if is_last { 4 } else { 0 },
            se: if is_last { 4 } else { 0 },
        };
        if is_first && is_last {
            ui.painter()
                .rect_stroke(rect, corner, border, StrokeKind::Inside);
        } else {
            // Paint each button's own outer edges so disabled buttons fade their border too.
            let x0 = rect.left() + 0.5;
            let x1 = rect.right() - 0.5;
            let y0 = rect.top() + 0.5;
            let y1 = rect.bottom() - 0.5;
            if is_first {
                let left_clip = Rect::from_min_max(
                    pos2(rect.left(), rect.top()),
                    pos2(rect.right() - 1.0, rect.bottom()),
                );
                ui.painter()
                    .with_clip_rect(left_clip)
                    .rect_stroke(rect, corner, border, StrokeKind::Inside);
                let next_enabled = buttons.get(index + 1).is_some_and(|next| next.enabled);
                let div_alpha = if spec.enabled || next_enabled { 1.0 } else { 0.5 };
                ui.painter().line_segment(
                    [pos2(x1, rect.top()), pos2(x1, rect.bottom())],
                    Stroke::new(1.0, theme.ui_black_transparent.gamma_multiply(div_alpha)),
                );
            } else if is_last {
                let right_clip = Rect::from_min_max(
                    pos2(rect.left() + 1.0, rect.top()),
                    pos2(rect.right(), rect.bottom()),
                );
                ui.painter()
                    .with_clip_rect(right_clip)
                    .rect_stroke(rect, corner, border, StrokeKind::Inside);
                ui.painter()
                    .line_segment([pos2(rect.left(), y0), pos2(rect.left() + 1.0, y0)], border);
                ui.painter()
                    .line_segment([pos2(rect.left(), y1), pos2(rect.left() + 1.0, y1)], border);
            } else {
                ui.painter()
                    .line_segment([pos2(rect.left(), y0), pos2(rect.right(), y0)], border);
                ui.painter()
                    .line_segment([pos2(rect.left(), y1), pos2(rect.right(), y1)], border);
                let next_enabled = buttons.get(index + 1).is_some_and(|next| next.enabled);
                let div_alpha = if spec.enabled || next_enabled { 1.0 } else { 0.5 };
                ui.painter().line_segment(
                    [pos2(x1, rect.top()), pos2(x1, rect.bottom())],
                    Stroke::new(1.0, theme.ui_black_transparent.gamma_multiply(div_alpha)),
                );
                let _ = x0;
            }
        }
        let icon_left = rect.left() + if is_first { 6.59375 } else { 5.59375 };
        spec.icon.paint(
            ui,
            Rect::from_min_size(pos2(icon_left, rect.center().y - 10.0), Vec2::splat(20.0)),
            recolor.then_some(theme.looks_secondary),
            if spec.enabled { 255 } else { 128 },
        );
        if response.clicked() && spec.enabled {
            clicked = Some(index);
        }
        cursor_x += width;
    }
    clicked
}

fn labeled(ui: &Ui, start: Pos2, spec: &ButtonSpec, theme: &Theme, recolor: bool) -> (f32, bool) {
    let style = TextStyle::gui(10.0).line_height(12.0);
    let width = (text::measure(ui.ctx(), &spec.label, style).x + 10.4).max(48.0);
    let rect = Rect::from_min_size(start, vec2(width, LABELED_HEIGHT));
    let response = button(ui, rect, spec, theme).on_hover_text(&spec.label);
    let alpha = if spec.enabled { 255 } else { 128 };
    spec.icon.paint(
        ui,
        Rect::from_center_size(pos2(rect.center().x, rect.top() + 16.0), Vec2::splat(24.0)),
        recolor.then_some(theme.looks_secondary),
        alpha,
    );
    text::paint_aligned(
        ui.painter(),
        pos2(rect.center().x, rect.top() + 36.0),
        Align2::CENTER_CENTER,
        &spec.label,
        style,
        theme.text_primary.gamma_multiply(f32::from(alpha) / 255.0),
    );
    (width, response.clicked() && spec.enabled)
}

fn fixed(editor: &mut Editor, ui: &mut Ui, row: Rect, theme: &Theme, wide: bool) {
    let mut x = row.left();
    if wide {
        x += bold_label(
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
    }
    x += 144.0;
    let undo = ButtonSpec::new(UNDO, t("paint.paintEditor.undo", "Undo"))
        .enabled(editor.can(Action::Undo));
    let redo = ButtonSpec::new(REDO, t("paint.paintEditor.redo", "Redo"))
        .enabled(editor.can(Action::Redo));
    if let Some(index) = group(
        ui,
        pos2(x, row.center().y - (SMALL_BUTTON + 1.0) / 2.0),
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
    x += SMALL_BUTTON * 2.0 + 9.0;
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
        // Fill has mod-margin-after (8px) plus the adjacent InputGroup margin-left (8px).
        x += 16.0;
        x = color_indicator(editor, ui, row, x, ColorField::Stroke, wide, theme);
        x += 8.0;
        let rect = Rect::from_min_size(pos2(x, field_y(row, wide)), vec2(64.0, 32.0));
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
        x += 64.0;
    } else {
        // Bitmap fill still has mod-margin-after (8px) inside the dashed InputGroup.
        x += 8.0;
    }
    x = divider(ui, row, x, theme);
    let center = row.center().y - 16.0;
    let labeled_top = row.top() + 1.0;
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
                    x = mode_divider(ui, row, x, theme);
                }
                let enabled = if matches!(action, Action::Copy | Action::Delete) {
                    editor.ready()
                } else {
                    editor.can(action)
                };
                let (width, chosen) = labeled(
                    ui,
                    pos2(x, labeled_top),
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
                    x = mode_divider(ui, row, x, theme);
                }
                let enabled = if matches!(action, Action::Delete) {
                    editor.ready()
                } else {
                    editor.can(action)
                };
                let spec = ButtonSpec::new(icon, label).enabled(enabled);
                let (width, chosen) = labeled(ui, pos2(x, labeled_top), &spec, theme, true);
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
                Rect::from_min_size(pos2(x, center - 1.5), Vec2::splat(32.0)),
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
                Rect::from_min_size(pos2(x + 40.0, center), vec2(64.0, 32.0)),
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
                let (width, chosen) = labeled(ui, pos2(x, labeled_top), &spec, theme, false);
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
            let title = crate::fonts::display_name(&editor.font, &editor.project_fonts).to_owned();
            let button_style = costume_font_style(&editor.font, 12.8);
            let response = dropdown_styled(
                ui,
                Rect::from_min_size(pos2(x, center), vec2(136.0, 32.0)),
                "paint-font",
                &title,
                button_style,
                theme,
            );
            let mut hovered_font: Option<String> = None;
            let shown = popup(&response, theme, false).show(|ui| {
                editor.begin_font_preview();
                let mut chosen = None;
                egui::ScrollArea::vertical()
                    .max_height(288.0)
                    .show(ui, |ui| {
                        for font in rw_theme::text::CostumeFont::ALL {
                            let label = crate::fonts::display_name(font.name(), &editor.project_fonts);
                            let style = TextStyle::new(rw_theme::text::Font::Costume(font), 16.0);
                            let (clicked, hovered) =
                                font_menu_row(ui, label, theme, style);
                            if hovered {
                                hovered_font = Some(font.name().to_owned());
                            }
                            if clicked {
                                chosen = Some(font.name().to_owned());
                            }
                        }
                        for (label, family) in crate::fonts::CJK_FAMILIES {
                            let (clicked, hovered) =
                                font_menu_row(ui, label, theme, TextStyle::gui(16.0));
                            if hovered {
                                hovered_font = Some(family.to_owned());
                            }
                            if clicked {
                                chosen = Some(family.to_owned());
                            }
                        }
                        for (name, family) in &editor.project_fonts.options {
                            let (clicked, hovered) =
                                font_menu_row(ui, name, theme, TextStyle::gui(16.0));
                            if hovered {
                                hovered_font = Some(family.clone());
                            }
                            if clicked {
                                chosen = Some(family.clone());
                            }
                        }
                    });
                chosen
            });
            if let Some(popup) = shown {
                if let Some(font) = popup.inner {
                    editor.commit_font(&font);
                } else if let Some(font) = hovered_font {
                    editor.preview_font(&font);
                }
            } else if editor.font_preview.is_some() {
                editor.cancel_font_preview();
            }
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
    let right = rect.right() - 3.0 * SMALL_BUTTON - 1.0;
    let y = rect.top() + (36.0 - SMALL_BUTTON - 1.0) / 2.0;
    if let Some(index) = group(ui, pos2(right, y), &buttons, theme, false) {
        canvas::zoom(editor, index as i8 - 1);
    }
    let theme_button = ButtonSpec::new(asset!("paint-editor/icons/theme.svg"), "Change theme");
    if group(
        ui,
        pos2(right - 9.0 - SMALL_BUTTON, y),
        &[theme_button],
        theme,
        false,
    )
    .is_some()
    {
        let dark = editor.dark.unwrap_or(theme.mode == rw_theme::Mode::Dark);
        editor.dark = Some(!dark);
    }
    let icon = asset!("paint-editor/icons/bitmap.svg");
    let text = if editor.document.is_bitmap() {
        t("paint.paintEditor.vector", "Convert to Vector")
    } else {
        t("paint.paintEditor.bitmap", "Convert to Bitmap")
    };
    let style = TextStyle::gui(12.0).bold().line_height(20.0);
    let convert = Rect::from_min_size(
        rect.min,
        vec2(text::measure(ui.ctx(), &text, style).x + 44.0, 36.0),
    );
    let response = button(
        ui,
        convert,
        &ButtonSpec::new(icon, &text).enabled(editor.ready()),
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
    text::paint_aligned(
        ui.painter(),
        convert.left_center() + vec2(36.0, 0.0),
        Align2::LEFT_CENTER,
        &text,
        style,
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
            ColorField::Fill => editor.mode != Mode::Line || editor.document.is_bitmap(),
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
    let group_left = x;
    let y = field_y(row, wide);
    if !outline || wide {
        let w = bold_label(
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
        swatch_paint(
            ui,
            swatch,
            paint,
            CornerRadius {
                nw: 4,
                sw: 4,
                ne: 0,
                se: 0,
            },
            opacity,
        );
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
        [
            pos2(swatch.right() - 0.5, swatch.top() + 1.0),
            pos2(swatch.right() - 0.5, swatch.bottom() - 1.0),
        ],
        Stroke::new(1.0, theme.ui_black_transparent.gamma_multiply(opacity)),
    );
    triangle(
        ui,
        pos2(rect.right() - 8.0, rect.center().y),
        theme.text_primary.gamma_multiply(opacity),
    );
    if enabled {
        let anchor = pos2((group_left + rect.right()) / 2.0, rect.bottom());
        let popup = popup(&response, theme, true)
            .anchor(egui::Rect::from_min_max(anchor, anchor))
            .align(egui::RectAlign::BOTTOM)
            .gap(11.0)
            .width(166.0);
        let popup = if editor.capture_picker == Some(field) {
            popup.open(true)
        } else {
            popup
        };
        popup.show(|ui| picker(editor, ui, field, theme));
    }
    x + 48.0
}

fn swatch_paint(ui: &Ui, rect: Rect, paint: Paint, radius: CornerRadius, opacity: f32) {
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
    ui.set_width(166.0);
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let border_color = composite_over(theme.ui_black_transparent, theme.ui_white);
    let tip = pos2(left + 75.0, top - 13.0);
    // Overlap the popover top border by 1px with white fill so there is no seam at the base.
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            tip - vec2(7.0, -1.0),
            tip - vec2(0.0, 7.0),
            tip + vec2(7.0, 1.0),
        ],
        theme.ui_white,
        Stroke::NONE,
    ));
    ui.painter().line_segment(
        [tip - vec2(7.0, 0.0), tip - vec2(0.0, 7.0)],
        Stroke::new(1.0, border_color),
    );
    ui.painter().line_segment(
        [tip - vec2(0.0, 7.0), tip + vec2(7.0, 0.0)],
        Stroke::new(1.0, border_color),
    );
    let mut y = top;
    let inactive_gradient = desaturate(theme.looks_secondary);
    if !matches!(editor.mode, Mode::Brush | Mode::Eraser)
        && !(editor.mode == Mode::Line && editor.document.is_bitmap())
    {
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
            let rect =
                Rect::from_min_size(pos2(left + 23.0 + i as f32 * 28.0, y), Vec2::splat(20.0));
            icon.paint(
                ui,
                rect,
                Some(if paint.gradient == kind {
                    theme.looks_secondary
                } else {
                    inactive_gradient
                }),
                255,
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
        ui.painter().hline(
            left..=left + 150.0,
            y + 28.5,
            Stroke::new(1.0, theme.ui_black_transparent),
        );
        y += 37.0;
        if paint.gradient != Gradient::Solid {
            for (i, x) in [left + 26.0, left + 90.0].into_iter().enumerate() {
                let rect = Rect::from_min_size(pos2(x, y), Vec2::splat(32.0));
                if stop == i {
                    ui.painter()
                        .rect_filled(rect.expand(3.0), 7.0, theme.looks_transparent);
                }
                swatch_paint(ui, rect, Paint::solid(paint.colors[i]), CornerRadius::same(4), 1.0);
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
            swap.paint(ui, rect, Some(theme.looks_secondary), 255);
            if button(ui, rect, &ButtonSpec::new(swap, "Swap colors"), theme)
                .on_hover_text("Swap colors")
                .clicked()
            {
                paint.colors.swap(0, 1);
            }
            y += 43.0;
        }
    }
    let two_dimensional = editor
        .addon_settings
        .as_deref()
        .is_some_and(|settings| settings.enabled("2d-color-picker"));
    let state_id = id.with(("hsv-state", field == ColorField::Stroke, stop));
    let mut hsv = ui
        .ctx()
        .data(|data| data.get_temp::<(Option<Color32>, Hsva)>(state_id))
        .filter(|(stored, _)| *stored == paint.colors[stop])
        .map(|(_, hsv)| hsv)
        .unwrap_or_else(|| initial_picker_hsv(paint.colors[stop]));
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
                    if hsv.a == 0.0 {
                        hsv.a = 1.0;
                    }
                    paint.colors[stop] = Some(picker_color(hsv));
                }
                y += 172.0;
            }
            continue;
        }
        let value = [hsv.h, hsv.s, hsv.v, hsv.a][i];
        let width = bold_label(ui, pos2(left, y + 9.0), &title, theme, 10.4);
        let readout = Rect::from_min_size(pos2(left + width + 10.0, y), vec2(54.0, 18.0));
        let readout_id = id.with(("readout", i));
        let formatted = format!("{:.1}", value * 100.0);
        let formatted = formatted.trim_end_matches(".0");
        let mut draft = ui
            .ctx()
            .data(|data| data.get_temp::<String>(readout_id))
            .filter(|_| ui.memory(|memory| memory.has_focus(readout_id)))
            .unwrap_or_else(|| formatted.to_owned());
        ui.painter().rect_stroke(
            readout,
            9.0,
            Stroke::new(1.0, theme.ui_black_transparent),
            StrokeKind::Inside,
        );
        let mut readout_ui = ui.new_child(egui::UiBuilder::new().max_rect(readout));
        if readout_ui
            .add(
                TextInput::unframed(
                    &mut draft,
                    readout.translate(vec2(0.0, -0.5)),
                    TextStyle::gui(10.4).bold(),
                    theme.text_primary,
                )
                .centered(true)
                .id(readout_id),
            )
            .changed()
        {
            ui.ctx()
                .data_mut(|data| data.insert_temp(readout_id, draft.clone()));
            if let Ok(next) = draft.parse::<f32>()
                && next.is_finite()
            {
                apply_slider_value(&mut hsv, i, (next / 100.0).clamp(0.0, 1.0), &mut paint.colors[stop]);
            }
        }
        let rect = Rect::from_min_size(pos2(left, y + 26.0), vec2(150.0, 22.0));
        let response = ui
            .interact(rect, id.with(("slider", i)), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::PointingHand);
        if i == 3 {
            alpha_checker(ui, rect);
        }
        paint_slider_track(ui, rect, hsv, i);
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
            apply_slider_value(&mut hsv, i, value, &mut paint.colors[stop]);
        }
        y += 64.0;
    }
    let hex_y = y - 4.0;
    let show_transparent = !(editor.document.is_bitmap()
        && matches!(
            editor.mode,
            Mode::Line | Mode::Rectangle | Mode::Oval | Mode::Text
        ));
    for (i, (icon, title, visible, active_swatch)) in [
        (
            TRANSPARENT,
            "No fill",
            show_transparent,
            paint.colors[stop].is_none(),
        ),
        (
            asset!("color-picker/icons/eye-dropper.svg"),
            "Eyedropper",
            true,
            editor.eyedropper == Some((field, stop)),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        if !visible {
            continue;
        }
        let rect = Rect::from_min_size(
            pos2(left + i as f32 * 124.0, hex_y + 48.0),
            Vec2::splat(26.0),
        );
        if active_swatch {
            ui.painter()
                .rect_filled(rect.expand(3.0), 7.0, theme.looks_transparent);
        }
        ui.painter().rect_stroke(
            rect,
            4.0,
            Stroke::new(
                1.0,
                if active_swatch {
                    theme.looks_secondary
                } else {
                    theme.ui_black_transparent
                },
            ),
            StrokeKind::Inside,
        );
        icon.paint(ui, rect.shrink(1.0), None, 255);
        if button(ui, rect, &ButtonSpec::new(icon, title), theme)
            .on_hover_text(title)
            .clicked()
        {
            if i == 0 {
                paint.colors[stop] = None;
                hsv = initial_picker_hsv(None);
            } else {
                editor.eyedropper = Some((field, stop));
                ui.close();
            }
        }
    }
    let hex_id = id.with(("hex", stop));
    let hex_default = paint.colors[stop].map_or_else(|| "#00000000".to_owned(), color_css);
    let mut hex = if ui.memory(|memory| memory.focused()) == Some(hex_id) {
        ui.ctx().data(|data| {
            data.get_temp::<String>(hex_id)
                .unwrap_or_else(|| hex_default.clone())
        })
    } else {
        hex_default
    };
    let chip_color = paint.colors[stop].map_or(Color32::BLACK, |color| {
        let [r, g, b, _] = color.to_srgba_unmultiplied();
        Color32::from_rgb(r, g, b)
    });
    let chip_outer = Rect::from_min_size(pos2(left, hex_y), vec2(34.61, 32.0));
    let chip_swatch = Rect::from_min_size(pos2(left + 2.17, hex_y + 4.0), vec2(30.0, 24.0));
    ui.painter().rect(
        chip_swatch,
        0.0,
        chip_color,
        Stroke::new(1.0, Color32::from_gray(119)),
        StrokeKind::Inside,
    );
    let mut opaque = chip_color;
    let response = ui
        .interact(chip_outer, hex_id.with("chip"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if egui::Popup::menu(&response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            egui::color_picker::color_picker_color32(
                ui,
                &mut opaque,
                egui::color_picker::Alpha::Opaque,
            )
        })
        .is_some_and(|result| result.inner)
    {
        paint.colors[stop] = Some(opaque);
        hsv = initial_picker_hsv(Some(opaque));
    }
    let rect = Rect::from_min_size(pos2(chip_outer.right(), hex_y), vec2(115.39, 32.0));
    input_frame(
        ui,
        rect,
        hex_id,
        theme,
        CornerRadius {
            nw: 0,
            sw: 0,
            ne: 16,
            se: 16,
        },
    );
    let response = input_text(ui, rect, hex_id, &mut hex, theme, false);
    if response.changed() {
        ui.ctx()
            .data_mut(|data| data.insert_temp(hex_id, hex.clone()));
        if let Ok(color) = hex.parse::<svgtypes::Color>() {
            let parsed = Color32::from_rgba_unmultiplied(
                color.red,
                color.green,
                color.blue,
                color.alpha,
            );
            paint.colors[stop] = (parsed.a() > 0).then_some(parsed);
            hsv = initial_picker_hsv(paint.colors[stop]);
        }
    }
    ui.ctx()
        .data_mut(|data| data.insert_temp(state_id, (paint.colors[stop], hsv)));
    ui.ctx().data_mut(|data| data.insert_temp(id, stop));
    ui.allocate_rect(
        Rect::from_min_max(ui.cursor().min, pos2(left + 158.0, hex_y + 82.0)),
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

fn shade_picker(ui: &Ui, rect: Rect, id: egui::Id, hsv: &mut Hsva) -> bool {
    let response = ui.interact(rect, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().rect_filled(
        rect,
        8,
        picker_color(Hsva { h: hsv.h, s: 1.0, v: 1.0, a: 1.0 }),
    );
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

fn composite_over(foreground: Color32, background: Color32) -> Color32 {
    let a = u16::from(foreground.a());
    let inv = 255 - a;
    let [fr, fg, fb, _] = foreground.to_srgba_unmultiplied();
    let [br, bg, bb, _] = background.to_srgba_unmultiplied();
    let mix = |f: u8, b: u8| ((u16::from(f) * a + u16::from(b) * inv + 127) / 255) as u8;
    Color32::from_rgb(mix(fr, br), mix(fg, bg), mix(fb, bb))
}

fn desaturate(color: Color32) -> Color32 {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    let luma = (0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)).round() as u8;
    Color32::from_gray(luma)
}

fn initial_picker_hsv(color: Option<Color32>) -> Hsva {
    let Some(color) = color else {
        return Hsva {
            h: 0.5,
            s: 1.0,
            v: 1.0,
            a: 0.0,
        };
    };
    let mut hsv = picker_hsv(color);
    // Match scratch-paint ColorPicker: black opens with saturation 100 so brightness shows color.
    if hsv.s == 0.0 && hsv.v == 0.0 {
        hsv.s = 1.0;
    }
    hsv
}

fn apply_slider_value(hsv: &mut Hsva, channel: usize, value: f32, target: &mut Option<Color32>) {
    if channel < 3 && hsv.a == 0.0 {
        hsv.a = 1.0;
    }
    set_channel(hsv, channel, value);
    if channel == 3 && value == 0.0 {
        *target = None;
    } else {
        *target = Some(picker_color(*hsv));
    }
}

fn paint_slider_track(ui: &Ui, rect: Rect, hsv: Hsva, channel: usize) {
    // Match scratch-paint ColorPickerComponent._makeBackground: 11 CSS linear-gradient stops
    // placed at 0%, 10%, ..., 100% between x = 13px and x = 137px, interpolated in sRGB.
    let stops: [[u8; 4]; 11] = std::array::from_fn(|k| {
        let value = k as f32 / 10.0;
        let mut next = hsv;
        match channel {
            0 => next.h = value,
            1 => next.s = value,
            2 => next.v = value,
            _ => next.a = value,
        }
        if channel < 3 {
            next.a = 1.0;
        }
        picker_color(next).to_srgba_unmultiplied()
    });
    let sample = |x: f32| -> Color32 {
        let u = ((x - rect.left() - 13.0) / 124.0).clamp(0.0, 1.0);
        let scaled = u * 10.0;
        let index = (scaled.floor() as usize).min(9);
        let frac = scaled - index as f32;
        let a = stops[index];
        let b = stops[index + 1];
        let lerp = |c0: u8, c1: u8| {
            (f32::from(c0) + (f32::from(c1) - f32::from(c0)) * frac).round() as u8
        };
        Color32::from_rgba_unmultiplied(
            lerp(a[0], b[0]),
            lerp(a[1], b[1]),
            lerp(a[2], b[2]),
            lerp(a[3], b[3]),
        )
    };
    // Dense 1px samples on both 11px rounded caps plus exact vertices at every 10% gradient stop.
    let mut xs = Vec::with_capacity(40);
    for i in 0..=11 {
        xs.push(rect.left() + i as f32);
    }
    for k in 0..=10 {
        xs.push(rect.left() + 13.0 + k as f32 * 12.4);
    }
    for i in 0..=11 {
        xs.push(rect.right() - 11.0 + i as f32);
    }
    xs.sort_by(|a, b| a.total_cmp(b));
    xs.dedup_by(|a, b| (*a - *b).abs() < 0.01);

    let mut mesh = egui::Mesh::default();
    for (step, &x) in xs.iter().enumerate() {
        let to_edge = (x - rect.left()).min(rect.right() - x);
        let dx = (11.0 - to_edge).max(0.0);
        let inset = 11.0 - (121.0 - dx * dx).max(0.0).sqrt();
        let color = sample(x);
        mesh.colored_vertex(pos2(x, rect.top() + inset), color);
        mesh.colored_vertex(pos2(x, rect.bottom() - inset), color);
        if step > 0 {
            let i = (2 * step) as u32;
            mesh.add_triangle(i - 2, i, i - 1);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    ui.painter().add(mesh);
}

fn alpha_checker(ui: &Ui, rect: Rect) {
    // The upstream alpha texture has two 11px squares per side.
    ui.painter().rect_filled(rect, 11.0, Color32::WHITE);
    let painter = ui.painter();
    let shade = Color32::from_gray(160);
    for column in 0..14 {
        let start = column as f32 * 11.0;
        let end = (start + 11.0).min(rect.width());
        let x = rect.left() + start;
        if column == 0 || end == rect.width() {
            let center = pos2(
                if column == 0 {
                    rect.left() + 11.0
                } else {
                    rect.right() - 11.0
                },
                rect.center().y,
            );
            let y_dir = if column % 2 == 0 { 1.0 } else { -1.0 };
            let clip = Rect::from_min_max(
                pos2(x, rect.top() + if y_dir > 0.0 { 11.0 } else { 0.0 }),
                pos2(
                    rect.left() + end,
                    rect.bottom() - if y_dir < 0.0 { 11.0 } else { 0.0 },
                ),
            );
            painter
                .with_clip_rect(clip)
                .circle_filled(center, 11.0, shade);
        } else {
            let y = rect.top() + if column % 2 == 0 { 11.0 } else { 0.0 };
            painter.rect_filled(
                Rect::from_min_size(pos2(x, y), vec2(end - start, 11.0)),
                0.0,
                shade,
            );
        }
    }
}

fn picker_hsv(color: Color32) -> Hsva {
    let [r, g, b, a] = color
        .to_srgba_unmultiplied()
        .map(|channel| f32::from(channel) / 255.0);
    let (h, s, v) = hsv_from_rgb([r, g, b]);
    Hsva { h, s, v, a }
}

fn picker_color(hsv: Hsva) -> Color32 {
    let [r, g, b] =
        rgb_from_hsv((hsv.h, hsv.s, hsv.v)).map(|channel| (channel * 255.0).round() as u8);
    Color32::from_rgba_unmultiplied(r, g, b, (hsv.a * 255.0).round() as u8)
}

fn set_channel(hsv: &mut Hsva, channel: usize, value: f32) {
    match channel {
        0 => hsv.h = value,
        1 => hsv.s = value,
        2 => hsv.v = value,
        _ => hsv.a = value,
    }
}

fn secondary_color(first: Option<Color32>) -> Color32 {
    let Some(first) = first.filter(|color| color.a() != 0) else {
        return Color32::from_rgb(153, 102, 255);
    };
    let mut hsv = picker_hsv(first);
    let desaturated = hsv.s <= 0.15;
    if desaturated || hsv.v <= 0.4 {
        hsv.v = if hsv.v < 0.55 { 1.0 } else { 0.1 };
    }
    if !desaturated {
        hsv.h = (hsv.h - 0.2).rem_euclid(1.0);
    }
    picker_color(hsv)
}

fn input_frame(ui: &Ui, rect: Rect, id: Id, theme: &Theme, radius: CornerRadius) {
    let focused = ui.memory(|memory| memory.focused()) == Some(id);
    if focused {
        ui.painter()
            .rect_filled(rect.expand(4.0), 20.0, theme.looks_transparent);
    }
    ui.painter().rect(
        rect,
        radius,
        theme.input_background,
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
    input_frame(ui, rect, id, theme, CornerRadius::same(16));
    input_text(ui, rect, id, value, theme, centered)
}

fn input_text(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    value: &mut String,
    theme: &Theme,
    centered: bool,
) -> Response {
    let margin = if centered { 8.0 } else { 13.0 };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.add(
        TextInput::unframed(
            value,
            rect.shrink2(vec2(margin, 0.0)),
            TextStyle::gui(12.0).bold(),
            theme.text_primary,
        )
        .centered(centered)
        .id(id),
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
    // Match Chromium's `<input type="number">` spin-button inset on the right.
    let text_rect = Rect::from_min_max(
        pos2(rect.left() + 8.0, rect.top()),
        pos2((rect.right() - 18.0).max(rect.left() + 12.0), rect.bottom()),
    );
    if !enabled {
        ui.painter().rect(
            rect,
            16.0,
            theme.ui_white,
            Stroke::new(1.0, theme.ui_black_transparent.gamma_multiply(0.3)),
            StrokeKind::Inside,
        );
        text::paint_aligned(
            ui.painter(),
            text_rect.center(),
            Align2::CENTER_CENTER,
            format!("{value:.0}"),
            TextStyle::gui(12.0).bold(),
            theme.text_primary.gamma_multiply(0.3),
        );

        return None;
    }
    let had_focus = ui.memory(|memory| memory.focused()) == Some(id);
    let mut text = if had_focus {
        ui.ctx().data(|data| {
            data.get_temp::<String>(id)
                .unwrap_or_else(|| format!("{value:.0}"))
        })
    } else {
        format!("{value:.0}")
    };
    let mut stepped = false;
    if had_focus
        && let Some(settings) = rw_addons::Addons::settings_for(ui.ctx())
        && settings.step_number(ui, &mut text)
    {
        stepped = true;
        if let Ok(parsed) = text.trim().parse::<f64>()
            && parsed.is_finite()
        {
            let clamped = parsed.clamp(minimum, 100.0);
            if (clamped - clamped.round()).abs() < 1e-6 {
                text = format!("{clamped:.0}");
            } else {
                text = format!("{clamped}");
            }
        }
        if let Some(mut edit_state) = egui::TextEdit::load_state(ui.ctx(), id) {
            let len = text.chars().count();
            edit_state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(
                    len,
                ))));
            egui::TextEdit::store_state(ui.ctx(), id, edit_state);
        }
        ui.ctx().request_repaint();
    }
    input_frame(ui, rect, id, theme, CornerRadius::same(16));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let response = child.add(
        TextInput::unframed(
            &mut text,
            text_rect,
            TextStyle::gui(12.0).bold(),
            theme.text_primary,
        )
        .centered(true)
        .id(id),
    );
    if response.changed() || stepped {
        ui.ctx().data_mut(|data| data.insert_temp(id, text.clone()));
        return text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .map(|value| value.clamp(minimum, 100.0));
    }
    None
}

fn label(ui: &Ui, center_left: Pos2, text: &str, theme: &Theme, size: f32) -> f32 {
    paint_label(ui, center_left, text, theme, TextStyle::gui(size))
}

fn bold_label(ui: &Ui, center_left: Pos2, text: &str, theme: &Theme, size: f32) -> f32 {
    paint_label(ui, center_left, text, theme, TextStyle::gui(size).bold())
}

fn paint_label(ui: &Ui, center_left: Pos2, value: &str, theme: &Theme, style: TextStyle) -> f32 {
    text::paint_aligned(
        ui.painter(),
        center_left,
        Align2::LEFT_CENTER,
        value,
        style,
        theme.text_primary,
    );
    text::measure(ui.ctx(), value, style).x
}

fn divider(ui: &Ui, row: Rect, x: f32, theme: &Theme) -> f32 {
    dashed(
        ui.painter(),
        pos2(x + 8.5, row.top() + 1.2),
        pos2(x + 8.5, row.bottom() - 1.2),
        theme,
    );
    x + 17.0
}

fn mode_divider(ui: &Ui, row: Rect, x: f32, theme: &Theme) -> f32 {
    dashed(
        ui.painter(),
        pos2(x + 12.5, row.top() + 1.2),
        pos2(x + 12.5, row.bottom() - 1.2),
        theme,
    );
    x + 21.0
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

fn costume_font_style(family: &str, size: f32) -> TextStyle {
    rw_theme::text::CostumeFont::ALL
        .into_iter()
        .find(|font| font.name().eq_ignore_ascii_case(family))
        .map_or_else(
            || TextStyle::gui(size),
            |font| TextStyle::new(rw_theme::text::Font::Costume(font), size),
        )
}

fn dropdown(ui: &Ui, rect: Rect, key: &str, title: &str, theme: &Theme) -> Response {
    dropdown_styled(ui, rect, key, title, TextStyle::gui(12.8), theme)
}

fn dropdown_styled(
    ui: &Ui,
    rect: Rect,
    key: &str,
    title: &str,
    style: TextStyle,
    theme: &Theme,
) -> Response {
    let response = ui
        .interact(rect, ui.scope_id().with(key), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().rect_stroke(
        rect,
        5.0,
        Stroke::new(1.0, theme.ui_black_transparent),
        StrokeKind::Inside,
    );
    let label_clip = Rect::from_min_max(
        pos2(rect.left() + 9.0, rect.top()),
        pos2(rect.right() - 20.0, rect.bottom()),
    );
    text::paint_aligned(
        &ui.painter().with_clip_rect(label_clip),
        pos2(rect.left() + 9.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        style,
        theme.text_primary,
    );
    CARET.paint(
        ui,
        Rect::from_center_size(rect.right_center() - vec2(13.0, 0.0), Vec2::splat(8.0)),
        Some(theme.looks_secondary),
        255,
    );
    response
}

fn font_menu_row(ui: &mut Ui, title: &str, theme: &Theme, style: TextStyle) -> (bool, bool) {
    let (rect, response) = ui.allocate_exact_size(vec2(136.0, 36.0), Sense::click());
    let hovered = response.hovered();
    if hovered {
        ui.painter().rect_filled(rect, 0.0, theme.looks_secondary);
    }
    text::paint_aligned(
        ui.painter(),
        pos2(rect.left() + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        style,
        if hovered {
            Color32::WHITE
        } else {
            theme.text_primary
        },
    );
    (
        response.on_hover_cursor(CursorIcon::PointingHand).clicked(),
        hovered,
    )
}

fn triangle(ui: &Ui, pos: Pos2, color: Color32) {
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            pos + vec2(-3.0, -0.5),
            pos + vec2(3.0, -0.5),
            pos + vec2(0.0, 3.0),
        ],
        color,
        Stroke::NONE,
    ));
}

fn popup<'a>(response: &Response, theme: &Theme, keep_open: bool) -> egui::Popup<'a> {
    let border = composite_over(theme.ui_black_transparent, theme.ui_white);
    let frame = egui::Frame::new()
        .inner_margin(4)
        .corner_radius(CornerRadius::same(4))
        .fill(theme.ui_white)
        .stroke(Stroke::new(1.0, border))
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
    menu_row(ui, title, icon, enabled, theme, TextStyle::gui(12.8))
}

fn menu_row(
    ui: &mut Ui,
    title: &str,
    icon: Option<Icon>,
    enabled: bool,
    theme: &Theme,
    style: TextStyle,
) -> bool {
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
    text::paint_aligned(
        ui.painter(),
        pos2(left, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        style,
        theme
            .text_primary
            .gamma_multiply(if enabled { 1.0 } else { 0.5 }),
    );
    response.clicked() && enabled
}
