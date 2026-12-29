use std::time::{SystemTime, UNIX_EPOCH};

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
use crate::state::{AppState, ModelPickerTarget};
use crate::terminal::terminal_element;
use crate::theme;
use crate::ui;
use crate::views::model_picker::model_name;

pub(crate) fn make_session_id() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0x12345678);
    let mut s = now ^ (now.rotate_left(17) ^ 0x9e3779b97f4a7c15);
    let mut next = || { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s };
    let (a, b, c, d) = (next(), next(), next(), next());
    format!("{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}", (a & 0xffff_ffff) as u32, ((a >> 32) & 0xffff) as u16, ((b >> 16) & 0x0fff) as u16, ((b & 0xffff) as u16) | 0x8000, ((c as u128) << 16 | (d as u128 & 0xffff)) & 0xffff_ffff_ffff)
}

fn term_status_label(lang: UiLanguage, s: TerminalStatus, has_output: bool, resumed: Option<bool>) -> String {
    match s {
        TerminalStatus::Error => t_en(lang, "启动失败", "Launch failed"),
        TerminalStatus::Exited => t_en(lang, "已退出", "Exited"),
        TerminalStatus::Starting => t_en(lang, "正在启动终端…", "Starting terminal…"),
        TerminalStatus::Running => if !has_output { t_en(lang, "等待 CLI 输出…", "Waiting for CLI output…") }
            else if resumed == Some(true) { t_en(lang, "已衔接原会话", "Resumed") } else { t_en(lang, "运行中", "Running") },
    }
}

impl AppState {
    pub fn selected_follow_up_model(&self, bot: &BotRecord, run: &BotRunRecord) -> Option<FollowUpModel> {
        if let Some(p) = self.follow_up_choices.get(&run.id) { return Some(p.clone()); }
        let prior = saved_run_session(run).or_else(|| bot.config.agent_runtime.as_ref().map(|r| (r.cli_id.clone(), r.model.clone())));
        if let Some((cli_id, model)) = prior {
            let s = self.settings.as_ref();
            let profiles: Vec<_> = s.map(|s| s.agent_runtimes.iter().filter(|r| r.cli_id == cli_id).collect()).unwrap_or_default();
            let wanted = if !bot.config.agent_runtime_id.is_empty() { bot.config.agent_runtime_id.as_str() }
                else { s.map(|s| s.default_agent_runtime_id.as_str()).unwrap_or("") };
            let prof = (!wanted.is_empty()).then(|| profiles.iter().find(|r| r.id == wanted).copied()).flatten()
                .or_else(|| (profiles.len() == 1).then(|| profiles[0]));
            return Some(FollowUpModel { cli_id, model, command: String::new(), runtime_id: prof.map(|p| p.id.clone()) });
        }
        let last = self.prefs.last_follow_up_model()?;
        if let Some(rid) = last.runtime_id.as_ref() {
            if !self.settings.as_ref().is_some_and(|s| s.agent_runtimes.iter().any(|r| &r.id == rid && r.cli_id == last.cli_id)) { return None; }
        }
        Some(last)
    }

    pub fn follow_up_model_label(&self, model: &FollowUpModel) -> String {
        let base = model_name(self, &model.cli_id, &model.model);
        match model.runtime_id.as_ref().and_then(|rid| self.settings.as_ref()?.agent_runtimes.iter().find(|r| &r.id == rid)) {
            Some(env) => format!("{base} · {}", if env.name.is_empty() { &env.id } else { &env.name }),
            None => base,
        }
    }

    pub fn quote_into_follow_up(&mut self, snippet: String, window: &mut Window, cx: &mut Context<Self>) {
        let trimmed = snippet.trim();
        if trimmed.is_empty() { return; }
        let lang = self.language;
        if let Some(dock) = self.dock_visible_for_current() {
            if dock.status == TerminalStatus::Running {
                if let Some(sid) = dock.session_id {
                    self.bridge.pty_write(sid, format!("{trimmed} ").into_bytes());
                    self.pending_focus_terminal = true;
                    self.toast(t_en(lang, "已插入到右侧终端", "Inserted into terminal"));
                    cx.notify();
                    return;
                }
            }
        }
        let Some(bot) = self.active_bot() else { return };
        let Some(run) = self.current_run_for(&bot) else { return };
        let key = format!("followup:ask:{}", run.id);
        let existing = self.input_ref(&key).map(|r| r.value(cx))
            .or_else(|| self.follow_up_questions.get(&run.id).cloned())
            .unwrap_or_default();
        let next = if existing.trim().is_empty() {
            trimmed.to_string()
        } else {
            format!("{}\n{trimmed}", existing.trim_end())
        };
        self.follow_up_questions.insert(run.id, next.clone());
        if let Some(input_ref) = self.input_ref(&key) {
            input_ref.set_value(&next, window, cx);
        }
        self.toast(t_en(lang, "已引用到下方追问框", "Quoted into follow-up"));
        cx.notify();
    }

    pub fn send_follow_up_question(&mut self, question: String, cx: &mut Context<Self>) {
        let Some(bot) = self.active_bot() else { return };
        let Some(run) = self.current_run_for(&bot) else { return };
        let trimmed = question.trim().to_string();
        if trimmed.is_empty() { return; }
        match self.selected_follow_up_model(&bot, &run) {
            Some(model) => self.start_follow_up_with_model(run.id, model, trimmed, cx),
            None => {
                self.follow_up_questions.insert(run.id, trimmed.clone());
                let anchor = *self.composer_bounds.borrow();
                self.open_model_picker(ModelPickerTarget::FollowUp { run_id: run.id, submit_question: Some(trimmed) }, true, anchor, cx);
            }
        }
    }

    pub fn start_follow_up_with_model(&mut self, run_id: i64, model: FollowUpModel, question: String, cx: &mut Context<Self>) {
        let Some(bot) = self.active_bot() else { return };
        if self.current_run_for(&bot).is_none_or(|r| r.id != run_id) { return; }
        if let Some(other) = self.terminal_dock.as_ref().filter(|d| matches!(d.status, TerminalStatus::Starting | TerminalStatus::Running)) {
            let msg = if self.language == UiLanguage::En { format!("End the session for {} at {} and send the new question?", other.bot_name, other.run_time) }
                else { format!("将结束「{}」{} 的追问，并发送新问题。", other.bot_name, other.run_time) };
            self.confirm_dialog = Some(ConfirmDialogState {
                title: t_en(self.language, "切换追问会话", "Switch sessions"), message: msg,
                confirm_label: t_en(self.language, "结束并发送", "End and send"), danger: false,
                action: ConfirmAction::TerminalSendNew { bot_id: bot.id, run_id, model, question },
            });
            cx.notify(); return;
        }
        self.begin_terminal(&bot.id, run_id, model, Some(question), cx);
    }

    fn alloc_terminal_session(&self, run_id: i64) -> (String, u16, u16) {
        let sid = make_session_id();
        let fs = if (11.0..=22.0).contains(&self.prefs.terminal_font_size) { self.prefs.terminal_font_size } else { 14.0 };
        let (cols, rows) = self.terminal_ui.borrow().estimate_dims(fs);
        self.terminal_ui.borrow_mut().create_session(&sid, run_id, cols, rows);
        (sid, cols, rows)
    }

    pub fn begin_terminal(&mut self, bot_id: &str, run_id: i64, model: FollowUpModel, question: Option<String>, cx: &mut Context<Self>) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id).cloned() else { return };
        let run_time = self.entries.iter().find(|e| e.id == run_id && e.bot_id == bot_id).map(|e| e.finished_at.as_str())
            .or_else(|| self.selected_snapshot.as_ref().filter(|r| r.id == run_id && r.bot_id == bot_id).map(|r| r.finished_at.as_str()))
            .and_then(|s| s.get(5..16)).map(|s| s.replace('T', " ")).unwrap_or_default();
        self.dispose_terminal_sessions();
        self.bot_builder.reset_session();
        self.remove_inputs_with_prefix("followup:");
        let (session_id, cols, rows) = self.alloc_terminal_session(run_id);
        let dq = question.clone().unwrap_or_default();
        self.follow_up_sent_question = dq.clone();
        if self.selected_snapshot.as_ref().is_none_or(|r| r.id != run_id) {
            if let Some(latest) = self.latest_runs.get(bot_id).filter(|r| r.id == run_id).cloned() { self.selected_snapshot = Some(latest); }
        }
        self.terminal_dock = Some(TerminalDockState {
            bot_id: bot.id.clone(), bot_name: bot.name, run_id, run_time, cli_id: model.cli_id.clone(),
            model: model.model.clone(), runtime_id: model.runtime_id.clone(), question: dq,
            session_id: Some(session_id.clone()), direct_session: None, resumed: None,
            status: TerminalStatus::Starting, error: String::new(), has_output: false, layout: TerminalLayout::Split,
        });
        self.bridge.spawn_pty(PtySpawnRequest {
            session_id, bot_id: bot.id, run_id, cli_id: model.cli_id, model: model.model,
            runtime_id: model.runtime_id, question, direct_session: None, is_builder: false, available_clis: Vec::new(), cols, rows,
        });
        self.pending_focus_terminal = true; self.wake_activity_ticker(); self.notify_terminal_canvas(cx); cx.notify();
    }

    pub(crate) fn dispose_terminal_sessions(&mut self) {
        if let Some(dock) = self.terminal_dock.as_ref() {
            if let Some(sid) = dock.session_id.as_ref() { self.bridge.pty_close(sid); }
            self.terminal_ui.borrow_mut().remove_run(dock.run_id);
        }
    }

    pub fn relaunch_terminal(&mut self, run_id: i64, question: Option<String>, cx: &mut Context<Self>) {
        let Some(dock) = self.terminal_dock.clone().filter(|d| d.run_id == run_id) else { return };
        self.dispose_terminal_sessions();
        self.bot_builder.reset_session();
        let (session_id, cols, rows) = self.alloc_terminal_session(run_id);
        if let Some(d) = self.terminal_dock.as_mut() {
            d.session_id = Some(session_id.clone()); d.status = TerminalStatus::Starting;
            d.error.clear(); d.has_output = false; d.resumed = None;
            if let Some(ref q) = question { d.question = q.clone(); }
        }
        self.bridge.spawn_pty(PtySpawnRequest {
            session_id, bot_id: dock.bot_id, run_id, cli_id: dock.cli_id, model: dock.model,
            runtime_id: dock.runtime_id, question, direct_session: dock.direct_session, is_builder: false, available_clis: Vec::new(), cols, rows,
        });
        self.pending_focus_terminal = true; self.wake_activity_ticker(); self.notify_terminal_canvas(cx); cx.notify();
    }

    pub fn finish_terminal(&mut self, run_id: i64, edit: bool, cx: &mut Context<Self>) {
        let Some(dock) = self.terminal_dock.clone().filter(|d| d.run_id == run_id) else { return };
        if let Some(sid) = dock.session_id.as_ref() { self.bridge.pty_close(sid); }
        self.terminal_ui.borrow_mut().remove_run(run_id);
        if run_id > 0 {
            if edit { self.follow_up_questions.insert(run_id, dock.question); } else { self.follow_up_questions.remove(&run_id); }
        }
        if run_id == BUILDER_RUN_ID {
            let first = self.bot_builder.imported_bot_ids.first().cloned();
            self.bot_builder.reset_session(); self.terminal_dock = None;
            if matches!(self.center, CenterMode::BotBuilder) {
                match first.filter(|id| self.bots.iter().any(|b| b.id == *id)) {
                    Some(bid) => self.navigate(CenterMode::Bot { bot_id: bid }, cx),
                    None => self.navigate(CenterMode::Inbox, cx),
                }
            }
            cx.notify(); return;
        }
        self.bot_builder.reset_session();
        self.terminal_dock = None;
        if self.selected_snapshot.as_ref().is_some_and(|r| r.id == run_id)
            && self.latest_runs.get(&dock.bot_id).is_some_and(|r| r.id == run_id) { self.selected_snapshot = None; }
        cx.notify();
    }

    pub fn pin_active_terminal_snapshot(&mut self) {
        let Some(dock) = self.terminal_dock.as_ref() else { return };
        if self.selected_snapshot.is_some() || !self.active_bot().is_some_and(|b| b.id == dock.bot_id) { return; }
        if let Some(latest) = self.latest_runs.get(&dock.bot_id).filter(|r| r.id == dock.run_id).cloned() { self.selected_snapshot = Some(latest); }
    }

    pub fn take_over_running_bot(&mut self, bot_id: &str, cx: &mut Context<Self>) {
        let Some(sess) = self.running_sessions.remove(bot_id) else {
            self.toast(t_en(self.language, "会话尚未建立，请稍候再试", "Session is not ready yet; try again in a moment")); cx.notify(); return;
        };
        if faro_core::agent_cli::resume_cli_args(&sess.cli_id, &sess.model, &sess.session_id).is_none() {
            self.toast(t_en(self.language, "当前 CLI 暂不支持中途转入交互终端", "This CLI does not support resuming into an interactive terminal")); cx.notify(); return;
        }
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id).cloned() else { return };
        if self.running_bots.contains(bot_id) { self.stop_bot(bot_id, cx); }
        self.dispose_terminal_sessions(); self.bot_builder.reset_session(); self.remove_inputs_with_prefix("followup:");
        let (session_id, cols, rows) = self.alloc_terminal_session(0);
        let runtime_id = (!bot.config.agent_runtime_id.trim().is_empty()).then(|| bot.config.agent_runtime_id.clone());
        self.terminal_dock = Some(TerminalDockState {
            bot_id: bot.id.clone(), bot_name: bot.name, run_id: 0,
            run_time: t_en(self.language, "实时接管", "Live takeover"), cli_id: sess.cli_id.clone(),
            model: sess.model.clone(), runtime_id: runtime_id.clone(),
            question: t_en(self.language, "已从后台运行转入交互终端", "Taken over from live background run"),
            session_id: Some(session_id.clone()), direct_session: Some(sess.clone()), resumed: Some(true),
            status: TerminalStatus::Starting, error: String::new(), has_output: false, layout: TerminalLayout::Split,
        });
        self.bridge.spawn_pty(PtySpawnRequest {
            session_id, bot_id: bot.id, run_id: 0, cli_id: sess.cli_id.clone(), model: sess.model.clone(),
            runtime_id, question: None, direct_session: Some(sess), is_builder: false, available_clis: Vec::new(), cols, rows,
        });
        self.pending_focus_terminal = true; self.wake_activity_ticker(); self.notify_terminal_canvas(cx); cx.notify();
    }

    pub fn jump_to_terminal_dock(&mut self, cx: &mut Context<Self>) {
        let Some(dock) = self.terminal_dock.clone() else { return };
        if let Some(d) = self.terminal_dock.as_mut().filter(|d| d.layout == TerminalLayout::Fold) { d.layout = TerminalLayout::Split; }
        self.pending_focus_terminal = true;
        if dock.run_id == BUILDER_RUN_ID { self.navigate(CenterMode::BotBuilder, cx); self.pending_focus_terminal = true; return; }
        if dock.run_id <= 0 {
            self.remember_non_settings_center(); self.center = CenterMode::Bot { bot_id: dock.bot_id };
            self.inspector_collapsed = true; self.history_modal_open = false; cx.notify(); return;
        }
        if self.active_bot().filter(|b| b.id == dock.bot_id).and_then(|b| self.current_run_for(&b)).is_some_and(|r| r.id == dock.run_id) { cx.notify(); return; }
        if let Some(latest) = self.latest_runs.get(&dock.bot_id).filter(|r| r.id == dock.run_id && !crate::state::is_slim_run(r)).cloned() {
            self.remember_non_settings_center(); self.center = CenterMode::Bot { bot_id: dock.bot_id };
            self.selected_snapshot = Some(latest); self.expanded_finding_id = None;
            self.inspector_collapsed = true; self.history_modal_open = false; cx.notify(); return;
        }
        self.open_saved(&dock.bot_id, dock.run_id, cx);
    }

    pub fn set_terminal_layout(&mut self, layout: TerminalLayout, cx: &mut Context<Self>) {
        let Some(dock) = self.terminal_dock.as_mut() else { return };
        if layout == TerminalLayout::Fold && matches!(dock.status, TerminalStatus::Exited | TerminalStatus::Error) {
            let (rid, edit) = (dock.run_id, dock.status == TerminalStatus::Error);
            self.finish_terminal(rid, edit, cx); return;
        }
        dock.layout = layout;
        if layout != TerminalLayout::Fold { self.pending_focus_terminal = true; }
        cx.notify();
    }

    pub fn collapse_follow_up(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(dock) = self.terminal_dock.as_mut().filter(|d| d.run_id != BUILDER_RUN_ID && d.layout != TerminalLayout::Fold) else { return false };
        dock.layout = TerminalLayout::Fold; cx.notify(); true
    }

    pub fn restart_terminal(&mut self, run_id: i64, cx: &mut Context<Self>) {
        if run_id == BUILDER_RUN_ID { self.start_builder_session(None, cx); } else { self.relaunch_terminal(run_id, None, cx); }
    }

    pub fn apply_terminal_model(&mut self, run_id: i64, model: FollowUpModel, cx: &mut Context<Self>) {
        if run_id == BUILDER_RUN_ID {
            self.bot_builder.selected_model = Some(model.clone());
            if let Some(d) = self.terminal_dock.as_mut().filter(|d| d.run_id == BUILDER_RUN_ID) {
                d.cli_id = model.cli_id; d.model = model.model; d.runtime_id = model.runtime_id;
            }
            self.start_builder_session(None, cx); return;
        }
        let Some(dock) = self.terminal_dock.as_mut().filter(|d| d.run_id == run_id) else { return };
        dock.cli_id = model.cli_id.clone(); dock.model = model.model.clone(); dock.runtime_id = model.runtime_id.clone();
        let is_err = dock.status == TerminalStatus::Error;
        self.follow_up_choices.insert(run_id, model);
        if is_err { self.finish_terminal(run_id, true, cx); } else { self.relaunch_terminal(run_id, None, cx); }
    }

    pub fn terminal_confirm_action(&mut self, title: String, action: ConfirmAction, cx: &mut Context<Self>) {
        if self.terminal_dock.as_ref().is_none_or(|d| matches!(d.status, TerminalStatus::Exited | TerminalStatus::Error)) {
            match action {
                ConfirmAction::TerminalEnd { run_id, edit } => self.finish_terminal(run_id, edit, cx),
                ConfirmAction::TerminalRestart { run_id } => self.restart_terminal(run_id, cx),
                ConfirmAction::TerminalSwitchModel { run_id, model, .. } => self.apply_terminal_model(run_id, model, cx),
                _ => {}
            }
            return;
        }
        self.confirm_dialog = Some(ConfirmDialogState {
            confirm_label: title.clone(), title,
            message: t_en(self.language, "当前 CLI 进程会停止，终端内容将清空。", "This stops the current CLI and clears its output."),
            danger: true, action,
        });
        cx.notify();
    }

    pub fn handle_terminal_spawned(&mut self, run_id: i64, result: Result<crate::pty::PtySpawnPayload, String>) {
        let Some(dock) = self.terminal_dock.as_mut().filter(|d| d.run_id == run_id) else {
            if let Ok(p) = result { self.bridge.pty_close(&p.session_id); }
            return;
        };
        match result {
            Ok(p) if dock.status == TerminalStatus::Starting && dock.session_id.as_deref() == Some(p.session_id.as_str()) => {
                let bot_id = dock.bot_id.clone();
                dock.status = TerminalStatus::Running; dock.session_id = Some(p.session_id); dock.resumed = Some(p.resumed);
                if run_id == BUILDER_RUN_ID {
                    let prev_model = self.bot_builder.selected_model.take();
                    self.bot_builder = BotBuilderState { selected_model: prev_model, work_dir: Some(std::path::PathBuf::from(p.work_dir)), ..Default::default() };
                    self.wake_activity_ticker();
                } else if let Some(bdir) = p.bundle_dir {
                    let prev_model = self.bot_builder.selected_model.take();
                    let imported_schedule_ids = self.schedules.iter()
                        .filter(|s| s.bot_ids.iter().any(|id| id == &bot_id)).map(|s| s.id.clone()).collect();
                    self.bot_builder = BotBuilderState {
                        selected_model: prev_model,
                        work_dir: Some(std::path::PathBuf::from(bdir)),
                        imported_bot_ids: vec![bot_id],
                        imported_schedule_ids,
                        ..Default::default()
                    };
                    self.wake_activity_ticker();
                }
            }
            Ok(p) => self.bridge.pty_close(&p.session_id),
            Err(err) if dock.status == TerminalStatus::Starting => { dock.status = TerminalStatus::Error; dock.error = err; dock.session_id = None; }
            Err(_) => {}
        }
    }

    pub fn schedule_terminal_cleanup(&mut self, run_id: i64, cx: &mut Context<Self>) {
        if run_id == BUILDER_RUN_ID { return; }
        delay(cx, 60_000, move |this, cx| {
            let cur_id = this.active_bot().and_then(|b| this.current_run_for(&b)).map(|r| r.id);
            if this.terminal_dock.as_ref().is_some_and(|d| d.run_id == run_id && d.status == TerminalStatus::Exited && (d.layout == TerminalLayout::Fold || cur_id != Some(run_id))) {
                this.finish_terminal(run_id, false, cx);
            }
        });
    }

    pub fn dock_visible_for_current(&self) -> Option<TerminalDockState> {
        let dock = self.terminal_dock.clone().filter(|d| d.run_id != BUILDER_RUN_ID && d.layout != TerminalLayout::Fold)?;
        let bot = self.active_bot().filter(|b| b.id == dock.bot_id)?;
        (dock.run_id <= 0 || self.current_run_for(&bot).is_some_and(|r| r.id == dock.run_id)).then_some(dock)
    }

    pub fn render_dock(&mut self, vertical_split: bool, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dock = self.dock_visible_for_current()?;
        let (pal, lang, run_id) = (*theme::palette(self.theme), self.language, dock.run_id);
        let model_label = self.follow_up_model_label(&FollowUpModel { cli_id: dock.cli_id.clone(), model: dock.model.clone(), command: String::new(), runtime_id: dock.runtime_id.clone() });
        let status_text = term_status_label(lang, dock.status, dock.has_output, dock.resumed);
        let status_color = match dock.status { TerminalStatus::Running if dock.has_output => pal.ok, TerminalStatus::Error => pal.crit, _ => pal.ink_muted };
        let waiting = !dock.has_output && !matches!(dock.status, TerminalStatus::Exited | TerminalStatus::Error);

        let tools = ui::hstack(2.).ml_auto()
            .when(dock.layout != TerminalLayout::Focus, |el| el.child(ui::with_tooltip(ui::icon_button("terminal-focus", "maximize", 16., &pal, Some(pal.ink_secondary)).on_click(cx.listener(|this, _, _, cx| this.set_terminal_layout(TerminalLayout::Focus, cx))), t_en(lang, "全屏终端", "Focus terminal"))))
            .when(dock.layout != TerminalLayout::Split, |el| el.child(ui::with_tooltip(ui::icon_button("terminal-compare", "panelRight", 16., &pal, Some(pal.ink_secondary)).on_click(cx.listener(|this, _, _, cx| this.set_terminal_layout(TerminalLayout::Split, cx))), t_en(lang, "分栏对照", "Split view"))))
            .child(ui::with_tooltip(ui::icon_button("terminal-fold", "minus", 16., &pal, Some(pal.ink_secondary)).on_click(cx.listener(|this, _, _, cx| this.set_terminal_layout(TerminalLayout::Fold, cx))), t_en(lang, "折叠到状态条", "Minimize")))
            .child(ui::with_tooltip(ui::icon_button("terminal-restart", "refresh", 16., &pal, Some(pal.ink_secondary)).on_click(cx.listener(move |this, _, _, cx| {
                if !this.terminal_dock.as_ref().is_some_and(|d| matches!(d.status, TerminalStatus::Starting | TerminalStatus::Error)) {
                    this.terminal_confirm_action(t_en(this.language, "重新启动", "Restart"), ConfirmAction::TerminalRestart { run_id }, cx);
                }
            })), t_en(lang, "重启会话", "Restart session")))
            .child(ui::with_tooltip(ui::icon_button("terminal-end", "square", 16., &pal, Some(pal.ink_secondary)).on_click(cx.listener(move |this, _, _, cx| {
                this.terminal_confirm_action(t_en(this.language, "结束会话", "End session"), ConfirmAction::TerminalEnd { run_id, edit: false }, cx);
            })), t_en(lang, "结束会话", "End session")));

        let bounds_ref = self.terminal_model_btn_bounds.clone();
        let model_btn = ui::hstack(6.).id("terminal-model-picker").relative().px(px(6.)).py(px(4.)).rounded(px(7.)).cursor_pointer()
            .text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(pal.ink_secondary).hover(move |s| s.bg(pal.hover_bg))
            .when(dock.status == TerminalStatus::Starting, |el| el.opacity(0.5))
            .child(canvas(move |b, _, _| { *bounds_ref.borrow_mut() = Some(b); }, |_, _, _, _| {}).absolute().inset_0())
            .child(icons::icon("spark", 15., pal.ink_secondary))
            .child(div().overflow_hidden().text_ellipsis().whitespace_nowrap().child(model_label))
            .child(icons::icon("chevronDown", 13., pal.ink_muted))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.terminal_dock.as_ref().is_some_and(|d| d.status == TerminalStatus::Starting) {
                    let anchor = *this.terminal_model_btn_bounds.borrow();
                    this.open_model_picker(ModelPickerTarget::TerminalModel { run_id }, true, anchor, cx);
                }
            }));

        let header = ui::hstack(9.).min_h(px(40.)).px(px(20.)).pt(px(12.)).pb(px(6.))
            .child(ui::hstack(7.).flex_shrink_0().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink)
                .child(icons::icon("spark", 16., pal.ink)).child(t_en(lang, "AI 追问", "Follow-up")))
            .child(div().flex_shrink_0().text_size(px(12.)).text_color(status_color).when(waiting, |el| el.opacity(0.0)).child(status_text.clone()))
            .child(ui::hstack(10.).flex_1().min_w(px(0.)).child(model_btn)
                .when(dock.layout != TerminalLayout::Split, |el| el.child(div().ml_auto().text_size(px(12.)).text_color(pal.ink_muted).child(dock.run_time.clone()))))
            .child(tools);

        let show_edit = matches!(dock.status, TerminalStatus::Error | TerminalStatus::Exited) || !dock.error.is_empty();
        let terminal = terminal_element(self, run_id, window, cx);
        let mut follow_body = div().relative().flex_1().min_h(px(0.)).p(px(14.)).px(px(20.))
            .child(div().size_full().when(!dock.has_output && dock.status != TerminalStatus::Exited, |el| el.opacity(0.0)).child(terminal));
        if waiting {
            follow_body = follow_body.child(ui::hstack(8.).absolute().top(px(16.)).left(px(20.)).text_size(px(13.)).text_color(pal.ink_secondary)
                .child(ui::spinner_opt(SharedString::from(format!("terminal-wait-spin-{run_id}")), 12., pal.hairline_strong, pal.sky, self.reduced_motion)).child(status_text));
        } else if self.terminal_display_offset(run_id) > 0 {
            follow_body = follow_body.child(ui::hstack(6.).id("terminal-jump-bottom").absolute().bottom(px(20.)).right(px(26.)).px(px(11.)).py(px(6.))
                .rounded(px(999.)).border_1().border_color(pal.hairline_strong).bg(pal.sheet_elevated).shadow_md().cursor_pointer()
                .hover(move |s| s.bg(pal.hover_bg)).text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(pal.ink)
                .child(t_en(lang, "回到底部 ↓", "Jump to bottom ↓"))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, _, cx| { this.snap_terminal_to_bottom(); cx.notify(); })));
        }

        let is_live = matches!(dock.status, TerminalStatus::Starting | TerminalStatus::Running);
        let bundle_bar = crate::views::bot_builder::render_bundle_bar(self, &pal, lang, is_live, true, cx);
        let mut dock_el = ui::vstack(0.).id("dock").flex_1().min_w(px(0.)).min_h(px(0.))
            .when(!vertical_split, |el| el.h_full().border_l_1()).when(vertical_split, |el| el.w_full().border_t_1())
            .bg(pal.canvas_bg).border_color(pal.hairline_strong).child(header)
            .child(div().mx(px(20.)).py(px(14.)).border_b_1().border_color(pal.hairline).text_size(px(15.)).font_weight(FontWeight::MEDIUM).line_height(px(23.)).text_color(pal.ink).child(dock.question))
            .when_some(bundle_bar, |el, b| el.child(b))
            .when(!dock.error.is_empty(), |el| el.child(div().flex_shrink_0().mx(px(20.)).mt(px(10.)).text_size(px(13.)).text_color(pal.crit).child(dock.error.clone())));
        if show_edit {
            let can_edit = run_id > 0;
            let lbl = if can_edit { t_en(lang, "返回编辑问题", "Edit question") } else { t_en(lang, "关闭终端", "Close terminal") };
            dock_el = dock_el.child(div().flex_shrink_0().mx(px(20.)).mt(px(10.)).child(
                ui::button("terminal-edit", lbl.clone(), &pal, ui::BtnKind::Normal, false)
                    .on_click(cx.listener(move |this, _, _, cx| this.terminal_confirm_action(lbl.clone(), ConfirmAction::TerminalEnd { run_id, edit: can_edit }, cx)))));
        }
        Some(dock_el.child(follow_body).into_any_element())
    }

    pub fn render_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (pal, lang, bot) = (*theme::palette(self.theme), self.language, self.active_bot()?);
        let dock = self.terminal_dock.clone();
        let run = self.current_run_for(&bot);
        let here = dock.as_ref().is_some_and(|d| d.bot_id == bot.id && (d.run_id <= 0 || run.as_ref().is_some_and(|r| r.id == d.run_id)));
        if here && dock.as_ref().is_some_and(|d| d.layout != TerminalLayout::Fold) { return None; }
        let vw = window.viewport_size().width.as_f32();
        let width = ((vw - crate::views::rail_width(vw) - if !self.inspector_collapsed { self.inspector_width } else { 0.0 }).max(280.0) - 48.0).min(980.0);

        if here {
            let d = dock.unwrap();
            let status = term_status_label(lang, d.status, true, d.resumed);
            return Some(div().flex().justify_center().pt(px(10.)).pb(px(16.)).px(px(24.)).flex_shrink_0().child(
                ui::hstack(10.).id("resume-terminal").w(px(width)).px(px(16.)).py(px(13.)).rounded(px(12.))
                    .border_1().border_color(pal.hairline_strong).bg(pal.canvas_bg).cursor_pointer().hover(move |s| s.bg(pal.hover_bg))
                    .text_size(px(13.)).text_color(pal.ink)
                    .child(icons::icon("spark", 16., pal.ink))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(t_en(lang, "AI 追问", "Follow-up")))
                    .child(div().text_size(px(12.)).text_color(pal.ink_muted).child(status))
                    .child(div().flex_1().min_w(px(0.)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(pal.ink_secondary).child(d.question))
                    .child(ui::hstack(5.).flex_shrink_0().child(t_en(lang, "继续追问", "Resume")).child(icons::icon("chevronDown", 14., pal.ink_muted)))
                    .on_click(cx.listener(|this, _, _, cx| this.set_terminal_layout(TerminalLayout::Split, cx))),
            ).into_any_element());
        }
        let run = run.filter(|_| self.selected_snapshot.is_some() || !self.running_bots.contains(&bot.id))?;
        let run_id = run.id;
        let model_label = self.selected_follow_up_model(&bot, &run).map(|m| self.follow_up_model_label(&m)).unwrap_or_else(|| t_en(lang, "选择模型", "Choose model"));
        let def_q = self.follow_up_questions.get(&run_id).cloned().unwrap_or_default();
        let input_entity = self.multi_input(&format!("followup:ask:{run_id}"), &def_q, &t_en(lang, "对这次结果继续提问…", "Ask about this result…"), 1, window, cx);
        let can_send = !input_entity.read(cx).value().trim().is_empty();
        let bounds_ref = self.composer_bounds.clone();
        let card = ui::vstack(6.).relative().w(px(width)).px(px(12.)).pt(px(11.)).pb(px(10.))
            .rounded(px(18.)).border_1().border_color(pal.hairline_strong).bg(pal.canvas_bg)
            .child(canvas(move |b, _, _| { *bounds_ref.borrow_mut() = Some(b); }, |_, _, _, _| {}).absolute().inset_0())
            .child(div().w_full().min_h(px(34.)).child(Textarea::new(&input_entity).appearance(false).bordered(false).h(px(34.)).w_full().bg(pal.canvas_bg).text_color(pal.ink).text_size(px(15.))))
            .child(ui::row_between(12.).mt(px(6.))
                .child(ui::hstack(7.).id("ask-model").px(px(9.)).py(px(6.)).rounded(px(8.)).bg(pal.well_bg).cursor_pointer()
                    .text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(pal.ink_secondary).hover(move |s| s.bg(pal.active_bg))
                    .child(icons::icon("spark", 15., pal.ink_secondary))
                    .child(div().overflow_hidden().text_ellipsis().whitespace_nowrap().child(model_label))
                    .child(icons::icon("chevronDown", 13., pal.ink_muted))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let anchor = *this.composer_bounds.borrow();
                        this.open_model_picker(ModelPickerTarget::FollowUp { run_id, submit_question: None }, true, anchor, cx);
                    })))
                .child(div().id("ask-send").size(px(32.)).rounded(px(16.)).flex().items_center().justify_center()
                    .bg(pal.primary_bg).text_color(pal.primary_fg)
                    .when(can_send, |el| el.cursor_pointer()).when(!can_send, |el| el.opacity(0.32))
                    .child(icons::icon("arrowUp", 19., pal.primary_fg))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let key = format!("followup:ask:{run_id}");
                        let q = this.input_value(&key, cx).trim().to_string();
                        if q.is_empty() { return; }
                        this.follow_up_questions.insert(run_id, q.clone());
                        this.remove_inputs_with_prefix(&key);
                        this.send_follow_up_question(q, cx);
                    }))));

        let other = dock.as_ref().filter(|_| !here).cloned();
        Some(ui::vstack(8.).items_center().pt(px(10.)).pb(px(20.)).px(px(24.)).flex_shrink_0()
            .when_some(other, |el, o| {
                let live = matches!(o.status, TerminalStatus::Starting | TerminalStatus::Running);
                let label = match (lang, o.run_time.is_empty()) {
                    (UiLanguage::En, true) => format!("Active follow-up · {}", o.bot_name),
                    (UiLanguage::En, false) => format!("Active follow-up · {} ({})", o.bot_name, o.run_time),
                    (UiLanguage::Zh, true) => format!("后台有进行中的追问 · {}", o.bot_name),
                    (UiLanguage::Zh, false) => format!("后台有进行中的追问 · {}（{}）", o.bot_name, o.run_time),
                };
                el.child(ui::row_between(10.).id("composer-jump-active-followup").w(px(width)).px(px(14.)).py(px(8.))
                    .rounded(px(10.)).border_1().border_color(pal.hairline_strong).bg(pal.sky_tint).cursor_pointer()
                    .hover(move |s| s.bg(pal.hover_bg)).on_click(cx.listener(|this, _, _, cx| this.jump_to_terminal_dock(cx)))
                    .child(ui::hstack(8.).min_w(px(0.)).flex_1().child(ui::status_dot(7., if live { pal.ok } else { pal.ink_muted }))
                        .child(div().text_size(px(12.)).text_color(pal.ink).truncate().child(label)))
                    .child(div().flex_shrink_0().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(pal.sky).child(t_en(lang, "返回原对话 →", "Return to session →"))))
            })
            .child(card).into_any_element())
    }
}
