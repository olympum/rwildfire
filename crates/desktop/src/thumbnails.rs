// SPDX-License-Identifier: GPL-3.0-or-later
//! Asynchronous, cancellable low-quality thumbnail generator and bounded LRU cache
//! for multi-flame `.flame` pack galleries.

use crate::preview::{self, Frame, Snapshot};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

/// Maximum number of decoded thumbnails kept in the bounded LRU cache.
pub(crate) const MAX_THUMBNAIL_CACHE_ENTRIES: usize = 64;

/// Deterministic content-addressed key for a pack flame thumbnail.
/// Hashes raw XML, inherited pack namespaces, document directory identity, CPU no-denoising
/// flag, and optional backdrop file freshness stamp with zero heap allocations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ThumbnailKey {
    hash_a: u64,
    hash_b: u64,
    xml_len: usize,
    cpu_no_denoising: bool,
}

impl ThumbnailKey {
    fn feed(ha: &mut u64, hb: &mut u64, bytes: &[u8]) {
        const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
        for &b in bytes {
            *ha ^= u64::from(b);
            *ha = ha.wrapping_mul(FNV_PRIME);
        }
        for &b in bytes.iter().rev() {
            *hb ^= u64::from(b);
            *hb = hb.wrapping_mul(FNV_PRIME);
        }
        // Domain separator after each field.
        *ha ^= 0xff;
        *ha = ha.wrapping_mul(FNV_PRIME);
        *hb ^= 0xee;
        *hb = hb.wrapping_mul(FNV_PRIME);
    }

    pub(crate) fn from_flame_parts(
        raw_xml: &str,
        namespaces: &[(String, String)],
        doc_dir: &Path,
        cpu_no_denoising: bool,
        backdrop_stamp: Option<(u64, i64, u32)>,
    ) -> Self {
        let mut ha: u64 = 0xcbf2_9ce4_8422_2325;
        let mut hb: u64 = 0x8422_2325_cbf2_9ce4;
        Self::feed(&mut ha, &mut hb, raw_xml.as_bytes());
        for (prefix, uri) in namespaces {
            Self::feed(&mut ha, &mut hb, prefix.as_bytes());
            Self::feed(&mut ha, &mut hb, uri.as_bytes());
        }
        Self::feed(&mut ha, &mut hb, doc_dir.as_os_str().as_encoded_bytes());
        if let Some((len, secs, nanos)) = backdrop_stamp {
            Self::feed(&mut ha, &mut hb, &[1]);
            Self::feed(&mut ha, &mut hb, &len.to_le_bytes());
            Self::feed(&mut ha, &mut hb, &secs.to_le_bytes());
            Self::feed(&mut ha, &mut hb, &nanos.to_le_bytes());
        } else {
            Self::feed(&mut ha, &mut hb, &[0]);
        }
        Self {
            hash_a: ha,
            hash_b: hb,
            xml_len: raw_xml.len(),
            cpu_no_denoising,
        }
    }

    #[cfg(test)]
    pub(crate) fn from_xml(xml: &str, cpu_no_denoising: bool) -> Self {
        Self::from_flame_parts(xml, &[], Path::new("."), cpu_no_denoising, None)
    }
}

pub(crate) enum ThumbnailEntry {
    Ready,
    Failed(String),
}

/// Bounded LRU cache of rendered pack thumbnails keyed by [`ThumbnailKey`].
pub(crate) struct ThumbnailCache {
    capacity: usize,
    entries: HashMap<ThumbnailKey, ThumbnailEntry>,
    /// Oldest key at front, most-recently-used key at back.
    order: VecDeque<ThumbnailKey>,
    /// Keys currently queued or rendering on the background worker.
    in_flight: HashSet<ThumbnailKey>,
}

impl Default for ThumbnailCache {
    fn default() -> Self {
        Self::with_capacity(MAX_THUMBNAIL_CACHE_ENTRIES)
    }
}

impl ThumbnailCache {
    pub(crate) fn with_capacity(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: HashMap::new(),
            order: VecDeque::new(),
            in_flight: HashSet::new(),
        }
    }

    pub(crate) fn get(&mut self, key: ThumbnailKey) -> Option<&ThumbnailEntry> {
        if !self.entries.contains_key(&key) {
            return None;
        }
        self.touch(key);
        self.entries.get(&key)
    }

    pub(crate) fn peek(&self, key: ThumbnailKey) -> Option<&ThumbnailEntry> {
        self.entries.get(&key)
    }

    pub(crate) fn is_in_flight(&self, key: ThumbnailKey) -> bool {
        self.in_flight.contains(&key)
    }

    pub(crate) fn mark_in_flight(&mut self, key: ThumbnailKey) -> bool {
        if self.entries.contains_key(&key) {
            self.touch(key);
            return false;
        }
        self.in_flight.insert(key)
    }

    pub(crate) fn clear_in_flight(&mut self) {
        self.in_flight.clear();
    }

    /// Retains only in-flight markers for keys still present in `active_keys`.
    pub(crate) fn retain_in_flight(&mut self, active_keys: &HashSet<ThumbnailKey>) {
        self.in_flight.retain(|k| active_keys.contains(k));
    }

    /// Inserts a completed render outcome, evicting the least-recently-used entry if full.
    /// Returns any evicted key so the caller can drop its corresponding GPU texture handle.
    pub(crate) fn insert(
        &mut self,
        key: ThumbnailKey,
        entry: ThumbnailEntry,
    ) -> Option<ThumbnailKey> {
        self.in_flight.remove(&key);
        if let std::collections::hash_map::Entry::Occupied(mut entry_slot) = self.entries.entry(key)
        {
            entry_slot.insert(entry);
            self.touch(key);
            return None;
        }
        let evicted = if self.entries.len() >= self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
                Some(oldest)
            } else {
                None
            }
        } else {
            None
        };
        self.entries.insert(key, entry);
        self.order.push_back(key);
        evicted
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    fn touch(&mut self, key: ThumbnailKey) {
        if let Some(pos) = self.order.iter().position(|&k| k == key) {
            self.order.remove(pos);
            self.order.push_back(key);
        }
    }
}

struct ThumbnailJob {
    key: ThumbnailKey,
    snapshot: Snapshot,
    cancelled: Arc<AtomicBool>,
}

#[derive(Default)]
struct ThumbnailMailbox {
    pending: VecDeque<ThumbnailJob>,
    active: Option<(ThumbnailKey, Arc<AtomicBool>)>,
    completed: Vec<(ThumbnailKey, Result<Frame, String>)>,
    closed: bool,
}

impl ThumbnailMailbox {
    fn cancel_all(&mut self) {
        if let Some((_, flag)) = self.active.take() {
            flag.store(true, Relaxed);
        }
        for job in self.pending.drain(..) {
            job.cancelled.store(true, Relaxed);
        }
        self.completed.clear();
    }

    /// Cancels queued/active jobs whose keys are not in `keep_keys` (stale after edit/reorder).
    fn cancel_stale(&mut self, keep_keys: &HashSet<ThumbnailKey>) {
        if let Some((key, flag)) = &self.active {
            if !keep_keys.contains(key) {
                flag.store(true, Relaxed);
            }
        }
        self.pending.retain(|job| {
            let keep = keep_keys.contains(&job.key);
            if !keep {
                job.cancelled.store(true, Relaxed);
            }
            keep
        });
        self.completed.retain(|(k, _)| keep_keys.contains(k));
    }
}

/// Dedicated background worker rendering low-quality thumbnails for multi-flame packs.
pub(crate) struct ThumbnailWorker {
    shared: Arc<(Mutex<ThumbnailMailbox>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl ThumbnailWorker {
    pub(crate) fn spawn(wake: impl Fn() + Send + 'static) -> io::Result<Self> {
        Self::spawn_with_renderer(preview::render_thumbnail, wake)
    }

    pub(crate) fn spawn_with_renderer(
        renderer: impl Fn(&Snapshot, &AtomicBool) -> Result<Frame, String> + Send + 'static,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::new((Mutex::new(ThumbnailMailbox::default()), Condvar::new()));
        let worker = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("flame-pack-thumbnails".into())
            .spawn(move || {
                let (lock, available) = &*worker;
                loop {
                    let job = {
                        let state = lock.lock().unwrap();
                        let mut state = available
                            .wait_while(state, |s| !s.closed && s.pending.is_empty())
                            .unwrap();
                        if state.closed {
                            break;
                        }
                        let Some(job) = state.pending.pop_front() else {
                            continue;
                        };
                        state.active = Some((job.key, Arc::clone(&job.cancelled)));
                        job
                    };
                    if job.cancelled.load(Relaxed) {
                        let mut state = lock.lock().unwrap();
                        if state
                            .active
                            .as_ref()
                            .is_some_and(|(_, flag)| Arc::ptr_eq(flag, &job.cancelled))
                        {
                            state.active = None;
                        }
                        continue;
                    }
                    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        renderer(&job.snapshot, &job.cancelled)
                    }))
                    .unwrap_or_else(|_| Err("thumbnail render panicked".into()));
                    let mut state = lock.lock().unwrap();
                    if state
                        .active
                        .as_ref()
                        .is_some_and(|(_, flag)| Arc::ptr_eq(flag, &job.cancelled))
                    {
                        state.active = None;
                    }
                    if job.cancelled.load(Relaxed) {
                        continue;
                    }
                    state.completed.push((job.key, outcome));
                    drop(state);
                    wake();
                }
            })?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    /// Enqueues a thumbnail job unless an uncancelled active or pending job for `key`
    /// already exists. Returns `true` if `key` is now in flight on the worker, or `false`
    /// if the worker is shutting down.
    pub(crate) fn enqueue(&self, key: ThumbnailKey, snapshot: Snapshot) -> bool {
        let (lock, available) = &*self.shared;
        let mut state = lock.lock().unwrap();
        if state.closed {
            return false;
        }
        let active_live = state
            .active
            .as_ref()
            .is_some_and(|(k, flag)| *k == key && !flag.load(Relaxed));
        let pending_live = state
            .pending
            .iter()
            .any(|j| j.key == key && !j.cancelled.load(Relaxed));
        if active_live || pending_live {
            return true;
        }
        state.pending.push_back(ThumbnailJob {
            key,
            snapshot,
            cancelled: Arc::new(AtomicBool::new(false)),
        });
        available.notify_one();
        true
    }

    pub(crate) fn cancel_all(&self) {
        self.shared.0.lock().unwrap().cancel_all();
    }

    pub(crate) fn cancel_stale(&self, keep_keys: &HashSet<ThumbnailKey>) {
        self.shared.0.lock().unwrap().cancel_stale(keep_keys);
    }

    pub(crate) fn drain_completed(&self) -> Vec<(ThumbnailKey, Result<Frame, String>)> {
        std::mem::take(&mut self.shared.0.lock().unwrap().completed)
    }
}

impl Drop for ThumbnailWorker {
    fn drop(&mut self) {
        let (lock, available) = &*self.shared;
        let mut state = lock.lock().unwrap();
        state.cancel_all();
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

    #[test]
    fn lru_cache_evicts_least_recently_used_and_keys_invalidate_on_edit() {
        let k1 = ThumbnailKey::from_xml("<flame name=\"a\"/>", false);
        let k2 = ThumbnailKey::from_xml("<flame name=\"b\"/>", false);
        let k3 = ThumbnailKey::from_xml("<flame name=\"c\"/>", false);
        let k1_nd = ThumbnailKey::from_xml("<flame name=\"a\"/>", true);
        assert_ne!(k1, k2);
        assert_ne!(k1, k1_nd);

        let mut cache = ThumbnailCache::with_capacity(2);
        assert_eq!(cache.insert(k1, ThumbnailEntry::Ready), None);
        assert_eq!(cache.insert(k2, ThumbnailEntry::Ready), None);
        // Touch k1 so k2 becomes least recently used.
        assert!(cache.get(k1).is_some());
        assert_eq!(cache.insert(k3, ThumbnailEntry::Ready), Some(k2));
        assert_eq!(cache.len(), 2);
        assert!(matches!(cache.peek(k1), Some(ThumbnailEntry::Ready)));
        assert!(cache.peek(k2).is_none());
        assert!(matches!(cache.peek(k3), Some(ThumbnailEntry::Ready)));
    }

    #[test]
    fn cancelling_active_thumbnail_and_re_enqueueing_same_key_completes_replacement() {
        use crate::preview::PreviewStage;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Barrier;
        use std::time::{Duration, Instant};

        let entered_first = Arc::new(Barrier::new(2));
        let release_first = Arc::new(Barrier::new(2));
        let calls = Arc::new(AtomicUsize::new(0));

        let ef = Arc::clone(&entered_first);
        let rf = Arc::clone(&release_first);
        let c = Arc::clone(&calls);
        let worker = ThumbnailWorker::spawn_with_renderer(
            move |_snap, cancelled| {
                let n = c.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    ef.wait();
                    rf.wait();
                    assert!(cancelled.load(Relaxed));
                    return Err("cancelled".into());
                }
                Ok(Frame {
                    size: [4, 4],
                    rgb: vec![42; 48],
                    stage: PreviewStage::Draft,
                })
            },
            || {},
        )
        .unwrap();

        let key_a = ThumbnailKey::from_xml("<flame name=\"A\"/>", false);
        let snap_a =
            Snapshot::from_flame_xml("<flame name=\"A\"/>".into(), Path::new("a.flame"), false);
        assert!(worker.enqueue(key_a, snap_a.clone_snapshot()));
        entered_first.wait();

        // Simulate edit cancelling key_a, then immediate undo re-enqueueing key_a while old run is active.
        worker.cancel_stale(&HashSet::new());
        assert!(worker.enqueue(key_a, snap_a));
        release_first.wait();

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut got = Vec::new();
        while got.is_empty() && Instant::now() < deadline {
            got = worker.drain_completed();
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, key_a);
        assert!(got[0].1.is_ok());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn thumbnail_key_distinguishes_doc_dir_namespaces_and_backdrop_stamp() {
        let xml = "<flame background_image=\"bg.png\"/>";
        let k_dir1 =
            ThumbnailKey::from_flame_parts(xml, &[], Path::new("/a"), false, Some((10, 1, 0)));
        let k_dir2 =
            ThumbnailKey::from_flame_parts(xml, &[], Path::new("/b"), false, Some((10, 1, 0)));
        let k_mtime =
            ThumbnailKey::from_flame_parts(xml, &[], Path::new("/a"), false, Some((10, 2, 0)));
        let k_ns = ThumbnailKey::from_flame_parts(
            xml,
            &[("ext".into(), "https://example.invalid/1".into())],
            Path::new("/a"),
            false,
            Some((10, 1, 0)),
        );
        assert_ne!(k_dir1, k_dir2);
        assert_ne!(k_dir1, k_mtime);
        assert_ne!(k_dir1, k_ns);
    }
}
