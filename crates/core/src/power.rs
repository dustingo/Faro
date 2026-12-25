//! Native keep-awake management for macOS screen-lock execution (`caffeinate -i -w <pid>`).

use std::process::Child;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct PowerState {
    active_runs: usize,
    keep_awake_while_running: bool,
    watch_mode_active: bool,
    child: Option<Child>,
    spawn_enabled: bool,
}

impl PowerState {
    fn want_assert(&self) -> bool {
        (self.active_runs > 0 && self.keep_awake_while_running) || self.watch_mode_active
    }

    fn reap(&mut self) {
        if self.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(Some(_)))) {
            self.child = None;
        }
    }

    fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    fn reconcile(&mut self) {
        self.reap();
        if self.want_assert() {
            if self.spawn_enabled && self.child.is_none() {
                self.child = spawn_caffeinate();
            }
        } else {
            self.stop();
        }
    }
}

impl Drop for PowerState {
    fn drop(&mut self) { self.stop(); }
}

fn spawn_caffeinate() -> Option<Child> {
    #[cfg(target_os = "macos")]
    {
        use std::process::{Command, Stdio};
        Command::new("/usr/bin/caffeinate")
            .args(["-i", "-w", &std::process::id().to_string()])
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .spawn().ok()
    }
    #[cfg(not(target_os = "macos"))]
    { None }
}

/// Check whether the Mac is currently on AC power (`pmset -g batt`), cached 60s.
pub fn is_on_ac_power() -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::process::{Command, Stdio};
        use std::sync::OnceLock;
        use std::time::{Duration, Instant};
        static AC_CACHE: OnceLock<Mutex<(Instant, bool)>> = OnceLock::new();
        if let Some(Ok(g)) = AC_CACHE.get().map(|m| m.lock()) {
            if g.0.elapsed() < Duration::from_secs(60) { return g.1; }
        }
        let on_ac = Command::new("/usr/bin/pmset")
            .args(["-g", "batt"]).stdin(Stdio::null()).stderr(Stdio::null())
            .output().ok()
            .is_some_and(|out| String::from_utf8_lossy(&out.stdout).contains("AC Power"));
        if let Ok(mut g) = AC_CACHE.get_or_init(|| Mutex::new((Instant::now(), on_ac))).lock() {
            *g = (Instant::now(), on_ac);
        }
        on_ac
    }
    #[cfg(not(target_os = "macos"))]
    { false }
}

#[derive(Clone)]
pub struct PowerManager {
    state: Arc<Mutex<PowerState>>,
}

impl Default for PowerManager {
    fn default() -> Self { Self::new() }
}

impl PowerManager {
    pub fn new() -> Self { Self::with_spawn_enabled(true) }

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

    fn update(&self, f: impl FnOnce(&mut PowerState)) {
        if let Ok(mut st) = self.state.lock() {
            f(&mut st);
            st.reconcile();
        }
    }

    pub fn begin_run(&self) { self.update(|s| s.active_runs = s.active_runs.saturating_add(1)); }
    pub fn end_run(&self) { self.update(|s| s.active_runs = s.active_runs.saturating_sub(1)); }
    pub fn sync_policy(&self, keep_awake_while_running: bool, watch_mode_active: bool) {
        self.update(|s| {
            s.keep_awake_while_running = keep_awake_while_running;
            s.watch_mode_active = watch_mode_active;
        });
    }
    pub fn should_assert(&self) -> bool { self.state.lock().is_ok_and(|s| s.want_assert()) }
    pub fn is_asserting(&self) -> bool {
        self.state.lock().is_ok_and(|mut s| { s.reap(); s.child.is_some() })
    }
    pub fn shutdown(&self) {
        if let Ok(mut st) = self.state.lock() {
            st.active_runs = 0;
            st.watch_mode_active = false;
            st.stop();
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
