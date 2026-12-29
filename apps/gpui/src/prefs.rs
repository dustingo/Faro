use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, LazyLock, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::models::{FollowUpModel, LocalModel};

struct PendingPrefWrite { generation: u64, path: PathBuf, json: String }

static PREF_GENERATION: AtomicU64 = AtomicU64::new(1);
static LAST_WRITTEN: LazyLock<Mutex<HashMap<PathBuf, u64>>> = LazyLock::new(Default::default);
static PREF_WRITE_LOCK: LazyLock<Mutex<()>> = LazyLock::new(Default::default);

fn write_prefs_json(path: &Path, json: &str) {
    if let Some(p) = path.parent() { let _ = std::fs::create_dir_all(p); }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, json).is_ok() { let _ = std::fs::rename(tmp, path); }
}

fn flush_pending(pending: &mut HashMap<PathBuf, PendingPrefWrite>) {
    for (path, w) in pending.drain() {
        let _g = PREF_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let ok = LAST_WRITTEN.lock().map(|mut m| {
            if w.generation <= m.get(&path).copied().unwrap_or(0) { false } else { m.insert(path.clone(), w.generation); true }
        }).unwrap_or(true);
        if ok { write_prefs_json(&path, &w.json); }
    }
}

static PREF_WRITER: LazyLock<mpsc::Sender<PendingPrefWrite>> = LazyLock::new(|| {
    let (tx, rx) = mpsc::channel::<PendingPrefWrite>();
    let _ = std::thread::Builder::new().name("faro-prefs-save".into()).spawn(move || {
        let mut pending = HashMap::new();
        loop {
            if pending.is_empty() {
                match rx.recv() { Ok(w) => { pending.insert(w.path.clone(), w); } Err(_) => return }
            }
            loop {
                match rx.recv_timeout(Duration::from_millis(160)) {
                    Ok(w) => { pending.insert(w.path.clone(), w); }
                    Err(mpsc::RecvTimeoutError::Timeout) => break,
                    Err(mpsc::RecvTimeoutError::Disconnected) => { flush_pending(&mut pending); return; }
                }
            }
            flush_pending(&mut pending);
        }
    });
    tx
});

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FollowUpPref { pub cli_id: String, pub model: String, pub runtime_id: Option<String> }

fn default_true() -> bool { true }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PinnedMetricCard {
    pub bot_id: String,
    pub metric_key: String,
    #[serde(default)] pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GuiPrefs {
    pub theme: Option<String>,
    #[serde(default)] pub custom_theme: Option<String>,
    pub language: Option<String>,
    pub notices: String,
    pub inspector_width: f32,
    pub follow_up_split_ratio: f32,
    pub terminal_font_size: f32,
    #[serde(default = "default_true")] pub auto_check_updates: bool,
    pub recent_models: Vec<LocalModel>,
    pub last_follow_up: Option<FollowUpPref>,
    #[serde(default)] pub pinned_metrics: Vec<PinnedMetricCard>,
    #[serde(default)] pub collapsed_groups: Vec<String>,
}

impl Default for GuiPrefs {
    fn default() -> Self {
        Self {
            theme: None, custom_theme: None, language: None, notices: "off".into(), inspector_width: 344.0,
            follow_up_split_ratio: 0.40, terminal_font_size: 14.0, auto_check_updates: true,
            recent_models: Vec::new(), last_follow_up: None, pinned_metrics: Vec::new(),
            collapsed_groups: Vec::new(),
        }
    }
}

impl GuiPrefs {
    pub fn load(data_dir: &Path) -> Self {
        let mut p: GuiPrefs = std::fs::read_to_string(data_dir.join("gui_prefs.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        p.normalize();
        p
    }

    fn normalize(&mut self) {
        if !(11.0..=22.0).contains(&self.terminal_font_size) { self.terminal_font_size = 14.0; }
        if !(280.0..=640.0).contains(&self.inspector_width) { self.inspector_width = 344.0; }
        if !(0.25..=0.72).contains(&self.follow_up_split_ratio) { self.follow_up_split_ratio = 0.40; }
        if !matches!(self.notices.as_str(), "off" | "errors" | "all") { self.notices = "off".into(); }
    }

    pub fn save(&self, data_dir: &Path) {
        let path = data_dir.join("gui_prefs.json");
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let gen = PREF_GENERATION.fetch_add(1, Ordering::Relaxed);
            let _g = PREF_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            write_prefs_json(&path, &json);
            if let Ok(mut m) = LAST_WRITTEN.lock() { m.insert(path, gen); }
        }
    }

    pub fn save_async(&self, data_dir: &Path) {
        let path = data_dir.join("gui_prefs.json");
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = PREF_WRITER.send(PendingPrefWrite { generation: PREF_GENERATION.fetch_add(1, Ordering::Relaxed), path, json });
        }
    }

    pub fn remember_model(&mut self, model: &LocalModel) {
        self.recent_models.retain(|m| m.cli_id != model.cli_id || m.model != model.model);
        self.recent_models.insert(0, model.clone());
        self.recent_models.truncate(4);
    }

    pub fn last_follow_up_model(&self) -> Option<FollowUpModel> {
        self.last_follow_up.as_ref().map(|p| FollowUpModel { cli_id: p.cli_id.clone(), model: p.model.clone(), command: String::new(), runtime_id: p.runtime_id.clone() })
    }

    pub fn set_last_follow_up(&mut self, m: &FollowUpModel) {
        self.last_follow_up = Some(FollowUpPref { cli_id: m.cli_id.clone(), model: m.model.clone(), runtime_id: m.runtime_id.clone() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_prefs_ignore_removed_studio_fields() {
        let prefs: GuiPrefs = serde_json::from_str(r#"{"notices":"off","studio_enabled":true,"studio_floor_index":2,"desk_positions":{"bot":[1.0,2.0]}}"#).unwrap();
        assert_eq!(prefs.notices, "off");
        assert!(prefs.auto_check_updates);
    }
    #[test]
    fn normalize_clamps_follow_up_split_ratio() {
        for (input, exp) in [(0.0, 0.40), (0.95, 0.40), (0.55, 0.55)] {
            let mut prefs = GuiPrefs { follow_up_split_ratio: input, ..Default::default() };
            prefs.normalize();
            assert!((prefs.follow_up_split_ratio - exp).abs() < f32::EPSILON);
        }
    }
}
