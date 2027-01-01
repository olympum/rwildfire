// SPDX-License-Identifier: GPL-3.0-or-later
//! Hand-written, zero-dependency `OsString`-safe CLI parser for `rwildfire` (exit code 2 on usage errors).

use rwildfire_cpu::{default_render_threads, MAX_RENDER_THREADS, PREVIEW_SEED};
use std::ffi::OsString;
use std::path::PathBuf;

pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Help(Option<HelpTopic>),
    Version,
    Inspect(InspectArgs),
    Render(RenderArgs),
    Batch(BatchArgs),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HelpTopic {
    Inspect,
    Render,
    Batch,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct InspectArgs {
    pub(crate) input: PathBuf,
    pub(crate) json: bool,
    pub(crate) cpu_no_denoising: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RenderOptions {
    pub(crate) width: Option<usize>,
    pub(crate) height: Option<usize>,
    pub(crate) quality: Option<usize>,
    pub(crate) seed: i64,
    pub(crate) threads: usize,
    pub(crate) rgba: bool,
    pub(crate) cpu_no_denoising: bool,
    pub(crate) overwrite: bool,
    pub(crate) dry_run: bool,
    pub(crate) json: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            width: None,
            height: None,
            quality: None,
            seed: PREVIEW_SEED,
            threads: default_render_threads(),
            rgba: false,
            cpu_no_denoising: false,
            overwrite: false,
            dry_run: false,
            json: false,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RenderArgs {
    pub(crate) input: PathBuf,
    pub(crate) output: PathBuf,
    pub(crate) opts: RenderOptions,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct BatchArgs {
    pub(crate) inputs: Vec<PathBuf>,
    pub(crate) out_dir: PathBuf,
    pub(crate) continue_on_error: bool,
    pub(crate) opts: RenderOptions,
}

#[derive(Default)]
struct SeenSharedFlags {
    width: bool,
    height: bool,
    quality: bool,
    seed: bool,
    threads: bool,
}

pub(crate) fn help_text(topic: Option<HelpTopic>) -> &'static str {
    match topic {
        None => {
            "\
rwildfire - Deterministic CPU fractal flame renderer (JWildfire 9.20 parity)

USAGE:
  rwildfire <subcommand> [options]
  rwildfire help [subcommand]
  rwildfire --version

SUBCOMMANDS:
  inspect   Validate a .flame file and print metadata and admission status
  render    Render one .flame file to a PNG image (RGB8 or RGBA8)
  batch     Render multiple .flame files or directories into an output directory

EXAMPLES:
  rwildfire inspect scene.flame --json
  rwildfire render scene.flame -o out.png --width 800 --height 600 --quality 50
  rwildfire render scene.flame -o exact.png --threads 1
  rwildfire batch ./flames --out-dir ./renders --continue-on-error

EXIT CODES:
  0  Success
  1  File I/O, XML parse, admission, or render error
  2  Invalid CLI usage or arguments

Run 'rwildfire <subcommand> --help' for subcommand options."
        }
        Some(HelpTopic::Inspect) => {
            "\
Inspect a .flame document without rendering.

USAGE:
  rwildfire inspect <file.flame|-> [options]

OPTIONS:
  --json               Emit machine-readable JSON on stdout
  --cpu-no-denoising   Accept known OPTIX denoiser metadata without denoising
  -h, --help           Show this help message

EXAMPLES:
  rwildfire inspect fixtures/chaos-transitions.flame
  rwildfire inspect fixtures/solid-waves22.flame --json"
        }
        Some(HelpTopic::Render) => {
            "\
Render a single .flame document to a PNG file.

USAGE:
  rwildfire render <file.flame|-> -o <out.png> [options]

OPTIONS:
  -o, --output <path>       Output PNG path (required; refuses to overwrite by default)
  -W, --width <px>          Output width in pixels (1..=4096; default: scene width)
  -H, --height <px>         Output height in pixels (1..=4096; default: scene height)
  -q, --quality <n>         Sample density quality (1..=100000; default: scene quality)
      --seed <i64>          PRNG seed (default: 741103597)
  -t, --threads <1|N|auto>  Worker threads (1 = exact JWildfire 9.20 parity; default: auto)
      --rgba                Write RGBA8 PNG (ordinary flames only)
      --cpu-no-denoising    Accept known OPTIX denoiser metadata without denoising
      --overwrite           Replace an existing regular file atomically (never symlinks/devices)
  -n, --dry-run             Validate scene, budget, and output path without rendering
      --json                Emit machine-readable JSON summary on stdout
  -h, --help                Show this help message

EXAMPLES:
  rwildfire render scene.flame -o out.png --width 800 --height 600 --quality 40
  rwildfire render scene.flame -o oracle.png --threads 1 --json
  rwildfire render scene.flame -o out.png --dry-run"
        }
        Some(HelpTopic::Batch) => {
            "\
Render multiple .flame files (or directories of .flame files) into an output directory.

USAGE:
  rwildfire batch <input...> --out-dir <dir> [options]

OPTIONS:
      --out-dir <dir>       Destination directory for <stem>.png outputs (required)
      --continue-on-error   Keep rendering remaining inputs after a failure
  -W, --width <px>          Output width in pixels (1..=4096; default: scene width)
  -H, --height <px>         Output height in pixels (1..=4096; default: scene height)
  -q, --quality <n>         Sample density quality (1..=100000; default: scene quality)
      --seed <i64>          PRNG seed (default: 741103597)
  -t, --threads <1|N|auto>  Worker threads (1 = exact JWildfire 9.20 parity; default: auto)
      --rgba                Write RGBA8 PNGs (ordinary flames only)
      --cpu-no-denoising    Accept known OPTIX denoiser metadata without denoising
      --overwrite           Replace existing regular files atomically (never symlinks/devices)
  -n, --dry-run             Validate all inputs and outputs without rendering or writing
      --json                Emit machine-readable JSON report on stdout
  -h, --help                Show this help message

EXAMPLES:
  rwildfire batch a.flame b.flame --out-dir ./renders
  rwildfire batch ./flames --out-dir ./renders --continue-on-error --json"
        }
    }
}

pub(crate) fn parse_args<I, S>(iter: I) -> Result<Command, String>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let args: Vec<OsString> = iter.into_iter().map(Into::into).collect();
    if args.is_empty() {
        return Err(
            "missing subcommand (expected 'inspect', 'render', or 'batch'; run 'rwildfire --help')"
                .into(),
        );
    }

    let first = args[0]
        .to_str()
        .ok_or_else(|| "subcommand must be valid UTF-8 (run 'rwildfire --help')".to_owned())?;
    match first {
        "-h" | "--help" => Ok(Command::Help(None)),
        "--version" => {
            if args.len() > 1 {
                return Err("--version does not accept additional arguments".into());
            }
            Ok(Command::Version)
        }
        "help" => match args.get(1).and_then(|s| s.to_str()) {
            None if args.len() == 1 => Ok(Command::Help(None)),
            Some("inspect") if args.len() == 2 => Ok(Command::Help(Some(HelpTopic::Inspect))),
            Some("render") if args.len() == 2 => Ok(Command::Help(Some(HelpTopic::Render))),
            Some("batch") if args.len() == 2 => Ok(Command::Help(Some(HelpTopic::Batch))),
            _ => Err(format!(
                "unknown help topic '{}' (expected 'inspect', 'render', or 'batch')",
                args[1].to_string_lossy()
            )),
        },
        "inspect" => parse_inspect(&args[1..]),
        "render" => parse_render(&args[1..]),
        "batch" => parse_batch(&args[1..]),
        other => Err(format!(
            "unknown subcommand '{other}' (expected 'inspect', 'render', or 'batch'; run 'rwildfire --help')"
        )),
    }
}

fn has_help_flag(args: &[OsString]) -> bool {
    for arg in args {
        if arg == "--" {
            break;
        }
        if arg == "-h" || arg == "--help" {
            return true;
        }
    }
    false
}

fn parse_inspect(args: &[OsString]) -> Result<Command, String> {
    if has_help_flag(args) {
        return Ok(Command::Help(Some(HelpTopic::Inspect)));
    }
    let mut input: Option<PathBuf> = None;
    let mut json = false;
    let mut cpu_no_denoising = false;
    let mut positional_only = false;

    for arg in args {
        if !positional_only && arg == "--" {
            positional_only = true;
            continue;
        }
        if !positional_only && looks_like_flag(arg) {
            let flag = arg
                .to_str()
                .ok_or_else(|| format!("invalid UTF-8 flag '{}'", arg.to_string_lossy()))?;
            match flag {
                "--json" => json = true,
                "--cpu-no-denoising" => cpu_no_denoising = true,
                other => return Err(format!("unknown inspect flag '{other}'")),
            }
        } else if input.is_none() {
            input = Some(PathBuf::from(arg));
        } else {
            return Err(format!(
                "unexpected extra argument '{}' for inspect",
                arg.to_string_lossy()
            ));
        }
    }

    let input = input.ok_or_else(|| {
        "inspect requires a <file.flame> path (run 'rwildfire inspect --help')".to_owned()
    })?;
    Ok(Command::Inspect(InspectArgs {
        input,
        json,
        cpu_no_denoising,
    }))
}

fn looks_like_flag(arg: &OsString) -> bool {
    let s = arg.to_string_lossy();
    s.starts_with('-') && s != "-"
}

/// Splits `--flag=value` while preserving arbitrary non-UTF-8 `OsString` path values.
fn split_os_flag(arg: &OsString) -> Result<(String, Option<OsString>), String> {
    if let Some(s) = arg.to_str() {
        return Ok(match s.split_once('=') {
            Some((k, v)) => (k.to_owned(), Some(OsString::from(v))),
            None => (s.to_owned(), None),
        });
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let bytes = arg.as_bytes();
        if let Some(pos) = bytes.iter().position(|&b| b == b'=') {
            let k = std::str::from_utf8(&bytes[..pos])
                .map_err(|_| format!("invalid UTF-8 flag '{}'", arg.to_string_lossy()))?;
            let v = std::ffi::OsStr::from_bytes(&bytes[pos + 1..]).to_os_string();
            return Ok((k.to_owned(), Some(v)));
        }
    }
    Err(format!("invalid UTF-8 flag '{}'", arg.to_string_lossy()))
}

fn take_path_value(
    flag: &str,
    inline: Option<OsString>,
    args: &[OsString],
    idx: &mut usize,
) -> Result<PathBuf, String> {
    let val = if let Some(v) = inline {
        v
    } else {
        *idx += 1;
        let next = args
            .get(*idx)
            .ok_or_else(|| format!("flag '{flag}' requires a value"))?;
        if looks_like_flag(next) || next == "--" {
            return Err(format!(
                "flag '{flag}' requires a path value (found '{}'; use '{flag}=<path>' for names starting with '-')",
                next.to_string_lossy()
            ));
        }
        next.clone()
    };
    if val.is_empty() {
        return Err(format!("flag '{flag}' requires a non-empty path"));
    }
    Ok(PathBuf::from(val))
}

fn take_utf8_value(
    flag: &str,
    inline: Option<OsString>,
    args: &[OsString],
    idx: &mut usize,
    allow_negative: bool,
) -> Result<String, String> {
    let val = if let Some(v) = inline {
        v
    } else {
        *idx += 1;
        let next = args
            .get(*idx)
            .ok_or_else(|| format!("flag '{flag}' requires a value"))?;
        let s = next
            .to_str()
            .ok_or_else(|| format!("flag '{flag}' value must be valid UTF-8"))?;
        if s == "--"
            || (s.starts_with('-')
                && !(allow_negative && s[1..].bytes().all(|b| b.is_ascii_digit())))
        {
            return Err(format!("flag '{flag}' requires a value (found '{s}')"));
        }
        next.clone()
    };
    val.into_string()
        .map_err(|_| format!("flag '{flag}' value must be valid UTF-8"))
}

fn parse_positive_usize(flag: &str, raw: &str, max: usize) -> Result<usize, String> {
    let val = raw
        .parse::<usize>()
        .map_err(|_| format!("invalid value '{raw}' for {flag}: expected integer in 1..={max}"))?;
    if !(1..=max).contains(&val) {
        return Err(format!(
            "invalid value '{raw}' for {flag}: expected integer in 1..={max}"
        ));
    }
    Ok(val)
}

fn parse_threads(raw: &str) -> Result<usize, String> {
    if raw.eq_ignore_ascii_case("auto") {
        return Ok(default_render_threads());
    }
    parse_positive_usize("--threads", raw, MAX_RENDER_THREADS)
}

fn try_parse_shared_render_flag(
    flag: &str,
    inline: Option<OsString>,
    args: &[OsString],
    idx: &mut usize,
    opts: &mut RenderOptions,
    seen: &mut SeenSharedFlags,
) -> Result<bool, String> {
    match flag {
        "-W" | "--width" => {
            if seen.width {
                return Err("duplicate flag --width/-W".into());
            }
            let v = take_utf8_value(flag, inline, args, idx, false)?;
            opts.width = Some(parse_positive_usize(flag, &v, 4096)?);
            seen.width = true;
        }
        "-H" | "--height" => {
            if seen.height {
                return Err("duplicate flag --height/-H".into());
            }
            let v = take_utf8_value(flag, inline, args, idx, false)?;
            opts.height = Some(parse_positive_usize(flag, &v, 4096)?);
            seen.height = true;
        }
        "-q" | "--quality" => {
            if seen.quality {
                return Err("duplicate flag --quality/-q".into());
            }
            let v = take_utf8_value(flag, inline, args, idx, false)?;
            opts.quality = Some(parse_positive_usize(flag, &v, 100_000)?);
            seen.quality = true;
        }
        "--seed" => {
            if seen.seed {
                return Err("duplicate flag --seed".into());
            }
            let v = take_utf8_value(flag, inline, args, idx, true)?;
            opts.seed = v
                .parse::<i64>()
                .map_err(|_| format!("invalid value '{v}' for --seed: expected 64-bit integer"))?;
            seen.seed = true;
        }
        "-t" | "--threads" => {
            if seen.threads {
                return Err("duplicate flag --threads/-t".into());
            }
            let v = take_utf8_value(flag, inline, args, idx, false)?;
            opts.threads = parse_threads(&v)?;
            seen.threads = true;
        }
        "--rgba" => {
            if inline.is_some() {
                return Err("--rgba does not take a value".into());
            }
            opts.rgba = true;
        }
        "--cpu-no-denoising" => {
            if inline.is_some() {
                return Err("--cpu-no-denoising does not take a value".into());
            }
            opts.cpu_no_denoising = true;
        }
        "--overwrite" => {
            if inline.is_some() {
                return Err("--overwrite does not take a value".into());
            }
            opts.overwrite = true;
        }
        "-n" | "--dry-run" => {
            if inline.is_some() {
                return Err("--dry-run does not take a value".into());
            }
            opts.dry_run = true;
        }
        "--json" => {
            if inline.is_some() {
                return Err("--json does not take a value".into());
            }
            opts.json = true;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn parse_render(args: &[OsString]) -> Result<Command, String> {
    if has_help_flag(args) {
        return Ok(Command::Help(Some(HelpTopic::Render)));
    }
    let mut input: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut opts = RenderOptions::default();
    let mut seen = SeenSharedFlags::default();
    let mut positional_only = false;
    let mut i = 0;

    while i < args.len() {
        let arg = &args[i];
        if !positional_only && arg == "--" {
            positional_only = true;
            i += 1;
            continue;
        }
        if !positional_only && looks_like_flag(arg) {
            let (flag, inline) = split_os_flag(arg)?;
            if flag == "-o" || flag == "--output" {
                if output.is_some() {
                    return Err("duplicate flag --output/-o".into());
                }
                output = Some(take_path_value(&flag, inline, args, &mut i)?);
            } else if !try_parse_shared_render_flag(
                &flag, inline, args, &mut i, &mut opts, &mut seen,
            )? {
                return Err(format!("unknown render flag '{flag}'"));
            }
        } else if input.is_none() {
            input = Some(PathBuf::from(arg));
        } else {
            return Err(format!(
                "unexpected extra argument '{}' for render",
                arg.to_string_lossy()
            ));
        }
        i += 1;
    }

    let input = input.ok_or_else(|| {
        "render requires a <file.flame> path (run 'rwildfire render --help')".to_owned()
    })?;
    let output = output.ok_or_else(|| {
        "render requires -o/--output <out.png> (run 'rwildfire render --help')".to_owned()
    })?;
    Ok(Command::Render(RenderArgs {
        input,
        output,
        opts,
    }))
}

fn parse_batch(args: &[OsString]) -> Result<Command, String> {
    if has_help_flag(args) {
        return Ok(Command::Help(Some(HelpTopic::Batch)));
    }
    let mut inputs: Vec<PathBuf> = Vec::new();
    let mut out_dir: Option<PathBuf> = None;
    let mut continue_on_error = false;
    let mut opts = RenderOptions::default();
    let mut seen = SeenSharedFlags::default();
    let mut positional_only = false;
    let mut i = 0;

    while i < args.len() {
        let arg = &args[i];
        if !positional_only && arg == "--" {
            positional_only = true;
            i += 1;
            continue;
        }
        if !positional_only && looks_like_flag(arg) {
            let (flag, inline) = split_os_flag(arg)?;
            if flag == "--out-dir" {
                if out_dir.is_some() {
                    return Err("duplicate flag --out-dir".into());
                }
                out_dir = Some(take_path_value(&flag, inline, args, &mut i)?);
            } else if flag == "--continue-on-error" {
                if inline.is_some() {
                    return Err("--continue-on-error does not take a value".into());
                }
                continue_on_error = true;
            } else if !try_parse_shared_render_flag(
                &flag, inline, args, &mut i, &mut opts, &mut seen,
            )? {
                return Err(format!("unknown batch flag '{flag}'"));
            }
        } else {
            inputs.push(PathBuf::from(arg));
        }
        i += 1;
    }

    if inputs.is_empty() {
        return Err(
            "batch requires at least one input file or directory (run 'rwildfire batch --help')"
                .into(),
        );
    }
    let out_dir = out_dir.ok_or_else(|| {
        "batch requires --out-dir <dir> (run 'rwildfire batch --help')".to_owned()
    })?;
    Ok(Command::Batch(BatchArgs {
        inputs,
        out_dir,
        continue_on_error,
        opts,
    }))
}
