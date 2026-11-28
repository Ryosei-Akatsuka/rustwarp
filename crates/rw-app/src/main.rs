// SPDX-License-Identifier: GPL-3.0-only
//! Pure-native desktop entrypoint for the `rustwarp` binary.
//!
//! Launches `rw_app::RustWarpApp` wired to [`native_host::DesktopNativeRuntime`] (embedded V8 JIT,
//! TurboWarp `scratch-vm`, `rw-stage-render`, `rw-host-core`, and `rfd` file dialogs), with no
//! WebView, Electron, or CEF dependency.

#[cfg(not(target_arch = "wasm32"))]
mod native_host;

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use std::path::PathBuf;
    use std::time::Instant;

    use crate::native_host::{
        DesktopNativeRuntime, DesktopRuntimeHandle, DesktopStagePresenter, run_smoke_sb3,
    };

    #[derive(Clone, Debug, Default)]
    struct CliArgs {
        project_path: Option<PathBuf>,
        smoke_sb3: Option<Option<PathBuf>>,
        null_runtime: bool,
        show_help: bool,
    }

    fn parse_cli_args(args: impl IntoIterator<Item = String>) -> Result<CliArgs, String> {
        let mut parsed = CliArgs::default();
        let mut iter = args.into_iter().skip(1);
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "-h" | "--help" => parsed.show_help = true,
                "--null-runtime" => parsed.null_runtime = true,
                "--smoke-sb3" => {
                    let next = iter.next();
                    match next.as_deref() {
                        Some("--builtin") | None => parsed.smoke_sb3 = Some(None),
                        Some(path) => parsed.smoke_sb3 = Some(Some(PathBuf::from(path))),
                    }
                }
                flag if flag.starts_with("--smoke-sb3=") => {
                    let val = &flag["--smoke-sb3=".len()..];
                    if val.is_empty() || val == "--builtin" {
                        parsed.smoke_sb3 = Some(None);
                    } else {
                        parsed.smoke_sb3 = Some(Some(PathBuf::from(val)));
                    }
                }
                other if other.starts_with('-') => {
                    return Err(format!("Unknown CLI option: {other}"));
                }
                path => {
                    parsed.project_path = Some(PathBuf::from(path));
                }
            }
        }
        Ok(parsed)
    }

    fn print_usage() {
        println!(
            "RustWarp Native Desktop Editor\n\
             \n\
             USAGE:\n\
               rustwarp [OPTIONS] [project.sb3]\n\
             \n\
             OPTIONS:\n\
               --smoke-sb3 [path|--builtin]  Run headless V8 + StageRenderer + .sb3 round-trip smoke test\n\
               --null-runtime                Launch UI with NullRuntime stub instead of embedded V8\n\
               -h, --help                    Print this help message"
        );
    }

    struct NativeDesktopApp {
        inner: rw_app::RustWarpApp,
        runtime: Option<DesktopRuntimeHandle>,
        stage_presenter: Option<DesktopStagePresenter>,
    }

    impl NativeDesktopApp {
        fn new(cc: &eframe::CreationContext<'_>, cli: &CliArgs) -> Self {
            let mut runtime_handle = None;
            let mut stage_presenter = None;

            if !cli.null_runtime {
                match DesktopNativeRuntime::new_shared(true) {
                    Ok((rt, handle)) => {
                        if let Some(path) = &cli.project_path {
                            if let Err(err) = handle.load_sb3_file(path) {
                                log::error!(
                                    "[rustwarp] failed to load CLI project '{}': {err}",
                                    path.display()
                                );
                            }
                        } else if let Err(err) = handle.load_default_project() {
                            log::warn!("[rustwarp] failed to load default project: {err}");
                        }
                        rw_bridge::install_next_runtime(Box::new(rt));
                        stage_presenter =
                            Some(DesktopStagePresenter::new(cc.wgpu_render_state.as_ref()));
                        runtime_handle = Some(handle);
                    }
                    Err(err) => {
                        log::error!(
                            "[rustwarp] failed to initialize embedded V8 native runtime ({err}); falling back to NullRuntime"
                        );
                    }
                }
            }

            let inner = rw_app::RustWarpApp::new(cc);
            Self {
                inner,
                runtime: runtime_handle,
                stage_presenter,
            }
        }
    }

    impl eframe::App for NativeDesktopApp {
        fn persist_egui_memory(&self) -> bool {
            self.inner.persist_egui_memory()
        }

        fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
            self.inner.clear_color(visuals)
        }

        fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
            let ctx = ui.ctx().clone();

            // Reserve shape slot 0 on the root background layer so the live Scratch stage paints
            // behind RustWarpApp's rounded-corner masks, 1px stage frame, modals, and popups.
            let stage_slot = ui.painter().add(egui::Shape::Noop);

            let mut repaint_interval = None;
            if let Some(handle) = &self.runtime {
                handle.forward_egui_input(&ctx);
                let (active, interval) = handle.tick_frame(Instant::now());
                if active {
                    repaint_interval = Some(interval);
                }
            }

            self.inner.ui(ui, frame);

            if let (Some(handle), Some(presenter)) = (&self.runtime, &mut self.stage_presenter)
                && let Some([x, y, w, h]) = handle.stage_rect()
                && w > 0.0
                && h > 0.0
            {
                let stage_rect = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h));
                if let Some(tex_id) = presenter.prepare_stage_texture(&ctx, handle, stage_rect) {
                    ui.painter().set(
                        stage_slot,
                        egui::Shape::image(
                            tex_id,
                            stage_rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        ),
                    );
                }
            }

            if let Some(interval) = repaint_interval {
                ctx.request_repaint_after(interval);
            }
        }
    }

    pub fn run() -> eframe::Result {
        let cli = match parse_cli_args(std::env::args()) {
            Ok(args) => args,
            Err(err) => {
                eprintln!("{err}");
                print_usage();
                std::process::exit(2);
            }
        };

        if cli.show_help {
            print_usage();
            return Ok(());
        }

        if let Some(smoke_target) = cli.smoke_sb3 {
            match run_smoke_sb3(smoke_target.as_deref()) {
                Ok(report) => {
                    println!(
                        "smoke-sb3 OK: stage={}x{} rgba={}B non_white_px={} steps={} targets={} saved_sb3={}B",
                        report.stage_width,
                        report.stage_height,
                        report.rgba_bytes,
                        report.non_white_pixels,
                        report.steps_executed,
                        report.target_count,
                        report.saved_sb3_bytes,
                    );
                    return Ok(());
                }
                Err(err) => {
                    eprintln!("smoke-sb3 FAILED: {err}");
                    std::process::exit(1);
                }
            }
        }

        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_title("RustWarp")
                .with_inner_size([1280.0, 720.0]),
            ..Default::default()
        };
        eframe::run_native(
            "RustWarp",
            options,
            Box::new(move |cc| Ok(Box::new(NativeDesktopApp::new(cc, &cli)))),
        )
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    desktop::run()
}

#[cfg(target_arch = "wasm32")]
fn main() {}
