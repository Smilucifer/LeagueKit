//! Share one model session. A title can start as soon as the current body batch finishes.
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};

pub(super) struct PrioritySession<T> {
    session: Mutex<T>,
    waiting_titles: AtomicUsize,
    titles_ready: Condvar,
}

impl<T> PrioritySession<T> {
    pub(super) fn new(session: T) -> Self {
        Self {
            session: Mutex::new(session),
            waiting_titles: AtomicUsize::new(0),
            titles_ready: Condvar::new(),
        }
    }

    pub(super) fn lock_title(&self) -> Result<MutexGuard<'_, T>, String> {
        self.waiting_titles.fetch_add(1, Ordering::SeqCst);
        let guard = self.session.lock();
        // Notify while holding the same mutex used by wait_while. The last
        // waiting title now owns the session, so bodies can queue behind it.
        if self.waiting_titles.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.titles_ready.notify_all();
        }
        guard.map_err(|_| "ORT Session 锁异常".to_string())
    }

    pub(super) fn lock_body(&self, cancelled: &AtomicBool) -> Result<MutexGuard<'_, T>, String> {
        let guard = self.session.lock().map_err(|_| "ORT Session 锁异常")?;
        let guard = self
            .titles_ready
            .wait_while(guard, |_| {
                self.waiting_titles.load(Ordering::SeqCst) != 0
                    && !cancelled.load(Ordering::Acquire)
            })
            .map_err(|_| "ORT Session 锁异常")?;
        // The watcher may have gone away while a title was running.
        check_cancelled(cancelled)?;
        Ok(guard)
    }
}

fn check_cancelled(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::Acquire) {
        return Err("奖励正文识别已取消".into());
    }
    Ok(())
}

pub(super) fn body_batches<T, U>(
    items: &[T],
    limit: usize,
    cancelled: &AtomicBool,
    mut infer: impl FnMut(&[T]) -> Result<Vec<U>, String>,
) -> Result<Vec<U>, String> {
    let mut results = Vec::with_capacity(items.len());
    for batch in items.chunks(limit) {
        check_cancelled(cancelled)?;
        results.extend(infer(batch)?);
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn pending_title_precedes_the_next_body_batch() {
        let session = PrioritySession::new(Vec::new());
        let cancelled = AtomicBool::new(false);
        let first = session.lock_body(&cancelled).unwrap();
        std::thread::scope(|s| {
            s.spawn(|| session.lock_body(&cancelled).unwrap().push("body"));
            s.spawn(|| session.lock_title().unwrap().push("title"));
            let limit = Instant::now() + Duration::from_secs(5);
            while session.waiting_titles.load(Ordering::SeqCst) == 0 {
                assert!(Instant::now() < limit);
                std::thread::yield_now();
            }
            drop(first);
        });
        assert_eq!(*session.lock_title().unwrap(), ["title", "body"]);
    }

    #[test]
    fn cancellation_between_batches_stops_the_next_run() {
        let cancelled = AtomicBool::new(false);
        let mut calls = Vec::new();
        let result = body_batches(&[1, 2, 3, 4, 5], 2, &cancelled, |chunk| {
            calls.push(chunk.to_vec());
            cancelled.store(true, Ordering::Release);
            Ok(chunk.to_vec())
        });
        assert!(result.is_err());
        assert_eq!(calls, [vec![1, 2]]);
        assert!(PrioritySession::new(()).lock_body(&cancelled).is_err());
    }

    #[test]
    fn body_batches_preserve_order_including_a_short_final_batch() {
        let cancelled = AtomicBool::new(false);
        let mut calls = Vec::new();
        let result = body_batches(&[1, 2, 3, 4, 5], 2, &cancelled, |chunk| {
            calls.push(chunk.len());
            Ok(chunk.to_vec())
        });
        assert_eq!(result.unwrap(), [1, 2, 3, 4, 5]);
        assert_eq!(calls, [2, 2, 1]);
    }
}
