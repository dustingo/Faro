use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui::{Context, Window};

use crate::bridge::CreateBotRequest;
use crate::i18n::{t, t_en, UiLanguage};
use crate::models::*;
use crate::state::{AppState, BotUpdateContext, ScheduleActionContext};

pub fn delay(cx: &mut Context<AppState>, ms: u64, f: impl FnOnce(&mut AppState, &mut Context<AppState>) + 'static) {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(Duration::from_millis(ms)).await;
        let _ = this.update(cx, |this, cx| f(this, cx));
    }).detach();
}

impl AppState {
    pub fn handle_bot_created(&mut self, created: BotRecord, cx: &mut Context<Self>) {
        let Some(draft) = self.create_draft.clone() else { return };
        if draft.editing.is_some() { return; }
        if draft.mode == CreateMode::Ai {
            if let Some(rt) = draft.runtime.clone() { self.remember_model(&rt); }
        }
        self.create_draft = None;
        self.remove_inputs_with_prefix("create:");
        self.center = CenterMode::Bot { bot_id: created.id.clone() };
        self.selected_snapshot = None;
        self.edit_draft = None;
        self.inspector_collapsed = true;
        if draft.daily {
            let (hour, minute) = draft.time.split_once(':')
                .and_then(|(h, m)| Some((h.parse().ok()?, m.parse().ok()?))).unwrap_or((9, 0));
            self.pending_schedule_action = None;
            self.bridge.upsert_schedule(
                format!("bot_daily_{}", created.id), draft.name, true, hour, minute,
                DAILY_WEEKDAYS.to_vec(), vec![created.id.clone()], None, SchedulePolicy::default(),
            );
            self.toast(format!("{}「{}」", t_en(self.language, "已创建", "Created"), created.name));
        } else if draft.custom_schedule {
            self.open_bot_schedule(&created.id, cx);
        } else {
            self.toast(format!("{}「{}」", t_en(self.language, "已创建", "Created"), created.name));
        }
        self.bridge.bootstrap();
    }

    pub fn handle_bot_updated(&mut self, updated: BotRecord, _cx: &mut Context<Self>) {
        match self.pending_bot_update.take() {
            Some(BotUpdateContext::InspectorSave) => {
                let id = updated.id.clone();
                if self.edit_draft.as_ref().is_some_and(|d| d.bot_id == id) {
                    self.edit_draft = Some(self.init_edit_draft(&updated));
                }
                self.inspector_error.clear();
                self.exec_edits.remove(&format!("insp:{id}:exec"));
                self.remove_inputs_with_prefix(&format!("insp:{id}:"));
                self.toast(t_en(self.language, "已保存 Bot 配置", "Bot configuration saved"));
            }
            Some(BotUpdateContext::CreateEditSave) => {
                let id = updated.id.clone();
                let draft = self.create_draft.take();
                self.task_drafts.remove(&id);
                self.exec_edits.remove("create:exec");
                self.remove_inputs_with_prefix("create:");
                if self.center != (CenterMode::Bot { bot_id: id.clone() }) {
                    self.center = CenterMode::Bot { bot_id: id };
                    self.selected_snapshot = None;
                }
                if let Some(d) = draft.filter(|d| d.mode == CreateMode::Ai) {
                    if let Some(rt) = d.runtime { self.remember_model(&rt); }
                }
                self.toast(t_en(self.language, "已保存 Bot", "Bot saved"));
            }
            Some(BotUpdateContext::ToggleEnabled { bot_id, enabled }) => {
                let name = self.bots.iter().find(|b| b.id == bot_id).map(|b| b.name.as_str()).unwrap_or(&bot_id);
                let verb = if enabled { t_en(self.language, "已启用", "Enabled") } else { t_en(self.language, "已暂停", "Paused") };
                self.toast(format!("{verb}「{name}」"));
            }
            Some(BotUpdateContext::AvatarChange { bot_id }) => {
                if let Some(d) = self.edit_draft.as_mut().filter(|d| d.bot_id == bot_id) {
                    d.avatar = updated.config.avatar;
                }
                self.toast(t_en(self.language, "已更换守塔员形象", "Crew avatar updated"));
            }
            None => {}
        }
    }

    pub fn change_bot_avatar(&mut self, bot_id: &str, avatar_id: &str, cx: &mut Context<Self>) {
        self.avatar_picker = None;
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id).cloned() else { cx.notify(); return };
        let resolved = crate::avatars::resolve_crew_avatar(Some(avatar_id)).id.to_string();
        if bot.config.avatar == resolved { cx.notify(); return }
        if let Some(d) = self.edit_draft.as_mut().filter(|d| d.bot_id == bot_id) {
            d.avatar = resolved.clone();
        }
        let mut config = bot.config.clone();
        config.avatar = resolved;
        let spec = spec_of(&bot);
        self.pending_bot_update = Some(BotUpdateContext::AvatarChange { bot_id: bot.id.clone() });
        self.bridge.update_bot(CreateBotRequest {
            id: bot.id, name: bot.name, description: bot.description,
            bot_type: normalize_bot_type(&bot.bot_type).into(), enabled: bot.enabled, config, spec: Some(spec),
        });
        cx.notify();
    }

    pub fn handle_bot_update_error(&mut self, err: String) {
        let prefix = t_en(self.language, "保存失败", "Save failed");
        match self.pending_bot_update.take() {
            Some(BotUpdateContext::InspectorSave) => self.inspector_error = format!("{prefix}：{err}"),
            Some(BotUpdateContext::CreateEditSave) => if let Some(d) = self.create_draft.as_mut() {
                d.pending = false; d.error = format!("{prefix}：{err}");
            },
            Some(BotUpdateContext::ToggleEnabled { .. }) | Some(BotUpdateContext::AvatarChange { .. }) => {
                self.toast(format!("{}：{err}", t_en(self.language, "更新失败", "Update failed")));
            }
            None => self.toast(err),
        }
    }

    pub fn handle_bot_run_finished(&mut self, bot_id: &str, result: Result<crate::bridge::RunBotPayload, String>, cx: &mut Context<Self>) {
        let active_same = self.active_bot().is_some_and(|b| b.id == bot_id);
        match result {
            Ok(res) => {
                self.pin_active_terminal_snapshot();
                self.bots = res.bots; self.status = Some(res.status); self.scheduler = Some(res.scheduler);
                let run_id = res.run.id;
                self.latest_runs.insert(bot_id.into(), res.run.clone());
                self.record_hydrated_bot(bot_id);
                if run_id > 0 {
                    let bid = bot_id.to_string();
                    self.recent_completions.insert(bid.clone(), run_id);
                    delay(cx, 1100, move |this, cx| {
                        if this.recent_completions.get(&bid) == Some(&run_id) {
                            this.recent_completions.remove(&bid);
                            cx.notify();
                        }
                    });
                }
                if active_same && self.selected_snapshot.is_none() {
                    if run_id > 0 { self.bridge.mark_run(bot_id.into(), run_id, Some(true), None); }
                    self.expanded_finding_id = None;
                }
                self.bridge.refresh_entries();
            }
            Err(err) if !err.contains("手动停止") => self.toast(format!("{}: {err}", t_en(self.language, "运行失败", "Run failed"))),
            Err(_) => {}
        }
        self.mark_bot_stopped(bot_id);
        clear_pulse_if_phase(&mut self.node_pulse, bot_id, &["sending", "receiving"]);
        sweep_stale_chain_state(&mut self.active_relays, &mut self.node_pulse, &self.running_bots);
        if self.running_bots.is_empty() && !self.active_relays.values().any(|r| matches!(r.phase.as_str(), "relaying" | "streaming")) {
            self.chain_stage_collapsed_live.clear();
        }
    }

    pub fn handle_progress_event(&mut self, mut ev: RunProgressEvent, _cx: &mut Context<Self>) {
        if ev.phase == "prepare" && !self.running_bots.contains(&ev.bot_id) {
            clear_pulse_if_phase(&mut self.node_pulse, &ev.bot_id, &["sending", "done"]);
            self.mark_bot_running(&ev.bot_id, None);
        } else if ev.phase == "finished" && self.running_bots.contains(&ev.bot_id) {
            self.mark_bot_stopped(&ev.bot_id);
        } else if ev.phase == "session" {
            if let Some(sess) = ev.detail.take().and_then(|r| serde_json::from_str::<faro_core::agent_cli::RunCliSession>(&r).ok()) {
                let resumable = faro_core::agent_cli::resume_cli_args(&sess.cli_id, &sess.model, &sess.session_id).is_some();
                ev.message = if resumable { format!("{} 会话已就绪（可随时转入终端接管）", sess.cli_id) } else { format!("{} 会话已建立", sess.cli_id) };
                self.running_sessions.insert(ev.bot_id.clone(), sess);
            }
        }
        push_bounded_run_log(self.run_logs.entry(ev.bot_id.clone()).or_default(), ev);
    }

    pub fn handle_chain_event(&mut self, ev: ChainEvent, cx: &mut Context<Self>) {
        let now = now_ms();
        let edge_key = format!("{}->{}", ev.from_bot_id, ev.to_bot_id);
        match ev.kind.as_str() {
            "handoff_approval_required" => {
                let msg = format!("{} → {} · {}", ev.from_bot_name, ev.to_bot_name, ev.reason);
                self.toast(msg.clone());
                if self.prefs.notices != "off" { self.bridge.notify_desktop(msg); }
                self.bridge.bootstrap();
            }
            "handoff_start" => {
                self.active_relays.insert(edge_key.clone(), ChainRelayState {
                    from_bot_id: ev.from_bot_id.clone(), to_bot_id: ev.to_bot_id.clone(),
                    phase: "relaying".into(), reason: ev.reason, item_count: ev.item_count, ts: now,
                });
                self.node_pulse.insert(ev.from_bot_id.clone(), NodePulseState { phase: "sending".into(), ts: now, settled: false });
                self.node_pulse.insert(ev.to_bot_id.clone(), NodePulseState { phase: "receiving".into(), ts: now, settled: false });
                self.mark_bot_running(&ev.to_bot_id, Some(now));
                self.run_logs.insert(ev.to_bot_id.clone(), Vec::new());
                let (from_id, to_id) = (ev.from_bot_id, ev.to_bot_id);
                delay(cx, 1450, move |this, cx| {
                    let mut changed = false;
                    if let Some(cur) = this.active_relays.get_mut(&edge_key).filter(|r| r.ts == now && r.phase == "relaying") {
                        cur.phase = "streaming".into(); changed = true;
                    }
                    for (id, ph) in [(&from_id, "sending"), (&to_id, "receiving")] {
                        if this.node_pulse.get(id).is_some_and(|p| p.ts == now && p.phase == ph) {
                            this.node_pulse.remove(id); changed = true;
                        }
                    }
                    if changed { this.touch_data(); cx.notify(); }
                });
            }
            "handoff_skipped" => {
                clear_pulse_if_phase(&mut self.node_pulse, &ev.from_bot_id, &["sending"]);
                clear_pulse_if_phase(&mut self.node_pulse, &ev.to_bot_id, &["receiving"]);
                self.active_relays.insert(edge_key.clone(), ChainRelayState {
                    from_bot_id: ev.from_bot_id, to_bot_id: ev.to_bot_id,
                    phase: "skipped".into(), reason: ev.reason, item_count: 0, ts: now,
                });
                self.touch_data();
                delay(cx, 3500, move |this, cx| {
                    if this.active_relays.get(&edge_key).is_some_and(|r| r.ts == now) {
                        this.active_relays.remove(&edge_key); this.touch_data(); cx.notify();
                    }
                });
            }
            "bot_started" => self.mark_bot_running(&ev.to_bot_id, Some(now)),
            "bot_finished" => {
                self.mark_bot_stopped(&ev.to_bot_id);
                clear_pulse_if_phase(&mut self.node_pulse, &ev.from_bot_id, &["sending"]);
                let failed = ev.status.as_deref() == Some("failed");
                if failed {
                    self.active_relays.remove(&edge_key);
                    self.node_pulse.remove(&ev.to_bot_id);
                } else {
                    self.active_relays.insert(edge_key.clone(), ChainRelayState {
                        from_bot_id: ev.from_bot_id, to_bot_id: ev.to_bot_id.clone(),
                        phase: "done".into(), reason: ev.reason, item_count: ev.item_count, ts: now,
                    });
                    self.node_pulse.insert(ev.to_bot_id.clone(), NodePulseState { phase: "done".into(), ts: now, settled: false });
                }
                if let Some(to_run_id) = ev.to_run_id.filter(|&id| id > 0) {
                    self.hydrating_runs.insert(ev.to_bot_id.clone(), to_run_id);
                    self.bridge.read_run(ev.to_bot_id.clone(), to_run_id);
                    if self.active_bot().is_some_and(|b| b.id == ev.to_bot_id) && self.selected_snapshot.is_none() {
                        self.expanded_finding_id = None;
                        self.bridge.mark_run(ev.to_bot_id.clone(), to_run_id, Some(true), None);
                    }
                }
                self.touch_data();
                self.bridge.bootstrap();
                if !failed {
                    let to_id_settle = ev.to_bot_id.clone();
                    delay(cx, 1100, move |this, cx| {
                        if let Some(p) = this.node_pulse.get_mut(&to_id_settle).filter(|p| p.ts == now && p.phase == "done" && !p.settled) {
                            p.settled = true;
                            this.touch_data();
                            cx.notify();
                        }
                    });
                    let to_id = ev.to_bot_id;
                    delay(cx, 4200, move |this, cx| {
                        let mut changed = false;
                        if this.active_relays.get(&edge_key).is_some_and(|r| r.ts == now) { this.active_relays.remove(&edge_key); changed = true; }
                        if this.node_pulse.get(&to_id).is_some_and(|p| p.ts == now) { this.node_pulse.remove(&to_id); changed = true; }
                        if changed { this.touch_data(); }
                        cx.notify();
                    });
                }
            }
            "chain_completed" => {
                sweep_stale_chain_state(&mut self.active_relays, &mut self.node_pulse, &self.running_bots);
                let live_bots: HashSet<String> = self.running_bots.iter().cloned()
                    .chain(self.active_relays.values().filter(|r| matches!(r.phase.as_str(), "relaying" | "streaming")).flat_map(|r| [r.from_bot_id.clone(), r.to_bot_id.clone()]))
                    .collect();
                if live_bots.is_empty() {
                    self.chain_stage_collapsed_live.clear();
                } else {
                    self.chain_stage_collapsed_live.retain(|root_id| {
                        self.bots.iter().find(|b| b.id == *root_id)
                            .and_then(|root| crate::views::chain_stage::collect_chain_graph(&self.bots, root))
                            .is_some_and(|g| g.levels.iter().flatten().any(|n| live_bots.contains(&n.id)))
                    });
                }
                self.touch_data();
                self.bridge.bootstrap();
            }
            _ => {}
        }
    }

    pub fn navigate(&mut self, center: CenterMode, cx: &mut Context<Self>) {
        if matches!(self.center, CenterMode::Settings) && !matches!(center, CenterMode::Settings) {
            if let Ok(collected) = self.collect_settings_from_inputs(cx) {
                if self.settings_dirty { self.settings_draft = Some(collected); }
            }
        }
        self.remember_non_settings_center();
        self.center = center;
        self.inspector_collapsed = true;
        self.edit_draft = None; self.context_menu = None; self.dropdown = None; self.palette = None;
        cx.notify();
    }

    pub fn show_bot(&mut self, bot_id: &str, finding: Option<String>, cx: &mut Context<Self>) {
        self.remember_non_settings_center();
        self.center = CenterMode::Bot { bot_id: bot_id.into() };
        self.selected_snapshot = None; self.expanded_finding_id = finding;
        self.inspector_collapsed = true; self.edit_draft = None; self.context_menu = None; self.dropdown = None;
        self.prune_inactive_memory(Some(bot_id));
        self.ensure_run_hydrated(bot_id);
        if let Some(latest) = self.latest_runs.get(bot_id).cloned() {
            if !self.running_bots.contains(bot_id) && self.entries.iter().any(|e| e.id == latest.id && !e.read) {
                self.bridge.mark_run(bot_id.into(), latest.id, Some(true), None);
            }
        }
        cx.notify();
    }

    pub fn open_saved(&mut self, bot_id: &str, run_id: i64, cx: &mut Context<Self>) {
        let req = self.next_request_id; self.next_request_id += 1;
        self.pending_snapshot = Some((req, bot_id.into(), run_id, self.center.clone()));
        self.bridge.read_runs(vec![(bot_id.into(), run_id)], req);
        cx.notify();
    }

    pub fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        let next = self.theme.toggled();
        self.select_builtin_theme(next, cx);
    }

    pub fn toggle_language(&mut self, cx: &mut Context<Self>) {
        self.set_language(self.language.toggle());
        cx.notify();
    }

    pub fn run_bot(&mut self, bot_id: &str, cx: &mut Context<Self>) {
        if self.running_bots.contains(bot_id) { return; }
        let Some(target) = self.bots.iter().find(|b| b.id == bot_id).cloned() else { return };
        if !spec_of(&target).sources.iter().any(|s| s.enabled) {
            self.toast(t_en(self.language, "该 Bot 尚未配置启用的数据源", "This Bot has no enabled source yet"));
            return;
        }
        if !target.enabled {
            self.toast(t_en(self.language, "该 Bot 已暂停，请先在右键菜单中启用后再运行", "This Bot is paused; enable it first"));
            return;
        }
        let pinned = self.terminal_dock.as_ref().is_some_and(|d| d.bot_id == bot_id && self.selected_snapshot.as_ref().map(|r| r.id) == Some(d.run_id));
        if self.active_bot().is_some_and(|b| b.id == bot_id) && !pinned { self.selected_snapshot = None; }
        clear_pulse_if_phase(&mut self.node_pulse, bot_id, &["sending", "done"]);
        self.active_relays.retain(|_, r| r.from_bot_id != bot_id || (matches!(r.phase.as_str(), "relaying" | "streaming") && self.running_bots.contains(&r.to_bot_id)));
        self.mark_bot_running(bot_id, None);
        self.stopping_bots.remove(bot_id); self.running_sessions.remove(bot_id);
        self.run_logs.insert(bot_id.into(), Vec::new());
        self.bridge.run_bot_now(bot_id.into());
        cx.notify();
    }

    pub fn stop_bot(&mut self, bot_id: &str, cx: &mut Context<Self>) {
        if !self.running_bots.contains(bot_id) || self.stopping_bots.contains(bot_id) { return; }
        self.stopping_bots.insert(bot_id.into());
        self.bridge.stop_bot_run(bot_id);
        cx.notify();
    }

    pub fn toggle_bot_enabled(&mut self, bot: &BotRecord, next_enabled: bool, cx: &mut Context<Self>) {
        if next_enabled && !spec_of(bot).sources.iter().any(|s| s.enabled) {
            self.toast(t_en(self.language, "请先添加并保存至少一个启用的数据源", "Add and save at least one enabled source first"));
            return;
        }
        self.pending_bot_update = Some(BotUpdateContext::ToggleEnabled { bot_id: bot.id.clone(), enabled: next_enabled });
        self.bridge.update_bot(CreateBotRequest {
            id: bot.id.clone(), name: bot.name.clone(), description: bot.description.clone(),
            bot_type: normalize_bot_type(&bot.bot_type).into(), enabled: next_enabled,
            config: bot.config.clone(), spec: Some(spec_of(bot)),
        });
        cx.notify();
    }

    pub fn ask_delete_bot(&mut self, bot_id: &str, cx: &mut Context<Self>) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id) else { return };
        let message = if self.language == UiLanguage::En {
            format!("Delete \"{}\"? This removes its configuration and run history, and removes it from schedules.", bot.name)
        } else {
            format!("确定删除「{}」？此操作将清除该 Bot 的配置与运行历史，并从关联的定时计划中移除。", bot.name)
        };
        self.confirm_dialog = Some(ConfirmDialogState {
            title: t_en(self.language, "删除 Bot", "Delete Bot"), message,
            confirm_label: t_en(self.language, "删除 Bot", "Delete Bot"),
            danger: true, action: ConfirmAction::DeleteBot(bot_id.into()),
        });
        cx.notify();
    }

    pub fn delete_bot(&mut self, bot_id: &str, cx: &mut Context<Self>) {
        let name = self.bots.iter().find(|b| b.id == bot_id).map(|b| b.name.clone()).unwrap_or_else(|| bot_id.into());
        self.bridge.delete_bot(bot_id.into());
        self.toast(format!("{}「{name}」", t_en(self.language, "已删除", "Deleted")));
        self.latest_runs.remove(bot_id);
        self.touch_data();
        cx.notify();
    }

    pub fn delete_bot_run(&mut self, bot_id: &str, run_id: i64, cx: &mut Context<Self>) { self.bridge.delete_bot_run(bot_id.into(), run_id); cx.notify(); }
    pub fn clear_bot_runs(&mut self, bot_id: &str, cx: &mut Context<Self>) { self.bridge.clear_bot_runs(bot_id.into()); cx.notify(); }

    pub fn ask_delete_run(&mut self, bot_id: &str, run: &BotRunRecord, cx: &mut Context<Self>) {
        let stamp = run.finished_at.get(0..19).unwrap_or("").replace('T', " ");
        let message = if self.language == UiLanguage::En { format!("Delete result from {stamp}? This cannot be undone.") }
            else { format!("删除 {stamp} 的结果？此操作无法撤销。") };
        self.confirm_dialog = Some(ConfirmDialogState {
            title: t_en(self.language, "删除运行记录", "Delete run"), message,
            confirm_label: t_en(self.language, "删除", "Delete"),
            danger: true, action: ConfirmAction::DeleteRun { bot_id: bot_id.into(), run_id: run.id },
        });
        cx.notify();
    }

    pub fn ask_clear_runs(&mut self, bot_id: &str, cx: &mut Context<Self>) {
        self.confirm_dialog = Some(ConfirmDialogState {
            title: t_en(self.language, "清空执行历史", "Clear run history"),
            message: t_en(self.language, "确定清空该 Bot 的全部执行历史记录？", "Clear all run history for this Bot?"),
            confirm_label: t_en(self.language, "清空全部", "Clear all"),
            danger: true, action: ConfirmAction::ClearRuns(bot_id.into()),
        });
        cx.notify();
    }

    pub fn mark_run_starred(&mut self, bot_id: &str, run_id: i64, starred: bool) {
        self.bridge.mark_run(bot_id.into(), run_id, None, Some(starred));
    }

    pub fn mark_all_runs_read(&mut self, bot_id: Option<String>, cx: &mut Context<Self>) {
        let mut changed = 0usize;
        for e in &mut self.entries {
            if !e.read && bot_id.as_deref().is_none_or(|b| b == e.bot_id) { e.read = true; changed += 1; }
        }
        if changed > 0 { self.touch_data(); cx.notify(); }
        self.bridge.mark_all_runs_read(bot_id);
    }

    pub fn toggle_run_read(&mut self, bot_id: &str, run_id: i64, current_read: bool) {
        self.bridge.mark_run(bot_id.into(), run_id, Some(!current_read), None);
    }

    pub fn copy_text(&mut self, text: &str, msg: impl Into<String>, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.into()));
        self.toast(msg);
    }

    pub fn confirm_ok(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.confirm_dialog.take() else { return };
        match dialog.action {
            ConfirmAction::DeleteBot(id) => self.delete_bot(&id, cx),
            ConfirmAction::RunSchedule(id) => self.run_schedule(&id, cx),
            ConfirmAction::DeleteSchedule(id) => self.delete_schedule(&id, cx),
            ConfirmAction::ClearRuns(id) => self.clear_bot_runs(&id, cx),
            ConfirmAction::DeleteRun { bot_id, run_id } => self.delete_bot_run(&bot_id, run_id, cx),
            ConfirmAction::TerminalEnd { run_id, edit } => self.finish_terminal(run_id, edit, cx),
            ConfirmAction::TerminalRestart { run_id } => self.restart_terminal(run_id, cx),
            ConfirmAction::TerminalSwitchModel { run_id, model, .. } => self.apply_terminal_model(run_id, model, cx),
            ConfirmAction::TerminalSendNew { bot_id, run_id, model, question } => self.begin_terminal(&bot_id, run_id, model, Some(question), cx),
        }
        if self.confirm_dialog.is_none() { self.pending_focus_root = true; }
        cx.notify();
    }

    pub fn open_context_menu(&mut self, menu: ContextMenuState, cx: &mut Context<Self>) {
        self.context_menu = Some(menu); self.dropdown = None; cx.notify();
    }

    pub fn open_bot_context_menu(&mut self, bot: &BotRecord, x: f32, y: f32, edit_action: ContextAction, cx: &mut Context<Self>) {
        let (is_running, is_stopping) = (self.running_bots.contains(&bot.id), self.stopping_bots.contains(&bot.id));
        let has_src = spec_of(bot).sources.iter().any(|s| s.enabled);
        let first = if is_running {
            ContextMenuItem::action(
                if is_stopping { t_en(self.language, "正在停止…", "Stopping…") } else { t_en(self.language, "停止运行", "Stop") },
                "square", ContextAction::StopBot(bot.id.clone()),
            ).danger().disabled(is_stopping)
        } else {
            ContextMenuItem::action(t_en(self.language, "立即运行", "Run now"), "play", ContextAction::RunBot(bot.id.clone()))
                .disabled(!bot.enabled || !has_src)
        };
        let items = vec![
            first,
            ContextMenuItem::action(t_en(self.language, "编辑配置", "Edit configuration"), "sliders", edit_action),
            ContextMenuItem::action(format!("{}（{}）", t(self.language, "定时计划"), bot_schedule_label(self.language, &self.schedules, &bot.id)), "clock", ContextAction::OpenBotSchedule(bot.id.clone())),
            ContextMenuItem::action(
                if bot.enabled { t_en(self.language, "暂停此 Bot", "Pause Bot") } else { t(self.language, "启用 Bot") },
                if bot.enabled { "square" } else { "play" },
                ContextAction::ToggleBotEnabled { bot_id: bot.id.clone(), enabled: !bot.enabled },
            ),
            ContextMenuItem::divider(),
            ContextMenuItem::action(t_en(self.language, "删除 Bot", "Delete Bot"), "trash", ContextAction::AskDeleteBot(bot.id.clone())).danger(),
        ];
        self.open_context_menu(ContextMenuState {
            x, y, header_title: bot.name.clone(),
            header_sub: format!("{} · {}", crate::icons::bot_type_label(self.language, &bot.bot_type),
                if bot.enabled { t_en(self.language, "已启用", "Enabled") } else { t(self.language, "已暂停") }),
            items,
        }, cx);
    }

    pub fn open_schedule_context_menu(&mut self, s: &ScheduleRecord, x: f32, y: f32, cx: &mut Context<Self>) {
        let items = vec![
            ContextMenuItem::action(t_en(self.language, "立即运行", "Run now"), "play", ContextAction::RunSchedule(s.id.clone())),
            ContextMenuItem::action(t(self.language, "编辑计划"), "sliders", ContextAction::EditSchedule(s.id.clone())),
            ContextMenuItem::action(
                if s.enabled { t_en(self.language, "暂停此计划", "Pause schedule") } else { t(self.language, "启用此计划") },
                "clock", ContextAction::ToggleSchedule { schedule_id: s.id.clone(), enabled: !s.enabled },
            ),
            ContextMenuItem::divider(),
            ContextMenuItem::action(t_en(self.language, "删除计划", "Delete schedule"), "trash", ContextAction::AskDeleteSchedule(s.id.clone())).danger(),
        ];
        self.open_context_menu(ContextMenuState {
            x, y, header_title: s.name.clone(),
            header_sub: format!("{} · {}", schedule_label(self.language, s), if s.enabled { t(self.language, "已启用") } else { t(self.language, "已暂停") }),
            items,
        }, cx);
    }

    pub fn open_run_context_menu(&mut self, run: &BotRunRecord, bot_id: &str, x: f32, y: f32, cx: &mut Context<Self>) {
        let trigger = match run.trigger_type.as_str() { "schedule" => t(self.language, "定时执行"), "chain" => t(self.language, "协同"), _ => t(self.language, "手动执行") };
        let stamp = run.finished_at.get(5..16).unwrap_or("").replace('T', " ");
        let is_read = self.entries.iter().any(|e| e.id == run.id && e.bot_id == bot_id && e.read);
        let items = vec![
            ContextMenuItem::action(t(self.language, "查看此快照"), "history", ContextAction::ViewRunSnapshot { bot_id: bot_id.into(), run_id: run.id }),
            ContextMenuItem::action(t_en(self.language, "复制 Markdown 报告", "Copy Markdown report"), "copy", ContextAction::CopyRunMarkdown { bot_id: bot_id.into(), run_id: run.id }),
            ContextMenuItem::divider(),
            ContextMenuItem::action(if is_read { t_en(self.language, "标为未读", "Mark unread") } else { t_en(self.language, "标为已读", "Mark read") }, "inbox", ContextAction::ToggleRunRead { bot_id: bot_id.into(), run_id: run.id }),
            ContextMenuItem::action(t_en(self.language, "删除此记录", "Delete this run"), "trash", ContextAction::AskDeleteRun { bot_id: bot_id.into(), run_id: run.id }).danger(),
            ContextMenuItem::action(t_en(self.language, "清空全部执行历史", "Clear all run history"), "trash", ContextAction::AskClearRuns(bot_id.into())).danger(),
        ];
        self.open_context_menu(ContextMenuState {
            x, y, header_title: format!("{trigger} · {stamp}"),
            header_sub: format!("{} {} · {} {}", t(self.language, "状态"), run.status, t(self.language, "重点"), run.focus_count),
            items,
        }, cx);
    }

    pub fn open_show_more_menu(&mut self, bot: &BotRecord, x: f32, y: f32, cx: &mut Context<Self>) {
        let run = self.current_run_for(bot);
        let spec = spec_of(bot);
        let simple = spec.sources.len() == 1 && spec.sources.iter().any(|s| s.adapter == "agent" || s.params.get("script_command").and_then(|v| v.as_str()).is_some());
        let mut items = vec![ContextMenuItem::action(t_en(self.language, "编辑 Bot", "Edit Bot"), "sliders", ContextAction::EditBotTask(bot.id.clone()))];
        if simple { items.push(ContextMenuItem::action(t_en(self.language, "高级配置与形象", "Advanced settings & avatar"), "panelRight", ContextAction::OpenInspector(bot.id.clone()))); }
        items.push(ContextMenuItem::action(t_en(self.language, "管理全部计划", "Manage all schedules"), "clock", ContextAction::ManageSchedules));
        items.push(ContextMenuItem::action(t_en(self.language, "导出配置（复制 JSON）", "Export config (copy JSON)"), "copy", ContextAction::ExportBot { bot_id: bot.id.clone(), with_chain: false }));
        if crate::views::chain_stage::collect_chain_graph(&self.bots, bot).is_some() {
            items.push(ContextMenuItem::action(t_en(self.language, "导出整条联动链", "Export entire chain"), "copy", ContextAction::ExportBot { bot_id: bot.id.clone(), with_chain: true }));
        }
        if let Some(ref r) = run {
            let run_count = self.entries.iter().filter(|e| e.bot_id == bot.id).count();
            items.extend([
                ContextMenuItem::divider(),
                ContextMenuItem::action(t_en(self.language, "对比运行结果", "Compare runs"), "history", ContextAction::OpenCompare { run_id: r.id, baseline: None }).disabled(run_count < 2),
                ContextMenuItem::action(t_en(self.language, "复制结果", "Copy result"), "copy", ContextAction::CopyResult { bot_id: bot.id.clone(), run_id: r.id }),
                ContextMenuItem::action(t(self.language, "执行详情"), "fileText", ContextAction::ShowExecutionDetails),
                ContextMenuItem::action(t_en(self.language, "删除本次记录", "Delete this run"), "trash", ContextAction::AskDeleteRun { bot_id: bot.id.clone(), run_id: r.id }).danger(),
            ]);
        }
        items.extend([
            ContextMenuItem::divider(),
            ContextMenuItem::action(
                if bot.enabled { t_en(self.language, "暂停 Bot", "Pause Bot") } else { t(self.language, "启用 Bot") },
                if bot.enabled { "square" } else { "play" },
                ContextAction::ToggleBotEnabled { bot_id: bot.id.clone(), enabled: !bot.enabled },
            ),
            ContextMenuItem::action(t_en(self.language, "删除 Bot", "Delete Bot"), "trash", ContextAction::AskDeleteBot(bot.id.clone())).danger(),
        ]);
        self.open_context_menu(ContextMenuState {
            x, y, header_title: bot.name.clone(),
            header_sub: run.map(|r| r.finished_at.get(0..19).unwrap_or("").replace('T', " ")).unwrap_or_default(),
            items,
        }, cx);
    }

    fn find_loaded_run(&self, bot_id: &str, run_id: i64) -> Option<BotRunRecord> {
        self.selected_snapshot.as_ref().filter(|r| r.bot_id == bot_id && r.id == run_id)
            .or_else(|| self.latest_runs.get(bot_id).filter(|r| r.id == run_id)).cloned()
    }

    pub fn handle_context_action(&mut self, action: ContextAction, _window: &mut Window, cx: &mut Context<Self>) {
        match action {
            ContextAction::RunBot(id) => self.run_bot(&id, cx),
            ContextAction::StopBot(id) => self.stop_bot(&id, cx),
            ContextAction::OpenInspector(id) => self.open_bot_inspector(&id, cx),
            ContextAction::EditBotTask(id) => if let Some(b) = self.bots.iter().find(|b| b.id == id).cloned() { self.edit_task_or_inspector(&b, cx); },
            ContextAction::OpenBotSchedule(id) => self.open_bot_schedule(&id, cx),
            ContextAction::ExportBot { bot_id, with_chain } => self.bridge.export_bots_json(vec![bot_id], with_chain, true),
            ContextAction::ToggleBotEnabled { bot_id, enabled } => if let Some(b) = self.bots.iter().find(|b| b.id == bot_id).cloned() { self.toggle_bot_enabled(&b, enabled, cx); },
            ContextAction::AskDeleteBot(id) => self.ask_delete_bot(&id, cx),
            ContextAction::ManageSchedules => self.navigate(CenterMode::Automations, cx),
            ContextAction::OpenCompare { run_id, baseline } => self.open_compare(run_id, baseline, cx),
            ContextAction::CopyResult { bot_id, run_id } => match self.find_loaded_run(&bot_id, run_id) {
                Some(r) => self.copy_text(&crate::comparison::content_of(&r).text, t_en(self.language, "结果已复制", "Result copied"), cx),
                None => self.open_saved(&bot_id, run_id, cx),
            },
            ContextAction::ShowExecutionDetails => self.execution_details_open = true,
            ContextAction::AskDeleteRun { bot_id, run_id } => {
                let run = self.find_loaded_run(&bot_id, run_id).unwrap_or_else(|| BotRunRecord {
                    id: run_id, bot_id: bot_id.clone(), schedule_id: None, trigger_type: String::new(),
                    started_at: String::new(), finished_at: String::new(), status: String::new(),
                    digest_date: String::new(), window_start: String::new(), window_end: String::new(),
                    focus_count: 0, secondary_count: 0, all_sources_failed: false,
                    output: BotRunOutput { kind: String::new(), title: String::new(), summary: String::new(), item_count: 0, markdown: String::new(), payload: serde_json::Value::Null },
                    deliveries: Vec::new(), error: None, parent_run_id: None, parent_bot_id: None, root_run_id: None, chain_depth: 0,
                });
                self.ask_delete_run(&bot_id, &run, cx);
            }
            ContextAction::ViewRunSnapshot { bot_id, run_id } => self.open_saved(&bot_id, run_id, cx),
            ContextAction::CopyRunMarkdown { bot_id, run_id } => match self.find_loaded_run(&bot_id, run_id) {
                Some(r) if !r.output.markdown.is_empty() => self.copy_text(&r.output.markdown, t_en(self.language, "已复制 Markdown 报告", "Markdown report copied"), cx),
                Some(_) => self.toast(t_en(self.language, "该记录没有 Markdown 报告", "This run has no Markdown report")),
                None => self.toast(t_en(self.language, "请先打开该记录再复制报告", "Open this run before copying its report")),
            },
            ContextAction::ToggleRunRead { bot_id, run_id } => {
                let is_read = self.entries.iter().any(|e| e.id == run_id && e.bot_id == bot_id && e.read);
                self.toggle_run_read(&bot_id, run_id, is_read);
            }
            ContextAction::AskClearRuns(id) => self.ask_clear_runs(&id, cx),
            ContextAction::RunSchedule(id) => self.ask_run_schedule(&id, cx),
            ContextAction::EditSchedule(id) => if let Some(s) = self.schedules.iter().find(|s| s.id == id).cloned() { self.open_schedule_modal_for(&s, cx); },
            ContextAction::ToggleSchedule { schedule_id, enabled } => self.toggle_schedule(&schedule_id, enabled, cx),
            ContextAction::AskDeleteSchedule(id) => {
                let name = self.schedules.iter().find(|s| s.id == id).map(|s| s.name.clone()).unwrap_or_else(|| id.clone());
                let msg = if self.language == UiLanguage::En { format!("Delete schedule \"{name}\"?") } else { format!("确定删除定时计划「{name}」？") };
                self.confirm_dialog = Some(ConfirmDialogState {
                    title: t_en(self.language, "删除定时计划", "Delete schedule"), message: msg,
                    confirm_label: t_en(self.language, "删除计划", "Delete schedule"),
                    danger: true, action: ConfirmAction::DeleteSchedule(id),
                });
            }
            ContextAction::OpenBotBuilder => self.open_bot_builder(cx),
            ContextAction::OpenCreateBot => self.open_create_bot_modal_request(cx),
            ContextAction::OpenImportBots => self.open_import_bots_modal(cx),
            ContextAction::ImportStarterTemplate(id) => self.import_starter_template(&id, cx),
            ContextAction::None => {}
        }
        cx.notify();
    }

    fn load_schedule_fields(&mut self, recurrence: &str) {
        self.schedule_rule_kind = recurrence.split_once(':').map(|(k, _)| k.into()).unwrap_or_default();
        self.schedule_interval_hours = false;
        self.schedule_interval_value = recurrence.strip_prefix("interval:").and_then(|v| v.parse::<u32>().ok()).map(|v| {
            if v >= 60 && v % 60 == 0 { self.schedule_interval_hours = true; (v / 60).to_string() } else { v.to_string() }
        }).unwrap_or_else(|| "30".into());
        self.schedule_monthly_day = recurrence.strip_prefix("monthly:").unwrap_or("1").into();
        self.schedule_once = recurrence.strip_prefix("once:").unwrap_or("").into();
        self.schedule_cron = recurrence.strip_prefix("cron:").unwrap_or("").into();
        self.schedule_error.clear();
        self.remove_inputs_with_prefix("schedule:");
    }

    pub fn open_bot_schedule(&mut self, bot_id: &str, cx: &mut Context<Self>) {
        let linked: Vec<ScheduleRecord> = self.schedules.iter().filter(|s| s.bot_ids.iter().any(|id| id == bot_id)).cloned().collect();
        if linked.len() > 1 || linked.iter().any(|s| s.bot_ids.len() != 1) { self.navigate(CenterMode::Automations, cx); return; }
        let s = linked.first();
        let rec = s.map(|s| s.recurrence.clone()).unwrap_or_default();
        self.load_schedule_fields(&rec);
        let active_start = s.and_then(|s| s.active_start.clone()).filter(|v| !v.trim().is_empty());
        let active_end = s.and_then(|s| s.active_end.clone()).filter(|v| !v.trim().is_empty());
        let active_window_enabled = active_start.is_some() && active_end.is_some();
        self.schedule_modal = Some(ScheduleDraft {
            id: s.map(|s| s.id.clone()).unwrap_or_else(|| format!("bot_daily_{bot_id}")),
            name: s.map(|s| s.name.clone()).or_else(|| self.bots.iter().find(|b| b.id == bot_id).map(|b| b.name.clone())).unwrap_or_default(),
            recurrence: s.map(|s| s.recurrence.clone()), enabled: s.is_none_or(|s| s.enabled),
            hour: s.map_or(9, |s| s.hour), minute: s.map_or(0, |s| s.minute),
            weekdays: s.map(|s| s.weekdays.clone()).unwrap_or_else(|| DAILY_WEEKDAYS.to_vec()),
            bot_ids: vec![bot_id.into()], for_bot: true,
            active_window_enabled,
            active_start: active_start.unwrap_or_else(|| "09:00".into()),
            active_end: active_end.unwrap_or_else(|| "18:00".into()),
            missed_policy: s.map(|s| s.missed_policy.clone()).unwrap_or_default(),
            ends_at: s.and_then(|s| s.ends_at.clone()).unwrap_or_default(),
        });
        cx.notify();
    }

    pub fn open_schedule_modal_for(&mut self, s: &ScheduleRecord, cx: &mut Context<Self>) {
        self.load_schedule_fields(&s.recurrence);
        let bot_ids = if s.bot_ids.len() == 1 && self.bots.iter().any(|b| b.id == s.bot_ids[0]) {
            s.bot_ids.clone()
        } else if let Some(valid) = s.bot_ids.iter().find(|id| self.bots.iter().any(|b| &b.id == *id)).cloned().or_else(|| self.bots.first().map(|b| b.id.clone())) {
            vec![valid]
        } else { s.bot_ids.clone() };
        let active_start = s.active_start.clone().filter(|v| !v.trim().is_empty());
        let active_end = s.active_end.clone().filter(|v| !v.trim().is_empty());
        let active_window_enabled = active_start.is_some() && active_end.is_some();
        self.schedule_modal = Some(ScheduleDraft {
            id: s.id.clone(), name: s.name.clone(), recurrence: Some(s.recurrence.clone()),
            enabled: s.enabled, hour: s.hour, minute: s.minute, weekdays: s.weekdays.clone(), bot_ids, for_bot: false,
            active_window_enabled,
            active_start: active_start.unwrap_or_else(|| "09:00".into()),
            active_end: active_end.unwrap_or_else(|| "18:00".into()),
            missed_policy: s.missed_policy.clone(),
            ends_at: s.ends_at.clone().unwrap_or_default(),
        });
        cx.notify();
    }

    pub fn open_new_schedule(&mut self, cx: &mut Context<Self>) {
        let Some(first) = self.bots.first().cloned() else {
            self.toast(t_en(self.language, "请先创建一个 Bot，再添加定时计划", "Create a Bot before adding a schedule"));
            return;
        };
        self.load_schedule_fields("");
        self.schedule_modal = Some(ScheduleDraft {
            id: String::new(), name: first.name, recurrence: None, enabled: true,
            hour: 9, minute: 0, weekdays: DAILY_WEEKDAYS.to_vec(), bot_ids: vec![first.id], for_bot: false,
            active_window_enabled: false, active_start: "09:00".into(), active_end: "18:00".into(),
            missed_policy: String::new(), ends_at: String::new(),
        });
        cx.notify();
    }

    pub fn schedule_current_recurrence(&mut self, cx: &mut Context<Self>) -> String {
        match self.schedule_rule_kind.as_str() {
            "interval" => {
                let every = self.input_value("schedule:every", cx).trim().parse::<u32>().unwrap_or(30).max(1);
                let unit = if self.schedule_interval_hours { 60u32 } else { 1 };
                // Kani-verified (`proof_inv_sched_02_and_act_01`): saturating mul bounded to <= 1 year
                format!("interval:{}", every.saturating_mul(unit).min(525_600))
            }
            "monthly" => format!("monthly:{}", self.input_value("schedule:day", cx).trim().parse::<u32>().unwrap_or(1)),
            "once" => format!("once:{}", self.input_value("schedule:once", cx).trim()),
            "cron" => format!("cron:{}", self.input_value("schedule:cron", cx).trim()),
            _ => String::new(),
        }
    }

    pub fn save_schedule(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut draft) = self.schedule_modal.clone() else { return };
        let time = self.input_value("schedule:time", cx);
        let mut parts = time.split(':');
        let hour = parts.next().and_then(|v| v.parse::<u32>().ok()).filter(|&h| h <= 23).unwrap_or(9);
        let minute = parts.next().and_then(|v| v.parse::<u32>().ok()).filter(|&m| m <= 59).unwrap_or(0);
        let name = if draft.for_bot { draft.name.trim().to_string() } else {
            let raw = self.input_value("schedule:name", cx);
            if raw.trim().is_empty() { draft.name.clone() } else { raw.trim().to_string() }
        };
        if name.is_empty() { self.schedule_error = t_en(self.language, "请填写计划名称", "Enter a schedule name"); cx.notify(); return; }
        draft.name = name.clone();
        let recurrence = self.schedule_current_recurrence(cx);
        let use_win = draft.active_window_enabled && matches!(self.schedule_rule_kind.as_str(), "interval" | "cron");
        let active_start = use_win.then(|| {
            let v = self.input_value("schedule:active_start", cx);
            if v.trim().is_empty() { draft.active_start.clone() } else { v.trim().to_string() }
        });
        let active_end = use_win.then(|| {
            let v = self.input_value("schedule:active_end", cx);
            if v.trim().is_empty() { draft.active_end.clone() } else { v.trim().to_string() }
        });
        let ends_at = (self.schedule_rule_kind != "once").then(|| {
            let v = self.input_value("schedule:ends_at", cx);
            let trimmed = v.trim();
            if trimmed.is_empty() { None } else { Some(trimmed.to_string()) }
        }).flatten();
        let policy = SchedulePolicy {
            active_start, active_end,
            missed_policy: draft.missed_policy.clone(),
            ends_at,
        };
        let preview = preview_schedule_trigger_with_policy(self.language, &recurrence, hour, minute, &draft.weekdays, draft.enabled, draft.bot_ids.len(), &policy);
        if draft.enabled {
            if let Some(reason) = preview.invalid_reason { self.schedule_error = reason; cx.notify(); return; }
        }
        if draft.bot_ids.is_empty() {
            self.schedule_error = if self.bots.is_empty() { t_en(self.language, "请先创建一个 Bot", "Create a Bot first") } else { t_en(self.language, "请选择所属 Bot", "Select a Bot") };
            cx.notify(); return;
        }
        let no_weekdays = self.schedule_rule_kind.is_empty() && draft.weekdays.is_empty();
        let final_enabled = (!no_weekdays) && draft.enabled;
        self.pending_schedule_action = Some(ScheduleActionContext::Upsert { name: name.clone(), no_weekdays });
        self.bridge.upsert_schedule(draft.id, name, final_enabled, hour, minute, draft.weekdays, draft.bot_ids, (!recurrence.is_empty()).then_some(recurrence), policy);
        cx.notify();
    }

    pub fn toggle_schedule(&mut self, schedule_id: &str, enabled: bool, cx: &mut Context<Self>) {
        if enabled {
            if let Some(s) = self.schedules.iter().find(|s| s.id == schedule_id).cloned() {
                let err = if !s.bot_ids.iter().any(|bid| self.bots.iter().any(|b| &b.id == bid)) {
                    Some(t_en(self.language, "请先为该计划绑定一个 Bot 后再启用", "Assign a Bot before enabling this schedule"))
                } else if s.recurrence.is_empty() && s.weekdays.is_empty() {
                    Some(t_en(self.language, "请先选择至少一个重复星期后再启用", "Select at least one weekday before enabling"))
                } else { None };
                if let Some(msg) = err { self.toast(msg); self.open_schedule_modal_for(&s, cx); return; }
            }
        }
        self.pending_schedule_action = Some(ScheduleActionContext::Toggle { enabled });
        self.bridge.toggle_schedule(schedule_id.into(), enabled);
        cx.notify();
    }

    pub fn delete_schedule(&mut self, schedule_id: &str, cx: &mut Context<Self>) {
        let name = self.schedules.iter().find(|s| s.id == schedule_id).map(|s| s.name.clone()).unwrap_or_else(|| schedule_id.into());
        self.pending_schedule_action = Some(ScheduleActionContext::Delete { name });
        self.bridge.delete_schedule(schedule_id.into());
        cx.notify();
    }

    pub fn ask_run_schedule(&mut self, schedule_id: &str, cx: &mut Context<Self>) {
        let Some(s) = self.schedules.iter().find(|s| s.id == schedule_id).cloned() else { return };
        let targets: Vec<BotRecord> = s.bot_ids.iter().filter_map(|bid| self.bots.iter().find(|b| &b.id == bid).cloned()).collect();
        if targets.is_empty() { self.toast(t_en(self.language, "该计划尚未绑定有效 Bot", "No valid Bot assigned to this schedule")); return; }
        let enabled: Vec<_> = targets.iter().filter(|b| b.enabled).cloned().collect();
        if enabled.is_empty() {
            self.toast(if targets.len() == 1 {
                if self.language == UiLanguage::En { format!("Bot \"{}\" is paused. Enable it before running.", targets[0].name) }
                else { format!("所属 Bot「{}」已暂停，请先启用后再运行", targets[0].name) }
            } else { t_en(self.language, "该计划关联的 Bot 均已暂停，请先启用后再运行", "All assigned Bots are paused. Enable one before running.") });
            return;
        }
        let message = if targets.len() == 1 {
            if self.language == UiLanguage::En { format!("Run Bot \"{}\" now for schedule \"{}\"?", targets[0].name, s.name) }
            else { format!("将立即按计划「{}」运行 Bot「{}」。", s.name, targets[0].name) }
        } else {
            let paused = targets.len() - enabled.len();
            let names = enabled.iter().take(5).map(|b| b.name.as_str()).collect::<Vec<_>>().join(if self.language == UiLanguage::En { ", " } else { "、" });
            let more = if enabled.len() > 5 {
                if self.language == UiLanguage::En { format!(" and {} more", enabled.len() - 5) } else { format!(" 等共 {} 个", enabled.len()) }
            } else { String::new() };
            let ph = if paused > 0 {
                if self.language == UiLanguage::En { format!(" ({paused} paused will be skipped)") } else { format!("（另有 {paused} 个已暂停将跳过）") }
            } else { String::new() };
            if self.language == UiLanguage::En { format!("Run \"{}\" now for {} enabled Bot(s): {names}{more}{ph}.", s.name, enabled.len()) }
            else { format!("将立即运行计划「{}」包含的 {} 个启用 Bot：{names}{more}{ph}。", s.name, enabled.len()) }
        };
        self.confirm_dialog = Some(ConfirmDialogState {
            title: t_en(self.language, "立即运行计划", "Run schedule"), message,
            confirm_label: t_en(self.language, "立即运行", "Run now"),
            danger: false, action: ConfirmAction::RunSchedule(schedule_id.into()),
        });
        cx.notify();
    }

    pub fn run_schedule(&mut self, schedule_id: &str, cx: &mut Context<Self>) {
        self.bridge.execute_schedule_now(schedule_id.into());
        cx.notify();
    }
}

pub const MAX_RUN_LOG_EVENTS: usize = 400;
pub const MAX_RUN_LOG_BYTES: usize = 128 * 1024;

fn run_log_event_bytes(ev: &RunProgressEvent) -> usize {
    ev.phase.len() + ev.message.len() + ev.detail.as_ref().map_or(0, String::len) + ev.ts.len()
}

pub(crate) fn push_bounded_run_log(logs: &mut Vec<RunProgressEvent>, ev: RunProgressEvent) {
    // INV-ACT-04: coalesce streaming deltas then strictly cap event count and total bytes.
    let coalesce = (ev.phase == "output" && ev.message == "正在生成内容") || (ev.phase == "cli" && ev.message == "推理分析");
    if coalesce {
        if let Some(last) = logs.last_mut().filter(|l| l.phase == ev.phase && l.message == ev.message) {
            last.detail = ev.detail; last.ts = ev.ts;
        } else { logs.push(ev); }
    } else { logs.push(ev); }
    if logs.len() > MAX_RUN_LOG_EVENTS { logs.drain(0..logs.len() - MAX_RUN_LOG_EVENTS); }
    let mut total: usize = logs.iter().map(run_log_event_bytes).sum();
    let mut drop_n = 0;
    while drop_n + 1 < logs.len() && total > MAX_RUN_LOG_BYTES {
        total = total.saturating_sub(run_log_event_bytes(&logs[drop_n]));
        drop_n += 1;
    }
    if drop_n > 0 { logs.drain(0..drop_n); }
}

fn clear_pulse_if_phase(node_pulse: &mut HashMap<String, NodePulseState>, bot_id: &str, phases: &[&str]) {
    if node_pulse.get(bot_id).is_some_and(|p| phases.contains(&p.phase.as_str())) { node_pulse.remove(bot_id); }
}

fn sweep_stale_chain_state(active_relays: &mut HashMap<String, ChainRelayState>, node_pulse: &mut HashMap<String, NodePulseState>, running: &HashSet<String>) {
    active_relays.retain(|_, r| !matches!(r.phase.as_str(), "relaying" | "streaming") || running.contains(&r.to_bot_id));
    let senders: HashSet<_> = active_relays.values().filter(|r| r.phase == "relaying").map(|r| r.from_bot_id.as_str()).collect();
    let receivers: HashSet<_> = active_relays.values().filter(|r| r.phase == "relaying").map(|r| r.to_bot_id.as_str()).collect();
    node_pulse.retain(|id, p| match p.phase.as_str() {
        "sending" => senders.contains(id.as_str()),
        "receiving" => receivers.contains(id.as_str()),
        _ => true,
    });
}

#[cfg(test)]
mod chain_state_tests {
    use super::*;

    #[test]
    fn sweep_stale_chain_state_clears_orphaned_sending_and_receiving_pulses() {
        let mut relays = HashMap::new();
        relays.insert("up->down".into(), ChainRelayState { from_bot_id: "up".into(), to_bot_id: "down".into(), phase: "relaying".into(), reason: "test".into(), item_count: 0, ts: 1 });
        let mut pulses = HashMap::new();
        pulses.insert("up".into(), NodePulseState { phase: "sending".into(), ts: 1, settled: false });
        pulses.insert("down".into(), NodePulseState { phase: "receiving".into(), ts: 1, settled: false });
        sweep_stale_chain_state(&mut relays, &mut pulses, &HashSet::new());
        assert!(relays.is_empty() && pulses.is_empty());
    }

    #[test]
    fn clear_pulse_if_phase_removes_sending_on_fast_downstream_finish() {
        let mut pulses = HashMap::new();
        pulses.insert("up".into(), NodePulseState { phase: "sending".into(), ts: 100, settled: false });
        clear_pulse_if_phase(&mut pulses, "up", &["sending"]);
        assert!(!pulses.contains_key("up"));
    }

    #[test]
    fn push_bounded_run_log_enforces_event_and_byte_caps_and_coalesces_deltas() {
        let mut logs = Vec::new();
        let make = |phase: &str, msg: &str, detail: Option<&str>| RunProgressEvent {
            bot_id: "b".into(), phase: phase.into(), message: msg.into(), detail: detail.map(str::to_string), ts: "12:00:00".into(),
        };
        push_bounded_run_log(&mut logs, make("output", "正在生成内容", Some("part 1")));
        push_bounded_run_log(&mut logs, make("output", "正在生成内容", Some("part 1 part 2")));
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].detail.as_deref(), Some("part 1 part 2"));
        for i in 0..(MAX_RUN_LOG_EVENTS + 40) {
            push_bounded_run_log(&mut logs, make("tool", &format!("cmd {i}"), Some(&"x".repeat(400))));
        }
        assert!(logs.len() <= MAX_RUN_LOG_EVENTS);
        assert!(logs.iter().map(run_log_event_bytes).sum::<usize>() <= MAX_RUN_LOG_BYTES);
    }
}
