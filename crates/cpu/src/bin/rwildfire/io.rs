// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded flame reading and atomic staged no-clobber PNG writing (pure `std` + `png`).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Maximum accepted `.flame` XML input size (16 MiB).
pub(crate) const MAX_FLAME_BYTES: u64 = 16 * 1024 * 1024;
/// Maximum encoded PNG output size (64 MiB).
pub(crate) const MAX_PNG_BYTES: u64 = 64 * 1024 * 1024;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn read_bounded(reader: impl Read, label: &str) -> Result<String, String> {
    let mut buf = Vec::new();
    reader
        .take(MAX_FLAME_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|err| format!("could not read {label}: {err}"))?;
    if (buf.len() as u64) > MAX_FLAME_BYTES {
        return Err(format!(
            "{label} exceeds maximum flame size ({MAX_FLAME_BYTES} bytes)"
        ));
    }
    String::from_utf8(buf).map_err(|_| format!("{label} is not valid UTF-8 XML"))
}

pub(crate) fn read_flame_source(path: &Path) -> Result<String, String> {
    if path == Path::new("-") {
        return read_bounded(io::stdin(), "stdin input");
    }
    let meta = fs::metadata(path)
        .map_err(|err| format!("could not inspect '{}': {err}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("'{}' is not a regular file", path.display()));
    }
    if meta.len() > MAX_FLAME_BYTES {
        return Err(format!(
            "'{}' exceeds maximum flame size ({MAX_FLAME_BYTES} bytes)",
            path.display()
        ));
    }
    let file =
        File::open(path).map_err(|err| format!("could not open '{}': {err}", path.display()))?;
    read_bounded(file, &format!("'{}'", path.display()))
}

/// Validates that an existing ancestor of `dir` is a directory so `--dry-run`
/// never approves a path nested underneath a regular file or special file.
pub(crate) fn validate_creatable_dir(dir: &Path) -> Result<(), String> {
    if dir.as_os_str().is_empty() {
        return Err("--out-dir must not be empty".into());
    }
    let mut cur = Some(dir);
    while let Some(candidate) = cur {
        if candidate.as_os_str().is_empty() {
            return Ok(());
        }
        match fs::metadata(candidate) {
            Ok(meta) => {
                if meta.is_dir() {
                    return Ok(());
                }
                return Err(format!(
                    "output directory '{}' cannot be created because '{}' is not a directory",
                    dir.display(),
                    candidate.display()
                ));
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                cur = candidate.parent();
            }
            Err(err) => {
                return Err(format!(
                    "could not inspect output directory ancestor '{}': {err}",
                    candidate.display()
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn preflight_output_path(destination: &Path, overwrite: bool) -> Result<(), String> {
    if destination.as_os_str().is_empty() {
        return Err("output path must not be empty".into());
    }
    let parent = parent_dir(destination);
    let parent_meta = fs::metadata(parent).map_err(|err| {
        format!(
            "output directory '{}' is not accessible: {err}",
            parent.display()
        )
    })?;
    if !parent_meta.is_dir() {
        return Err(format!(
            "output parent '{}' is not a directory",
            parent.display()
        ));
    }
    check_destination_metadata(destination, overwrite)
}

fn check_destination_metadata(destination: &Path, overwrite: bool) -> Result<(), String> {
    match fs::symlink_metadata(destination) {
        Ok(meta) => {
            if meta.is_dir() {
                return Err(format!(
                    "output path '{}' is a directory",
                    destination.display()
                ));
            }
            if meta.file_type().is_symlink() {
                return Err(format!(
                    "refusing to overwrite symlink '{}'",
                    destination.display()
                ));
            }
            if !meta.is_file() {
                return Err(format!(
                    "refusing to write to non-regular file '{}'",
                    destination.display()
                ));
            }
            if !overwrite {
                return Err(format!(
                    "refusing to overwrite existing path '{}' (pass --overwrite to replace)",
                    destination.display()
                ));
            }
            Ok(())
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!(
            "could not inspect output path '{}': {err}",
            destination.display()
        )),
    }
}

fn parent_dir(destination: &Path) -> &Path {
    destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

struct TempFileGuard {
    path: PathBuf,
    keep: bool,
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_file(&self.path);
        }
    }
}

struct LimitedWriter<W> {
    inner: W,
    written: u64,
    limit: u64,
}

impl<W: Write> Write for LimitedWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let next = self.written.saturating_add(buf.len() as u64);
        if next > self.limit {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("encoded PNG exceeds {} byte limit", self.limit),
            ));
        }
        let n = self.inner.write(buf)?;
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Publish an already-staged PNG file to `destination` (no-clobber unless `overwrite`).
pub(crate) fn publish_staged_file(
    staged_path: &Path,
    destination: &Path,
    overwrite: bool,
) -> Result<bool, String> {
    if overwrite {
        check_destination_metadata(destination, true)?;
        fs::rename(staged_path, destination).map_err(|err| {
            format!(
                "could not move staged PNG to '{}': {err}",
                destination.display()
            )
        })?;
        Ok(true)
    } else {
        match fs::hard_link(staged_path, destination) {
            Ok(()) => Ok(false),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => Err(format!(
                "refusing to overwrite existing path '{}' (pass --overwrite to replace)",
                destination.display()
            )),
            Err(err) if err.kind() == io::ErrorKind::Unsupported => {
                // Filesystems without hard-link support: atomic O_CREAT|O_EXCL with cleanup on failure.
                let encoded =
                    fs::read(staged_path).map_err(|e| format!("could not read staged PNG: {e}"))?;
                let mut direct = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(destination)
                    .map_err(|e| {
                        if e.kind() == io::ErrorKind::AlreadyExists {
                            format!(
                                "refusing to overwrite existing path '{}' (pass --overwrite to replace)",
                                destination.display()
                            )
                        } else {
                            format!("could not create '{}': {e}", destination.display())
                        }
                    })?;
                let mut dest_guard = TempFileGuard {
                    path: destination.to_path_buf(),
                    keep: false,
                };
                direct
                    .write_all(&encoded)
                    .and_then(|()| direct.sync_all())
                    .map_err(|e| format!("could not write '{}': {e}", destination.display()))?;
                dest_guard.keep = true;
                Ok(false)
            }
            Err(err) => Err(format!(
                "could not publish PNG to '{}': {err}",
                destination.display()
            )),
        }
    }
}

/// Writes an RGB8 or RGBA8 PNG atomically via a staged sibling temp file.
/// Without `overwrite`, refuses to clobber existing files or symlinks atomically.
pub(crate) fn write_png_atomic(
    destination: &Path,
    width: usize,
    height: usize,
    pixels: &[u8],
    with_alpha: bool,
    overwrite: bool,
) -> Result<u64, String> {
    let channels = if with_alpha { 4 } else { 3 };
    let expected = width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(channels))
        .ok_or_else(|| "image dimensions overflow".to_owned())?;
    if pixels.len() != expected {
        return Err(format!(
            "internal pixel buffer size mismatch: got {}, expected {expected}",
            pixels.len()
        ));
    }
    let w32 = u32::try_from(width).map_err(|_| "width exceeds PNG u32 limit".to_owned())?;
    let h32 = u32::try_from(height).map_err(|_| "height exceeds PNG u32 limit".to_owned())?;
    preflight_output_path(destination, overwrite)?;

    let parent = parent_dir(destination);
    let pid = std::process::id();
    let mut staged_file = None;
    let mut staged_path = PathBuf::new();
    for _ in 0..64 {
        let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".rwildfire-tmp-{pid}-{seq}.png"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => {
                staged_path = candidate;
                staged_file = Some(file);
                break;
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(format!(
                    "could not create staged output in '{}': {err}",
                    parent.display()
                ));
            }
        }
    }
    let mut file = staged_file.ok_or_else(|| {
        format!(
            "could not allocate unique temp file in '{}'",
            parent.display()
        )
    })?;
    let mut guard = TempFileGuard {
        path: staged_path.clone(),
        keep: false,
    };

    let bytes_written = {
        let mut limited = LimitedWriter {
            inner: &mut file,
            written: 0,
            limit: MAX_PNG_BYTES,
        };
        let mut encoder = png::Encoder::new(&mut limited, w32, h32);
        encoder.set_color(if with_alpha {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        });
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|err| format!("PNG encode header failed: {err}"))?;
        writer
            .write_image_data(pixels)
            .map_err(|err| format!("PNG encode data failed: {err}"))?;
        writer
            .finish()
            .map_err(|err| format!("PNG encode finish failed: {err}"))?;
        limited.written
    };
    file.sync_all().map_err(|err| {
        format!(
            "could not sync staged PNG '{}': {err}",
            staged_path.display()
        )
    })?;
    drop(file);

    guard.keep = publish_staged_file(&staged_path, destination, overwrite)?;
    Ok(bytes_written)
}
