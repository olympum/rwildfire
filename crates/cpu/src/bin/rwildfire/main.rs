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

    use std::path::{Path, PathBuf};

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(prefix: &str) -> Self {
            loop {
                let id = SEQ.fetch_add(1, Ordering::Relaxed);
                let dir =
                    std::env::temp_dir().join(format!("{prefix}-{}-{id}", std::process::id()));
                match fs::create_dir(&dir) {
                    Ok(()) => return Self(dir),
                    Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(err) => panic!("failed to create temp dir {}: {err}", dir.display()),
                }
            }
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn publish_staged_file_rejects_publish_time_collision_without_clobbering() {
        let dir = TempDirGuard::new("rwildfire-publish-unit");
        let staged = dir.path().join("staged.png");
        let dest = dir.path().join("dest.png");
        fs::write(&staged, b"new-png").unwrap();
        fs::write(&dest, b"existing-png").unwrap();

        let err = publish_staged_file(&staged, &dest, false).unwrap_err();
        assert!(err.contains("refusing to overwrite"), "{err}");
        assert_eq!(fs::read(&dest).unwrap(), b"existing-png");
        assert!(staged.is_file());
    }

    // Independent strict RFC-8259 JSON string decoder for verifying json::escape_str round-trips.
    fn decode_u16_hex(chars: &mut std::str::Chars<'_>) -> Result<u16, String> {
        let mut hex = String::with_capacity(4);
        for _ in 0..4 {
            let Some(c) = chars.next() else {
                return Err("truncated \\u escape".into());
            };
            if !c.is_ascii_hexdigit() {
                return Err(format!("non-hex digit {c:?} in \\u escape"));
            }
            hex.push(c);
        }
        u16::from_str_radix(&hex, 16).map_err(|_| format!("invalid hex escape {hex}"))
    }

    fn decode_json_string(raw: &str) -> Result<String, String> {
        let mut chars = raw.chars();
        if chars.next() != Some('"') {
            return Err("missing opening quote".into());
        }
        let mut out = String::new();
        while let Some(ch) = chars.next() {
            match ch {
                '"' => {
                    if chars.next().is_some() {
                        return Err("trailing characters after closing quote".into());
                    }
                    return Ok(out);
                }
                '\\' => match chars.next() {
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some('/') => out.push('/'),
                    Some('b') => out.push('\u{08}'),
                    Some('f') => out.push('\u{0c}'),
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('u') => {
                        let code = decode_u16_hex(&mut chars)?;
                        if (0xD800..=0xDBFF).contains(&code) {
                            if chars.next() != Some('\\') || chars.next() != Some('u') {
                                return Err("unpaired high surrogate in \\u escape".into());
                            }
                            let low = decode_u16_hex(&mut chars)?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return Err("invalid low surrogate in \\u escape".into());
                            }
                            let scalar = 0x10000
                                + (((u32::from(code) - 0xD800) << 10) | (u32::from(low) - 0xDC00));
                            let c = char::from_u32(scalar).ok_or("invalid surrogate scalar")?;
                            out.push(c);
                        } else if (0xDC00..=0xDFFF).contains(&code) {
                            return Err("unpaired low surrogate in \\u escape".into());
                        } else {
                            let c = char::from_u32(u32::from(code))
                                .ok_or("invalid scalar in \\u escape")?;
                            out.push(c);
                        }
                    }
                    other => return Err(format!("invalid escape: {other:?}")),
                },
                c if (c as u32) < 0x20 => return Err(format!("unescaped control char: {c:?}")),
                c => out.push(c),
            }
        }
        Err("unterminated JSON string".into())
    }

    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig {
            cases: 64,
            failure_persistence: None,
            ..ProptestConfig::default()
        })]

        #[test]
        fn cli_parser_json_and_noclobber_properties(
            width in 1usize..=4096usize,
            height in 1usize..=4096usize,
            quality in 1usize..=100_000usize,
            seed in any::<i64>(),
            threads in 1usize..=64usize,
            rgba in any::<bool>(),
            overwrite in any::<bool>(),
            dry_run in any::<bool>(),
            json_mode in any::<bool>(),
            bad_threads in prop_oneof![
                Just(0usize),
                65usize..=500usize
            ],
            bad_dim in prop_oneof![
                Just(0usize),
                4097usize..=20_000usize
            ],
            bad_quality in prop_oneof![
                Just(0usize),
                100_001usize..=250_000usize
            ],
            raw_text in "([ -~\\x00-\\x1f\"\\\\\\n\\r\\t\u{00e9}\u{4e2d}\u{1f525}\u{10437}]{0,48})",
        ) {
            // 1. Valid render flags + native OsString paths (spaces, Unicode, dash-leading after `--`)
            //    round-trip exactly through parse_args.
            let in_path = std::ffi::OsString::from("--scene é 日本.flame");
            let out_path = std::ffi::OsString::from("dir with spaces/out 🔥.png");
            let mut argv: Vec<std::ffi::OsString> = vec![
                "render".into(),
                "-o".into(),
                out_path.clone(),
                "--width".into(),
                width.to_string().into(),
                "--height".into(),
                height.to_string().into(),
                "--quality".into(),
                quality.to_string().into(),
                "--seed".into(),
                seed.to_string().into(),
                "--threads".into(),
                threads.to_string().into(),
            ];
            if rgba { argv.push("--rgba".into()); }
            if overwrite { argv.push("--overwrite".into()); }
            if dry_run { argv.push("--dry-run".into()); }
            if json_mode { argv.push("--json".into()); }
            argv.push("--".into());
            argv.push(in_path.clone());
            let parsed = parse_args(&argv).expect("valid render args");
            match parsed {
                Command::Render(r) => {
                    proptest::prop_assert_eq!(r.input, PathBuf::from(&in_path));
                    proptest::prop_assert_eq!(r.output, PathBuf::from(&out_path));
                    proptest::prop_assert_eq!(r.opts.width, Some(width));
                    proptest::prop_assert_eq!(r.opts.height, Some(height));
                    proptest::prop_assert_eq!(r.opts.quality, Some(quality));
                    proptest::prop_assert_eq!(r.opts.seed, seed);
                    proptest::prop_assert_eq!(r.opts.threads, threads);
                    proptest::prop_assert_eq!(r.opts.rgba, rgba);
                    proptest::prop_assert_eq!(r.opts.overwrite, overwrite);
                    proptest::prop_assert_eq!(r.opts.dry_run, dry_run);
                    proptest::prop_assert_eq!(r.opts.json, json_mode);
                }
                other => proptest::prop_assert!(false, "expected Render, got {other:?}"),
            }

            // 2. Independent pinned limit boundaries (0 / max / max+1) are enforced.
            for ok_argv in [
                vec!["render", "a.flame", "-o", "b.png", "--threads", "1"],
                vec!["render", "a.flame", "-o", "b.png", "--threads", "64"],
                vec!["render", "a.flame", "-o", "b.png", "--width", "4096", "--height", "4096"],
                vec!["render", "a.flame", "-o", "b.png", "--quality", "100000"],
            ] {
                proptest::prop_assert!(parse_args(ok_argv).is_ok());
            }
            for bad_argv in [
                vec!["render", "a.flame", "-o", "b.png", "--threads", "0"],
                vec!["render", "a.flame", "-o", "b.png", "--threads", "65"],
                vec!["render", "a.flame", "-o", "b.png", "--width", "4097"],
                vec!["render", "a.flame", "-o", "b.png", "--height", "4097"],
                vec!["render", "a.flame", "-o", "b.png", "--quality", "0"],
                vec!["render", "a.flame", "-o", "b.png", "--quality", "100001"],
            ] {
                proptest::prop_assert!(parse_args(bad_argv).is_err());
            }
            proptest::prop_assert!(parse_args([
                "render", "a.flame", "-o", "b.png", "--threads", &bad_threads.to_string()
            ]).is_err());
            proptest::prop_assert!(parse_args([
                "render", "a.flame", "-o", "b.png", "--width", &bad_dim.to_string()
            ]).is_err());
            proptest::prop_assert!(parse_args([
                "render", "a.flame", "-o", "b.png", "--height", &bad_dim.to_string()
            ]).is_err());
            proptest::prop_assert!(parse_args([
                "render", "a.flame", "-o", "b.png", "--quality", &bad_quality.to_string()
            ]).is_err());

            // 3. RFC-8259 JSON string escaping round-trips losslessly (including astral Unicode),
            //    and the strict oracle rejects malformed escapes and decodes surrogate pairs.
            let encoded = super::json::escape_str(&raw_text);
            let decoded = decode_json_string(&encoded).expect("valid RFC-8259 JSON string");
            proptest::prop_assert_eq!(decoded, raw_text);
            proptest::prop_assert_eq!(
                decode_json_string("\"\\uD83D\\uDD25\\uD801\\uDC37\"").unwrap(),
                "\u{1f525}\u{10437}"
            );
            for bad_json in ["\"\\u+061\"", "\"\\uD800\"", "\"\\uDC00\"", "\"\\x41\""] {
                proptest::prop_assert!(decode_json_string(bad_json).is_err(), "{bad_json}");
            }
        }

        #[test]
        fn cli_publish_staged_file_preserves_existing_without_overwrite_and_replaces_with_overwrite(
            existing in proptest::collection::vec(any::<u8>(), 1..=64),
            replacement in proptest::collection::vec(any::<u8>(), 1..=64),
            overwrite in any::<bool>(),
        ) {
            let dir = TempDirGuard::new("rwildfire-proptest-pub");
            let staged = dir.path().join("staged.tmp");
            let dest = dir.path().join("dest.png");
            fs::write(&staged, &replacement).unwrap();
            fs::write(&dest, &existing).unwrap();

            let preflight = super::io::preflight_output_path(&dest, overwrite);
            let res = publish_staged_file(&staged, &dest, overwrite);
            if overwrite {
                proptest::prop_assert!(preflight.is_ok(), "preflight overwrite=true failed: {preflight:?}");
                proptest::prop_assert!(res.is_ok(), "overwrite=true failed: {res:?}");
                proptest::prop_assert_eq!(fs::read(&dest).unwrap(), replacement);
                proptest::prop_assert!(!staged.exists());
            } else {
                let pf_err = preflight.unwrap_err();
                proptest::prop_assert!(pf_err.contains("refusing to overwrite"), "preflight must refuse overwrite: {pf_err}");
                let err = res.unwrap_err();
                proptest::prop_assert!(err.contains("refusing to overwrite"), "publish must refuse overwrite: {err}");
                proptest::prop_assert_eq!(fs::read(&dest).unwrap(), existing);
                proptest::prop_assert!(staged.is_file());
            }
        }
    }
}
