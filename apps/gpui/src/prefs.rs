use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::models::{LocalModel, FollowUpModel};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FollowUpPref {
    pub cli_id: String,
    pub model: String,
    pub runtime_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GuiPrefs {
    pub theme: Option<String>,
    pub language: Option<String>,
    pub studio_enabled: bool,
    pub studio_floor_index: usize,
    pub notices: String, // off | errors | all
    pub inspector_width: f32,
    pub follow_up_split_ratio: f32,
    pub desk_positions: HashMap<String, [f32; 2]>,
    pub terminal_font_size: f32,
    pub recent_models: Vec<LocalModel>,
    pub last_follow_up: Option<FollowUpPref>,
}

impl GuiPrefs {
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("gui_prefs.json");
        let mut prefs: GuiPrefs = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if prefs.notices.is_empty() {
            prefs.notices = "off".to_string();
        }
        prefs.normalize();
        prefs
    }

    fn normalize(&mut self) {
        if !(11.0..=22.0).contains(&self.terminal_font_size) {
            self.terminal_font_size = 14.0;
        }
        if !(280.0..=640.0).contains(&self.inspector_width) {
            self.inspector_width = 344.0;
        }
        if !(0.25..=0.72).contains(&self.follow_up_split_ratio) {
            self.follow_up_split_ratio = 0.40;
        }
        if !matches!(self.notices.as_str(), "off" | "errors" | "all") {
            self.notices = "off".to_string();
        }
    }

    pub fn save(&self, data_dir: &Path) {
        let path = data_dir.join("gui_prefs.json");
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let tmp = data_dir.join("gui_prefs.json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(tmp, path);
            }
        }
    }

    pub fn remember_model(&mut self, model: &LocalModel) {
        self.recent_models
            .retain(|m| m.cli_id != model.cli_id || m.model != model.model);
        self.recent_models.insert(0, model.clone());
        self.recent_models.truncate(4);
    }

    pub fn last_follow_up_model(&self) -> Option<FollowUpModel> {
        self.last_follow_up.as_ref().map(|p| FollowUpModel {
            cli_id: p.cli_id.clone(),
            model: p.model.clone(),
            command: String::new(),
            runtime_id: p.runtime_id.clone(),
        })
    }

    pub fn set_last_follow_up(&mut self, model: &FollowUpModel) {
        self.last_follow_up = Some(FollowUpPref {
            cli_id: model.cli_id.clone(),
            model: model.model.clone(),
            runtime_id: model.runtime_id.clone(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_prefs_default_studio_disabled() {
        let prefs: GuiPrefs = serde_json::from_str(r#"{"notices":"off"}"#).unwrap();
        assert!(!prefs.studio_enabled);
    }

    #[test]
    fn normalize_clamps_follow_up_split_ratio() {
        let mut prefs = GuiPrefs {
            follow_up_split_ratio: 0.0,
            ..Default::default()
        };
        prefs.normalize();
        assert!((prefs.follow_up_split_ratio - 0.40).abs() < f32::EPSILON);

        let mut prefs_high = GuiPrefs {
            follow_up_split_ratio: 0.95,
            ..Default::default()
        };
        prefs_high.normalize();
        assert!((prefs_high.follow_up_split_ratio - 0.40).abs() < f32::EPSILON);

        let mut prefs_valid = GuiPrefs {
            follow_up_split_ratio: 0.55,
            ..Default::default()
        };
        prefs_valid.normalize();
        assert!((prefs_valid.follow_up_split_ratio - 0.55).abs() < f32::EPSILON);
    }
}
