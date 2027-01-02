// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded, no-clobber PNG export of a completed desktop CPU preview.
//!
//! The desktop shares this module on Linux and Windows. It writes exactly the
//! preview frame the editor accepted, never a re-rendered, upscaled, or
//! full-production image. A staged temporary file plus a no-clobber persist
//! keeps a failed or repeated export from touching an existing path.

use crate::preview::{self, Frame, PreviewStage, Snapshot};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

/// Preview-scale bound. Ordinary frames are at most 320 px on their longest
/// edge and the solid slice is 160 x 120, so these limits reject malformed or
/// accidentally full-resolution frames before any file is created.
pub(crate) const MAX_EXPORT_EDGE: usize = 1024;
pub(crate) const MAX_EXPORT_PIXELS: usize = MAX_EXPORT_EDGE * MAX_EXPORT_EDGE;
/// Encoded PNGs for a bounded RGB preview are far smaller than this; the cap
/// keeps a pathological encoder input from producing an unbounded write.
pub(crate) const MAX_EXPORT_BYTES: u64 = 8 * 1024 * 1024;

/// Bounded hi-res still export limits (matches `rwildfire_cpu::RenderRequest` 4096 px max edge).
pub(crate) const MAX_HIRES_EDGE: usize = 4096;
pub(crate) const MAX_HIRES_PIXELS: usize = MAX_HIRES_EDGE * MAX_HIRES_EDGE;
/// Conservative encoded PNG bound covering a worst-case incompressible 4096 x 4096 RGBA8 frame
/// (64 MiB raw pixels + scanline filter bytes + uncompressed deflate overhead + PNG headers).
pub(crate) const MAX_HIRES_BYTES: u64 = 80 * 1024 * 1024;

/// A preview frame accepted for one editor revision. The editor invalidates
/// the revision whenever the document, drag, request, or cancellation changes,
/// so an export dialog opened against an older frame cannot write stale pixels.
pub(crate) struct ReadyPreview {
    revision: u64,
    frame: Frame,
}

impl ReadyPreview {
    pub(crate) fn new(revision: u64, frame: Frame) -> Self {
        Self { revision, frame }
    }

    /// Returns the frame only while it still belongs to the editor's current
    /// preview revision and is a completed `Final` preview (never a `Draft`).
    pub(crate) fn frame_if_current(&self, revision: u64) -> Option<&Frame> {
        (self.revision == revision && self.frame.stage == PreviewStage::Final)
            .then_some(&self.frame)
    }
}

/// Writes an RGB8 PNG of the ready preview to a new destination.
///
/// The destination is never overwritten, including when it is the opened flame
/// document or a symlink. The image is written to a temporary file in the
/// destination directory and persisted only after it is complete and synced.
pub(crate) fn write_preview_png(destination: &Path, frame: &Frame) -> io::Result<()> {
    if frame.stage != PreviewStage::Final {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "cannot export an incomplete Draft preview frame",
        ));
    }
    let staged = stage_bounded_png(
        destination,
        frame,
        MAX_EXPORT_EDGE,
        MAX_EXPORT_PIXELS,
        MAX_EXPORT_BYTES,
    )?;
    staged
        .persist_noclobber(destination)
        .map_err(|error| error.error)?;
    Ok(())
}

pub(crate) struct HiresRequest {
    pub(crate) destination: PathBuf,
    pub(crate) snapshot: Snapshot,
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) quality: usize,
}

pub(crate) struct HiresOutcome {
    pub(crate) destination: PathBuf,
    pub(crate) size: [usize; 2],
    pub(crate) quality: usize,
    pub(crate) threads: usize,
}

fn render_and_stage_hires_png(
    request: &HiresRequest,
    cancelled: &AtomicBool,
) -> Result<(tempfile::NamedTempFile, [usize; 2]), String> {
    if cancelled.load(Relaxed) {
        return Err("render cancelled".into());
    }
    if request.width == 0
        || request.height == 0
        || request.width > MAX_HIRES_EDGE
        || request.height > MAX_HIRES_EDGE
    {
        return Err(format!(
            "hi-res export dimensions {} x {} must be within 1..={MAX_HIRES_EDGE}",
            request.width, request.height
        ));
    }
    if request.quality == 0 {
        return Err("hi-res export quality must be positive".into());
    }
    // Fail fast before spending CPU time if the destination or symlink already exists;
    // `persist_noclobber` still enforces atomicity at write time.
    match std::fs::symlink_metadata(&request.destination) {
        Ok(_) => {
            return Err(format!(
                "Not overwritten: {} already exists",
                request.destination.display()
            ));
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(format!(
                "Could not inspect {}: {err}",
                request.destination.display()
            ));
        }
    }
    let frame = preview::render_hires(
        &request.snapshot,
        request.width,
        request.height,
        request.quality,
        cancelled,
    )?;
    if cancelled.load(Relaxed) {
        return Err("render cancelled".into());
    }
    let size = frame.size;
    let staged = stage_bounded_png(
        &request.destination,
        &frame,
        MAX_HIRES_EDGE,
        MAX_HIRES_PIXELS,
        MAX_HIRES_BYTES,
    )
    .map_err(|err| format!("Could not export {}: {err}", request.destination.display()))?;
    Ok((staged, size))
}

fn commit_staged_hires_png(
    (staged, size): (tempfile::NamedTempFile, [usize; 2]),
    request: &HiresRequest,
) -> Result<HiresOutcome, String> {
    match staged.persist_noclobber(&request.destination) {
        Ok(_) => Ok(HiresOutcome {
            destination: request.destination.clone(),
            size,
            quality: request.quality,
            threads: request.snapshot.threads(),
        }),
        Err(err) if err.error.kind() == io::ErrorKind::AlreadyExists => Err(format!(
            "Not overwritten: {} already exists",
            request.destination.display()
        )),
        Err(err) => Err(format!(
            "Could not export {}: {}",
            request.destination.display(),
            err.error
        )),
    }
}

struct ExportJob {
    request: HiresRequest,
    cancelled: Arc<AtomicBool>,
}

#[derive(Default)]
struct ExportMailbox {
    pending: Option<ExportJob>,
    ready: Option<Result<HiresOutcome, String>>,
    active: Option<Arc<AtomicBool>>,
    closed: bool,
}

impl ExportMailbox {
    fn cancel(&mut self) -> Option<Result<HiresOutcome, String>> {
        if let Some(flag) = self.active.take() {
            flag.store(true, Relaxed);
        }
        self.pending = None;
        self.ready.take()
    }
}

/// Single-slot background worker for cancellable multi-threaded hi-res PNG exports.
///
/// The final `persist_noclobber` runs under the same mailbox lock as `cancel()`,
/// so a cancelled job can never commit a file to disk, and a job that already
/// committed before `cancel()` is returned to the caller instead of discarded.
pub(crate) struct ExportWorker {
    shared: Arc<(Mutex<ExportMailbox>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl ExportWorker {
    pub(crate) fn spawn(wake: impl Fn() + Send + 'static) -> io::Result<Self> {
        let shared = Arc::new((Mutex::new(ExportMailbox::default()), Condvar::new()));
        let worker = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("flame-hires-export".into())
            .spawn(move || {
                let (lock, available) = &*worker;
                loop {
                    let job = {
                        let state = lock.lock().unwrap();
                        let mut state = available
                            .wait_while(state, |state| !state.closed && state.pending.is_none())
                            .unwrap();
                        if state.closed {
                            break;
                        }
                        state.pending.take().unwrap()
                    };
                    let staged = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        render_and_stage_hires_png(&job.request, &job.cancelled)
                    }))
                    .unwrap_or_else(|_| Err("hi-res export panicked".into()));
                    let mut state = lock.lock().unwrap();
                    if job.cancelled.load(Relaxed) {
                        drop(staged);
                        continue;
                    }
                    let outcome = match staged {
                        Ok(pair) => commit_staged_hires_png(pair, &job.request),
                        Err(err) => Err(err),
                    };
                    state.ready = Some(outcome);
                    state.active = None;
                    drop(state);
                    wake();
                }
            })?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    pub(crate) fn submit(&self, request: HiresRequest) {
        let (lock, available) = &*self.shared;
        let mut state = lock.lock().unwrap();
        let _ = state.cancel();
        let cancelled = Arc::new(AtomicBool::new(false));
        state.active = Some(Arc::clone(&cancelled));
        state.pending = Some(ExportJob { request, cancelled });
        available.notify_one();
    }

    /// Cancels any pending/in-flight export. Returns `Some(outcome)` if the
    /// export had already committed to disk before cancellation took effect.
    pub(crate) fn cancel(&self) -> Option<Result<HiresOutcome, String>> {
        self.shared.0.lock().unwrap().cancel()
    }

    pub(crate) fn take(&self) -> Option<Result<HiresOutcome, String>> {
        self.shared.0.lock().unwrap().ready.take()
    }
}

impl Drop for ExportWorker {
    fn drop(&mut self) {
        let (lock, available) = &*self.shared;
        let mut state = lock.lock().unwrap();
        let _ = state.cancel();
        state.closed = true;
        available.notify_one();
        drop(state);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A verified output directory pinned at enqueue time so subsequent symlink/junction
/// swaps on ancestor path components cannot redirect staged files or final publication.
pub(crate) struct PinnedOutputDir {
    display_dir: PathBuf,
    canonical_dir: PathBuf,
    #[cfg(target_os = "linux")]
    dir_file: std::sync::Arc<std::fs::File>,
}

impl Clone for PinnedOutputDir {
    fn clone(&self) -> Self {
        Self {
            display_dir: self.display_dir.clone(),
            canonical_dir: self.canonical_dir.clone(),
            #[cfg(target_os = "linux")]
            dir_file: std::sync::Arc::clone(&self.dir_file),
        }
    }
}

impl PinnedOutputDir {
    pub(crate) fn open(dir: &Path) -> Result<Self, String> {
        let meta = std::fs::metadata(dir).map_err(|err| {
            format!(
                "Output directory {} is not accessible: {err}",
                dir.display()
            )
        })?;
        if !meta.is_dir() {
            return Err(format!("Output path {} is not a directory.", dir.display()));
        }
        let canonical_dir = std::fs::canonicalize(dir).map_err(|err| {
            format!(
                "Could not resolve output directory {}: {err}",
                dir.display()
            )
        })?;
        #[cfg(target_os = "linux")]
        let dir_file = {
            use std::os::unix::fs::OpenOptionsExt;
            const O_DIRECTORY: i32 = 0x0001_0000;
            const O_CLOEXEC: i32 = 0x0008_0000;
            let file = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(O_DIRECTORY | O_CLOEXEC)
                .open(&canonical_dir)
                .map_err(|err| {
                    format!("Could not pin output directory {}: {err}", dir.display())
                })?;
            std::sync::Arc::new(file)
        };
        Ok(Self {
            display_dir: dir.to_path_buf(),
            canonical_dir,
            #[cfg(target_os = "linux")]
            dir_file,
        })
    }

    pub(crate) fn canonical_path(&self) -> &Path {
        &self.canonical_dir
    }

    pub(crate) fn display_destination(&self, file_name: &str) -> PathBuf {
        self.display_dir.join(file_name)
    }

    fn effective_dir(&self) -> Result<PathBuf, String> {
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::io::AsRawFd;
            Ok(PathBuf::from(format!(
                "/proc/self/fd/{}",
                self.dir_file.as_raw_fd()
            )))
        }
        #[cfg(not(target_os = "linux"))]
        {
            let current = std::fs::canonicalize(&self.canonical_dir).map_err(|err| {
                format!(
                    "Output directory {} is no longer accessible: {err}",
                    self.display_dir.display()
                )
            })?;
            if current != self.canonical_dir {
                return Err(format!(
                    "Output directory {} changed after enqueue; refusing to write",
                    self.display_dir.display()
                ));
            }
            Ok(self.canonical_dir.clone())
        }
    }

    pub(crate) fn check_entry_absent(&self, file_name: &str) -> Result<bool, String> {
        let dir = self.effective_dir()?;
        let target = dir.join(file_name);
        match std::fs::symlink_metadata(&target) {
            Ok(_) => Ok(false),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(true),
            Err(err) => Err(format!(
                "Could not inspect {}: {err}",
                self.display_destination(file_name).display()
            )),
        }
    }

    pub(crate) fn stage_hires_png(
        &self,
        file_name: &str,
        size: [usize; 2],
        pixels: &[u8],
        rgba: bool,
    ) -> Result<tempfile::NamedTempFile, String> {
        let dir = self.effective_dir()?;
        let target = dir.join(file_name);
        stage_bounded_png_raw(
            &target,
            size,
            pixels,
            rgba,
            MAX_HIRES_EDGE,
            MAX_HIRES_PIXELS,
            MAX_HIRES_BYTES,
        )
        .map_err(|err| {
            format!(
                "Could not export {}: {err}",
                self.display_destination(file_name).display()
            )
        })
    }

    pub(crate) fn persist_noclobber(
        &self,
        staged: tempfile::NamedTempFile,
        file_name: &str,
    ) -> Result<(), String> {
        let dir = self.effective_dir()?;
        let target = dir.join(file_name);
        let display = self.display_destination(file_name);
        match staged.persist_noclobber(&target) {
            Ok(_) => Ok(()),
            Err(err) if err.error.kind() == io::ErrorKind::AlreadyExists => Err(format!(
                "Not overwritten: {} already exists",
                display.display()
            )),
            Err(err) => Err(format!(
                "Could not export {}: {}",
                display.display(),
                err.error
            )),
        }
    }
}

fn stage_bounded_png(
    destination: &Path,
    frame: &Frame,
    max_edge: usize,
    max_pixels: usize,
    max_bytes: u64,
) -> io::Result<tempfile::NamedTempFile> {
    stage_bounded_png_raw(
        destination,
        frame.size,
        &frame.rgb,
        false,
        max_edge,
        max_pixels,
        max_bytes,
    )
}

fn stage_bounded_png_raw(
    destination: &Path,
    size: [usize; 2],
    pixels: &[u8],
    rgba: bool,
    max_edge: usize,
    max_pixels: usize,
    max_bytes: u64,
) -> io::Result<tempfile::NamedTempFile> {
    validate_raw(size, pixels, if rgba { 4 } else { 3 }, max_edge, max_pixels)?;

    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut limited = LimitedWriter::new(staged.as_file_mut(), max_bytes);
        let width = u32::try_from(size[0]).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, "preview width is too large")
        })?;
        let height = u32::try_from(size[1]).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, "preview height is too large")
        })?;
        let mut encoder = png::Encoder::new(&mut limited, width, height);
        encoder.set_color(if rgba {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        });
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(encode_error)?;
        writer.write_image_data(pixels).map_err(encode_error)?;
        writer.finish().map_err(encode_error)?;
    }
    staged.as_file().sync_all()?;
    Ok(staged)
}

fn validate_raw(
    size: [usize; 2],
    pixels: &[u8],
    channels: usize,
    max_edge: usize,
    max_pixels: usize,
) -> io::Result<()> {
    let [width, height] = size;
    if width == 0 || height == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "preview frame has a zero dimension",
        ));
    }
    if width > max_edge || height > max_edge {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("preview frame {width} x {height} exceeds the {max_edge} px export bound"),
        ));
    }
    let pixel_count = width.checked_mul(height).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "preview dimensions overflow")
    })?;
    if pixel_count > max_pixels {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "preview frame exceeds the export pixel bound",
        ));
    }
    let expected = pixel_count.checked_mul(channels).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "preview RGB length overflows")
    })?;
    if pixels.len() != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "preview frame has {} bytes, expected {expected} for {} x {} ({channels} ch)",
                pixels.len(),
                width,
                height
            ),
        ));
    }
    Ok(())
}

fn encode_error(error: png::EncodingError) -> io::Error {
    io::Error::other(error.to_string())
}

/// Counts compressed output so the export has a hard size bound even if the
/// encoder is given an unexpected frame.
struct LimitedWriter<W> {
    inner: W,
    written: u64,
    limit: u64,
}

impl<W> LimitedWriter<W> {
    fn new(inner: W, limit: u64) -> Self {
        Self {
            inner,
            written: 0,
            limit,
        }
    }
}

impl<W: Write> Write for LimitedWriter<W> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let next = self.written.saturating_add(buffer.len() as u64);
        if next > self.limit {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("encoded preview PNG exceeds {} bytes", self.limit),
            ));
        }
        let written = self.inner.write(buffer)?;
        self.written += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::ErrorKind;

    fn sample_frame([width, height]: [usize; 2]) -> Frame {
        let mut rgb = Vec::with_capacity(width * height * 3);
        for y in 0..height {
            for x in 0..width {
                rgb.push((x * 17 + y * 3) as u8);
                rgb.push((x * 5 + y * 11) as u8);
                rgb.push((x * 7 + y * 13) as u8);
            }
        }
        Frame {
            size: [width, height],
            rgb,
            stage: PreviewStage::Final,
        }
    }

    fn decode(path: &Path) -> (u32, u32, Vec<u8>) {
        let bytes = fs::read(path).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        assert_eq!(reader.info().color_type, png::ColorType::Rgb);
        assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
        let (width, height) = (reader.info().width, reader.info().height);
        let mut pixels = vec![0; reader.output_buffer_size()];
        let frame = reader.next_frame(&mut pixels).unwrap();
        pixels.truncate(frame.buffer_size());
        (width, height, pixels)
    }

    #[test]
    fn ready_preview_only_exports_the_matching_revision() {
        let ready = ReadyPreview::new(7, sample_frame([2, 2]));
        assert!(ready.frame_if_current(6).is_none());
        assert!(ready.frame_if_current(8).is_none());
        assert_eq!(ready.frame_if_current(7).unwrap().size, [2, 2]);
    }

    #[test]
    fn export_writes_the_ready_preview_and_never_clobbers() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("preview.png");
        let source = dir.path().join("source.flame");
        let existing = dir.path().join("existing.png");
        fs::write(&source, b"<flame/>").unwrap();
        fs::write(&existing, b"unrelated").unwrap();

        let ready = ReadyPreview::new(11, sample_frame([5, 3]));
        let frame = ready.frame_if_current(11).unwrap();
        write_preview_png(&destination, frame).unwrap();
        let first = fs::read(&destination).unwrap();
        assert_eq!(decode(&destination), (5, 3, frame.rgb.clone()));

        for path in [&destination, &source, &existing] {
            assert_eq!(
                write_preview_png(path, frame).unwrap_err().kind(),
                ErrorKind::AlreadyExists
            );
        }
        assert_eq!(fs::read(&destination).unwrap(), first);
        assert_eq!(fs::read(&source).unwrap(), b"<flame/>");
        assert_eq!(fs::read(&existing).unwrap(), b"unrelated");

        #[cfg(unix)]
        {
            let alias = dir.path().join("alias.png");
            std::os::unix::fs::symlink(&existing, &alias).unwrap();
            assert_eq!(
                write_preview_png(&alias, frame).unwrap_err().kind(),
                ErrorKind::AlreadyExists
            );
            assert!(alias.is_symlink());
            assert_eq!(fs::read(&existing).unwrap(), b"unrelated");
        }
    }

    #[test]
    fn export_rejects_invalid_or_oversized_frames_before_writing() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("preview.png");
        for (size, rgb) in [
            ([0, 3], Vec::new()),
            ([3, 0], Vec::new()),
            ([2, 2], vec![0; 11]),
            ([MAX_EXPORT_EDGE + 1, 1], vec![0; (MAX_EXPORT_EDGE + 1) * 3]),
        ] {
            let error = write_preview_png(
                &destination,
                &Frame {
                    size,
                    rgb,
                    stage: PreviewStage::Final,
                },
            )
            .unwrap_err();
            assert_eq!(error.kind(), ErrorKind::InvalidInput, "{size:?}");
            assert!(!destination.exists());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn rendered_cpu_preview_exports_at_preview_size() {
        let xml = include_str!("../../../fixtures/translation-only.flame");
        let document = rwildfire_flame_document::FlameDocument::open(xml).unwrap();
        let frame = crate::preview::render(
            crate::preview::Snapshot::new(&document, Path::new("demo.flame")),
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("preview.png");
        write_preview_png(&destination, &frame).unwrap();
        let (width, height, pixels) = decode(&destination);
        assert_eq!((width, height), (320, 240));
        assert_eq!(pixels, frame.rgb);
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    #[test]
    fn hires_export_renders_multithreaded_no_clobber_and_cancels_cleanly() {
        let xml = include_str!("../../../fixtures/translation-only.flame");
        let document = rwildfire_flame_document::FlameDocument::open(xml).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("hires.png");
        let req = HiresRequest {
            destination: dest.clone(),
            snapshot: Snapshot::new(&document, Path::new("demo.flame")).with_threads(4),
            width: 240,
            height: 180,
            quality: 20,
        };
        let export_sync = |request: &HiresRequest, cancelled: &AtomicBool| {
            let staged = render_and_stage_hires_png(request, cancelled)?;
            if cancelled.load(Relaxed) {
                return Err("render cancelled".into());
            }
            commit_staged_hires_png(staged, request)
        };
        let out = export_sync(&req, &AtomicBool::new(false)).unwrap();
        assert_eq!(out.size, [240, 180]);
        assert_eq!(out.threads, 4);
        let (w, h, pixels) = decode(&dest);
        assert_eq!((w, h), (240, 180));
        assert!(pixels.iter().any(|&v| v > 24));

        // Second export to same path must refuse to clobber and leave original bytes intact.
        let first_bytes = fs::read(&dest).unwrap();
        let err = export_sync(&req, &AtomicBool::new(false)).err().unwrap();
        assert!(err.contains("already exists"), "{err}");
        assert_eq!(fs::read(&dest).unwrap(), first_bytes);

        // Pre-cancelled export creates no output file.
        let cancelled_dest = dir.path().join("cancelled.png");
        let cancelled_req = HiresRequest {
            destination: cancelled_dest.clone(),
            snapshot: Snapshot::new(&document, Path::new("demo.flame")).with_threads(4),
            width: 240,
            height: 180,
            quality: 20,
        };
        assert_eq!(
            export_sync(&cancelled_req, &AtomicBool::new(true))
                .err()
                .as_deref(),
            Some("render cancelled")
        );
        assert!(!cancelled_dest.exists());

        // Background ExportWorker completes off-thread and notifies caller.
        let (wake_tx, wake_rx) = std::sync::mpsc::channel();
        let worker = ExportWorker::spawn(move || {
            let _ = wake_tx.send(());
        })
        .unwrap();
        let async_dest = dir.path().join("async-hires.png");
        worker.submit(HiresRequest {
            destination: async_dest.clone(),
            snapshot: Snapshot::new(&document, Path::new("demo.flame")).with_threads(4),
            width: 160,
            height: 120,
            quality: 15,
        });
        wake_rx
            .recv_timeout(std::time::Duration::from_secs(15))
            .unwrap();
        let async_out = worker.take().unwrap().unwrap();
        assert_eq!(async_out.size, [160, 120]);
        assert!(async_dest.is_file());

        // Atomic cancel-vs-commit guarantee: cancelling an in-flight heavy job either
        // prevents any file from being committed (None) or returns the already-committed outcome (Some(Ok)).
        let inflight_dest = dir.path().join("inflight-cancel.png");
        worker.submit(HiresRequest {
            destination: inflight_dest.clone(),
            snapshot: Snapshot::new(&document, Path::new("demo.flame")).with_threads(4),
            width: 800,
            height: 600,
            quality: 40,
        });
        let early_outcome = worker.cancel();
        drop(worker);
        match early_outcome {
            None => assert!(
                !inflight_dest.exists(),
                "cancelled hi-res export must not leave a committed file"
            ),
            Some(Ok(out)) => assert!(
                out.destination.is_file(),
                "committed outcome must exist on disk"
            ),
            Some(Err(_)) => assert!(!inflight_dest.exists()),
        }
    }

    #[test]
    fn encoded_output_is_size_bounded() {
        let mut limited = LimitedWriter::new(Vec::new(), 4);
        limited.write_all(&[1, 2, 3, 4]).unwrap();
        assert_eq!(limited.written, 4);
        assert_eq!(
            limited.write(&[5]).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
        assert_eq!(limited.written, 4);
    }

    #[test]
    fn limited_writer_forwards_flush_and_errors() {
        struct FlushProbe {
            flushes: usize,
            fail_flush: bool,
        }
        impl Write for FlushProbe {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                Ok(buf.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                self.flushes += 1;
                if self.fail_flush {
                    Err(io::Error::new(ErrorKind::BrokenPipe, "flush failed"))
                } else {
                    Ok(())
                }
            }
        }

        let mut ok_writer = LimitedWriter::new(
            FlushProbe {
                flushes: 0,
                fail_flush: false,
            },
            16,
        );
        ok_writer.flush().unwrap();
        assert_eq!(ok_writer.inner.flushes, 1);

        let mut err_writer = LimitedWriter::new(
            FlushProbe {
                flushes: 0,
                fail_flush: true,
            },
            16,
        );
        assert_eq!(
            err_writer.flush().unwrap_err().kind(),
            ErrorKind::BrokenPipe
        );
        assert_eq!(err_writer.inner.flushes, 1);
    }

    #[test]
    fn export_accepts_maximum_edge_and_pixel_bounds_above_small_byte_cap() {
        let dir = tempfile::tempdir().unwrap();
        for (name, size) in [
            ("max-width.png", [MAX_EXPORT_EDGE, 1]),
            ("max-height.png", [1, MAX_EXPORT_EDGE]),
        ] {
            let dest = dir.path().join(name);
            let frame = sample_frame(size);
            write_preview_png(&dest, &frame).unwrap();
            assert_eq!(decode(&dest), (size[0] as u32, size[1] as u32, frame.rgb));
        }

        // Exact maximum pixel bound (1024 x 1024) with an incompressible half
        // so the valid PNG exceeds 8 + 1024 * 1024 bytes (~1 MiB) while staying
        // fast to encode and well below MAX_EXPORT_BYTES (8 MiB).
        let mut rgb = vec![0u8; MAX_EXPORT_PIXELS * 3];
        let mut state: u32 = 0x1234_5678;
        for byte in &mut rgb[..(MAX_EXPORT_EDGE * 512 * 3)] {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *byte = state as u8;
        }
        let max_frame = Frame {
            size: [MAX_EXPORT_EDGE, MAX_EXPORT_EDGE],
            rgb,
            stage: PreviewStage::Final,
        };
        let dest = dir.path().join("max-square.png");
        write_preview_png(&dest, &max_frame).unwrap();
        assert!(
            fs::metadata(&dest).unwrap().len() > 8 + 1024 * 1024,
            "encoded PNG should exceed 1 MiB + 8 so MAX_EXPORT_BYTES regressions fail"
        );
        let (dw, dh, decoded) = decode(&dest);
        assert_eq!(
            (dw as usize, dh as usize),
            (MAX_EXPORT_EDGE, MAX_EXPORT_EDGE)
        );
        assert_eq!(decoded, max_frame.rgb);
    }

    mod proptest_specs {
        use super::*;
        use proptest::prelude::*;

        fn config() -> ProptestConfig {
            ProptestConfig {
                cases: 48,
                failure_persistence: None,
                ..ProptestConfig::default()
            }
        }

        proptest! {
            #![proptest_config(config())]

            #[test]
            fn ready_preview_only_yields_frame_for_matching_revision(
                stored in any::<u64>(),
                delta in 1u64..=1024u64,
            ) {
                let ready = ReadyPreview::new(stored, sample_frame([2, 2]));
                prop_assert!(ready.frame_if_current(stored).is_some());
                prop_assert!(ready.frame_if_current(stored.wrapping_add(delta)).is_none());
                prop_assert!(ready.frame_if_current(stored.wrapping_sub(delta)).is_none());
            }

            #[test]
            fn valid_preview_frames_roundtrip_through_png_without_clobber(
                width in 1usize..=24usize,
                height in 1usize..=24usize,
                seed in any::<u8>(),
            ) {
                let rgb: Vec<u8> = (0..(width * height * 3))
                    .map(|i| seed.wrapping_add((i * 31) as u8))
                    .collect();
                let frame = Frame {
                    size: [width, height],
                    rgb: rgb.clone(),
                    stage: PreviewStage::Final,
                };
                let dir = tempfile::tempdir().unwrap();
                let dest = dir.path().join("out.png");
                write_preview_png(&dest, &frame).unwrap();
                let first_bytes = fs::read(&dest).unwrap();
                let (dw, dh, decoded) = decode(&dest);
                prop_assert_eq!((dw as usize, dh as usize), (width, height));
                prop_assert_eq!(decoded, rgb);
                prop_assert_eq!(
                    write_preview_png(&dest, &frame).unwrap_err().kind(),
                    ErrorKind::AlreadyExists
                );
                prop_assert_eq!(fs::read(&dest).unwrap(), first_bytes);
            }

            #[test]
            fn invalid_or_oversized_frames_fail_before_creating_output(
                good in 1usize..=16usize,
                oversized in prop_oneof![Just(1025usize), 1025usize..=1088usize],
                delta in 1usize..=16usize,
            ) {
                prop_assert_eq!(MAX_EXPORT_EDGE, 1024);
                let dir = tempfile::tempdir().unwrap();
                let dest = dir.path().join("bad.png");
                for frame in [
                    Frame { size: [0, good], rgb: Vec::new(), stage: PreviewStage::Final },
                    Frame { size: [good, 0], rgb: Vec::new(), stage: PreviewStage::Final },
                    // Oversized width and height carry exact expected RGB lengths so
                    // the edge bound itself must reject them (not the length check).
                    Frame { size: [oversized, 1], rgb: vec![0; oversized * 3], stage: PreviewStage::Final },
                    Frame { size: [1, oversized], rgb: vec![0; oversized * 3], stage: PreviewStage::Final },
                    Frame { size: [good, good], rgb: vec![0; good * good * 3 - 1], stage: PreviewStage::Final },
                    Frame { size: [good, good], rgb: vec![0; good * good * 3 + delta], stage: PreviewStage::Final },
                ] {
                    prop_assert_eq!(
                        write_preview_png(&dest, &frame).unwrap_err().kind(),
                        ErrorKind::InvalidInput
                    );
                    prop_assert!(!dest.exists());
                }
            }

            #[test]
            fn limited_writer_never_exceeds_byte_limit(
                limit in 0u64..=64u64,
                chunks in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..=24), 1..=12),
            ) {
                let mut writer = LimitedWriter::new(Vec::new(), limit);
                let mut expected_bytes = Vec::new();
                for chunk in chunks {
                    let next = expected_bytes.len() as u64 + chunk.len() as u64;
                    let result = writer.write(&chunk);
                    if next > limit {
                        prop_assert_eq!(result.unwrap_err().kind(), ErrorKind::InvalidData);
                        prop_assert_eq!(writer.written, expected_bytes.len() as u64);
                    } else {
                        prop_assert_eq!(result.unwrap(), chunk.len());
                        expected_bytes.extend_from_slice(&chunk);
                        prop_assert_eq!(writer.written, expected_bytes.len() as u64);
                    }
                    prop_assert!(writer.written <= limit);
                }
                prop_assert_eq!(writer.inner, expected_bytes);
            }
        }
    }
}
