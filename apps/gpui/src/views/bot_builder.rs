use std::collections::HashSet;

use gpui::prelude::*;
use gpui::{
    div, px, AnyElement, ClipboardItem, Context, FontWeight, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, Window,
};

use crate::bridge::PtySpawnRequest;
use crate::i18n::{t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::state::{AppState, ModelPickerTarget};
use crate::terminal::terminal_element;
use crate::theme::{self, Palette};
use crate::ui;
use crate::views::follow_up::make_session_id;

const BUILDER_SUPPORTED_CLIS: &[&str] = &["agy", "pi", "codex", "gemini", "claude"];

impl AppState {
    pub fn open_bot_builder(&mut self, cx: &mut Context<Self>) {
        self.ensure_agent_clis_loaded();
        if self.terminal_dock.as_ref().is_some_and(|d| d.run_id == BUILDER_RUN_ID) {
            self.navigate(CenterMode::BotBuilder, cx);
            self.pending_focus_terminal = true;
            cx.notify();
            return;
        }
        self.open_model_picker(ModelPickerTarget::BotBuilder, false, None, cx);
    }

    pub fn resolved_builder_model(&self) -> Option<FollowUpModel> {
        if let Some(m) = self.bot_builder.selected_model.clone().filter(|m| !m.cli_id.is_empty()) {
            return Some(m);
        }
        if let Some(last) = self.prefs.last_follow_up_model() {
            let runtime_valid = last.runtime_id.as_ref().is_none_or(|rid| {
                self.settings.as_ref().is_some_and(|s| s.agent_runtimes.iter().any(|r| &r.id == rid && r.cli_id == last.cli_id))
            });
            if BUILDER_SUPPORTED_CLIS.contains(&last.cli_id.as_str()) && runtime_valid {
                return Some(last);
            }
        }
        self.agent_clis.as_ref().and_then(|clis| {
            BUILDER_SUPPORTED_CLIS.iter().find_map(|id| {
                clis.iter().find(|c| c.id == *id && c.runnable).map(|c| FollowUpModel {
                    cli_id: c.id.clone(), model: String::new(), command: c.command.clone(), runtime_id: None,
                })
            })
        })
    }

    pub fn copy_builder_skill_to_clipboard(&mut self, cx: &mut Context<Self>) {
        let skill = faro_core::bot_builder::load_bot_builder_skill(self.paths.prompts_dir.as_deref());
        cx.write_to_clipboard(ClipboardItem::new_string(skill));
        self.toast(t_en(self.language, "已复制 Skill", "Skill copied"));
    }

    pub fn start_builder_session(&mut self, initial_prompt: Option<String>, cx: &mut Context<Self>) {
        let Some(model) = self.resolved_builder_model() else {
            self.open_model_picker(ModelPickerTarget::BotBuilder, false, None, cx);
            return;
        };
        if !matches!(self.center, CenterMode::BotBuilder) {
            self.navigate(CenterMode::BotBuilder, cx);
        }
        self.bot_builder.selected_model = Some(model.clone());
        self.prefs.set_last_follow_up(&model);
        self.save_prefs();
        self.dispose_terminal_sessions();

        let session_id = make_session_id();
        let font_size = if (11.0..=22.0).contains(&self.prefs.terminal_font_size) { self.prefs.terminal_font_size } else { 14.0 };
        let (cols, rows) = self.terminal_ui.borrow().estimate_dims(font_size);
        self.terminal_ui.borrow_mut().create_session(&session_id, BUILDER_RUN_ID, cols, rows);
        let available_clis = self.agent_clis.clone().unwrap_or_default();
        self.terminal_dock = Some(TerminalDockState {
            bot_id: "__builder__".into(), bot_name: t_en(self.language, "AI 创建", "AI Builder"),
            run_id: BUILDER_RUN_ID, run_time: String::new(), cli_id: model.cli_id.clone(),
            model: model.model.clone(), runtime_id: model.runtime_id.clone(),
            question: initial_prompt.clone().unwrap_or_default(), session_id: Some(session_id.clone()),
            direct_session: None, resumed: Some(false), status: TerminalStatus::Starting,
            error: String::new(), has_output: false, layout: TerminalLayout::Focus,
        });
        let b = &mut self.bot_builder;
        b.work_dir = None; b.bundle_stamp = None; b.committed_stamp = None; b.bundle_status = BuilderBundleStatus::Idle;
        b.bundle_dirty_since_import = false; b.importing = false;
        b.imported_bot_ids.clear(); b.imported_schedule_ids.clear();
        b.bot_remaps.clear(); b.schedule_remaps.clear(); b.last_import_warnings.clear();

        self.bridge.spawn_pty(PtySpawnRequest {
            session_id, bot_id: "__builder__".into(), run_id: BUILDER_RUN_ID,
            cli_id: model.cli_id, model: model.model, runtime_id: model.runtime_id,
            question: initial_prompt, direct_session: None, is_builder: true, available_clis, cols, rows,
        });
        self.pending_focus_terminal = true; self.wake_activity_ticker();
        self.notify_terminal_canvas(cx); cx.notify();
    }

    pub fn close_builder_session(&mut self, cx: &mut Context<Self>) {
        self.terminal_confirm_action(
            t_en(self.language, "结束工作台", "Close Builder"),
            ConfirmAction::TerminalEnd { run_id: BUILDER_RUN_ID, edit: false },
            cx,
        );
    }

    fn builder_allowlists(&self) -> (HashSet<String>, HashSet<String>) {
        (
            self.bot_builder.imported_bot_ids.iter().cloned().collect(),
            self.bot_builder.imported_schedule_ids.iter().cloned().collect(),
        )
    }

    pub fn poll_builder_bundle_if_needed(&mut self) {
        let Some(work_dir) = self.bot_builder.work_dir.clone() else { return };
        let bundle_path = work_dir.join(faro_core::bot_builder::BUILDER_BUNDLE_FILENAME);
        let Ok(meta) = std::fs::metadata(&bundle_path) else { return };
        let Ok(modified) = meta.modified() else { return };
        let stamp = (meta.len(), modified);
        if self.bot_builder.bundle_stamp == Some(stamp) { return }
        self.bot_builder.bundle_stamp = Some(stamp);
        self.bot_builder.bundle_status = BuilderBundleStatus::Checking;
        let (allowed_bots, allowed_schs) = self.builder_allowlists();
        self.bridge.inspect_builder_bundle(
            bundle_path, stamp, allowed_bots, allowed_schs,
            self.bot_builder.bot_remaps.clone(), self.bot_builder.schedule_remaps.clone(),
        );
    }

    pub fn commit_builder_bundle(&mut self, cx: &mut Context<Self>) {
        if self.bot_builder.importing { return }
        let BuilderBundleStatus::Ready { bundle, .. } = &self.bot_builder.bundle_status else { return };
        let (bundle, stamp) = (bundle.clone(), self.bot_builder.bundle_stamp);
        let (allowed_bots, allowed_schs) = self.builder_allowlists();
        self.bot_builder.importing = true;
        self.bridge.commit_builder_bundle(
            bundle, stamp, allowed_bots, allowed_schs,
            self.bot_builder.bot_remaps.clone(), self.bot_builder.schedule_remaps.clone(),
        );
        cx.notify();
    }

    pub fn send_builder_error_to_ai(&mut self, err: String, cx: &mut Context<Self>) {
        let Some(dock) = self.terminal_dock.as_ref() else { return };
        let Some(sid) = dock.session_id.clone() else { return };
        let path_hint = if dock.resumed == Some(true) {
            self.bot_builder.work_dir.as_ref()
                .map(|d| d.join(faro_core::bot_builder::BUILDER_BUNDLE_FILENAME).display().to_string())
                .unwrap_or_else(|| "./bundle.json".into())
        } else {
            "./bundle.json".into()
        };
        let msg = if self.language == UiLanguage::En {
            format!("Faro failed to validate {path_hint}:\n{err}\nPlease fix and overwrite {path_hint} in place.\r")
        } else {
            format!("Faro 校验 {path_hint} 失败：\n{err}\n请修复并原地覆盖更新 {path_hint}。\r")
        };
        self.bridge.pty_write(sid, msg.into_bytes());
        self.pending_focus_terminal = true;
        cx.notify();
    }
}

fn schedule_human_label(sch: &faro_core::PreviewScheduleItem, lang: UiLanguage) -> String {
    let rule = sch.recurrence.trim();
    if rule.is_empty() { return format!("{:02}:{:02}", sch.hour, sch.minute); }
    if let Some(m) = rule.strip_prefix("interval:") {
        return if lang == UiLanguage::En { format!("Every {m}m") } else { format!("每 {m} 分钟") };
    }
    if let Some(d) = rule.strip_prefix("monthly:") {
        return if lang == UiLanguage::En { format!("Monthly day {d} {:02}:{:02}", sch.hour, sch.minute) } else { format!("每月 {d} 日 {:02}:{:02}", sch.hour, sch.minute) };
    }
    rule.to_string()
}

pub fn render_bot_builder(app: &mut AppState, window: &mut Window, cx: &mut Context<AppState>) -> AnyElement {
    let (pal, lang) = (*theme::palette(app.theme), app.language);
    let active_dock = app.terminal_dock.as_ref().filter(|d| d.run_id == BUILDER_RUN_ID).cloned();
    match active_dock {
        Some(dock) => render_active_builder(app, dock, &pal, lang, window, cx),
        None => div().size_full().flex().items_center().justify_center()
            .child(ui::button("builder-empty-pick", t_en(lang, "选择 Agent", "Select Agent"), &pal, ui::BtnKind::Primary, false)
                .h(px(36.)).px(px(16.)).child(icons::icon("spark", 14., pal.primary_fg))
                .on_click(cx.listener(|this, _, _, cx| this.open_model_picker(ModelPickerTarget::BotBuilder, false, None, cx))))
            .into_any_element(),
    }
}

fn render_active_builder(
    app: &mut AppState, dock: TerminalDockState, pal: &Palette, lang: UiLanguage,
    window: &mut Window, cx: &mut Context<AppState>,
) -> AnyElement {
    let pal = *pal;
    let model = FollowUpModel { cli_id: dock.cli_id.clone(), model: dock.model.clone(), command: String::new(), runtime_id: dock.runtime_id.clone() };
    let model_label = app.follow_up_model_label(&model);
    let is_live = matches!(dock.status, TerminalStatus::Starting | TerminalStatus::Running);
    let (dot_color, status_text) = match dock.status {
        TerminalStatus::Starting => (pal.amber, t_en(lang, "启动中", "Starting")),
        TerminalStatus::Running => (pal.ok, t_en(lang, "运行中", "Running")),
        TerminalStatus::Exited => (pal.ink_muted, t_en(lang, "已退出", "Exited")),
        TerminalStatus::Error => (pal.crit, t_en(lang, "启动失败", "Failed")),
    };

    let header = ui::row_between(10.).flex_shrink_0().h(px(42.)).px(px(14.))
        .border_b_1().border_color(pal.hairline).bg(pal.panel_bg)
        .child(ui::hstack(8.).min_w(px(0.))
            .child(ui::status_dot(7., dot_color))
            .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(pal.ink_secondary).child(status_text.clone()))
            .child(div().id("builder-active-model").h(px(26.)).px(px(8.)).rounded(px(6.))
                .border_1().border_color(pal.hairline).bg(pal.canvas_bg).flex().items_center()
                .gap(px(5.)).cursor_pointer().hover(move |s| s.bg(pal.hover_bg))
                .text_size(px(12.)).text_color(pal.ink).child(model_label)
                .child(icons::icon("chevronDown", 12., pal.ink_muted))
                .on_click(cx.listener(|this, _, _, cx| this.open_model_picker(ModelPickerTarget::BotBuilder, false, None, cx)))))
        .child(ui::hstack(2.)
            .child(ui::with_tooltip(ui::icon_button("builder-restart", "refresh", 14., &pal, Some(pal.ink_secondary))
                .on_click(cx.listener(|this, _, _, cx| this.terminal_confirm_action(
                    t_en(this.language, "重启工作台", "Restart builder"),
                    ConfirmAction::TerminalRestart { run_id: BUILDER_RUN_ID }, cx))),
                t_en(lang, "重启", "Restart")))
            .child(ui::with_tooltip(ui::icon_button("builder-copy-skill-active", "copy", 14., &pal, Some(pal.ink_secondary))
                .on_click(cx.listener(|this, _, _, cx| this.copy_builder_skill_to_clipboard(cx))),
                t_en(lang, "复制内置 Skill", "Copy built-in Skill")))
            .child(ui::with_tooltip(ui::icon_button("builder-end", "x", 15., &pal, Some(pal.ink_muted))
                .on_click(cx.listener(|this, _, _, cx| this.close_builder_session(cx))),
                t_en(lang, "结束工作台", "Close Builder"))));

    let bundle_bar = render_bundle_bar(app, &pal, lang, is_live, false, cx);
    let error_banner = (!dock.error.is_empty()).then(|| {
        div().flex_shrink_0().px(px(14.)).py(px(7.)).bg(pal.crit_tint)
            .border_b_1().border_color(pal.hairline).text_size(px(12.)).text_color(pal.crit).child(dock.error.clone())
    });
    let terminal = terminal_element(app, BUILDER_RUN_ID, window, cx);
    let waiting = dock.status == TerminalStatus::Starting || (dock.status == TerminalStatus::Running && !dock.has_output);
    let mut term_area = div().relative().flex_1().min_h(px(0.)).w_full().px(px(14.)).py(px(10.))
        .child(div().size_full().when(!dock.has_output && dock.status != TerminalStatus::Exited, |el| el.opacity(0.0)).child(terminal));
    if waiting {
        term_area = term_area.child(ui::hstack(8.).absolute().top(px(16.)).left(px(16.))
            .text_size(px(12.5)).text_color(pal.ink_secondary)
            .child(ui::spinner_opt("builder-wait-spin", 12., pal.hairline_strong, pal.ink_secondary, app.reduced_motion))
            .child(status_text));
    }
    div().size_full().flex().flex_col().overflow_hidden().child(header)
        .when_some(bundle_bar, |el, b| el.child(b)).when_some(error_banner, |el, e| el.child(e))
        .child(term_area).into_any_element()
}

pub(crate) fn render_bundle_bar(
    app: &AppState, pal: &Palette, lang: UiLanguage, pty_live: bool, is_followup: bool, cx: &mut Context<AppState>,
) -> Option<AnyElement> {
    let pal = *pal;
    let state = &app.bot_builder;
    match &state.bundle_status {
        BuilderBundleStatus::Idle => None,
        BuilderBundleStatus::Checking => Some(
            ui::hstack(7.).flex_shrink_0().h(px(34.)).px(px(14.)).bg(pal.pill_bg)
                .border_b_1().border_color(pal.hairline).text_size(px(12.)).text_color(pal.ink_secondary)
                .child(ui::spinner_opt("builder-bundle-check", 11., pal.hairline_strong, pal.ink_secondary, app.reduced_motion))
                .child(t_en(lang, "校验中…", "Validating…")).into_any_element(),
        ),
        BuilderBundleStatus::Error(err) => {
            let err_for_ai = err.clone();
            Some(ui::row_between(10.).flex_shrink_0().px(px(14.)).py(px(6.)).bg(pal.amber_tint)
                .border_b_1().border_color(pal.hairline)
                .child(ui::hstack(7.).flex_1().min_w(px(0.))
                    .child(icons::icon("alertTriangle", 13., pal.amber))
                    .child(div().text_size(px(12.)).text_color(pal.ink).truncate().child(err.clone())))
                .when(pty_live, |el| el.child(
                    ui::button("builder-send-fix", t_en(lang, "修复", "Fix"), &pal, ui::BtnKind::Normal, false)
                        .h(px(24.)).px(px(10.))
                        .on_click(cx.listener(move |this, _, _, cx| this.send_builder_error_to_ai(err_for_ai.clone(), cx))),
                )).into_any_element())
        }
        BuilderBundleStatus::Ready { preview, .. } => {
            let (bot_c, sch_c, warn_c) = (preview.bots.len(), preview.schedules.len(), preview.warnings.len());
            let (imported, dirty, expanded, importing) = (!state.imported_bot_ids.is_empty(), state.bundle_dirty_since_import, state.details_expanded, state.importing);
            let primary_bid = state.imported_bot_ids.first().cloned();
            let mut parts = vec![if lang == UiLanguage::En { format!("{bot_c} Bot{}", if bot_c == 1 { "" } else { "s" }) } else { format!("{bot_c} 个 Bot") }];
            if sch_c > 0 { parts.push(if lang == UiLanguage::En { format!("{sch_c} schedule{}", if sch_c == 1 { "" } else { "s" }) } else { format!("{sch_c} 个定时") }); }
            if warn_c > 0 { parts.push(if lang == UiLanguage::En { format!("{warn_c} warn") } else { format!("{warn_c} 提示") }); }

            let mut actions = ui::hstack(6.).flex_shrink_0().child(
                ui::button("builder-toggle-details", if expanded { t_en(lang, "收起", "Hide") } else { t_en(lang, "详情", "Details") }, &pal, ui::BtnKind::Ghost, false)
                    .h(px(24.)).px(px(8.))
                    .on_click(cx.listener(|this, _, _, cx| { this.bot_builder.details_expanded = !this.bot_builder.details_expanded; cx.notify(); })),
            );
            if imported && !dirty {
                if is_followup {
                    actions = actions.child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(pal.ok)
                        .child(t_en(lang, "已应用", "Applied")));
                } else if let Some(bid) = primary_bid {
                    let bname = app.bots.iter().find(|b| b.id == bid).map(|b| b.name.clone()).unwrap_or_else(|| bid.clone());
                    let lbl = if lang == UiLanguage::En { format!("Open \"{bname}\"") } else { format!("打开「{bname}」") };
                    actions = actions.child(ui::button("builder-open-bot", lbl, &pal, ui::BtnKind::Primary, false)
                        .h(px(24.)).px(px(10.)).on_click(cx.listener(move |this, _, _, cx| this.show_bot(&bid, None, cx))));
                }
            } else {
                if imported && !is_followup {
                    if let Some(bid) = primary_bid {
                        actions = actions.child(ui::button("builder-open-bot-secondary", t_en(lang, "打开", "Open"), &pal, ui::BtnKind::Ghost, false)
                            .h(px(24.)).px(px(8.)).on_click(cx.listener(move |this, _, _, cx| this.show_bot(&bid, None, cx))));
                    }
                }
                let lbl = if importing { t_en(lang, "应用中…", "Applying…") } else if imported { t_en(lang, "更新", "Update") } else { t_en(lang, "导入", "Import") };
                actions = actions.child(ui::button("builder-commit", lbl, &pal, ui::BtnKind::Primary, importing)
                    .h(px(24.)).px(px(11.)).on_click(cx.listener(|this, _, _, cx| this.commit_builder_bundle(cx))));
            }

            let settled = imported && !dirty;
            let mut bar = ui::vstack(6.).flex_shrink_0().bg(if settled { pal.ok_tint } else { pal.sky_tint })
                .border_b_1().border_color(pal.hairline).px(px(14.)).py(px(7.))
                .child(ui::row_between(10.)
                    .child(ui::hstack(7.).min_w(px(0.))
                        .child(icons::icon(if settled { "check" } else { "spark" }, 13., if settled { pal.ok } else { pal.sky }))
                        .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(pal.ink).truncate().child(parts.join(" · "))))
                    .child(actions));
            if expanded {
                let mut details = ui::vstack(4.).pt(px(5.)).border_t_1().border_color(pal.hairline);
                for b in &preview.bots {
                    let chain = b.upstream_bot_id.as_deref().map(|up| format!(" ← {up}")).unwrap_or_default();
                    let tag = if b.will_update { t_en(lang, "更新", "Update") } else { t_en(lang, "新建", "New") };
                    let adapters = if b.adapters.is_empty() { b.bot_type.clone() } else { b.adapters.join(", ") };
                    details = details.child(ui::hstack(7.).text_size(px(12.)).text_color(pal.ink_secondary)
                        .child(div().px(px(5.)).py(px(1.)).rounded(px(4.)).bg(pal.canvas_bg).text_size(px(11.)).text_color(pal.ink_muted).child(tag))
                        .child(div().font_weight(FontWeight::MEDIUM).text_color(pal.ink).child(format!("{} ({})", b.name, b.id)))
                        .child(format!("[{adapters}]{chain}")));
                }
                for sch in &preview.schedules {
                    details = details.child(div().text_size(px(12.)).text_color(pal.ink_muted)
                        .child(format!("{} · {} → {}", sch.name, schedule_human_label(sch, lang), sch.bot_ids.join(", "))));
                }
                for w in &preview.warnings {
                    details = details.child(div().text_size(px(12.)).text_color(pal.amber).child(format!("! {w}")));
                }
                bar = bar.child(details);
            }
            Some(bar.into_any_element())
        }
    }
}
