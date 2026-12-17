//! Native keep-awake management for macOS screen-lock execution.
//!
//! Uses `caffeinate -i -w <pid>` (`PreventUserIdleSystemSleep`), which explicitly
//! allows normal screen lock and display sleep while keeping CPU/network timers
//! alive for active Bot runs or optional AC-powered watch mode.

use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Default)]
struct PowerState {
    active_runs: usize,
    keep_awake_while_running: bool,
    watch_mode_active: bool,
    child: Option<Child>,
    spawn_enabled: bool,
}

impl Drop for PowerState {
    fn drop(&mut self) {
        stop_child(&mut self.child);
    }
}

fn stop_child(child: &mut Option<Child>) {
    if let Some(mut c) = child.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}

fn spawn_caffeinate() -> Option<Child> {
    #[cfg(target_os = "macos")]
    {
        let pid = std::process::id().to_string();
        Command::new("/usr/bin/caffeinate")
            .args(["-i", "-w", &pid])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Check whether the Mac is currently on AC power using `pmset -g batt`.
/// Cached for 60 seconds so scheduler ticks avoid spawning `pmset` repeatedly.
pub fn is_on_ac_power() -> bool {
    #[cfg(target_os = "macos")]
    {
        static AC_CACHE: OnceLock<Mutex<(Instant, bool)>> = OnceLock::new();
        if let Some(cache) = AC_CACHE.get() {
            if let Ok(guard) = cache.lock() {
                if guard.0.elapsed() < Duration::from_secs(60) {
                    return guard.1;
                }
            }
        }
        let on_ac = Command::new("/usr/bin/pmset")
            .args(["-g", "batt"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .is_some_and(|out| {
                let s = String::from_utf8_lossy(&out.stdout);
                s.contains("AC Power")
            });
        let cell = AC_CACHE.get_or_init(|| Mutex::new((Instant::now(), on_ac)));
        if let Ok(mut guard) = cell.lock() {
            *guard = (Instant::now(), on_ac);
        }
        on_ac
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

#[derive(Clone)]
pub struct PowerManager {
    state: Arc<Mutex<PowerState>>,
}

impl Default for PowerManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PowerManager {
    pub fn new() -> Self {
        Self::with_spawn_enabled(true)
    }

    /// Useful in unit tests to verify refcounting and policy state without spawning processes.
    pub fn with_spawn_enabled(spawn_enabled: bool) -> Self {
        Self {
            state: Arc::new(Mutex::new(PowerState {
                active_runs: 0,
                keep_awake_while_running: true,
                watch_mode_active: false,
                child: None,
                spawn_enabled,
            })),
        }
    }

    fn reconcile(st: &mut PowerState) {
        // Reap exited child if it terminated externally.
        if let Some(ref mut c) = st.child {
            if let Ok(Some(_)) = c.try_wait() {
                st.child = None;
            }
        }
        let want = (st.active_runs > 0 && st.keep_awake_while_running) || st.watch_mode_active;
        if want {
            if st.spawn_enabled && st.child.is_none() {
                st.child = spawn_caffeinate();
            }
        } else {
            stop_child(&mut st.child);
        }
    }

    pub fn begin_run(&self) {
        if let Ok(mut st) = self.state.lock() {
            st.active_runs = st.active_runs.saturating_add(1);
            Self::reconcile(&mut st);
        }
    }

    pub fn end_run(&self) {
        if let Ok(mut st) = self.state.lock() {
            st.active_runs = st.active_runs.saturating_sub(1);
            Self::reconcile(&mut st);
        }
    }

    pub fn sync_policy(&self, keep_awake_while_running: bool, watch_mode_active: bool) {
        if let Ok(mut st) = self.state.lock() {
            st.keep_awake_while_running = keep_awake_while_running;
            st.watch_mode_active = watch_mode_active;
            Self::reconcile(&mut st);
        }
    }

    pub fn should_assert(&self) -> bool {
        self.state
            .lock()
            .map(|st| (st.active_runs > 0 && st.keep_awake_while_running) || st.watch_mode_active)
            .unwrap_or(false)
    }

    pub fn is_asserting(&self) -> bool {
        self.state
            .lock()
            .map(|mut st| {
                if let Some(ref mut c) = st.child {
                    if let Ok(Some(_)) = c.try_wait() {
                        st.child = None;
                    }
                }
                st.child.is_some()
            })
            .unwrap_or(false)
    }

    pub fn shutdown(&self) {
        if let Ok(mut st) = self.state.lock() {
            st.active_runs = 0;
            st.watch_mode_active = false;
            stop_child(&mut st.child);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refcount_and_watch_policy_transitions() {
        let pm = PowerManager::with_spawn_enabled(false);
        assert!(!pm.should_assert());

        pm.begin_run();
        assert!(pm.should_assert());

        pm.begin_run();
        pm.end_run();
        assert!(pm.should_assert());

        pm.end_run();
        assert!(!pm.should_assert());

        pm.sync_policy(false, true);
        assert!(pm.should_assert());

        pm.begin_run();
        pm.sync_policy(false, false);
        assert!(!pm.should_assert());

        pm.sync_policy(true, false);
        assert!(pm.should_assert());

        pm.shutdown();
        assert!(!pm.should_assert());
    }
}
