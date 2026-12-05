//! Wall-clock port. Milliseconds since the Unix epoch, as the runtime already uses.
//!
//! Production reads the system clock. A test installs a [`ManualClock`] for the
//! current thread with [`with_clock`]; every `now_ms()` call on that thread then
//! sees it, so lease expiry and recurrence can be exercised without sleeping.

use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
    }
}

/// A clock that only moves when told to.
#[derive(Debug, Default)]
pub struct ManualClock(AtomicU64);

impl ManualClock {
    pub fn new(start_ms: u64) -> Self {
        Self(AtomicU64::new(start_ms))
    }
    pub fn set(&self, ms: u64) {
        self.0.store(ms, Ordering::SeqCst);
    }
    pub fn advance(&self, ms: u64) {
        self.0.fetch_add(ms, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

thread_local! {
    static OVERRIDE: RefCell<Option<Arc<dyn Clock>>> = const { RefCell::new(None) };
}

/// Current time in milliseconds: the thread's installed clock, else the system clock.
pub fn now_ms() -> u64 {
    OVERRIDE.with(|o| match o.borrow().as_ref() {
        Some(clock) => clock.now_ms(),
        None => SystemClock.now_ms(),
    })
}

/// Runs `f` with `clock` installed for this thread, restoring the previous one
/// afterwards, also on panic.
pub fn with_clock<R>(clock: Arc<dyn Clock>, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<Arc<dyn Clock>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            OVERRIDE.with(|o| *o.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(OVERRIDE.with(|o| o.borrow_mut().replace(clock)));
    f()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_clock_is_after_2020_and_non_decreasing() {
        let a = now_ms();
        let b = now_ms();
        assert!(a > 1_577_836_800_000 && b >= a);
    }

    #[test]
    fn manual_clock_moves_only_when_told_and_is_scoped_to_the_closure() {
        let clock = Arc::new(ManualClock::new(1_000));
        with_clock(clock.clone(), || {
            assert_eq!(now_ms(), 1_000);
            clock.advance(250);
            assert_eq!(now_ms(), 1_250);
            clock.set(9);
            assert_eq!(now_ms(), 9);
        });
        assert!(now_ms() > 1_577_836_800_000, "system clock restored");
    }

    #[test]
    fn nested_clocks_restore_the_outer_one_even_after_a_panic() {
        let outer = Arc::new(ManualClock::new(10));
        with_clock(outer, || {
            let inner = Arc::new(ManualClock::new(20));
            let r = std::panic::catch_unwind(|| with_clock(inner, || panic!("boom")));
            assert!(r.is_err());
            assert_eq!(now_ms(), 10);
        });
    }

    #[test]
    fn other_threads_are_unaffected() {
        with_clock(Arc::new(ManualClock::new(5)), || {
            let other = std::thread::spawn(now_ms).join().unwrap();
            assert!(other > 1_577_836_800_000);
        });
    }
}
