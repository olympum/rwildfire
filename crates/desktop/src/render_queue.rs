// SPDX-License-Identifier: GPL-3.0-or-later
//! Non-blocking sequential background Render Queue & Export Presets for `rwildfire-desktop`.
//!
//! Jobs execute one at a time on a dedicated worker thread (using each job's configured
//! multi-thread count inside `rwildfire-cpu`), write PNGs via a pinned output directory and
//! atomic staged no-clobber persistence outside the queue mutex, honor per-job cooperative
//! cancellation with attempt-ID tracking so immediate retries never race stale completions,
//! and shut down cleanly on drop.

use crate::export::{PinnedOutputDir, MAX_HIRES_EDGE};
use crate::preview::{self, Snapshot};
use std::collections::{HashSet, VecDeque};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Instant;

/// Maximum number of jobs retained in the render queue list at once.
pub(crate) const MAX_QUEUE_JOBS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExportPreset {
    Hd1080p,
    Uhd4K,
    Square2048,
    RgbaTransparent,
    Custom,
}

impl ExportPreset {
    pub(crate) const ALL: [Self; 5] = [
        Self::Hd1080p,
        Self::Uhd4K,
        Self::Square2048,
        Self::RgbaTransparent,
        Self::Custom,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Hd1080p => "1080p",
            Self::Uhd4K => "4K",
            Self::Square2048 => "Square 2048",
            Self::RgbaTransparent => "RGBA Transparent",
            Self::Custom => "Custom",
        }
    }

    /// Default `(width, height, quality, rgba)` chosen to stay safely within
    /// `rwildfire-cpu`'s 200M sample cap for standard ordinary flames (`oversample=1`,
    /// and 1080p even at `oversample=2`).
    pub(crate) const fn defaults(self) -> Option<(usize, usize, usize, bool)> {
        match self {
            Self::Hd1080p => Some((1920, 1080, 20, false)),
            Self::Uhd4K => Some((3840, 2160, 20, false)),
            Self::Square2048 => Some((2048, 2048, 35, false)),
            Self::RgbaTransparent => Some((1920, 1080, 20, true)),
            Self::Custom => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum QueueJobStatus {
    Queued,
    Running,
    Committing,
    Completed { size: [usize; 2], elapsed_ms: u64 },
    Cancelled,
    Failed(String),
}

impl QueueJobStatus {
    pub(crate) fn is_finished(&self) -> bool {
        matches!(
            self,
            Self::Completed { .. } | Self::Cancelled | Self::Failed(_)
        )
    }

    pub(crate) fn is_retryable(&self) -> bool {
        matches!(self, Self::Cancelled | Self::Failed(_))
    }

    pub(crate) fn is_active(&self) -> bool {
        matches!(self, Self::Queued | Self::Running | Self::Committing)
    }
}

/// Read-only snapshot of a queue job presented in the UI.
#[derive(Clone, Debug)]
pub(crate) struct QueueJobInfo {
    pub(crate) id: u64,
    pub(crate) label: String,
    pub(crate) destination: PathBuf,
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) quality: usize,
    pub(crate) threads: usize,
    pub(crate) rgba: bool,
    pub(crate) status: QueueJobStatus,
}

pub(crate) struct QueueJobSpec {
    pub(crate) label: String,
    pub(crate) pinned_dir: PinnedOutputDir,
    pub(crate) file_name: String,
    pub(crate) snapshot: Snapshot,
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) quality: usize,
    pub(crate) rgba: bool,
}

impl QueueJobSpec {
    pub(crate) fn display_destination(&self) -> PathBuf {
        self.pinned_dir.display_destination(&self.file_name)
    }

    fn reservation_key(&self) -> (PathBuf, String) {
        reservation_key(&self.pinned_dir, &self.file_name)
    }
}

struct StoredJob {
    id: u64,
    attempt: u64,
    spec: QueueJobSpec,
    status: QueueJobStatus,
    cancelled: Arc<AtomicBool>,
}

impl StoredJob {
    fn info(&self) -> QueueJobInfo {
        QueueJobInfo {
            id: self.id,
            label: self.spec.label.clone(),
            destination: self.spec.display_destination(),
            width: self.spec.width,
            height: self.spec.height,
            quality: self.spec.quality,
            threads: self.spec.snapshot.threads(),
            rgba: self.spec.rgba,
            status: self.status.clone(),
        }
    }
}

struct QueueState {
    next_id: u64,
    jobs: Vec<StoredJob>,
    run_order: VecDeque<(u64, u64)>,
    closed: bool,
}

impl Default for QueueState {
    fn default() -> Self {
        Self {
            next_id: 1,
            jobs: Vec::new(),
            run_order: VecDeque::new(),
            closed: false,
        }
    }
}

impl QueueState {
    fn find_job(&self, id: u64) -> Option<usize> {
        self.jobs.iter().position(|j| j.id == id)
    }

    fn active_reservation_keys(&self, exclude_id: Option<u64>) -> HashSet<(PathBuf, String)> {
        self.jobs
            .iter()
            .filter(|j| Some(j.id) != exclude_id && j.status.is_active())
            .map(|j| j.spec.reservation_key())
            .collect()
    }

    fn cancel_all_active_and_queued(&mut self) {
        self.run_order.clear();
        for job in &mut self.jobs {
            if matches!(job.status, QueueJobStatus::Queued | QueueJobStatus::Running) {
                job.cancelled.store(true, Relaxed);
                job.status = QueueJobStatus::Cancelled;
            }
        }
    }
}

fn reservation_key(pinned_dir: &PinnedOutputDir, file_name: &str) -> (PathBuf, String) {
    let dir = pinned_dir.canonical_path().to_path_buf();
    #[cfg(target_os = "windows")]
    let normalized = file_name.to_ascii_lowercase();
    #[cfg(not(target_os = "windows"))]
    let normalized = file_name.to_owned();
    (dir, normalized)
}

fn is_windows_reserved_device_name(stem: &str) -> bool {
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Sanitizes an optional flame name into a portable filename slug (ASCII alphanumerics / `_`),
/// avoiding Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1..9`, `LPT1..9`).
pub(crate) fn sanitize_filename_slug(name: &str) -> String {
    let mut out = String::new();
    let mut prev_sep = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_sep = false;
        } else if !prev_sep && !out.is_empty() {
            out.push('_');
            prev_sep = true;
        }
        if out.len() >= 40 {
            break;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if is_windows_reserved_device_name(&out) {
        out.insert(0, '_');
    }
    out
}

/// Allocates a deterministic, unused PNG filename inside `pinned_dir`, avoiding collisions
/// with both existing entries on disk and `reserved` active queue keys. Propagates directory
/// inspection errors and fails cleanly if all suffixes are exhausted.
pub(crate) fn allocate_unique_filename(
    pinned_dir: &PinnedOutputDir,
    stem: &str,
    pack_index: Option<usize>,
    flame_name: Option<&str>,
    rgba: bool,
    reserved: &HashSet<(PathBuf, String)>,
) -> Result<String, String> {
    let base_stem = sanitize_filename_slug(stem);
    let base_stem = if base_stem.is_empty() {
        "flame".to_owned()
    } else {
        base_stem
    };
    let name_slug = flame_name
        .map(sanitize_filename_slug)
        .filter(|s| !s.is_empty());
    let suffix = if rgba { "_rgba" } else { "" };
    let stem_with_idx = match (pack_index, name_slug) {
        (Some(idx), Some(slug)) => format!("{base_stem}_{:02}_{slug}{suffix}", idx + 1),
        (Some(idx), None) => format!("{base_stem}_{:02}{suffix}", idx + 1),
        (None, Some(slug)) if slug != base_stem => format!("{base_stem}_{slug}{suffix}"),
        (None, _) => format!("{base_stem}{suffix}"),
    };
    let first = format!("{stem_with_idx}.png");
    if !reserved.contains(&reservation_key(pinned_dir, &first))
        && pinned_dir.check_entry_absent(&first)?
    {
        return Ok(first);
    }
    for n in 2..=9999 {
        let numbered = format!("{stem_with_idx}_{n}.png");
        if !reserved.contains(&reservation_key(pinned_dir, &numbered))
            && pinned_dir.check_entry_absent(&numbered)?
        {
            return Ok(numbered);
        }
    }
    Err(format!(
        "Could not allocate an unused output filename for {stem_with_idx}.png"
    ))
}

fn render_and_stage_queue_job(
    spec: &QueueJobSpec,
    cancelled: &AtomicBool,
) -> Result<(tempfile::NamedTempFile, [usize; 2]), String> {
    if cancelled.load(Relaxed) {
        return Err("render cancelled".into());
    }
    if spec.width == 0
        || spec.height == 0
        || spec.width > MAX_HIRES_EDGE
        || spec.height > MAX_HIRES_EDGE
    {
        return Err(format!(
            "render dimensions {} x {} must be within 1..={MAX_HIRES_EDGE}",
            spec.width, spec.height
        ));
    }
    if spec.quality == 0 {
        return Err("render quality must be positive".into());
    }
    if !spec.pinned_dir.check_entry_absent(&spec.file_name)? {
        return Err(format!(
            "Not overwritten: {} already exists",
            spec.display_destination().display()
        ));
    }
    if spec.rgba {
        let frame = preview::render_hires_rgba(
            &spec.snapshot,
            spec.width,
            spec.height,
            spec.quality,
            cancelled,
        )?;
        if cancelled.load(Relaxed) {
            return Err("render cancelled".into());
        }
        let staged =
            spec.pinned_dir
                .stage_hires_png(&spec.file_name, frame.size, &frame.rgba, true)?;
        Ok((staged, frame.size))
    } else {
        let frame = preview::render_hires(
            &spec.snapshot,
            spec.width,
            spec.height,
            spec.quality,
            cancelled,
        )?;
        if cancelled.load(Relaxed) {
            return Err("render cancelled".into());
        }
        let staged =
            spec.pinned_dir
                .stage_hires_png(&spec.file_name, frame.size, &frame.rgb, false)?;
        Ok((staged, frame.size))
    }
}

/// Sequential background Render Queue worker.
///
/// Final publication and temp-file cleanup always run OUTSIDE the queue mutex via a
/// `Committing` state transition, so stalled filesystems never block the UI, cancellation,
/// or window close. Every execution attempt carries a monotonic `attempt` ID so an immediate
/// cancel+retry can never have its status overwritten by the retiring attempt.
pub(crate) struct RenderQueueWorker {
    shared: Arc<(Mutex<QueueState>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl RenderQueueWorker {
    pub(crate) fn spawn(wake: impl Fn() + Send + 'static) -> io::Result<Self> {
        Self::spawn_with_runner(render_and_stage_queue_job, wake)
    }

    pub(crate) fn spawn_with_runner(
        runner: impl Fn(&QueueJobSpec, &AtomicBool) -> Result<(tempfile::NamedTempFile, [usize; 2]), String>
            + Send
            + 'static,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::new((Mutex::new(QueueState::default()), Condvar::new()));
        let worker = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("flame-render-queue".into())
            .spawn(move || {
                let (lock, available) = &*worker;
                loop {
                    let (job_id, attempt, cancelled, spec_copy) = {
                        let state = lock.lock().unwrap();
                        let mut state = available
                            .wait_while(state, |s| !s.closed && s.run_order.is_empty())
                            .unwrap();
                        if state.closed {
                            break;
                        }
                        let Some((next_id, next_attempt)) = state.run_order.pop_front() else {
                            continue;
                        };
                        let Some(idx) = state.find_job(next_id) else {
                            continue;
                        };
                        if state.jobs[idx].attempt != next_attempt
                            || state.jobs[idx].status != QueueJobStatus::Queued
                        {
                            continue;
                        }
                        state.jobs[idx].status = QueueJobStatus::Running;
                        let cancelled = Arc::clone(&state.jobs[idx].cancelled);
                        let spec = &state.jobs[idx].spec;
                        let spec_copy = QueueJobSpec {
                            label: spec.label.clone(),
                            pinned_dir: spec.pinned_dir.clone(),
                            file_name: spec.file_name.clone(),
                            snapshot: spec.snapshot.clone_snapshot(),
                            width: spec.width,
                            height: spec.height,
                            quality: spec.quality,
                            rgba: spec.rgba,
                        };
                        drop(state);
                        wake();
                        (next_id, next_attempt, cancelled, spec_copy)
                    };

                    let started = Instant::now();
                    let staged = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        runner(&spec_copy, &cancelled)
                    }))
                    .unwrap_or_else(|_| Err("render queue job panicked".into()));
                    let elapsed_ms = started.elapsed().as_millis() as u64;

                    // Transition to Committing (or Cancelled/Failed) under the lock, but perform
                    // ALL filesystem persist/drop operations OUTSIDE the lock.
                    let to_commit: Option<(tempfile::NamedTempFile, [usize; 2])> = {
                        let mut state = lock.lock().unwrap();
                        let matching_idx = state
                            .find_job(job_id)
                            .filter(|&idx| state.jobs[idx].attempt == attempt);
                        if cancelled.load(Relaxed) || matching_idx.is_none() {
                            if let Some(idx) = matching_idx {
                                state.jobs[idx].status = QueueJobStatus::Cancelled;
                            }
                            drop(state);
                            // Drop any staged temp file AFTER releasing the queue mutex.
                            drop(staged);
                            wake();
                            continue;
                        }
                        let idx = matching_idx.unwrap();
                        match staged {
                            Ok((file, size)) => {
                                state.jobs[idx].status = QueueJobStatus::Committing;
                                drop(state);
                                wake();
                                Some((file, size))
                            }
                            Err(err) => {
                                state.jobs[idx].status = QueueJobStatus::Failed(err);
                                drop(state);
                                wake();
                                None
                            }
                        }
                    };

                    if let Some((file, size)) = to_commit {
                        let persist_result = spec_copy
                            .pinned_dir
                            .persist_noclobber(file, &spec_copy.file_name);
                        let mut state = lock.lock().unwrap();
                        if let Some(idx) = state
                            .find_job(job_id)
                            .filter(|&i| state.jobs[i].attempt == attempt)
                        {
                            state.jobs[idx].status = match persist_result {
                                Ok(()) => QueueJobStatus::Completed { size, elapsed_ms },
                                Err(err) => QueueJobStatus::Failed(err),
                            };
                        }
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

    #[cfg(test)]
    pub(crate) fn enqueue(&self, spec: QueueJobSpec) -> Result<u64, String> {
        let (lock, available) = &*self.shared;
        let mut state = lock.lock().unwrap();
        if state.closed {
            return Err("render queue is shutting down".into());
        }
        if state.jobs.len() >= MAX_QUEUE_JOBS {
            return Err(format!(
                "render queue is full (max {MAX_QUEUE_JOBS} jobs); clear finished jobs first"
            ));
        }
        let id = state.next_id;
        state.next_id = state.next_id.wrapping_add(1).max(1);
        state.jobs.push(StoredJob {
            id,
            attempt: 1,
            spec,
            status: QueueJobStatus::Queued,
            cancelled: Arc::new(AtomicBool::new(false)),
        });
        state.run_order.push_back((id, 1));
        available.notify_one();
        Ok(id)
    }

    /// Atomically allocates an unused output filename inside `pinned_dir` and enqueues the job
    /// under the queue mutex so concurrent/batched enqueues can never claim the same target file.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn enqueue_unique(
        &self,
        label: String,
        pinned_dir: PinnedOutputDir,
        stem: &str,
        pack_index: Option<usize>,
        flame_name: Option<&str>,
        snapshot: Snapshot,
        width: usize,
        height: usize,
        quality: usize,
        rgba: bool,
    ) -> Result<(u64, PathBuf), String> {
        let (lock, available) = &*self.shared;
        let mut state = lock.lock().unwrap();
        if state.closed {
            return Err("render queue is shutting down".into());
        }
        if state.jobs.len() >= MAX_QUEUE_JOBS {
            return Err(format!(
                "render queue is full (max {MAX_QUEUE_JOBS} jobs); clear finished jobs first"
            ));
        }
        let reserved = state.active_reservation_keys(None);
        let file_name =
            allocate_unique_filename(&pinned_dir, stem, pack_index, flame_name, rgba, &reserved)?;
        let display = pinned_dir.display_destination(&file_name);
        let id = state.next_id;
        state.next_id = state.next_id.wrapping_add(1).max(1);
        state.jobs.push(StoredJob {
            id,
            attempt: 1,
            spec: QueueJobSpec {
                label,
                pinned_dir,
                file_name,
                snapshot,
                width,
                height,
                quality,
                rgba,
            },
            status: QueueJobStatus::Queued,
            cancelled: Arc::new(AtomicBool::new(false)),
        });
        state.run_order.push_back((id, 1));
        available.notify_one();
        Ok((id, display))
    }

    pub(crate) fn cancel_job(&self, id: u64) -> bool {
        let mut state = self.shared.0.lock().unwrap();
        let Some(idx) = state.find_job(id) else {
            return false;
        };
        match state.jobs[idx].status {
            QueueJobStatus::Queued | QueueJobStatus::Running => {
                state.jobs[idx].cancelled.store(true, Relaxed);
                state.jobs[idx].status = QueueJobStatus::Cancelled;
                state.run_order.retain(|&(qid, _)| qid != id);
                true
            }
            // Once publication has started (`Committing`) or finished, cancellation is rejected.
            QueueJobStatus::Committing
            | QueueJobStatus::Completed { .. }
            | QueueJobStatus::Cancelled
            | QueueJobStatus::Failed(_) => false,
        }
    }

    pub(crate) fn retry_job(&self, id: u64) -> Result<(), String> {
        let (lock, available) = &*self.shared;
        let mut state = lock.lock().unwrap();
        if state.closed {
            return Err("render queue is shutting down".into());
        }
        let Some(idx) = state.find_job(id) else {
            return Err("render queue job no longer exists".into());
        };
        if !state.jobs[idx].status.is_retryable() {
            return Err("job is not in a retryable state".into());
        }
        let key = state.jobs[idx].spec.reservation_key();
        let reserved = state.active_reservation_keys(Some(id));
        if reserved.contains(&key) {
            return Err(format!(
                "Cannot retry #{id}: another active queue job already targets {}",
                state.jobs[idx].spec.display_destination().display()
            ));
        }
        let next_attempt = state.jobs[idx].attempt.wrapping_add(1).max(1);
        state.jobs[idx].attempt = next_attempt;
        state.jobs[idx].cancelled = Arc::new(AtomicBool::new(false));
        state.jobs[idx].status = QueueJobStatus::Queued;
        state.run_order.push_back((id, next_attempt));
        available.notify_one();
        Ok(())
    }

    pub(crate) fn remove_job(&self, id: u64) -> bool {
        let mut state = self.shared.0.lock().unwrap();
        let Some(idx) = state.find_job(id) else {
            return false;
        };
        if matches!(state.jobs[idx].status, QueueJobStatus::Committing) {
            return false;
        }
        state.jobs[idx].cancelled.store(true, Relaxed);
        state.run_order.retain(|&(qid, _)| qid != id);
        state.jobs.remove(idx);
        true
    }

    pub(crate) fn clear_finished(&self) -> usize {
        let mut state = self.shared.0.lock().unwrap();
        let before = state.jobs.len();
        state.jobs.retain(|j| !j.status.is_finished());
        before - state.jobs.len()
    }

    pub(crate) fn jobs(&self) -> Vec<QueueJobInfo> {
        self.shared
            .0
            .lock()
            .unwrap()
            .jobs
            .iter()
            .map(StoredJob::info)
            .collect()
    }

    pub(crate) fn cancel_all(&self) {
        self.shared.0.lock().unwrap().cancel_all_active_and_queued();
    }

    pub(crate) fn has_active_jobs(&self) -> bool {
        self.shared
            .0
            .lock()
            .unwrap()
            .jobs
            .iter()
            .any(|j| j.status.is_active())
    }
}

impl Drop for RenderQueueWorker {
    fn drop(&mut self) {
        let (lock, available) = &*self.shared;
        let mut state = lock.lock().unwrap();
        state.cancel_all_active_and_queued();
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
    use rwildfire_flame_document::FlameTemplate;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Barrier;
    use std::time::Duration;

    #[test]
    fn stock_export_presets_pass_renderer_sample_cap_on_waves22() {
        let waves_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/waves22.flame");
        let xml = std::fs::read_to_string(&waves_path).unwrap();
        let snap = Snapshot::from_flame_xml(xml, &waves_path, false);
        for preset in [
            ExportPreset::Hd1080p,
            ExportPreset::Uhd4K,
            ExportPreset::Square2048,
            ExportPreset::RgbaTransparent,
        ] {
            let (w, h, q, rgba) = preset.defaults().unwrap();
            preview::validate_queue_request_fast(&snap, w, h, q, rgba).unwrap_or_else(|err| {
                panic!(
                    "preset {:?} ({w}x{h} q={q} rgba={rgba}) failed validation: {err}",
                    preset
                )
            });
        }
    }

    #[test]
    fn sanitize_filename_slug_guards_windows_reserved_device_names() {
        assert_eq!(sanitize_filename_slug("CON!"), "_CON");
        assert_eq!(sanitize_filename_slug("nul"), "_nul");
        assert_eq!(sanitize_filename_slug("com9"), "_com9");
        assert_eq!(sanitize_filename_slug("LPT1"), "_LPT1");
        assert_eq!(sanitize_filename_slug("Alpha & Beta"), "Alpha_Beta");
    }

    #[test]
    fn cancel_and_immediate_retry_of_running_job_completes_new_attempt() {
        let dir = tempfile::tempdir().unwrap();
        let pinned = PinnedOutputDir::open(dir.path()).unwrap();
        let ord = FlameTemplate::SierpinskiClassic.build();
        let path = dir.path().join("scene.flame");

        let entered_first = Arc::new(Barrier::new(2));
        let release_first = Arc::new(Barrier::new(2));
        let attempts = Arc::new(AtomicUsize::new(0));

        let ef = Arc::clone(&entered_first);
        let rf = Arc::clone(&release_first);
        let att = Arc::clone(&attempts);
        let queue = RenderQueueWorker::spawn_with_runner(
            move |spec, cancelled| {
                let n = att.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    ef.wait();
                    rf.wait();
                    assert!(cancelled.load(Relaxed));
                    return Err("cancelled".into());
                }
                let staged =
                    spec.pinned_dir
                        .stage_hires_png(&spec.file_name, [2, 2], &[255; 12], false)?;
                Ok((staged, [2, 2]))
            },
            || {},
        )
        .unwrap();

        let id = queue
            .enqueue(QueueJobSpec {
                label: "Retry race".into(),
                pinned_dir: pinned,
                file_name: "retry_race.png".into(),
                snapshot: Snapshot::new(&ord, &path),
                width: 2,
                height: 2,
                quality: 1,
                rgba: false,
            })
            .unwrap();

        entered_first.wait();
        assert!(queue.cancel_job(id));
        queue.retry_job(id).unwrap();
        release_first.wait();

        let deadline = Instant::now() + Duration::from_secs(5);
        while queue.has_active_jobs() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        let jobs = queue.jobs();
        let job = jobs.iter().find(|j| j.id == id).unwrap();
        assert!(
            matches!(job.status, QueueJobStatus::Completed { size: [2, 2], .. }),
            "retry must run to completion instead of being overwritten by stale attempt: {:?}",
            job.status
        );
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        assert!(dir.path().join("retry_race.png").is_file());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn pinned_output_dir_prevents_parent_symlink_redirection_after_enqueue() {
        let root = tempfile::tempdir().unwrap();
        let dir_a = root.path().join("dir_a");
        let dir_b = root.path().join("dir_b");
        std::fs::create_dir(&dir_a).unwrap();
        std::fs::create_dir(&dir_b).unwrap();
        let link = root.path().join("out_link");
        std::os::unix::fs::symlink(&dir_a, &link).unwrap();

        let pinned = PinnedOutputDir::open(&link).unwrap();
        // Repoint the symlink to dir_b after enqueueing.
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(&dir_b, &link).unwrap();

        let staged = pinned
            .stage_hires_png("pinned.png", [2, 2], &[128; 12], false)
            .unwrap();
        pinned.persist_noclobber(staged, "pinned.png").unwrap();

        assert!(dir_a.join("pinned.png").is_file());
        assert!(!dir_b.join("pinned.png").exists());
    }

    #[test]
    fn render_queue_executes_rgb_and_rgba_jobs_with_noclobber_cancel_and_retry() {
        let dir = tempfile::tempdir().unwrap();
        let pinned = PinnedOutputDir::open(dir.path()).unwrap();
        let ord = FlameTemplate::SierpinskiClassic.build();
        let path = dir.path().join("scene.flame");
        let queue = RenderQueueWorker::spawn(|| {}).unwrap();

        // 1. Enqueue an RGB job and an RGBA job and confirm both complete with valid PNGs.
        let out_rgb = dir.path().join("out_rgb.png");
        let out_rgba = dir.path().join("out_rgba.png");
        let id_rgb = queue
            .enqueue(QueueJobSpec {
                label: "RGB test".into(),
                pinned_dir: pinned.clone(),
                file_name: "out_rgb.png".into(),
                snapshot: Snapshot::new(&ord, &path).with_threads(2),
                width: 48,
                height: 36,
                quality: 2,
                rgba: false,
            })
            .unwrap();
        let id_rgba = queue
            .enqueue(QueueJobSpec {
                label: "RGBA test".into(),
                pinned_dir: pinned.clone(),
                file_name: "out_rgba.png".into(),
                snapshot: Snapshot::new(&ord, &path).with_threads(2),
                width: 48,
                height: 36,
                quality: 2,
                rgba: true,
            })
            .unwrap();

        let deadline = Instant::now() + Duration::from_secs(15);
        while queue.has_active_jobs() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(15));
        }
        let jobs = queue.jobs();
        let j_rgb = jobs.iter().find(|j| j.id == id_rgb).unwrap();
        let j_rgba = jobs.iter().find(|j| j.id == id_rgba).unwrap();
        assert!(matches!(
            j_rgb.status,
            QueueJobStatus::Completed { size: [48, 36], .. }
        ));
        assert!(matches!(
            j_rgba.status,
            QueueJobStatus::Completed { size: [48, 36], .. }
        ));
        let info_rgb = png::Decoder::new(std::io::Cursor::new(std::fs::read(&out_rgb).unwrap()))
            .read_info()
            .unwrap();
        assert_eq!(info_rgb.info().color_type, png::ColorType::Rgb);
        let info_rgba = png::Decoder::new(std::io::Cursor::new(std::fs::read(&out_rgba).unwrap()))
            .read_info()
            .unwrap();
        assert_eq!(info_rgba.info().color_type, png::ColorType::Rgba);

        // 2. No-clobber: re-enqueuing to an existing destination fails without overwriting bytes.
        let orig_bytes = std::fs::read(&out_rgb).unwrap();
        let id_dup = queue
            .enqueue(QueueJobSpec {
                label: "Clobber test".into(),
                pinned_dir: pinned.clone(),
                file_name: "out_rgb.png".into(),
                snapshot: Snapshot::new(&ord, &path).with_threads(1),
                width: 32,
                height: 24,
                quality: 2,
                rgba: false,
            })
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while queue.has_active_jobs() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        let jobs = queue.jobs();
        let j_dup = jobs.iter().find(|j| j.id == id_dup).unwrap();
        assert!(
            matches!(&j_dup.status, QueueJobStatus::Failed(msg) if msg.contains("Not overwritten"))
        );
        assert_eq!(std::fs::read(&out_rgb).unwrap(), orig_bytes);

        // 3. Remove the colliding file and retry -> succeeds cleanly.
        std::fs::remove_file(&out_rgb).unwrap();
        queue.retry_job(id_dup).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while queue.has_active_jobs() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        let jobs = queue.jobs();
        let j_dup = jobs.iter().find(|j| j.id == id_dup).unwrap();
        assert!(matches!(
            j_dup.status,
            QueueJobStatus::Completed { size: [32, 24], .. }
        ));
        assert!(out_rgb.is_file());

        // 4. Clear finished empties completed/failed/cancelled entries.
        assert_eq!(queue.clear_finished(), 3);
        assert!(queue.jobs().is_empty());

        // 5. Atomic unique allocation avoids collisions across back-to-back calls.
        let mut reserved = HashSet::new();
        let f0 =
            allocate_unique_filename(&pinned, "pack", Some(0), Some("Alpha!"), false, &reserved)
                .unwrap();
        reserved.insert(reservation_key(&pinned, &f0));
        let f1 =
            allocate_unique_filename(&pinned, "pack", Some(0), Some("Alpha!"), false, &reserved)
                .unwrap();
        assert_ne!(f0, f1);
        assert!(f0.contains("01_Alpha"));
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(48))]

        #[test]
        fn v4_pr4_render_queue_slug_presets_and_unique_allocation_properties(
            raw_stem in "[A-Za-z0-9 _!@#./\\\\-]{0,60}",
            raw_name in proptest::option::of("[A-Za-z0-9 _!@#./\\\\-]{0,50}"),
            pack_idx in proptest::option::of(0usize..16),
            rgba in proptest::prelude::any::<bool>(),
            reserved_prefix_count in 0usize..5,
            reserved_dev in proptest::sample::select(vec![
                "CON", "con", "PRN!", "aux.", "NUL", "COM1", "com9", "LPT1", "lpt9"
            ]),
        ) {
            // 1. Filename slug is strictly portable ASCII (<= 41 chars) and never a bare
            //    Windows reserved device name.
            let slug = sanitize_filename_slug(&raw_stem);
            proptest::prop_assert!(slug.len() <= 41);
            proptest::prop_assert!(slug.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'));
            proptest::prop_assert!(!slug.ends_with('_'));
            proptest::prop_assert!(!is_windows_reserved_device_name(&slug));

            let dev_slug = sanitize_filename_slug(reserved_dev);
            proptest::prop_assert!(!is_windows_reserved_device_name(&dev_slug));
            proptest::prop_assert!(dev_slug.starts_with('_'));

            // 2. All non-Custom stock presets satisfy renderer bounds & fast validation on ordinary flames.
            let ord_doc = FlameTemplate::SierpinskiClassic.build();
            let ord_snap = Snapshot::new(&ord_doc, Path::new("preset.flame"));
            for preset in ExportPreset::ALL {
                if let Some((w, h, q, p_rgba)) = preset.defaults() {
                    proptest::prop_assert!((1..=MAX_HIRES_EDGE).contains(&w));
                    proptest::prop_assert!((1..=MAX_HIRES_EDGE).contains(&h));
                    proptest::prop_assert!(q >= 1);
                    proptest::prop_assert!(
                        preview::validate_queue_request_fast(&ord_snap, w, h, q, p_rgba).is_ok()
                    );
                }
            }

            // 3. Exact expected basename & collision fallback checks (including RGB counterexample
            //    `foo_rgba` which legitimately produces `foo_rgba.png` without `_rgba` duplication).
            let dir = tempfile::tempdir().unwrap();
            let pinned = PinnedOutputDir::open(dir.path()).unwrap();
            let empty_res = HashSet::new();
            let rgb_counter = allocate_unique_filename(&pinned, "foo_rgba", None, None, false, &empty_res).unwrap();
            proptest::prop_assert_eq!(rgb_counter.as_str(), "foo_rgba.png");
            let rgba_counter = allocate_unique_filename(&pinned, "foo_rgba", None, None, true, &empty_res).unwrap();
            proptest::prop_assert_eq!(rgba_counter.as_str(), "foo_rgba_rgba.png");

            // On Windows, reserving lowercase key independently must force mixed-case allocation to `_2.png`.
            #[cfg(target_os = "windows")]
            {
                let mut win_res = HashSet::new();
                win_res.insert((pinned.canonical_path().to_path_buf(), "mixedcase.png".to_owned()));
                let win_out = allocate_unique_filename(&pinned, "MixedCase", None, None, false, &win_res).unwrap();
                proptest::prop_assert_eq!(win_out.as_str(), "MixedCase_2.png");
            }

            // 4. General unique allocation across arbitrary stems/names/indices/collisions matches
            //    independent expected stem + suffix model and never collides with disk or `reserved`.
            let base = if slug.is_empty() { "flame".to_owned() } else { slug };
            let name_slug = raw_name
                .as_deref()
                .map(sanitize_filename_slug)
                .filter(|s| !s.is_empty());
            let suffix = if rgba { "_rgba" } else { "" };
            let expected_stem = match (pack_idx, name_slug) {
                (Some(idx), Some(ns)) => format!("{base}_{:02}_{ns}{suffix}", idx + 1),
                (Some(idx), None) => format!("{base}_{:02}{suffix}", idx + 1),
                (None, Some(ns)) if ns != base => format!("{base}_{ns}{suffix}"),
                (None, _) => format!("{base}{suffix}"),
            };
            let mut reserved = HashSet::new();
            let mut allocated = Vec::new();
            for step in 0..=reserved_prefix_count {
                let fname = allocate_unique_filename(
                    &pinned,
                    &raw_stem,
                    pack_idx,
                    raw_name.as_deref(),
                    rgba,
                    &reserved,
                )
                .unwrap();
                let expected_name = if step == 0 {
                    format!("{expected_stem}.png")
                } else {
                    format!("{expected_stem}_{}.png", step + 1)
                };
                proptest::prop_assert_eq!(fname.as_str(), expected_name.as_str());
                let key = reservation_key(&pinned, &fname);
                proptest::prop_assert!(!reserved.contains(&key));
                if step == 0 {
                    std::fs::write(dir.path().join(&fname), b"x").unwrap();
                } else {
                    reserved.insert(key);
                }
                allocated.push(fname);
            }
            let unique_count: HashSet<&String> = allocated.iter().collect();
            proptest::prop_assert_eq!(unique_count.len(), allocated.len());
        }
    }
}
