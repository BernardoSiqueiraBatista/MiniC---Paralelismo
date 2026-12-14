//! Optional contention counters for the runtime's global `Mutex<State>`.
//!
//! # Overview
//!
//! This module only exists when the crate is built with the `lock-stats`
//! Cargo feature (off by default). It lets the benchmarks under `bench/`
//! answer one question: *how much do processes fight over the single runtime
//! lock?*
//!
//! [`lock`] replaces a plain `mutex.lock()`:
//!
//! 1. It first tries `try_lock`. If the mutex is free, the acquisition is
//!    counted and returned immediately — no clock is read, so the common
//!    uncontended path stays cheap.
//! 2. If the mutex is held by another thread, the acquisition is counted as
//!    *contended*, and the time spent blocked until the lock is obtained is
//!    added to the total wait time.
//!
//! Re-acquisitions performed internally by `Condvar::wait` when a sleeping
//! process wakes up are not visible here and are not counted.
//!
//! The counters are process-wide atomics; read them with [`snapshot`] and
//! clear them with [`reset`].

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::Instant;

static ACQUISITIONS: AtomicU64 = AtomicU64::new(0);
static CONTENDED: AtomicU64 = AtomicU64::new(0);
static WAIT_NANOS: AtomicU64 = AtomicU64::new(0);

/// Counters accumulated since the last [`reset`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockStats {
    /// Total number of explicit lock acquisitions.
    pub acquisitions: u64,
    /// Acquisitions that found the mutex already held and had to block.
    pub contended: u64,
    /// Total time spent blocked in contended acquisitions, in nanoseconds
    /// (summed over all threads).
    pub wait_nanos: u64,
}

/// Lock `mutex`, recording whether the caller had to wait and for how long.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    ACQUISITIONS.fetch_add(1, Ordering::Relaxed);
    match mutex.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::WouldBlock) => {
            let start = Instant::now();
            let guard = mutex.lock().unwrap();
            WAIT_NANOS.fetch_add(start.elapsed().as_nanos() as u64, Ordering::Relaxed);
            CONTENDED.fetch_add(1, Ordering::Relaxed);
            guard
        }
        Err(TryLockError::Poisoned(e)) => panic!("runtime state mutex poisoned: {}", e),
    }
}

/// Read the current counters.
pub fn snapshot() -> LockStats {
    LockStats {
        acquisitions: ACQUISITIONS.load(Ordering::Relaxed),
        contended: CONTENDED.load(Ordering::Relaxed),
        wait_nanos: WAIT_NANOS.load(Ordering::Relaxed),
    }
}

/// Zero all counters.
pub fn reset() {
    ACQUISITIONS.store(0, Ordering::Relaxed);
    CONTENDED.store(0, Ordering::Relaxed);
    WAIT_NANOS.store(0, Ordering::Relaxed);
}
