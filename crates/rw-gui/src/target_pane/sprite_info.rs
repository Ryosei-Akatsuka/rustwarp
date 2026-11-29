//! `components/sprite-info/sprite-info.jsx` + `direction-picker/direction-picker.jsx`。
//!
//! スプライト名、x/y、表示/非表示、サイズ、向き（ダイヤル付きポップオーバー）と
//! 回転スタイルのボタン。入力欄は scratch-gui の `BufferedInput` と同じく
//! Enter / フォーカス喪失で `postSpriteInfo` / `renameSprite` を送る。

use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use rw_bridge::Runtime;
use rw_core::Target;
use rw_theme::{
    Theme,
    text::{self, TextStyle},
};

use super::widgets::{
    self, InputStyle, TOGGLE_SIZE, ToggleButton, black_transparent, buffered_input, draw_label,
    draw_text, json_string, label_width, looks_transparent, raw, rounded, toggle_buttons,
};

// scratch-gui components/sprite-info/sprite-info.css:6 (`padding: 0.75rem`)
const PADDING: f32 = 12.0;
// scratch-gui components/sprite-info/sprite-info.css:21 (`margin-bottom: 0.5rem`)
const ROW_GAP: f32 = 8.0;
const COMPACT_PADDING: f32 = 6.0;
const COMPACT_ROW_GAP: f32 = 4.0;
const CLOSE_BAR_HEIGHT: f32 = 20.0;
// scratch-gui components/sprite-info/sprite-info.css:44-45 (`width/height: calc(2rem + 2px)`)
const ICON_WRAPPER: f32 = 34.0;
// scratch-gui components/forms/label.css (`margin-right: 0.5rem`)
const LABEL_GAP: f32 = 8.0;
// scratch-gui components/sprite-info/sprite-info.css:39 (`margin-bottom: .25rem`)
const LABEL_ABOVE_GAP: f32 = 4.0;

/// ステージの表示サイズに応じた SpriteInfo のレイアウト種別。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpriteInfoSize {
    Small,
    Constrained,
    Full,
}

const ALL_AROUND: &str = "all around";
const LEFT_RIGHT: &str = "left-right";
const DONT_ROTATE: &str = "don't rotate";

#[derive(Clone, Default)]
struct PopoverState {
    open: bool,
    drag_offset: Option<f64>,
    live_direction: Option<f64>,
}

/// `reference/scratch-gui/src/lib/locale-utils.js:6-18` のワイドロケール一覧。
fn is_wide_locale() -> bool {
    let code = rw_i18n::locale_code();
    matches!(
        code.to_ascii_lowercase().as_str(),
        "ab" | "ca" | "de" | "el" | "it" | "ja" | "ja-hira" | "ko" | "hu" | "ru" | "vi"
    )
}

fn label_height(ctx: &egui::Context, sample: &str, bold: bool) -> f32 {
    // scratch-gui components/forms/label.css:20-26,36-38 (font-size: 0.625rem = 10px; bold for primary, regular for secondary)
    // On web, `text::measure` queries the browser's live DOM line-box height (`web::line_metrics`),
    // so both macOS (Hiragino) and Linux (Noto/Liberation) match Reference TurboWarp with no hardcoded OS override.
    let style = if bold {
        TextStyle::gui(10.0).bold()
    } else {
        TextStyle::gui(10.0)
    };
    text::measure(ctx, sample, style).y.round().max(1.0)
}

pub fn is_popover_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| {
        d.get_temp::<PopoverState>(egui::Id::unique("rw_direction_popover"))
            .is_some_and(|state| state.open)
    })
}

fn popover_close_request_id() -> egui::Id {
    egui::Id::unique("rw_direction_popover_vim_close")
}

/// Ask the popover to close on its next draw (`Esc` while the dial has focus).
pub(crate) fn request_popover_close(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(popover_close_request_id(), true));
    ctx.request_repaint();
}

fn take_popover_close(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| {
        let requested = d.get_temp::<bool>(popover_close_request_id()).unwrap_or(false);
        d.remove::<bool>(popover_close_request_id());
        requested
    })
}

fn row_heights(ctx: &egui::Context, info_size: SpriteInfoSize) -> (f32, f32) {
    let label_above = is_wide_locale() && info_size != SpriteInfoSize::Small;
    match info_size {
        SpriteInfoSize::Small => (32.0, 32.0),
        SpriteInfoSize::Constrained => {
            if label_above {
                let lh1 = label_height(ctx, &rw_i18n::t("gui.SpriteInfo.sprite", "Sprite"), true);
                let lh2 = label_height(ctx, &rw_i18n::t("gui.SpriteInfo.size", "Size"), false);
                (lh1 + LABEL_ABOVE_GAP + 32.0, lh2 + LABEL_ABOVE_GAP + 34.0)
            } else {
                (32.0, 34.0)
            }
        }
        SpriteInfoSize::Full => {
            if label_above {
                let lh1 = label_height(ctx, &rw_i18n::t("gui.SpriteInfo.sprite", "Sprite"), true);
                let lh2 = label_height(ctx, &rw_i18n::t("gui.SpriteInfo.show", "Show"), false);
                (
                    (lh1 + LABEL_ABOVE_GAP + 32.0).max(34.0),
                    lh2 + LABEL_ABOVE_GAP + 34.0,
                )
            } else {
                (34.0, 34.0)
            }
        }
    }
}

/// スプライト情報カードの動的高さ（padding 12×2 + row1 + gap 8 + row2 + border 1）。
#[allow(dead_code)]
pub fn height(ctx: &egui::Context, info_size: SpriteInfoSize) -> f32 {
    height_with_addons(ctx, info_size, false, false)
}

pub fn height_with_addons(
    ctx: &egui::Context,
    info_size: SpriteInfoSize,
    compact: bool,
    show_close_bar: bool,
) -> f32 {
    let (r1, r2) = row_heights(ctx, info_size);
    let (pad, gap) = if compact {
        (COMPACT_PADDING, COMPACT_ROW_GAP)
    } else {
        (PADDING, ROW_GAP)
    };
    let base = pad * 2.0 + r1 + gap + r2 + 1.0;
    if show_close_bar {
        base + CLOSE_BAR_HEIGHT
    } else {
        base
    }
}

#[allow(dead_code)]
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    target: Option<&Target>,
    rt: &mut dyn Runtime,
    theme: &Theme,
    info_size: SpriteInfoSize,
) {
    let _ = show_with_addons(ui, rect, target, rt, theme, info_size, false, false);
}

#[allow(clippy::too_many_arguments)]
pub fn show_with_addons(
    ui: &mut Ui,
    rect: Rect,
    target: Option<&Target>,
    rt: &mut dyn Runtime,
    theme: &Theme,
    info_size: SpriteInfoSize,
    compact: bool,
    show_close_bar: bool,
) -> bool {
    let painter = ui.painter().with_clip_rect(rect);

    // 背景: 上だけ角丸、下に 1px の境界線。
    painter.rect_filled(
        rect,
        CornerRadius {
            nw: 8,
            ne: 8,
            sw: 0,
            se: 0,
        },
        theme.ui_white,
    );
    painter.line_segment(
        [
            Pos2::new(rect.left(), rect.bottom() - 0.5),
            Pos2::new(rect.right(), rect.bottom() - 0.5),
        ],
        Stroke::new(1.0, black_transparent(theme)),
    );

    let (pad, gap) = if compact {
        (COMPACT_PADDING, COMPACT_ROW_GAP)
    } else {
        (PADDING, ROW_GAP)
    };
    let close_h = if show_close_bar { CLOSE_BAR_HEIGHT } else { 0.0 };
    let content = Rect::from_min_max(
        Pos2::new(rect.left() + pad, rect.top() + pad),
        Pos2::new(rect.right() - pad, rect.bottom() - pad - close_h - 1.0),
    );
    let mut close_clicked = false;
    if show_close_bar && rect.height() >= CLOSE_BAR_HEIGHT + 1.0 {
        let bar = Rect::from_min_max(
            Pos2::new(rect.left(), rect.bottom() - 1.0 - CLOSE_BAR_HEIGHT),
            Pos2::new(rect.right(), rect.bottom() - 1.0),
        );
        let resp = ui
            .interact(bar, ui.make_persistent_id("rw_sprite_props_close"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(rw_i18n::addon_msg_or(
                "sprite-properties/close-properties-panel-tooltip",
                "Collapse properties panel",
            ));
        let vim_close = crate::vim::id(rw_vim::Scope::SpriteInfo, "close");
        if crate::vim::registering(ui.ctx()) {
            crate::vim::register(
                ui.ctx(),
                rw_vim::FocusNode::new(
                    vim_close.clone(),
                    bar,
                    rw_vim::FocusKind::Button,
                    "Collapse properties",
                    99,
                ),
            );
        }
        if resp.clicked() {
            crate::vim::sync_click(ui.ctx(), &vim_close);
        }
        if resp.hovered() {
            painter.rect_filled(bar, 0.0, theme.ui_tertiary);
        }
        painter.line_segment(
            [
                Pos2::new(bar.left(), bar.top() + 0.5),
                Pos2::new(bar.right(), bar.top() + 0.5),
            ],
            Stroke::new(1.0, black_transparent(theme)),
        );
        let icon_rect = Rect::from_center_size(bar.center(), Vec2::splat(14.0));
        rw_addons::stage::sprite_collapse_icon()
            .tint(theme.text_primary)
            .paint_at(ui, icon_rect);
        close_clicked = resp.clicked() || crate::vim::activate(ui.ctx(), &vim_close);
    }

    if content.width() <= 0.0 || content.height() <= 0.0 {
        return close_clicked;
    }
    let (row1_h, row2_h) = row_heights(ui.ctx(), info_size);
    let row1 = Rect::from_min_size(content.min, Vec2::new(content.width(), row1_h));
    let row2 = Rect::from_min_size(
        Pos2::new(content.left(), row1.bottom() + gap),
        Vec2::new(content.width(), row2_h),
    );

    let disabled = target.is_none();
    let id = target.map(|t| t.id.as_str()).unwrap_or("");

    if !disabled {
        for (scenario, field) in [
            ("sprite-info-focus-name", "sprite_name"),
            ("sprite-info-focus-x", "sprite_x"),
            ("sprite-info-focus-y", "sprite_y"),
            ("sprite-info-focus-size", "sprite_size"),
            ("sprite-info-focus-direction", "sprite_direction"),
        ] {
            if crate::take_pixel_action(ui.ctx(), scenario) {
                let field_id = ui.make_persistent_id((field, id));
                ui.memory_mut(|memory| memory.request_focus(field_id));
            }
        }
    }

    if info_size == SpriteInfoSize::Small {
        show_small(ui, row1, row2, target, disabled, id, rt, theme);
        return close_clicked;
    }

    let label_above = is_wide_locale();
    let show_xy_icons = info_size == SpriteInfoSize::Full;
    let show_visibility_label = info_size == SpriteInfoSize::Full;

    row_primary(
        ui,
        row1,
        target,
        disabled,
        id,
        rt,
        theme,
        show_xy_icons,
        label_above,
    );
    row_secondary(
        ui,
        row2,
        target,
        disabled,
        id,
        rt,
        theme,
        show_visibility_label,
        label_above,
    );

    // 向きのポップオーバー（スプライト情報の外側に描くので、最後に描く）。
    popover(ui, target, disabled, theme, rt);
    close_clicked
}

#[allow(clippy::too_many_arguments)]
fn show_small(
    ui: &mut Ui,
    row1: Rect,
    row2: Rect,
    target: Option<&Target>,
    disabled: bool,
    id: &str,
    rt: &mut dyn Runtime,
    theme: &Theme,
) {
    let rtl = rw_i18n::is_rtl();
    let name_w = InputStyle::NORMAL.width.min(row1.width());
    let name_rect = if rtl {
        Rect::from_min_size(
            Pos2::new(row1.right() - name_w, row1.top()),
            Vec2::new(name_w, 32.0),
        )
    } else {
        Rect::from_min_size(row1.min, Vec2::new(name_w, 32.0))
    };
    sprite_name_input(ui, name_rect, target, disabled, id, rt, theme);

    let painter = ui.painter().with_clip_rect(row2);
    let x_label_w = label_width(ui, "x", false) + LABEL_GAP;
    let y_label_w = label_width(ui, "y", false) + LABEL_GAP;
    let x_group_w = x_label_w + InputStyle::SMALL.width;
    let y_group_w = y_label_w + InputStyle::SMALL.width;

    let (x_left, y_left) = if rtl {
        (row2.right() - x_group_w, row2.left())
    } else {
        (row2.left(), row2.right() - y_group_w)
    };
    position_field(
        ui,
        &painter,
        Rect::from_min_size(Pos2::new(x_left, row2.top()), Vec2::new(x_group_w, 32.0)),
        None,
        "x",
        target.map(|t| t.x).unwrap_or(0.0),
        disabled,
        ("sprite_x", id),
        rt,
        theme,
    );
    position_field(
        ui,
        &painter,
        Rect::from_min_size(Pos2::new(y_left, row2.top()), Vec2::new(y_group_w, 32.0)),
        None,
        "y",
        target.map(|t| t.y).unwrap_or(0.0),
        disabled,
        ("sprite_y", id),
        rt,
        theme,
    );
}

fn sprite_name_input(
    ui: &mut Ui,
    name_rect: Rect,
    target: Option<&Target>,
    disabled: bool,
    id: &str,
    rt: &mut dyn Runtime,
    theme: &Theme,
) {
    let folders_enabled = rw_addons::Addons::settings_for(ui.ctx())
        .as_deref()
        .is_some_and(|settings| settings.enabled("folders"));
    let (existing_folder, display_name) = match target {
        Some(t) if folders_enabled => rw_addons::folders::split_name(&t.name),
        Some(t) => (None, t.name.as_str()),
        None => (None, ""),
    };
    let edit_id = ui.make_persistent_id(("sprite_name", id));
    let focus_id = crate::vim::id(rw_vim::Scope::SpriteInfo, "name");
    if !disabled {
        crate::vim::register_text(
            ui.ctx(),
            focus_id.clone(),
            edit_id,
            name_rect,
            rw_i18n::t("gui.SpriteInfo.spritePlaceholder", "Name"),
            0,
        );
    }
    let events = buffered_input(
        ui,
        edit_id,
        name_rect,
        display_name,
        &rw_i18n::t("gui.SpriteInfo.spritePlaceholder", "Name"),
        InputStyle::NORMAL,
        disabled,
        theme,
    );
    if events.clicked {
        crate::vim::sync_click(ui.ctx(), &focus_id);
    }
    if let Some(value) = events.submitted
        && let Some(target) = target
        && !value.is_empty()
    {
        let final_name = if folders_enabled
            && rw_addons::folders::split_name(&value).0.is_none()
            && existing_folder.is_some()
        {
            rw_addons::folders::set_folder_of_sprite_name(&value, existing_folder)
        } else {
            value
        };
        if final_name != target.name {
            rt.send(raw(
                "renameSprite",
                format!(
                    "[{},{}]",
                    json_string(&target.id),
                    json_string(&final_name)
                ),
            ));
        }
    }
}

fn draw_above_label(
    painter: &egui::Painter,
    input_rect: Rect,
    text: &str,
    theme: &Theme,
    secondary: bool,
    rtl: bool,
) {
    // scratch-gui components/forms/label.css:20-38 & components/sprite-info/sprite-info.css:9
    // Both `.input-label` and `.input-label-secondary` inherit opaque `$text-primary` (opacity: 1).
    let color = theme.text_primary;
    let style = TextStyle::gui(10.0);
    let style = if secondary { style } else { style.bold() };
    let (pos, align) = if rtl {
        (
            Pos2::new(input_rect.right(), input_rect.top() - LABEL_ABOVE_GAP),
            Align2::RIGHT_BOTTOM,
        )
    } else {
        (
            Pos2::new(input_rect.left(), input_rect.top() - LABEL_ABOVE_GAP),
            Align2::LEFT_BOTTOM,
        )
    };
    // The label is drawn on the opaque `.sprite-info` panel (`sprite-info.css:6` `$ui-white`).
    #[cfg(target_arch = "wasm32")]
    {
        let layout = text::layout(painter.ctx(), text, style, text::Overflow::Visible);
        let min = align.anchor_size(pos, layout.size).min;
        if text::paint_opaque(
            painter.ctx(),
            painter,
            Rect::from_min_size(min, layout.size),
            &layout,
            color,
            theme.ui_white,
        )
        .is_some()
        {
            return;
        }
    }
    draw_text(painter, pos, align, text, 10.0, color, !secondary);
}

#[allow(clippy::too_many_arguments)]
fn row_primary(
    ui: &mut Ui,
    row: Rect,
    target: Option<&Target>,
    disabled: bool,
    id: &str,
    rt: &mut dyn Runtime,
    theme: &Theme,
    show_xy_icons: bool,
    label_above: bool,
) {
    let rtl = rw_i18n::is_rtl();
    let painter = ui.painter().with_clip_rect(row);
    let name_label = rw_i18n::t("gui.SpriteInfo.sprite", "Sprite");
    let name_label_w = label_width(ui, &name_label, false);
    let icon_w = if show_xy_icons { ICON_WRAPPER } else { 0.0 };
    let x_label_w = label_width(ui, "x", false) + LABEL_GAP;
    let y_label_w = label_width(ui, "y", false) + LABEL_GAP;
    let x_group_w = icon_w + x_label_w + InputStyle::SMALL.width;
    let y_group_w = icon_w + y_label_w + InputStyle::SMALL.width;

    let name_input_w = if label_above {
        let avail = (row.width() - x_group_w - y_group_w - 8.0).max(48.0);
        InputStyle::NORMAL.width.min(avail)
    } else {
        let avail = (row.width() - name_label_w - LABEL_GAP - x_group_w - y_group_w - 8.0)
            .max(48.0);
        InputStyle::NORMAL.width.min(avail)
    };
    let name_group_w = if label_above {
        name_input_w.max(name_label_w)
    } else {
        name_label_w + LABEL_GAP + name_input_w
    };
    let total = name_group_w + x_group_w + y_group_w;
    let gap = ((row.width() - total) / 2.0).max(0.0);

    // 名前
    let name_rect = if label_above {
        let field = if rtl {
            Rect::from_min_size(
                Pos2::new(row.right() - name_input_w, row.bottom() - 32.0),
                Vec2::new(name_input_w, 32.0),
            )
        } else {
            Rect::from_min_size(
                Pos2::new(row.left(), row.bottom() - 32.0),
                Vec2::new(name_input_w, 32.0),
            )
        };
        draw_above_label(&painter, field, &name_label, theme, false, rtl);
        field
    } else if rtl {
        draw_label(
            &painter,
            row.right(),
            row.center().y,
            &name_label,
            theme,
            false,
        );
        Rect::from_min_size(
            Pos2::new(
                row.right() - name_label_w - LABEL_GAP - name_input_w,
                row.center().y - 16.0,
            ),
            Vec2::new(name_input_w, 32.0),
        )
    } else {
        draw_label(
            &painter,
            row.left() + name_label_w,
            row.center().y,
            &name_label,
            theme,
            false,
        );
        Rect::from_min_size(
            Pos2::new(row.left() + name_label_w + LABEL_GAP, row.center().y - 16.0),
            Vec2::new(name_input_w, 32.0),
        )
    };
    sprite_name_input(ui, name_rect, target, disabled, id, rt, theme);

    // x / y（Full のときアイコン付き、Constrained のときアイコン無し）
    let (x_left, y_left) = if rtl {
        (row.right() - name_group_w - gap - x_group_w, row.left())
    } else {
        (row.left() + name_group_w + gap, row.right() - y_group_w)
    };
    let pos_h = if show_xy_icons { 34.0 } else { 32.0 };
    let pos_top = row.center().y - pos_h * 0.5;
    position_field(
        ui,
        &painter,
        Rect::from_min_size(Pos2::new(x_left, pos_top), Vec2::new(x_group_w, pos_h)),
        show_xy_icons.then_some("icon--x.svg"),
        "x",
        target.map(|t| t.x).unwrap_or(0.0),
        disabled,
        ("sprite_x", id),
        rt,
        theme,
    );
    position_field(
        ui,
        &painter,
        Rect::from_min_size(Pos2::new(y_left, pos_top), Vec2::new(y_group_w, pos_h)),
        show_xy_icons.then_some("icon--y.svg"),
        "y",
        target.map(|t| t.y).unwrap_or(0.0),
        disabled,
        ("sprite_y", id),
        rt,
        theme,
    );
}

#[allow(clippy::too_many_arguments)]
fn position_field(
    ui: &mut Ui,
    painter: &egui::Painter,
    rect: Rect,
    icon_path: Option<&'static str>,
    label: &str,
    value: f64,
    disabled: bool,
    id_key: (&'static str, &str),
    rt: &mut dyn Runtime,
    theme: &Theme,
) {
    let rtl = rw_i18n::is_rtl();
    let label_w = label_width(ui, label, false);
    let icon_w = if icon_path.is_some() { ICON_WRAPPER } else { 0.0 };
    // `.icon-wrapper` 34x34 + 8px パディング、アイコンは 18x18。
    let (icon_box, label_right, field) = if rtl {
        let icon_box = icon_path.map(|_| {
            Rect::from_min_size(
                Pos2::new(rect.right() - ICON_WRAPPER, rect.top()),
                Vec2::splat(ICON_WRAPPER),
            )
        });
        let label_right = rect.right() - icon_w;
        let field = Rect::from_min_size(
            Pos2::new(
                label_right - label_w - LABEL_GAP - InputStyle::SMALL.width,
                rect.center().y - 16.0,
            ),
            Vec2::new(InputStyle::SMALL.width, 32.0),
        );
        (icon_box, label_right, field)
    } else {
        let icon_box = icon_path.map(|_| Rect::from_min_size(rect.min, Vec2::splat(ICON_WRAPPER)));
        let label_right = rect.left() + icon_w + label_w;
        let field = Rect::from_min_size(
            Pos2::new(label_right + LABEL_GAP, rect.center().y - 16.0),
            Vec2::new(InputStyle::SMALL.width, 32.0),
        );
        (icon_box, label_right, field)
    };
    if let (Some(icon_path), Some(icon_box)) = (icon_path, icon_box) {
        // scratch-gui components/sprite-info/sprite-info.css:42-55 (34x34 wrapper, 8px padding -> 18x18 icon; filter: $filter-icon-gray)
        // scratch-gui components/sprite-info/icon--{x,y}.svg:8 (stroke="#575E75")
        let icon_rect = Rect::from_center_size(icon_box.center(), Vec2::splat(18.0));
        let filtered = theme.apply_filter_icon_gray(Color32::from_rgb(0x57, 0x5E, 0x75));
        let source = match icon_path {
            "icon--x.svg" => widgets::recolored_svg_from(
                include_bytes!("../../../../assets/gui/components/sprite-info/icon--x.svg"),
                "sprite-info-x",
                "#575E75",
                filtered,
            ),
            _ => widgets::recolored_svg_from(
                include_bytes!("../../../../assets/gui/components/sprite-info/icon--y.svg"),
                "sprite-info-y",
                "#575E75",
                filtered,
            ),
        };
        widgets::paint_icon(ui, icon_rect, source);
    }
    draw_label(painter, label_right, rect.center().y, label, theme, false);
    let edit_id = ui.make_persistent_id(id_key);
    let focus_key = match label {
        "x" => "x",
        "y" => "y",
        _ => "value",
    };
    let focus_id = crate::vim::id(rw_vim::Scope::SpriteInfo, focus_key);
    if !disabled {
        crate::vim::register_text(
            ui.ctx(),
            focus_id.clone(),
            edit_id,
            field,
            label.to_ascii_uppercase(),
            if focus_key == "x" { 1 } else { 2 },
        );
    }
    let events = buffered_input(
        ui,
        edit_id,
        field,
        &if disabled {
            String::new()
        } else {
            rounded(value)
        },
        label,
        InputStyle::SMALL,
        disabled,
        theme,
    );
    if events.clicked {
        crate::vim::sync_click(ui.ctx(), &focus_id);
    }
    if let Some(text) = events.submitted
        && let Ok(v) = text.trim().parse::<f64>()
        && v.is_finite()
    {
        rt.send(raw("postSpriteInfo", format!("{{\"{}\":{}}}", label, v)));
    }
}

#[allow(clippy::too_many_arguments)]
fn row_secondary(
    ui: &mut Ui,
    row: Rect,
    target: Option<&Target>,
    disabled: bool,
    id: &str,
    rt: &mut dyn Runtime,
    theme: &Theme,
    show_visibility_label: bool,
    label_above: bool,
) {
    let rtl = rw_i18n::is_rtl();
    let painter = ui.painter().with_clip_rect(row);

    let show_label = rw_i18n::t("gui.SpriteInfo.show", "Show");
    let size_label = rw_i18n::t("gui.SpriteInfo.size", "Size");
    let direction_label = rw_i18n::t("gui.SpriteInfo.direction", "Direction");

    let show_lw = if show_visibility_label {
        label_width(ui, &show_label, true)
    } else {
        0.0
    };
    let size_lw = label_width(ui, &size_label, true);
    let dir_lw = label_width(ui, &direction_label, true);

    let toggle_w = TOGGLE_SIZE * 2.0;
    let show_w = if !show_visibility_label {
        toggle_w
    } else if label_above {
        toggle_w.max(show_lw)
    } else {
        show_lw + LABEL_GAP + toggle_w
    };
    let size_w = if label_above {
        InputStyle::LARGER.width.max(size_lw)
    } else {
        size_lw + LABEL_GAP + InputStyle::LARGER.width
    };
    let direction_w = if label_above {
        InputStyle::LARGER.width.max(dir_lw)
    } else {
        dir_lw + LABEL_GAP + InputStyle::LARGER.width
    };
    let total = show_w + size_w + direction_w;
    let gap = ((row.width() - total) / 2.0).max(0.0);

    let toggle_top = if label_above {
        row.bottom() - TOGGLE_SIZE
    } else {
        row.center().y - TOGGLE_SIZE * 0.5
    };
    let input_top = if label_above {
        row.bottom() - 33.0
    } else {
        row.center().y - 16.0
    };

    // 表示 / 非表示
    let toggles = if !show_visibility_label {
        if rtl {
            Rect::from_min_size(
                Pos2::new(row.right() - toggle_w, toggle_top),
                Vec2::new(toggle_w, TOGGLE_SIZE),
            )
        } else {
            Rect::from_min_size(
                Pos2::new(row.left(), toggle_top),
                Vec2::new(toggle_w, TOGGLE_SIZE),
            )
        }
    } else if label_above {
        let toggles = if rtl {
            Rect::from_min_size(
                Pos2::new(row.right() - toggle_w, toggle_top),
                Vec2::new(toggle_w, TOGGLE_SIZE),
            )
        } else {
            Rect::from_min_size(
                Pos2::new(row.left(), toggle_top),
                Vec2::new(toggle_w, TOGGLE_SIZE),
            )
        };
        draw_above_label(&painter, toggles, &show_label, theme, true, rtl);
        toggles
    } else if rtl {
        let show_right = row.right();
        draw_label(&painter, show_right, row.center().y, &show_label, theme, true);
        Rect::from_min_size(
            Pos2::new(show_right - show_lw - LABEL_GAP - toggle_w, toggle_top),
            Vec2::new(toggle_w, TOGGLE_SIZE),
        )
    } else {
        let show_x = row.left();
        draw_label(
            &painter,
            show_x + show_lw,
            row.center().y,
            &show_label,
            theme,
            true,
        );
        Rect::from_min_size(
            Pos2::new(show_x + show_lw + LABEL_GAP, toggle_top),
            Vec2::new(toggle_w, TOGGLE_SIZE),
        )
    };
    let accent = theme.looks_secondary;
    // scratch-gui components/toggle-buttons/toggle-buttons.css:29 (filter: $filter-icon-gray)
    let gray = theme.apply_filter_icon_gray(accent);
    let visible = target.map(|t| t.visible).unwrap_or(false);
    let visibility_icon = |selected: bool, path: &'static str| {
        widgets::recolored_svg(
            if path == "show" {
                include_bytes!("../../../../assets/gui/components/sprite-info/icon--show.svg")
            } else {
                include_bytes!("../../../../assets/gui/components/sprite-info/icon--hide.svg")
            },
            path,
            if selected { accent } else { gray },
        )
    };
    let show_btn = ToggleButton {
        title: rw_i18n::t("gui.SpriteInfo.showSpriteAction", "Show sprite"),
        icon: visibility_icon(visible && !disabled, "show"),
        selected: visible && !disabled,
    };
    let hide_btn = ToggleButton {
        title: rw_i18n::t("gui.SpriteInfo.hideSpriteAction", "Hide sprite"),
        icon: visibility_icon(!visible && !disabled, "hide"),
        selected: !visible && !disabled,
    };
    let buttons = if rtl {
        [hide_btn, show_btn]
    } else {
        [show_btn, hide_btn]
    };
    let captured = if crate::take_pixel_action(ui.ctx(), "sprite-info-focus-show") {
        Some(if rtl { 1 } else { 0 })
    } else if crate::take_pixel_action(ui.ctx(), "sprite-info-focus-hide") {
        Some(if rtl { 0 } else { 1 })
    } else {
        None
    };
    // scratch-gui components/sprite-info/icon--{show,hide}.svg:2 (intrinsic 16x16px, unscaled in toggle-buttons.css:26-30)
    let visibility_id = crate::vim::id(rw_vim::Scope::SpriteInfo, "visible");
    if crate::vim::registering(ui.ctx()) {
        crate::vim::register(
            ui.ctx(),
            rw_vim::FocusNode::new(
                visibility_id.clone(),
                toggles,
                rw_vim::FocusKind::Toggle,
                if visible {
                    rw_i18n::t("gui.SpriteInfo.showSpriteAction", "Show sprite")
                } else {
                    rw_i18n::t("gui.SpriteInfo.hideSpriteAction", "Hide sprite")
                },
                3,
            ),
        );
    }
    let clicked = toggle_buttons(ui, toggles, &buttons, 16.0, disabled, theme);
    let vim_toggled = crate::vim::activate(ui.ctx(), &visibility_id);
    if let Some(clicked) = captured.or(clicked) {
        let visible = if rtl { clicked == 1 } else { clicked == 0 };
        rt.send(raw("postSpriteInfo", format!("{{\"visible\":{visible}}}")));
    } else if vim_toggled {
        rt.send(raw(
            "postSpriteInfo",
            format!("{{\"visible\":{}}}", !visible),
        ));
    }

    // サイズ
    let size_field = if label_above {
        let field = if rtl {
            let size_right = row.right() - show_w - gap;
            Rect::from_min_size(
                Pos2::new(size_right - InputStyle::LARGER.width, input_top),
                Vec2::new(InputStyle::LARGER.width, 32.0),
            )
        } else {
            let size_x = row.left() + show_w + gap;
            Rect::from_min_size(
                Pos2::new(size_x, input_top),
                Vec2::new(InputStyle::LARGER.width, 32.0),
            )
        };
        draw_above_label(&painter, field, &size_label, theme, true, rtl);
        field
    } else if rtl {
        let size_right = row.right() - show_w - gap;
        draw_label(&painter, size_right, row.center().y, &size_label, theme, true);
        Rect::from_min_size(
            Pos2::new(
                size_right - size_lw - LABEL_GAP - InputStyle::LARGER.width,
                input_top,
            ),
            Vec2::new(InputStyle::LARGER.width, 32.0),
        )
    } else {
        let size_x = row.left() + show_w + gap;
        draw_label(
            &painter,
            size_x + size_lw,
            row.center().y,
            &size_label,
            theme,
            true,
        );
        Rect::from_min_size(
            Pos2::new(size_x + size_lw + LABEL_GAP, input_top),
            Vec2::new(InputStyle::LARGER.width, 32.0),
        )
    };
    let size = target.map(|t| t.size).unwrap_or(100.0);
    let size_edit = ui.make_persistent_id(("sprite_size", id));
    let size_focus = crate::vim::id(rw_vim::Scope::SpriteInfo, "size");
    if !disabled {
        crate::vim::register_text(
            ui.ctx(),
            size_focus.clone(),
            size_edit,
            size_field,
            rw_i18n::t("gui.SpriteInfo.size", "Size"),
            4,
        );
    }
    let events = buffered_input(
        ui,
        size_edit,
        size_field,
        &if disabled {
            String::new()
        } else {
            rounded(size)
        },
        "",
        InputStyle::LARGER,
        disabled,
        theme,
    );
    if events.clicked {
        crate::vim::sync_click(ui.ctx(), &size_focus);
    }
    if let Some(text) = events.submitted
        && let Ok(v) = text.trim().parse::<f64>()
        && v.is_finite()
    {
        rt.send(raw("postSpriteInfo", format!("{{\"size\":{v}}}")));
    }

    // 向き
    let direction_field = if label_above {
        let field = if rtl {
            Rect::from_min_size(
                Pos2::new(row.left(), input_top),
                Vec2::new(InputStyle::LARGER.width, 32.0),
            )
        } else {
            Rect::from_min_size(
                Pos2::new(row.right() - InputStyle::LARGER.width, input_top),
                Vec2::new(InputStyle::LARGER.width, 32.0),
            )
        };
        draw_above_label(&painter, field, &direction_label, theme, true, rtl);
        field
    } else if rtl {
        let direction_right = row.left() + direction_w;
        draw_label(
            &painter,
            direction_right,
            row.center().y,
            &direction_label,
            theme,
            true,
        );
        Rect::from_min_size(
            Pos2::new(row.left(), input_top),
            Vec2::new(InputStyle::LARGER.width, 32.0),
        )
    } else {
        let direction_x = row.right() - direction_w;
        draw_label(
            &painter,
            direction_x + dir_lw,
            row.center().y,
            &direction_label,
            theme,
            true,
        );
        Rect::from_min_size(
            Pos2::new(direction_x + dir_lw + LABEL_GAP, input_top),
            Vec2::new(InputStyle::LARGER.width, 32.0),
        )
    };
    let direction = target.map(|t| t.direction).unwrap_or(90.0);
    let popover_id = egui::Id::unique("rw_direction_popover");
    let direction_edit = ui.make_persistent_id(("sprite_direction", id));
    let direction_focus = crate::vim::id(rw_vim::Scope::SpriteInfo, "direction");
    if !disabled {
        crate::vim::register_text(
            ui.ctx(),
            direction_focus.clone(),
            direction_edit,
            direction_field,
            rw_i18n::t("gui.SpriteInfo.direction", "Direction"),
            5,
        );
    }
    let events = buffered_input(
        ui,
        direction_edit,
        direction_field,
        &if disabled {
            String::new()
        } else {
            rounded(direction)
        },
        "",
        InputStyle::LARGER,
        disabled,
        theme,
    );
    if events.clicked {
        crate::vim::sync_click(ui.ctx(), &direction_focus);
    }
    if let Some(text) = events.submitted
        && let Ok(v) = text.trim().parse::<f64>()
        && v.is_finite()
    {
        rt.send(raw("postSpriteInfo", format!("{{\"direction\":{v}}}")));
    }
    if events.entered || events.escaped {
        if let Some(mut state) = ui.data_mut(|d| d.get_temp::<PopoverState>(popover_id)) {
            state.open = false;
            state.drag_offset = None;
            state.live_direction = None;
            ui.data_mut(|d| d.insert_temp(popover_id, state));
        }
    } else if (events.focus_gained || events.clicked) && !disabled {
        let mut state = ui
            .data_mut(|d| d.get_temp::<PopoverState>(popover_id))
            .unwrap_or_default();
        state.open = true;
        state.live_direction = None;
        ui.data_mut(|d| d.insert_temp(popover_id, state));
        ui.data_mut(|d| d.insert_temp(egui::Id::unique("rw_direction_anchor"), direction_field));
    }
}

fn popover(
    ui: &mut Ui,
    target: Option<&Target>,
    disabled: bool,
    theme: &Theme,
    rt: &mut dyn Runtime,
) {
    if disabled {
        return;
    }
    let popover_id = egui::Id::unique("rw_direction_popover");
    let Some(mut state) = ui.data_mut(|d| d.get_temp::<PopoverState>(popover_id)) else {
        return;
    };
    if !state.open {
        return;
    }
    let Some(anchor) = ui.data(|d| d.get_temp::<Rect>(egui::Id::unique("rw_direction_anchor")))
    else {
        state.open = false;
        ui.data_mut(|d| d.insert_temp(popover_id, state));
        return;
    };
    let Some(target) = target else {
        return;
    };
    let direction = state.live_direction.unwrap_or(target.direction);
    let ctx = ui.ctx().clone();

    let dial_size = 112.0;
    let padding = 16.0;
    let body_w = dial_size + padding * 2.0;
    let button_row_margin = 16.0;
    let body_h = padding + dial_size + TOGGLE_SIZE + button_row_margin;
    let mut pos = Pos2::new(
        (anchor.center().x - body_w / 2.0).round(),
        (anchor.top() - 6.0 - body_h).round(),
    );
    if pos.y < 4.0 {
        pos.y = 4.0;
    }
    let mut close = false;
    let area = egui::Area::new(popover_id.with("area"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(&ctx, |ui| {
            egui::Frame::NONE
                // scratch-gui lib/themes/global-styles.css:15-23 (.Popover-body).
                .fill(theme.popover_background)
                .corner_radius(4.0)
                .stroke(Stroke::new(1.0, theme.ui_black_transparent))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 0],
                    blur: 8,
                    spread: 1,
                    color: theme.shadow,
                })
                .show(ui, |ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(body_w, body_h), Sense::hover());
                    let dial_rect = Rect::from_min_size(
                        rect.min + Vec2::splat(padding),
                        Vec2::splat(dial_size),
                    );
                    draw_dial(ui, dial_rect, direction, theme, &mut state, rt);
                    let buttons_rect = Rect::from_min_size(
                        Pos2::new(
                            rect.center().x - TOGGLE_SIZE * 1.5,
                            dial_rect.bottom(),
                        ),
                        Vec2::new(TOGGLE_SIZE * 3.0, TOGGLE_SIZE),
                    );
                    let accent = theme.looks_secondary;
                    // scratch-gui components/toggle-buttons/toggle-buttons.css:29 (filter: $filter-icon-gray)
                    let gray = theme.apply_filter_icon_gray(accent);
                    let mk = |name: &'static str, selected: bool| {
                        let bytes: &'static [u8] = match name {
                            "all-around" => include_bytes!(
                                "../../../../assets/gui/components/direction-picker/icon--all-around.svg"
                            ),
                            "left-right" => include_bytes!(
                                "../../../../assets/gui/components/direction-picker/icon--left-right.svg"
                            ),
                            _ => include_bytes!(
                                "../../../../assets/gui/components/direction-picker/icon--dont-rotate.svg"
                            ),
                        };
                        ToggleButton {
                            title: match name {
                                "all-around" => rw_i18n::t(
                                    "gui.directionPicker.rotationStyles.allAround",
                                    "All Around",
                                ),
                                "left-right" => rw_i18n::t(
                                    "gui.directionPicker.rotationStyles.leftRight",
                                    "Left/Right",
                                ),
                                _ => rw_i18n::t(
                                    "gui.directionPicker.rotationStyles.dontRotate",
                                    "Do not rotate",
                                ),
                            },
                            icon: widgets::recolored_svg(
                                bytes,
                                name,
                                if selected { accent } else { gray },
                            ),
                            selected,
                        }
                    };
                    let buttons = [
                        mk("all-around", target.rotation_style == ALL_AROUND),
                        mk("left-right", target.rotation_style == LEFT_RIGHT),
                        mk("dont-rotate", target.rotation_style == DONT_ROTATE),
                    ];
                    let mut vim_style: Option<usize> = None;
                    for (i, button) in buttons.iter().enumerate() {
                        let rect = Rect::from_min_size(
                            Pos2::new(
                                buttons_rect.left() + i as f32 * TOGGLE_SIZE,
                                buttons_rect.top(),
                            ),
                            Vec2::splat(TOGGLE_SIZE),
                        );
                        let focus = crate::vim::id(
                            rw_vim::Scope::SpriteInfo,
                            format!("rotation:{i}"),
                        );
                        if crate::vim::registering(ui.ctx()) {
                            let node = rw_vim::FocusNode::new(
                                focus.clone(),
                                rect,
                                rw_vim::FocusKind::Toggle,
                                button.title.clone(),
                                5 + i,
                            );
                            crate::vim::register(
                                ui.ctx(),
                                if disabled { node.disabled() } else { node },
                            );
                        }
                        if crate::vim::activate(ui.ctx(), &focus) {
                            vim_style = Some(i);
                        }
                    }
                    if let Some(clicked) = toggle_buttons(ui, buttons_rect, &buttons, 20.0, disabled, theme)
                        .or(vim_style)
                    {
                        let style = [ALL_AROUND, LEFT_RIGHT, DONT_ROTATE][clicked];
                        rt.send(raw(
                            "postSpriteInfo",
                            format!("{{\"rotationStyle\":{}}}", json_string(style)),
                        ));
                    }
                });
        });
    let body = area.response.rect;
    let inside = ctx
        .input(|i| i.pointer.interact_pos())
        .map(|p| body.contains(p) || anchor.contains(p))
        .unwrap_or(false);
    if ctx.input(|i| i.pointer.any_click()) && !inside {
        close = true;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Enter)) {
        close = true;
    }
    if take_popover_close(&ctx) {
        close = true;
    }
    // Escape pops the sprite-info scope in the app router before the GUI adapter runs; the dial
    // (or the direction field that opened the popover) keeps the ring, so a scope mismatch while
    // it owns the focus means "close the popover".
    if crate::vim::registering(&ctx)
        && crate::vim::focused_node(&ctx).is_some_and(|node| match &node.id {
            rw_vim::FocusId::Item {
                scope: rw_vim::Scope::SpriteInfo,
                key,
            } => {
                key == "direction"
                    || key == "direction_dial"
                    || key.starts_with("rotation:")
            }
            _ => false,
        })
        && rw_vim::scope(&ctx) != rw_vim::Scope::SpriteInfo
    {
        close = true;
    }
    if close {
        state.open = false;
        state.drag_offset = None;
        state.live_direction = None;
    }
    ui.data_mut(|d| d.insert_temp(popover_id, state));
}

fn draw_dial(
    ui: &mut Ui,
    rect: Rect,
    direction: f64,
    theme: &Theme,
    state: &mut PopoverState,
    rt: &mut dyn Runtime,
) {
    let dial_focus = crate::vim::id(rw_vim::Scope::SpriteInfo, "direction_dial");
    if crate::vim::registering(ui.ctx()) {
        crate::vim::register(
            ui.ctx(),
            rw_vim::FocusNode::new(
                dial_focus.clone(),
                rect,
                rw_vim::FocusKind::Range,
                rw_i18n::t("gui.SpriteInfo.direction", "Direction"),
                4,
            ),
        );
    }
    if let Some(delta) = crate::vim::take_adjust(ui.ctx(), &dial_focus) {
        let value = ((direction + delta + 180.0).rem_euclid(360.0)) - 180.0;
        state.live_direction = Some(value);
        rt.send(raw("postSpriteInfo", format!("{{\"direction\":{value}}}")));
        ui.ctx().request_repaint();
    }
    let direction = state.live_direction.unwrap_or(direction);
    let painter = ui.painter();
    let center = rect.center();
    let radius = rect.width() / 2.0;
    let accent = theme.looks_secondary;
    let face = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 64);
    painter.circle_filled(center, radius - 0.5, face);
    painter.circle_stroke(center, radius - 0.5, Stroke::new(1.0, face));

    // 目盛り（半径 35.4 -> 41.1、不透明度 15% の黒）
    let tick_color = Color32::from_rgba_unmultiplied(0, 0, 0, 38);
    for i in 0..24 {
        let angle = (i as f32 * 15.0 - 90.0).to_radians();
        let dir = Vec2::new(angle.cos(), angle.sin());
        let inner = center + dir * (radius - 20.6);
        let outer = center + dir * (radius - 14.9);
        painter.line_segment([inner, outer], Stroke::new(0.5, tick_color));
    }

    // ゲージ（上から時計回りに direction 度）
    let segments = 96;
    let mut points = Vec::with_capacity(segments + 2);
    points.push(center);
    for i in 0..=segments {
        let a = (-90.0 + direction as f32 * i as f32 / segments as f32).to_radians();
        points.push(center + Vec2::new(a.cos(), a.sin()) * radius);
    }
    let fill = looks_transparent(theme);
    if direction.abs() > 0.01 {
        painter.add(egui::Shape::convex_polygon(
            points.clone(),
            fill,
            Stroke::NONE,
        ));
    }
    for pair in points.windows(2).skip(1) {
        painter.line_segment([pair[0], pair[1]], Stroke::new(1.0, accent));
    }
    painter.line_segment([center, points[1]], Stroke::new(1.0, accent));
    painter.line_segment([center, *points.last().unwrap()], Stroke::new(1.0, accent));

    // 中心の点
    painter.circle_filled(center, 2.0, Color32::from_rgb(0xCC, 0xB3, 0xFF));

    // ハンドル
    let dir = (direction as f32).to_radians();
    let handle_center = center + Vec2::new(dir.sin(), -dir.cos()) * radius;
    let handle_rect = Rect::from_center_size(handle_center, Vec2::splat(40.0));
    let handle_id = egui::Id::unique("rw_direction_handle");
    let response = ui.interact(handle_rect, handle_id, Sense::click_and_drag());
    if response.drag_started()
        && let Some(p) = ui.ctx().input(|i| i.pointer.interact_pos())
    {
        let degrees = direction_to(center, p);
        state.drag_offset = Some(direction - degrees);
        state.live_direction = Some(direction);
    }
    if response.dragged()
        && let Some(p) = ui.ctx().input(|i| i.pointer.interact_pos())
    {
        let mut value = direction_to(center, p) + state.drag_offset.unwrap_or(0.0);
        value = ((value + 180.0).rem_euclid(360.0)) - 180.0;
        state.live_direction = Some(value);
        rt.send(raw("postSpriteInfo", format!("{{\"direction\":{value}}}")));
    }
    if response.drag_stopped() {
        state.drag_offset = None;
    }
    // scratch-gui components/direction-picker/dial.css:26-35.
    if response.hovered() || (response.dragged() && response.container_contains_pointer()) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let source = widgets::recolored_svg(
        include_bytes!("../../../../assets/gui/components/direction-picker/icon--handle.svg"),
        "dial-handle",
        accent,
    );
    if let Some(texture) = load_texture(ui, source) {
        egui::Image::new(egui::ImageSource::Texture(texture))
            .rotate(dir, Vec2::splat(0.5))
            .paint_at(ui, handle_rect);
    }
}

fn load_texture(ui: &Ui, source: egui::ImageSource<'static>) -> Option<egui::load::SizedTexture> {
    let image = egui::Image::new(source);
    match image.load_for_size(ui.ctx(), Vec2::splat(40.0)) {
        Ok(egui::load::TexturePoll::Ready { texture }) => Some(texture),
        Ok(egui::load::TexturePoll::Pending { .. }) => {
            ui.ctx().request_repaint();
            None
        }
        Err(_) => None,
    }
}

fn direction_to(center: Pos2, p: Pos2) -> f64 {
    let angle = (p.y - center.y).atan2(p.x - center.x) as f64;
    angle.to_degrees() + 90.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprite_info_height_tracks_measured_labels_without_hardcoded_ja_overshoot() {
        let _locale = crate::target_pane::locale_test_guard();
        let ctx = egui::Context::default();

        let mut h_en = 0.0;
        let mut h_ja = 0.0;
        let mut h_small_en = 0.0;
        let mut h_small_ja = 0.0;
        let mut expected_ja = 0.0;
        ctx.run_ui(egui::RawInput::default(), |_ui| {
            rw_i18n::init_locale(rw_i18n::Locale::ENGLISH);
            h_en = height(&ctx, SpriteInfoSize::Full);
            h_small_en = height(&ctx, SpriteInfoSize::Small);

            rw_i18n::init_locale(rw_i18n::Locale::from_code("ja").unwrap());
            h_ja = height(&ctx, SpriteInfoSize::Full);
            h_small_ja = height(&ctx, SpriteInfoSize::Small);
            let lh1 = label_height(&ctx, &rw_i18n::t("gui.SpriteInfo.sprite", "Sprite"), true);
            let lh2 = label_height(&ctx, &rw_i18n::t("gui.SpriteInfo.show", "Show"), false);
            expected_ja = PADDING * 2.0
                + (lh1 + LABEL_ABOVE_GAP + 32.0).max(34.0)
                + ROW_GAP
                + (lh2 + LABEL_ABOVE_GAP + 34.0)
                + 1.0;
        })
        .drop_without_applying_deltas();

        assert_eq!(h_en, 101.0);
        assert_eq!(h_small_en, 97.0);
        assert_eq!(h_small_ja, 97.0);
        assert_eq!(
            h_ja, expected_ja,
            "ja SpriteInfo Full height must match measured DOM/font label height without hardcoded +6px floor"
        );
    }

    #[test]
    fn small_stage_sprite_info_is_97px_and_hides_show_and_direction() {
        let _locale = crate::target_pane::locale_test_guard();
        let ctx = egui::Context::default();
        let theme = Theme::default();
        theme.install(&ctx);
        let target = Target {
            id: "s1".into(),
            name: "Sprite1".into(),
            x: 0.0,
            y: 0.0,
            size: 100.0,
            direction: 90.0,
            visible: true,
            ..Default::default()
        };
        let mut rt = rw_bridge::NullRuntime::default();
        let mut h_small = 0.0;
        let out = ctx.run_ui(egui::RawInput::default(), |ui| {
            h_small = height(&ctx, SpriteInfoSize::Small);
            let rect = Rect::from_min_size(Pos2::new(1031.0, 283.0), Vec2::new(160.0, h_small));
            show(ui, rect, Some(&target), &mut rt, &theme, SpriteInfoSize::Small);
        });
        let texts: Vec<String> = out
            .shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::epaint::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        out.drop_without_applying_deltas();

        // padding 12*2 + row1 32 + gap 8 + row2 32 + border 1 = 97px (sprite-info.css:6,21).
        assert_eq!(h_small, 97.0);
        assert!(texts.iter().any(|t| t == "x"), "Small stage info must render x label");
        assert!(texts.iter().any(|t| t == "y"), "Small stage info must render y label");
        assert!(
            !texts.iter().any(|t| t == "Show" || t == "Direction" || t == "Size"),
            "Small stage info must not render Show/Size/Direction labels: {texts:?}"
        );
    }
}
