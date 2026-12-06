// SPDX-License-Identifier: GPL-3.0-or-later
#[cfg(target_os = "linux")]
use rwildfire_cpu::{scene, BackdropImage, RenderRequest, PREVIEW_SEED, SOLID_PREVIEW_SIZE};
use rwildfire_flame_document::FlameDocument;
#[cfg(target_os = "linux")]
use std::fs::File;
use std::io;
#[cfg(target_os = "linux")]
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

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
}

// On non-Linux targets the renderer reports its boundary before reading the
// payload, so these fields are intentionally unread there.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) struct Snapshot {
    xml: String,
    path: PathBuf,
    mode: Mode,
}

impl Snapshot {
    pub(crate) fn new(document: &FlameDocument, path: &Path) -> Self {
        Self {
            xml: document.xml().to_owned(),
            mode: Mode::for_document(document),
            path: path.to_owned(),
        }
    }
}

pub(crate) struct Frame {
    pub(crate) size: [usize; 2],
    pub(crate) rgb: Vec<u8>,
}

/// The CPU renderer keeps the pinned Java corpus math contract, which is
/// currently established only on Linux. Compiling this crate elsewhere must
/// not be read as renderer parity.
pub(crate) const RENDER_SUPPORTED: bool = cfg!(target_os = "linux");
pub(crate) const UNAVAILABLE_REASON: &str =
    "CPU preview is unavailable on this platform: the pinned \
corpus renderer contract is Linux-only. Opening, editing, and saving documents remain available.";

pub(crate) fn render(snapshot: Snapshot, cancelled: &AtomicBool) -> Result<Frame, String> {
    let cancelled = || cancelled.load(Relaxed);
    if cancelled() {
        return Err("render cancelled".into());
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = snapshot;
        Err(UNAVAILABLE_REASON.into())
    }
    #[cfg(target_os = "linux")]
    {
        match snapshot.mode {
            Mode::Ordinary => {
                // Explicit Linux corpus settings permit Java's default density radius
                // and resolve its optional denoisers to NONE without touching the XML.
                let mut scene = scene::parse_linux_corpus_still(&snapshot.xml)?;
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
                let scale = |side: usize| (320 * side / longest).max(1);
                let size = [scale(scene.width), scale(scene.height)];
                let rgb = RenderRequest::from_scene(&scene, size[0], size[1], 12, PREVIEW_SEED)
                    .resolve(&scene)?
                    .render_cancellable(cancelled)?;
                Ok(Frame { size, rgb })
            }
            Mode::ExperimentalSolid => Ok(Frame {
                size: SOLID_PREVIEW_SIZE,
                rgb: rwildfire_cpu::render_solid_preview(&snapshot.xml, cancelled)?
                    .into_iter()
                    .flatten()
                    .collect(),
            }),
        }
    }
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
}
