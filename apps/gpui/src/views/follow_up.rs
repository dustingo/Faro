use gpui::prelude::*;
use gpui::{
    canvas, div, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::Textarea;

use crate::actions::delay;
use crate::bridge::PtySpawnRequest;
use crate::i18n::{t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::state::AppState;
use crate::terminal::terminal_element;
use crate::theme::{self};
use crate::ui;
use crate::views::model_picker::model_name;

pub(crate) fn make_session_id() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x12345678);
    let mut state = now ^ (now.rotate_left(17) ^ 0x9e3779b97f4a7c15);
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let a = next();
    let b = next();
    let c = next();
    let d = next();
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        (a & 0xffff_ffff) as u32,
        ((a >> 32) & 0xffff) as u16,
        ((b >> 16) & 0x0fff) as u16,
        (((b & 0xffff) as u16) | 0x8000),
        ((c as u128) << 16 | (d as u128 & 0xffff)) & 0xffff_ffff_ffff
    )
}

impl AppState {
    pub fn selected_follow_up_model(&self, bot: &BotRecord, run: &BotRunRecord) -> Option<FollowUpModel> {
        if let Some(picked) = self.follow_up_choices.get(&run.id) {
            return Some(picked.clone());
        }
        let prior = saved_run_session(run).or_else(|| {
            bot.config
                .agent_runtime
                .as_ref()
                .map(|r| (r.cli_id.clone(), r.model.clone()))
        });
        if let Some((cli_id, model)) = prior {
            let settings = self.settings.as_ref();
            let profiles: Vec<AgentRuntime> = settings
                .map(|s| {
                    s.agent_runtimes
                        .iter()
                        .filter(|r| r.cli_id == cli_id)
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            let wanted = if !bot.config.agent_runtime_id.is_empty() {
                bot.config.agent_runtime_id.clone()
            } else {
                settings
                    .map(|s| s.default_agent_runtime_id.clone())
                    .unwrap_or_default()
            };
            let profile = if !wanted.is_empty() {
                profiles.iter().find(|r| r.id == wanted).cloned()
            } else {
                None
            }
            .or_else(|| {
                if profiles.len() == 1 {
                    Some(profiles[0].clone())
                } else {
                    None
                }
            });
            return Some(FollowUpModel {
                cli_id,
                model,
                command: String::new(),
                runtime_id: profile.map(|p| p.id),
            });
        }
        if let Some(last) = self.prefs.last_follow_up_model() {
            if let Some(rid) = last.runtime_id.as_ref() {
                let valid = self
                    .settings
                    .as_ref()
                    .map(|s| {
                        s.agent_runtimes
                            .iter()
                            .any(|r| &r.id == rid && r.cli_id == last.cli_id)
                    })
                    .unwrap_or(false);
                if !valid {
                    return None;
                }
            }
            return Some(last);
        }
        None
    }

    pub fn follow_up_model_label(&self, model: &FollowUpModel) -> String {
        let base = model_name(self, &model.cli_id, &model.model);
        let env = model.runtime_id.as_ref().and_then(|rid| {
            self.settings
                .as_ref()
                .and_then(|s| s.agent_runtimes.iter().find(|r| &r.id == rid))
        });
        match env {
            Some(env) => format!(
                "{base} · {}",
                if env.name.is_empty() {
                    env.id.clone()
                } else {
                    env.name.clone()
                }
            ),
            None => base,
        }
    }

    pub fn send_follow_up_question(&mut self, question: String, cx: &mut Context<Self>) {
        let Some(bot) = self.active_bot() else {
            return;
        };
        let Some(run) = self.current_run_for(&bot) else {
            return;
        };
        let trimmed = question.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let model = self.selected_follow_up_model(&bot, &run);
        match model {
            Some(model) => {
                self.start_follow_up_with_model(run.id, model, trimmed, cx);
            }
            None => {
                self.follow_up_questions.insert(run.id, trimmed.clone());
                let anchor = *self.composer_bounds.borrow();
                self.open_model_picker(
                    crate::state::ModelPickerTarget::FollowUp {
                        run_id: run.id,
                        submit_question: Some(trimmed),
                    },
                    true,
                    anchor,
                    cx,
                );
            }
        }
    }

    pub fn start_follow_up_with_model(
        &mut self,
        run_id: i64,
        model: FollowUpModel,
        question: String,
        cx: &mut Context<Self>,
    ) {
        let Some(bot) = self.active_bot() else {
            return;
        };
        let Some(run) = self.current_run_for(&bot) else {
            return;
        };
        if run.id != run_id {
            return;
        }
        let other_running = self
            .terminal_dock
            .as_ref()
            .map(|d| matches!(d.status, TerminalStatus::Starting | TerminalStatus::Running))
            .unwrap_or(false);
        let lang = self.language;
        if other_running {
            let other = self.terminal_dock.clone().unwrap();
            self.confirm_dialog = Some(ConfirmDialogState {
                title: t_en(lang, "切换追问会话", "Switch sessions"),
                message: if lang == UiLanguage::En {
                    format!(
                        "End the session for {} at {} and send the new question?",
                        other.bot_name, other.run_time
                    )
                } else {
                    format!(
                        "将结束「{}」{} 的追问，并发送新问题。",
                        other.bot_name, other.run_time
                    )
                },
                confirm_label: t_en(lang, "结束并发送", "End and send"),
                danger: false,
                action: ConfirmAction::TerminalSendNew {
                    bot_id: bot.id.clone(),
                    run_id,
                    model,
                    question,
                },
            });
            cx.notify();
            return;
        }
        self.begin_terminal(&bot.id, run_id, model, Some(question), cx);
    }

    pub fn begin_terminal(
        &mut self,
        bot_id: &str,
        run_id: i64,
        model: FollowUpModel,
        question: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id).cloned() else {
            return;
        };
        let run_time = self
            .entries
            .iter()
            .find(|e| e.id == run_id && e.bot_id == bot_id)
            .map(|e| {
                e.finished_at
                    .get(5..16)
                    .unwrap_or("")
                    .replace('T', " ")
            })
            .or_else(|| {
                self.selected_snapshot
                    .as_ref()
                    .filter(|r| r.id == run_id && r.bot_id == bot_id)
                    .map(|r| r.finished_at.get(5..16).unwrap_or("").replace('T', " "))
            })
            .unwrap_or_default();
        // Tear down any existing PTY session first.
        self.dispose_terminal_sessions();
        self.remove_inputs_with_prefix("followup:");
        let session_id = make_session_id();
        let font_size = if (11.0..=22.0).contains(&self.prefs.terminal_font_size) {
            self.prefs.terminal_font_size
        } else {
            14.0
        };
        let (cols, rows) = self.terminal_ui.borrow().estimate_dims(font_size);
        self.terminal_ui
            .borrow_mut()
            .create_session(&session_id, run_id, cols, rows);
        let display_question = question.clone().unwrap_or_default();
        self.follow_up_sent_question = display_question.clone();
        // Pin the run snapshot while an active follow-up is open on this Bot so a
        // subsequent scheduled/chained run never hijacks the view and hides the terminal.
        if self.selected_snapshot.as_ref().map(|r| r.id) != Some(run_id) {
            if let Some(latest) = self.latest_runs.get(bot_id).filter(|r| r.id == run_id).cloned() {
                self.selected_snapshot = Some(latest);
            }
        }
        self.terminal_dock = Some(TerminalDockState {
            bot_id: bot.id.clone(),
            bot_name: bot.name.clone(),
            run_id,
            run_time,
            cli_id: model.cli_id.clone(),
            model: model.model.clone(),
            runtime_id: model.runtime_id.clone(),
            question: display_question,
            session_id: Some(session_id.clone()),
            direct_session: None,
            resumed: None,
            status: TerminalStatus::Starting,
            error: String::new(),
            has_output: false,
            layout: TerminalLayout::Split,
        });
        if question.is_none() {
            // Restart without resending: question was already present in dock.
        }
        self.bridge.spawn_pty(PtySpawnRequest {
            session_id,
            bot_id: bot.id,
            run_id,
            cli_id: model.cli_id,
            model: model.model,
            runtime_id: model.runtime_id,
            question,
            direct_session: None,
            is_builder: false,
            available_clis: Vec::new(),
            cols,
            rows,
        });
        self.pending_focus_terminal = true;
        self.wake_activity_ticker();
        self.notify_terminal_canvas(cx);
        cx.notify();
    }

    pub(crate) fn dispose_terminal_sessions(&mut self) {
        if let Some(dock) = self.terminal_dock.clone() {
            if let Some(sid) = dock.session_id.as_ref() {
                self.bridge.pty_close(sid);
            }
            self.terminal_ui.borrow_mut().remove_run(dock.run_id);
        }
    }

    pub fn relaunch_terminal(&mut self, run_id: i64, question: Option<String>, cx: &mut Context<Self>) {
        let Some(dock) = self.terminal_dock.clone() else {
            return;
        };
        if dock.run_id != run_id {
            return;
        }
        self.dispose_terminal_sessions();
        let session_id = make_session_id();
        let font_size = if (11.0..=22.0).contains(&self.prefs.terminal_font_size) {
            self.prefs.terminal_font_size
        } else {
            14.0
        };
        let (cols, rows) = self.terminal_ui.borrow().estimate_dims(font_size);
        self.terminal_ui
            .borrow_mut()
            .create_session(&session_id, run_id, cols, rows);
        if let Some(d) = self.terminal_dock.as_mut() {
            d.session_id = Some(session_id.clone());
            d.status = TerminalStatus::Starting;
            d.error.clear();
            d.has_output = false;
            d.resumed = None;
            if let Some(q) = question.as_ref() {
                d.question = q.clone();
            }
            let _ = d;
        }
        self.bridge.spawn_pty(PtySpawnRequest {
            session_id,
            bot_id: dock.bot_id.clone(),
            run_id,
            cli_id: dock.cli_id.clone(),
            model: dock.model.clone(),
            runtime_id: dock.runtime_id.clone(),
            question,
            direct_session: dock.direct_session.clone(),
            is_builder: false,
            available_clis: Vec::new(),
            cols,
            rows,
        });
        self.pending_focus_terminal = true;
        self.wake_activity_ticker();
        self.notify_terminal_canvas(cx);
        cx.notify();
    }

    pub fn finish_terminal(&mut self, run_id: i64, edit: bool, cx: &mut Context<Self>) {
        let Some(dock) = self.terminal_dock.clone() else {
            return;
        };
        if dock.run_id != run_id {
            return;
        }
        if let Some(sid) = dock.session_id.as_ref() {
            self.bridge.pty_close(sid);
        }
        self.terminal_ui.borrow_mut().remove_run(run_id);
        if edit && run_id > 0 {
            self.follow_up_questions.insert(run_id, dock.question.clone());
        } else if run_id > 0 {
            self.follow_up_questions.remove(&run_id);
        }
        if run_id == BUILDER_RUN_ID {
            let first_bot = self.bot_builder.imported_bot_ids.first().cloned();
            self.bot_builder.reset_session();
            self.terminal_dock = None;
            if matches!(self.center, CenterMode::BotBuilder) {
                if let Some(bid) = first_bot.filter(|id| self.bots.iter().any(|b| b.id == *id)) {
                    self.navigate(CenterMode::Bot { bot_id: bid }, cx);
                } else {
                    self.navigate(CenterMode::Inbox, cx);
                }
            }
            cx.notify();
            return;
        }
        self.terminal_dock = None;
        if self.selected_snapshot.as_ref().map(|r| r.id) == Some(run_id)
            && self
                .latest_runs
                .get(&dock.bot_id)
                .map(|r| r.id == run_id)
                .unwrap_or(false)
        {
            self.selected_snapshot = None;
        }
        cx.notify();
    }

    /// Pin the currently viewed run if an active follow-up dock is attached to it so
    /// incoming new runs never silently swap the view out from under the user.
    pub fn pin_active_terminal_snapshot(&mut self) {
        let Some(dock) = self.terminal_dock.as_ref() else {
            return;
        };
        if self.selected_snapshot.is_some() {
            return;
        }
        if self.active_bot().is_some_and(|b| b.id == dock.bot_id) {
            if let Some(latest) = self
                .latest_runs
                .get(&dock.bot_id)
                .filter(|r| r.id == dock.run_id)
                .cloned()
            {
                self.selected_snapshot = Some(latest);
            }
        }
    }

    /// Stop an active headless AI Bot run and hand over its live CLI session directly
    /// into the right-hand interactive PTY terminal (`--resume`).
    pub fn take_over_running_bot(&mut self, bot_id: &str, cx: &mut Context<Self>) {
        let Some(sess) = self.running_sessions.remove(bot_id) else {
            self.toast(t_en(
                self.language,
                "会话尚未建立，请稍候再试",
                "Session is not ready yet; try again in a moment",
            ));
            cx.notify();
            return;
        };
        if faro_core::agent_cli::resume_cli_args(&sess.cli_id, &sess.model, &sess.session_id)
            .is_none()
        {
            self.toast(t_en(
                self.language,
                "当前 CLI 暂不支持中途转入交互终端",
                "This CLI does not support resuming into an interactive terminal",
            ));
            cx.notify();
            return;
        }
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id).cloned() else {
            return;
        };

        // Gracefully cancel the headless run first; spawn_pty_inner waits briefly for exit.
        if self.running_bots.contains(bot_id) {
            self.stop_bot(bot_id, cx);
        }

        self.dispose_terminal_sessions();
        self.remove_inputs_with_prefix("followup:");
        let session_id = make_session_id();
        let font_size = if (11.0..=22.0).contains(&self.prefs.terminal_font_size) {
            self.prefs.terminal_font_size
        } else {
            14.0
        };
        let (cols, rows) = self.terminal_ui.borrow().estimate_dims(font_size);
        let takeover_run_id: i64 = 0;
        self.terminal_ui
            .borrow_mut()
            .create_session(&session_id, takeover_run_id, cols, rows);
        let runtime_id = (!bot.config.agent_runtime_id.trim().is_empty())
            .then(|| bot.config.agent_runtime_id.clone());
        let label = t_en(
            self.language,
            "已从后台运行转入交互终端",
            "Taken over from live background run",
        );
        self.terminal_dock = Some(TerminalDockState {
            bot_id: bot.id.clone(),
            bot_name: bot.name.clone(),
            run_id: takeover_run_id,
            run_time: t_en(self.language, "实时接管", "Live takeover"),
            cli_id: sess.cli_id.clone(),
            model: sess.model.clone(),
            runtime_id: runtime_id.clone(),
            question: label,
            session_id: Some(session_id.clone()),
            direct_session: Some(sess.clone()),
            resumed: Some(true),
            status: TerminalStatus::Starting,
            error: String::new(),
            has_output: false,
            layout: TerminalLayout::Split,
        });
        self.bridge.spawn_pty(PtySpawnRequest {
            session_id,
            bot_id: bot.id,
            run_id: takeover_run_id,
            cli_id: sess.cli_id.clone(),
            model: sess.model.clone(),
            runtime_id,
            question: None,
            direct_session: Some(sess),
            is_builder: false,
            available_clis: Vec::new(),
            cols,
            rows,
        });
        self.pending_focus_terminal = true;
        self.wake_activity_ticker();
        self.notify_terminal_canvas(cx);
        cx.notify();
    }

    /// Navigate straight back to the Bot + run that owns the active follow-up dock
    /// and expand it if folded.
    pub fn jump_to_terminal_dock(&mut self, cx: &mut Context<Self>) {
        let Some(dock) = self.terminal_dock.clone() else {
            return;
        };
        if let Some(d) = self.terminal_dock.as_mut() {
            if d.layout == TerminalLayout::Fold {
                d.layout = TerminalLayout::Split;
            }
        }
        self.pending_focus_terminal = true;

        if dock.run_id == BUILDER_RUN_ID {
            self.navigate(CenterMode::BotBuilder, cx);
            self.pending_focus_terminal = true;
            return;
        }
        if dock.run_id <= 0 {
            self.remember_non_settings_center();
            self.center = CenterMode::Bot {
                bot_id: dock.bot_id.clone(),
            };
            self.inspector_collapsed = true;
            self.history_modal_open = false;
            cx.notify();
            return;
        }

        let already_on_run = self
            .active_bot()
            .filter(|b| b.id == dock.bot_id)
            .and_then(|b| self.current_run_for(&b))
            .map(|r| r.id == dock.run_id)
            .unwrap_or(false);
        if already_on_run {
            cx.notify();
            return;
        }

        if let Some(latest) = self
            .latest_runs
            .get(&dock.bot_id)
            .filter(|r| r.id == dock.run_id && !crate::state::is_slim_run(r))
            .cloned()
        {
            self.remember_non_settings_center();
            self.center = CenterMode::Bot {
                bot_id: dock.bot_id.clone(),
            };
            self.selected_snapshot = Some(latest);
            self.expanded_finding_id = None;
            self.inspector_collapsed = true;
            self.history_modal_open = false;
            cx.notify();
            return;
        }

        self.open_saved(&dock.bot_id, dock.run_id, cx);
    }

    pub fn set_terminal_layout(&mut self, layout: TerminalLayout, cx: &mut Context<Self>) {
        let Some(dock) = self.terminal_dock.as_mut() else {
            return;
        };
        if layout == TerminalLayout::Fold
            && matches!(dock.status, TerminalStatus::Exited | TerminalStatus::Error)
        {
            let run_id = dock.run_id;
            let edit = dock.status == TerminalStatus::Error;
            self.finish_terminal(run_id, edit, cx);
            return;
        }
        dock.layout = layout;
        if layout != TerminalLayout::Fold {
            self.pending_focus_terminal = true;
        }
        cx.notify();
    }

    pub fn collapse_follow_up(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(dock) = self.terminal_dock.as_mut() else {
            return false;
        };
        if dock.run_id == BUILDER_RUN_ID || dock.layout == TerminalLayout::Fold {
            return false;
        }
        dock.layout = TerminalLayout::Fold;
        cx.notify();
        true
    }

    pub fn restart_terminal(&mut self, run_id: i64, cx: &mut Context<Self>) {
        if run_id == BUILDER_RUN_ID {
            self.start_builder_session(None, cx);
            return;
        }
        self.relaunch_terminal(run_id, None, cx);
    }

    pub fn apply_terminal_model(&mut self, run_id: i64, model: FollowUpModel, cx: &mut Context<Self>) {
        if run_id == BUILDER_RUN_ID {
            self.bot_builder.selected_model = Some(model.clone());
            if let Some(d) = self.terminal_dock.as_mut().filter(|d| d.run_id == BUILDER_RUN_ID) {
                d.cli_id = model.cli_id;
                d.model = model.model;
                d.runtime_id = model.runtime_id;
            }
            self.start_builder_session(None, cx);
            return;
        }
        let Some(dock) = self.terminal_dock.as_mut() else {
            return;
        };
        if dock.run_id != run_id {
            return;
        }
        dock.cli_id = model.cli_id.clone();
        dock.model = model.model.clone();
        dock.runtime_id = model.runtime_id.clone();
        self.follow_up_choices.insert(run_id, model);
        let is_error = dock.status == TerminalStatus::Error;
        if is_error {
            self.finish_terminal(run_id, true, cx);
        } else {
            self.relaunch_terminal(run_id, None, cx);
        }
    }

    pub fn terminal_confirm_action(
        &mut self,
        title: String,
        action: ConfirmAction,
        cx: &mut Context<Self>,
    ) {
        let immediate = self
            .terminal_dock
            .as_ref()
            .map(|d| matches!(d.status, TerminalStatus::Exited | TerminalStatus::Error))
            .unwrap_or(true);
        if immediate {
            self.run_confirm_action_now(action, cx);
            return;
        }
        let lang = self.language;
        self.confirm_dialog = Some(ConfirmDialogState {
            title,
            message: t_en(
                lang,
                "当前 CLI 进程会停止，终端内容将清空。",
                "This stops the current CLI and clears its output.",
            ),
            confirm_label: String::new(),
            danger: true,
            action,
        });
        // Fill confirm label from title for the dialog's confirm button.
        if let Some(d) = self.confirm_dialog.as_mut() {
            if d.confirm_label.is_empty() {
                d.confirm_label = d.title.clone();
            }
        }
        cx.notify();
    }

    fn run_confirm_action_now(&mut self, action: ConfirmAction, cx: &mut Context<Self>) {
        match action {
            ConfirmAction::TerminalEnd { run_id, edit } => self.finish_terminal(run_id, edit, cx),
            ConfirmAction::TerminalRestart { run_id } => self.restart_terminal(run_id, cx),
            ConfirmAction::TerminalSwitchModel { run_id, model, .. } => {
                self.apply_terminal_model(run_id, model, cx)
            }
            _ => {}
        }
    }

    pub fn handle_terminal_spawned(
        &mut self,
        run_id: i64,
        result: Result<crate::pty::PtySpawnPayload, String>,
    ) {
        let Some(dock) = self.terminal_dock.as_mut() else {
            if let Ok(payload) = result {
                self.bridge.pty_close(&payload.session_id);
            }
            return;
        };
        if dock.run_id != run_id {
            if let Ok(payload) = result {
                self.bridge.pty_close(&payload.session_id);
            }
            return;
        }
        match result {
            Ok(payload) => {
                if dock.status == TerminalStatus::Starting
                    && dock.session_id.as_deref() == Some(payload.session_id.as_str())
                {
                    let work_dir = payload.work_dir.clone();
                    dock.status = TerminalStatus::Running;
                    dock.session_id = Some(payload.session_id);
                    dock.resumed = Some(payload.resumed);
                    if run_id == BUILDER_RUN_ID {
                        self.bot_builder.work_dir = Some(std::path::PathBuf::from(work_dir));
                        self.bot_builder.bundle_stamp = None;
                        self.bot_builder.bundle_status = BuilderBundleStatus::Idle;
                        self.bot_builder.bundle_dirty_since_import = false;
                        self.bot_builder.imported_bot_ids.clear();
                        self.bot_builder.imported_schedule_ids.clear();
                        self.bot_builder.bot_remaps.clear();
                        self.bot_builder.schedule_remaps.clear();
                        self.bot_builder.last_import_warnings.clear();
                        self.wake_activity_ticker();
                    }
                } else {
                    self.bridge.pty_close(&payload.session_id);
                }
            }
            Err(err) => {
                if dock.status == TerminalStatus::Starting {
                    dock.status = TerminalStatus::Error;
                    dock.error = err;
                    dock.session_id = None;
                }
            }
        }
    }

    pub fn schedule_terminal_cleanup(&mut self, run_id: i64, cx: &mut Context<Self>) {
        if run_id == BUILDER_RUN_ID {
            return;
        }
        delay(cx, 60_000, move |this, cx| {
            let current_id = this
                .active_bot()
                .and_then(|b| this.current_run_for(&b))
                .map(|r| r.id);
            let should_cleanup = this
                .terminal_dock
                .as_ref()
                .map(|d| {
                    d.run_id == run_id
                        && d.status == TerminalStatus::Exited
                        && (d.layout == TerminalLayout::Fold || current_id != Some(run_id))
                })
                .unwrap_or(false);
            if should_cleanup {
                this.finish_terminal(run_id, false, cx);
            }
        });
    }

    pub fn dock_visible_for_current(&self) -> Option<TerminalDockState> {
        let dock = self.terminal_dock.clone()?;
        if dock.run_id == BUILDER_RUN_ID {
            return None;
        }
        let bot = self.active_bot()?;
        if dock.bot_id != bot.id || dock.layout == TerminalLayout::Fold {
            return None;
        }
        if dock.run_id <= 0 {
            return Some(dock);
        }
        let run = self.current_run_for(&bot)?;
        if dock.run_id == run.id {
            Some(dock)
        } else {
            None
        }
    }

    // ================== Rendering ==================

    pub fn render_dock(
        &mut self,
        vertical_split: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let dock = self.dock_visible_for_current()?;
        let pal = *theme::palette(self.theme);
        let lang = self.language;
        let run_id = dock.run_id;
        let model = FollowUpModel {
            cli_id: dock.cli_id.clone(),
            model: dock.model.clone(),
            command: String::new(),
            runtime_id: dock.runtime_id.clone(),
        };
        let model_label = self.follow_up_model_label(&model);
        let status_text = match dock.status {
            TerminalStatus::Error => t_en(lang, "启动失败", "Launch failed"),
            TerminalStatus::Exited => t_en(lang, "已退出", "Exited"),
            TerminalStatus::Starting => t_en(lang, "正在启动终端…", "Starting terminal…"),
            TerminalStatus::Running => {
                if !dock.has_output {
                    t_en(lang, "等待 CLI 输出…", "Waiting for CLI output…")
                } else if dock.resumed == Some(true) {
                    t_en(lang, "已衔接原会话", "Resumed")
                } else {
                    t_en(lang, "运行中", "Running")
                }
            }
        };
        let status_color = match dock.status {
            TerminalStatus::Running if dock.has_output => pal.ok,
            TerminalStatus::Error => pal.crit,
            _ => pal.ink_muted,
        };
        let waiting = !dock.has_output
            && !matches!(dock.status, TerminalStatus::Exited | TerminalStatus::Error);

        let mut tools = div().flex().items_center().gap(px(2.)).ml_auto();
        let focus_btn = ui::with_tooltip(
            ui::icon_button(
                "terminal-focus",
                "maximize",
                16.,
                &pal,
                Some(pal.ink_secondary),
            )
            .on_click(cx.listener(|this, _ev, _window, cx| {
                this.set_terminal_layout(TerminalLayout::Focus, cx);
            })),
            t_en(lang, "全屏终端", "Focus terminal"),
        );
        if dock.layout != TerminalLayout::Focus {
            tools = tools.child(focus_btn);
        }
        let compare_btn = ui::with_tooltip(
            ui::icon_button(
                "terminal-compare",
                "panelRight",
                16.,
                &pal,
                Some(pal.ink_secondary),
            )
            .on_click(cx.listener(|this, _ev, _window, cx| {
                this.set_terminal_layout(TerminalLayout::Split, cx);
            })),
            t_en(lang, "分栏对照", "Split view"),
        );
        if dock.layout != TerminalLayout::Split {
            tools = tools.child(compare_btn);
        }
        tools = tools
            .child(
                ui::with_tooltip(
                    ui::icon_button(
                        "terminal-fold",
                        "minus",
                        16.,
                        &pal,
                        Some(pal.ink_secondary),
                    )
                    .on_click(cx.listener(|this, _ev, _window, cx| {
                        this.set_terminal_layout(TerminalLayout::Fold, cx);
                    })),
                    t_en(lang, "折叠到状态条", "Minimize"),
                ),
            )
            .child(
                ui::with_tooltip(
                    ui::icon_button(
                        "terminal-restart",
                        "refresh",
                        16.,
                        &pal,
                        Some(pal.ink_secondary),
                    )
                    .on_click(cx.listener(move |this, _ev, _window, cx| {
                        if this
                            .terminal_dock
                            .as_ref()
                            .map(|d| matches!(d.status, TerminalStatus::Starting | TerminalStatus::Error))
                            .unwrap_or(false)
                        {
                            return;
                        }
                        this.terminal_confirm_action(
                            t_en(this.language, "重新启动", "Restart"),
                            ConfirmAction::TerminalRestart { run_id },
                            cx,
                        );
                    })),
                    t_en(lang, "重启会话", "Restart session"),
                ),
            )
            .child(
                ui::with_tooltip(
                    ui::icon_button(
                        "terminal-end",
                        "square",
                        16.,
                        &pal,
                        Some(pal.ink_secondary),
                    )
                    .on_click(cx.listener(move |this, _ev, _window, cx| {
                        this.terminal_confirm_action(
                            t_en(this.language, "结束会话", "End session"),
                            ConfirmAction::TerminalEnd { run_id, edit: false },
                            cx,
                        );
                    })),
                    t_en(lang, "结束会话", "End session"),
                ),
            );

        let term_btn_bounds_ref = self.terminal_model_btn_bounds.clone();
        let model_btn = div()
            .id("terminal-model-picker")
            .relative()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(6.))
            .py(px(4.))
            .rounded(px(7.))
            .cursor_pointer()
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(pal.ink_secondary)
            .hover(move |s| s.bg(pal.hover_bg))
            .when(dock.status == TerminalStatus::Starting, |this| this.opacity(0.5))
            .child(
                canvas(
                    move |bounds, _w, _c| {
                        *term_btn_bounds_ref.borrow_mut() = Some(bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(icons::icon("spark", 15., pal.ink_secondary))
            .child(
                div()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(model_label),
            )
            .child(icons::icon("chevronDown", 13., pal.ink_muted))
            .on_click(cx.listener(move |this, _ev, _window, cx| {
                if this
                    .terminal_dock
                    .as_ref()
                    .is_some_and(|d| d.status == TerminalStatus::Starting)
                {
                    return;
                }
                let anchor = *this.terminal_model_btn_bounds.borrow();
                this.open_model_picker(
                    crate::state::ModelPickerTarget::TerminalModel { run_id },
                    true,
                    anchor,
                    cx,
                );
            }));

        let header = div()
            .flex()
            .items_center()
            .gap(px(9.))
            .min_h(px(40.))
            .px(px(20.))
            .pt(px(12.))
            .pb(px(6.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .flex_shrink_0()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.ink)
                    .child(icons::icon("spark", 16., pal.ink))
                    .child(t_en(lang, "AI 追问", "Follow-up")),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(12.))
                    .text_color(status_color)
                    .when(waiting, |this| this.opacity(0.0))
                    .child(status_text.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(model_btn)
                    .when(dock.layout != TerminalLayout::Split, |this| {
                        this.child(
                            div()
                                .ml_auto()
                                .text_size(px(12.))
                                .text_color(pal.ink_muted)
                                .child(dock.run_time.clone()),
                        )
                    }),
            )
            .child(tools);

        let question_el = div()
            .mx(px(20.))
            .py(px(14.))
            .border_b_1()
            .border_color(pal.hairline)
            .text_size(px(15.))
            .font_weight(FontWeight::MEDIUM)
            .line_height(px(23.))
            .text_color(pal.ink)
            .child(dock.question.clone());

        let mut body_children: Vec<AnyElement> = Vec::new();
        if !dock.error.is_empty() {
            let error_text = dock.error.clone();
            body_children.push(
                div()
                    .flex_shrink_0()
                    .mx(px(20.))
                    .mt(px(10.))
                    .text_size(px(13.))
                    .text_color(pal.crit)
                    .child(error_text)
                    .into_any_element(),
            );
        }
        if dock.status == TerminalStatus::Error
            || dock.status == TerminalStatus::Exited
            || !dock.error.is_empty()
        {
            let can_edit_question = run_id > 0;
            let btn_label = if can_edit_question {
                t_en(lang, "返回编辑问题", "Edit question")
            } else {
                t_en(lang, "关闭终端", "Close terminal")
            };
            let confirm_title = btn_label.clone();
            body_children.push(
                div()
                    .flex_shrink_0()
                    .mx(px(20.))
                    .mt(px(10.))
                    .child(
                        ui::button(
                            "terminal-edit",
                            btn_label,
                            &pal,
                            ui::BtnKind::Normal,
                            false,
                        )
                        .on_click(cx.listener(move |this, _ev, _window, cx| {
                            this.terminal_confirm_action(
                                confirm_title.clone(),
                                ConfirmAction::TerminalEnd {
                                    run_id,
                                    edit: can_edit_question,
                                },
                                cx,
                            );
                        })),
                    )
                    .into_any_element(),
            );
        }
        let terminal = terminal_element(self, run_id, window, cx);
        let mut follow_body = div()
            .relative()
            .flex_1()
            .min_h(px(0.))
            .p(px(14.))
            .px(px(20.))
            .child(
                div()
                    .size_full()
                    .when(!dock.has_output && dock.status != TerminalStatus::Exited, |this| {
                        this.opacity(0.0)
                    })
                    .child(terminal),
            );
        if waiting {
            follow_body = follow_body.child(
                div()
                    .absolute()
                    .top(px(16.))
                    .left(px(20.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .text_color(pal.ink_secondary)
                    .child(ui::spinner(
                        SharedString::from(format!("terminal-wait-spin-{run_id}")),
                        12.,
                        pal.hairline_strong,
                        pal.sky,
                    ))
                    .child(status_text.clone()),
            );
        } else if self.terminal_display_offset(run_id) > 0 {
            follow_body = follow_body.child(
                div()
                    .id("terminal-jump-bottom")
                    .absolute()
                    .bottom(px(20.))
                    .right(px(26.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(11.))
                    .py(px(6.))
                    .rounded(px(999.))
                    .border_1()
                    .border_color(pal.hairline_strong)
                    .bg(pal.sheet_elevated)
                    .shadow_md()
                    .cursor_pointer()
                    .hover(move |s| s.bg(pal.hover_bg))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(pal.ink)
                    .child(t_en(lang, "回到底部 ↓", "Jump to bottom ↓"))
                    .on_mouse_down(MouseButton::Left, |_ev, _window, cx| {
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(|this, _ev, _window, cx| {
                        this.snap_terminal_to_bottom();
                        cx.notify();
                    })),
            );
        }

        let is_light = self.theme == theme::ThemeKind::Light;
        let _ = is_light;
        let mut dock_el = div()
            .id("dock")
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .when(!vertical_split, |this| this.h_full().border_l_1())
            .when(vertical_split, |this| this.w_full().border_t_1())
            .bg(pal.canvas_bg)
            .border_color(pal.hairline_strong)
            .child(header)
            .child(question_el);
        for child in body_children {
            dock_el = dock_el.child(child);
        }
        dock_el = dock_el.child(follow_body);
        Some(dock_el.into_any_element())
    }

    pub fn render_composer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let pal = *theme::palette(self.theme);
        let lang = self.language;
        let bot = self.active_bot()?;
        let dock = self.terminal_dock.clone();
        let run = self.current_run_for(&bot);
        let here = dock
            .as_ref()
            .map(|d| {
                d.bot_id == bot.id
                    && (d.run_id <= 0 || run.as_ref().map(|r| r.id == d.run_id).unwrap_or(false))
            })
            .unwrap_or(false);
        let dock_visible = here
            && dock
                .as_ref()
                .map(|d| d.layout != TerminalLayout::Fold)
                .unwrap_or(false);
        if dock_visible {
            return None;
        }
        let vw = window.viewport_size().width.as_f32();
        let rail = crate::views::rail_width(vw);
        let inspector_w = if !self.inspector_collapsed {
            self.inspector_width
        } else {
            0.0
        };
        let content_w = (vw - rail - inspector_w).max(280.0);
        let width = (content_w - 48.0).min(980.0);

        if here && dock.as_ref().map(|d| d.layout == TerminalLayout::Fold).unwrap_or(false) {
            let d = dock.unwrap();
            let status = match d.status {
                TerminalStatus::Error => t_en(lang, "启动失败", "Launch failed"),
                TerminalStatus::Exited => t_en(lang, "已退出", "Exited"),
                TerminalStatus::Starting => t_en(lang, "正在启动终端…", "Starting terminal…"),
                TerminalStatus::Running => t_en(lang, "运行中", "Running"),
            };
            let run_id = d.run_id;
            return Some(
                div()
                    .flex()
                    .justify_center()
                    .pt(px(10.))
                    .pb(px(16.))
                    .px(px(24.))
                    .flex_shrink_0()
                    .child(
                        div()
                            .id("resume-terminal")
                            .w(px(width))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .px(px(16.))
                            .py(px(13.))
                            .rounded(px(12.))
                            .border_1()
                            .border_color(pal.hairline_strong)
                            .bg(pal.canvas_bg)
                            .cursor_pointer()
                            .hover(move |s| s.bg(pal.hover_bg))
                            .text_size(px(13.))
                            .text_color(pal.ink)
                            .child(icons::icon("spark", 16., pal.ink))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(t_en(lang, "AI 追问", "Follow-up")),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(pal.ink_muted)
                                    .child(status),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_color(pal.ink_secondary)
                                    .child(d.question.clone()),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .child(t_en(lang, "继续追问", "Resume"))
                                    .child(icons::icon("chevronDown", 14., pal.ink_muted)),
                            )
                            .on_click(cx.listener(move |this, _ev, _window, cx| {
                                this.set_terminal_layout(TerminalLayout::Split, cx);
                                let _ = run_id;
                            })),
                    )
                    .into_any_element(),
            );
        }
        if dock_visible {
            return None;
        }
        let run = run?;
        if !(self.selected_snapshot.is_some() || !self.running_bots.contains(&bot.id)) {
            return None;
        }
        let run_id = run.id;
        let model = self.selected_follow_up_model(&bot, &run);
        let model_label = model
            .as_ref()
            .map(|m| self.follow_up_model_label(m))
            .unwrap_or_else(|| t_en(lang, "选择模型", "Choose model"));
        let input_key = format!("followup:ask:{run_id}");
        let default_q = self
            .follow_up_questions
            .get(&run_id)
            .cloned()
            .unwrap_or_default();
        let input_entity = self.multi_input(
            &input_key,
            &default_q,
            &t_en(lang, "对这次结果继续提问…", "Ask about this result…"),
            1,
            window,
            cx,
        );
        let current_text = input_entity.read(cx).value().to_string();
        let can_send = !current_text.trim().is_empty();

        let textarea = div()
            .w_full()
            .min_h(px(34.))
            .child(
                Textarea::new(&input_entity)
                    .appearance(false)
                    .bordered(false)
                    .h(px(34.))
                    .w_full()
                    .bg(pal.canvas_bg)
                    .text_color(pal.ink)
                    .text_size(px(15.)),
            );

        let model_btn = div()
            .id("ask-model")
            .flex()
            .items_center()
            .gap(px(7.))
            .px(px(9.))
            .py(px(6.))
            .rounded(px(8.))
            .bg(pal.well_bg)
            .cursor_pointer()
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(pal.ink_secondary)
            .hover(move |s| s.bg(pal.active_bg))
            .child(icons::icon("spark", 15., pal.ink_secondary))
            .child(
                div()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(model_label),
            )
            .child(icons::icon("chevronDown", 13., pal.ink_muted))
            .on_click(cx.listener(move |this, _ev, _window, cx| {
                let anchor = *this.composer_bounds.borrow();
                this.open_model_picker(
                    crate::state::ModelPickerTarget::FollowUp {
                        run_id,
                        submit_question: None,
                    },
                    true,
                    anchor,
                    cx,
                );
            }));

        let send_btn = div()
            .id("ask-send")
            .size(px(32.))
            .rounded(px(16.))
            .flex()
            .items_center()
            .justify_center()
            .bg(pal.primary_bg)
            .text_color(pal.primary_fg)
            .when(can_send, |this| this.cursor_pointer())
            .when(!can_send, |this| this.opacity(0.32))
            .child(icons::icon("arrowUp", 19., pal.primary_fg))
            .on_click(cx.listener(move |this, _ev, window, cx| {
                let key = format!("followup:ask:{run_id}");
                let q = this.input_value(&key, cx).trim().to_string();
                if q.is_empty() {
                    return;
                }
                this.follow_up_questions.insert(run_id, q.clone());
                this.remove_inputs_with_prefix(&format!("followup:ask:{run_id}"));
                let _ = window;
                this.send_follow_up_question(q, cx);
            }));

        let composer_bounds_ref = self.composer_bounds.clone();
        let card = div()
            .relative()
            .w(px(width))
            .flex()
            .flex_col()
            .gap(px(6.))
            .px(px(12.))
            .pt(px(11.))
            .pb(px(10.))
            .rounded(px(18.))
            .border_1()
            .border_color(pal.hairline_strong)
            .bg(pal.canvas_bg)
            .child(
                canvas(
                    move |bounds, _w, _c| {
                        *composer_bounds_ref.borrow_mut() = Some(bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(textarea)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .mt(px(6.))
                    .child(model_btn)
                    .child(send_btn),
            );

        let other_active_dock = dock.as_ref().filter(|_| !here).cloned();
        Some(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .pt(px(10.))
                .pb(px(20.))
                .px(px(24.))
                .flex_shrink_0()
                .when_some(other_active_dock, |this, other| {
                    let is_live = matches!(
                        other.status,
                        TerminalStatus::Starting | TerminalStatus::Running
                    );
                    let dot_color = if is_live { pal.ok } else { pal.ink_muted };
                    let label = if lang == UiLanguage::En {
                        if other.run_time.is_empty() {
                            format!("Active follow-up · {}", other.bot_name)
                        } else {
                            format!("Active follow-up · {} ({})", other.bot_name, other.run_time)
                        }
                    } else if other.run_time.is_empty() {
                        format!("后台有进行中的追问 · {}", other.bot_name)
                    } else {
                        format!("后台有进行中的追问 · {}（{}）", other.bot_name, other.run_time)
                    };
                    this.child(
                        div()
                            .id("composer-jump-active-followup")
                            .w(px(width))
                            .px(px(14.))
                            .py(px(8.))
                            .rounded(px(10.))
                            .border_1()
                            .border_color(pal.hairline_strong)
                            .bg(pal.sky_tint)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.))
                            .cursor_pointer()
                            .hover(move |s| s.bg(pal.hover_bg))
                            .on_click(cx.listener(|this, _ev, _window, cx| {
                                this.jump_to_terminal_dock(cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .min_w(px(0.))
                                    .flex_1()
                                    .child(
                                        div()
                                            .w(px(7.))
                                            .h(px(7.))
                                            .rounded(px(99.))
                                            .bg(dot_color)
                                            .flex_shrink_0(),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(pal.ink)
                                            .truncate()
                                            .child(label),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(pal.sky)
                                    .child(t_en(lang, "返回原对话 →", "Return to session →")),
                            ),
                    )
                })
                .child(card)
                .into_any_element(),
        )
    }
}

