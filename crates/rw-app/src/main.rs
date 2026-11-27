#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RustWarp")
            .with_inner_size([1280.0, 720.0]),
        ..Default::default()
    };
    eframe::run_native("RustWarp", options, Box::new(|cc| Ok(Box::new(rw_app::RustWarpApp::new(cc)))))
}

#[cfg(target_arch = "wasm32")]
fn main() {}
