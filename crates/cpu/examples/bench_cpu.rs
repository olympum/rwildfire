// SPDX-License-Identifier: GPL-3.0-or-later
//! Lightweight reproducible CPU render benchmark harness for 1-thread vs N-thread comparisons.
use std::env;
use std::fs;
use std::time::Instant;

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn usage() -> ! {
    eprintln!(
        "usage: bench_cpu <flame_path> <width> <height> <quality> <threads> [--solid] [--runs N]"
    );
    std::process::exit(2);
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() < 5 {
        usage();
    }
    let flame_path = &args[0];
    let width: usize = args[1].parse()?;
    let height: usize = args[2].parse()?;
    let quality: usize = args[3].parse()?;
    let threads: usize = args[4].parse()?;
    let mut solid = false;
    let mut runs: usize = 3;
    let mut i = 5;
    while i < args.len() {
        match args[i].as_str() {
            "--solid" => {
                solid = true;
                i += 1;
            }
            "--runs" => {
                i += 1;
                if i >= args.len() {
                    usage();
                }
                runs = args[i].parse()?;
                if runs == 0 {
                    return Err("--runs must be >= 1".into());
                }
                i += 1;
            }
            _ => usage(),
        }
    }

    let xml = fs::read_to_string(flame_path)?;
    let mut times_ms = Vec::with_capacity(runs);
    let mut expected_hash: Option<u64> = None;
    let mut byte_len = 0usize;

    if solid {
        for _ in 0..runs {
            let t0 = Instant::now();
            let rgb = rwildfire_cpu::render_solid_still_threads(
                &xml,
                width,
                height,
                quality,
                rwildfire_cpu::PREVIEW_SEED,
                threads,
                true,
                true,
                &|| false,
            )?;
            let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let flat: Vec<u8> = rgb.into_iter().flatten().collect();
            let h = fnv1a64(&flat);
            byte_len = flat.len();
            if let Some(prev) = expected_hash {
                if prev != h {
                    return Err(
                        format!("non-deterministic output hash: {prev:#x} != {h:#x}").into(),
                    );
                }
            } else {
                expected_hash = Some(h);
            }
            times_ms.push(elapsed_ms);
        }
    } else {
        let scene = rwildfire_cpu::scene::parse(&xml)?;
        let with_alpha = scene.bg_transparency;
        let still = rwildfire_cpu::RenderRequest::from_scene(
            &scene,
            width,
            height,
            quality,
            rwildfire_cpu::PREVIEW_SEED,
        )
        .resolve(&scene)?;
        for _ in 0..runs {
            let t0 = Instant::now();
            let pixels = if with_alpha {
                still.render_rgba_threads(threads)?
            } else {
                still.render_threads(threads)?
            };
            let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let h = fnv1a64(&pixels);
            byte_len = pixels.len();
            if let Some(prev) = expected_hash {
                if prev != h {
                    return Err(
                        format!("non-deterministic output hash: {prev:#x} != {h:#x}").into(),
                    );
                }
            } else {
                expected_hash = Some(h);
            }
            times_ms.push(elapsed_ms);
        }
    }

    times_ms.sort_by(|a, b| a.total_cmp(b));
    let n = times_ms.len();
    let median_ms = if n % 2 == 1 {
        times_ms[n / 2]
    } else {
        (times_ms[n / 2 - 1] + times_ms[n / 2]) * 0.5
    };
    let min_ms = times_ms[0];
    let flame_json = json_escape(flame_path);
    println!(
        "{{\"flame\":\"{flame_json}\",\"solid\":{solid},\"width\":{width},\"height\":{height},\"quality\":{quality},\"threads\":{threads},\"runs\":{runs},\"bytes\":{byte_len},\"fnv1a64\":\"{:016x}\",\"min_ms\":{min_ms:.3},\"median_ms\":{median_ms:.3}}}",
        expected_hash.unwrap_or(0)
    );
    Ok(())
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}
