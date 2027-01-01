// SPDX-License-Identifier: GPL-3.0-or-later
//! End-to-end integration tests for the `rwildfire` CLI binary (`inspect`, `render`, `batch`).

use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

const BIN: &str = env!("CARGO_BIN_EXE_rwildfire");
static DIR_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let seq = DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "rwildfire-cli-test-{tag}-{}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp test dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

fn run_cli(args: &[&str]) -> Output {
    Command::new(BIN)
        .args(args)
        .output()
        .expect("spawn rwildfire CLI")
}

fn decode_png(path: &Path) -> (u32, u32, png::ColorType, Vec<u8>) {
    let bytes = fs::read(path).expect("read PNG");
    let mut reader = png::Decoder::new(Cursor::new(bytes))
        .read_info()
        .expect("decode PNG header");
    let info = reader.info();
    let (w, h, color) = (info.width, info.height, info.color_type);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut buf).expect("decode PNG frame");
    buf.truncate(frame.buffer_size());
    (w, h, color, buf)
}

#[test]
fn help_version_and_usage_exit_codes() {
    for args in [
        &["--help"][..],
        &["-h"][..],
        &["help"][..],
        &["help", "render"][..],
        &["render", "--unknown-flag", "--help"][..],
    ] {
        let out = run_cli(args);
        assert_eq!(out.status.code(), Some(0), "args={args:?}");
        assert!(!out.stdout.is_empty());
    }

    let ver = run_cli(&["--version"]);
    assert_eq!(ver.status.code(), Some(0));
    let ver_str = String::from_utf8(ver.stdout).unwrap();
    assert!(
        ver_str.trim().starts_with("rwildfire "),
        "unexpected version output: {ver_str:?}"
    );

    for bad in [
        &[][..],
        &["bogus"][..],
        &["inspect"][..],
        &["render", "a.flame"][..],
        &["render", "a.flame", "-o", "--json"][..],
        &["render", "a.flame", "-o", "--"][..],
        &["render", "a.flame", "-o", "a.png", "--output", "b.png"][..],
        &["render", "a.flame", "-o", "b.png", "--threads", "0"][..],
        &["render", "a.flame", "-o", "b.png", "--threads", "65"][..],
        &["render", "a.flame", "-o", "b.png", "--width", "0"][..],
        &["render", "a.flame", "-o", "b.png", "--height", "4097"][..],
        &["batch", "--out-dir", "out"][..],
        &["batch", "a.flame"][..],
        &["batch", "a.flame", "--out-dir", "--json"][..],
        &["batch", "a.flame", "--out-dir", "a", "--out-dir", "b"][..],
    ] {
        let out = run_cli(bad);
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected exit 2 for {bad:?}, got {:?} stderr={}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            out.stdout.is_empty(),
            "usage error should not write stdout for {bad:?}"
        );
        assert!(!out.stderr.is_empty());
    }
}

#[test]
fn inspect_ordinary_solid_stdin_and_rejected_json() {
    let ord = fixture("chaos-transitions.flame");
    let out = run_cli(&["inspect", ord.to_str().unwrap(), "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("\"admitted\":true"), "{text}");
    assert!(text.contains("\"mode\":\"ordinary\""), "{text}");
    assert!(text.contains("\"layout\":\"flat\""), "{text}");
    assert!(text.contains("\"width\":160"), "{text}");
    assert!(text.contains("\"height\":120"), "{text}");

    // Layered `<jwf-flame>` document is admitted cleanly across inspect & render.
    let layered = fixture("layer-rounds.flame");
    let layered_out = run_cli(&["inspect", layered.to_str().unwrap(), "--json"]);
    assert_eq!(
        layered_out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&layered_out.stderr)
    );
    let layered_txt = String::from_utf8(layered_out.stdout).unwrap();
    assert!(layered_txt.contains("\"admitted\":true"), "{layered_txt}");
    assert!(
        layered_txt.contains("\"layout\":\"layered\""),
        "{layered_txt}"
    );

    // Consistent cross-platform denoiser admission: OPTIX fails by default, succeeds with --cpu-no-denoising.
    let dir_den = TempDir::new("inspect-denoiser");
    let optix_path = dir_den.path().join("optix.flame");
    let base_xml = fs::read_to_string(&ord).unwrap();
    fs::write(
        &optix_path,
        base_xml.replacen("<flame ", "<flame ai_post_denoiser=\"OPTIX\" ", 1),
    )
    .unwrap();
    let optix_def = run_cli(&["inspect", optix_path.to_str().unwrap(), "--json"]);
    assert_eq!(optix_def.status.code(), Some(1));
    assert!(String::from_utf8(optix_def.stdout)
        .unwrap()
        .contains("\"admitted\":false"));
    let optix_ok = run_cli(&[
        "inspect",
        optix_path.to_str().unwrap(),
        "--cpu-no-denoising",
        "--json",
    ]);
    assert_eq!(optix_ok.status.code(), Some(0));
    assert!(String::from_utf8(optix_ok.stdout)
        .unwrap()
        .contains("\"admitted\":true"));

    #[cfg(all(
        any(target_os = "linux", target_os = "windows"),
        target_arch = "x86_64"
    ))]
    {
        let solid = fixture("solid-waves22.flame");
        let out = run_cli(&["inspect", solid.to_str().unwrap(), "--json"]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains("\"admitted\":true"), "{text}");
        assert!(text.contains("\"mode\":\"solid\""), "{text}");
        assert!(text.contains("\"shadow_type\":\"FAST\""), "{text}");
    }

    // Stdin inspect (`-`).
    let xml = fs::read_to_string(&ord).unwrap();
    let mut child = Command::new(BIN)
        .args(["inspect", "-", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(xml.as_bytes())
        .unwrap();
    let stdin_out = child.wait_with_output().unwrap();
    assert_eq!(stdin_out.status.code(), Some(0));
    let stdin_txt = String::from_utf8(stdin_out.stdout).unwrap();
    assert!(stdin_txt.contains("\"admitted\":true"), "{stdin_txt}");

    // Unsupported variation fails admission with exit 1 and JSON reason.
    let dir = TempDir::new("inspect-reject");
    let bad_path = dir.path().join("bad.flame");
    fs::write(&bad_path, xml.replace("linear3D=\"1\"", "custom_wf=\"1\"")).unwrap();
    let rej = run_cli(&["inspect", bad_path.to_str().unwrap(), "--json"]);
    assert_eq!(rej.status.code(), Some(1));
    let rej_txt = String::from_utf8(rej.stdout).unwrap();
    assert!(rej_txt.contains("\"admitted\":false"), "{rej_txt}");
    assert!(rej_txt.contains("custom_wf"), "{rej_txt}");
}

#[test]
fn render_rgb_rgba_solid_determinism_dry_run_and_noclobber() {
    let dir = TempDir::new("render");
    let ord = fixture("chaos-transitions.flame");
    let out_rgb = dir.path().join("chaos-1t.png");

    // 1. Dry run validates without creating output.
    let dry = run_cli(&[
        "render",
        ord.to_str().unwrap(),
        "-o",
        out_rgb.to_str().unwrap(),
        "--width",
        "64",
        "--height",
        "48",
        "--quality",
        "10",
        "--threads",
        "1",
        "--dry-run",
        "--json",
    ]);
    assert_eq!(
        dry.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let dry_txt = String::from_utf8(dry.stdout).unwrap();
    assert!(dry_txt.contains("\"dry_run\":true"), "{dry_txt}");
    assert!(!out_rgb.exists(), "--dry-run must not write output file");

    // 2. Render 1T RGB matches rwildfire_cpu::RenderRequest bit-for-bit.
    let r1 = run_cli(&[
        "render",
        ord.to_str().unwrap(),
        "-o",
        out_rgb.to_str().unwrap(),
        "--width",
        "64",
        "--height",
        "48",
        "--quality",
        "10",
        "--threads",
        "1",
        "--json",
    ]);
    assert_eq!(
        r1.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&r1.stderr)
    );
    let (w, h, color, decoded_rgb) = decode_png(&out_rgb);
    assert_eq!((w, h, color), (64, 48, png::ColorType::Rgb));

    let xml = fs::read_to_string(&ord).unwrap();
    let sc = rwildfire_cpu::scene::parse(&xml).unwrap();
    let expected_rgb =
        rwildfire_cpu::RenderRequest::from_scene(&sc, 64, 48, 10, rwildfire_cpu::PREVIEW_SEED)
            .resolve(&sc)
            .unwrap()
            .render()
            .unwrap();
    assert_eq!(
        decoded_rgb, expected_rgb,
        "CLI --threads 1 RGB must match library single-thread oracle bit-for-bit"
    );

    // 3. No-clobber default refuses overwriting existing file; --overwrite replaces it.
    let orig_bytes = fs::read(&out_rgb).unwrap();
    let clobber = run_cli(&[
        "render",
        ord.to_str().unwrap(),
        "-o",
        out_rgb.to_str().unwrap(),
        "--width",
        "64",
        "--height",
        "48",
        "--quality",
        "10",
        "--threads",
        "4",
    ]);
    assert_eq!(clobber.status.code(), Some(1));
    assert_eq!(
        fs::read(&out_rgb).unwrap(),
        orig_bytes,
        "failed no-clobber render must not alter existing file"
    );

    let overwrite = run_cli(&[
        "render",
        ord.to_str().unwrap(),
        "-o",
        out_rgb.to_str().unwrap(),
        "--width",
        "64",
        "--height",
        "48",
        "--quality",
        "10",
        "--threads",
        "4",
        "--overwrite",
    ]);
    assert_eq!(
        overwrite.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&overwrite.stderr)
    );
    let mt_a = decode_png(&out_rgb).3;
    let out_mt_b = dir.path().join("chaos-4t-b.png");
    let r_mt_b = run_cli(&[
        "render",
        ord.to_str().unwrap(),
        "-o",
        out_mt_b.to_str().unwrap(),
        "--width",
        "64",
        "--height",
        "48",
        "--quality",
        "10",
        "--threads",
        "4",
    ]);
    assert_eq!(r_mt_b.status.code(), Some(0));
    assert_eq!(
        mt_a,
        decode_png(&out_mt_b).3,
        "4T CLI render must repeat identically"
    );

    // 4. Symlink destination is refused even with --overwrite (Unix and Windows when permitted).
    #[cfg(unix)]
    {
        let target = dir.path().join("keep.txt");
        fs::write(&target, b"untouched").unwrap();
        let link = dir.path().join("link.png");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        for extra in [&[][..], &["--overwrite"][..]] {
            let mut args = vec![
                "render",
                ord.to_str().unwrap(),
                "-o",
                link.to_str().unwrap(),
                "--width",
                "32",
                "--height",
                "24",
                "--quality",
                "5",
            ];
            args.extend_from_slice(extra);
            let res = run_cli(&args);
            assert_eq!(res.status.code(), Some(1));
            assert!(link.is_symlink());
            assert_eq!(fs::read(&target).unwrap(), b"untouched");
        }
        // Special device files like /dev/null must be refused even in --dry-run / --overwrite.
        let devnull = run_cli(&[
            "render",
            ord.to_str().unwrap(),
            "-o",
            "/dev/null",
            "--overwrite",
            "--dry-run",
        ]);
        assert_eq!(devnull.status.code(), Some(1));
    }
    #[cfg(windows)]
    {
        let target = dir.path().join("keep.txt");
        fs::write(&target, b"untouched").unwrap();
        let link = dir.path().join("link.png");
        match std::os::windows::fs::symlink_file(&target, &link) {
            Ok(()) => {
                for extra in [&[][..], &["--overwrite"][..]] {
                    let mut args = vec![
                        "render",
                        ord.to_str().unwrap(),
                        "-o",
                        link.to_str().unwrap(),
                        "--width",
                        "32",
                        "--height",
                        "24",
                        "--quality",
                        "5",
                    ];
                    args.extend_from_slice(extra);
                    let res = run_cli(&args);
                    assert_eq!(res.status.code(), Some(1));
                    assert!(fs::symlink_metadata(&link)
                        .unwrap()
                        .file_type()
                        .is_symlink());
                    assert_eq!(fs::read(&target).unwrap(), b"untouched");
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {}
            Err(err) => panic!("unexpected symlink_file error: {err}"),
        }
    }

    // 5. Ordinary RGBA output.
    let waves = fixture("waves22.flame");
    let out_rgba = dir.path().join("waves-rgba.png");
    let r_rgba = run_cli(&[
        "render",
        waves.to_str().unwrap(),
        "-o",
        out_rgba.to_str().unwrap(),
        "--width",
        "48",
        "--height",
        "36",
        "--quality",
        "5",
        "--threads",
        "2",
        "--rgba",
    ]);
    assert_eq!(
        r_rgba.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&r_rgba.stderr)
    );
    let (rw, rh, rcolor, rpx) = decode_png(&out_rgba);
    assert_eq!((rw, rh, rcolor), (48, 36, png::ColorType::Rgba));
    assert_eq!(rpx.len(), 48 * 36 * 4);

    // 6. Solid multi-threaded render repeats identically and rejects --rgba.
    #[cfg(all(
        any(target_os = "linux", target_os = "windows"),
        target_arch = "x86_64"
    ))]
    {
        let solid = fixture("solid-waves22.flame");
        let solid_a = dir.path().join("solid-a.png");
        let solid_b = dir.path().join("solid-b.png");
        for dst in [&solid_a, &solid_b] {
            let res = run_cli(&[
                "render",
                solid.to_str().unwrap(),
                "-o",
                dst.to_str().unwrap(),
                "--width",
                "64",
                "--height",
                "48",
                "--quality",
                "8",
                "--threads",
                "4",
            ]);
            assert_eq!(
                res.status.code(),
                Some(0),
                "stderr={}",
                String::from_utf8_lossy(&res.stderr)
            );
        }
        assert_eq!(decode_png(&solid_a).3, decode_png(&solid_b).3);

        let solid_rgba = dir.path().join("solid-rgba.png");
        let bad_rgba = run_cli(&[
            "render",
            solid.to_str().unwrap(),
            "-o",
            solid_rgba.to_str().unwrap(),
            "--width",
            "32",
            "--height",
            "24",
            "--quality",
            "5",
            "--rgba",
        ]);
        assert_eq!(bad_rgba.status.code(), Some(1));
        assert!(!solid_rgba.exists());
    }
}

#[test]
fn batch_directory_continue_on_error_and_collision_rejection() {
    let dir = TempDir::new("batch");
    let in_dir = dir.path().join("in");
    let out_dir = dir.path().join("out");
    fs::create_dir_all(&in_dir).unwrap();
    fs::copy(
        fixture("chaos-transitions.flame"),
        in_dir.join("alpha.flame"),
    )
    .unwrap();
    fs::copy(fixture("translation-only.flame"), in_dir.join("beta.flame")).unwrap();
    // Non-.flame sibling file must be ignored by directory scan.
    fs::write(in_dir.join("notes.txt"), b"ignore me").unwrap();

    let res = run_cli(&[
        "batch",
        in_dir.to_str().unwrap(),
        "--out-dir",
        out_dir.to_str().unwrap(),
        "--width",
        "48",
        "--height",
        "36",
        "--quality",
        "6",
        "--threads",
        "2",
        "--json",
    ]);
    assert_eq!(
        res.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&res.stderr)
    );
    let txt = String::from_utf8(res.stdout).unwrap();
    assert!(txt.contains("\"total\":2"), "{txt}");
    assert!(txt.contains("\"succeeded\":2"), "{txt}");
    assert!(txt.contains("\"failed\":0"), "{txt}");
    assert_eq!(decode_png(&out_dir.join("alpha.png")).0, 48);
    assert_eq!(decode_png(&out_dir.join("beta.png")).0, 48);

    // --continue-on-error with 1 broken + 1 valid flame renders the valid one and exits 1.
    let mixed_dir = dir.path().join("mixed");
    let mixed_out = dir.path().join("mixed-out");
    fs::create_dir_all(&mixed_dir).unwrap();
    fs::write(mixed_dir.join("01-broken.flame"), b"<not-valid-xml").unwrap();
    fs::copy(
        fixture("translation-only.flame"),
        mixed_dir.join("02-good.flame"),
    )
    .unwrap();

    let cont = run_cli(&[
        "batch",
        mixed_dir.to_str().unwrap(),
        "--out-dir",
        mixed_out.to_str().unwrap(),
        "--width",
        "32",
        "--height",
        "24",
        "--quality",
        "5",
        "--continue-on-error",
        "--json",
    ]);
    assert_eq!(cont.status.code(), Some(1));
    let cont_txt = String::from_utf8(cont.stdout).unwrap();
    assert!(cont_txt.contains("\"succeeded\":1"), "{cont_txt}");
    assert!(cont_txt.contains("\"failed\":1"), "{cont_txt}");
    assert!(mixed_out.join("02-good.png").is_file());

    // Stem collision across two directories (including case-insensitive Foo vs foo)
    // fails with structured JSON before creating outputs.
    let d1 = dir.path().join("d1");
    let d2 = dir.path().join("d2");
    let col_out = dir.path().join("col-out");
    fs::create_dir_all(&d1).unwrap();
    fs::create_dir_all(&d2).unwrap();
    let f1 = d1.join("Dup.flame");
    let f2 = d2.join("dup.flame");
    fs::copy(fixture("translation-only.flame"), &f1).unwrap();
    fs::copy(fixture("chaos-transitions.flame"), &f2).unwrap();
    let col = run_cli(&[
        "batch",
        f1.to_str().unwrap(),
        f2.to_str().unwrap(),
        "--out-dir",
        col_out.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(col.status.code(), Some(1));
    assert!(!col_out.exists());
    let col_txt = String::from_utf8(col.stdout).unwrap();
    assert!(col_txt.contains("\"ok\":false"), "{col_txt}");
    assert!(col_txt.contains("collision"), "{col_txt}");

    // Batch --continue-on-error keeps rendering after a missing input and emits JSON report.
    let miss_out = dir.path().join("miss-out");
    let miss_path = dir.path().join("does-not-exist.flame");
    let miss = run_cli(&[
        "batch",
        miss_path.to_str().unwrap(),
        f2.to_str().unwrap(),
        "--out-dir",
        miss_out.to_str().unwrap(),
        "--width",
        "32",
        "--height",
        "24",
        "--quality",
        "5",
        "--continue-on-error",
        "--json",
    ]);
    assert_eq!(miss.status.code(), Some(1));
    let miss_txt = String::from_utf8(miss.stdout).unwrap();
    assert!(miss_txt.contains("\"succeeded\":1"), "{miss_txt}");
    assert!(miss_txt.contains("\"failed\":1"), "{miss_txt}");
    assert!(miss_out.join("dup.png").is_file());

    // Batch --dry-run rejects an --out-dir nested beneath an existing regular file.
    let blocking_file = dir.path().join("not-a-dir");
    fs::write(&blocking_file, b"file").unwrap();
    let bad_dir = blocking_file.join("nested");
    let bad_dry = run_cli(&[
        "batch",
        f2.to_str().unwrap(),
        "--out-dir",
        bad_dir.to_str().unwrap(),
        "--dry-run",
        "--json",
    ]);
    assert_eq!(bad_dry.status.code(), Some(1));
    let bad_dry_txt = String::from_utf8(bad_dry.stdout).unwrap();
    assert!(bad_dry_txt.contains("\"ok\":false"), "{bad_dry_txt}");
}

use proptest::prelude::*;
use std::collections::BTreeMap;

#[derive(Debug, PartialEq)]
enum JsonVal {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Null,
}

fn parse_json_object(input: &str) -> Result<BTreeMap<String, JsonVal>, String> {
    let bytes = input.as_bytes();
    let mut pos = 0usize;

    let skip_ws = |pos: &mut usize| {
        while *pos < bytes.len() && matches!(bytes[*pos], b' ' | b'\t' | b'\r' | b'\n') {
            *pos += 1;
        }
    };
    let parse_str = |pos: &mut usize| -> Result<String, String> {
        if *pos >= bytes.len() || bytes[*pos] != b'"' {
            return Err(format!("expected '\"' at byte {}", *pos));
        }
        *pos += 1;
        let mut out = String::new();
        while *pos < bytes.len() {
            let b = bytes[*pos];
            if b == b'"' {
                *pos += 1;
                return Ok(out);
            }
            if b < 0x20 {
                return Err(format!("unescaped control byte 0x{b:02x}"));
            }
            if b == b'\\' {
                *pos += 1;
                if *pos >= bytes.len() {
                    return Err("unterminated escape".into());
                }
                match bytes[*pos] {
                    b'"' => {
                        out.push('"');
                        *pos += 1;
                    }
                    b'\\' => {
                        out.push('\\');
                        *pos += 1;
                    }
                    b'/' => {
                        out.push('/');
                        *pos += 1;
                    }
                    b'b' => {
                        out.push('\u{08}');
                        *pos += 1;
                    }
                    b'f' => {
                        out.push('\u{0c}');
                        *pos += 1;
                    }
                    b'n' => {
                        out.push('\n');
                        *pos += 1;
                    }
                    b'r' => {
                        out.push('\r');
                        *pos += 1;
                    }
                    b't' => {
                        out.push('\t');
                        *pos += 1;
                    }
                    b'u' => {
                        *pos += 1;
                        if *pos + 4 > bytes.len()
                            || !bytes[*pos..*pos + 4].iter().all(u8::is_ascii_hexdigit)
                        {
                            return Err("invalid \\u escape".into());
                        }
                        let hex = std::str::from_utf8(&bytes[*pos..*pos + 4]).unwrap();
                        let code = u16::from_str_radix(hex, 16).map_err(|e| e.to_string())?;
                        *pos += 4;
                        let ch = char::from_u32(u32::from(code))
                            .ok_or_else(|| format!("invalid scalar 0x{code:04x}"))?;
                        out.push(ch);
                    }
                    other => return Err(format!("invalid escape byte 0x{other:02x}")),
                }
            } else {
                let ch = input[*pos..].chars().next().ok_or("invalid utf-8")?;
                out.push(ch);
                *pos += ch.len_utf8();
            }
        }
        Err("unterminated JSON string".into())
    };

    skip_ws(&mut pos);
    if pos >= bytes.len() || bytes[pos] != b'{' {
        return Err("expected '{'".into());
    }
    pos += 1;
    skip_ws(&mut pos);
    let mut map = BTreeMap::new();
    if pos < bytes.len() && bytes[pos] == b'}' {
        pos += 1;
    } else {
        loop {
            skip_ws(&mut pos);
            let key = parse_str(&mut pos)?;
            skip_ws(&mut pos);
            if pos >= bytes.len() || bytes[pos] != b':' {
                return Err(format!("expected ':' after key {key:?}"));
            }
            pos += 1;
            skip_ws(&mut pos);
            if pos >= bytes.len() {
                return Err(format!("missing value for key {key:?}"));
            }
            let val = match bytes[pos] {
                b'"' => JsonVal::Str(parse_str(&mut pos)?),
                b't' if input[pos..].starts_with("true") => {
                    pos += 4;
                    JsonVal::Bool(true)
                }
                b'f' if input[pos..].starts_with("false") => {
                    pos += 5;
                    JsonVal::Bool(false)
                }
                b'n' if input[pos..].starts_with("null") => {
                    pos += 4;
                    JsonVal::Null
                }
                b'-' | b'0'..=b'9' => {
                    let start = pos;
                    if bytes[pos] == b'-' {
                        pos += 1;
                    }
                    while pos < bytes.len()
                        && matches!(bytes[pos], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                    {
                        pos += 1;
                    }
                    let token = &input[start..pos];
                    if token.contains(['.', 'e', 'E']) {
                        let f: f64 = token.parse().map_err(|_| format!("bad float {token}"))?;
                        JsonVal::Float(f)
                    } else {
                        let i: i64 = token.parse().map_err(|_| format!("bad int {token}"))?;
                        JsonVal::Int(i)
                    }
                }
                other => return Err(format!("unexpected token byte 0x{other:02x}")),
            };
            if map.insert(key.clone(), val).is_some() {
                return Err(format!("duplicate JSON key {key:?}"));
            }
            skip_ws(&mut pos);
            if pos < bytes.len() && bytes[pos] == b',' {
                pos += 1;
                continue;
            }
            if pos < bytes.len() && bytes[pos] == b'}' {
                pos += 1;
                break;
            }
            return Err(format!("expected ',' or '}}' at byte {pos}"));
        }
    }
    skip_ws(&mut pos);
    if pos != bytes.len() {
        return Err(format!(
            "trailing characters after JSON object: {:?}",
            &input[pos..]
        ));
    }
    Ok(map)
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 12,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn cli_exit_code_json_and_noclobber_contract_properties(
        width in 8usize..=64usize,
        height in 8usize..=64usize,
        quality in 1usize..=8usize,
        seed in any::<i64>(),
        threads in 1usize..=8usize,
        bad_threads in prop_oneof![
            Just(0usize),
            65usize..=200usize
        ],
    ) {
        let dir = TempDir::new("proptest-cli");
        let ord = fixture("translation-only.flame");
        let out = dir.path().join("prop-out.png");
        let w_s = width.to_string();
        let h_s = height.to_string();
        let q_s = quality.to_string();
        let s_s = seed.to_string();
        let t_s = threads.to_string();
        let base_dry_args = [
            "render",
            ord.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "--width",
            &w_s,
            "--height",
            &h_s,
            "--quality",
            &q_s,
            "--seed",
            &s_s,
            "--threads",
            &t_s,
            "--dry-run",
            "--json",
        ];

        // 1. Valid dry-run render exits 0 with a single strict JSON object matching every requested value.
        let dry = run_cli(&base_dry_args);
        proptest::prop_assert_eq!(dry.status.code(), Some(0));
        let txt = String::from_utf8(dry.stdout).unwrap();
        let obj = parse_json_object(&txt).expect("valid single JSON object");
        proptest::prop_assert_eq!(obj.get("ok"), Some(&JsonVal::Bool(true)));
        proptest::prop_assert_eq!(obj.get("width"), Some(&JsonVal::Int(width as i64)));
        proptest::prop_assert_eq!(obj.get("height"), Some(&JsonVal::Int(height as i64)));
        proptest::prop_assert_eq!(obj.get("quality"), Some(&JsonVal::Int(quality as i64)));
        proptest::prop_assert_eq!(obj.get("seed"), Some(&JsonVal::Int(seed)));
        proptest::prop_assert_eq!(obj.get("threads"), Some(&JsonVal::Int(threads as i64)));
        proptest::prop_assert_eq!(obj.get("dry_run"), Some(&JsonVal::Bool(true)));
        proptest::prop_assert_eq!(obj.get("bytes"), Some(&JsonVal::Int(0)));
        proptest::prop_assert!(!out.exists(), "dry-run must not create output file");

        // 2. Reusing the exact successful argv after creating the destination fails closed with exit 1,
        //    reports an overwrite-refusal error in valid JSON, and preserves exact sentinel bytes.
        fs::write(&out, b"sentinel-bytes").unwrap();
        let clash = run_cli(&base_dry_args);
        proptest::prop_assert_eq!(clash.status.code(), Some(1));
        let clash_txt = String::from_utf8(clash.stdout).unwrap();
        let clash_obj = parse_json_object(&clash_txt).expect("valid single JSON error object");
        proptest::prop_assert_eq!(clash_obj.get("ok"), Some(&JsonVal::Bool(false)));
        match clash_obj.get("error") {
            Some(JsonVal::Str(msg)) => proptest::prop_assert!(
                msg.contains("refusing to overwrite"),
                "expected overwrite refusal, got: {msg}"
            ),
            other => proptest::prop_assert!(false, "expected string error field, got: {other:?}"),
        }
        proptest::prop_assert_eq!(fs::read(&out).unwrap(), b"sentinel-bytes");

        // 3. Adding --overwrite (without --dry-run) replaces the sentinel with a valid PNG and reports bytes > 0.
        let ow = run_cli(&[
            "render",
            ord.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "--width",
            &w_s,
            "--height",
            &h_s,
            "--quality",
            &q_s,
            "--seed",
            &s_s,
            "--threads",
            &t_s,
            "--overwrite",
            "--json",
        ]);
        proptest::prop_assert_eq!(ow.status.code(), Some(0));
        let ow_txt = String::from_utf8(ow.stdout).unwrap();
        let ow_obj = parse_json_object(&ow_txt).expect("valid single JSON overwrite object");
        proptest::prop_assert_eq!(ow_obj.get("ok"), Some(&JsonVal::Bool(true)));
        proptest::prop_assert_eq!(ow_obj.get("dry_run"), Some(&JsonVal::Bool(false)));
        let disk_len = fs::metadata(&out).unwrap().len() as i64;
        proptest::prop_assert!(disk_len > 8);
        proptest::prop_assert_eq!(ow_obj.get("bytes"), Some(&JsonVal::Int(disk_len)));
        proptest::prop_assert_ne!(fs::read(&out).unwrap(), b"sentinel-bytes");

        // 4. Invalid --threads exits 2 (usage error) with empty stdout.
        let usage = run_cli(&[
            "render",
            ord.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "--threads",
            &bad_threads.to_string(),
        ]);
        proptest::prop_assert_eq!(usage.status.code(), Some(2));
        proptest::prop_assert!(usage.stdout.is_empty());
    }
}
