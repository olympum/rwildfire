// SPDX-License-Identifier: GPL-3.0-or-later
//! Production `rwildfire` CLI binary (`inspect`, `render`, `batch`).

mod args;
mod io;
mod json;

use args::{BatchArgs, Command, InspectArgs, RenderArgs, RenderOptions};
#[cfg(target_os = "linux")]
use rwildfire_cpu::BackdropImage;
use rwildfire_cpu::{
    render_solid_still_threads, scene, validate_solid_still, RenderRequest, PREVIEW_SEED,
};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

fn main() -> ExitCode {
    let command = match args::parse_args(std::env::args_os().skip(1)) {
        Ok(cmd) => cmd,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::from(2);
        }
    };

    match command {
        Command::Help(topic) => {
            println!("{}", args::help_text(topic));
            ExitCode::SUCCESS
        }
        Command::Version => {
            println!("rwildfire {}", args::VERSION);
            ExitCode::SUCCESS
        }
        Command::Inspect(cmd) => run_inspect(cmd),
        Command::Render(cmd) => run_render(cmd),
        Command::Batch(cmd) => run_batch(cmd),
    }
}

struct XmlSummary {
    mode: &'static str,
    layout: &'static str,
    width: Option<usize>,
    height: Option<usize>,
    quality: Option<usize>,
    oversample: Option<usize>,
    bg_transparency: bool,
    layer_count: usize,
    xform_count: usize,
    final_xform_count: usize,
    shadow_type: Option<String>,
}

fn summarize_xml(xml: &str) -> Result<XmlSummary, String> {
    let normalized = scene::normalize_indexed_attrs(xml)?;
    let doc =
        roxmltree::Document::parse(&normalized).map_err(|err| format!("XML parse error: {err}"))?;
    let root = doc.root_element();
    let root_tag = root.tag_name().name();
    if !matches!(root_tag, "flame" | "jwf-flame") {
        return Err(format!(
            "expected <flame> or <jwf-flame> root element, found <{root_tag}>"
        ));
    }
    let solid = root.attribute("sld_render_enabled") == Some("1");
    let (width, height) = match root.attribute("size") {
        Some(raw) => {
            let mut parts = raw.split_whitespace();
            let w = parts.next().and_then(|s| s.parse::<usize>().ok());
            let h = parts.next().and_then(|s| s.parse::<usize>().ok());
            (w, h)
        }
        None => (None, None),
    };
    let quality = root
        .attribute("quality")
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 1.0)
        .map(|v| v.round() as usize);
    let oversample = root
        .attribute("oversample")
        .and_then(|s| s.parse::<usize>().ok());
    let bg_transparency = root.attribute("bg_transparency") == Some("1");

    let layer_nodes: Vec<_> = root
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "layer")
        .collect();
    let (layout, layer_count, xform_count, final_xform_count) = if root_tag == "jwf-flame" {
        let mut xf = 0;
        let mut fxf = 0;
        for layer in &layer_nodes {
            for child in layer.children().filter(|n| n.is_element()) {
                match child.tag_name().name() {
                    "xform" => xf += 1,
                    "finalxform" => fxf += 1,
                    _ => {}
                }
            }
        }
        ("layered", layer_nodes.len(), xf, fxf)
    } else {
        let xf = root
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "xform")
            .count();
        let fxf = root
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "finalxform")
            .count();
        ("flat", 1, xf, fxf)
    };
    let shadow_type = if solid {
        Some(
            root.attribute("sld_render_shadow_type")
                .unwrap_or("OFF")
                .to_owned(),
        )
    } else {
        None
    };

    Ok(XmlSummary {
        mode: if solid { "solid" } else { "ordinary" },
        layout,
        width,
        height,
        quality,
        oversample,
        bg_transparency,
        layer_count,
        xform_count,
        final_xform_count,
        shadow_type,
    })
}

/// Parses an ordinary flame under a consistent cross-platform explicit no-denoising contract:
/// active denoisers fail closed by default on both Linux and Windows; `--cpu-no-denoising`
/// explicitly opts into accepting known OPTIX metadata without running any denoiser.
fn parse_ordinary_scene(
    xml: &str,
    input_path: &Path,
    cpu_no_denoising: bool,
) -> Result<scene::Scene, String> {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    let mut sc = if cpu_no_denoising {
        scene::parse_cpu_no_denoising_still(xml)?
    } else {
        scene::parse_explicit_no_denoising_still(xml)?
    };
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = (xml, input_path, cpu_no_denoising);
        return Err("CPU still rendering is only supported on Linux and Windows".into());
    }
    #[cfg(target_os = "windows")]
    {
        let _ = (&mut sc, input_path);
        if sc.background_image_path().is_some() {
            return Err("Windows CPU render does not open external background images".into());
        }
    }
    #[cfg(target_os = "linux")]
    if let Some(reference) = sc.background_image_path() {
        if input_path == Path::new("-") {
            return Err(
                "external background images are not supported when reading from stdin".into(),
            );
        }
        let path = input_path.with_file_name(reference);
        let file = fs::File::open(&path)
            .map_err(|err| format!("background image '{}': {err}", path.display()))?;
        let image = BackdropImage::read_png(std::io::BufReader::new(file))
            .map_err(|err| format!("background image '{}': {err}", path.display()))?;
        sc.bind_background_image(image);
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    Ok(sc)
}

fn check_admission(
    xml: &str,
    summary: &XmlSummary,
    input_path: &Path,
    cpu_no_denoising: bool,
) -> Result<(), String> {
    if summary.mode == "solid" {
        let w = summary.width.unwrap_or(160).clamp(1, 4096);
        let h = summary.height.unwrap_or(120).clamp(1, 4096);
        let q = summary.quality.unwrap_or(20).max(1);
        validate_solid_still(xml, w, h, q, PREVIEW_SEED, 1, cpu_no_denoising, true)?;
        Ok(())
    } else {
        let sc = parse_ordinary_scene(xml, input_path, cpu_no_denoising)?;
        let q = summary.quality.unwrap_or(20).max(1);
        RenderRequest::from_scene(&sc, sc.width, sc.height, q, PREVIEW_SEED).resolve(&sc)?;
        Ok(())
    }
}

fn run_inspect(cmd: InspectArgs) -> ExitCode {
    let input_display = cmd.input.display().to_string();
    let xml = match io::read_flame_source(&cmd.input) {
        Ok(xml) => xml,
        Err(err) => {
            if cmd.json {
                println!(
                    "{{\"input\":{},\"admitted\":false,\"reason\":{}}}",
                    json::escape_str(&input_display),
                    json::escape_str(&err)
                );
            } else {
                eprintln!("error: {err}");
            }
            return ExitCode::from(1);
        }
    };
    let summary = match summarize_xml(&xml) {
        Ok(s) => s,
        Err(err) => {
            if cmd.json {
                println!(
                    "{{\"input\":{},\"admitted\":false,\"reason\":{}}}",
                    json::escape_str(&input_display),
                    json::escape_str(&err)
                );
            } else {
                eprintln!("error: {err}");
            }
            return ExitCode::from(1);
        }
    };
    let admission = check_admission(&xml, &summary, &cmd.input, cmd.cpu_no_denoising);
    let (admitted, reason) = match &admission {
        Ok(()) => (true, None),
        Err(err) => (false, Some(err.as_str())),
    };

    if cmd.json {
        println!(
            "{{\"input\":{},\"admitted\":{admitted},\"mode\":{},\"layout\":{},\"width\":{},\"height\":{},\"quality\":{},\"oversample\":{},\"bg_transparency\":{},\"layer_count\":{},\"xform_count\":{},\"final_xform_count\":{},\"shadow_type\":{},\"reason\":{}}}",
            json::escape_str(&input_display),
            json::escape_str(summary.mode),
            json::escape_str(summary.layout),
            json::opt_usize(summary.width),
            json::opt_usize(summary.height),
            json::opt_usize(summary.quality),
            json::opt_usize(summary.oversample),
            summary.bg_transparency,
            summary.layer_count,
            summary.xform_count,
            summary.final_xform_count,
            json::opt_str(summary.shadow_type.as_deref()),
            json::opt_str(reason),
        );
    } else {
        println!("input:      {input_display}");
        println!("mode:       {}", summary.mode);
        println!(
            "layout:     {} ({} layer(s), {} xform(s), {} finalxform(s))",
            summary.layout, summary.layer_count, summary.xform_count, summary.final_xform_count
        );
        if let (Some(w), Some(h)) = (summary.width, summary.height) {
            println!("size:       {w}x{h}");
        }
        if let Some(q) = summary.quality {
            println!("quality:    {q}");
        }
        if let Some(os) = summary.oversample {
            println!("oversample: {os}");
        }
        if let Some(st) = &summary.shadow_type {
            println!("shadows:    {st}");
        }
        if admitted {
            println!("admitted:   yes");
        } else {
            println!("admitted:   no");
            if let Some(r) = reason {
                eprintln!("rejected: {r}");
            }
        }
    }

    if admitted {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

struct RenderReport {
    input: String,
    output: String,
    mode: &'static str,
    width: usize,
    height: usize,
    quality: usize,
    seed: i64,
    threads: usize,
    format: &'static str,
    dry_run: bool,
    elapsed_ms: f64,
    bytes: u64,
}

impl RenderReport {
    fn to_json(&self) -> String {
        format!(
            "{{\"ok\":true,\"input\":{},\"output\":{},\"mode\":{},\"width\":{},\"height\":{},\"quality\":{},\"seed\":{},\"threads\":{},\"format\":{},\"dry_run\":{},\"elapsed_ms\":{:.3},\"bytes\":{}}}",
            json::escape_str(&self.input),
            json::escape_str(&self.output),
            json::escape_str(self.mode),
            self.width,
            self.height,
            self.quality,
            self.seed,
            self.threads,
            json::escape_str(self.format),
            self.dry_run,
            self.elapsed_ms,
            self.bytes,
        )
    }
}

fn execute_render(
    input: &Path,
    output: &Path,
    opts: &RenderOptions,
    skip_parent_check_for_dry_run_batch: bool,
) -> Result<RenderReport, String> {
    let t0 = Instant::now();
    let xml = io::read_flame_source(input)?;
    let summary = summarize_xml(&xml)?;
    let is_solid = summary.mode == "solid";

    if is_solid && opts.rgba {
        return Err("--rgba is not supported for solid flames (solid output is RGB8 only)".into());
    }
    if !(opts.dry_run && skip_parent_check_for_dry_run_batch) {
        io::preflight_output_path(output, opts.overwrite)?;
    }

    if is_solid {
        let width = opts.width.or(summary.width).unwrap_or(160);
        let height = opts.height.or(summary.height).unwrap_or(120);
        let quality = opts.quality.or(summary.quality).unwrap_or(20);

        if opts.dry_run {
            validate_solid_still(
                &xml,
                width,
                height,
                quality,
                opts.seed,
                opts.threads,
                opts.cpu_no_denoising,
                true,
            )?;
            return Ok(RenderReport {
                input: input.display().to_string(),
                output: output.display().to_string(),
                mode: "solid",
                width,
                height,
                quality,
                seed: opts.seed,
                threads: opts.threads,
                format: "rgb8",
                dry_run: true,
                elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
                bytes: 0,
            });
        }

        let pixels = render_solid_still_threads(
            &xml,
            width,
            height,
            quality,
            opts.seed,
            opts.threads,
            opts.cpu_no_denoising,
            true,
            &|| false,
        )?;
        let flat: Vec<u8> = pixels.into_iter().flatten().collect();
        let bytes = io::write_png_atomic(output, width, height, &flat, false, opts.overwrite)?;
        Ok(RenderReport {
            input: input.display().to_string(),
            output: output.display().to_string(),
            mode: "solid",
            width,
            height,
            quality,
            seed: opts.seed,
            threads: opts.threads,
            format: "rgb8",
            dry_run: false,
            elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
            bytes,
        })
    } else {
        let sc = parse_ordinary_scene(&xml, input, opts.cpu_no_denoising)?;
        let width = opts.width.unwrap_or(sc.width);
        let height = opts.height.unwrap_or(sc.height);
        let quality = opts.quality.or(summary.quality).unwrap_or(20);
        let still =
            RenderRequest::from_scene(&sc, width, height, quality, opts.seed).resolve(&sc)?;
        let format = if opts.rgba { "rgba8" } else { "rgb8" };

        if opts.dry_run {
            return Ok(RenderReport {
                input: input.display().to_string(),
                output: output.display().to_string(),
                mode: "ordinary",
                width,
                height,
                quality,
                seed: opts.seed,
                threads: opts.threads,
                format,
                dry_run: true,
                elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
                bytes: 0,
            });
        }

        let pixels = if opts.rgba {
            still.render_rgba_threads(opts.threads)?
        } else {
            still.render_threads(opts.threads)?
        };
        let bytes =
            io::write_png_atomic(output, width, height, &pixels, opts.rgba, opts.overwrite)?;
        Ok(RenderReport {
            input: input.display().to_string(),
            output: output.display().to_string(),
            mode: "ordinary",
            width,
            height,
            quality,
            seed: opts.seed,
            threads: opts.threads,
            format,
            dry_run: false,
            elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
            bytes,
        })
    }
}

fn run_render(cmd: RenderArgs) -> ExitCode {
    match execute_render(&cmd.input, &cmd.output, &cmd.opts, false) {
        Ok(report) => {
            if cmd.opts.json {
                println!("{}", report.to_json());
            } else if report.dry_run {
                println!(
                    "dry-run ok: {} -> {} ({}, {}x{}, q={}, threads={}, {})",
                    report.input,
                    report.output,
                    report.mode,
                    report.width,
                    report.height,
                    report.quality,
                    report.threads,
                    report.format
                );
            } else {
                println!(
                    "rendered {} -> {} ({}, {}x{}, q={}, threads={}, {}, {} bytes, {:.1} ms)",
                    report.input,
                    report.output,
                    report.mode,
                    report.width,
                    report.height,
                    report.quality,
                    report.threads,
                    report.format,
                    report.bytes,
                    report.elapsed_ms
                );
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            if cmd.opts.json {
                println!(
                    "{{\"ok\":false,\"input\":{},\"output\":{},\"error\":{}}}",
                    json::escape_str(&cmd.input.display().to_string()),
                    json::escape_str(&cmd.output.display().to_string()),
                    json::escape_str(&err)
                );
            } else {
                eprintln!("error: {err}");
            }
            ExitCode::from(1)
        }
    }
}

fn emit_batch_setup_error(cmd: &BatchArgs, err: &str) -> ExitCode {
    if cmd.opts.json {
        println!(
            "{{\"ok\":false,\"out_dir\":{},\"dry_run\":{},\"total\":0,\"succeeded\":0,\"failed\":0,\"error\":{},\"results\":[]}}",
            json::escape_str(&cmd.out_dir.display().to_string()),
            cmd.opts.dry_run,
            json::escape_str(err)
        );
    } else {
        eprintln!("error: {err}");
    }
    ExitCode::from(1)
}

enum BatchItem {
    Render { input: PathBuf, output: PathBuf },
    EarlyError { input: String, error: String },
}

fn run_batch(cmd: BatchArgs) -> ExitCode {
    if let Err(err) = io::validate_creatable_dir(&cmd.out_dir) {
        return emit_batch_setup_error(&cmd, &err);
    }

    let mut raw_files: Vec<Result<PathBuf, (String, String)>> = Vec::new();
    for path in &cmd.inputs {
        match fs::metadata(path) {
            Ok(meta) if meta.is_dir() => {
                let mut entries = Vec::new();
                match fs::read_dir(path) {
                    Ok(dir) => {
                        for entry in dir {
                            match entry {
                                Ok(e) => {
                                    let p = e.path();
                                    if p.is_file()
                                        && p.extension()
                                            .and_then(|ext| ext.to_str())
                                            .is_some_and(|ext| ext.eq_ignore_ascii_case("flame"))
                                    {
                                        entries.push(p);
                                    }
                                }
                                Err(err) => {
                                    let msg = format!(
                                        "error reading entry in '{}': {err}",
                                        path.display()
                                    );
                                    if cmd.continue_on_error {
                                        raw_files.push(Err((path.display().to_string(), msg)));
                                    } else {
                                        return emit_batch_setup_error(&cmd, &msg);
                                    }
                                }
                            }
                        }
                    }
                    Err(err) => {
                        let msg = format!("could not read directory '{}': {err}", path.display());
                        if cmd.continue_on_error {
                            raw_files.push(Err((path.display().to_string(), msg)));
                        } else {
                            return emit_batch_setup_error(&cmd, &msg);
                        }
                    }
                }
                entries.sort();
                for e in entries {
                    raw_files.push(Ok(e));
                }
            }
            Ok(meta) if meta.is_file() => raw_files.push(Ok(path.clone())),
            Ok(_) => {
                let msg = format!("input '{}' is neither a file nor directory", path.display());
                if cmd.continue_on_error {
                    raw_files.push(Err((path.display().to_string(), msg)));
                } else {
                    return emit_batch_setup_error(&cmd, &msg);
                }
            }
            Err(err) => {
                let msg = format!("could not inspect input '{}': {err}", path.display());
                if cmd.continue_on_error {
                    raw_files.push(Err((path.display().to_string(), msg)));
                } else {
                    return emit_batch_setup_error(&cmd, &msg);
                }
            }
        }
    }

    if raw_files.is_empty() {
        return emit_batch_setup_error(&cmd, "no .flame files found in batch inputs");
    }

    let mut items = Vec::with_capacity(raw_files.len());
    let mut seen_outputs = HashSet::with_capacity(raw_files.len());
    for entry in raw_files {
        match entry {
            Err((input, error)) => items.push(BatchItem::EarlyError { input, error }),
            Ok(file) => {
                let Some(stem) = file.file_stem().and_then(|s| s.to_str()) else {
                    let msg = format!("input '{}' has no valid UTF-8 file stem", file.display());
                    return emit_batch_setup_error(&cmd, &msg);
                };
                let out_name = format!("{stem}.png");
                // Case-insensitive collision guard protects case-insensitive filesystems (NTFS/APFS).
                let canonical_key = out_name.to_lowercase();
                if !seen_outputs.insert(canonical_key) {
                    let msg = format!(
                        "batch output filename collision for '{out_name}' (two inputs share stem case-insensitively)"
                    );
                    return emit_batch_setup_error(&cmd, &msg);
                }
                items.push(BatchItem::Render {
                    input: file,
                    output: cmd.out_dir.join(out_name),
                });
            }
        }
    }

    let out_dir_existed = cmd.out_dir.is_dir();
    if !cmd.opts.dry_run {
        if let Err(err) = fs::create_dir_all(&cmd.out_dir) {
            return emit_batch_setup_error(
                &cmd,
                &format!(
                    "could not create --out-dir '{}': {err}",
                    cmd.out_dir.display()
                ),
            );
        }
    }

    let mut succeeded = 0usize;
    let mut failed = 0usize;
    let mut json_items = Vec::with_capacity(items.len());

    for item in &items {
        match item {
            BatchItem::EarlyError { input, error } => {
                failed += 1;
                if cmd.opts.json {
                    json_items.push(format!(
                        "{{\"ok\":false,\"input\":{},\"output\":null,\"error\":{}}}",
                        json::escape_str(input),
                        json::escape_str(error)
                    ));
                } else {
                    eprintln!("failed: {input} ({error})");
                }
                if !cmd.continue_on_error {
                    break;
                }
            }
            BatchItem::Render { input, output } => {
                match execute_render(input, output, &cmd.opts, !out_dir_existed) {
                    Ok(report) => {
                        succeeded += 1;
                        if cmd.opts.json {
                            json_items.push(report.to_json());
                        } else {
                            println!(
                                "ok: {} -> {} ({}x{}, {} bytes, {:.1} ms)",
                                report.input,
                                report.output,
                                report.width,
                                report.height,
                                report.bytes,
                                report.elapsed_ms
                            );
                        }
                    }
                    Err(err) => {
                        failed += 1;
                        if cmd.opts.json {
                            json_items.push(format!(
                                "{{\"ok\":false,\"input\":{},\"output\":{},\"error\":{}}}",
                                json::escape_str(&input.display().to_string()),
                                json::escape_str(&output.display().to_string()),
                                json::escape_str(&err)
                            ));
                        } else {
                            eprintln!("failed: {} ({err})", input.display());
                        }
                        if !cmd.continue_on_error {
                            break;
                        }
                    }
                }
            }
        }
    }

    if cmd.opts.json {
        println!(
            "{{\"ok\":{},\"out_dir\":{},\"dry_run\":{},\"total\":{},\"succeeded\":{},\"failed\":{},\"results\":[{}]}}",
            failed == 0,
            json::escape_str(&cmd.out_dir.display().to_string()),
            cmd.opts.dry_run,
            items.len(),
            succeeded,
            failed,
            json_items.join(","),
        );
    } else {
        println!(
            "batch complete: {succeeded}/{} succeeded, {failed} failed",
            items.len()
        );
    }

    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

#[cfg(test)]
mod tests {
    use super::args::{parse_args, Command, HelpTopic};
    use super::io::publish_staged_file;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn parser_enforces_help_version_defaults_and_usage_errors() {
        assert_eq!(parse_args(["--help"]).unwrap(), Command::Help(None));
        assert_eq!(parse_args(["-h"]).unwrap(), Command::Help(None));
        assert_eq!(parse_args(["--version"]).unwrap(), Command::Version);
        assert_eq!(
            parse_args(["render", "--bogus", "--help"]).unwrap(),
            Command::Help(Some(HelpTopic::Render))
        );
        assert_eq!(
            parse_args(["help", "batch"]).unwrap(),
            Command::Help(Some(HelpTopic::Batch))
        );
        assert!(parse_args(["render", "a.flame", "-o", "b.png", "--seed", "-42"]).is_ok());
        assert!(parse_args([] as [&str; 0]).is_err());
        assert!(parse_args(["unknown"]).is_err());
        assert!(parse_args(["render", "a.flame"]).is_err());
        assert!(parse_args(["render", "a.flame", "-o", "--json"]).is_err());
        assert!(parse_args(["render", "a.flame", "-o", "--"]).is_err());
        assert!(parse_args(["render", "a.flame", "-o", "a.png", "--output", "b.png"]).is_err());
        assert!(
            parse_args(["render", "a.flame", "-o", "a.png", "-W", "10", "--width", "20"]).is_err()
        );
        assert!(parse_args(["render", "a.flame", "-o", "b.png", "--threads", "0"]).is_err());
        assert!(parse_args(["render", "a.flame", "-o", "b.png", "--threads", "65"]).is_err());
        assert!(parse_args(["render", "a.flame", "-o", "b.png", "--width", "0"]).is_err());
        assert!(parse_args(["render", "a.flame", "-o", "b.png", "--height", "4097"]).is_err());
        assert!(parse_args(["batch", "--out-dir", "out"]).is_err());
        assert!(parse_args(["batch", "a.flame"]).is_err());
        assert!(parse_args(["batch", "a.flame", "--out-dir", "--json"]).is_err());
        assert!(parse_args(["batch", "a.flame", "--out-dir", "a", "--out-dir", "b"]).is_err());
    }

    #[test]
    fn publish_staged_file_rejects_publish_time_collision_without_clobbering() {
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "rwildfire-publish-unit-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        let staged = dir.join("staged.png");
        let dest = dir.join("dest.png");
        fs::write(&staged, b"new-png").unwrap();
        fs::write(&dest, b"existing-png").unwrap();

        let err = publish_staged_file(&staged, &dest, false).unwrap_err();
        assert!(err.contains("refusing to overwrite"), "{err}");
        assert_eq!(fs::read(&dest).unwrap(), b"existing-png");
        assert!(staged.is_file());

        let _ = fs::remove_dir_all(&dir);
    }
}
