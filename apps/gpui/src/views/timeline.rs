use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    div, ease_in_out, linear_color_stop, linear_gradient, px, relative, Animation, AnimationExt,
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::ScrollableElement;

use crate::i18n::{t, t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::state::{is_slim_run, AppState};
use crate::theme::{self, Palette};
use crate::ui;
use crate::views::chain_stage::render_chain_banner;
use crate::views::markdown_view::{markdown_view, render_plain_pre};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveFocusAction {
    pub phase: String,
    pub label: String,
    pub summary: String,
    pub detail: Option<String>,
}

fn compact_text_chars(raw: &str, max_chars: usize) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() { format!("{truncated}…") } else { truncated }
}

pub fn extract_live_focus_action(logs: &[RunProgressEvent], lang: UiLanguage) -> Option<LiveFocusAction> {
    let ev = logs.iter().rev().find(|e| !e.message.trim().is_empty())?;
    let msg = compact_text_chars(&ev.message, 96);
    if msg.is_empty() { return None; }
    let detail = ev.detail.as_deref()
        .map(|d| compact_text_chars(d, 72))
        .filter(|d| !d.is_empty() && d != &msg);
    let label = match ev.phase.as_str() {
        "tool" => t_en(lang, "调用工具", "Tool"),
        "output" => t_en(lang, "生成输出", "Output"),
        "session" => t_en(lang, "会话就绪", "Session"),
        "error" => t_en(lang, "异常输出", "Error"),
        _ => t_en(lang, "正在执行", "Active"),
    };
    Some(LiveFocusAction { phase: ev.phase.clone(), label, summary: msg, detail })
}

fn content_wrap(child: impl IntoElement) -> gpui::Div {
    ui::vstack(0.).w_full().max_w(px(1080.)).mx_auto().px(px(32.)).pt(px(26.)).pb(px(40.)).child(child)
}

#[allow(clippy::too_many_arguments)]
fn empty_state(
    app: &AppState, bot: &BotRecord, title: String, message: String, status: String,
    can_try_run: bool, pal: &Palette, cx: &mut Context<AppState>,
) -> AnyElement {
    let (lang, bot_id, bot_for_edit) = (app.language, bot.id.clone(), bot.clone());
    let mut actions = ui::hstack(8.).justify_center().mt(px(18.));
    if can_try_run {
        actions = actions.child(
            ui::button("empty-run", t_en(lang, "试跑一次", "Run once"), pal, ui::BtnKind::Primary, false)
                .child(icons::icon("play", 15., pal.primary_fg))
                .on_click(cx.listener(move |this, _, _, cx| this.run_bot(&bot_id, cx))),
        );
    }
    actions = actions.child(
        ui::button("empty-edit", t_en(lang, "编辑配置", "Edit Bot"), pal, ui::BtnKind::Ghost, false)
            .child(icons::icon("sliders", 15., pal.ink_secondary))
            .on_click(cx.listener(move |this, _, _, cx| this.edit_task_or_inspector(&bot_for_edit, cx))),
    );
    let avatar_id = (!bot.config.avatar.is_empty()).then_some(bot.config.avatar.as_str());
    let empty_mood = if !bot.enabled { ui::AvatarMood::Paused } else { ui::AvatarMood::Idle };
    let empty_hk = format!("empty:{}", bot.id);
    let empty_nonce = app.avatar_hover_bounce.get(&empty_hk).copied();
    let empty_hk_ev = empty_hk;
    content_wrap(
        ui::vstack(0.).items_center().justify_center().min_h(px(430.)).py(px(42.)).text_center()
            .child(div().id(SharedString::from(format!("empty-av-{}", bot.id)))
                .size(px(72.)).rounded(px(20.)).border_1().border_color(pal.hairline)
                .bg(pal.well_bg).flex().items_center().justify_center()
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.trigger_avatar_hover(&empty_hk_ev, *hovered, cx)))
                .child(ui::animated_avatar(format!("empty-av-anim-{}", bot.id), avatar_id, 44., empty_mood, pal, app.reduced_motion, empty_nonce)))
            .child(div().mt(px(18.)).text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(title))
            .child(div().mt(px(6.)).max_w(px(390.)).text_size(px(14.)).line_height(px(24.)).text_color(pal.ink_secondary).child(message))
            .child(div().mt(px(10.)).text_size(px(13.)).text_color(pal.ink_muted).child(status))
            .child(actions),
    ).into_any_element()
}

fn render_schedule_recovery_banner(app: &AppState, bot: &BotRecord, pal: &Palette, cx: &mut Context<AppState>) -> Option<AnyElement> {
    let lang = app.language;
    let now = chrono::Local::now().fixed_offset();
    let paused = app.schedules.iter().find(|s| {
        !s.enabled && s.auto_paused_reason.is_some() && s.bot_ids.iter().any(|id| id == &bot.id)
    });
    let backoff = app.schedules.iter().find(|s| {
        s.enabled && s.bot_ids.iter().any(|id| id == &bot.id)
            && s.backoff_until.as_deref().and_then(|r| chrono::DateTime::parse_from_rfc3339(r).ok()).is_some_and(|dt| dt > now)
    });
    let sched = paused.or(backoff)?.clone();
    let is_paused = paused.is_some();
    let is_soft = !is_paused || matches!(sched.failure_kind.as_str(), "ended" | "self_paused");
    let (border, bg, fg) = if is_soft { (pal.amber, pal.amber_tint, pal.amber) } else { (pal.crit, pal.crit_tint, pal.crit) };
    let msg = if is_paused {
        format!("{} · {}", sched.name, sched.auto_paused_reason.as_deref().unwrap_or(""))
    } else {
        let next = sched.backoff_until.as_deref().and_then(|r| r.get(11..16)).unwrap_or("");
        if lang == UiLanguage::En {
            format!("{} · Backoff after {} consecutive failures (next retry after {next})", sched.name, sched.consecutive_failures)
        } else {
            format!("{} · 连续失败 {} 次退避中（{next} 后恢复探测）", sched.name, sched.consecutive_failures)
        }
    };
    let (sid_resume, bid_run, bot_edit) = (sched.id.clone(), bot.id.clone(), bot.clone());
    let show_fix_model = is_paused && sched.failure_kind == "auth_quota";
    Some(
        div().w_full().mb(px(14.)).px(px(14.)).py(px(10.)).rounded(px(10.))
            .border_1().border_color(border).bg(bg)
            .flex().flex_wrap().items_center().justify_between().gap(px(10.))
            .child(ui::hstack(8.).flex_1().min_w(px(0.))
                .child(icons::icon(if is_soft { "clock" } else { "alertTriangle" }, 15., fg))
                .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(pal.ink).child(msg)))
            .child(ui::hstack(6.).flex_shrink_0()
                .when(show_fix_model, |el| {
                    el.child(ui::button("sched-banner-fix-model", t_en(lang, "修改模型/配置", "Change model"), pal, ui::BtnKind::Ghost, false).h(px(28.)).px(px(10.))
                        .on_click(cx.listener(move |this, _, _, cx| this.edit_task_or_inspector(&bot_edit, cx))))
                })
                .when(is_paused, |el| {
                    el.child(ui::button("sched-banner-resume", t_en(lang, "恢复定时", "Resume"), pal, ui::BtnKind::Primary, false).h(px(28.)).px(px(10.))
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_schedule(&sid_resume, true, cx))))
                })
                .child(ui::button("sched-banner-try-run", t_en(lang, "立即试跑", "Run now"), pal, ui::BtnKind::Normal, false).h(px(28.)).px(px(10.))
                    .on_click(cx.listener(move |this, _, _, cx| this.run_bot(&bid_run, cx)))))
            .into_any_element(),
    )
}

pub fn render_bot_content(
    app: &mut AppState, bot: &BotRecord, window: &mut Window, cx: &mut Context<AppState>,
) -> AnyElement {
    let viewport_w = window.viewport_size().width.as_f32();
    let (pal, lang, kind, run, spec) = (*theme::palette(app.theme), app.language, normalize_bot_type(&bot.bot_type), app.current_run_for(bot), spec_of(bot));
    let chain_banner = render_chain_banner(app, bot, viewport_w, cx);
    let recovery_banner = render_schedule_recovery_banner(app, bot, &pal, cx);
    let approval_banner = crate::views::inbox::render_approval_cards(app, Some(&bot.id), &pal, cx);
    if app.running_bots.contains(&bot.id) && app.selected_snapshot.is_none() {
        return render_progress(app, bot, chain_banner, &pal, cx);
    }
    let has_enabled = spec.sources.iter().any(|s| s.enabled);
    if run.is_none() && kind == "custom" && !has_enabled {
        let empty = empty_state(app, bot, t_en(lang, "还没有配置任务", "No task configured yet"),
            t_en(lang, "编辑 Bot 并启用任务后，就可以开始运行。", "Edit this Bot and enable a source to start running."),
            t(lang, "等待数据源接入"), false, &pal, cx);
        return ui::vstack(0.).w_full().child(content_wrap(ui::vstack(0.).w_full().child(chain_banner).when_some(recovery_banner, |el, b| el.child(b)).when_some(approval_banner, |el, b| el.child(b))).pb(px(0.))).child(empty).into_any_element();
    }
    let Some(run) = run else {
        let can_try = bot.enabled && has_enabled;
        let msg = if can_try { t_en(lang, "试跑一次以验证任务，结果和运行历史会保存在这里。", "Run once to verify this Bot. Results and history will appear here.") }
            else { t_en(lang, "启用此 Bot 后即可开始运行。", "Enable this Bot to start running.") };
        let empty = empty_state(app, bot, t_en(lang, "工作台已就绪", "Workspace ready"), msg,
            if bot.enabled { t(lang, "待命") } else { t(lang, "Bot 当前已暂停") }, can_try, &pal, cx);
        return ui::vstack(0.).w_full().child(content_wrap(ui::vstack(0.).w_full().child(chain_banner).when_some(recovery_banner, |el, b| el.child(b)).when_some(approval_banner, |el, b| el.child(b))).pb(px(0.))).child(empty).into_any_element();
    };
    let is_historical = app.selected_snapshot.as_ref().is_some_and(|s| s.bot_id == bot.id && app.latest_runs.get(&bot.id).map(|r| r.id) != Some(s.id));
    let trigger_text = format!("{} · {}", match run.trigger_type.as_str() {
        "schedule" => t(lang, "定时触发"), "chain" => t(lang, "协同"), _ => t(lang, "手动运行"),
    }, run.finished_at.get(5..19).unwrap_or("").replace('T', " "));
    let attention = if run.output.kind == "observation" { run.focus_count } else { 0 };
    let status_color = if run.status != "ok" { pal.crit } else if attention > 0 { pal.amber } else { pal.ok };

    let history_btn = ui::hstack(6.).id("btn-history").h(px(34.)).px(px(13.)).rounded(px(11.))
        .cursor_pointer().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(pal.ink_secondary)
        .hover(move |s| s.bg(pal.hover_bg))
        .child(icons::icon("history", 13., pal.ink_secondary))
        .child(div().text_color(pal.ink_muted).font_weight(FontWeight::MEDIUM).child(t_en(lang, "历史", "History")))
        .child(div().text_color(pal.ink).child(run.finished_at.get(0..19).unwrap_or("").replace('T', " ")))
        .child(icons::icon("chevronDown", 14., pal.ink_muted))
        .on_click(cx.listener(|this, _, _, cx| {
            if let Some(bot) = this.active_bot() {
                if this.entries.is_empty() { this.bridge.refresh_entries(); }
                let cur_id = this.current_run_for(&bot).map(|r| r.id);
                let idx = this.entries.iter().filter(|e| e.bot_id == bot.id).position(|e| Some(e.id) == cur_id).unwrap_or(0);
                this.history_scroll.scroll_to_item(idx, gpui::ScrollStrategy::Top);
                this.history_selected_bot = Some(bot.id.clone());
                this.history_modal_open = true;
                cx.notify();
            }
        }));

    let mut heading = div().flex().flex_wrap().items_center().justify_between().gap(px(8.)).mb(px(20.))
        .child(ui::hstack(8.).child(history_btn)
            .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(status_color).child(run_status_label(lang, &run.status)))
            .when(is_historical, |el| el.child(ui::mono_pill(t_en(lang, "历史快照", "Snapshot"), &pal, None))));
    if let Some(entry) = app.entries.iter().find(|e| e.id == run.id && e.bot_id == bot.id).cloned() {
        let (starred, bid, rid) = (entry.starred, bot.id.clone(), run.id);
        heading = heading.child(
            div().id(SharedString::from(format!("result-star-{rid}"))).size(px(28.)).rounded(px(7.))
                .flex().items_center().justify_center().cursor_pointer().text_size(px(20.))
                .text_color(if starred { pal.amber } else { pal.ink_muted }).child(if starred { "★" } else { "☆" })
                .on_click(cx.listener(move |this, _, _, _| this.mark_run_starred(&bid, rid, !starred))),
        );
    }

    let mut column = ui::vstack(0.).w_full().child(chain_banner)
        .when_some(recovery_banner, |el, b| el.child(b))
        .when_some(approval_banner, |el, b| el.child(b))
        .child(heading);
    if let (Some(pbid), Some(prid)) = (run.parent_bot_id.clone(), run.parent_run_id) {
        let pname = app.bots.iter().find(|b| b.id == pbid).map(|b| b.name.clone()).unwrap_or_else(|| pbid.clone());
        let text = if lang == UiLanguage::En { format!("↳ Triggered by {pname} #{prid}") } else { format!("↳ 由「{pname}」#{prid} 协同触发") };
        column = column.child(div().mb(px(12.)).child(
            div().id("provenance-chip").px(px(10.)).py(px(5.)).rounded(px(8.))
                .border_1().border_color(pal.hairline_strong).bg(pal.pill_bg).cursor_pointer()
                .text_size(px(13.)).text_color(pal.ink).child(text)
                .on_click(cx.listener(move |this, _, _, cx| this.open_saved(&pbid, prid, cx))),
        ));
    }
    let failed = matches!(run.status.as_str(), "failed" | "partial");
    if failed { column = column.child(render_failure_card(app, bot, &run, &pal, cx)); }

    let mut prose: Vec<AnyElement> = Vec::new();
    let mut findings_el: Option<AnyElement> = None;
    if is_slim_run(&run) {
        if !run.output.summary.is_empty() { prose.push(ui::hint_text(run.output.summary.clone(), &pal).into_any_element()); }
        prose.push(ui::report_skeleton(&pal));
    } else if run.output.kind == "observation" {
        let observations = run.output.payload.get("observations").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let mut show_work = true;
        for (i, obs) in observations.iter().enumerate() {
            if obs.get("kind").and_then(|v| v.as_str()) == Some("agent_text") {
                if let Some(text) = obs.get("payload").and_then(|p| p.get("text")).and_then(|v| v.as_str()).filter(|t| !t.trim().is_empty()) {
                    prose.push(div().w_full().mb(px(14.)).child(markdown_view(app, text, &format!("obs-{}-{}-{i}", bot.id, run.id), cx)).into_any_element());
                }
            }
        }
        if kind == "cli_task" && observations.len() == 1 && observations[0].get("kind").and_then(|v| v.as_str()) == Some("cli") {
            show_work = false;
            let payload = observations[0].get("payload").cloned().unwrap_or(serde_json::Value::Null);
            prose.clear();
            prose.push(render_script_output(app, &payload, failed, &pal, cx));
        }
        if show_work {
            if let Some(err) = run.error.as_deref().filter(|e| !e.trim().is_empty() && !failed) {
                prose.push(div().mb(px(12.)).text_size(px(14.)).text_color(pal.crit).child(err.to_string()).into_any_element());
            }
            if prose.is_empty() && !run.output.summary.is_empty() {
                prose.push(div().mb(px(14.)).text_size(px(14.)).line_height(px(24.)).text_color(pal.ink).child(run.output.summary.clone()).into_any_element());
            }
            let findings = unified_findings(&run);
            if !findings.is_empty() {
                let mut stream = ui::vstack(0.).w_full().border_t_1().border_color(pal.hairline).mb(px(16.));
                for f in findings {
                    let fid = format!("observation:{}", f.id);
                    let expanded = app.expanded_finding_id.as_deref() == Some(fid.as_str());
                    let fid_click = fid.clone();
                    let row = div().id(SharedString::from(format!("finding-{}", f.id)))
                        .flex().items_start().justify_between().gap(px(14.)).px(px(10.)).mx(px(-10.)).py(px(13.))
                        .rounded(px(8.)).cursor_pointer().when(expanded, |el| el.bg(pal.active_bg)).hover(move |s| s.bg(pal.hover_bg))
                        .child(ui::vstack(3.).flex_1().min_w(px(0.))
                            .child(ui::hstack(8.).child(ui::mono_pill(f.severity.as_str(), &pal, None))
                                .child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).text_color(pal.ink).child(f.title.clone())))
                            .child(div().text_size(px(13.)).text_color(pal.ink_secondary).child(f.subject.clone())))
                        .child(icons::icon(if expanded { "chevronDown" } else { "chevronRight" }, 15., pal.ink_muted))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.expanded_finding_id = if this.expanded_finding_id.as_deref() == Some(fid_click.as_str()) { None } else { Some(fid_click.clone()) };
                            cx.notify();
                        }));
                    let mut item = ui::vstack(0.).border_b_1().border_color(pal.hairline).child(row);
                    if expanded {
                        item = item.child(div().mb(px(10.)).p(px(12.)).rounded(px(8.)).border_1().border_color(pal.hairline).bg(pal.well_bg)
                            .child(markdown_view(app, &f.summary, &format!("finding-{}-{}", f.id, expanded as i32), cx)));
                    }
                    stream = stream.child(item);
                }
                findings_el = Some(stream.into_any_element());
            }
        }
    } else if !run.output.markdown.trim().is_empty() {
        prose.push(div().w_full().mb(px(14.)).child(markdown_view(app, &run.output.markdown, &format!("run-{}-{}", bot.id, run.id), cx)).into_any_element());
    } else {
        let text = if !run.output.summary.is_empty() { run.output.summary.clone() } else { run.error.clone().unwrap_or_default() };
        if !text.is_empty() {
            prose.push(div().mb(px(14.)).text_size(px(14.)).line_height(px(24.)).text_color(pal.ink).child(text).into_any_element());
        }
    }

    for el in prose { column = column.child(el); }
    if let Some(f) = findings_el { column = column.child(f); }
    if app.execution_details_open { column = column.child(render_execution_details(app, &run, &trigger_text, &pal, cx)); }
    let settled_col = if !is_historical && app.recent_completions.get(&bot.id) == Some(&run.id) {
        ui::animate_one_shot_settle(
            SharedString::from(format!("run-settle-{}-{}", bot.id, run.id)),
            column.into_any_element(),
            4.0,
            app.reduced_motion,
        )
    } else {
        column.into_any_element()
    };
    content_wrap(settled_col).into_any_element()
}

fn render_progress(app: &mut AppState, bot: &BotRecord, chain_banner: AnyElement, pal: &Palette, cx: &mut Context<AppState>) -> AnyElement {
    let lang = app.language;
    let logs = app.run_logs.get(&bot.id).cloned().unwrap_or_default();
    let focus_action = extract_live_focus_action(&logs, lang);
    let step_idx = progress_step_index(&logs);
    let elapsed = app.running_started_at.get(&bot.id).copied().map(format_elapsed_seconds).unwrap_or_else(|| "0s".into());
    let stream_collapsed = app.live_stream_collapsed.contains(&bot.id);
    let can_takeover = app.running_sessions.get(&bot.id).is_some_and(|s| faro_core::agent_cli::resume_cli_args(&s.cli_id, &s.model, &s.session_id).is_some());
    let (bid_takeover, bid_toggle) = (bot.id.clone(), bot.id.clone());

    let mut steps = div().flex().justify_between().mt(px(10.)).text_size(px(11.)).text_color(pal.ink_muted);
    for (i, label) in [t_en(lang, "开始执行", "Start"), t_en(lang, "处理任务", "Process"), t(lang, "生成结果")].into_iter().enumerate() {
        steps = steps.child(div().text_color(if i <= step_idx { pal.sky } else { pal.ink_muted }).child(label));
    }

    let (focus_icon, focus_fg, focus_bg) = match focus_action.as_ref().map(|a| a.phase.as_str()) {
        Some("tool") => ("activity", pal.sky, pal.sky_tint),
        Some("output") => ("fileText", pal.ok, pal.ok_tint),
        Some("session") => ("spark", pal.ok, pal.ok_tint),
        Some("error") => ("alertTriangle", pal.crit, pal.crit_tint),
        _ => ("clock", pal.ink_secondary, pal.pill_bg),
    };
    let focus_label = focus_action.as_ref().map(|a| a.label.clone()).unwrap_or_else(|| t_en(lang, "正在执行", "Active"));
    let focus_summary = focus_action.as_ref().map(|a| a.summary.clone()).unwrap_or_else(|| t(lang, "等待执行输出…"));
    let focus_detail = focus_action.as_ref().and_then(|a| a.detail.clone());
    let focus_bar = ui::row_between(12.).mt(px(12.)).px(px(12.)).py(px(10.)).rounded(px(10.))
        .border_1().border_color(if can_takeover { gpui::Rgba { a: 0.35, ..pal.sky } } else { pal.hairline })
        .bg(pal.canvas_bg)
        .child(ui::hstack(10.).flex_1().min_w(px(0.))
            .child(div().size(px(28.)).rounded(px(8.)).bg(focus_bg).flex().items_center().justify_center().flex_shrink_0()
                .child(icons::icon(focus_icon, 14., focus_fg)))
            .child(ui::vstack(2.).flex_1().min_w(px(0.))
                .child(ui::hstack(6.).min_w(px(0.))
                    .child(ui::badge_pill(focus_label, focus_bg, focus_fg).text_size(px(10.5)))
                    .child(div().flex_1().min_w(px(0.)).truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(pal.ink).child(focus_summary)))
                .when_some(focus_detail, |el, d| {
                    el.child(div().truncate().font_family(theme::mono_font()).text_size(px(11.5)).text_color(pal.ink_muted).child(d))
                })))
        .when(can_takeover, |el| {
            el.child(ui::with_tooltip(
                ui::button("btn-takeover-terminal", t_en(lang, "转入终端接管", "Take over in terminal"), pal, ui::BtnKind::Primary, false)
                    .h(px(32.)).px(px(13.)).flex_shrink_0()
                    .child(icons::icon("external", 13., pal.primary_fg))
                    .on_click(cx.listener(move |this, _, _, cx| this.take_over_running_bot(&bid_takeover, cx))),
                t_en(lang, "停止后台运行，并携带当前会话无缝转入右侧交互终端", "Stop the background run and resume this exact session in the interactive terminal"),
            ))
        });

    let stream_panel = (!stream_collapsed).then(|| {
        let mut log_rows = ui::vstack(4.).w_full();
        if logs.is_empty() { log_rows = log_rows.child(div().text_size(px(12.)).text_color(pal.ink_muted).child(t(lang, "等待实时执行流…"))); }
        for ev in &logs {
            let (tag, tc, mc) = match ev.phase.as_str() {
                "tool" => ("$", pal.sky, pal.ink), "output" => ("◆", pal.ok, pal.ink),
                "error" => ("!", pal.crit, pal.crit), "session" => ("●", pal.ok, pal.ok),
                _ => ("·", pal.ink_muted, pal.ink_secondary),
            };
            let mut row = ui::vstack(2.).py(px(3.)).border_b_1().border_color(pal.hairline)
                .child(div().flex().items_baseline().gap(px(8.))
                    .child(div().flex_shrink_0().text_size(px(11.)).text_color(pal.ink_muted).child(ev.ts.clone()))
                    .child(div().flex_shrink_0().w(px(12.)).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(tc).child(tag))
                    .child(div().flex_1().min_w(px(0.)).text_size(px(12.)).text_color(mc).child(ev.message.clone())));
            if let Some(d) = ev.detail.as_ref().filter(|d| !d.is_empty()) {
                let dc = if d == "stderr" || ev.phase == "error" { pal.crit } else if ev.phase == "tool" { pal.ink } else { pal.ink_secondary };
                row = row.child(div().w_full().pl(px(68.)).text_size(px(11.5)).text_color(dc).child(d.clone()));
            }
            log_rows = log_rows.child(row);
        }
        let header_title = if lang == UiLanguage::En { format!("Live stream · {} events", logs.len()) } else { format!("实时执行流 · {} 条事件", logs.len()) };
        div().mt(px(10.)).rounded(px(10.)).border_1().border_color(pal.hairline).bg(pal.canvas_bg).overflow_hidden()
            .child(ui::row_between(8.).px(px(12.)).py(px(7.)).border_b_1().border_color(pal.hairline).bg(pal.well_bg)
                .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(pal.ink_secondary).child(header_title))
                .child(div().font_family(theme::mono_font()).text_size(px(11.)).text_color(pal.ink_muted).child(t_en(lang, "内存缓冲 ≤ 128 KB · 不落库", "In-memory ≤ 128 KB"))))
            .child(div().w_full().px(px(12.)).py(px(8.)).max_h(px(360.)).font_family(theme::mono_font()).text_size(px(12.))
                .child(log_rows).overflow_y_scrollbar().id("bot-run-log")).into_any_element()
    });

    let header_actions = ui::hstack(8.).ml_auto().child(
        ui::button("btn-toggle-live-stream", if stream_collapsed { t_en(lang, "展开实时流", "Show live stream") } else { t_en(lang, "收起实时流", "Hide stream") }, pal, ui::BtnKind::Ghost, false)
            .h(px(28.)).px(px(10.))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.live_stream_collapsed.remove(&bid_toggle) { this.live_stream_collapsed.insert(bid_toggle.clone()); }
                cx.notify();
            })),
    );

    let progress_fill: AnyElement = if app.reduced_motion {
        let pct = match step_idx { 0 => 0.25, 1 => 0.62, _ => 0.88 };
        div().absolute().top_0().bottom_0().left(relative(0.)).w(relative(pct)).rounded(px(2.))
            .bg(linear_gradient(90., linear_color_stop(pal.sky, 0.), linear_color_stop(pal.ok, 1.)))
            .into_any_element()
    } else {
        div().absolute().top_0().bottom_0().w(relative(0.38)).rounded(px(2.))
            .bg(linear_gradient(90., linear_color_stop(pal.sky, 0.), linear_color_stop(pal.ok, 1.)))
            .with_animation(SharedString::from(format!("bot-run-progress-{}", bot.id)),
                Animation::new(Duration::from_millis(1600)).repeat().with_easing(ease_in_out),
                move |el, t| el.left(relative(-0.38 + t * 1.38)))
            .into_any_element()
    };

    let is_relay_target = app.node_pulse.get(&bot.id).is_some_and(|p| p.phase == "receiving")
        || app.active_relays.values().any(|r| r.to_bot_id == bot.id && matches!(r.phase.as_str(), "relaying" | "streaming"));
    let hero_mood = if is_relay_target { ui::AvatarMood::Relaying } else { ui::AvatarMood::Working };
    let hero_av = ui::animated_avatar(
        format!("run-hero-av-{}", bot.id),
        (!bot.config.avatar.is_empty()).then_some(bot.config.avatar.as_str()),
        48., hero_mood, pal, app.reduced_motion, None,
    );
    let dots_pill = div().px(px(7.)).py(px(4.)).rounded(px(99.)).bg(pal.sheet_elevated)
        .border_1().border_color(pal.hairline)
        .child(ui::plush_thinking_dots(format!("run-hero-dots-{}", bot.id), 5.5, app.reduced_motion));
    content_wrap(
        ui::vstack(0.).w_full().child(chain_banner).child(
            ui::vstack(0.).mt(px(6.)).p(px(20.)).rounded(px(12.)).border_1().border_color(pal.hairline_strong).bg(pal.well_bg)
                .child(ui::hstack(12.)
                    .child(hero_av)
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(progress_phase_label(lang, step_idx)))
                    .child(dots_pill)
                    .child(ui::mono_pill(elapsed, pal, None))
                    .child(header_actions))
                .child(focus_bar)
                .child(div().mt(px(12.)).h(px(4.)).w_full().rounded(px(2.)).bg(pal.hairline).overflow_hidden().relative().child(progress_fill))
                .child(steps).when_some(stream_panel, |el, p| el.child(p)),
        ),
    ).into_any_element()
}

fn render_failure_card(app: &AppState, bot: &BotRecord, run: &BotRunRecord, pal: &Palette, cx: &mut Context<AppState>) -> AnyElement {
    let lang = app.language;
    let (summary, full, exit_code, duration_ms, attempts) = extract_run_error_text(lang, run);
    let last_ok = app.entries.iter().find(|e| e.bot_id == bot.id && e.status == "ok" && e.id != run.id).cloned();
    let mut meta = div().flex().flex_wrap().items_center().gap(px(6.)).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.crit)
        .child(run_status_label(lang, &run.status));
    if let Some(c) = exit_code { meta = meta.child(ui::mono_pill(format!("{} {c}", t_en(lang, "退出码", "Exit")), pal, Some(pal.crit))); }
    if let Some(ms) = duration_ms { meta = meta.child(ui::mono_pill(format!("{ms} ms"), pal, None)); }
    if attempts > 1 { meta = meta.child(ui::mono_pill(if lang == UiLanguage::En { format!("{attempts} attempts") } else { format!("共尝试 {attempts} 次") }, pal, None)); }
    let mut actions = div().flex().flex_wrap().items_center().gap(px(6.))
        .child(ui::button("copy-run-error", t_en(lang, "复制错误", "Copy error"), pal, ui::BtnKind::Ghost, false)
            .child(icons::icon("copy", 13., pal.ink_secondary))
            .on_click(cx.listener(move |this, _, _, cx| this.copy_text(&full, t_en(this.language, "已复制错误信息", "Error copied"), cx))));
    if let Some(ok) = last_ok {
        let rid = run.id;
        actions = actions.child(ui::button("compare-last-ok", t_en(lang, "对比最近成功", "Compare last OK"), pal, ui::BtnKind::Ghost, false)
            .child(icons::icon("history", 13., pal.ink_secondary))
            .on_click(cx.listener(move |this, _, _, cx| this.open_compare(rid, Some(ok.id), cx))));
    }
    ui::vstack(8.).w_full().mb(px(18.)).p(px(14.)).rounded(px(12.)).border_1().border_color(pal.crit).bg(pal.crit_tint)
        .child(div().flex().flex_wrap().items_center().justify_between().gap(px(8.)).child(meta).child(actions))
        .child(div().p(px(10.)).rounded(px(8.)).border_1().border_color(pal.hairline).bg(pal.canvas_bg)
            .child(render_plain_pre("run-summary-pre", &summary, pal)))
        .into_any_element()
}

fn render_script_output(
    app: &AppState, payload: &serde_json::Value, prioritize_stderr: bool, pal: &Palette, cx: &mut Context<AppState>,
) -> AnyElement {
    let lang = app.language;
    let stdout = payload.get("stdout").and_then(|v| v.as_str()).unwrap_or("").trim();
    let stderr = payload.get("stderr").and_then(|v| v.as_str()).unwrap_or("").trim();
    let exit_code = payload.get("exit_code").and_then(|v| v.as_i64());
    let duration = payload.get("duration_ms").and_then(|v| v.as_i64());
    let attempts = payload.get("attempts").and_then(|v| v.as_i64()).unwrap_or(0);
    let truncated = payload.get("truncated").and_then(|v| v.as_bool()).unwrap_or(false);
    let error = payload.get("error").and_then(|v| v.as_str()).filter(|e| !e.is_empty());
    let stderr_err = prioritize_stderr || exit_code.is_some_and(|c| c != 0) || error.is_some();

    let log_block = |id: &'static str, title: String, body: &str, color: Option<gpui::Rgba>, cx: &mut Context<AppState>| {
        let copy_body = body.to_string();
        ui::vstack(6.).w_full().my(px(8.))
            .child(ui::row_between(8.)
                .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(color.unwrap_or(pal.ink_secondary)).child(title))
                .child(ui::button(SharedString::from(format!("copy-script-{id}")), t_en(lang, "复制", "Copy"), pal, ui::BtnKind::Ghost, false)
                    .h(px(24.)).px(px(8.)).text_size(px(12.)).child(icons::icon("copy", 12., pal.ink_muted))
                    .on_click(cx.listener(move |this, _, _, cx| this.copy_text(&copy_body, t_en(this.language, "已复制输出", "Output copied"), cx)))))
            .child(div().w_full().rounded(px(8.)).border_1().border_color(pal.hairline).bg(pal.well_bg).overflow_hidden()
                .child(div().w_full().p(px(12.)).max_h(px(360.))
                    .child(render_plain_pre(SharedString::from(format!("script-log-{id}")), body, pal))
                    .overflow_y_scrollbar().id(SharedString::from(format!("task-log-pre-{id}")))))
    };

    let mut wrap = ui::vstack(0.).w_full();
    if !prioritize_stderr {
        let mut meta = Vec::new();
        if let Some(c) = exit_code { meta.push(format!("{} {c}", t_en(lang, "退出码", "Exit code"))); }
        if let Some(ms) = duration { meta.push(format!("{ms} ms")); }
        if attempts > 1 { meta.push(if lang == UiLanguage::En { format!("{attempts} attempts") } else { format!("共尝试 {attempts} 次") }); }
        if truncated { meta.push(t(lang, "输出已截断")); }
        if !meta.is_empty() { wrap = wrap.child(div().flex().gap(px(14.)).text_size(px(13.)).text_color(pal.ink_secondary).child(meta.join("   "))); }
    }
    if let Some(err) = error.filter(|_| exit_code.is_none() && !prioritize_stderr) {
        wrap = wrap.child(div().text_size(px(14.)).text_color(pal.crit).child(err.to_string()));
    }
    let out_b = (!stdout.is_empty()).then(|| log_block("stdout", t(lang, "标准输出"), stdout, None, cx));
    let err_b = (!stderr.is_empty()).then(|| log_block("stderr", if stderr_err { t(lang, "错误输出") } else { t_en(lang, "诊断输出 (stderr)", "Diagnostic output (stderr)") }, stderr, stderr_err.then_some(pal.crit), cx));
    let mut logs = ui::vstack(0.);
    let pair = if prioritize_stderr { [err_b, out_b] } else { [out_b, err_b] };
    for b in pair.into_iter().flatten() { logs = logs.child(b); }
    wrap = wrap.child(logs);
    if stdout.is_empty() && stderr.is_empty() { wrap = wrap.child(ui::hint_text(t(lang, "这次运行没有输出。"), pal)); }
    wrap.into_any_element()
}

fn render_execution_details(
    app: &mut AppState, run: &BotRunRecord, trigger_text: &str, pal: &Palette, cx: &mut Context<AppState>,
) -> AnyElement {
    let lang = app.language;
    let mut section = ui::vstack(0.).w_full().mt(px(18.)).pt(px(14.)).border_t_1().border_color(pal.hairline)
        .child(ui::row_between(8.).mb(px(10.))
            .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(t(lang, "执行详情")))
            .child(ui::button("hide-details", t_en(lang, "收起", "Collapse"), pal, ui::BtnKind::Ghost, false)
                .on_click(cx.listener(|this, _, _, cx| { this.execution_details_open = false; cx.notify(); }))))
        .child(div().text_size(px(12.)).text_color(pal.ink_muted).mb(px(8.)).child(format!("{trigger_text} · #{}", run.id)));
    if let Some(exp) = run.output.payload.get("exported").and_then(|v| v.as_str()) {
        section = section.child(div().text_size(px(12.)).text_color(pal.ink_muted).mb(px(8.)).child(format!("{} · {exp}", t_en(lang, "已导出", "Exported"))));
    }
    if let Some(delta) = run.output.payload.get("delta").and_then(|v| v.as_str()).filter(|d| matches!(*d, "unchanged" | "changed")) {
        let same = delta == "unchanged";
        section = section.child(div().mb(px(8.)).child(ui::mono_pill(if same { t(lang, "无变化静默") } else { t(lang, "有新增变化") }, pal, Some(if same { pal.ink_secondary } else { pal.sky }))));
    }
    if run.output.kind == "observation" && !is_slim_run(run) {
        let observations = run.output.payload.get("observations").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        if !observations.is_empty() {
            section = section.child(div().mb(px(8.)).text_size(px(13.)).text_color(pal.ink_secondary)
                .child(format!("{} {} {}", t_en(lang, "查看", "View"), observations.len(), t_en(lang, "条观察详情", "observation(s)"))));
            let mut list = ui::vstack(7.).pl(px(12.)).ml(px(6.)).border_l_1().border_color(pal.hairline_strong);
            for (i, obs) in observations.iter().enumerate() {
                let subject = obs.get("subject").and_then(|v| v.as_str()).unwrap_or("");
                let source_id = obs.get("source_id").and_then(|v| v.as_str()).unwrap_or("");
                let sample_kind = obs.get("kind").and_then(|v| v.as_str()).unwrap_or("");
                let p = obs.get("payload").cloned().unwrap_or(serde_json::Value::Null);
                let name = p.get("name").and_then(|v| v.as_str()).or_else(|| p.get("tool_name").and_then(|v| v.as_str())).unwrap_or(subject);
                let detail = if sample_kind == "http_probe" {
                    [p.get("status_code").map(|v| v.to_string()), p.get("latency_ms").and_then(|v| v.as_i64()).map(|ms| format!("{ms} ms")), p.get("error").and_then(|v| v.as_str()).map(str::to_string)]
                } else {
                    [p.get("status").map(|v| v.as_str().unwrap_or("").to_string()), p.get("exit_code").map(|v| v.to_string()), p.get("error").and_then(|v| v.as_str()).map(str::to_string)]
                }.into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                let body = ["text", "stdout", "stderr"].into_iter().filter_map(|k| p.get(k).and_then(|v| v.as_str())).filter(|s| !s.trim().is_empty()).collect::<Vec<_>>().join("\n");
                let body_text = if body.is_empty() { serde_json::to_string_pretty(&p).unwrap_or_default() } else { body };
                list = list.child(ui::vstack(2.)
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(name.to_string()))
                    .child(div().text_size(px(12.)).text_color(pal.ink_muted).child(if detail.is_empty() { source_id.to_string() } else { detail }))
                    .child(div().mt(px(4.)).p(px(8.)).rounded(px(6.)).border_1().border_color(pal.hairline).bg(pal.well_bg)
                        .child(render_plain_pre(SharedString::from(format!("source-body-pre-{i}")), &body_text, pal))));
            }
            section = section.child(list);
        }
    }
    section.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(phase: &str, msg: &str, detail: Option<&str>) -> RunProgressEvent {
        RunProgressEvent { bot_id: "b1".into(), phase: phase.into(), message: msg.into(), detail: detail.map(str::to_string), ts: "12:00:00".into() }
    }

    #[test]
    fn extract_live_focus_action_skips_empty_and_truncates_utf8_safely() {
        let logs = vec![
            ev("tool", "git   status\n--short", Some("repo check")),
            ev("info", "   \n  ", None),
        ];
        let focus = extract_live_focus_action(&logs, UiLanguage::Zh).unwrap();
        assert_eq!(focus.phase, "tool");
        assert_eq!(focus.label, "调用工具");
        assert_eq!(focus.summary, "git status --short");
        assert_eq!(focus.detail.as_deref(), Some("repo check"));

        let long_cn = "检查".repeat(80);
        let focus_long = extract_live_focus_action(&[ev("output", &long_cn, Some(&long_cn))], UiLanguage::En).unwrap();
        assert_eq!(focus_long.label, "Output");
        assert!(focus_long.summary.ends_with('…'));
        assert!(focus_long.summary.chars().count() <= 97);
        assert!(focus_long.detail.is_some());

        assert!(extract_live_focus_action(&[ev("info", "   ", None)], UiLanguage::Zh).is_none());
    }
}
