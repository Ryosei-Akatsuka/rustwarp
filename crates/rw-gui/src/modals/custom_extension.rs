//! `components/tw-custom-extension-modal/` の再現。
//!
//! URL / ファイル / テキストからカスタム拡張機能を読み込む。実際の読み込みは
//! `extensionManager.loadExtensionURL` を `Command::Raw` で送る（ホスト側の責務）。

use std::cell::RefCell;

use egui::{Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use rw_bridge::Runtime;
use rw_core::{AppState, Command, CustomExtensionTab};
use rw_theme::{
    TextInput, Theme,
    text::{self, Overflow, TextStyle},
};

use super::frame::{self, Palette};

pub const WIDTH: f32 = 550.0;
const PADDING_X: f32 = 36.0;
const PADDING_Y: f32 = 24.0;

thread_local! {
    static PENDING_FILES: RefCell<Option<Vec<(String, String)>>> = const { RefCell::new(None) };
}

/// カスタム拡張機能モーダルを 1 フレーム描く。
pub fn show(ctx: &egui::Context, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
    let pal = frame::palette(theme);
    let spec = frame::ModalSpec::new(rw_i18n::t(
        "tw.customExtensionModal.title",
        "Load Custom Extension",
    ))
    .width(WIDTH)
    .top(50.0);

    // 非同期で読み込み終えたファイル（WASM のドロップ / ファイルピッカー）を反映する。
    if let Some(files) = PENDING_FILES.with(|slot| slot.borrow_mut().take()) {
        state.modals.custom_extension.tab = CustomExtensionTab::File;
        state.modals.custom_extension.file_names.clear();
        state.modals.custom_extension.file_data_urls.clear();
        for (name, data_url) in files {
            state.modals.custom_extension.file_names.push(name);
            state.modals.custom_extension.file_data_urls.push(data_url);
        }
    }

    // ドロップされたファイルを読む。
    let dropped = ctx.input(|i| i.raw.dropped_files.clone());
    if !dropped.is_empty() {
        state.modals.custom_extension.tab = CustomExtensionTab::File;
        state.modals.custom_extension.file_names.clear();
        state.modals.custom_extension.file_data_urls.clear();
        #[cfg(not(target_arch = "wasm32"))]
        for file in dropped {
            let bytes = file.bytes().unwrap_or_default();
            if bytes.is_empty() {
                continue;
            }
            let name = file
                .path()
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            state.modals.custom_extension.file_names.push(name);
            state.modals.custom_extension.file_data_urls.push(format!(
                "data:application/javascript;base64,{}",
                base64(&bytes)
            ));
        }
        #[cfg(target_arch = "wasm32")]
        {
            let repaint_ctx = ctx.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let mut loaded = Vec::new();
                for file in dropped {
                    let Ok(bytes) = file.bytes_async().await else {
                        continue;
                    };
                    if bytes.is_empty() {
                        continue;
                    }
                    let name = file
                        .path()
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    loaded.push((
                        name,
                        format!("data:application/javascript;base64,{}", base64(&bytes)),
                    ));
                }
                if !loaded.is_empty() {
                    PENDING_FILES.with(|slot| *slot.borrow_mut() = Some(loaded));
                    repaint_ctx.request_repaint();
                }
            });
        }
    }

    let mut close = false;
    let mut load = false;
    let mut switch: Option<CustomExtensionTab> = None;

    {
        let ext = &mut state.modals.custom_extension;
        let frame = frame::modal(ctx, theme, "custom-extension-modal", &spec, |ui, body| {
            let content = Rect::from_min_size(
                pos2(body.left() + PADDING_X, body.top() + PADDING_Y),
                vec2(body.width() - PADDING_X * 2.0, body.height() - PADDING_Y),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                ui.set_width(content.width());
                let rtl = rw_i18n::is_rtl();
                let mut y = content.top();

                // タイプセレクタ
                let margin = 16.0;
                let tab_width = (content.width() - margin * 6.0) / 3.0;
                let tabs = [
                    (CustomExtensionTab::Url, rw_i18n::t("tw.customExtensionModal.url", "URL")),
                    (CustomExtensionTab::File, rw_i18n::t("tw.customExtensionModal.file", "Files")),
                    (CustomExtensionTab::Text, rw_i18n::t("tw.customExtensionModal.text", "Text")),
                ];
                let mut x = if rtl {
                    content.right() - margin - tab_width
                } else {
                    content.left() + margin
                };
                for (tab, label) in tabs {
                    let rect = Rect::from_min_size(pos2(x, y), vec2(tab_width, 40.0));
                    let resp = ui
                        .interact(
                            rect,
                            ui.scope_id().with(("ext-tab", label.clone())),
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let active = ext.tab == tab;
                    let border = if active { pal.looks_secondary } else { pal.ui_tertiary };
                    ui.painter().rect_filled(rect, 0, pal.ui_white);
                    ui.painter().line_segment(
                        [pos2(rect.left(), rect.bottom() - 2.0), pos2(rect.right(), rect.bottom() - 2.0)],
                        Stroke::new(4.0, border),
                    );
                    frame::text_center(ui, rect, &label, 16.0, pal.text_primary);
                    if resp.clicked() {
                        switch = Some(tab);
                    }
                    if rtl {
                        x -= tab_width + margin * 2.0;
                    } else {
                        x += tab_width + margin * 2.0;
                    }
                }
                y += 40.0;

                match ext.tab {
                    CustomExtensionTab::Url => {
                        y += paragraph(
                            ui,
                            content,
                            y,
                            &rw_i18n::t(
                                "tw.customExtensionModal.promptURL",
                                "Enter the extension's URL:",
                            ),
                            &pal,
                        );
                        let input = Rect::from_min_size(pos2(content.left(), y), vec2(content.width(), 48.0));
                        ui.painter().rect(
                            input,
                            CornerRadius::same(4),
                            theme.input_background,
                            Stroke::new(1.0, pal.ui_black_transparent),
                            StrokeKind::Inside,
                        );
                        let url_resp = ui.add(
                            TextInput::unframed(
                                &mut ext.url,
                                input.shrink2(vec2(8.0, 0.0)),
                                TextStyle::gui(16.0),
                                pal.text_primary,
                            )
                            .id(egui::Id::unique("custom-extension-url"))
                            .hint_text("https://extensions.turbowarp.org/..."),
                        );
                        if (url_resp.has_focus() || url_resp.lost_focus())
                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            && has_valid_input(ext)
                        {
                            load = true;
                        }
                        y += 48.0;
                        y += 16.0;
                        let is_trusted_url = ext.url.starts_with("https://extensions.turbowarp.org/")
                            || ext.url.starts_with("http://localhost:8000/");
                        if is_trusted_url {
                            let trusted_text = rw_i18n::t(
                                "tw.customExtensionModal.trusted",
                                "This extension is trusted and will run without a sandbox.",
                            );
                            y += warning_box(ui, content, y, &trusted_text, &pal, false);
                        } else {
                            let text = rw_i18n::t(
                                "tw.customExtensionModal.untrusted",
                                "Extensions from untrusted URLs will always be loaded with the sandbox for security.",
                            );
                            y += paragraph(ui, content, y, &text, &pal);
                        }
                    }
                    CustomExtensionTab::File => {
                        y += paragraph(
                            ui,
                            content,
                            y,
                            &rw_i18n::t(
                                "tw.customExtensionModal.promptFile",
                                "Select or drop extension JavaScript files:",
                            ),
                            &pal,
                        );
                        let drop = Rect::from_min_size(pos2(content.left(), y), vec2(content.width(), 90.0));
                        let drop_resp = ui
                            .interact(drop, ui.scope_id().with("ext-file-drop"), Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        let drop_border = if drop_resp.hovered() {
                            pal.looks_secondary
                        } else {
                            pal.ui_tertiary
                        };
                        ui.painter().rect(
                            drop,
                            CornerRadius::same(4),
                            theme.input_background,
                            Stroke::new(2.0, drop_border),
                            StrokeKind::Inside,
                        );
                        let label = if ext.file_names.is_empty() {
                            rw_i18n::t("tw.fileInput.none", "No file selected.")
                        } else {
                            let joined = ext.file_names.join(", ");
                            rw_i18n::t_args(
                                "tw.fileInput.selected",
                                "Selected: {file}",
                                &[("file", &joined)],
                            )
                        };
                        frame::text_center(ui, drop.shrink(16.0), &label, 16.0, pal.text_primary);
                        if drop_resp.clicked() {
                            pick_extension_files(ui.ctx());
                        }
                        y += 90.0 + 16.0;
                        y += unsandboxed(ui, content, y, ext, &pal, rtl);
                        if ext.unsandboxed {
                            let text = format!(
                                "{} {}",
                                rw_i18n::t(
                                    "tw.customExtensionModal.unsandboxedWarning1",
                                    "Loading extensions without the sandbox is dangerous and should not be enabled if you don't know what you're doing.",
                                ),
                                rw_i18n::t(
                                    "tw.customExtensionModal.unsandboxedWarning2",
                                    "Unsandboxed extensions can corrupt your project, delete your settings, phish for passwords, and other bad things. The TurboWarp developers are not responsible for any resulting issues.",
                                )
                            );
                            y += warning_box(ui, content, y, &text, &pal, true);
                        }
                    }
                    CustomExtensionTab::Text => {
                        y += paragraph(
                            ui,
                            content,
                            y,
                            &rw_i18n::t(
                                "tw.customExtensionModal.promptText",
                                "Paste the extension's JavaScript source code:",
                            ),
                            &pal,
                        );
                        let area = Rect::from_min_size(pos2(content.left(), y), vec2(content.width(), 128.0));
                        ui.painter().rect(
                            area,
                            CornerRadius::same(4),
                            theme.input_background,
                            Stroke::new(1.0, pal.ui_black_transparent),
                            StrokeKind::Inside,
                        );
                        ui.add(TextInput::unframed(&mut ext.text, area.shrink(8.0), TextStyle::new(text::Font::Monospace, 16.0), pal.text_primary)
            .id(egui::Id::unique("custom-extension-text")).multiline_rows(5).hint_text("class Extension {\n  // ...\n}\nScratch.extensions.register(new Extension());"));
                        y += 128.0 + 16.0;
                        y += unsandboxed(ui, content, y, ext, &pal, rtl);
                        if ext.unsandboxed {
                            let text = format!(
                                "{} {}",
                                rw_i18n::t(
                                    "tw.customExtensionModal.unsandboxedWarning1",
                                    "Loading extensions without the sandbox is dangerous and should not be enabled if you don't know what you're doing.",
                                ),
                                rw_i18n::t(
                                    "tw.customExtensionModal.unsandboxedWarning2",
                                    "Unsandboxed extensions can corrupt your project, delete your settings, phish for passwords, and other bad things. The TurboWarp developers are not responsible for any resulting issues.",
                                )
                            );
                            y += warning_box(ui, content, y, &text, &pal, true);
                        }
                    }
                }

                // Load ボタン
                let load_label = rw_i18n::t("tw.customExtensionModal.load", "Load");
                let load_w = (text::measure(ui.ctx(), &load_label, TextStyle::gui(14.0).bold()).x + 32.0)
                    .max(60.0)
                    .min(content.width());
                let load_x = if rtl {
                    content.left()
                } else {
                    content.right() - load_w
                };
                let button = Rect::from_min_size(
                    pos2(load_x, content.top().max(y + 8.0)),
                    vec2(load_w, 44.0),
                );
                let valid = has_valid_input(ext);
                let mut resp =
                    ui.interact(button, ui.scope_id().with("load-extension"), Sense::click());
                if valid {
                    resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                }
                if valid {
                    ui.painter().rect_filled(button, CornerRadius::same(4), pal.looks_secondary);
                } else {
                    ui.painter().rect_filled(
                        button,
                        CornerRadius::same(4),
                        Color32::from_rgba_unmultiplied(
                            pal.looks_secondary.r(),
                            pal.looks_secondary.g(),
                            pal.looks_secondary.b(),
                            204,
                        ),
                    );
                }
                text::paint_aligned(ui.painter(),
                    button.center(),
                    Align2::CENTER_CENTER,
                    &load_label,
                    TextStyle::gui(13.6),
                    Color32::WHITE,
                );
                if resp.clicked() && valid {
                    load = true;
                }
                let used_height = (button.bottom() + 24.0 - content.top()).max(0.0);
                ui.allocate_rect(
                    Rect::from_min_size(content.min, vec2(content.width(), used_height)),
                    Sense::hover(),
                );
            });
        });
        if frame.close {
            close = true;
        }
    }

    if let Some(tab) = switch {
        state.modals.custom_extension.tab = tab;
    }

    if close {
        state.modals.close();
        return;
    }

    if load {
        let ext = state.modals.custom_extension.clone();
        let urls: Vec<String> = match ext.tab {
            CustomExtensionTab::Url => vec![ext.url.clone()],
            CustomExtensionTab::File => ext.file_data_urls.clone(),
            CustomExtensionTab::Text => vec![format!(
                "data:application/javascript,{}",
                percent_encode(&ext.text)
            )],
        };
        let allow_unsandboxed = ext.unsandboxed && ext.tab != CustomExtensionTab::Url;
        if !urls.is_empty() {
            state.pending_select_category = Some("*".to_owned());
        }
        for url in urls {
            rt.send(Command::Raw {
                method: "extensionManager.loadExtensionURL".into(),
                args_json: serde_json::to_string(&(&url, allow_unsandboxed)).unwrap_or_default(),
            });
        }
        state.modals.close();
    }
}

fn has_valid_input(ext: &rw_core::CustomExtensionState) -> bool {
    match ext.tab {
        CustomExtensionTab::Url => {
            ext.url.starts_with("https://")
                || ext.url.starts_with("http://")
                || ext.url.starts_with("data:")
        }
        CustomExtensionTab::File => !ext.file_data_urls.is_empty(),
        CustomExtensionTab::Text => !ext.text.trim().is_empty(),
    }
}

fn paragraph(ui: &Ui, content: Rect, y: f32, text: &str, pal: &Palette) -> f32 {
    let rtl = rw_i18n::is_rtl();
    let galley = text::layout(
        ui.ctx(),
        &text,
        TextStyle::gui(16.0),
        Overflow::Wrap(content.width()),
    );
    let height = galley.size.y;
    let x = if rtl {
        content.right() - galley.size.x
    } else {
        content.left()
    };
    galley.paint(ui.painter(), pos2(x, y), pal.text_primary);
    height + 16.0
}

fn unsandboxed(
    ui: &mut Ui,
    content: Rect,
    y: f32,
    ext: &mut rw_core::CustomExtensionState,
    pal: &Palette,
    rtl: bool,
) -> f32 {
    let label = rw_i18n::t("tw.customExtensionModal.unsandboxed", "Run without sandbox");
    let max_label_w = (content.width() - 26.0).max(60.0);
    let galley = text::layout(
        ui.ctx(),
        &label,
        TextStyle::gui(16.0),
        Overflow::Wrap(max_label_w),
    );
    let row_h = galley.size.y.max(24.0);
    let (check, text_x, row_hit) = if rtl {
        let check = Rect::from_min_size(pos2(content.right() - 18.0, y + 3.0), vec2(18.0, 18.0));
        let tx = check.left() - 8.0 - galley.size.x;
        let hit = Rect::from_min_max(pos2(tx.max(content.left()), y), pos2(check.right(), y + row_h));
        (check, tx.max(content.left()), hit)
    } else {
        let check = Rect::from_min_size(pos2(content.left(), y + 3.0), vec2(18.0, 18.0));
        let tx = check.right() + 8.0;
        let hit = Rect::from_min_max(pos2(check.left(), y), pos2((tx + galley.size.x).min(content.right()), y + row_h));
        (check, tx, hit)
    };
    let row_resp = ui
        .interact(row_hit, ui.scope_id().with("ext-unsandboxed-row"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let chk = frame::checkbox(ui, check, ext.unsandboxed, pal, "ext-unsandboxed");
    if row_resp.clicked() || chk {
        ext.unsandboxed = !ext.unsandboxed;
    }
    galley.paint(ui.painter(), pos2(text_x, y), pal.text_primary);
    row_h + 16.0
}

fn warning_box(ui: &Ui, content: Rect, y: f32, text: &str, pal: &Palette, danger: bool) -> f32 {
    let rtl = rw_i18n::is_rtl();
    let galley = text::layout(
        ui.ctx(),
        &text,
        TextStyle::gui(16.0),
        Overflow::Wrap((content.width() - 16.0).max(60.0)),
    );
    let height = galley.size.y + 16.0;
    let rect = Rect::from_min_size(pos2(content.left(), y), vec2(content.width(), height));
    let (fill, border) = if danger {
        (
            Color32::from_rgba_unmultiplied(255, 81, 81, 64),
            Color32::from_rgb(255, 0, 0),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(94, 255, 94, 64),
            Color32::from_rgb(0, 128, 0),
        )
    };
    ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let gx = if rtl {
        rect.right() - 8.0 - galley.size.x
    } else {
        rect.left() + 8.0
    };
    galley.paint(ui.painter(), pos2(gx, rect.top() + 8.0), pal.text_primary);
    height + 16.0
}

/// `encodeURIComponent` 相当（`data:` URL 用）。
fn percent_encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.as_bytes() {
        let c = *byte as char;
        if c.is_ascii_alphanumeric() || "-_.!~*'()".contains(c) {
            out.push(c);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn pick_extension_files(ctx: &egui::Context) {
    let Some(paths) = rfd::FileDialog::new()
        .add_filter("JavaScript", &["js"])
        .pick_files()
    else {
        return;
    };
    let mut loaded = Vec::new();
    for path in paths {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if bytes.is_empty() {
            continue;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        loaded.push((
            name,
            format!("data:application/javascript;base64,{}", base64(&bytes)),
        ));
    }
    if !loaded.is_empty() {
        PENDING_FILES.with(|slot| *slot.borrow_mut() = Some(loaded));
        ctx.request_repaint();
    }
}

#[cfg(target_arch = "wasm32")]
fn pick_extension_files(ctx: &egui::Context) {
    use wasm_bindgen::{JsCast, closure::Closure};
    use wasm_bindgen_futures::{JsFuture, spawn_local};

    let Some(input) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.create_element("input").ok())
        .and_then(|el| el.dyn_into::<web_sys::HtmlInputElement>().ok())
    else {
        return;
    };
    input.set_type("file");
    input.set_accept(".js,text/javascript,application/javascript");
    input.set_multiple(true);
    let repaint_ctx = ctx.clone();
    let handler = Closure::once_into_js(move |event: web_sys::Event| {
        let Some(input) = event
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
        else {
            return;
        };
        let Some(files) = input.files() else {
            return;
        };
        let mut items = Vec::new();
        for i in 0..files.length() {
            if let Some(file) = files.get(i) {
                items.push(file);
            }
        }
        if items.is_empty() {
            return;
        }
        spawn_local(async move {
            let mut loaded = Vec::new();
            for file in items {
                let Ok(buf) = JsFuture::from(file.array_buffer()).await else {
                    continue;
                };
                let bytes = js_sys::Uint8Array::new(&buf).to_vec();
                if bytes.is_empty() {
                    continue;
                }
                loaded.push((
                    file.name(),
                    format!("data:application/javascript;base64,{}", base64(&bytes)),
                ));
            }
            if !loaded.is_empty() {
                PENDING_FILES.with(|slot| *slot.borrow_mut() = Some(loaded));
                repaint_ctx.request_repaint();
            }
        });
    });
    input.set_onchange(Some(handler.unchecked_ref()));
    input.click();
}
