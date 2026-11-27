//! TurboWarp のメニューバー。`reference/scratch-gui/src/components/menu-bar/` を 1:1 で再現する。
//! 寸法・色は `menu-bar.css` / `menu.css` / `settings-menu.css` / `project-title-input.css` の
//! 数値をそのまま使う（1rem = 16px）。
//!
//! # ランタイムへ送る `Command`
//!
//! 既存の variant があるもの:
//! - File > Load from your computer → [`Command::LoadProject`]
//! - File > Save to your computer → [`Command::SaveProject`]
//! - Edit > Turn on/off Turbo Mode → [`Command::SetTurboMode`]
//! - Edit > Turn on/off 60 FPS Mode → [`Command::SetFramerate`]
//!
//! 専用 variant がないものは [`Command::Raw`] で送る。JS 側で実装するメソッド名:
//!
//! | method | args | 用途 |
//! |---|---|---|
//! | `tw.newProject` | `{}` | File > New |
//! | `tw.openPackager` | `{}` | File > Package project |
//! | `tw.openRestorePoints` | `{}` | File > Restore points |
//! | `tw.restoreDeleted` | `{}` | Edit > Restore |
//! | `tw.changeUsername` | `{}` | Edit > Change Username |
//! | `tw.toggleCloudVariables` | `{}` | Edit > Cloud Variables |
//! | `tw.openAdvancedSettings` | `{}` | Edit > Advanced Settings / Advanced ボタン |
//! | `tw.openProjectPage` | `{}` | See Project Page |
//! | `tw.setProjectTitle` | `{"title": "..."}` | プロジェクト名の確定 |
//! | `tw.setLocale` | `{"locale": "en"}` | Settings > Language |
//! | `tw.setGuiTheme` | `{"theme": "light" \| "dark"}` | Settings > Switch To Light/Dark Mode |
//! | `tw.setBlocksTheme` | `{"theme": "original" \| "high-contrast" \| "dark"}` | Settings > Block Colors |
//! | `tw.setAccent` | `{"accent": "red" \| "purple" \| "blue" \| "rainbow"}` | Settings > Accent |

mod assets;
mod dropdown;
mod file_load;
mod settings;

use egui::{Align2, Color32, CursorIcon, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use rw_bridge::Runtime;
use rw_core::{AppState, Command};
use rw_theme::{Accent, REM, Theme, metrics};

use assets::Icon;
use dropdown::{Entry, MenuStyle};

const STATE_ID: &str = "rw_menu_bar_state";
const TITLE_ID: &str = "rw_menu_bar_title";
const GAP: f32 = metrics::SPACE; // 0.5rem
const TITLE_FONT_SIZE: f32 = 12.8; // .8rem
const TITLE_MAX_WIDTH: f32 = 12.0 * REM; // $menu-bar-item-max-width
/// `$project-title-inactive` = rgba(255,255,255,.25)
const WHITE_25: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 64);
/// `$project-title-hover` = #ffffff7f
const WHITE_50: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 127);
/// `$ui-black-transparent` = hsla(0,0%,0%,0.15)
const BLACK_15: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 38);
const FEEDBACK_URL: &str = "https://scratch.mit.edu/users/GarboMuffin/#comments";

/// ブロックの配色（`lib/themes/blocks/`）。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum BlocksTheme {
    #[default]
    Original,
    HighContrast,
    Dark,
}

impl BlocksTheme {
    fn id(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::HighContrast => "high-contrast",
            Self::Dark => "dark",
        }
    }
}

/// GUI のライト / ダーク（`lib/themes/gui/`）。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum GuiTheme {
    #[default]
    Light,
    Dark,
}

/// 設定メニューの中のサブメニュー。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SubMenuId {
    Language,
    Blocks,
    Accent,
}

/// メニュー項目が選ばれたときの動作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    NewProject,
    LoadFromComputer,
    SaveProject,
    PackageProject,
    RestorePoints,
    RestoreDeleted,
    ToggleTurbo,
    ToggleFramerate,
    ChangeUsername,
    ToggleCloudVariables,
    OpenAdvancedSettings,
    OpenAddonSettings(&'static str),
    SetLanguage(&'static str),
    SetGuiTheme(GuiTheme),
    SetBlocksTheme(BlocksTheme),
    SetAccent(Accent),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TopMenu {
    Settings,
    File,
    Edit,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BarKind {
    Settings,
    File,
    Edit,
    Addons,
    Advanced,
}

impl BarKind {
    fn menu(self) -> Option<TopMenu> {
        match self {
            Self::Settings => Some(TopMenu::Settings),
            Self::File => Some(TopMenu::File),
            Self::Edit => Some(TopMenu::Edit),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
struct MenuBarState {
    open: Option<TopMenu>,
    sub: Option<SubMenuId>,
    sub_pinned: bool,
    /// 前フレームのサブメニュー矩形（ホバーを維持するため）。
    sub_rect: Option<Rect>,
    last_sub: Option<SubMenuId>,
    language_scroll: f32,
    gui_theme: GuiTheme,
    blocks_theme: BlocksTheme,
    accent: Accent,
    /// scratch-l10n のロケールコード。
    locale: &'static str,
    fps: u32,
}

impl Default for MenuBarState {
    fn default() -> Self {
        Self {
            open: None,
            sub: None,
            sub_pinned: false,
            sub_rect: None,
            last_sub: None,
            language_scroll: 0.0,
            gui_theme: GuiTheme::Light,
            blocks_theme: BlocksTheme::Original,
            accent: Accent::Red,
            locale: rw_i18n::locale_code(),
            fps: 30,
        }
    }
}

impl MenuBarState {
    fn close(&mut self) {
        self.open = None;
        self.sub = None;
        self.sub_pinned = false;
        self.sub_rect = None;
        self.last_sub = None;
    }
}

fn state_id() -> egui::Id {
    egui::Id::unique(STATE_ID)
}

fn bar_font() -> FontId {
    dropdown::menu_font()
}

fn text_width(ctx: &egui::Context, text: &str) -> f32 {
    ctx.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(text.to_owned(), bar_font(), Color32::WHITE)
            .size()
            .x
    })
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
    let ctx = ui.ctx().clone();
    let bar_rect = ui.max_rect();
    let mut ms = ctx
        .data(|data| data.get_temp::<MenuBarState>(state_id()))
        .unwrap_or_default();

    // wasm のファイル選択は非同期なので、完了したものをここで拾う。
    for bytes in file_load::take_pending() {
        rt.send(Command::LoadProject { bytes });
    }

    ui.painter()
        .rect_filled(bar_rect, 0.0, theme.menu_bar_background);

    // menu-bar.jsx の handleKeyPress と同じ（Cmd+S / Ctrl+S, Cmd+O / Ctrl+O）。
    if ctx.input(|input| input.modifiers.command && input.key_pressed(egui::Key::S)) {
        ms.close();
        rt.send(Command::SaveProject);
    }
    if ctx.input(|input| input.modifiers.command && input.key_pressed(egui::Key::O)) {
        ms.close();
        file_load::pick_and_load(rt);
    }

    let font = bar_font();
    let fg = theme.menu_bar_foreground;
    use rw_addons::{Addons, theme::MenuLabels};
    let settings = Addons::settings_for(&ctx);
    let labels_mode = settings.as_ref().map_or(MenuLabels::Both, |settings| settings.menu_labels(bar_rect.width()));
    let show_icons = labels_mode != MenuLabels::Labels;
    let show_labels = labels_mode != MenuLabels::Icons;
    let show_feedback = settings.as_ref().is_none_or(|settings| !settings.enabled("tw-remove-feedback"));

    // ---- 左側のメニュー項目 -------------------------------------------------
    let labels = [
        (
            BarKind::Settings,
            rw_i18n::t("gui.menuBar.settings", "Settings"),
        ),
        (BarKind::File, rw_i18n::t("gui.menuBar.file", "File")),
        (BarKind::Edit, rw_i18n::t("gui.menuBar.edit", "Edit")),
        (BarKind::Addons, rw_i18n::t("tw.menuBar.addons", "Addons")),
        (
            BarKind::Advanced,
            rw_i18n::t("tw.menuBar.advanced", "Advanced"),
        ),
    ];
    let icons = [
        Icon::Settings,
        Icon::File,
        Icon::Edit,
        Icon::Addons,
        Icon::Advanced,
    ];
    let has_caret = [true, true, true, false, false];
    // `.file-group .menu-bar-item { padding: 0 0.5rem }` とラベルの左右マージン。
    let label_margin_right = [8.0, 4.0, 4.0, 4.0, 4.0];

    let mut bar_items: Vec<(BarKind, Rect)> = Vec::with_capacity(5);
    let mut x = bar_rect.left();
    let mut labels_and_widths: Vec<(BarKind, &String, f32)> = Vec::with_capacity(5);
    for (index, (kind, label)) in labels.iter().enumerate() {
        let width = 8.0
            + if show_icons { 20.0 } else { 0.0 }
            + if show_icons && show_labels { 4.0 } else { 0.0 }
            + if show_labels { text_width(&ctx, label) + label_margin_right[index] } else { 0.0 }
            + if has_caret[index] { 8.0 } else { 0.0 }
            + 8.0;
        labels_and_widths.push((*kind, label, width));
        x += width + GAP;
    }
    // 最初のパスは幅の計算だけ。描画は入力（ホバー）を取ってから行う。
    let mut cursor = bar_rect.left();
    for (kind, _label, width) in &labels_and_widths {
        let rect = Rect::from_min_size(
            Pos2::new(cursor, bar_rect.top()),
            Vec2::new(*width, bar_rect.height()),
        );
        bar_items.push((*kind, rect));
        cursor += *width + GAP;
    }

    // ---- 区切り線 -----------------------------------------------------------
    // `.divider { border-right: 1px dashed $ui-black-transparent }` 高さ 34px。
    let divider_x = x;
    let divider_rect = Rect::from_min_size(
        Pos2::new(divider_x, (bar_rect.height() - 34.0) / 2.0),
        Vec2::new(1.0, 34.0),
    );
    for shape in egui::Shape::dashed_line(
        &[divider_rect.center_top(), divider_rect.center_bottom()],
        Stroke::new(1.0, BLACK_15),
        3.0,
        2.0,
    ) {
        ui.painter().add(shape);
    }

    // ---- 右側の固定幅ボタンとプロジェクト名 ---------------------------------
    let community_label = rw_i18n::t("gui.menuBar.seeProjectPage", "See Project Page");
    let feedback_label = rw_i18n::t("tw.feedbackButton", "TurboWarp Feedback");
    let community_width = 12.0 + 20.0 + 8.0 + text_width(&ctx, &community_label) + 12.0;
    let feedback_width = 12.0 + text_width(&ctx, &feedback_label) + 12.0;

    let title_x = divider_rect.right() + GAP;
    let available = bar_rect.width()
        - 8.0
        - (title_x - bar_rect.left())
        - (GAP + community_width + if show_feedback { GAP + feedback_width } else { 0.0 });
    let title_width = TITLE_MAX_WIDTH.min(available.max(32.0));
    let title_rect = Rect::from_min_size(
        Pos2::new(title_x, bar_rect.top()),
        Vec2::new(title_width, bar_rect.height()),
    );
    let community_x = title_rect.right() + GAP;
    let feedback_x = community_x + community_width + GAP;

    // ---- バー項目の入力と描画 ----------------------------------------------
    let pointer = ctx.input(|input| input.pointer.hover_pos());
    let mut just_opened = false;

    for (index, (kind, rect)) in bar_items.iter().enumerate() {
        let response = ui.interact(
            *rect,
            ui.scope_id().with(("rw_menu_bar_item", *kind as u8)),
            Sense::click(),
        );
        let open = kind.menu().is_some_and(|menu| ms.open == Some(menu));
        if response.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        if response.hovered() || open {
            ui.painter()
                .rect_filled(*rect, 0.0, theme.ui_black_transparent);
        }

        let label = labels[index].1.as_str();
        if show_labels {
            ui.painter().text(
                Pos2::new(rect.left() + 8.0 + if show_icons { 24.0 } else { 0.0 }, rect.center().y),
                Align2::LEFT_CENTER, label, font.clone(), fg,
            );
        }
        if show_icons {
            icons[index].paint(
                ui,
                Rect::from_min_size(Pos2::new(rect.left() + 8.0, rect.center().y - 10.0), Vec2::splat(20.0)),
                None,
            );
        }
        if has_caret[index] {
            let caret_x = rect.right() - 16.0;
            Icon::DropdownCaret.paint(
                ui,
                Rect::from_min_size(
                    Pos2::new(caret_x, rect.center().y - 2.5),
                    Vec2::new(8.0, 5.0),
                ),
                None,
            );
        }

        if response.clicked() {
            match kind.menu() {
                Some(menu) => {
                    if ms.open == Some(menu) {
                        ms.close();
                    } else {
                        ms.open = Some(menu);
                        ms.sub = None;
                        ms.sub_pinned = false;
                        ms.sub_rect = None;
                        ms.last_sub = None;
                    }
                    just_opened = true;
                }
                None => {
                    ms.close();
                    match kind {
                        BarKind::Addons => rw_addons::Addons::open_settings(&ctx, None),
                        BarKind::Advanced => raw(rt, "tw.openAdvancedSettings", "{}"),
                        _ => {}
                    }
                }
            }
        }
    }

    draw_title(ui, title_rect, state, rt, theme, pointer);
    draw_community(
        ui,
        Rect::from_min_size(
            Pos2::new(community_x, 8.0),
            Vec2::new(community_width, 32.0),
        ),
        &community_label,
        theme,
        rt,
        &mut ms,
    );
    if show_feedback {
        draw_feedback(
            ui,
            Rect::from_min_size(Pos2::new(feedback_x, 7.0), Vec2::new(feedback_width, 34.0)),
            &feedback_label,
            theme,
        );
    }
    if let Some(count) = Addons::block_count_for(&ctx) {
        ui.painter().text(
            Pos2::new(bar_rect.right() - 8.0, bar_rect.center().y), Align2::RIGHT_CENTER,
            format!("Blocks: {count}"), font, fg,
        );
    }

    // ---- ドロップダウン ------------------------------------------------------
    if let Some(top) = ms.open {
        let (entries, style, max_height) = match top {
            TopMenu::Settings => (settings::entries(&ms), MenuStyle::Settings, None),
            TopMenu::File => (file_entries(), MenuStyle::Plain, None),
            TopMenu::Edit => (edit_entries(state, &ms), MenuStyle::Plain, None),
        };
        let anchor = bar_items
            .iter()
            .find(|(kind, _)| kind.menu() == Some(top))
            .map(|(_, rect)| *rect)
            .unwrap_or(bar_rect);
        let pos = Pos2::new(anchor.left(), bar_rect.bottom());
        let layout = dropdown::layout(&ctx, pos, &entries, style, max_height);

        // サブメニューはホバーでも開く（menu.css の :hover ルール）。
        if style == MenuStyle::Settings {
            let hovered_parent = pointer
                .and_then(|p| layout.item_rects.iter().position(|rect| rect.contains(p)))
                .filter(|&index| entries[index].submenu.is_some());
            if ms.sub_pinned {
                // クリックで開いたサブメニューはマウスが離れても閉じない。
            } else if let Some(index) = hovered_parent {
                ms.sub = entries[index].sub_id;
            } else if !ms
                .sub_rect
                .is_some_and(|rect| pointer.is_some_and(|p| rect.contains(p)))
            {
                ms.sub = None;
            }
        } else {
            ms.sub = None;
        }

        let sub_index = submenu_index(&entries, ms.sub);
        let mut main_scroll = 0.0;
        let outcome = dropdown::show(
            &ctx,
            egui::Id::unique(("rw_menu_bar_menu", top as u8)),
            &layout,
            &entries,
            style,
            theme,
            &mut main_scroll,
            sub_index,
            false,
        );

        let clicked = ctx.input(|input| input.pointer.any_click());
        let click_pos = ctx.input(|input| input.pointer.interact_pos());

        if let Some(index) = outcome.clicked_sub {
            ms.sub = entries[index].sub_id;
            ms.sub_pinned = true;
        } else if let Some(index) = outcome.clicked_item {
            if let Some(action) = entries[index].action {
                run_action(action, &ctx, &mut ms, state, rt);
            }
            ms.close();
        }

        // サブメニューを描く（ホバーで開いた場合も同じフレームで出す）。
        let sub_index = submenu_index(&entries, ms.sub);
        if let Some(index) = sub_index {
            let sub_entries = entries[index].submenu.as_deref().unwrap_or(&[]);
            let sub_style = match entries[index].sub_id {
                Some(SubMenuId::Language) => MenuStyle::Language,
                _ => MenuStyle::Themed,
            };
            let sub_max_height =
                (sub_style == MenuStyle::Language).then(|| ctx.content_rect().height() - 5.0 * REM);
            let sub_pos = Pos2::new(
                layout.rect.right() - 1.0,
                layout.item_rects[index].top() - 1.0,
            );
            let sub_layout =
                dropdown::layout(&ctx, sub_pos, sub_entries, sub_style, sub_max_height);

            if ms.sub != ms.last_sub {
                ms.last_sub = ms.sub;
                ms.language_scroll = 0.0;
                if sub_style == MenuStyle::Language
                    && let Some(max) = sub_max_height
                {
                    ms.language_scroll = language_scroll(sub_entries, max);
                }
            }
            let mut sub_scroll = ms.language_scroll;
            let sub_outcome = dropdown::show(
                &ctx,
                egui::Id::unique(("rw_menu_bar_submenu", ms.open.map(|m| m as u8))),
                &sub_layout,
                sub_entries,
                sub_style,
                theme,
                &mut sub_scroll,
                None,
                true,
            );
            ms.language_scroll = sub_scroll;
            ms.sub_rect = Some(sub_layout.rect);

            if let Some(index) = sub_outcome.clicked_item {
                if let Some(action) = sub_entries[index].action {
                    run_action(action, &ctx, &mut ms, state, rt);
                }
                ms.close();
            }
        } else {
            ms.sub_rect = None;
        }

        // メニューの外側をクリックしたら閉じる。
        let inside_popup = click_pos.is_some_and(|p| {
            layout.rect.contains(p) || ms.sub_rect.is_some_and(|rect| rect.contains(p))
        });
        if clicked && !just_opened && !inside_popup {
            ms.close();
        }
    }

    ctx.data_mut(|data| data.insert_temp(state_id(), ms));
}

/// クリック位置からサブメニューを引く。
fn submenu_index(entries: &[Entry], sub: Option<SubMenuId>) -> Option<usize> {
    let sub = sub?;
    entries.iter().position(|entry| entry.sub_id == Some(sub))
}

/// 言語一覧を開いたときに選択中の言語が中央に来るスクロール位置（JS の
/// `scrollSelectedIntoView()` と同じ計算）。
fn language_scroll(entries: &[Entry], visible_height: f32) -> f32 {
    let selected = entries.iter().position(|entry| entry.checked).unwrap_or(0);
    let item_height = 34.0;
    let content = entries.len() as f32 * item_height;
    let selected_pos = selected as f32 * item_height;
    (selected_pos - (visible_height - item_height) / 2.0)
        .clamp(0.0, (content - visible_height).max(0.0))
}

fn file_entries() -> Vec<Entry> {
    vec![
        Entry::action(rw_i18n::t("gui.menuBar.new", "New"), Action::NewProject),
        Entry::action(
            rw_i18n::t(
                "gui.sharedMessages.loadFromComputerTitle",
                "Load from your computer",
            ),
            Action::LoadFromComputer,
        )
        .section(),
        Entry::action(
            rw_i18n::t("gui.menuBar.downloadToComputer", "Save to your computer"),
            Action::SaveProject,
        ),
        Entry::action(
            rw_i18n::t("tw.menuBar.package", "Package project"),
            Action::PackageProject,
        )
        .section(),
        Entry::action(
            rw_i18n::t("tw.menuBar.restorePoints", "Restore points"),
            Action::RestorePoints,
        )
        .section(),
    ]
}

fn edit_entries(state: &AppState, menu: &MenuBarState) -> Vec<Entry> {
    let turbo_label = if state.turbo {
        rw_i18n::t("gui.menuBar.turboModeOff", "Turn off Turbo Mode")
    } else {
        rw_i18n::t("gui.menuBar.turboModeOn", "Turn on Turbo Mode")
    };
    let fps_label = if menu.fps == 60 {
        rw_i18n::t("tw.menuBar.60off", "Turn off 60 FPS Mode")
    } else {
        rw_i18n::t("tw.menuBar.60on", "Turn on 60 FPS Mode")
    };
    vec![
        Entry::action(
            rw_i18n::t("gui.menuBar.restore", "Restore"),
            Action::RestoreDeleted,
        )
        .disabled(),
        // TurboWarp では MenuSection の最初の子がコンポーネントなので、
        // ここには区切り線が入らない（上流の挙動をそのまま再現する）。
        Entry::action(turbo_label, Action::ToggleTurbo),
        Entry::action(fps_label, Action::ToggleFramerate),
        Entry::action(
            rw_i18n::t("tw.menuBar.changeUsername", "Change Username"),
            Action::ChangeUsername,
        ),
        Entry::action(
            rw_i18n::t(
                "tw.menuBar.cloudUnavailable",
                "Cloud Variables are not Available",
            ),
            Action::ToggleCloudVariables,
        )
        .disabled(),
        Entry::action(
            rw_i18n::t("tw.menuBar.moreSettings", "Advanced Settings"),
            Action::OpenAdvancedSettings,
        )
        .section(),
    ]
}

fn run_action(
    action: Action,
    ctx: &egui::Context,
    ms: &mut MenuBarState,
    state: &mut AppState,
    rt: &mut dyn Runtime,
) {
    match action {
        Action::NewProject => raw(rt, "tw.newProject", "{}"),
        Action::LoadFromComputer => file_load::pick_and_load(rt),
        Action::SaveProject => rt.send(Command::SaveProject),
        Action::PackageProject => raw(rt, "tw.openPackager", "{}"),
        Action::RestorePoints => raw(rt, "tw.openRestorePoints", "{}"),
        Action::RestoreDeleted => raw(rt, "tw.restoreDeleted", "{}"),
        Action::ToggleTurbo => {
            let enabled = !state.turbo;
            rt.send(Command::SetTurboMode { enabled });
        }
        Action::ToggleFramerate => {
            let fps = if ms.fps == 60 { 30 } else { 60 };
            ms.fps = fps;
            rt.send(Command::SetFramerate { fps });
        }
        Action::ChangeUsername => raw(rt, "tw.changeUsername", "{}"),
        Action::ToggleCloudVariables => raw(rt, "tw.toggleCloudVariables", "{}"),
        Action::OpenAdvancedSettings => raw(rt, "tw.openAdvancedSettings", "{}"),
        Action::OpenAddonSettings(addon) => rw_addons::Addons::open_settings(ctx, Some(addon)),
        Action::SetLanguage(code) => {
            ms.locale = code;
            rw_i18n::set_locale_code(code);
            let args = serde_json::json!({ "locale": code }).to_string();
            raw(rt, "tw.setLocale", &args);
        }
        Action::SetGuiTheme(theme) => {
            ms.gui_theme = theme;
            let value = if theme == GuiTheme::Dark {
                "dark"
            } else {
                "light"
            };
            let args = serde_json::json!({ "theme": value }).to_string();
            raw(rt, "tw.setGuiTheme", &args);
        }
        Action::SetBlocksTheme(theme) => {
            ms.blocks_theme = theme;
            let args = serde_json::json!({ "theme": theme.id() }).to_string();
            raw(rt, "tw.setBlocksTheme", &args);
        }
        Action::SetAccent(accent) => {
            ms.accent = accent;
            let value = match accent {
                Accent::Red => "red",
                Accent::Purple => "purple",
                Accent::Blue => "blue",
                Accent::Rainbow => "rainbow",
            };
            let args = serde_json::json!({ "accent": value }).to_string();
            raw(rt, "tw.setAccent", &args);
        }
    }
}

fn raw(rt: &mut dyn Runtime, method: &str, args_json: &str) {
    rt.send(Command::Raw {
        method: method.to_owned(),
        args_json: args_json.to_owned(),
    });
}

fn draw_title(
    ui: &mut egui::Ui,
    item_rect: Rect,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    pointer: Option<Pos2>,
) {
    // `.title-field { padding: .5rem; border: 1px dashed; height: auto }`
    let input_rect = Rect::from_min_size(
        Pos2::new(item_rect.left(), item_rect.top() + 7.5),
        Vec2::new(item_rect.width(), 33.0),
    );
    let id = egui::Id::unique(TITLE_ID);
    let focused = ui.memory(|memory| memory.has_focus(id));
    let hovered = pointer.is_some_and(|p| input_rect.contains(p));

    let background = if focused {
        theme.ui_white
    } else if hovered {
        WHITE_50
    } else {
        WHITE_25
    };
    if focused {
        // box-shadow: 0 0 0 4px $ui-white-transparent-default
        ui.painter()
            .rect_filled(input_rect.expand(4.0), 8.0, WHITE_25);
    }
    ui.painter().rect_filled(input_rect, 4.0, background);
    if focused {
        ui.painter().rect_stroke(
            input_rect,
            4.0,
            Stroke::new(1.0, Color32::TRANSPARENT),
            StrokeKind::Inside,
        );
    } else {
        dashed_rounded_rect(ui.painter(), input_rect, 4.0, BLACK_15);
    }

    let content = input_rect.shrink2(Vec2::new(9.0, 9.0));
    let text_color = if focused {
        theme.text_primary
    } else {
        theme.menu_bar_foreground
    };
    let edit = egui::TextEdit::singleline(&mut state.project_title)
        .id(id)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .desired_width(content.width())
        .char_limit(100)
        .font(FontId::proportional(TITLE_FONT_SIZE))
        .text_color(text_color);
    // CSS の input は padding 8px を含む 33px 全体がクリック領域。
    let background_response = ui.interact(
        input_rect,
        ui.scope_id().with("rw_menu_bar_title_background"),
        Sense::click(),
    );
    if background_response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Text);
    }
    if background_response.clicked() {
        ui.memory_mut(|memory| memory.request_focus(id));
    }
    let response = ui.put(content, edit);

    if state.project_title.is_empty() && !focused {
        ui.painter().with_clip_rect(input_rect.shrink(1.0)).text(
            Pos2::new(content.left(), content.center().y),
            Align2::LEFT_CENTER,
            rw_i18n::t("gui.gui.projectTitlePlaceholder", "Project title here"),
            FontId::proportional(TITLE_FONT_SIZE),
            Color32::from_rgba_unmultiplied(255, 255, 255, 204),
        );
    }

    if response.lost_focus() {
        let args = serde_json::json!({ "title": state.project_title }).to_string();
        raw(rt, "tw.setProjectTitle", &args);
    }
}

fn draw_community(
    ui: &mut egui::Ui,
    rect: Rect,
    label: &str,
    theme: &Theme,
    rt: &mut dyn Runtime,
    ms: &mut MenuBarState,
) {
    // `.community-button { box-shadow: 0 0 0 1px $ui-black-transparent }`
    ui.painter()
        .rect_stroke(rect, 4.0, Stroke::new(1.0, BLACK_15), StrokeKind::Outside);
    Icon::Community.paint(
        ui,
        Rect::from_center_size(
            Pos2::new(rect.left() + 12.0 + 10.0, rect.center().y),
            Vec2::new(20.0, 20.0),
        ),
        None,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 12.0 + 20.0 + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        bar_font(),
        theme.menu_bar_foreground,
    );
    let response = ui.interact(
        rect,
        ui.scope_id().with("rw_menu_bar_community"),
        Sense::click(),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if response.clicked() {
        ms.close();
        raw(rt, "tw.openProjectPage", "{}");
    }
}

fn draw_feedback(ui: &mut egui::Ui, rect: Rect, label: &str, theme: &Theme) {
    // `.feedback-button { background-color: white; height: 34px }`
    ui.painter().rect_filled(rect, 4.0, Color32::WHITE);
    ui.painter().text(
        Pos2::new(rect.left() + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        bar_font(),
        theme.menu_bar_background,
    );
    let response = ui.interact(
        rect,
        ui.scope_id().with("rw_menu_bar_feedback"),
        Sense::click(),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if response.clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(FEEDBACK_URL));
    }
}

/// CSS の `border: 1px dashed` を角丸のパスに沿って描く。
fn dashed_rounded_rect(painter: &egui::Painter, rect: Rect, radius: f32, color: Color32) {
    use std::f32::consts::{FRAC_PI_2, PI};

    let radius = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let mut points = Vec::with_capacity(40);
    points.push(Pos2::new(rect.left() + radius, rect.top()));
    points.push(Pos2::new(rect.right() - radius, rect.top()));
    let corners = [
        (
            Pos2::new(rect.right() - radius, rect.top() + radius),
            -FRAC_PI_2,
        ),
        (
            Pos2::new(rect.right() - radius, rect.bottom() - radius),
            0.0,
        ),
        (
            Pos2::new(rect.left() + radius, rect.bottom() - radius),
            FRAC_PI_2,
        ),
        (Pos2::new(rect.left() + radius, rect.top() + radius), PI),
    ];
    for (index, (center, start)) in corners.iter().enumerate() {
        for step in 1..=8 {
            let angle = start + (step as f32 / 8.0) * FRAC_PI_2;
            points.push(Pos2::new(
                center.x + radius * angle.cos(),
                center.y + radius * angle.sin(),
            ));
        }
        let next = match index {
            0 => Pos2::new(rect.right(), rect.bottom() - radius),
            1 => Pos2::new(rect.left() + radius, rect.bottom()),
            2 => Pos2::new(rect.left(), rect.top() + radius),
            _ => Pos2::new(rect.left() + radius, rect.top()),
        };
        points.push(next);
    }
    for shape in egui::Shape::dashed_line(&points, Stroke::new(1.0, color), 3.0, 2.0) {
        painter.add(shape);
    }
}
