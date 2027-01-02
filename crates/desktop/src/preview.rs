// SPDX-License-Identifier: GPL-3.0-or-later
#[cfg(target_os = "linux")]
use rwildfire_cpu::BackdropImage;
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
use rwildfire_cpu::SOLID_PREVIEW_SIZE;
use rwildfire_cpu::{default_render_threads, scene, RenderRequest, PREVIEW_SEED};
use rwildfire_flame_document::FlameDocument;
#[cfg(target_os = "linux")]
use std::io::BufReader;
#[cfg(any(target_os = "linux", test))]
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::{io, path::Path};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Ordinary,
    ExperimentalSolid,
}

impl Mode {
    pub(crate) fn for_document(document: &FlameDocument) -> Self {
        if document.is_solid() {
            Self::ExperimentalSolid
        } else {
            Self::Ordinary
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Ordinary => "Ordinary CPU",
            Self::ExperimentalSolid => "Experimental solid CPU",
        }
    }

    pub(crate) fn supported(self) -> bool {
        match self {
            Self::Ordinary => cfg!(any(target_os = "linux", target_os = "windows")),
            Self::ExperimentalSolid => cfg!(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            )),
        }
    }

    pub(crate) fn unavailable_reason(self) -> &'static str {
        match self {
            Self::Ordinary => UNAVAILABLE_ORDINARY_REASON,
            Self::ExperimentalSolid => SOLID_UNAVAILABLE_REASON,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PreviewStage {
    /// Fast, low-quality interactive pass used while dragging and as stage 1 of progressive refinement.
    Draft,
    /// Full bounded preview pass (320px/q=12 ordinary or 160x120 solid); required for preview PNG export.
    Final,
}

pub(crate) struct Snapshot {
    xml: String,
    #[cfg(any(target_os = "linux", test))]
    path: PathBuf,
    mode: Mode,
    cpu_no_denoising: bool,
    threads: usize,
    stage: PreviewStage,
}

impl Snapshot {
    pub(crate) fn new(document: &FlameDocument, _path: &Path) -> Self {
        Self {
            xml: document.active_flame_xml().to_owned(),
            mode: Mode::for_document(document),
            #[cfg(any(target_os = "linux", test))]
            path: _path.to_owned(),
            cpu_no_denoising: false,
            threads: default_render_threads(),
            stage: PreviewStage::Final,
        }
    }

    pub(crate) fn from_flame_xml(xml: String, _path: &Path, solid: bool) -> Self {
        Self {
            xml,
            mode: if solid {
                Mode::ExperimentalSolid
            } else {
                Mode::Ordinary
            },
            #[cfg(any(target_os = "linux", test))]
            path: _path.to_owned(),
            cpu_no_denoising: false,
            threads: default_render_threads(),
            stage: PreviewStage::Final,
        }
    }

    pub(crate) fn clone_snapshot(&self) -> Self {
        Self {
            xml: self.xml.clone(),
            #[cfg(any(target_os = "linux", test))]
            path: self.path.clone(),
            mode: self.mode,
            cpu_no_denoising: self.cpu_no_denoising,
            threads: self.threads,
            stage: self.stage,
        }
    }

    /// Carries a per-job CPU no-denoising choice with the document bytes.
    /// The choice is request metadata only: it is never written to the flame
    /// document, and a new job must be submitted when it changes.
    pub(crate) fn with_cpu_no_denoising(mut self, cpu_no_denoising: bool) -> Self {
        self.cpu_no_denoising = cpu_no_denoising;
        self
    }

    pub(crate) fn cpu_no_denoising(&self) -> bool {
        self.cpu_no_denoising
    }

    /// Sets the worker thread count for this render job (`1` selects the exact
    /// single-thread JWildfire 9.20 parity path).
    pub(crate) fn with_threads(mut self, threads: usize) -> Self {
        self.threads = threads;
        self
    }

    pub(crate) fn threads(&self) -> usize {
        self.threads
    }

    /// Selects whether this job renders the fast interactive draft or the final preview.
    pub(crate) fn with_stage(mut self, stage: PreviewStage) -> Self {
        self.stage = stage;
        self
    }

    pub(crate) fn stage(&self) -> PreviewStage {
        self.stage
    }
}

pub(crate) struct Frame {
    pub(crate) size: [usize; 2],
    pub(crate) rgb: Vec<u8>,
    pub(crate) stage: PreviewStage,
}

pub(crate) struct RgbaFrame {
    pub(crate) size: [usize; 2],
    pub(crate) rgba: Vec<u8>,
}

const THUMBNAIL_LONGEST_SIDE: usize = 96;
const THUMBNAIL_QUALITY: usize = 3;
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
const SOLID_THUMBNAIL_SIZE: [usize; 2] = [80, 60];
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
const SOLID_THUMBNAIL_QUALITY: usize = 2;

// Two-stage progressive preview bounds: fast interactive draft while dragging,
// automatically refining to the full 320px/q=12 (ordinary) or 160x120 (solid) preview.
const DRAFT_LONGEST_SIDE: usize = 160;
const DRAFT_QUALITY: usize = 3;
const PREVIEW_LONGEST_SIDE: usize = 320;
const PREVIEW_QUALITY: usize = 12;
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
const SOLID_DRAFT_SIZE: [usize; 2] = [96, 72];
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
const SOLID_DRAFT_QUALITY: usize = 4;

pub(crate) const UNAVAILABLE_ORDINARY_REASON: &str = "CPU preview is unavailable on this platform.";
pub(crate) const SOLID_UNAVAILABLE_REASON: &str =
    "Experimental solid CPU preview requires Linux or Windows x86-64. Ordinary CPU previews remain available.";

/// Validates whether `snapshot` is accepted by the active CPU renderer without
/// running any sampling iterations. Used by the inspector to refuse edits that
/// would break an already-renderable flame.
pub(crate) fn validate_snapshot(snapshot: &Snapshot) -> Result<(), String> {
    match snapshot.mode {
        Mode::Ordinary => {
            let scene = parse_ordinary_scene(snapshot)?;
            let longest = scene.width.max(scene.height);
            let scale = |side: usize| (PREVIEW_LONGEST_SIDE * side / longest).max(1);
            RenderRequest::from_scene(
                &scene,
                scale(scene.width),
                scale(scene.height),
                PREVIEW_QUALITY,
                PREVIEW_SEED,
            )
            .resolve(&scene)
            .map(|_| ())
        }
        Mode::ExperimentalSolid => {
            #[cfg(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            ))]
            {
                let explicit_no_denoising =
                    cfg!(target_os = "windows") || snapshot.cpu_no_denoising();
                rwildfire_cpu::validate_solid_still(
                    &snapshot.xml,
                    SOLID_PREVIEW_SIZE[0],
                    SOLID_PREVIEW_SIZE[1],
                    12,
                    PREVIEW_SEED,
                    snapshot.threads(),
                    snapshot.cpu_no_denoising(),
                    explicit_no_denoising,
                )
                .map(|_| ())
            }
            #[cfg(not(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            )))]
            {
                Err(SOLID_UNAVAILABLE_REASON.into())
            }
        }
    }
}

pub(crate) fn render(snapshot: Snapshot, cancelled: &AtomicBool) -> Result<Frame, String> {
    let cancelled = || cancelled.load(Relaxed);
    if cancelled() {
        return Err("render cancelled".into());
    }
    match snapshot.mode {
        Mode::Ordinary => render_ordinary(&snapshot, &cancelled),
        Mode::ExperimentalSolid => render_solid(&snapshot, &cancelled),
    }
}

/// Renders a custom `(width, height, quality)` still using the snapshot's
/// thread count and platform contract. Honors cooperative cancellation.
pub(crate) fn render_hires(
    snapshot: &Snapshot,
    width: usize,
    height: usize,
    quality: usize,
    cancelled: &AtomicBool,
) -> Result<Frame, String> {
    let cancelled = || cancelled.load(Relaxed);
    if cancelled() {
        return Err("render cancelled".into());
    }
    match snapshot.mode {
        Mode::Ordinary => render_ordinary_sized(snapshot, width, height, quality, &cancelled),
        Mode::ExperimentalSolid => render_solid_sized(snapshot, width, height, quality, &cancelled),
    }
}

/// Renders a custom `(width, height, quality)` RGBA8 still (ordinary flames only).
/// Fails closed on solid flames matching the `rwildfire` CLI `--rgba` contract.
pub(crate) fn render_hires_rgba(
    snapshot: &Snapshot,
    width: usize,
    height: usize,
    quality: usize,
    cancelled: &AtomicBool,
) -> Result<RgbaFrame, String> {
    let cancelled = || cancelled.load(Relaxed);
    if cancelled() {
        return Err("render cancelled".into());
    }
    match snapshot.mode {
        Mode::Ordinary => {
            let scene = parse_ordinary_scene(snapshot)?;
            let rgba = RenderRequest::from_scene(&scene, width, height, quality, PREVIEW_SEED)
                .resolve(&scene)?
                .render_rgba_cancellable_threads(snapshot.threads(), &cancelled)?;
            Ok(RgbaFrame {
                size: [width, height],
                rgba,
            })
        }
        Mode::ExperimentalSolid => {
            Err("RGBA transparent export is only supported for ordinary flames (solid output is RGB8 only)".into())
        }
    }
}

/// Renders a fast, bounded low-quality thumbnail for the Flame Pack Gallery.
pub(crate) fn render_thumbnail(
    snapshot: &Snapshot,
    cancelled: &AtomicBool,
) -> Result<Frame, String> {
    let cancelled = || cancelled.load(Relaxed);
    if cancelled() {
        return Err("render cancelled".into());
    }
    let thumb_threads = snapshot.threads().clamp(1, 2);
    match snapshot.mode {
        Mode::Ordinary => {
            let scene = parse_ordinary_scene(snapshot)?;
            let longest = scene.width.max(scene.height);
            let scale = |side: usize| (THUMBNAIL_LONGEST_SIDE * side / longest).max(1);
            let size = [scale(scene.width), scale(scene.height)];
            let rgb = RenderRequest::from_scene(
                &scene,
                size[0],
                size[1],
                THUMBNAIL_QUALITY,
                PREVIEW_SEED,
            )
            .resolve(&scene)?
            .render_cancellable_threads(thumb_threads, &cancelled)?;
            Ok(Frame {
                size,
                rgb,
                stage: PreviewStage::Draft,
            })
        }
        Mode::ExperimentalSolid => {
            #[cfg(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            ))]
            {
                let explicit_no_denoising =
                    cfg!(target_os = "windows") || snapshot.cpu_no_denoising();
                let pixels = rwildfire_cpu::render_solid_still_threads(
                    &snapshot.xml,
                    SOLID_THUMBNAIL_SIZE[0],
                    SOLID_THUMBNAIL_SIZE[1],
                    SOLID_THUMBNAIL_QUALITY,
                    PREVIEW_SEED,
                    thumb_threads,
                    snapshot.cpu_no_denoising(),
                    explicit_no_denoising,
                    &cancelled,
                )?;
                Ok(Frame {
                    size: SOLID_THUMBNAIL_SIZE,
                    rgb: pixels.into_iter().flatten().collect(),
                    stage: PreviewStage::Draft,
                })
            }
            #[cfg(not(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            )))]
            {
                Err(SOLID_UNAVAILABLE_REASON.into())
            }
        }
    }
}

/// Fast, in-memory validation for render-queue jobs without opening external backdrop
/// files on the UI thread. Validates syntax, mode, RGBA-on-solid contract, dimensions,
/// quality, oversample, and the 200M sample cap.
pub(crate) fn validate_queue_request_fast(
    snapshot: &Snapshot,
    width: usize,
    height: usize,
    quality: usize,
    rgba: bool,
) -> Result<(), String> {
    if !snapshot.mode.supported() {
        return Err(snapshot.mode.unavailable_reason().into());
    }
    if width == 0 || height == 0 || quality == 0 {
        return Err("render width, height, and quality must be positive".into());
    }
    match snapshot.mode {
        Mode::Ordinary => {
            let scene = parse_ordinary_scene_without_backdrop(snapshot)?;
            RenderRequest::from_scene(&scene, width, height, quality, PREVIEW_SEED)
                .resolve(&scene)
                .map(|_| ())
        }
        Mode::ExperimentalSolid => {
            if rgba {
                return Err(
                    "RGBA transparent export is only supported for ordinary flames; uncheck RGBA for solid flames."
                        .into(),
                );
            }
            #[cfg(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            ))]
            {
                let explicit_no_denoising =
                    cfg!(target_os = "windows") || snapshot.cpu_no_denoising();
                rwildfire_cpu::validate_solid_still(
                    &snapshot.xml,
                    width,
                    height,
                    quality,
                    PREVIEW_SEED,
                    snapshot.threads(),
                    snapshot.cpu_no_denoising(),
                    explicit_no_denoising,
                )
                .map(|_| ())
            }
            #[cfg(not(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            )))]
            {
                Err(SOLID_UNAVAILABLE_REASON.into())
            }
        }
    }
}

/// Resolves a relative backdrop filename inside the flame document's directory,
/// rejecting absolute paths, root/prefix components, and `..` parent traversal.
#[cfg(target_os = "linux")]
pub(crate) fn resolve_safe_backdrop_path(
    doc_path: &Path,
    reference: &str,
) -> Result<PathBuf, String> {
    use std::path::Component;
    let rel = Path::new(reference);
    if rel.as_os_str().is_empty() || rel.is_absolute() {
        return Err(format!(
            "background image reference {reference:?} must be a relative path inside the flame directory"
        ));
    }
    let mut clean = PathBuf::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!(
                    "background image reference {reference:?} cannot traverse outside the flame directory"
                ));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err("background image reference is empty".into());
    }
    let parent = doc_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    Ok(parent.join(clean))
}

/// Lightweight, non-blocking backdrop freshness stamp for Linux thumbnail cache keys.
/// Returns `None` with zero syscalls unless the flame XML references a background image.
#[cfg(target_os = "linux")]
pub(crate) fn backdrop_cache_stamp(doc_path: &Path, raw_xml: &str) -> Option<(u64, i64, u32)> {
    if !raw_xml.contains("background_image") && !raw_xml.contains("bg_image_filename") {
        return None;
    }
    // Extract the attribute value without full scene parsing when scanning for staleness.
    let attr_val = extract_simple_attr(raw_xml, "background_image")
        .or_else(|| extract_simple_attr(raw_xml, "bg_image_filename"))?;
    let path = match resolve_safe_backdrop_path(doc_path, attr_val) {
        Ok(p) => p,
        Err(_) => return Some((u64::MAX, 0, 0)),
    };
    let meta = match std::fs::symlink_metadata(&path) {
        Ok(m) if m.file_type().is_file() => m,
        _ => return Some((0, 0, 0)),
    };
    let (secs, nanos) = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or((0i64, 0u32), |d| (d.as_secs() as i64, d.subsec_nanos()));
    Some((meta.len(), secs, nanos))
}

#[cfg(target_os = "linux")]
fn extract_simple_attr<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let bytes = xml.as_bytes();
    let tag_end = bytes.iter().position(|&b| b == b'>')?;
    let opening = &xml[..tag_end];
    let pat = format!("{name}=\"");
    let pos = opening.find(&pat)?;
    let rest = &opening[pos + pat.len()..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn backdrop_cache_stamp(_doc_path: &Path, _raw_xml: &str) -> Option<(u64, i64, u32)> {
    None
}

fn parse_ordinary_scene_without_backdrop(snapshot: &Snapshot) -> Result<scene::Scene, String> {
    // Linux keeps the pinned corpus contract, including its denoiser
    // fallback. Windows uses the explicit no-denoising contract: it rejects
    // active or legacy denoiser requests instead of silently resolving them.
    // A per-job CPU no-denoising choice accepts known OPTIX metadata while
    // still rejecting unknown or malformed active settings. No path rewrites
    // the document XML.
    #[cfg(target_os = "linux")]
    let scene = if snapshot.cpu_no_denoising() {
        scene::parse_cpu_no_denoising_still(&snapshot.xml)?
    } else {
        scene::parse_linux_corpus_still(&snapshot.xml)?
    };
    #[cfg(target_os = "windows")]
    let scene = if snapshot.cpu_no_denoising() {
        scene::parse_cpu_no_denoising_still(&snapshot.xml)?
    } else {
        scene::parse_explicit_no_denoising_still(&snapshot.xml)?
    };
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = snapshot;
        return Err(UNAVAILABLE_ORDINARY_REASON.into());
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    Ok(scene)
}

fn parse_ordinary_scene(snapshot: &Snapshot) -> Result<scene::Scene, String> {
    #[cfg(target_os = "linux")]
    let mut scene = parse_ordinary_scene_without_backdrop(snapshot)?;
    #[cfg(target_os = "windows")]
    let scene = parse_ordinary_scene_without_backdrop(snapshot)?;
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = snapshot;
        return Err(UNAVAILABLE_ORDINARY_REASON.into());
    }
    #[cfg(target_os = "windows")]
    if scene.background_image_path().is_some() {
        return Err(
            "Windows CPU preview does not open external background images; save remains available"
                .into(),
        );
    }
    #[cfg(target_os = "linux")]
    if let Some(reference) = scene.background_image_path() {
        use std::os::unix::fs::OpenOptionsExt;
        const O_NONBLOCK: i32 = 0x0800;
        const O_NOFOLLOW: i32 = 0x0002_0000;
        let path = resolve_safe_backdrop_path(&snapshot.path, reference)?;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(O_NONBLOCK | O_NOFOLLOW)
            .open(&path)
            .map_err(|error| format!("background image {}: {error}", path.display()))?;
        let meta = file
            .metadata()
            .map_err(|error| format!("background image {}: {error}", path.display()))?;
        if !meta.is_file() {
            return Err(format!(
                "background image {}: not a regular file",
                path.display()
            ));
        }
        let image = BackdropImage::read_png(BufReader::new(file))
            .map_err(|error| format!("background image {}: {error}", path.display()))?;
        scene.bind_background_image(image);
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    Ok(scene)
}

fn render_ordinary(
    snapshot: &Snapshot,
    cancelled: &(impl Fn() -> bool + Sync),
) -> Result<Frame, String> {
    let scene = parse_ordinary_scene(snapshot)?;
    let (longest_side, quality) = match snapshot.stage() {
        PreviewStage::Draft => (DRAFT_LONGEST_SIDE, DRAFT_QUALITY),
        PreviewStage::Final => (PREVIEW_LONGEST_SIDE, PREVIEW_QUALITY),
    };
    let longest = scene.width.max(scene.height);
    let scale = |side: usize| (longest_side * side / longest).max(1);
    let size = [scale(scene.width), scale(scene.height)];
    let rgb = RenderRequest::from_scene(&scene, size[0], size[1], quality, PREVIEW_SEED)
        .resolve(&scene)?
        .render_cancellable_threads(snapshot.threads(), cancelled)?;
    Ok(Frame {
        size,
        rgb,
        stage: snapshot.stage(),
    })
}

fn render_ordinary_sized(
    snapshot: &Snapshot,
    width: usize,
    height: usize,
    quality: usize,
    cancelled: &(impl Fn() -> bool + Sync),
) -> Result<Frame, String> {
    let scene = parse_ordinary_scene(snapshot)?;
    let rgb = RenderRequest::from_scene(&scene, width, height, quality, PREVIEW_SEED)
        .resolve(&scene)?
        .render_cancellable_threads(snapshot.threads(), cancelled)?;
    Ok(Frame {
        size: [width, height],
        rgb,
        stage: PreviewStage::Final,
    })
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
fn render_solid(
    snapshot: &Snapshot,
    cancelled: &(impl Fn() -> bool + Sync),
) -> Result<Frame, String> {
    if snapshot.stage() == PreviewStage::Draft {
        let explicit_no_denoising = cfg!(target_os = "windows") || snapshot.cpu_no_denoising();
        let pixels = rwildfire_cpu::render_solid_still_threads(
            &snapshot.xml,
            SOLID_DRAFT_SIZE[0],
            SOLID_DRAFT_SIZE[1],
            SOLID_DRAFT_QUALITY,
            PREVIEW_SEED,
            snapshot.threads(),
            snapshot.cpu_no_denoising(),
            explicit_no_denoising,
            cancelled,
        )?;
        return Ok(Frame {
            size: SOLID_DRAFT_SIZE,
            rgb: pixels.into_iter().flatten().collect(),
            stage: PreviewStage::Draft,
        });
    }
    #[cfg(target_os = "linux")]
    let pixels = if snapshot.cpu_no_denoising() {
        rwildfire_cpu::render_solid_preview_no_denoising_threads(
            &snapshot.xml,
            true,
            snapshot.threads(),
            cancelled,
        )?
    } else {
        rwildfire_cpu::render_solid_preview_threads(&snapshot.xml, snapshot.threads(), cancelled)?
    };
    #[cfg(target_os = "windows")]
    let pixels = rwildfire_cpu::render_solid_preview_no_denoising_threads(
        &snapshot.xml,
        snapshot.cpu_no_denoising(),
        snapshot.threads(),
        cancelled,
    )?;
    Ok(Frame {
        size: SOLID_PREVIEW_SIZE,
        rgb: pixels.into_iter().flatten().collect(),
        stage: PreviewStage::Final,
    })
}

#[cfg(not(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
)))]
fn render_solid(
    snapshot: &Snapshot,
    _cancelled: &(impl Fn() -> bool + Sync),
) -> Result<Frame, String> {
    let _ = snapshot;
    Err(SOLID_UNAVAILABLE_REASON.into())
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
fn render_solid_sized(
    snapshot: &Snapshot,
    width: usize,
    height: usize,
    quality: usize,
    cancelled: &(impl Fn() -> bool + Sync),
) -> Result<Frame, String> {
    let explicit_no_denoising = cfg!(target_os = "windows") || snapshot.cpu_no_denoising();
    let pixels = rwildfire_cpu::render_solid_still_threads(
        &snapshot.xml,
        width,
        height,
        quality,
        PREVIEW_SEED,
        snapshot.threads(),
        snapshot.cpu_no_denoising(),
        explicit_no_denoising,
        cancelled,
    )?;
    Ok(Frame {
        size: [width, height],
        rgb: pixels.into_iter().flatten().collect(),
        stage: PreviewStage::Final,
    })
}

#[cfg(not(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
)))]
fn render_solid_sized(
    snapshot: &Snapshot,
    _width: usize,
    _height: usize,
    _quality: usize,
    _cancelled: &(impl Fn() -> bool + Sync),
) -> Result<Frame, String> {
    let _ = snapshot;
    Err(SOLID_UNAVAILABLE_REASON.into())
}

type Output = Result<Frame, String>;

struct Job {
    snapshot: Snapshot,
    cancelled: Arc<AtomicBool>,
}

#[derive(Default)]
struct Mailbox {
    pending: Option<Job>,
    ready: Option<Output>,
    latest: Option<Arc<AtomicBool>>,
    closed: bool,
}

impl Mailbox {
    fn cancel(&mut self) {
        if let Some(previous) = self.latest.take() {
            previous.store(true, Relaxed);
        }
        self.pending = None;
        self.ready = None;
    }
}

/// One worker, one replaceable pending job, and one unpublished frame. Both
/// invalidation and publication take the same lock, so cancelling a running
/// job or a completed-but-not-yet-consumed frame has the same guarantee.
pub(crate) struct Worker {
    shared: Arc<(Mutex<Mailbox>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub(crate) fn spawn(
        render: impl Fn(Snapshot, &AtomicBool) -> Output + Send + 'static,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::new((Mutex::new(Mailbox::default()), Condvar::new()));
        let worker = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("flame-preview".into())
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
                    let output = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        render(job.snapshot, &job.cancelled)
                    }))
                    .unwrap_or_else(|_| Err("CPU preview panicked".into()));
                    let mut state = lock.lock().unwrap();
                    if !job.cancelled.load(Relaxed) {
                        state.ready = Some(output);
                        drop(state);
                        wake();
                    }
                }
            })?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    pub(crate) fn submit(&self, snapshot: Snapshot) {
        let (lock, available) = &*self.shared;
        let mut state = lock.lock().unwrap();
        state.cancel();
        let cancelled = Arc::new(AtomicBool::new(false));
        state.latest = Some(Arc::clone(&cancelled));
        state.pending = Some(Job {
            snapshot,
            cancelled,
        });
        available.notify_one();
    }

    pub(crate) fn cancel(&self) {
        self.shared.0.lock().unwrap().cancel();
    }

    pub(crate) fn take(&self) -> Option<Output> {
        self.shared.0.lock().unwrap().ready.take()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let (lock, available) = &*self.shared;
        let mut state = lock.lock().unwrap();
        state.cancel();
        state.closed = true;
        available.notify_one();
        drop(state);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    #[test]
    fn worker_never_publishes_superseded_or_explicitly_cancelled_frames() {
        const WAIT: Duration = Duration::from_secs(8);
        let (begin_tx, begin_rx) = mpsc::channel();
        let (continue_tx, continue_rx) = mpsc::channel::<()>();
        let (wake_tx, wake_rx) = mpsc::channel();
        let worker = Worker::spawn(
            move |snapshot, cancelled| {
                let kind = snapshot.path.to_str().unwrap().parse().unwrap();
                begin_tx.send((kind, std::thread::current().id())).unwrap();
                continue_rx.recv_timeout(WAIT).unwrap();
                let saw_cancel = cancelled.load(Relaxed);
                // Return a frame even for a cancelled render: publication must filter it.
                Ok(Frame {
                    size: [1, 1],
                    rgb: vec![kind, u8::from(saw_cancel), 0],
                    stage: snapshot.stage(),
                })
            },
            move || wake_tx.send(()).unwrap(),
        )
        .unwrap();
        let document = FlameDocument::open("<flame/>").unwrap();
        let submit = |id: &str| worker.submit(Snapshot::new(&document, Path::new(id)));
        submit("1");
        let (first, worker_thread) = begin_rx.recv_timeout(WAIT).unwrap();
        assert_eq!(first, 1);
        assert_ne!(worker_thread, std::thread::current().id());
        submit("2");
        submit("3");
        continue_tx.send(()).unwrap();
        assert_eq!(
            begin_rx.recv_timeout(WAIT).unwrap().0,
            3,
            "intermediate request was rendered"
        );
        assert!(
            worker.take().is_none(),
            "superseded pixels reached the consumer"
        );
        assert!(
            wake_rx.try_recv().is_err(),
            "superseded job notified the consumer"
        );
        continue_tx.send(()).unwrap();
        wake_rx.recv_timeout(WAIT).unwrap();
        assert_eq!(worker.take().unwrap().unwrap().rgb, [3, 0, 0]);

        submit("4");
        assert_eq!(begin_rx.recv_timeout(WAIT).unwrap().0, 4);
        continue_tx.send(()).unwrap();
        wake_rx.recv_timeout(WAIT).unwrap();
        worker.cancel();
        assert!(
            worker.take().is_none(),
            "completed but explicitly cancelled pixels reached the consumer"
        );
    }

    #[test]
    fn mode_metadata_and_snapshot_cpu_no_denoising_match_contract() {
        assert_eq!(Mode::Ordinary.label(), "Ordinary CPU");
        assert_eq!(Mode::ExperimentalSolid.label(), "Experimental solid CPU");
        assert_eq!(
            Mode::Ordinary.unavailable_reason(),
            UNAVAILABLE_ORDINARY_REASON
        );
        assert_eq!(
            Mode::ExperimentalSolid.unavailable_reason(),
            SOLID_UNAVAILABLE_REASON
        );
        assert_eq!(
            Mode::Ordinary.supported(),
            cfg!(any(target_os = "linux", target_os = "windows"))
        );
        assert_eq!(
            Mode::ExperimentalSolid.supported(),
            cfg!(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            ))
        );

        let ordinary = FlameDocument::open("<flame/>").unwrap();
        assert!(Mode::for_document(&ordinary) == Mode::Ordinary);
        let snap = Snapshot::new(&ordinary, Path::new("demo.flame"));
        assert!(!snap.cpu_no_denoising());
        let enabled = snap.with_cpu_no_denoising(true);
        assert!(enabled.cpu_no_denoising());
        assert!(!enabled.with_cpu_no_denoising(false).cpu_no_denoising());
    }

    #[test]
    fn dropping_worker_cancels_inflight_render_and_joins_thread() {
        const WAIT: Duration = Duration::from_secs(5);
        let (begin_tx, begin_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let saw_cancel = Arc::new(AtomicBool::new(false));
        let saw_cancel_worker = Arc::clone(&saw_cancel);
        let worker = Worker::spawn(
            move |_snapshot, cancelled| {
                begin_tx.send(()).unwrap();
                let deadline = std::time::Instant::now() + WAIT;
                while !cancelled.load(Relaxed) && std::time::Instant::now() < deadline {
                    thread::sleep(Duration::from_millis(5));
                }
                saw_cancel_worker.store(cancelled.load(Relaxed), Relaxed);
                let _ = done_tx.send(());
                Err("cancelled".into())
            },
            || {},
        )
        .unwrap();

        let document = FlameDocument::open("<flame/>").unwrap();
        worker.submit(Snapshot::new(&document, Path::new("drop.flame")));
        begin_rx.recv_timeout(WAIT).unwrap();

        drop(worker);

        assert!(
            saw_cancel.load(Relaxed),
            "dropping Worker must cancel an in-flight render"
        );
        assert!(
            done_rx.try_recv().is_ok(),
            "dropping Worker must join the background thread before returning"
        );
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    #[test]
    fn snapshot_threads_default_parity_and_hires_cancellation() {
        let ordinary_xml = include_str!("../../../fixtures/translation-only.flame");
        let doc = FlameDocument::open(ordinary_xml).unwrap();
        let snap = Snapshot::new(&doc, Path::new("demo.flame"));
        assert_eq!(snap.threads(), default_render_threads());
        assert!(snap.mode == Mode::Ordinary);

        // Single-thread parity matches rwildfire_cpu single-thread directly.
        let scene = parse_ordinary_scene(&snap).unwrap();
        let expected_rgb =
            RenderRequest::from_scene(&scene, 320, 240, PREVIEW_QUALITY, PREVIEW_SEED)
                .resolve(&scene)
                .unwrap()
                .render()
                .unwrap();
        let single_frame = render(
            Snapshot::new(&doc, Path::new("demo.flame")).with_threads(1),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(single_frame.size, [320, 240]);
        assert_eq!(single_frame.rgb, expected_rgb);

        // Multi-threaded hires render repeats identically and respects bounds/cancellation.
        let mt_snap = Snapshot::new(&doc, Path::new("demo.flame")).with_threads(4);
        let hires_a = render_hires(&mt_snap, 160, 120, 20, &AtomicBool::new(false)).unwrap();
        let hires_b = render_hires(&mt_snap, 160, 120, 20, &AtomicBool::new(false)).unwrap();
        assert_eq!(hires_a.size, [160, 120]);
        assert_eq!(hires_a.rgb, hires_b.rgb);
        assert!(hires_a.rgb.iter().any(|&v| v > 24));

        assert_eq!(
            render_hires(&mt_snap, 160, 120, 20, &AtomicBool::new(true))
                .err()
                .as_deref(),
            Some("render cancelled")
        );
        assert!(render_hires(
            &Snapshot::new(&doc, Path::new("demo.flame")).with_threads(0),
            160,
            120,
            20,
            &AtomicBool::new(false),
        )
        .is_err());

        #[cfg(target_arch = "x86_64")]
        {
            let solid_xml = include_str!("../../../fixtures/solid-waves22.flame");
            let solid_doc = FlameDocument::open(solid_xml).unwrap();
            let solid_snap = Snapshot::new(&solid_doc, Path::new("solid.flame")).with_threads(4);
            assert!(solid_snap.mode == Mode::ExperimentalSolid);
            let sa = render_hires(&solid_snap, 96, 72, 10, &AtomicBool::new(false)).unwrap();
            let sb = render_hires(&solid_snap, 96, 72, 10, &AtomicBool::new(false)).unwrap();
            assert_eq!(sa.size, [96, 72]);
            assert_eq!(sa.rgb, sb.rgb);
            assert!(sa.rgb.iter().any(|&v| v > 0));
        }
    }
}
