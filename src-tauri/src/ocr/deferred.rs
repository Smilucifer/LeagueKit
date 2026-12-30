//! The watcher publishes titles first. Check each card independently when
//! background body inference finishes so one flickering slot cannot starve
//! another. A single capture supplies both title and body evidence.
use super::capture::capture_bgra_rects_same_frame;
use super::geometry::{augment_bonus_crop_rects, augment_crop_rects, augment_crop_rects_4};
use super::pipeline::recognize_bonus_rects_paddle;
use super::StripFingerprint;
use crate::overlay::ScreenRect;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use tokio::task::JoinHandle;

#[derive(Default)]
struct Slot {
    id: Option<u32>,
    last_seen: Option<u32>,
    revision: u64,
    attempts: u8,
    retry_after: Option<Instant>,
}

#[derive(Clone, Copy)]
struct Target {
    index: usize,
    revision: u64,
}

struct Pending {
    targets: Vec<Target>,
    cancelled: Arc<AtomicBool>,
    task: JoinHandle<Result<Vec<String>, String>>,
}

#[derive(Default)]
pub(crate) struct BonusReader {
    rect: Option<ScreenRect>,
    fingerprint: Option<StripFingerprint>,
    slots: Vec<Slot>,
    revision: u64,
    texts: Vec<String>,
    pending: Option<Pending>,
}

impl BonusReader {
    pub fn texts(&self) -> &[String] {
        &self.texts
    }

    fn current(&self, target: &Target) -> bool {
        self.slots
            .get(target.index)
            .is_some_and(|s| s.id.is_some() && s.revision == target.revision)
    }

    fn cancel_if_obsolete(&self) {
        if let Some(job) = &self.pending {
            if !job.targets.iter().any(|target| self.current(target)) {
                job.cancelled.store(true, Ordering::Release);
            }
        }
    }

    pub fn invalidate_slot(&mut self, index: usize) {
        if let Some(slot) = self.slots.get_mut(index) {
            self.revision += 1;
            *slot = Slot {
                revision: self.revision,
                ..Default::default()
            };
            self.texts[index].clear();
            self.cancel_if_obsolete();
        }
    }

    pub fn observe(&mut self, rect: ScreenRect, fp: StripFingerprint, ids: &[Option<u32>]) -> bool {
        self.observe_at(rect, fp, ids, Instant::now())
    }

    fn observe_at(
        &mut self,
        rect: ScreenRect,
        fp: StripFingerprint,
        ids: &[Option<u32>],
        now: Instant,
    ) -> bool {
        let layout_changed = self.rect != Some(rect) || self.slots.len() != ids.len();
        let mut cleared = false;
        if layout_changed {
            cleared = self.texts.iter().any(|text| !text.is_empty());
            self.slots.clear();
            self.slots.resize_with(ids.len(), Slot::default);
            self.texts = vec![String::new(); ids.len()];
        }
        for (i, &id) in ids.iter().enumerate() {
            let slot = &mut self.slots[i];
            if !layout_changed
                && id == slot.id
                && (id.is_none()
                    || self
                        .fingerprint
                        .is_some_and(|prev| prev.slot_similar(&fp, i)))
            {
                continue;
            }
            self.revision += 1;
            cleared |= !self.texts[i].is_empty();
            self.texts[i].clear();
            slot.revision = self.revision;
            slot.id = id;
            // After an interruption allow one more read only if the slot
            // stays stable. Repeated changes keep moving this deadline out.
            if let Some(visible) = id {
                if slot.last_seen == Some(visible) && slot.attempts > 0 {
                    slot.attempts = 1;
                    slot.retry_after = Some(now + Duration::from_millis(1500));
                } else if slot.last_seen.is_some() {
                    slot.attempts = 0;
                    slot.retry_after = Some(now + Duration::from_millis(500));
                }
                slot.last_seen = Some(visible);
            }
        }
        self.rect = Some(rect);
        self.fingerprint = Some(fp);
        self.cancel_if_obsolete();
        cleared
    }

    pub fn ready(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|job| job.task.is_finished())
    }

    pub async fn collect(&mut self) -> bool {
        if !self.ready() {
            return false;
        }
        let Some(job) = self.pending.take() else {
            return false;
        };
        match job.task.await {
            Ok(Ok(texts)) => self.accept(&job.targets, texts),
            Ok(Err(err)) => {
                if !job.cancelled.load(Ordering::Acquire) {
                    tracing::debug!("Bonus OCR skipped: {err}");
                }
                false
            }
            Err(err) => {
                tracing::warn!("Bonus OCR worker failed: {err}");
                false
            }
        }
    }

    fn accept(&mut self, targets: &[Target], texts: Vec<String>) -> bool {
        if targets.len() != texts.len() {
            return false;
        }
        let mut changed = false;
        for (target, text) in targets.iter().zip(texts) {
            if self.current(target) && !text.trim().is_empty() {
                self.slots[target.index].attempts = 0;
                self.texts[target.index] = text;
                changed = true;
            }
        }
        changed
    }

    fn reserve(&mut self, now: Instant) -> Vec<Target> {
        let mut targets = Vec::new();
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if slot.id.is_none()
                || !self.texts[index].is_empty()
                || slot.attempts >= 2
                || slot.retry_after.is_some_and(|until| now < until)
            {
                continue;
            }
            slot.attempts += 1;
            slot.retry_after = Some(now + Duration::from_millis(400));
            targets.push(Target {
                index,
                revision: slot.revision,
            });
        }
        targets
    }

    pub fn start(&mut self) {
        let (Some(rect), Some(expected)) = (self.rect, self.fingerprint) else {
            return;
        };
        if self.pending.is_some() {
            return;
        }
        let targets = self.reserve(Instant::now());
        if targets.is_empty() {
            return;
        }
        let count = self.slots.len();
        let slots: Vec<usize> = targets.iter().map(|target| target.index).collect();
        let cancelled = Arc::<AtomicBool>::default();
        let flag = Arc::clone(&cancelled);
        self.pending = Some(Pending {
            targets,
            cancelled,
            task: tokio::task::spawn_blocking(move || {
                read_frame(rect, expected, count, &slots, &flag)
            }),
        });
    }
}

fn read_frame(
    rect: ScreenRect,
    expected: StripFingerprint,
    count: usize,
    slots: &[usize],
    cancelled: &AtomicBool,
) -> Result<Vec<String>, String> {
    if cancelled.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    let _priority = super::BgThreadPriorityGuard::enter();
    let mut regions = match count {
        3 => augment_crop_rects(rect).to_vec(),
        4 => augment_crop_rects_4(rect).to_vec(),
        _ => return Err("Invalid bonus layout".into()),
    };
    let bodies = augment_bonus_crop_rects(rect, count);
    regions.extend(slots.iter().map(|&i| bodies[i]));
    let mut images = capture_bgra_rects_same_frame(&regions)?;
    if images.len() != regions.len() {
        return Err("Incomplete bonus capture".into());
    }
    let bodies = images.split_off(count);
    let current = StripFingerprint::from_crops(&images);
    let mut verified = Vec::new();
    let mut positions = Vec::new();
    for (pos, (image, &slot)) in bodies.into_iter().zip(slots).enumerate() {
        if expected.slot_similar(&current, slot) {
            verified.push(image);
            positions.push(pos);
        }
    }
    let mut texts = vec![String::new(); slots.len()];
    if !verified.is_empty() {
        let lines = recognize_bonus_rects_paddle(&verified, cancelled)?;
        if lines.len() != positions.len() {
            return Err("Incomplete bonus batch".into());
        }
        for (pos, text) in positions.into_iter().zip(lines) {
            texts[pos] = text;
        }
    }
    Ok(texts)
}

impl Drop for BonusReader {
    fn drop(&mut self) {
        if let Some(job) = self.pending.take() {
            job.cancelled.store(true, Ordering::Release);
            job.task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::BgraImage;

    fn frame() -> (ScreenRect, StripFingerprint) {
        let img = BgraImage {
            width: 30,
            height: 20,
            data: vec![100; 30 * 20 * 4],
        };
        (
            ScreenRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            StripFingerprint::from_crops(&vec![img; 3]),
        )
    }

    #[test]
    fn a_stable_card_recovers_after_repeated_misses_and_successes() {
        let (rect, fp) = frame();
        let mut r = BonusReader::default();
        let now = Instant::now();
        for n in 0..4 {
            r.observe(rect, fp, &[Some(1), None, None]);
            let targets = r.reserve(now + Duration::from_secs(n * 3));
            assert_eq!(targets.len(), 1);
            assert!(r.accept(&targets, vec!["500金币".into()]));
            r.observe(rect, fp, &[None, None, None]);
        }
    }

    #[test]
    fn stable_rewards_survive_a_flickering_neighbor_and_retries_are_bounded() {
        let mut r = BonusReader::default();
        let (rect, fp) = frame();
        let ids = [Some(1), Some(2), Some(3)];
        let partial = [Some(1), Some(2), None];
        let now = Instant::now();
        r.observe(rect, fp, &ids);
        let requested = r.reserve(now);
        assert_eq!(requested.len(), 3);
        r.observe(rect, fp, &partial);
        assert!(r.accept(
            &requested,
            vec!["500金币".into(), "a".into(), "wrong".into()]
        ));
        assert_eq!(r.texts(), ["500金币", "a", ""]);
        let mut more = 0;
        for n in 1..=12 {
            let frame = if n % 2 == 1 { &ids } else { &partial };
            let at = now + Duration::from_millis(400 * n);
            r.observe_at(rect, fp, frame, at);
            more += r.reserve(at).len();
        }
        assert_eq!(more, 0);
        let stable = now + Duration::from_secs(6);
        r.observe_at(rect, fp, &ids, stable);
        let recovered = r.reserve(stable + Duration::from_secs(2));
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].index, 2);
        assert!(r.reserve(stable + Duration::from_secs(5)).is_empty());
        assert_eq!(r.texts(), ["500金币", "a", ""]);
    }

    #[test]
    fn late_body_after_reroll_or_layout_change_is_discarded() {
        let mut r = BonusReader::default();
        let (rect, fp) = frame();
        let ids = [Some(1), Some(2), Some(3)];
        let now = Instant::now();
        r.observe(rect, fp, &ids);
        let initial = r.reserve(now);
        r.observe(rect, fp, &[Some(1), Some(4), Some(3)]);
        r.observe(rect, fp, &ids);
        assert!(r.accept(&initial, vec!["a".into(), "b".into(), "c".into()]));
        assert_eq!(r.texts(), ["a", "", "c"]);
        let fresh = r.reserve(now + Duration::from_secs(1));
        assert_eq!(fresh.len(), 1);
        assert_eq!(fresh[0].index, 1);
        assert!(r.observe(ScreenRect { x: 50, ..rect }, fp, &ids));
        assert!(!r.accept(&fresh, vec!["wrong".into()]));
        assert_eq!(r.texts(), ["", "", ""]);
        let same_ids = r.reserve(now);
        r.invalidate_slot(0);
        r.observe(ScreenRect { x: 50, ..rect }, fp, &ids);
        assert!(!r.accept(&same_ids[..1], vec!["old".into()]));
    }

    #[tokio::test]
    async fn pending_body_never_blocks_and_cancellation_is_per_job() {
        let mut r = BonusReader::default();
        let (rect, fp) = frame();
        let ids = [Some(1), Some(2), Some(3)];
        r.observe(rect, fp, &ids);
        let targets = r.reserve(Instant::now());
        let (send, wait) = tokio::sync::oneshot::channel();
        let cancelled = Arc::<AtomicBool>::default();
        r.pending = Some(Pending {
            targets,
            cancelled: cancelled.clone(),
            task: tokio::spawn(async move { wait.await.unwrap() }),
        });
        assert!(!r.collect().await);
        r.invalidate_slot(0);
        assert!(!cancelled.load(Ordering::Acquire));
        send.send(Ok(vec!["old".into(), "bonus".into(), "".into()]))
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while !r.ready() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(r.collect().await);
        assert_eq!(r.texts(), ["", "bonus", ""]);
        assert!(!r.collect().await);
        r.observe(rect, fp, &ids);
        r.pending = Some(Pending {
            targets: r.reserve(Instant::now() + Duration::from_secs(1)),
            cancelled: cancelled.clone(),
            task: tokio::spawn(std::future::pending()),
        });
        r.invalidate_slot(0);
        r.invalidate_slot(2);
        assert!(cancelled.load(Ordering::Acquire));
    }
}
