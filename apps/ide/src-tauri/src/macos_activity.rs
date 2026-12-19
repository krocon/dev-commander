//! macOS App Nap resilience via `NSProcessInfo` process activity assertions (Follow-up 032 / D7).
//!
//! When the Dev Commander desktop window is occluded or in the background on macOS, App Nap can
//! throttle or suspend background timers, async Rust/WKWebView workloads, and automated desktop
//! E2E scripts (for example chained `setTimeout` callbacks inside a WebView evaluation).
//!
//! This module manages a ref-counted `NSProcessInfo` activity assertion using
//! `NSActivityOptions::UserInitiatedAllowingIdleSystemSleep`:
//! - **Why `UserInitiatedAllowingIdleSystemSleep` instead of `UserInitiated`?**
//!   `UserInitiated` includes `NSActivityIdleSystemSleepDisabled`, which would prevent a Mac from
//!   entering normal idle system sleep when the user leaves the IDE open.
//!   `UserInitiatedAllowingIdleSystemSleep` disables App Nap throttling and automatic/sudden
//!   termination while keeping both idle display sleep and idle system sleep enabled.
//! - On non-macOS targets (`Linux`, `Windows`), this module provides the exact same public API
//!   backed by zero-cost no-op platform hooks so callers need zero `#[cfg]` boilerplate.

use std::sync::{Arc, Mutex, MutexGuard};

/// Default human-readable reason surfaced in macOS Activity Monitor / `NSProcessInfo`.
pub const DEFAULT_ACTIVITY_REASON: &str = "Dev Commander active IDE workloads and WebView timers";

#[cfg(target_os = "macos")]
mod platform {
    use objc2::rc::Retained;
    use objc2::runtime::{NSObjectProtocol, ProtocolObject};
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

    /// Opaque activity token returned by `-[NSProcessInfo beginActivityWithOptions:reason:]`.
    pub(super) struct OsActivityToken(Retained<ProtocolObject<dyn NSObjectProtocol>>);

    // SAFETY: Apple documents `NSProcessInfo` activity assertions
    // (`beginActivityWithOptions:reason:` and `endActivity:`) as thread-safe. The opaque token is
    // never mutated or messaged directly from Rust; it is solely retained inside our internal
    // `Mutex` and passed back to `-[NSProcessInfo endActivity:]` exactly once.
    unsafe impl Send for OsActivityToken {}

    pub(super) fn begin_activity(reason: &str) -> OsActivityToken {
        let process_info = NSProcessInfo::processInfo();
        let ns_reason = NSString::from_str(reason);
        // `UserInitiatedAllowingIdleSystemSleep` suppresses App Nap timer throttling without
        // blocking normal idle system sleep or display sleep.
        let token = process_info.beginActivityWithOptions_reason(
            NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
            &ns_reason,
        );
        OsActivityToken(token)
    }

    pub(super) fn end_activity(token: OsActivityToken) {
        let process_info = NSProcessInfo::processInfo();
        // SAFETY: `token.0` was created by `NSProcessInfo::beginActivityWithOptions_reason` in
        // `begin_activity`, is moved into this function by value so `endActivity:` is invoked at
        // most once per token, and stays retained until after `endActivity:` returns.
        unsafe {
            process_info.endActivity(&token.0);
        }
        drop(token);
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    /// Zero-sized no-op token on platforms without macOS App Nap.
    pub(super) struct OsActivityToken;

    pub(super) fn begin_activity(_reason: &str) -> OsActivityToken {
        OsActivityToken
    }

    pub(super) fn end_activity(_token: OsActivityToken) {}
}

struct ActivityState {
    scoped_count: usize,
    session_active: bool,
    shutdown: bool,
    os_token: Option<platform::OsActivityToken>,
    #[cfg(test)]
    begin_calls: u64,
    #[cfg(test)]
    end_calls: u64,
}

impl ActivityState {
    fn new() -> Self {
        Self {
            scoped_count: 0,
            session_active: false,
            shutdown: false,
            os_token: None,
            #[cfg(test)]
            begin_calls: 0,
            #[cfg(test)]
            end_calls: 0,
        }
    }

    fn total_active(&self) -> usize {
        self.scoped_count + usize::from(self.session_active)
    }

    fn ensure_os_activity_started(&mut self, reason: &str) {
        if self.os_token.is_none() {
            let effective_reason = if reason.trim().is_empty() {
                DEFAULT_ACTIVITY_REASON
            } else {
                reason
            };
            self.os_token = Some(platform::begin_activity(effective_reason));
            #[cfg(test)]
            {
                self.begin_calls += 1;
            }
        }
    }

    fn end_os_activity_if_held(&mut self) {
        if let Some(token) = self.os_token.take() {
            platform::end_activity(token);
            #[cfg(test)]
            {
                self.end_calls += 1;
            }
        }
    }
}

struct ActivityInner {
    state: Mutex<ActivityState>,
}

impl ActivityInner {
    fn new() -> Self {
        Self {
            state: Mutex::new(ActivityState::new()),
        }
    }

    fn lock_state(&self) -> MutexGuard<'_, ActivityState> {
        match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn release_scoped(&self) {
        let mut state = self.lock_state();
        state.scoped_count = state.scoped_count.saturating_sub(1);
        if state.total_active() == 0 {
            state.end_os_activity_if_held();
        }
    }
}

impl Drop for ActivityInner {
    fn drop(&mut self) {
        let mut state = self.lock_state();
        state.scoped_count = 0;
        state.session_active = false;
        state.shutdown = true;
        state.end_os_activity_if_held();
    }
}

/// Thread-safe, ref-counted manager for macOS App Nap process activity assertions.
///
/// Multiple concurrent callers (an app-lifetime session assertion plus arbitrary scoped background
/// workload assertions) share a single underlying `NSProcessInfo` token: `beginActivity` runs on
/// the `0 -> 1` transition and `endActivity` runs on the `1 -> 0` transition or on [`Self::shutdown`].
#[derive(Clone)]
pub struct AppActivityManager {
    inner: Arc<ActivityInner>,
}

impl Default for AppActivityManager {
    fn default() -> Self {
        Self::new()
    }
}

impl AppActivityManager {
    /// Creates a new manager with no active assertions.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Arc::new(ActivityInner::new()),
        }
    }

    /// Acquires a scoped RAII assertion for an active background workload.
    ///
    /// Dropping the returned [`ActivityAssertionGuard`] automatically decrements the reference
    /// count and releases the macOS activity assertion once no assertions remain. If
    /// [`Self::shutdown`] has already been called, returns an inert guard.
    #[must_use]
    pub fn acquire(&self, reason: &str) -> ActivityAssertionGuard {
        let mut state = self.inner.lock_state();
        if state.shutdown {
            return ActivityAssertionGuard {
                inner: Arc::clone(&self.inner),
                active: false,
            };
        }
        state.scoped_count += 1;
        state.ensure_os_activity_started(reason);
        ActivityAssertionGuard {
            inner: Arc::clone(&self.inner),
            active: true,
        }
    }

    /// Starts the app-lifetime activity assertion (idempotent; no-op after [`Self::shutdown`]).
    pub fn begin_app_session(&self, reason: &str) {
        let mut state = self.inner.lock_state();
        if state.shutdown || state.session_active {
            return;
        }
        state.session_active = true;
        state.ensure_os_activity_started(reason);
    }

    /// Ends the app-lifetime activity assertion if active (idempotent).
    ///
    /// If scoped workload assertions are still held, the underlying OS assertion remains active
    /// until the last scoped guard drops or [`Self::shutdown`] is invoked.
    pub fn end_app_session(&self) {
        let mut state = self.inner.lock_state();
        if !state.session_active {
            return;
        }
        state.session_active = false;
        if state.total_active() == 0 {
            state.end_os_activity_if_held();
        }
    }

    /// Idempotently terminates all activity assertions and prevents new assertions from starting.
    ///
    /// Intended to be invoked during `tauri::RunEvent::Exit` cleanup.
    pub fn shutdown(&self) {
        let mut state = self.inner.lock_state();
        state.shutdown = true;
        state.session_active = false;
        state.scoped_count = 0;
        state.end_os_activity_if_held();
    }

    /// Returns the total number of currently held assertions (session + scoped guards).
    #[must_use]
    pub fn active_assertions(&self) -> usize {
        self.inner.lock_state().total_active()
    }

    /// Returns `true` while an OS activity assertion token is currently held.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.inner.lock_state().os_token.is_some()
    }

    /// Returns `true` after [`Self::shutdown`] has been called.
    #[must_use]
    pub fn is_shutdown(&self) -> bool {
        self.inner.lock_state().shutdown
    }

    #[cfg(test)]
    fn os_begin_count(&self) -> u64 {
        self.inner.lock_state().begin_calls
    }

    #[cfg(test)]
    fn os_end_count(&self) -> u64 {
        self.inner.lock_state().end_calls
    }
}

/// RAII guard for a scoped App Nap activity assertion acquired via [`AppActivityManager::acquire`].
pub struct ActivityAssertionGuard {
    inner: Arc<ActivityInner>,
    active: bool,
}

impl ActivityAssertionGuard {
    /// Returns `true` if this guard currently contributes an active reference count.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Explicitly releases this guard early (idempotent with `Drop`).
    pub fn release(mut self) {
        self.release_inner();
    }

    fn release_inner(&mut self) {
        if self.active {
            self.active = false;
            self.inner.release_scoped();
        }
    }
}

impl Drop for ActivityAssertionGuard {
    fn drop(&mut self) {
        self.release_inner();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn types_are_send_and_sync() {
        assert_send_sync::<AppActivityManager>();
        assert_send_sync::<ActivityAssertionGuard>();
    }

    #[test]
    fn acquire_and_drop_single_assertion_balances_os_activity() {
        let mgr = AppActivityManager::new();
        assert!(!mgr.is_active());
        assert_eq!(mgr.active_assertions(), 0);
        assert_eq!(mgr.os_begin_count(), 0);
        assert_eq!(mgr.os_end_count(), 0);

        {
            let guard = mgr.acquire("Unit test single assertion");
            assert!(guard.is_active());
            assert!(mgr.is_active());
            assert_eq!(mgr.active_assertions(), 1);
            assert_eq!(mgr.os_begin_count(), 1);
            assert_eq!(mgr.os_end_count(), 0);
        }

        assert!(!mgr.is_active());
        assert_eq!(mgr.active_assertions(), 0);
        assert_eq!(mgr.os_begin_count(), 1);
        assert_eq!(mgr.os_end_count(), 1);
    }

    #[test]
    fn concurrent_scoped_assertions_refcount_cleanly() {
        let mgr = AppActivityManager::new();

        let g1 = mgr.acquire("Indexing workspace");
        let g2 = mgr.acquire("Running LSP diagnostics");
        let g3 = mgr.acquire("Desktop E2E bridge");

        assert!(mgr.is_active());
        assert_eq!(mgr.active_assertions(), 3);
        assert_eq!(mgr.os_begin_count(), 1, "only 0 -> 1 must call begin");
        assert_eq!(mgr.os_end_count(), 0);

        g1.release();
        assert!(mgr.is_active());
        assert_eq!(mgr.active_assertions(), 2);
        assert_eq!(mgr.os_end_count(), 0);

        drop(g2);
        assert!(mgr.is_active());
        assert_eq!(mgr.active_assertions(), 1);
        assert_eq!(mgr.os_end_count(), 0);

        drop(g3);
        assert!(!mgr.is_active());
        assert_eq!(mgr.active_assertions(), 0);
        assert_eq!(mgr.os_begin_count(), 1);
        assert_eq!(mgr.os_end_count(), 1, "1 -> 0 must call end once");

        // Re-acquiring after 1 -> 0 starts a fresh OS assertion cleanly.
        let g4 = mgr.acquire("Subsequent workload");
        assert!(mgr.is_active());
        assert_eq!(mgr.os_begin_count(), 2);
        drop(g4);
        assert!(!mgr.is_active());
        assert_eq!(mgr.os_end_count(), 2);
    }

    #[test]
    fn multithreaded_acquire_and_drop_stays_balanced() {
        let mgr = AppActivityManager::new();
        let handles: Vec<_> = (0..8)
            .map(|idx| {
                let m = mgr.clone();
                std::thread::spawn(move || {
                    for iter in 0..20 {
                        let _g = m.acquire(&format!("worker-{idx}-{iter}"));
                        std::thread::yield_now();
                    }
                })
            })
            .collect();

        for handle in handles {
            handle.join().expect("worker thread panicked");
        }

        assert!(!mgr.is_active());
        assert_eq!(mgr.active_assertions(), 0);
        assert!(mgr.os_begin_count() >= 1);
        assert_eq!(mgr.os_begin_count(), mgr.os_end_count());
    }

    #[test]
    fn app_session_and_idempotent_shutdown_work_cleanly() {
        let mgr = AppActivityManager::new();

        // Repeated begin_app_session is idempotent.
        mgr.begin_app_session(DEFAULT_ACTIVITY_REASON);
        mgr.begin_app_session("duplicate call");
        assert!(mgr.is_active());
        assert_eq!(mgr.active_assertions(), 1);
        assert_eq!(mgr.os_begin_count(), 1);

        // Scoped guard coexists with session assertion.
        let scoped = mgr.acquire("Background search");
        assert_eq!(mgr.active_assertions(), 2);
        assert_eq!(mgr.os_begin_count(), 1);

        // Ending the session keeps OS assertion alive while scoped guard is held.
        mgr.end_app_session();
        mgr.end_app_session(); // idempotent
        assert!(mgr.is_active());
        assert_eq!(mgr.active_assertions(), 1);
        assert_eq!(mgr.os_end_count(), 0);

        // Shutdown ends OS activity immediately and is idempotent.
        mgr.shutdown();
        mgr.shutdown();
        assert!(mgr.is_shutdown());
        assert!(!mgr.is_active());
        assert_eq!(mgr.active_assertions(), 0);
        assert_eq!(mgr.os_end_count(), 1);

        // Dropping lingering guards after shutdown never double-ends the OS activity.
        drop(scoped);
        assert_eq!(mgr.os_end_count(), 1);

        // Acquiring or starting a session after shutdown is a clean no-op.
        let post_shutdown = mgr.acquire("late caller");
        assert!(!post_shutdown.is_active());
        mgr.begin_app_session("late session");
        assert!(!mgr.is_active());
        assert_eq!(mgr.os_begin_count(), 1);
        assert_eq!(mgr.os_end_count(), 1);
    }

    #[test]
    fn dropping_manager_without_shutdown_releases_session_activity() {
        let mgr = AppActivityManager::new();
        mgr.begin_app_session("Dropped without explicit shutdown");
        assert!(mgr.is_active());
        assert_eq!(mgr.os_begin_count(), 1);
        drop(mgr);
    }
}
