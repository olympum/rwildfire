// SPDX-License-Identifier: GPL-3.0-or-later
#[cfg(target_os = "linux")]
use rwildfire_cpu::BackdropImage;
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
use rwildfire_cpu::SOLID_PREVIEW_SIZE;
use rwildfire_cpu::{scene, RenderRequest, PREVIEW_SEED};
use rwildfire_flame_document::FlameDocument;
#[cfg(any(target_os = "linux", test))]
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
#[cfg(target_os = "linux")]
use std::{fs::File, io::BufReader};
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

pub(crate) struct Snapshot {
    xml: String,
    #[cfg(any(target_os = "linux", test))]
    path: PathBuf,
    mode: Mode,
    cpu_no_denoising: bool,
}

impl Snapshot {
    pub(crate) fn new(document: &FlameDocument, _path: &Path) -> Self {
        Self {
            xml: document.xml().to_owned(),
            mode: Mode::for_document(document),
            #[cfg(any(target_os = "linux", test))]
            path: _path.to_owned(),
            cpu_no_denoising: false,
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
}

pub(crate) struct Frame {
    pub(crate) size: [usize; 2],
    pub(crate) rgb: Vec<u8>,
}

// The desktop preview is deliberately bounded: one request at 320 pixels on
// the longest source side and quality 12. Both platforms use this layout.
const PREVIEW_LONGEST_SIDE: usize = 320;
const PREVIEW_QUALITY: usize = 12;

pub(crate) const UNAVAILABLE_ORDINARY_REASON: &str = "CPU preview is unavailable on this platform.";
pub(crate) const SOLID_UNAVAILABLE_REASON: &str =
    "Experimental solid CPU preview requires Linux or Windows x86-64. Ordinary CPU previews remain available.";

pub(crate) fn render(snapshot: Snapshot, cancelled: &AtomicBool) -> Result<Frame, String> {
    let cancelled = || cancelled.load(Relaxed);
    if cancelled() {
        return Err("render cancelled".into());
    }
    match snapshot.mode {
        Mode::Ordinary => render_ordinary(&snapshot, cancelled),
        Mode::ExperimentalSolid => render_solid(&snapshot, cancelled),
    }
}

fn render_ordinary(snapshot: &Snapshot, cancelled: impl Fn() -> bool) -> Result<Frame, String> {
    // Linux keeps the pinned corpus contract, including its denoiser
    // fallback. Windows uses the explicit no-denoising contract: it rejects
    // active or legacy denoiser requests instead of silently resolving them.
    // A per-job CPU no-denoising choice accepts known OPTIX metadata while
    // still rejecting unknown or malformed active settings. No path rewrites
    // the document XML.
    #[cfg(target_os = "linux")]
    let mut scene = if snapshot.cpu_no_denoising() {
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
    #[cfg(target_os = "windows")]
    if scene.background_image_path().is_some() {
        return Err(
            "Windows CPU preview does not open external background images; save remains available"
                .into(),
        );
    }
    #[cfg(target_os = "linux")]
    if let Some(reference) = scene.background_image_path() {
        let path = snapshot.path.with_file_name(reference);
        let image = File::open(&path)
            .map(BufReader::new)
            .map_err(Box::<dyn std::error::Error>::from)
            .and_then(BackdropImage::read_png)
            .map_err(|error| format!("background image {}: {error}", path.display()))?;
        scene.bind_background_image(image);
    }
    let longest = scene.width.max(scene.height);
    let scale = |side: usize| (PREVIEW_LONGEST_SIDE * side / longest).max(1);
    let size = [scale(scene.width), scale(scene.height)];
    let rgb = RenderRequest::from_scene(&scene, size[0], size[1], PREVIEW_QUALITY, PREVIEW_SEED)
        .resolve(&scene)?
        .render_cancellable(cancelled)?;
    Ok(Frame { size, rgb })
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
fn render_solid(snapshot: &Snapshot, cancelled: impl Fn() -> bool) -> Result<Frame, String> {
    #[cfg(target_os = "linux")]
    let pixels = if snapshot.cpu_no_denoising() {
        rwildfire_cpu::render_solid_preview_no_denoising(&snapshot.xml, true, cancelled)?
    } else {
        rwildfire_cpu::render_solid_preview(&snapshot.xml, cancelled)?
    };
    #[cfg(target_os = "windows")]
    let pixels = rwildfire_cpu::render_solid_preview_no_denoising(
        &snapshot.xml,
        snapshot.cpu_no_denoising(),
        cancelled,
    )?;
    Ok(Frame {
        size: SOLID_PREVIEW_SIZE,
        rgb: pixels.into_iter().flatten().collect(),
    })
}

#[cfg(not(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
)))]
fn render_solid(snapshot: &Snapshot, _cancelled: impl Fn() -> bool) -> Result<Frame, String> {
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
}
