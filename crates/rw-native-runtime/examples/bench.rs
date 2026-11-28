//! Headless V8 + TurboWarp `scratch-vm` benchmark and `.sb3` runner.
//!
//! Usage:
//!   cargo run --release -p rw-native-runtime --example bench
//!   cargo run --release -p rw-native-runtime --example bench -- /path/to/project.sb3 [steps]

use std::time::Instant;

use rw_bridge::Runtime;
use rw_core::{Command, Event};
use rw_native_runtime::NativeRuntime;
use rw_native_runtime::sb3::{
    build_compute_benchmark_sb3, build_movement_and_math_sb3, load_sb3_file,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();

    let boot_start = Instant::now();
    let mut rt = NativeRuntime::new()?;
    let boot_ms = boot_start.elapsed().as_secs_f64() * 1000.0;
    println!("V8 + scratch-vm boot: {boot_ms:.2} ms (compiler_enabled={})", rt.compiler_enabled()?);

    if let Some(sb3_path) = args.get(1) {
        let max_steps: u32 = args
            .get(2)
            .and_then(|s| s.parse().ok())
            .unwrap_or(180);
        run_disk_sb3(&mut rt, sb3_path, max_steps)?;
        return Ok(());
    }

    // 1. Built-in 100-step movement + variable update benchmark.
    {
        let sb3 = build_movement_and_math_sb3(100);
        let load_start = Instant::now();
        rt.load_project_sync(&sb3)?;
        let load_ms = load_start.elapsed().as_secs_f64() * 1000.0;
        let _ = rt.poll();

        let run_start = Instant::now();
        rt.send(Command::GreenFlag);
        let mut ticks = 0u32;
        while rt.active_thread_count()? > 0 && ticks < 500 {
            rt.step()?;
            ticks += 1;
        }
        let run_ms = run_start.elapsed().as_secs_f64() * 1000.0;
        let runner = rt.get_target(Some("Runner"))?.expect("Runner");
        let sum = rt.get_variable(None, "sum")?;
        let steps_per_sec = f64::from(ticks) / (run_ms / 1000.0);
        println!(
            "[movement-100] load={load_ms:.2} ms, run={run_ms:.2} ms ({ticks} ticks, {steps_per_sec:.0} steps/s), Runner=({}, {}), sum={sum}",
            runner.x, runner.y
        );
    }

    // 2. Built-in 1,000,000-iteration TurboWarp JIT compute benchmark (1 warmup + 5 measured runs).
    {
        let iterations: u32 = 1_000_000;
        let sb3 = build_compute_benchmark_sb3(iterations);
        let load_start = Instant::now();
        rt.load_project_sync(&sb3)?;
        let load_ms = load_start.elapsed().as_secs_f64() * 1000.0;
        let _ = rt.poll();

        // Warmup run (triggers TurboWarp JS compile + V8 Ignition/Sparkplug/Maglev/TurboFan tier-up)
        let warmup_start = Instant::now();
        rt.send(Command::GreenFlag);
        while rt.active_thread_count()? > 0 {
            rt.step()?;
        }
        let warmup_ms = warmup_start.elapsed().as_secs_f64() * 1000.0;

        let mut times_ms = Vec::with_capacity(5);
        for _ in 0..5 {
            let t0 = Instant::now();
            rt.send(Command::GreenFlag);
            while rt.active_thread_count()? > 0 {
                rt.step()?;
            }
            times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        times_ms.sort_by(f64::total_cmp);
        let median_ms = times_ms[times_ms.len() / 2];
        let min_ms = times_ms[0];
        let acc = rt.get_variable(None, "acc")?;
        let m_iter_per_s = (f64::from(iterations) / 1_000_000.0) / (median_ms / 1000.0);
        println!(
            "[compute-1M]   load={load_ms:.2} ms, warmup={warmup_ms:.2} ms, median={median_ms:.2} ms, min={min_ms:.2} ms ({m_iter_per_s:.2} M iter/s), acc={acc}"
        );
    }

    Ok(())
}

fn run_disk_sb3(
    rt: &mut NativeRuntime,
    path: &str,
    max_steps: u32,
) -> Result<(), Box<dyn std::error::Error>> {
    let bytes = load_sb3_file(path)?;
    let load_start = Instant::now();
    rt.load_project_sync(&bytes)?;
    let load_ms = load_start.elapsed().as_secs_f64() * 1000.0;

    let load_events = rt.poll();
    let target_count = load_events
        .iter()
        .rev()
        .find_map(|e| match e {
            Event::TargetsUpdate { targets, .. } => Some(targets.len()),
            _ => None,
        })
        .unwrap_or(0);

    rt.send(Command::GreenFlag);
    let run_start = Instant::now();
    let mut ran = 0u32;
    while ran < max_steps && rt.active_thread_count()? > 0 {
        rt.step()?;
        ran += 1;
    }
    let run_ms = run_start.elapsed().as_secs_f64() * 1000.0;
    let steps_per_sec = if run_ms > 0.0 {
        f64::from(ran) / (run_ms / 1000.0)
    } else {
        0.0
    };
    println!(
        "[disk-sb3] {path} ({} bytes, {target_count} targets): load={load_ms:.2} ms, ran {ran}/{max_steps} steps in {run_ms:.2} ms ({steps_per_sec:.0} steps/s), active_threads={}",
        bytes.len(),
        rt.active_thread_count()?
    );
    Ok(())
}
