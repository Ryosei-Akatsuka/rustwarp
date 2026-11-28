//! アプリの外枠。scratch-gui の `components/gui/gui.jsx` + `gui.css` の配置、
//! ステージヘッダー、ステージ枠を再現する。
//!
//! 1280x720 の基準ビューポートでは次の矩形になる（CSS px、左上原点）。
//!
//! ```text
//! menu bar        0,   0   1280 x 48
//! body            0,  48   1280 x 672
//! editor column   0,  48    782 x 672
//! tab list        0,  48    250 x 44
//! tab panel       0,  92    782 x 628
//! stage column  782,  48    498 x 672   (padding 8px)
//! stage header  790,  48    482 x 44
//! stage border  790,  92    482 x 362
//! stage canvas  791,  93    480 x 360
//! target pane   790, 462    482 x 258
//! ```

use egui::{
    Align, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};
use rw_bridge::Runtime;
use rw_addons::blocks::Location;
use rw_core::{AppState, EditorTab, StageSize, StageSizeMode};
use rw_theme::{
    TextInput, Theme, metrics,
    preferences::Preferences,
    text::{self, TextStyle, Weight},
};

#[cfg(all(target_arch = "wasm32", feature = "pixeltest"))]
mod pixel_test;
mod url_params;
#[cfg(target_arch = "wasm32")]
mod web_assets;

use rw_gui::asset_list::{self, AssetKind};
use rw_gui::backpack::{self, Backpack, Kind as BackpackKind};
use rw_gui::stage_header::icons::{self, Filter, Icon};
use rw_gui::stage_header::{HEADER_HEIGHT, StageHeaderLayout};

/// `STAGE_DISPLAY_SCALE_METADATA[constrained].scale`
const CONSTRAINED_SCALE: f32 = 0.85;
/// `UNCONSTRAINED_NON_STAGE_WIDTH + FIXED_WIDTH`。ウィンドウがこれ以上なら full をそのまま表示する。
const UNCONSTRAINED_WIDTH: f32 = 1096.0;
/// `FIXED_WIDTH`（large ステージの幅）
const FIXED_WIDTH: f32 = 480.0;
/// `.tab-list { width: 250px }`（ツールボックスと同じ幅）
const TAB_LIST_WIDTH: f32 = 250.0;
/// `.tab { border-radius: 1rem 1rem 0 0 }`
const TAB_RADIUS: u8 = 16;
/// `$stage-standard-border-width` / `$stage-full-screen-border-width` = 0.0625rem
const STAGE_BORDER: f32 = 1.0;
/// `.stage { border-radius: $space }`
const STAGE_RADIUS: u8 = 8;
/// `$stage-full-screen-stage-padding` = 0.1875rem
const FULLSCREEN_STAGE_PADDING: f32 = 3.0;
/// `STAGE_DIMENSION_DEFAULTS.fullScreenSpacingBorderAdjustment`
const FULLSCREEN_SPACING_ADJUSTMENT: f32 = 8.0;
/// `.page-wrapper` の `minWidth` / `minHeight` の基準値。
const PAGE_MIN_WIDTH: f32 = 1024.0;
const PAGE_MIN_HEIGHT: f32 = 640.0;

/// `STAGE_DISPLAY_SIZES`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DisplaySize {
    Large,
    Small,
    Constrained,
    Full,
}

impl DisplaySize {
    fn is_small(self) -> bool {
        self == Self::Small
    }
}

pub struct RustWarpApp {
    state: AppState,
    rt: Box<dyn Runtime>,
    theme: Theme,
    blocks: rw_blocks::Editor,
    paint: rw_paint::Editor,
    sound: rw_sound::Editor,
    addons: rw_addons::Addons,
    backpack: Backpack,
    asset_selection: [Option<(String, usize)>; 2],
    sound_counts: Option<(String, usize)>,
    pending_block: Option<(String, String)>,
    fullscreen_exit: u32,
    browser_fullscreen: bool,
    last_embedded_fullscreen: bool,
    paint_eyedropper: bool,
    last_editor_drag_style: Option<bool>,
    last_in_editor: Option<bool>,
    last_viewport_size: Option<egui::Vec2>,
    dismiss_popups: bool,
    #[cfg(all(target_arch = "wasm32", feature = "pixeltest"))]
    pixel_test: Option<pixel_test::Driver>,
    #[cfg(target_arch = "wasm32")]
    canvas: Option<web_sys::HtmlCanvasElement>,
    #[cfg(target_arch = "wasm32")]
    pending_system_prefs: std::rc::Rc<std::cell::Cell<Option<Preferences>>>,
    #[cfg(target_arch = "wasm32")]
    _system_pref_listener: Option<rw_theme::preferences::SystemPreferenceListener>,
    #[cfg(target_arch = "wasm32")]
    last_doc_title_key: (String, bool, &'static str),
}

impl RustWarpApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        #[cfg(target_arch = "wasm32")]
        web_assets::register_repaint_ctx(cc.egui_ctx.clone());
        let locale = rw_i18n::detect_locale();
        rw_i18n::init_locale(locale);
        rw_theme::text::set_rtl(rw_i18n::is_rtl());
        #[cfg(target_arch = "wasm32")]
        let url_config = url_params::UrlConfig::from_browser();
        #[cfg(not(target_arch = "wasm32"))]
        let url_config = url_params::UrlConfig::default();

        // Embedded players always use the light theme unless explicitly overridden.
        let theme = if url_config.embedded {
            Theme::default()
        } else {
            Theme::detect(&cc.egui_ctx)
        };
        theme.install(&cc.egui_ctx);
        cc.egui_ctx
            .data_mut(|data| data.insert_temp(egui::Id::unique("rw_block_theme"), theme.blocks));

        let mut rt = rw_bridge::default_runtime();
        let messages = rw_i18n::vm_locale_messages_json(locale);
        rt.send(rw_core::Command::Raw {
            method: "tw.setLocale".into(),
            args_json: format!("[{},{}]", serde_json::json!(locale.code()), messages),
        });

        let (project_title, is_default_title) = match url_config.project_title {
            Some(title) => (title, false),
            None => (rw_i18n::t("tw.gui.defaultProjectTitle", "Project"), true),
        };

        let state = AppState {
            project_title,
            is_default_title,
            pixel_test_mode: cfg!(feature = "pixeltest") && url_config.pixel_test,
            player_only: url_config.player_only,
            embedded: url_config.embedded,
            fullscreen: url_config.fullscreen,
            settings_button: url_config.settings_button,
            fullscreen_background: url_config.fullscreen_background,
            has_started: !url_config.player_only && !url_config.embedded,
            ..Default::default()
        };

        #[cfg(target_arch = "wasm32")]
        let (pending_system_prefs, system_pref_listener, last_doc_title_key) = {
            if !state.embedded {
                sync_document_title(&state);
            }
            let pending = std::rc::Rc::new(std::cell::Cell::new(None));
            let listener = if url_config.embedded {
                None
            } else {
                let slot = std::rc::Rc::clone(&pending);
                let ctx = cc.egui_ctx.clone();
                rw_theme::preferences::SystemPreferenceListener::new(move |prefs| {
                    slot.set(Some(prefs));
                    ctx.request_repaint();
                })
            };
            let key = (
                state.project_title.clone(),
                state.is_default_title,
                rw_i18n::locale_code(),
            );
            (pending, listener, key)
        };

        Self {
            state,
            rt,
            theme,
            blocks: rw_blocks::Editor::new(
                cc.wgpu_render_state
                    .as_ref()
                    .map(|render| render.target_format),
            ),
            paint: Default::default(),
            sound: Default::default(),
            addons: Default::default(),
            backpack: Backpack::default(),
            asset_selection: [None, None],
            sound_counts: None,
            pending_block: None,
            fullscreen_exit: 0,
            browser_fullscreen: false,
            last_embedded_fullscreen: url_config.fullscreen,
            paint_eyedropper: false,
            last_editor_drag_style: None,
            last_in_editor: None,
            last_viewport_size: None,
            dismiss_popups: false,
            #[cfg(all(target_arch = "wasm32", feature = "pixeltest"))]
            pixel_test: pixel_test::Driver::register(&cc.egui_ctx),
            #[cfg(target_arch = "wasm32")]
            canvas: None,
            #[cfg(target_arch = "wasm32")]
            pending_system_prefs,
            #[cfg(target_arch = "wasm32")]
            _system_pref_listener: system_pref_listener,
            #[cfg(target_arch = "wasm32")]
            last_doc_title_key,
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context, preferences: Preferences) {
        if Preferences::from(&self.theme) != preferences {
            self.theme = preferences.theme();
            self.theme.apply(ctx);
            ctx.request_repaint();
        }
    }

    fn apply_appearance(&mut self, ctx: &egui::Context) {
        use rw_theme::{Accent, Mode, blocks::BlockTheme, preferences::Preferences};
        let mut preferences = Preferences::from(&self.theme);
        let previous = preferences;
        if let Some(dark) = self.state.gui_dark.take() {
            preferences.mode = if dark { Mode::Dark } else { Mode::Light };
        }
        if let Some(blocks) = self.state.blocks_theme.take() {
            preferences.blocks = match blocks.as_str() {
                "dark" => BlockTheme::Dark,
                "high-contrast" => BlockTheme::HighContrast,
                _ => BlockTheme::Three,
            };
        }
        if let Some(accent) = self.state.accent.take() {
            preferences.accent = match accent.as_str() {
                "purple" => Accent::Purple,
                "blue" => Accent::Blue,
                "rainbow" => Accent::Rainbow,
                _ => Accent::Red,
            };
        }
        if preferences != previous {
            self.theme = preferences.theme();
            self.theme.apply(ctx);
            #[cfg(target_arch = "wasm32")]
            preferences.persist();
        }
    }

    fn pump_events(&mut self) {
        self.dismiss_popups = false;
        for ev in self.rt.poll() {
            if matches!(ev, rw_core::Event::DismissPopups) {
                self.dismiss_popups = true;
            }
            if matches!(ev, rw_core::Event::ProjectLoaded) {
                self.pending_block = None;
                self.asset_selection = [None, None];
                self.sound_counts = None;
                #[cfg(all(target_arch = "wasm32", feature = "pixeltest"))]
                if let Some(driver) = &mut self.pixel_test {
                    driver.project_loaded();
                }
            }
            if let rw_core::Event::StageSizeChanged { width, height } = ev {
                self.state.custom_stage_size = StageSize {
                    width: width as f32,
                    height: height as f32,
                };
            }
            if let rw_core::Event::WindowFullscreenChanged { fullscreen } = ev {
                self.last_embedded_fullscreen = fullscreen;
            }
            self.state.apply(&ev);
            if matches!(ev, rw_core::Event::TargetsUpdate { .. }) {
                self.asset_selection[AssetKind::Costumes as usize] = self
                    .state
                    .editing_target
                    .as_ref()
                    .and_then(|id| {
                        self.state
                            .targets
                            .iter()
                            .find(|t| &t.id == id)
                            .map(|t| (id.clone(), t.current_costume))
                    });
                if self.state.select_last_sound_on_next_update
                    && let Some(target) = self.state.editing()
                    && !target.sounds.is_empty()
                {
                    let idx = target.sounds.len() - 1;
                    self.asset_selection[AssetKind::Sounds as usize] =
                        Some((target.id.clone(), idx));
                    self.sound.set_selected_index(idx);
                    self.state.select_last_sound_on_next_update = false;
                }
            }
            self.blocks.on_event(&ev);
            self.paint.on_event(&ev);
            self.sound.on_event(&ev);
            self.addons.on_event(&ev);
            if let rw_core::Event::TargetsUpdate {
                targets,
                editing_target,
            } = &ev
            {
                if let Some(target_id) = editing_target.as_ref()
                    && let Some(target) = targets.iter().find(|t| &t.id == target_id)
                {
                    let new_count = target.sounds.len();
                    if self
                        .sound_counts
                        .as_ref()
                        .is_some_and(|(id, count)| id == target_id && new_count > *count)
                        && !self.sound.take_skip_auto_select()
                    {
                        let idx = new_count - 1;
                        self.asset_selection[AssetKind::Sounds as usize] =
                            Some((target_id.clone(), idx));
                        self.sound.set_selected_index(idx);
                    }
                    self.sound_counts = Some((target_id.clone(), new_count));
                } else {
                    self.sound_counts = None;
                }
            }
        }
    }
}

/// 画面全体の配置。すべて CSS px（= egui の point）。
#[derive(Clone, Copy, Debug)]
struct Layout {
    menu_bar: Rect,
    body: Rect,
    tab_list: Rect,
    tab_panel: Rect,
    stage_header: Rect,
    stage_frame: Rect,
    stage_rect: Rect,
    target_wrapper: Rect,
    display: DisplaySize,
    custom: StageSize,
}

impl Layout {
    #[cfg(test)]
    fn new(viewport: Rect, custom: StageSize, mode: StageSizeMode) -> Self {
        Self::new_with_rtl(viewport, custom, mode, rw_i18n::is_rtl())
    }

    #[cfg(test)]
    fn new_with_rtl(viewport: Rect, custom: StageSize, mode: StageSizeMode, rtl: bool) -> Self {
        Self::new_with_options(viewport, custom, mode, rtl, false)
    }

    #[cfg(test)]
    fn new_with_options(
        viewport: Rect,
        custom: StageSize,
        mode: StageSizeMode,
        rtl: bool,
        stage_on_left: bool,
    ) -> Self {
        Self::new_with_compact(
            viewport,
            custom,
            mode,
            rtl,
            stage_on_left,
            rw_addons::theme::CompactMetrics::NORMAL,
        )
    }

    fn new_with_compact(
        viewport: Rect,
        custom: StageSize,
        mode: StageSizeMode,
        rtl: bool,
        stage_on_left: bool,
        compact: rw_addons::theme::CompactMetrics,
    ) -> Self {
        let custom = clamp_stage_size(custom);
        let unconstrained =
            viewport.width() >= UNCONSTRAINED_WIDTH + (custom.width - FIXED_WIDTH).max(0.0);
        let display = resolve_stage_size(mode, unconstrained);
        let (stage_width, stage_height) = stage_dimensions(display, custom);

        // `.page-wrapper { min-width: 1024px + max(0, customStageSize.width - 480);
        //                 min-height: 640px + max(0, customStageSize.height - 360) }`
        let page_width = viewport
            .width()
            .max(PAGE_MIN_WIDTH + (custom.width - FIXED_WIDTH).max(0.0));
        let page_height = viewport
            .height()
            .max(PAGE_MIN_HEIGHT + (custom.height - metrics::STAGE_HEIGHT).max(0.0));

        let menu_bar_h = compact.menu_bar_height;
        let tab_h = compact.tab_height;
        let stage_header_h = compact.stage_header_height;

        let menu_bar = Rect::from_min_size(viewport.min, vec2(viewport.width(), menu_bar_h));
        let body = Rect::from_min_size(
            pos2(viewport.min.x, viewport.min.y + menu_bar_h),
            vec2(page_width, page_height - menu_bar_h),
        );

        // `.editor-wrapper { flex-basis: calc(1024px - 408px - (($space + 1px) * 2)) }` は
        // flex-grow 1 で伸び、ステージ列はステージ幅 + 左右の $space で決まる。
        // RTL ではステージ列が左、エディタ列が右になる（`flex-direction: row` + `dir="rtl"`）。
        // `editor-stage-left` は `flex-direction: row-reverse` なので RTL と XOR で左右が反転する。
        let stage_left = rtl ^ stage_on_left;
        let stage_outer_width = stage_width.max(min_stage_width(display)) + 2.0;
        let stage_col_width = stage_outer_width + metrics::SPACE * 2.0;
        let (editor, stage_target) = if stage_left {
            let stage_target = Rect::from_min_max(
                body.min,
                pos2(body.min.x + stage_col_width, body.max.y),
            );
            let editor = Rect::from_min_max(
                pos2(stage_target.max.x, body.min.y),
                body.max,
            );
            (editor, stage_target)
        } else {
            let stage_target = Rect::from_min_max(
                pos2(body.max.x - stage_col_width, body.min.y),
                pos2(body.max.x, body.max.y),
            );
            let editor = Rect::from_min_max(body.min, pos2(stage_target.min.x, body.max.y));
            (editor, stage_target)
        };

        let tab_list_w = TAB_LIST_WIDTH.min(editor.width());
        let tab_list = if rtl {
            Rect::from_min_size(
                pos2(editor.max.x - tab_list_w, editor.min.y),
                vec2(tab_list_w, tab_h),
            )
        } else {
            Rect::from_min_size(editor.min, vec2(tab_list_w, tab_h))
        };
        let tab_panel = Rect::from_min_max(
            pos2(editor.min.x, tab_list.max.y),
            pos2(editor.max.x, editor.max.y),
        );

        let stage_wrapper = Rect::from_min_size(
            pos2(stage_target.min.x + metrics::SPACE, body.min.y),
            vec2(stage_col_width - metrics::SPACE * 2.0, body.height()),
        );
        let stage_header = Rect::from_min_size(
            stage_wrapper.min,
            vec2(stage_wrapper.width(), stage_header_h),
        );
        // `.stage { border: 1px ... }` は content-box なので、枠の外側は +2px。
        let frame_w = stage_width + STAGE_BORDER * 2.0;
        let stage_offset_x = ((stage_wrapper.width() - frame_w) / 2.0).max(0.0).floor();
        let stage_frame = Rect::from_min_size(
            pos2(stage_wrapper.min.x + stage_offset_x, stage_header.max.y),
            vec2(frame_w, stage_height + STAGE_BORDER * 2.0),
        );
        let stage_rect = stage_frame.shrink(STAGE_BORDER);
        // `.target-wrapper { padding-top: $space }`
        let target_wrapper = Rect::from_min_max(
            pos2(stage_wrapper.min.x, stage_frame.max.y + metrics::SPACE),
            pos2(stage_wrapper.max.x, body.max.y),
        );

        Self {
            menu_bar,
            body,
            tab_list,
            tab_panel,
            stage_header,
            stage_frame,
            stage_rect,
            target_wrapper,
            display,
            custom,
        }
    }

    /// `.stage-menu-wrapper`（ヘッダー内の 44px の行）。
    fn stage_menu(&self) -> Rect {
        self.stage_header
    }

    fn hide_stage(&mut self, rtl: bool, stage_on_left: bool) {
        if stage_on_left {
            let header_w = 242.0_f32;
            let shift = 258.0_f32;
            if rtl {
                self.stage_header = Rect::from_min_max(
                    pos2(self.body.right() - metrics::SPACE - header_w, self.body.top()),
                    pos2(self.body.right() - metrics::SPACE, self.tab_list.bottom()),
                );
                let tab_right = (self.body.right() - shift).max(self.body.left() + self.tab_list.width());
                self.tab_list = Rect::from_min_size(
                    pos2(tab_right - self.tab_list.width(), self.body.top()),
                    self.tab_list.size(),
                );
            } else {
                self.stage_header = Rect::from_min_max(
                    pos2(self.body.left() + metrics::SPACE, self.body.top()),
                    pos2(self.body.left() + metrics::SPACE + header_w, self.tab_list.bottom()),
                );
                self.tab_list = Rect::from_min_size(
                    pos2(self.body.left() + shift, self.body.top()),
                    self.tab_list.size(),
                );
            }
            self.tab_panel =
                Rect::from_min_max(pos2(self.body.left(), self.tab_list.bottom()), self.body.max);
            return;
        }
        self.tab_list = if rtl {
            Rect::from_min_size(
                pos2(self.body.right() - self.tab_list.width(), self.body.top()),
                self.tab_list.size(),
            )
        } else {
            Rect::from_min_size(self.body.min, self.tab_list.size())
        };
        self.tab_panel = Rect::from_min_max(pos2(self.body.left(), self.tab_list.bottom()), self.body.max);
        self.stage_header = if rtl {
            Rect::from_min_max(
                pos2(self.body.left() + metrics::SPACE, self.body.top()),
                pos2(self.body.right(), self.tab_list.bottom()),
            )
        } else {
            Rect::from_min_max(
                self.body.min,
                pos2(self.body.right() - metrics::SPACE, self.tab_list.bottom()),
            )
        };
    }

    /// 固定 large ステージを選べるか（`StageHeader.showFixedLargeSize`）。
    fn show_fixed_large(&self) -> bool {
        show_fixed_large_size(self.custom)
    }
}

/// 0 除算や負のサイズでレイアウトが壊れないようにする。
fn clamp_stage_size(custom: StageSize) -> StageSize {
    StageSize {
        width: custom.width.max(1.0),
        height: custom.height.max(1.0),
    }
}

/// `resolveStageSize`
fn resolve_stage_size(mode: StageSizeMode, unconstrained: bool) -> DisplaySize {    match mode {
        StageSizeMode::Small => DisplaySize::Small,
        StageSizeMode::Large => DisplaySize::Large,
        StageSizeMode::Full => {
            if unconstrained {
                DisplaySize::Full
            } else {
                DisplaySize::Constrained
            }
        }
        // 表示専用の解決済み状態。トグルからは選ばれない。
        StageSizeMode::Constrained => DisplaySize::Constrained,
    }
}

/// `showFixedLargeSize`: constrained の方が固定 large より広いときだけ large を出す。
fn show_fixed_large_size(custom: StageSize) -> bool {
    custom.width * CONSTRAINED_SCALE > FIXED_WIDTH
}

/// `getStageDimensions`（全画面でないとき）。端数は CSS と同じく四捨五入する。
fn stage_dimensions(display: DisplaySize, custom: StageSize) -> (f32, f32) {
    let (width, height) = match display {
        DisplaySize::Large => {
            let scale = FIXED_WIDTH / custom.width;
            (FIXED_WIDTH, scale * custom.height)
        }
        DisplaySize::Small => {
            let width = FIXED_WIDTH * 0.5;
            (width, (width / custom.width) * custom.height)
        }
        DisplaySize::Constrained => (
            CONSTRAINED_SCALE * custom.width,
            CONSTRAINED_SCALE * custom.height,
        ),
        DisplaySize::Full => (custom.width, custom.height),
    };
    (width.round(), height.round())
}

/// `getMinWidth`: ステージ領域の最小幅（枠の 2px は含まない）。
fn min_stage_width(display: DisplaySize) -> f32 {
    match display {
        DisplaySize::Large => FIXED_WIDTH,
        DisplaySize::Small => FIXED_WIDTH * 0.5,
        DisplaySize::Constrained => FIXED_WIDTH * CONSTRAINED_SCALE,
        DisplaySize::Full => FIXED_WIDTH,
    }
}

/// `getStageDimensions(..., isFullScreen = true)`。
fn fullscreen_stage_dimensions(viewport: Rect, custom: StageSize) -> (f32, f32) {
    let custom = clamp_stage_size(custom);
    let mut height =
        (viewport.height() - HEADER_HEIGHT - FULLSCREEN_SPACING_ADJUSTMENT).max(0.0);
    let mut width = height * (custom.width / custom.height);
    if width > viewport.width() {
        width = viewport.width();
        height = width * (custom.height / custom.width);
    }
    (width.round(), height.round())
}

impl eframe::App for RustWarpApp {
    #[cfg(target_arch = "wasm32")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        let (Some(canvas), Some(window)) = (&self.canvas, web_sys::window()) else {
            return;
        };
        // Chromium can report CSS pixels in devicePixelContentBoxSize under DPR emulation.
        // The backing store and egui's viewport must both use the browser's actual DPR.
        let dpr = window.device_pixel_ratio();
        let width = (f64::from(canvas.client_width()) * dpr).round() as u32;
        let height = (f64::from(canvas.client_height()) * dpr).round() as u32;
        if width == 0 || height == 0 {
            return;
        }
        if width.abs_diff(canvas.width()) > 1 || height.abs_diff(canvas.height()) > 1 {
            canvas.set_width(width);
            canvas.set_height(height);
            let pixels_per_point = dpr as f32 * ctx.zoom_factor();
            input.screen_rect = Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(width as f32, height as f32) / pixels_per_point,
            ));
        }

        // eframe 0.37 omits PointerMoved during web dragover/drop; inject live coordinates
        // captured by web/main.js so drop-zone hit-testing & highlights track the cursor.
        if !input.hovered_files.is_empty() || !input.dropped_files.is_empty() {
            if let Ok(dp) = js_sys::Reflect::get(&window, &"__rwDragPointer".into())
                && !dp.is_undefined()
                && !dp.is_null()
            {
                let x = js_sys::Reflect::get(&dp, &"x".into())
                    .ok()
                    .and_then(|v| v.as_f64());
                let y = js_sys::Reflect::get(&dp, &"y".into())
                    .ok()
                    .and_then(|v| v.as_f64());
                if let (Some(x), Some(y)) = (x, y) {
                    let zoom = ctx.zoom_factor().max(0.001);
                    let pos = pos2(x as f32 / zoom, y as f32 / zoom);
                    input.events.push(egui::Event::PointerMoved(pos));
                }
                if !input.dropped_files.is_empty() {
                    let _ = js_sys::Reflect::set(&dp, &"active".into(), &false.into());
                }
            }
        }
    }

    fn persist_egui_memory(&self) -> bool {
        !self.addons.is_settings_page()
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if cfg!(target_arch = "wasm32") {
            [0.0; 4]
        } else {
            egui::Color32::from_rgba_unmultiplied(12, 12, 12, 180).to_normalized_gamma_f32()
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.pump_events();
        rw_theme::text::set_rtl(rw_i18n::is_rtl());
        let viewport_size = ctx.content_rect().size();
        let resized = self
            .last_viewport_size
            .is_some_and(|prev| (prev - viewport_size).length_sq() > 0.25);
        self.last_viewport_size = Some(viewport_size);
        if resized {
            egui::Popup::close_all(&ctx);
        }
        rw_theme::begin_frame_popups(&ctx, self.dismiss_popups || resized);
        #[cfg(target_arch = "wasm32")]
        if let Some(root) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.document_element())
        {
            let dir = if rw_i18n::is_rtl() { "rtl" } else { "ltr" };
            if root.get_attribute("dir").as_deref() != Some(dir) {
                let _ = root.set_attribute("dir", dir);
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "pixeltest"))]
        let capture = pixel_test::prepare(self, &ctx);
        #[cfg(not(all(target_arch = "wasm32", feature = "pixeltest")))]
        let capture: Option<String> = None;
        #[cfg(target_arch = "wasm32")]
        if !self.state.embedded
            && capture.is_none()
            && let Some(prefs) = self.pending_system_prefs.take()
        {
            self.apply_theme(&ctx, prefs);
        }
        self.apply_appearance(&ctx);
        #[cfg(target_arch = "wasm32")]
        if web_assets::take_locale_installed() && self.state.is_default_title {
            self.state.project_title = rw_i18n::t("tw.gui.defaultProjectTitle", "Project");
        }
        #[cfg(target_arch = "wasm32")]
        if !self.state.embedded {
            let title_key = (
                self.state.project_title.clone(),
                self.state.is_default_title,
                rw_i18n::locale_code(),
            );
            if title_key != self.last_doc_title_key {
                self.last_doc_title_key = title_key;
                sync_document_title(&self.state);
            }
        }
        self.addons
            .before_frame(&ctx, &mut self.state, self.rt.as_mut());
        if capture.as_deref() == Some("stage-running") {
            self.state.running = true;
        }
        let theme = self.theme.clone();
        ctx.data_mut(|data| data.insert_temp(egui::Id::unique("rw_block_theme"), theme.blocks));
        let mut changed_theme = None;
        let rt = self.rt.as_mut();
        let state = &mut self.state;
        if self.fullscreen_exit != self.addons.runtime().fullscreen_exit {
            self.fullscreen_exit = self.addons.runtime().fullscreen_exit;
            state.fullscreen = false;
        }
        if state.tab == EditorTab::Variables && !self.addons.variable_manager_enabled() {
            state.tab = EditorTab::Sounds;
        }
        if state.tab != EditorTab::Sounds || state.fullscreen {
            self.sound.hide();
        }
        if state.tab != EditorTab::Costumes || state.fullscreen || state.player_only || state.embedded {
            self.paint.hide(rt);
        }

        // `StageHeader.checkInvalidStageSizeMode`: large が選べない環境では full にする。
        if state.stage_size == StageSizeMode::Large
            && !show_fixed_large_size(state.custom_stage_size)
        {
            state.stage_size = StageSizeMode::Full;
        }

        let viewport = ui.max_rect();
        let mut location = None;

        if capture.as_deref() == Some("addon-settings") || self.addons.settings_visible(&ctx) {
            self.addons
                .show_settings(ui, &theme, rw_i18n::locale_code());
            state.stage_rect = None;
        } else if state.embedded {
            self.backpack.layout(&ctx, Rect::NOTHING, self.addons.active(), false);
            show_embed(ui, state, rt, &theme, viewport, &mut self.addons);
            if state.fullscreen != self.last_embedded_fullscreen {
                self.last_embedded_fullscreen = state.fullscreen;
                rt.send(rw_core::Command::Raw {
                    method: "tw.setWindowFullscreen".into(),
                    args_json: format!("[{}]", state.fullscreen),
                });
            }
        } else if (capture.as_deref() == Some("stage-player") || state.player_only)
            && !state.fullscreen
        {
            self.backpack.layout(&ctx, Rect::NOTHING, self.addons.active(), false);
            changed_theme = show_player(
                ui,
                state,
                rt,
                &theme,
                viewport,
                capture.as_deref() == Some("stage-player"),
                &mut self.addons,
            );
        } else if state.fullscreen {
            self.backpack.layout(&ctx, Rect::NOTHING, self.addons.active(), false);
            // 全画面時は通常のエディター UI を描かない（DOM 上は後ろに残るが、
            // オーバーレイが全面を覆うので見えない）。同じ widget ID の重複も避ける。
            show_fullscreen(ui, state, rt, &theme, viewport, &mut self.addons);
        } else {
            rw_gui::drop_zones::DropZones::clear(&ctx);
            rw_gui::drop_zones::DropZones::update(&ctx, |zones| {
                zones.editor_root = Some(viewport);
            });
            let rtl = rw_i18n::is_rtl();
            let stage_hidden = self.addons.stage_hidden();
            let stage_on_left = self.addons.active().stage_on_left();
            let stage_radius = self.addons.active().stage_radius(STAGE_RADIUS as f32);
            let custom = clamp_stage_size(state.custom_stage_size);
            let min_w = PAGE_MIN_WIDTH + (custom.width - FIXED_WIDTH).max(0.0);
            let min_h = PAGE_MIN_HEIGHT + (custom.height - metrics::STAGE_HEIGHT).max(0.0);
            let needs_scroll = viewport.width() < min_w || viewport.height() < min_h;

            let compact = self.addons.active().compact();
            let variable_manager = self.addons.variable_manager_enabled();
            let mut render_editor = |ui: &mut egui::Ui, page_rect: Rect, location: &mut Option<Location>| {
                let mut layout = Layout::new_with_compact(
                    page_rect,
                    state.custom_stage_size,
                    state.stage_size,
                    rtl,
                    !stage_hidden && stage_on_left,
                    compact,
                );
                if stage_hidden {
                    layout.hide_stage(rtl, stage_on_left);
                }

                // メニューバー
                component_ui(ui, layout.menu_bar, |ui| {
                    changed_theme = rw_gui::menu_bar::show(ui, state, rt, &theme);
                });

                // `.body-wrapper { background-color: $ui-primary }`。
                // ステージの矩形は透明のまま残し、下の scratch-render canvas を見せる。
                if stage_hidden {
                    ui.painter().rect_filled(layout.body, 0.0, theme.ui_primary);
                } else {
                    paint_stage_surround(ui, layout.body, layout.stage_frame, theme.ui_primary, stage_radius);
                }

                // タブパネル（ブロック / コスチューム / 音）
                let strip = self.backpack.layout(&ctx, layout.tab_panel, self.addons.active(), self.addons.show_backpack());
                let tab_panel = Rect::from_min_max(layout.tab_panel.min, strip.right_top());
                component_ui(ui, tab_panel, |ui| match state.tab {
                    EditorTab::Code => {
                        self.blocks.set_script_drop_zone(self.backpack.script_drop_zone(&ctx));
                        self.blocks.set_executing_blocks(&self.addons.runtime().executing_blocks);
                        self.blocks.show(ui, state, rt, &theme);
                        let (settings, tools) = self.addons.blocks();
                        self.blocks.show_insert(&ctx, settings, tools, rt);
                        *location = tools.find_history(&ctx, settings);
                        if let Some((target, block)) = self.pending_block.as_ref()
                            && self.blocks.current_target() == Some(target)
                            && self.blocks.focus_block(block)
                        {
                            self.pending_block = None;
                            ctx.request_repaint();
                        }
                        if let Some(target) = state.editing_target.as_deref()
                            && let Some(script) = self.blocks.take_script_drop()
                        {
                            self.backpack.save_script(&ctx, target, script.block, script.block_ids, script.thumbnail);
                        }
                        if let Some(pointer) = ctx.input(|input| input.pointer.interact_pos())
                            && let Some((rect, position)) = self.blocks.workspace_drop(pointer)
                        {
                            backpack::accept(&ctx, rect, state.editing_target.as_deref(), &[BackpackKind::Script], Some(position));
                        }
                    }
                    EditorTab::Costumes | EditorTab::Sounds => {
                        let kind = if state.tab == EditorTab::Costumes { AssetKind::Costumes } else { AssetKind::Sounds };
                        let outer = ui.max_rect();
                        if kind == AssetKind::Sounds {
                            asset_list::draw_sound_wrapper(ui.painter(), outer, &theme, rtl);
                        } else {
                            asset_list::draw_wrapper(ui.painter(), outer, &theme);
                        }
                        let inner = outer.shrink(1.0);
                        let selection = &mut self.asset_selection[kind as usize];
                        let selected = selection
                            .as_ref()
                            .and_then(|(id, index)| (Some(id) == state.editing_target.as_ref()).then_some(*index))
                            .or_else(|| (kind == AssetKind::Sounds).then(|| self.sound.selected_index()));
                        let selector_w = asset_list::selector_width_for(&ctx, kind, inner.width());
                        let (selector_rect, detail) = if rtl {
                            (
                                Rect::from_min_max(pos2(inner.right() - selector_w, inner.top()), inner.max),
                                Rect::from_min_max(inner.min, inner.max - vec2(selector_w, 0.0)),
                            )
                        } else {
                            (
                                Rect::from_min_max(inner.min, pos2(inner.left() + selector_w, inner.bottom())),
                                Rect::from_min_max(inner.min + vec2(selector_w, 0.0), inner.max),
                            )
                        };
                        let selected = component_ui(ui, selector_rect, |ui| {
                            asset_list::show_kind(ui, state, rt, &theme, kind, selected)
                        });
                        *selection = state.editing_target.clone().zip(selected);
                        if let Some(restored) = backpack::accept(
                            &ctx, selector_rect,
                            state.editing_target.as_deref(), &[BackpackKind::Costume, BackpackKind::Sound], None,
                        ) {
                            state.tab = if restored == BackpackKind::Sound { EditorTab::Sounds } else { EditorTab::Costumes };
                        }
                        asset_list::draw_detail_border(ui.painter(), detail, &theme);
                        match kind {
                            AssetKind::Costumes => {
                                component_ui(ui, detail, |ui| {
                                    self.paint.show_with_addons(ui, state, rt, &theme, selected, Some(&mut self.addons));
                                });
                                if self.paint.take_open_fonts_modal() {
                                    state.modals.open(rw_core::ModalKind::Fonts);
                                }
                            }
                            AssetKind::Sounds => {
                                if let Some(index) = selected {
                                    self.sound.set_selected_index(index);
                                }
                                let editor = if rtl {
                                    Rect::from_min_max(detail.min, detail.max - vec2(1.0, 0.0))
                                } else {
                                    Rect::from_min_max(detail.min + vec2(1.0, 0.0), detail.max)
                                };
                                // 選択範囲のハンドルは詳細エリアの外にはみ出す（TurboWarp と同じ）ので切り抜かない。
                                let mut child = ui.new_child(
                                    UiBuilder::new()
                                        .max_rect(editor)
                                        .layout(egui::Layout::top_down(Align::Min)),
                                );
                                self.sound.set_folders_enabled(self.addons.active().enabled("folders"));
                                self.sound.set_hide_labels(compact.hide_labels);
                                self.sound.show(&mut child, state, rt, &theme);
                            }
                        }
                        if kind == AssetKind::Costumes
                            && self.addons.active().enabled("editor-devtools")
                            && !ctx.text_edit_focused()
                            && !state.modals.blocks_input()
                            && let Some(target) = state.editing()
                            && target.costumes.len() > 1
                        {
                            let len = target.costumes.len();
                            let cur = selected.unwrap_or(target.current_costume).min(len - 1);
                            let next = ctx.input_mut(|i| {
                                if i.consume_key(egui::Modifiers::COMMAND, egui::Key::ArrowLeft) {
                                    Some((cur + len - 1) % len)
                                } else if i.consume_key(egui::Modifiers::COMMAND, egui::Key::ArrowRight) {
                                    Some((cur + 1) % len)
                                } else {
                                    None
                                }
                            });
                            if let Some(next_idx) = next {
                                rt.send(rw_core::Command::Raw {
                                    method: "setCostume".into(),
                                    args_json: format!("[{next_idx}]"),
                                });
                                *selection = state.editing_target.clone().zip(Some(next_idx));
                            }
                        }
                    }
                    EditorTab::Variables => {
                        self.addons.show_variable_manager(ui, state, &theme);
                    }
                });

                if state.tab == EditorTab::Code {
                    rw_gui::target_pane::show_watermark(ui, state, tab_panel);
                }

                // タブ（パネルの上に 1px 重なる）
                let tabs_end = show_tabs(ui, state, &theme, layout.tab_list, variable_manager, compact);
                let (settings, tools) = self.addons.blocks();
                if settings.enabled("find-bar")
                    && matches!(
                        state.tab,
                        EditorTab::Code | EditorTab::Costumes | EditorTab::Sounds | EditorTab::Variables
                    )
                    && let Some(area) =
                        find_bar_rect(tabs_end, layout.tab_list, layout.tab_panel, rtl)
                {
                    let allow_find = !state.modals.blocks_input();
                    let items = if tools.find_is_open() {
                        self.blocks.find_items(state)
                    } else {
                        Vec::new()
                    };
                    let choice = component_ui(ui, area, |ui| {
                        tools.show_find_themed(ui, settings, &theme, &items, allow_find)
                    });
                    if choice.is_some() {
                        *location = choice;
                    }
                }

                // ステージヘッダー
                let header_layout = StageHeaderLayout::editor(
                    layout.stage_menu(),
                    layout.display.is_small(),
                    layout.show_fixed_large(),
                );
                component_ui(ui, layout.stage_header, |ui| {
                    rw_gui::stage_header::show_with_addons(ui, state, rt, &theme, header_layout, &mut self.addons);
                });

                // ステージ枠（透明な stage_rect の周りだけを塗る）
                if !stage_hidden {
                    draw_stage_frame(ui, layout.stage_frame, &theme, stage_radius);
                    self.addons.paint_gamepad_cursor(ui, layout.stage_rect, layout.custom.width, layout.custom.height);
                }

                // スプライト一覧 / ステージセレクター
                let target_wrapper = layout.target_wrapper;
                if !stage_hidden && target_wrapper.is_positive() {
                    let info_size = match layout.display {
                        DisplaySize::Small => rw_gui::target_pane::SpriteInfoSize::Small,
                        DisplaySize::Constrained => rw_gui::target_pane::SpriteInfoSize::Constrained,
                        DisplaySize::Full | DisplaySize::Large => {
                            rw_gui::target_pane::SpriteInfoSize::Full
                        }
                    };
                    // 選択中ステージの 4px 外側リングがクリップされないよう clip_rect のみ 4px 拡張する。
                    let mut child = ui.new_child(
                        UiBuilder::new()
                            .max_rect(target_wrapper)
                            .layout(egui::Layout::top_down(Align::Min)),
                    );
                    child.set_clip_rect(target_wrapper.expand2(vec2(4.0, 4.0)).intersect(ui.clip_rect()));
                    rw_gui::target_pane::show(&mut child, state, rt, &theme, info_size);
                } else {
                    state.block_drop_targets.clear();
                }
                self.backpack.show(ui, strip, &theme, self.addons.active(), state.tab == EditorTab::Code && self.blocks.dragging_script());

                state.stage_rect = (!stage_hidden && layout.stage_rect.intersects(viewport))
                    .then(|| rect_to_array(layout.stage_rect));
            };

            if needs_scroll {
                let page_w = viewport.width().max(min_w);
                let page_h = viewport.height().max(min_h);
                egui::ScrollArea::both()
                    .id_salt("rw_page_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let (content_rect, _) =
                            ui.allocate_exact_size(vec2(page_w, page_h), Sense::hover());
                        render_editor(ui, content_rect, &mut location);
                    });
            } else {
                render_editor(ui, viewport, &mut location);
            }
        }

        if let Some(location) = self.addons.show_stage_dialogs(&ctx, state, &theme).or(location) {
            let (tab, target) = match location {
                Location::Block { target, block } => {
                    self.pending_block = Some((target.clone(), block));
                    (Some(EditorTab::Code), target)
                }
                Location::Costume { target, index } => {
                    self.asset_selection[AssetKind::Costumes as usize] = Some((target.clone(), index));
                    (Some(EditorTab::Costumes), target)
                }
                Location::Sound { target, index } => {
                    self.asset_selection[AssetKind::Sounds as usize] = Some((target.clone(), index));
                    (Some(EditorTab::Sounds), target)
                }
                Location::Sprite { target } => (None, target),
            };
            if state.targets.iter().any(|item| item.id == target) {
                if let Some(tab) = tab {
                    state.tab = tab;
                }
                if state.editing_target.as_deref() != Some(target.as_str()) {
                    rt.send(rw_core::Command::SetEditingTarget { id: target });
                }
                ctx.request_repaint();
            }
        }

        if !state.modals.any_modal_open() {
            let drop_enabled = self.addons.active().enabled("drag-drop");
            let zones = rw_gui::drop_zones::DropZones::get(&ctx);
            let (has_hovered, dropped, pointer) = ctx.input(|input| {
                (
                    !input.raw.hovered_files.is_empty(),
                    input.raw.dropped_files.clone(),
                    input.pointer.latest_pos(),
                )
            });
            zones.paint_highlights(&ctx, drop_enabled && has_hovered, pointer, &theme);
            if drop_enabled && !dropped.is_empty() {
                handle_file_drops(&zones, &dropped, pointer, self.addons.active(), rt);
            }
        }

        rw_gui::target_pane::show_drag_layer(&ctx, &theme);
        rw_gui::modals::show(&ctx, state, rt, &theme);
        if !state.player_only
            && let Some((err_kind, more_url)) = state.project_load_error.clone()
        {
            state.stage_rect = None;
            rw_gui::modals::project_load_error::show(
                ui,
                viewport,
                err_kind,
                more_url.as_deref(),
                rt,
                &theme,
            );
        }
        if let Some(request) = state.addon_settings.take() {
            let addon = match &request {
                rw_core::AddonSettingsRequest::All => None,
                rw_core::AddonSettingsRequest::Addon(id) => Some(id.as_str()),
            };
            rw_addons::Addons::open_settings(&ctx, addon);
        }
        rt.set_stage_rect(state.stage_rect);
        let paint_eyedropper = self.paint.is_eyedropper_active();
        if paint_eyedropper != self.paint_eyedropper {
            self.paint_eyedropper = paint_eyedropper;
            rt.send(rw_core::Command::Raw {
                method: "setPaintEyedropper".into(),
                args_json: format!("[{paint_eyedropper}]"),
            });
        }
        let overlay_blocking = state.modals.any_modal_open()
            || state.modals.loader.visible
            || self.addons.settings_visible(&ctx)
            || (!state.has_started
                && !state.running
                && (state.player_only || state.embedded || state.fullscreen));
        let popup_rects = rw_theme::foreground_popups(&ctx);
        let popup_open = !popup_rects.is_empty();
        rt.set_stage_input_blocked(overlay_blocking, popup_open, &popup_rects);

        let in_editor = !state.player_only && !state.embedded;
        let editor_drag_style = in_editor && !state.fullscreen;
        if self.last_in_editor != Some(in_editor) {
            self.last_in_editor = Some(in_editor);
            rt.send(rw_core::Command::Raw {
                method: "tw.setInEditor".into(),
                args_json: format!("[{in_editor}]"),
            });
        }
        if self.last_editor_drag_style != Some(editor_drag_style) {
            self.last_editor_drag_style = Some(editor_drag_style);
            rt.send(rw_core::Command::Raw {
                method: "setEditorDragStyle".into(),
                args_json: format!("[{editor_drag_style}]"),
            });
        }
        let browser_fullscreen = !state.embedded
            && state.fullscreen
            && self.addons.active().enabled("fullscreen")
            && self.addons.active().bool_setting("fullscreen", "browserFullscreen");
        if browser_fullscreen != self.browser_fullscreen {
            self.browser_fullscreen = browser_fullscreen;
            self.addons.set_browser_fullscreen(browser_fullscreen);
        }
        if let Some(preferences) = changed_theme {
            #[cfg(target_arch = "wasm32")]
            if capture.is_none() {
                preferences.persist();
            }
            self.apply_theme(&ctx, preferences);
        }
        #[cfg(all(target_arch = "wasm32", feature = "pixeltest"))]
        pixel_test::finish_frame(self, &ctx);
    }
}

fn effective_fullscreen_background(state: &AppState, theme: &Theme) -> Color32 {
    if let Some([r, g, b, a]) = state.fullscreen_background {
        Color32::from_rgba_unmultiplied(r, g, b, a)
    } else {
        theme.fullscreen_background
    }
}

fn dropped_file_meta(file: &egui::DroppedFileHandle) -> (String, String) {
    let name = file
        .path()
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    #[cfg(target_arch = "wasm32")]
    let mime = file.web_file().map(|wf| wf.type_()).unwrap_or_default();
    #[cfg(not(target_arch = "wasm32"))]
    let mime = String::new();
    (name, mime)
}

fn handle_file_drops(
    zones: &rw_gui::drop_zones::DropZones,
    dropped: &[egui::DroppedFileHandle],
    pointer: Option<egui::Pos2>,
    settings: &rw_addons::SettingsStore,
    rt: &mut dyn Runtime,
) {
    use rw_addons::stage::FileDrop;
    use rw_gui::drop_zones::DropZone;

    let zone = pointer
        .and_then(|pos| zones.hit(pos))
        .map_or(DropZone::EditorRoot, |(z, _)| z);

    // Priority check: .sb/.sb2/.sb3 anywhere loads the project.
    if let Some(project_file) = dropped.iter().find(|f| {
        let (name, mime) = dropped_file_meta(f);
        settings.file_drop(&name, &mime) == Some(FileDrop::Project)
    }) {
        #[cfg(target_arch = "wasm32")]
        if let Some(web_file) = project_file.web_file() {
            call_host_drop_files("project", std::slice::from_ref(web_file), false, "fit");
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Ok(bytes) = project_file.bytes() {
            rt.send(rw_core::Command::LoadProject { bytes });
            return;
        }
        let _ = rt;
    }

    let (zone_name, want): (&str, fn(FileDrop) -> bool) = match zone {
        DropZone::SpriteList => ("sprite", |k| {
            matches!(k, FileDrop::Sprite | FileDrop::Image { .. })
        }),
        DropZone::StageSelector => ("stage", |k| matches!(k, FileDrop::Image { .. })),
        DropZone::CostumesList => ("costume", |k| matches!(k, FileDrop::Image { .. })),
        DropZone::SoundsList => ("sound", |k| matches!(k, FileDrop::Sound)),
        DropZone::EditorRoot => return,
    };

    let hd = settings.enabled("better-img-uploads")
        && settings.bool_setting("drag-drop", "use-hd-upload");
    let fitting = settings.hd_upload_fitting();

    #[cfg(target_arch = "wasm32")]
    {
        let files: Vec<web_sys::File> = dropped
            .iter()
            .filter(|f| {
                let (name, mime) = dropped_file_meta(f);
                settings.file_drop(&name, &mime).is_some_and(want)
            })
            .filter_map(|f| f.web_file().cloned())
            .collect();
        if !files.is_empty() {
            call_host_drop_files(zone_name, &files, hd, fitting);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (zone_name, want, hd, fitting, rt);
    }
}

#[cfg(target_arch = "wasm32")]
fn call_host_drop_files(zone: &str, files: &[web_sys::File], hd: bool, hd_fitting: &str) {
    use wasm_bindgen::JsCast;
    let Some(window) = web_sys::window() else {
        return;
    };
    let Ok(host) = js_sys::Reflect::get(&window, &"rustwarpHost".into()) else {
        return;
    };
    let Ok(drop_fn) = js_sys::Reflect::get(&host, &"dropFiles".into()) else {
        return;
    };
    let Some(drop_fn) = drop_fn.dyn_ref::<js_sys::Function>() else {
        return;
    };
    let arr = js_sys::Array::new();
    for file in files {
        arr.push(file);
    }
    let opts = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&opts, &"hd".into(), &wasm_bindgen::JsValue::from_bool(hd));
    let _ = js_sys::Reflect::set(
        &opts,
        &"hdFitting".into(),
        &wasm_bindgen::JsValue::from_str(hd_fitting),
    );
    let _ = drop_fn.call3(&host, &wasm_bindgen::JsValue::from_str(zone), &arr, &opts);
}

/// `containers/green-flag-overlay.jsx` + `components/stage/stage.css`:
/// Shown over the stage before the project has started in player/embed/fullscreen modes.
fn draw_green_flag_overlay(
    ui: &mut Ui,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    frame: Rect,
    radius: f32,
) {
    if state.has_started || state.running {
        return;
    }
    let play = ui
        .interact(frame, ui.scope_id().with("green-flag-overlay"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.painter()
        .rect_filled(frame, CornerRadius::same(radius as u8), Color32::from_black_alpha(64));
    ui.painter().circle(
        frame.center(),
        38.5,
        Color32::from_white_alpha(191),
        Stroke::new(3.0, Color32::WHITE),
    );
    icons::paint(
        ui,
        Icon::GreenFlag,
        Filter::None,
        theme.looks_secondary,
        Rect::from_center_size(frame.center(), vec2(42.0, 44.1875)),
    );
    if play.clicked() {
        state.has_started = true;
        rt.send(rw_core::Command::GreenFlag);
    }
}

fn is_fullscreen_enabled() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.document())
            .map(|d| d.fullscreen_enabled())
            .unwrap_or(true)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        true
    }
}

/// Renders the embedded stage header without a fullscreen button when
/// `document.fullscreenEnabled` is `false` (e.g. `<iframe allowfullscreen="false">`).
fn show_embed_header_no_fullscreen(
    ui: &mut Ui,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    menu_rect: Rect,
) {
    let rtl = rw_i18n::is_rtl();
    let controls_y =
        menu_rect.min.y + (menu_rect.height() - rw_gui::stage_header::controls::HEIGHT) / 2.0;
    let controls_x = if rtl { menu_rect.max.x } else { menu_rect.min.x };
    rw_gui::stage_header::controls::show(
        ui,
        state,
        rt,
        theme,
        pos2(controls_x, controls_y),
        false,
    );
    if state.settings_button {
        const BUTTON_SIZE: f32 = 34.0;
        const STAGE_BUTTON_PADDING: f32 = 7.0;
        let btn_x = if rtl {
            menu_rect.min.x
        } else {
            menu_rect.max.x - BUTTON_SIZE
        };
        let btn_y = menu_rect.min.y + (menu_rect.height() - BUTTON_SIZE) / 2.0;
        let btn_rect = Rect::from_min_size(pos2(btn_x, btn_y), vec2(BUTTON_SIZE, BUTTON_SIZE));
        let resp = ui
            .interact(
                btn_rect,
                ui.scope_id().with("embed_settings_btn_no_fs"),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter()
            .rect_filled(btn_rect, CornerRadius::same(4), theme.ui_white);
        ui.painter().rect_stroke(
            btn_rect,
            CornerRadius::same(4),
            Stroke::new(1.0, theme.ui_black_transparent),
            StrokeKind::Inside,
        );
        icons::paint(
            ui,
            Icon::Settings,
            Filter::None,
            theme.looks_secondary,
            btn_rect.shrink(STAGE_BUTTON_PADDING),
        );
        if resp.clicked() {
            state.modals.open(rw_core::ModalKind::Settings);
        }
    }
}

/// 埋め込みモード（`playground/embed.jsx`、`?embed` / `#embed`）。
fn show_embed(
    ui: &mut egui::Ui,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    viewport: Rect,
    addons: &mut rw_addons::Addons,
) {
    // TurboWarp's `playground/embed.jsx` only runs addons when `?addons=` is supplied.
    let use_addons = addons.active().is_forced();
    let stage_radius = if use_addons {
        addons.active().stage_radius(STAGE_RADIUS as f32)
    } else {
        STAGE_RADIUS as f32
    };
    let custom = state.custom_stage_size;
    let (stage_width, stage_height) = fullscreen_stage_dimensions(viewport, custom);

    let header_rect = Rect::from_min_size(viewport.min, vec2(viewport.width(), HEADER_HEIGHT));
    let frame_w = stage_width + STAGE_BORDER * 2.0;
    let frame_x = ((viewport.width() - frame_w) / 2.0).floor();
    let menu_rect = Rect::from_min_size(
        pos2(frame_x + STAGE_BORDER, viewport.min.y),
        vec2(stage_width, HEADER_HEIGHT),
    );
    let wrapper = Rect::from_min_max(
        pos2(viewport.min.x, viewport.min.y + HEADER_HEIGHT),
        viewport.max,
    );
    let frame = Rect::from_min_size(
        pos2(frame_x, wrapper.min.y + FULLSCREEN_STAGE_PADDING),
        vec2(frame_w, stage_height + STAGE_BORDER * 2.0),
    );

    if state.fullscreen {
        let bg = effective_fullscreen_background(state, theme);
        ui.painter().rect_filled(header_rect, 0.0, bg);
        paint_stage_surround(ui, wrapper, frame, bg, stage_radius);
    }

    let header_layout = StageHeaderLayout::embedded(menu_rect);
    let fs_allowed = is_fullscreen_enabled();
    component_ui(ui, header_rect, |ui| {
        if !fs_allowed {
            show_embed_header_no_fullscreen(ui, state, rt, theme, menu_rect);
        } else if use_addons {
            rw_gui::stage_header::show_with_addons(ui, state, rt, theme, header_layout, addons);
        } else {
            rw_gui::stage_header::show(ui, state, rt, theme, header_layout);
        }
    });

    draw_stage_frame(ui, frame, theme, stage_radius);
    if let Some((err_kind, more_url)) = state.project_load_error.clone() {
        state.stage_rect = None;
        rw_gui::modals::project_load_error::show(
            ui,
            viewport,
            err_kind,
            more_url.as_deref(),
            rt,
            theme,
        );
    } else {
        if use_addons {
            addons.paint_gamepad_cursor(ui, frame.shrink(STAGE_BORDER), custom.width, custom.height);
        }
        state.stage_rect = Some(rect_to_array(frame.shrink(STAGE_BORDER)));

        draw_green_flag_overlay(ui, state, rt, theme, frame, stage_radius);
    }

    if state.fullscreen && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.fullscreen = false;
    }
}

fn show_player(
    ui: &mut Ui,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    viewport: Rect,
    pixel_capture: bool,
    addons: &mut rw_addons::Addons,
) -> Option<Preferences> {
    let changed_theme = rw_gui::menu_bar::show_player(ui, state, rt, theme);
    let (width, height) = stage_dimensions(DisplaySize::Full, state.custom_stage_size);
    let stage_col_w = width.max(480.0) + 2.0;
    let menu = Rect::from_min_size(
        pos2(
            ((viewport.width() - stage_col_w) / 2.0).floor(),
            metrics::MENU_BAR_HEIGHT + metrics::SPACE,
        ),
        vec2(stage_col_w, HEADER_HEIGHT),
    );
    let frame_w = width + 2.0;
    let frame_x = (menu.min.x + (menu.width() - frame_w) / 2.0).floor();
    let frame = Rect::from_min_size(pos2(frame_x, menu.bottom()), vec2(frame_w, height + 2.0));
    let body = Rect::from_min_max(
        viewport.min + vec2(0.0, metrics::MENU_BAR_HEIGHT),
        viewport.max,
    );
    let stage_radius = addons.active().stage_radius(STAGE_RADIUS as f32);
    paint_stage_surround(ui, body, frame, theme.page_background, stage_radius);
    component_ui(ui, menu, |ui| {
        rw_gui::stage_header::show_player_with_addons(ui, state, rt, theme, menu, addons)
    });
    draw_stage_frame(ui, frame, theme, stage_radius);
    if let Some((err_kind, more_url)) = state.project_load_error.clone() {
        state.stage_rect = None;
        rw_gui::modals::project_load_error::show(
            ui,
            frame.shrink(STAGE_BORDER),
            err_kind,
            more_url.as_deref(),
            rt,
            theme,
        );
    } else {
        addons.paint_gamepad_cursor(
            ui,
            frame.shrink(STAGE_BORDER),
            state.custom_stage_size.width,
            state.custom_stage_size.height,
        );
        state.stage_rect = Some(rect_to_array(frame.shrink(STAGE_BORDER)));

        draw_green_flag_overlay(ui, state, rt, theme, frame, stage_radius);
    }

    let project_input = Rect::from_min_size(
        frame.left_bottom() + vec2(0.0, 8.0),
        vec2(width + 6.0, 34.0),
    );
    let input_id = egui::Id::unique("tw_player_project_input");
    let input_style = TextStyle::gui(23.0).line_height(32.0);
    let show_tooltip = if pixel_capture {
        ui.painter().rect_stroke(
            project_input,
            4,
            Stroke::new(1.0, Color32::from_rgb(0, 95, 204)),
            StrokeKind::Outside,
        );
        text::paint_aligned(
            ui.painter(),
            pos2(project_input.left() + 2.0, project_input.center().y),
            egui::Align2::LEFT_CENTER,
            "https://scratch.mit.edu/projects/",
            input_style,
            theme.text_primary,
        );
        true
    } else {
        let last_id_key = input_id.with("last_project_id");
        let last_id = ui.ctx().data(|d| d.get_temp::<Option<String>>(last_id_key));
        let mut text_val = if last_id.as_ref() != Some(&state.project_id) {
            ui.ctx()
                .data_mut(|d| d.insert_temp(last_id_key, state.project_id.clone()));
            format!(
                "https://scratch.mit.edu/projects/{}",
                state.project_id.as_deref().unwrap_or("")
            )
        } else {
            ui.ctx()
                .data(|d| d.get_temp::<String>(input_id))
                .unwrap_or_else(|| {
                    format!(
                        "https://scratch.mit.edu/projects/{}",
                        state.project_id.as_deref().unwrap_or("")
                    )
                })
        };
        let bg_resp = ui
            .interact(
                project_input,
                ui.scope_id().with("tw_player_project_input_bg"),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::Text);
        if bg_resp.clicked() {
            ui.memory_mut(|m| m.request_focus(input_id));
        }
        let focused = ui.memory(|m| m.has_focus(input_id));
        if focused {
            ui.painter().rect_stroke(
                project_input,
                4,
                Stroke::new(1.0, Color32::from_rgb(0, 95, 204)),
                StrokeKind::Outside,
            );
            let resp = ui.add(
                TextInput::unframed(
                    &mut text_val,
                    project_input.shrink2(vec2(2.0, 1.0)),
                    input_style,
                    theme.text_primary,
                )
                .width(project_input.width() - 4.0)
                .id(input_id),
            );
            let submitted =
                resp.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter));
            if submitted {
                let trimmed = text_val.trim();
                if let Some(id) = extract_scratch_id(trimmed) {
                    if state.project_id.as_deref() != Some(id.as_str()) {
                        rt.send(rw_core::Command::LoadProjectId { id });
                    }
                } else if (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
                    && !trimmed.starts_with("https://scratch.mit.edu/projects/")
                {
                    rt.send(rw_core::Command::LoadProjectUrl {
                        url: trimmed.to_owned(),
                    });
                }
            }
        } else {
            text::paint_aligned(
                &ui.painter().with_clip_rect(project_input),
                pos2(project_input.left() + 2.0, project_input.center().y),
                egui::Align2::LEFT_CENTER,
                &text_val,
                input_style,
                theme.text_primary.gamma_multiply(0.5),
            );
        }
        ui.ctx().data_mut(|d| d.insert_temp(input_id, text_val));
        focused || state.project_id.is_none()
    };

    if show_tooltip {
        let tooltip = rw_i18n::t(
            "tw.input.tooltip",
            "Copy and paste a Scratch project link here!",
        );
        let tooltip_style = TextStyle::gui(13.0).bold().line_height(15.0);
        let tooltip_size = text::measure(ui.ctx(), &tooltip, tooltip_style) + vec2(32.0, 18.0);
        let tooltip_rect = Rect::from_center_size(
            pos2(
                project_input.center().x,
                project_input.top() - 12.0 - tooltip_size.y / 2.0,
            ),
            tooltip_size,
        );
        let tooltip_fill = theme.extensions_primary;
        ui.painter().add(
            rw_theme::shadows::FEATURED_PROJECT
                .egui(theme.shadow)
                .as_shape(tooltip_rect, 3),
        );
        ui.painter().rect_filled(tooltip_rect, 3, tooltip_fill);
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                tooltip_rect.center_bottom() - vec2(6.0, 1.0),
                tooltip_rect.center_bottom() + vec2(6.0, -1.0),
                tooltip_rect.center_bottom() + vec2(0.0, 6.0),
            ],
            tooltip_fill,
            Stroke::NONE,
        ));
        text::paint_aligned(
            ui.painter(),
            tooltip_rect.center(),
            egui::Align2::CENTER_CENTER,
            tooltip,
            tooltip_style,
            Color32::WHITE,
        );
    }

    let description = rw_i18n::t_args(
        "tw.home.description",
        "{APP_NAME} is a Scratch mod that compiles projects to JavaScript to make them run really fast. Try it out by inputting a project ID or URL above or choosing a featured project below.",
        &[("APP_NAME", "TurboWarp")],
    );
    let description_layout = text::layout(
        ui.ctx(),
        &description,
        TextStyle::gui(16.0).line_height(24.0),
        text::Overflow::Wrap(width + 2.0),
    );
    if pixel_capture {
        description_layout.paint(
            ui.painter(),
            pos2(frame.left(), project_input.bottom() + 8.0),
            theme.page_foreground,
        );
    } else {
        let below_rect = Rect::from_min_max(
            pos2(viewport.left(), project_input.bottom() + 8.0),
            viewport.max,
        );
        if below_rect.is_positive() {
            component_ui(ui, below_rect, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("tw_player_below_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let col_w = width + 2.0;
                        let col_x = frame.left();
                        let top_y = ui.cursor().top();
                        description_layout.paint(
                            ui.painter(),
                            pos2(col_x, top_y),
                            theme.page_foreground,
                        );
                        let mut y = top_y + description_layout.size.y + 24.0;
                        y = paint_player_footer(ui, col_x, y, col_w, theme);
                        ui.allocate_exact_size(
                            vec2(viewport.width(), (y - top_y + 16.0).max(0.0)),
                            Sense::hover(),
                        );
                    });
            });
        }
    }
    changed_theme
}

fn paint_player_footer(ui: &mut Ui, col_x: f32, mut y: f32, col_w: f32, theme: &Theme) -> f32 {
    let muted = theme.page_foreground.gamma_multiply(0.75);
    let link_color = theme.link_color;
    let body_style = TextStyle::gui(13.0).line_height(18.0);

    ui.painter().line_segment(
        [pos2(col_x, y), pos2(col_x + col_w, y)],
        Stroke::new(1.0, theme.ui_black_transparent),
    );
    y += 14.0;

    let disclaimer = rw_i18n::t_args(
        "tw.footer.disclaimer",
        "{APP_NAME} is not affiliated with Scratch, the Scratch Team, or the Scratch Foundation.",
        &[("APP_NAME", "TurboWarp")],
    );
    let d1 = text::layout(ui.ctx(), &disclaimer, body_style, text::Overflow::Wrap(col_w));
    d1.paint(ui.painter(), pos2(col_x, y), muted);
    y += d1.size.y + 8.0;

    let scratch_disclaimer = rw_i18n::t_args(
        "tw.footer.scratchDisclaimer",
        "Scratch is a project of the Scratch Foundation. It is available for free at {scratchDotOrg}.",
        &[("scratchDotOrg", "https://scratch.org/")],
    );
    let d2 = text::layout(
        ui.ctx(),
        &scratch_disclaimer,
        body_style,
        text::Overflow::Wrap(col_w),
    );
    d2.paint(ui.painter(), pos2(col_x, y), muted);
    y += d2.size.y + 14.0;

    let cols: [Vec<(String, &'static str)>; 3] = [
        vec![(
            rw_i18n::t("tw.footer.credits", "Credits"),
            "https://turbowarp.org/credits.html",
        )],
        vec![
            ("TurboWarp Desktop".into(), "https://desktop.turbowarp.org/"),
            ("TurboWarp Packager".into(), "https://packager.turbowarp.org/"),
            (
                rw_i18n::t("tw.footer.embed", "Embedding"),
                "https://docs.turbowarp.org/embedding",
            ),
            (
                rw_i18n::t("tw.footer.parameters", "URL Parameters"),
                "https://docs.turbowarp.org/url-parameters",
            ),
            (
                rw_i18n::t("tw.footer.documentation", "Documentation"),
                "https://docs.turbowarp.org/",
            ),
        ],
        vec![
            (
                rw_i18n::t("tw.feedback", "Feedback & Bugs"),
                "https://scratch.mit.edu/users/GarboMuffin/#comments",
            ),
            (
                rw_i18n::t("tw.code", "Source Code"),
                "https://github.com/TurboWarp/",
            ),
            (
                rw_i18n::t("tw.privacy", "Privacy Policy"),
                "https://turbowarp.org/privacy.html",
            ),
        ],
    ];

    let col_step = col_w / 3.0;
    let mut max_col_y = y;
    for (ci, items) in cols.iter().enumerate() {
        let cx = col_x + ci as f32 * col_step;
        let mut cy = y;
        for (li, (label, url)) in items.iter().enumerate() {
            let size = text::measure(ui.ctx(), label, body_style);
            let rect = Rect::from_min_size(pos2(cx, cy), vec2(size.x.min(col_step - 8.0), 20.0));
            let resp = ui
                .interact(rect, ui.scope_id().with(("tw_footer_link", ci, li)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            text::paint_aligned(
                ui.painter(),
                pos2(rect.left(), rect.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                body_style,
                link_color,
            );
            if resp.hovered() {
                ui.painter().line_segment(
                    [
                        pos2(rect.left(), rect.bottom() - 2.0),
                        pos2(rect.right(), rect.bottom() - 2.0),
                    ],
                    Stroke::new(1.0, link_color),
                );
            }
            if resp.clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(*url));
            }
            cy += 22.0;
        }
        max_col_y = max_col_y.max(cy);
    }
    max_col_y + 12.0
}

fn extract_scratch_id(input: &str) -> Option<String> {
    let digits: String = input
        .split(|c: char| !c.is_ascii_digit())
        .find(|s| !s.is_empty())?
        .to_owned();
    (!digits.is_empty()).then_some(digits)
}

/// 全画面表示を描き、`state.stage_rect` を全画面のステージに更新する。
fn show_fullscreen(
    ui: &mut egui::Ui,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    viewport: Rect,
    addons: &mut rw_addons::Addons,
) {
    let custom = state.custom_stage_size;
    let toolbar = if addons.active().enabled("fullscreen") {
        addons.active().string_setting("fullscreen", "toolbar")
    } else { "show" };
    let toolbar_in_layout = toolbar != "hide" && toolbar != "hover";
    let header_height = if toolbar_in_layout { HEADER_HEIGHT } else { 0.0 };
    let toolbar_visible = toolbar_in_layout || (toolbar == "hover"
        && ui.ctx().pointer_hover_pos().is_some_and(|pointer| pointer.y <= viewport.top() + HEADER_HEIGHT));
    let stage_viewport = Rect::from_min_max(viewport.min, viewport.max + vec2(0.0, HEADER_HEIGHT - header_height));
    let (stage_width, stage_height) = fullscreen_stage_dimensions(stage_viewport, custom);

    // `.stage-header-wrapper-overlay { position: fixed; top: 0; left: 0; right: 0 }`
    let header_rect = Rect::from_min_size(viewport.min, vec2(viewport.width(), HEADER_HEIGHT));
    let frame_w = stage_width + STAGE_BORDER * 2.0;
    let frame_x = ((viewport.width() - frame_w) / 2.0).floor();
    // `.stage-menu-wrapper { width: stageDimensions.width; margin: auto }`
    let menu_rect = Rect::from_min_size(
        pos2(frame_x + STAGE_BORDER, viewport.min.y),
        vec2(stage_width, HEADER_HEIGHT),
    );

    // `.stage-wrapper.full-screen { top: $stage-menu-height; left: 0; right: 0; bottom: 0;
    //                              background-color: $fullscreen-background; padding: 3px }`
    let wrapper = Rect::from_min_max(
        pos2(viewport.min.x, viewport.min.y + header_height),
        viewport.max,
    );
    let frame = Rect::from_min_size(
        pos2(frame_x, wrapper.min.y + FULLSCREEN_STAGE_PADDING),
        vec2(frame_w, stage_height + STAGE_BORDER * 2.0),
    );
    // ステージの矩形は透明のまま残す（下の canvas を見せる）。
    let stage_radius = addons.active().stage_radius(STAGE_RADIUS as f32);
    let bg = effective_fullscreen_background(state, theme);
    paint_stage_surround(ui, wrapper, frame, bg, stage_radius);

    let header_layout = StageHeaderLayout::overlay(menu_rect, false);
    if toolbar_visible {
        component_ui(ui, header_rect, |ui| {
            rw_gui::stage_header::show_with_addons(ui, state, rt, theme, header_layout, addons);
        });
    }

    // `align-items: center` で横方向だけ中央寄せ。上は padding 3px。
    draw_stage_frame(ui, frame, theme, stage_radius);
    if let Some((err_kind, more_url)) = state.project_load_error.clone() {
        state.stage_rect = None;
        rw_gui::modals::project_load_error::show(
            ui,
            viewport,
            err_kind,
            more_url.as_deref(),
            rt,
            theme,
        );
    } else {
        addons.paint_gamepad_cursor(ui, frame.shrink(STAGE_BORDER), custom.width, custom.height);
        state.stage_rect = Some(rect_to_array(frame.shrink(STAGE_BORDER)));

        if state.player_only {
            draw_green_flag_overlay(ui, state, rt, theme, frame, stage_radius);
        }
    }

    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.fullscreen = false;
    }
}

fn rect_to_array(rect: Rect) -> [f32; 4] {
    [rect.min.x, rect.min.y, rect.width(), rect.height()]
}

/// 子 UI を `rect` に固定して描く。クリップも `rect` に合わせる。
fn component_ui<R>(ui: &mut egui::Ui, rect: Rect, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(rect.intersect(child.clip_rect()));
    add_contents(&mut child)
}

/// `area` を `color` で塗る。`frame`（ステージの外枠）の内側は透明のまま残し、
/// 下の scratch-render canvas を見せる。角丸の外側だけを塗る。
fn paint_stage_surround(ui: &Ui, area: Rect, frame: Rect, color: Color32, radius: f32) {
    let painter = ui.painter();
    let strips = [
        // 上
        Rect::from_min_max(area.min, pos2(area.max.x, frame.min.y)),
        // 下
        Rect::from_min_max(pos2(area.min.x, frame.max.y), area.max),
        // 左
        Rect::from_min_max(
            pos2(area.min.x, frame.min.y),
            pos2(frame.min.x, frame.max.y),
        ),
        // 右
        Rect::from_min_max(
            pos2(frame.max.x, frame.min.y),
            pos2(area.max.x, frame.max.y),
        ),
    ];
    for strip in strips {
        let strip = strip.intersect(area);
        if strip.is_positive() {
            painter.rect_filled(strip, 0.0, color);
        }
    }

    // ステージ枠の角（角丸の外側）を背景で埋める。
    if frame.intersects(area) {
        let ppp = ui.ctx().pixels_per_point();
        let fractional = (ppp - ppp.round()).abs() > 1e-3;
        let outer_bleed = if fractional { 1.0 / ppp } else { 0.0 };
        let inner_bleed = if fractional { 0.5 / ppp } else { 0.0 };
        paint_rounded_corner_masks(painter, frame, area, radius, outer_bleed, color);
        // 枠の 1px リングも背景で埋める。CSS では border が親の背景色の上に
        // 半透明で乗るので、透明な egui canvas のままだと色が変わってしまう。
        paint_stage_ring(
            painter,
            frame,
            area,
            radius,
            STAGE_BORDER + inner_bleed,
            outer_bleed,
            color,
        );
    }
}

/// 角丸矩形の外周と、そこから `width` 内側の角丸矩形の間のリングを塗る。
fn paint_stage_ring(
    painter: &egui::Painter,
    rect: Rect,
    area: Rect,
    radius: f32,
    width: f32,
    outer_bleed: f32,
    color: Color32,
) {
    const SEGMENTS: usize = 8;
    let inner_radius = (radius - width).max(0.0);
    let mut mesh = egui::epaint::Mesh::default();
    let mut quad = |a: egui::Pos2, b: egui::Pos2, c: egui::Pos2, d: egui::Pos2| {
        let base = mesh.vertices.len() as u32;
        for point in [a, b, c, d] {
            mesh.colored_vertex(point, color);
        }
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base + 2, base + 1, base + 3);
    };

    let top_outer = (rect.min.y - outer_bleed).max(area.min.y);
    let bottom_outer = (rect.max.y + outer_bleed).min(area.max.y);
    let left_outer = (rect.min.x - outer_bleed).max(area.min.x);
    let right_outer = (rect.max.x + outer_bleed).min(area.max.x);

    // 直線部分
    quad(
        pos2(rect.min.x + radius, top_outer),
        pos2(rect.max.x - radius, top_outer),
        pos2(rect.min.x + radius, rect.min.y + width),
        pos2(rect.max.x - radius, rect.min.y + width),
    );
    quad(
        pos2(rect.min.x + radius, rect.max.y - width),
        pos2(rect.max.x - radius, rect.max.y - width),
        pos2(rect.min.x + radius, bottom_outer),
        pos2(rect.max.x - radius, bottom_outer),
    );
    quad(
        pos2(left_outer, rect.min.y + radius),
        pos2(rect.min.x + width, rect.min.y + radius),
        pos2(left_outer, rect.max.y - radius),
        pos2(rect.min.x + width, rect.max.y - radius),
    );
    quad(
        pos2(rect.max.x - width, rect.min.y + radius),
        pos2(right_outer, rect.min.y + radius),
        pos2(rect.max.x - width, rect.max.y - radius),
        pos2(right_outer, rect.max.y - radius),
    );

    // 角のリング
    let corners = [
        (pos2(rect.min.x + radius, rect.min.y + radius), 180.0_f32),
        (pos2(rect.max.x - radius, rect.min.y + radius), 270.0),
        (pos2(rect.max.x - radius, rect.max.y - radius), 0.0),
        (pos2(rect.min.x + radius, rect.max.y - radius), 90.0),
    ];
    for (center, start) in corners {
        for step in 0..SEGMENTS {
            let a0 = (start + 90.0 * step as f32 / SEGMENTS as f32).to_radians();
            let a1 = (start + 90.0 * (step + 1) as f32 / SEGMENTS as f32).to_radians();
            let outer0 = center + vec2(a0.cos(), a0.sin()) * radius;
            let outer1 = center + vec2(a1.cos(), a1.sin()) * radius;
            let inner0 = center + vec2(a0.cos(), a0.sin()) * inner_radius;
            let inner1 = center + vec2(a1.cos(), a1.sin()) * inner_radius;
            quad(outer0, outer1, inner0, inner1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// 角丸矩形の 4 つの角について、外接矩形と角丸の間の隙間を塗る。
fn paint_rounded_corner_masks(
    painter: &egui::Painter,
    rect: Rect,
    area: Rect,
    radius: f32,
    outer_bleed: f32,
    color: Color32,
) {
    const SEGMENTS: usize = 8;
    let top_outer = (rect.min.y - outer_bleed).max(area.min.y);
    let bottom_outer = (rect.max.y + outer_bleed).min(area.max.y);
    let left_outer = (rect.min.x - outer_bleed).max(area.min.x);
    let right_outer = (rect.max.x + outer_bleed).min(area.max.x);
    let corners = [
        (
            pos2(left_outer, top_outer),
            pos2(left_outer, rect.min.y + radius),
            pos2(rect.min.x + radius, top_outer),
            pos2(rect.min.x + radius, rect.min.y + radius),
            180.0_f32,
        ),
        (
            pos2(right_outer, top_outer),
            pos2(rect.max.x - radius, top_outer),
            pos2(right_outer, rect.min.y + radius),
            pos2(rect.max.x - radius, rect.min.y + radius),
            270.0,
        ),
        (
            pos2(right_outer, bottom_outer),
            pos2(right_outer, rect.max.y - radius),
            pos2(rect.max.x - radius, bottom_outer),
            pos2(rect.max.x - radius, rect.max.y - radius),
            0.0,
        ),
        (
            pos2(left_outer, bottom_outer),
            pos2(rect.min.x + radius, bottom_outer),
            pos2(left_outer, rect.max.y - radius),
            pos2(rect.min.x + radius, rect.max.y - radius),
            90.0,
        ),
    ];
    for (corner, start_edge, end_edge, center, start) in corners {
        let mut mesh = egui::epaint::Mesh::default();
        let corner_index = mesh.vertices.len() as u32;
        mesh.colored_vertex(corner, color);
        let mut previous: Option<u32> = None;
        let mut push_edge = |point: egui::Pos2| {
            let index = mesh.vertices.len() as u32;
            mesh.colored_vertex(point, color);
            if let Some(prev) = previous {
                mesh.add_triangle(corner_index, prev, index);
            }
            previous = Some(index);
        };
        if outer_bleed > 0.0 {
            push_edge(start_edge);
        }
        for step in 0..=SEGMENTS {
            let angle = (start + 90.0 * step as f32 / SEGMENTS as f32).to_radians();
            push_edge(center + vec2(angle.cos(), angle.sin()) * radius);
        }
        if outer_bleed > 0.0 {
            push_edge(end_edge);
        }
        painter.add(egui::Shape::mesh(mesh));
    }
}

/// `.stage { border: 1px solid $ui-black-transparent; border-radius: $space }`
fn draw_stage_frame(ui: &Ui, frame: Rect, theme: &Theme, radius: f32) {
    ui.painter().rect_stroke(
        frame,
        CornerRadius::same(radius as u8),
        Stroke::new(STAGE_BORDER, theme.ui_black_transparent),
        StrokeKind::Inside,
    );
}

/// `.sa-find-bar` / `.sa-find-wrapper` placement next to the editor tabs.
/// Matches `find-bar/userstyle.css` (`margin-left: 1em`, `height: 2rem`, `max-width: 16em`
/// relative to `.tab-list`'s `font-size: 0.80rem` = 12.8px) while shrinking cleanly on
/// narrow viewports (e.g. 4-tab `variable-manager` layouts at 1024px) so it never overlaps
/// the stage column.
fn find_bar_rect(tabs_end: f32, tab_list: Rect, tab_panel: Rect, rtl: bool) -> Option<Rect> {
    const TAB_LIST_EM: f32 = 12.8; // 0.80rem in gui.css `.tab-list`
    const MARGIN: f32 = TAB_LIST_EM; // `margin-left: 1em`
    const EDGE_PAD: f32 = 4.0;
    const MIN_WIDTH: f32 = 48.0;
    const MAX_WIDTH: f32 = 16.0 * TAB_LIST_EM; // `max-width: 16em` = 204.8px
    const WRAPPER_HEIGHT: f32 = 32.0; // `height: 2rem`

    let top = tab_list.top() + ((tab_list.height() - WRAPPER_HEIGHT) * 0.5).floor();
    if rtl {
        let right = tabs_end - MARGIN;
        let left_limit = tab_panel.left() + EDGE_PAD;
        let available = right - left_limit;
        (available >= MIN_WIDTH).then(|| {
            let width = available.min(MAX_WIDTH);
            Rect::from_min_size(pos2(right - width, top), vec2(width, WRAPPER_HEIGHT))
        })
    } else {
        let left = tabs_end + MARGIN;
        let right_limit = tab_panel.right() - EDGE_PAD;
        let available = right_limit - left;
        (available >= MIN_WIDTH).then(|| {
            let width = available.min(MAX_WIDTH);
            Rect::from_min_size(pos2(left, top), vec2(width, WRAPPER_HEIGHT))
        })
    }
}

/// Code / Costumes / Sounds (/ Variables) のタブ。react-tabs + gui.css の見た目を再現する。
fn show_tabs(
    ui: &mut Ui,
    state: &mut AppState,
    theme: &Theme,
    list: Rect,
    variable_manager: bool,
    compact: rw_addons::theme::CompactMetrics,
) -> f32 {
    let target_is_stage = state
        .editing()
        .map(|target| target.is_stage)
        .unwrap_or(false);
    let costumes_label = if target_is_stage {
        rw_i18n::t("gui.gui.backdropsTab", "Backdrops")
    } else {
        rw_i18n::t("gui.gui.costumesTab", "Costumes")
    };
    let mut items: Vec<(EditorTab, String, Option<Icon>)> = vec![
        (
            EditorTab::Code,
            rw_i18n::t("gui.gui.codeTab", "Code"),
            Some(Icon::Code),
        ),
        (EditorTab::Costumes, costumes_label, Some(Icon::Costumes)),
        (
            EditorTab::Sounds,
            rw_i18n::t("gui.gui.soundsTab", "Sounds"),
            Some(Icon::Sounds),
        ),
    ];
    if variable_manager {
        items.push((
            EditorTab::Variables,
            rw_i18n::addon_msg_or("variable-manager/variables", "Variables").to_string(),
            None,
        ));
    }

    // `.tab-list` の幅に対して flex-grow:1 で等分する。ただし nowrap の
    // 最小幅よりは縮まないので、だいたい内容幅で並ぶ。
    let font = TextStyle::gui(12.0).weight(Weight::Medium);
    let icon_span = if compact.hide_tab_icons { 0.0 } else { 22.0 + 2.0 };
    let base_widths: Vec<f32> = items
        .iter()
        .map(|(_, label, _)| {
            let text_width = text::measure(ui.ctx(), label, font).x;
            // 左右 padding 20px + 左右 border 1px + アイコン 22px + margin 2px
            42.0 + icon_span + text_width
        })
        .collect();
    let margins: Vec<f32> = (0..items.len())
        .map(|i| if i == 0 { 0.0 } else { -metrics::SPACE })
        .collect();
    let occupied: f32 = base_widths
        .iter()
        .zip(margins.iter())
        .map(|(width, margin)| width + margin)
        .sum();
    let free = list.width() - occupied;
    let grow = if free > 0.0 {
        free / items.len() as f32
    } else {
        0.0
    };

    let selected = state.tab;
    let rtl = rw_i18n::is_rtl();
    let mut rects = vec![Rect::ZERO; items.len()];
    let tabs_end = if rtl {
        let mut x = list.max.x;
        for (index, width) in base_widths.iter().enumerate() {
            if index > 0 {
                x -= margins[index];
            }
            let width = width + grow;
            let height = list.height() * if items[index].0 == selected { 0.9 } else { 0.8 };
            let bottom = list.max.y + 1.0;
            rects[index] = Rect::from_min_size(pos2(x - width, bottom - height), vec2(width, height));
            x -= width;
        }
        x
    } else {
        let mut x = list.min.x;
        for (index, width) in base_widths.iter().enumerate() {
            if index > 0 {
                x += margins[index];
            }
            let width = width + grow;
            let height = list.height() * if items[index].0 == selected { 0.9 } else { 0.8 };
            // react-tabs の `.react-tabs__tab { bottom: -1px }`
            let bottom = list.max.y + 1.0;
            rects[index] = Rect::from_min_size(pos2(x, bottom - height), vec2(width, height));
            x += width;
        }
        x
    };

    // z-index: 後ろのタブほど下、選択中は最前面。
    for index in (0..items.len()).rev() {
        if items[index].0 != selected {
            draw_tab(
                ui,
                state,
                &items[index],
                rects[index],
                false,
                theme,
                font,
                rtl,
                compact,
            );
        }
    }
    if let Some(index) = items.iter().position(|item| item.0 == selected) {
        draw_tab(
            ui,
            state,
            &items[index],
            rects[index],
            true,
            theme,
            font,
            rtl,
            compact,
        );
    }
    tabs_end
}

#[allow(clippy::too_many_arguments)]
fn draw_tab(
    ui: &mut Ui,
    state: &mut AppState,
    item: &(EditorTab, String, Option<Icon>),
    rect: Rect,
    selected: bool,
    theme: &Theme,
    font: TextStyle,
    rtl: bool,
    compact: rw_addons::theme::CompactMetrics,
) {
    let (tab, label, icon) = (&item.0, &item.1, item.2);
    let response = ui
        .interact(
            rect,
            ui.scope_id().with(("gui_tab", item.0 as u8)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = response.hovered();

    let tab_radius = if compact.active {
        compact.tab_radius as u8
    } else {
        TAB_RADIUS
    };
    let radius = CornerRadius {
        nw: tab_radius,
        ne: tab_radius,
        sw: 0,
        se: 0,
    };
    let background = if selected {
        theme.ui_white
    } else if hovered {
        // `.tab:hover { background-color: $ui-primary }`
        theme.ui_primary
    } else {
        theme.ui_tertiary
    };
    let painter = ui.painter();
    painter.rect_filled(rect, radius, background);
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, theme.ui_black_transparent),
        StrokeKind::Inside,
    );

    // padding: 0.125rem 1.25rem 0; border 1px
    let content = Rect::from_min_max(
        pos2(rect.min.x + 1.0 + 20.0, rect.min.y + 1.0 + 2.0),
        pos2(rect.max.x - 1.0 - 20.0, rect.max.y - 1.0),
    );
    let text_width = text::measure(ui.ctx(), label, font).x;
    let center_y = content.center().y;
    let text_pos = if compact.hide_tab_icons {
        pos2(content.center().x - text_width / 2.0, center_y)
    } else {
        let group_width = 22.0 + 2.0 + text_width;
        let group_left = content.center().x - group_width / 2.0;
        let (icon_rect, text_pos) = if rtl {
            let icon_x = group_left + text_width + 2.0;
            (
                Rect::from_min_size(pos2(icon_x, center_y - 11.0), vec2(22.0, 22.0)),
                pos2(group_left, center_y),
            )
        } else {
            (
                Rect::from_min_size(pos2(group_left, center_y - 11.0), vec2(22.0, 22.0)),
                pos2(group_left + 24.0, center_y),
            )
        };
        let filter = if selected {
            Filter::Accent
        } else {
            Filter::Gray
        };
        if let Some(icon) = icon {
            // `[dir="rtl"] .tab:nth-of-type(1) img, .tab:nth-of-type(3) img { transform: scaleX(-1) }`
            if rtl && matches!(tab, EditorTab::Code | EditorTab::Sounds) {
                icons::paint_flipped(ui, icon, filter, theme.looks_secondary, icon_rect);
            } else {
                icons::paint(ui, icon, filter, theme.looks_secondary, icon_rect);
            }
        } else {
            let tint = if selected {
                theme.looks_secondary
            } else {
                theme.text_primary.gamma_multiply(0.6)
            };
            rw_addons::variable_manager::tab_icon()
                .tint(tint)
                .paint_at(ui, icon_rect.shrink(3.0));
        }
        text_pos
    };

    let text_color = if selected {
        theme.looks_secondary
    } else {
        theme.text_primary
    };
    text::paint_aligned(
        painter,
        text_pos,
        egui::Align2::LEFT_CENTER,
        label,
        font,
        text_color,
    );

    if response.clicked() {
        state.tab = *tab;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewport(width: f32, height: f32) -> Rect {
        Rect::from_min_size(pos2(0.0, 0.0), vec2(width, height))
    }

    fn assert_close(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 0.01, "{actual} != {expected}");
    }

    #[test]
    fn layout_1280x720_full_stage() {
        let layout = Layout::new(viewport(1280.0, 720.0), StageSize::default(), StageSizeMode::Full);
        assert_eq!(layout.menu_bar, Rect::from_min_max(pos2(0.0, 0.0), pos2(1280.0, 48.0)));
        assert_eq!(layout.body, Rect::from_min_max(pos2(0.0, 48.0), pos2(1280.0, 720.0)));
        assert_eq!(layout.tab_list, Rect::from_min_max(pos2(0.0, 48.0), pos2(250.0, 92.0)));
        assert_eq!(layout.tab_panel, Rect::from_min_max(pos2(0.0, 92.0), pos2(782.0, 720.0)));
        assert_eq!(layout.stage_header, Rect::from_min_max(pos2(790.0, 48.0), pos2(1272.0, 92.0)));
        assert_eq!(layout.stage_frame, Rect::from_min_size(pos2(790.0, 92.0), vec2(482.0, 362.0)));
        assert_eq!(layout.stage_rect, Rect::from_min_size(pos2(791.0, 93.0), vec2(480.0, 360.0)));
        assert_eq!(layout.target_wrapper, Rect::from_min_max(pos2(790.0, 462.0), pos2(1272.0, 720.0)));
    }

    #[test]
    fn layout_small_stage() {
        let layout = Layout::new(viewport(1280.0, 720.0), StageSize::default(), StageSizeMode::Small);
        assert_eq!(layout.stage_rect, Rect::from_min_size(pos2(1031.0, 93.0), vec2(240.0, 180.0)));
        assert_eq!(layout.stage_frame, Rect::from_min_size(pos2(1030.0, 92.0), vec2(242.0, 182.0)));
        // 右列は 242 + 左右の $space 8px。
        assert_eq!(layout.tab_panel.max.x, 1280.0 - 258.0);
        assert_eq!(layout.target_wrapper.min, pos2(1030.0, 282.0));
    }

    #[test]
    fn layout_constrained_when_narrow() {
        let layout = Layout::new(viewport(1000.0, 668.0), StageSize::default(), StageSizeMode::Full);
        // `.page-wrapper { min-width: 1024px }`
        assert_eq!(layout.body.max.x, 1024.0);
        assert_eq!(layout.display, DisplaySize::Constrained);
        // 0.85 * 480 x 0.85 * 360
        assert_eq!(layout.stage_rect, Rect::from_min_size(pos2(607.0, 93.0), vec2(408.0, 306.0)));
    }

    #[test]
    fn layout_custom_stage_size() {
        let custom = StageSize { width: 640.0, height: 480.0 };
        let layout = Layout::new(viewport(1440.0, 900.0), custom, StageSizeMode::Full);
        // 1440 >= 1096 + (640 - 480) なので full。
        assert_eq!(layout.display, DisplaySize::Full);
        assert_eq!(layout.stage_rect, Rect::from_min_size(pos2(791.0, 93.0), vec2(640.0, 480.0)));
        assert_eq!(
            layout.stage_frame,
            Rect::from_min_size(pos2(790.0, 92.0), vec2(642.0, 482.0))
        );
    }

    #[test]
    fn fullscreen_dimensions_match_screen_utils() {
        let (width, height) = fullscreen_stage_dimensions(viewport(1280.0, 720.0), StageSize::default());
        // (720 - 44 - 8) * 480 / 360 = 890.67 -> 891
        assert_close(width, 891.0);
        assert_close(height, 668.0);
    }

    #[test]
    fn fixed_large_is_only_offered_for_wide_custom_stages() {
        assert!(!show_fixed_large_size(StageSize::default()));
        assert!(show_fixed_large_size(StageSize { width: 640.0, height: 480.0 }));
    }

    #[test]
    fn layout_narrow_custom_stage_centers_horizontally() {
        let custom = StageSize {
            width: 360.0,
            height: 360.0,
        };
        let layout = Layout::new(viewport(1280.0, 720.0), custom, StageSizeMode::Full);
        assert_eq!(layout.stage_header.width(), 482.0);
        assert_eq!(layout.stage_frame.width(), 362.0);
        assert_eq!(layout.stage_frame.min.x - layout.stage_header.min.x, 60.0);
        assert_eq!(
            layout.stage_rect,
            Rect::from_min_size(pos2(layout.stage_header.min.x + 61.0, 93.0), vec2(360.0, 360.0))
        );
    }

    #[test]
    fn layout_1280x720_rtl_mirrors_columns_and_tabs() {
        let layout = Layout::new_with_rtl(
            viewport(1280.0, 720.0),
            StageSize::default(),
            StageSizeMode::Full,
            true,
        );
        // Stage column is on the left (width 498), editor column is on the right (498..1280).
        assert_eq!(layout.stage_header, Rect::from_min_max(pos2(8.0, 48.0), pos2(490.0, 92.0)));
        assert_eq!(layout.stage_frame, Rect::from_min_size(pos2(8.0, 92.0), vec2(482.0, 362.0)));
        assert_eq!(layout.stage_rect, Rect::from_min_size(pos2(9.0, 93.0), vec2(480.0, 360.0)));
        assert_eq!(layout.tab_panel, Rect::from_min_max(pos2(498.0, 92.0), pos2(1280.0, 720.0)));
        assert_eq!(layout.tab_list, Rect::from_min_max(pos2(1030.0, 48.0), pos2(1280.0, 92.0)));
    }

    #[test]
    fn find_bar_rect_fits_standard_and_narrow_four_tab_viewports() {
        // 1280x720 LTR (3 tabs ending at ~308px): full 16em (204.8px) width, vertically centered.
        let layout = Layout::new(viewport(1280.0, 720.0), StageSize::default(), StageSizeMode::Full);
        let rect = find_bar_rect(308.0, layout.tab_list, layout.tab_panel, false)
            .expect("find bar should fit on 1280px LTR");
        assert_close(rect.left(), 308.0 + 12.8);
        assert_close(rect.width(), 204.8);
        assert_close(rect.top(), 48.0 + 6.0);
        assert_close(rect.height(), 32.0);
        assert!(rect.right() < layout.tab_panel.right());

        // 1280x720 RTL (3 tabs ending at ~972px): mirrored to the left of tabs_end.
        let rtl_layout = Layout::new_with_rtl(
            viewport(1280.0, 720.0),
            StageSize::default(),
            StageSizeMode::Full,
            true,
        );
        let rtl_rect = find_bar_rect(972.0, rtl_layout.tab_list, rtl_layout.tab_panel, true)
            .expect("find bar should fit on 1280px RTL");
        assert_close(rtl_rect.right(), 972.0 - 12.8);
        assert_close(rtl_rect.width(), 204.8);
        assert!(rtl_rect.left() > rtl_layout.tab_panel.left());

        // LV-12 narrow 1024px viewport with 4 tabs (e.g. variable-manager tab ending at ~420px,
        // tab_panel.right() = 598px): shrinks cleanly within remaining width without overflowing
        // into the stage column.
        let narrow = Layout::new(viewport(1024.0, 640.0), StageSize::default(), StageSizeMode::Full);
        let narrow_rect = find_bar_rect(420.0, narrow.tab_list, narrow.tab_panel, false)
            .expect("find bar should still fit next to 4 tabs on 1024px viewport");
        assert!(narrow_rect.left() >= 420.0 + 12.8 - 0.01);
        assert!(narrow_rect.right() <= narrow.tab_panel.right() - 4.0 + 0.01);
        assert!(narrow_rect.width() < 204.8 && narrow_rect.width() >= 48.0);

        // Extremely narrow remaining space (< 48px) hides gracefully instead of clipping/overlapping.
        let clipped = find_bar_rect(
            narrow.tab_panel.right() - 30.0,
            narrow.tab_list,
            narrow.tab_panel,
            false,
        );
        assert!(clipped.is_none());
    }
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    static ACTIVE_RUNNER: std::cell::RefCell<Option<eframe::WebRunner>> =
        const { std::cell::RefCell::new(None) };
    static ACTIVE_ADDONS_RUNNER: std::cell::RefCell<Option<eframe::WebRunner>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(target_arch = "wasm32")]
fn sync_document_title(state: &AppState) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let title = if state.is_default_title || state.project_title.trim().is_empty() {
        let default_desc = rw_i18n::t("tw.guiDefaultTitle", "Run Scratch projects faster");
        format!("TurboWarp - {default_desc}")
    } else {
        format!("{} - TurboWarp", state.project_title)
    };
    document.set_title(&title);
}

#[cfg(target_arch = "wasm32")]
fn web_options() -> eframe::WebOptions {
    use eframe::{egui_wgpu, wgpu};
    let mut options = eframe::WebOptions::default();
    if let egui_wgpu::WgpuSetup::CreateNew(ref mut create_new) = options.wgpu_options.wgpu_setup {
        create_new.device_descriptor = std::sync::Arc::new(|adapter| {
            let base_limits = if adapter.get_info().backend == wgpu::Backend::Gl {
                wgpu::Limits::downlevel_webgl2_defaults()
            } else {
                wgpu::Limits::default()
            };
            let adapter_limits = adapter.limits();
            wgpu::DeviceDescriptor {
                label: Some("egui wgpu device"),
                required_limits: wgpu::Limits {
                    max_texture_dimension_2d: 8192.min(adapter_limits.max_texture_dimension_2d),
                    ..base_limits
                },
                ..Default::default()
            }
        });
    }
    options
}

#[cfg(target_arch = "wasm32")]
fn register_pagehide_destroy(runner: eframe::WebRunner) {
    use wasm_bindgen::{JsCast, JsValue, closure::Closure};
    let Some(window) = web_sys::window() else {
        return;
    };
    let on_pagehide = Closure::wrap(Box::new(move |event: web_sys::Event| {
        let persisted = js_sys::Reflect::get(&event, &JsValue::from_str("persisted"))
            .ok()
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !persisted {
            runner.destroy();
        }
    }) as Box<dyn FnMut(web_sys::Event)>);
    let _ = window.add_event_listener_with_callback(
        "pagehide",
        on_pagehide.as_ref().unchecked_ref(),
    );
    on_pagehide.forget();
}

#[cfg(target_arch = "wasm32")]
fn install_wasm_panic_hook() {
    use wasm_bindgen::{JsCast, JsValue};
    std::panic::set_hook(Box::new(|info| {
        let message = info.to_string();
        web_sys::console::error_1(&JsValue::from_str(&message));
        if let Some(window) = web_sys::window()
            && let Ok(func) = js_sys::Reflect::get(&window, &JsValue::from_str("rustwarpShowCrash"))
            && let Some(func) = func.dyn_ref::<js_sys::Function>()
        {
            let _ = func.call1(&window, &JsValue::from_str(&message));
        }
    }));
}

/// ブラウザ向けの入口。web/ のホストから `start("rustwarp-canvas")` で呼ぶ。
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn start(canvas_id: String) -> Result<(), wasm_bindgen::JsValue> {
    use wasm_bindgen::JsCast;
    install_wasm_panic_hook();
    let canvas = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id(&canvas_id))
        .ok_or("canvas not found")?
        .dyn_into::<web_sys::HtmlCanvasElement>()?;
    let runner = eframe::WebRunner::new();
    ACTIVE_RUNNER.with(|slot| {
        if let Some(prev) = slot.borrow_mut().replace(runner.clone()) {
            prev.destroy();
        }
    });
    register_pagehide_destroy(runner.clone());
    runner
        .start(
            canvas.clone(),
            web_options(),
            Box::new(move |cc| {
                let context = cc.egui_ctx.clone();
                rw_bridge::web::wake_on_events(move || context.request_repaint());
                let mut app = RustWarpApp::new(cc);
                app.canvas = Some(canvas);
                Ok(Box::new(app))
            }),
        )
        .await
}

/// Destroy the existing egui runner (e.g. after WebGL context loss) and mount a fresh one.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn restart_ui(canvas_id: String) -> Result<(), wasm_bindgen::JsValue> {
    ACTIVE_RUNNER.with(|slot| {
        if let Some(prev) = slot.borrow_mut().take() {
            prev.destroy();
        }
    });
    start(canvas_id).await
}

#[cfg(target_arch = "wasm32")]
struct AddonsPageApp {
    theme: Theme,
    addons: rw_addons::Addons,
    pending_system_prefs: std::rc::Rc<std::cell::Cell<Option<Preferences>>>,
    _system_pref_listener: Option<rw_theme::preferences::SystemPreferenceListener>,
}

#[cfg(target_arch = "wasm32")]
impl AddonsPageApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        web_assets::register_repaint_ctx(cc.egui_ctx.clone());
        let locale = rw_i18n::detect_locale();
        rw_i18n::init_locale(locale);
        rw_theme::text::set_rtl(rw_i18n::is_rtl());
        let theme = Theme::detect(&cc.egui_ctx);
        theme.install(&cc.egui_ctx);
        cc.egui_ctx
            .data_mut(|data| data.insert_temp(egui::Id::unique("rw_block_theme"), theme.blocks));
        if let Some(document) = web_sys::window().and_then(|w| w.document()) {
            let title = rw_i18n::t_args(
                "tw.addons.settingsTitle",
                "Addon Settings - {APP_NAME}",
                &[("APP_NAME", "TurboWarp")],
            );
            document.set_title(&title);
        }
        let pending_system_prefs = std::rc::Rc::new(std::cell::Cell::new(None));
        let slot = std::rc::Rc::clone(&pending_system_prefs);
        let ctx = cc.egui_ctx.clone();
        let system_pref_listener =
            rw_theme::preferences::SystemPreferenceListener::new(move |prefs| {
                slot.set(Some(prefs));
                ctx.request_repaint();
            });
        Self {
            theme,
            addons: rw_addons::Addons::default(),
            pending_system_prefs,
            _system_pref_listener: system_pref_listener,
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl eframe::App for AddonsPageApp {
    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.theme.page_background.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(prefs) = self.pending_system_prefs.take()
            && Preferences::from(&self.theme) != prefs
        {
            self.theme = prefs.theme();
            self.theme.apply(&ctx);
            ctx.request_repaint();
        }
        self.addons.before_frame_settings(&ctx);
        self.addons
            .show_settings(ui, &self.theme, rw_i18n::locale_code());
    }
}

/// アドオン設定ページ (`addons.html`) 向けの軽量エントリポイント。
/// VM やステージレンダラーを起動せず、`egui_memory_ron` も永続化しない。
/// タブ終了時は `pagehide` で即座に `WebRunner::destroy()` を呼び WebGL/WebGPU コンテキストを解放する。
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn start_addons(canvas_id: String) -> Result<(), wasm_bindgen::JsValue> {
    use wasm_bindgen::JsCast;
    let canvas = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id(&canvas_id))
        .ok_or("canvas not found")?
        .dyn_into::<web_sys::HtmlCanvasElement>()?;
    let runner = eframe::WebRunner::new();
    ACTIVE_ADDONS_RUNNER.with(|slot| {
        if let Some(prev) = slot.borrow_mut().replace(runner.clone()) {
            prev.destroy();
        }
    });
    register_pagehide_destroy(runner.clone());
    runner
        .start(
            canvas,
            web_options(),
            Box::new(|cc| Ok(Box::new(AddonsPageApp::new(cc)))),
        )
        .await
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn restart_addons(canvas_id: String) -> Result<(), wasm_bindgen::JsValue> {
    ACTIVE_ADDONS_RUNNER.with(|slot| {
        if let Some(prev) = slot.borrow_mut().take() {
            prev.destroy();
        }
    });
    start_addons(canvas_id).await
}
