//! Headless stage + bubble renderer used by `tools/native-parity`.
//!
//! Loads a `.sb3`, runs the project for a fixed number of VM ticks, then renders the stage at
//! one or more sizes into PNG files.
//!
//! Two render paths are available so the CI job can compare them:
//! - `--backend=gpu`: the real `wgpu 30` render pass the desktop app uses
//!   ([`rw_stage_render::headless::HeadlessGpu`], which wraps [`rw_stage_render::GpuStageRenderer`]).
//! - `--backend=cpu`: [`rw_stage_render::StageRenderer::render_to_rgba8`], the CPU reference the
//!   unit tests use.
//!
//! Usage:
//!   cargo run -p rw-native-runtime --example stage_parity -- \
//!     --sb3=project.sb3 --out=dir --sizes=480x360,960x720 --backend=gpu --steps=20
//!
//! The green flag is pressed by default (parity fixtures place their content with blocks); pass
//! `--no-green-flag` to capture the saved project state instead.

use std::path::{Path, PathBuf};

use rw_bridge::Runtime;
use rw_core::Command;
use rw_native_runtime::NativeRuntime;
use rw_stage_render::headless::HeadlessGpu;

fn main() {
    if let Err(err) = run() {
        eprintln!("stage_parity FAILED: {err}");
        std::process::exit(1);
    }
}

struct Args {
    sb3: PathBuf,
    out: PathBuf,
    sizes: Vec<(u32, u32)>,
    gpu: bool,
    steps: u32,
    green_flag: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut sb3 = None;
    let mut out = PathBuf::from("out");
    let mut sizes = vec![(480, 360), (960, 720)];
    let mut gpu = true;
    let mut steps = 20u32;
    let mut green_flag = true;
    for arg in std::env::args().skip(1) {
        if let Some(value) = arg.strip_prefix("--sb3=") {
            sb3 = Some(PathBuf::from(value));
        } else if let Some(value) = arg.strip_prefix("--out=") {
            out = PathBuf::from(value);
        } else if let Some(value) = arg.strip_prefix("--sizes=") {
            sizes = value
                .split(',')
                .map(|pair| {
                    let (w, h) = pair
                        .split_once('x')
                        .ok_or_else(|| format!("bad size {pair}"))?;
                    Ok((
                        w.parse::<u32>().map_err(|e| e.to_string())?,
                        h.parse::<u32>().map_err(|e| e.to_string())?,
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?;
        } else if let Some(value) = arg.strip_prefix("--backend=") {
            gpu = match value {
                "gpu" => true,
                "cpu" => false,
                other => return Err(format!("unknown backend {other}")),
            };
        } else if let Some(value) = arg.strip_prefix("--steps=") {
            steps = value
                .parse()
                .map_err(|e: std::num::ParseIntError| e.to_string())?;
        } else if arg == "--green-flag" {
            green_flag = true;
        } else if arg == "--no-green-flag" {
            green_flag = false;
        } else {
            return Err(format!("unknown argument {arg}"));
        }
    }
    Ok(Args {
        sb3: sb3.ok_or("--sb3 is required")?,
        out,
        sizes,
        gpu,
        steps,
        green_flag,
    })
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    std::fs::create_dir_all(&args.out).map_err(|e| e.to_string())?;

    let bytes = std::fs::read(&args.sb3).map_err(|e| format!("read {}: {e}", args.sb3.display()))?;
    // Offline audio keeps the runner quiet: no ALSA device is opened and the mixer advances
    // deterministically, which the fixtures do not depend on either way.
    let mut rt = NativeRuntime::new_headless(48_000).map_err(|e| format!("runtime: {e}"))?;
    rt.load_project_sync(&bytes)
        .map_err(|e| format!("load project: {e}"))?;
    let _ = rt.poll();

    if args.green_flag {
        rt.send(Command::GreenFlag);
    }
    for _ in 0..args.steps {
        rt.step().map_err(|e| format!("step: {e}"))?;
    }
    rt.flush_stage_commands().map_err(|e| format!("flush: {e}"))?;

    let stage_name = args
        .sb3
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("stage")
        .to_owned();

    let mut gpu = if args.gpu {
        Some(HeadlessGpu::new().map_err(|e| format!("headless GPU: {e}"))?)
    } else {
        None
    };
    if let Some(gpu) = &gpu {
        let info = gpu.adapter_info();
        println!(
            "backend=gpu adapter={} backend={:?} device_type={:?}",
            info.name, info.backend, info.device_type
        );
    } else {
        println!("backend=cpu");
    }

    for (width, height) in &args.sizes {
        let rgba = match &mut gpu {
            Some(gpu) => gpu
                .render(rt.stage_renderer_mut(), *width, *height)
                .map_err(|e| format!("render: {e}"))?,
            None => rt.stage_renderer_mut().render_to_rgba8(*width, *height),
        };
        let path = args.out.join(format!("{stage_name}-{width}x{height}.png"));
        write_png(&path, *width, *height, &rgba)?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    let expected = (width as usize) * (height as usize) * 4;
    if rgba.len() != expected {
        return Err(format!(
            "{}: expected {expected} bytes of RGBA, got {}",
            path.display(),
            rgba.len()
        ));
    }
    image::save_buffer(path, rgba, width, height, image::ColorType::Rgba8)
        .map_err(|e| format!("write {}: {e}", path.display()))
}
