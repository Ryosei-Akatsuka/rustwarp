//! アプリの外枠。scratch-gui の components/gui/gui.jsx に相当する配置を行う。
//! 配置の細部（pixel 単位の位置合わせ）は layout 担当が gui.css に合わせて仕上げる。

use rw_bridge::Runtime;
use rw_core::{AppState, EditorTab};
use rw_theme::{metrics, Theme};

pub struct RustWarpApp {
    state: AppState,
    rt: Box<dyn Runtime>,
    theme: Theme,
    blocks: rw_blocks::Editor,
    paint: rw_paint::Editor,
    sound: rw_sound::Editor,
    addons: rw_addons::Addons,
}

impl RustWarpApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let theme = Theme::detect(&cc.egui_ctx);
        theme.install(&cc.egui_ctx);
        Self {
            state: AppState { project_title: "Project".into(), ..Default::default() },
            rt: rw_bridge::default_runtime(),
            theme,
            blocks: Default::default(),
            paint: Default::default(),
            sound: Default::default(),
            addons: Default::default(),
        }
    }

    fn pump_events(&mut self) {
        for ev in self.rt.poll() {
            self.state.apply(&ev);
            self.blocks.on_event(&ev);
            self.paint.on_event(&ev);
            self.sound.on_event(&ev);
            self.addons.on_event(&ev);
        }
    }
}

impl eframe::App for RustWarpApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if cfg!(target_arch = "wasm32") {
            [0.0; 4]
        } else {
            egui::Color32::from_rgba_unmultiplied(12, 12, 12, 180).to_normalized_gamma_f32()
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        self.pump_events();
        self.addons.before_frame(ctx, &mut self.state, self.rt.as_mut());
        let theme = self.theme.clone();
        let rt = self.rt.as_mut();
        let state = &mut self.state;

        egui::Panel::top("menu_bar")
            .exact_size(metrics::MENU_BAR_HEIGHT)
            .frame(egui::Frame::NONE)
            .show(ui, |ui| rw_gui::menu_bar::show(ui, state, rt, &theme));


        // 右列: ステージとスプライト一覧
        egui::Panel::right("stage_and_target")
            .exact_size(metrics::STAGE_WIDTH + metrics::SPACE * 2.0 + 2.0)
            .resizable(false)
            // On the web, the stage is rendered on a separate canvas beneath egui.
            .frame(if cfg!(target_arch = "wasm32") {
                egui::Frame::NONE
            } else {
                egui::Frame::NONE.fill(theme.ui_primary)
            })
            .show(ui, |ui| {
                let header = ui.allocate_ui(egui::vec2(ui.available_width(), metrics::STAGE_MENU_HEIGHT), |ui| {
                    ui.set_min_height(metrics::STAGE_MENU_HEIGHT);
                    rw_gui::stage_header::show(ui, state, rt, &theme)
                });
                let _ = header;
                let (stage_rect, _) = ui.allocate_exact_size(
                    egui::vec2(metrics::STAGE_WIDTH, metrics::STAGE_HEIGHT),
                    egui::Sense::hover(),
                );
                state.stage_rect = Some([stage_rect.min.x, stage_rect.min.y, stage_rect.width(), stage_rect.height()]);
                // The target pane fills its UI bounds. Clip it to the region below the stage.
                ui.set_clip_rect(ui.clip_rect().intersect(ui.available_rect_before_wrap()));
                rw_gui::target_pane::show(ui, state, rt, &theme);
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme.ui_primary))
            .show(ui, |ui| {
                // タブ（コード / コスチューム / 音）
                ui.horizontal(|ui| {
                    ui.set_height(metrics::STAGE_MENU_HEIGHT);
                    for (tab, label) in [
                        (EditorTab::Code, rw_i18n::t("gui.gui.codeTab", "Code")),
                        (EditorTab::Costumes, rw_i18n::t("gui.gui.costumesTab", "Costumes")),
                        (EditorTab::Sounds, rw_i18n::t("gui.gui.soundsTab", "Sounds")),
                    ] {
                        if ui.selectable_label(state.tab == tab, label).clicked() {
                            state.tab = tab;
                        }
                    }
                });
                match state.tab {
                    EditorTab::Code => self.blocks.show(ui, state, rt, &theme),
                    EditorTab::Costumes => self.paint.show(ui, state, rt, &theme),
                    EditorTab::Sounds => self.sound.show(ui, state, rt, &theme),
                }
            });

        rw_gui::modals::show(ctx, state, rt, &theme);
        rt.set_stage_rect(state.stage_rect);
    }
}

/// ブラウザ向けの入口。web/ のホストから `start("rustwarp-canvas")` で呼ぶ。
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn start(canvas_id: String) -> Result<(), wasm_bindgen::JsValue> {
    use wasm_bindgen::JsCast;
    let canvas = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id(&canvas_id))
        .ok_or("canvas not found")?
        .dyn_into::<web_sys::HtmlCanvasElement>()?;
    eframe::WebRunner::new()
        .start(
            canvas,
            eframe::WebOptions::default(),
            Box::new(|cc| {
                let context = cc.egui_ctx.clone();
                rw_bridge::web::wake_on_events(move || context.request_repaint());
                Ok(Box::new(RustWarpApp::new(cc)))
            }),
        )
        .await
}
