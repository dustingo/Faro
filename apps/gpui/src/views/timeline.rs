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
use crate::views::chain_stage::render_chain_stage;
use crate::views::markdown_view::{markdown_view, render_plain_pre};

fn content_wrap(child: impl IntoElement) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .w_full()
        .max_w(px(1080.))
        .mx_auto()
        .px(px(32.))
        .pt(px(26.))
        .pb(px(40.))
        .child(child)
}

#[allow(clippy::too_many_arguments)]
fn empty_state(
    app: &AppState,
    bot: &BotRecord,
    title: String,
    message: String,
    status: String,
    can_try_run: bool,
    pal: &Palette,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let lang = app.language;
    let bot_id = bot.id.clone();
    let mut actions = div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .mt(px(18.));
    if can_try_run {
        actions = actions.child(
            ui::button(
                "empty-run",
                t_en(lang, "试跑一次", "Run once"),
                pal,
                ui::BtnKind::Primary,
                false,
            )
            .child(icons::icon("play", 15., pal.primary_fg))
            .on_click(cx.listener(move |this, _ev, _window, cx| {
                this.run_bot(&bot_id, cx);
            })),
        );
    }
    let bot_for_edit = bot.clone();
    actions = actions.child(
        ui::button(
            "empty-edit",
            t_en(lang, "编辑配置", "Edit Bot"),
            pal,
            ui::BtnKind::Ghost,
            false,
        )
        .child(icons::icon("sliders", 15., pal.ink_secondary))
        .on_click(cx.listener(move |this, _ev, _window, cx| {
            let bot = bot_for_edit.clone();
            this.edit_task_or_inspector(&bot, cx);
        })),
    );
    content_wrap(
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .min_h(px(430.))
            .py(px(42.))
            .text_center()
            .child(
                div()
                    .size(px(72.))
                    .rounded(px(20.))
                    .border_1()
                    .border_color(pal.hairline)
                    .bg(pal.well_bg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(ui::avatar(
                        if bot.config.avatar.is_empty() {
                            None
                        } else {
                            Some(bot.config.avatar.as_str())
                        },
                        44.,
                    )),
            )
            .child(
                div()
                    .mt(px(18.))
                    .text_size(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.ink)
                    .child(title),
            )
            .child(
                div()
                    .mt(px(6.))
                    .max_w(px(390.))
                    .text_size(px(14.))
                    .line_height(px(24.))
                    .text_color(pal.ink_secondary)
                    .child(message),
            )
            .child(
                div()
                    .mt(px(10.))
                    .text_size(px(13.))
                    .text_color(pal.ink_muted)
                    .child(status),
            )
            .child(actions),
    )
    .into_any_element()
}

pub fn render_bot_content(
    app: &mut AppState,
    bot: &BotRecord,
    _window: &mut Window,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let pal = *theme::palette(app.theme);
    let lang = app.language;
    let kind = normalize_bot_type(&bot.bot_type);
    let run = app.current_run_for(bot);
    let spec = spec_of(bot);

    if app.running_bots.contains(&bot.id) && app.selected_snapshot.is_none() {
        return render_progress(app, bot, &pal, cx);
    }

    if run.is_none() && kind == "custom" && !spec.sources.iter().any(|s| s.enabled) {
        return empty_state(
            app,
            bot,
            t_en(lang, "还没有配置任务", "No task configured yet"),
            t_en(
                lang,
                "编辑 Bot 并启用任务后，就可以开始运行。",
                "Edit this Bot and enable a source to start running.",
            ),
            t(lang, "等待数据源接入"),
            false,
            &pal,
            cx,
        );
    }
    if run.is_none() {
        let can_try = bot.enabled && spec.sources.iter().any(|s| s.enabled);
        return empty_state(
            app,
            bot,
            t_en(lang, "工作台已就绪", "Workspace ready"),
            if can_try {
                t_en(
                    lang,
                    "试跑一次以验证任务，结果和运行历史会保存在这里。",
                    "Run once to verify this Bot. Results and history will appear here.",
                )
            } else {
                t_en(
                    lang,
                    "启用此 Bot 后即可开始运行。",
                    "Enable this Bot to start running.",
                )
            },
            if bot.enabled {
                t(lang, "待命")
            } else {
                t(lang, "Bot 当前已暂停")
            },
            can_try,
            &pal,
            cx,
        );
    }
    let run = run.unwrap();
    let is_historical = app
        .selected_snapshot
        .as_ref()
        .map(|s| s.bot_id == bot.id && app.latest_runs.get(&bot.id).map(|r| r.id) != Some(s.id))
        .unwrap_or(false);
    let trigger_text = format!(
        "{} · {}",
        match run.trigger_type.as_str() {
            "schedule" => t(lang, "定时触发"),
            "chain" => t(lang, "协同"),
            _ => t(lang, "手动运行"),
        },
        run.finished_at
            .get(5..19)
            .unwrap_or("")
            .replace('T', " ")
    );
    let attention = if run.output.kind == "observation" {
        run.focus_count
    } else {
        0
    };
    let status_color = if run.status != "ok" {
        pal.crit
    } else if attention > 0 {
        pal.amber
    } else {
        pal.ok
    };

    // ---- heading row ----
    let history_btn = div()
        .id("btn-history")
        .h(px(34.))
        .px(px(13.))
        .rounded(px(11.))
        .flex()
        .items_center()
        .gap(px(6.))
        .cursor_pointer()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(pal.ink_secondary)
        .hover(move |s| s.bg(pal.hover_bg))
        .child(icons::icon("history", 13., pal.ink_secondary))
        .child(
            div()
                .text_color(pal.ink_muted)
                .font_weight(FontWeight::MEDIUM)
                .child(t_en(lang, "历史", "History")),
        )
        .child(
            div()
                .text_color(pal.ink)
                .child(run.finished_at.get(0..19).unwrap_or("").replace('T', " ")),
        )
        .child(icons::icon("chevronDown", 14., pal.ink_muted))
        .on_click(cx.listener(|this, _ev, _window, cx| {
            if let Some(bot) = this.active_bot() {
                if this.entries.is_empty() {
                    this.bridge.refresh_entries();
                }
                let current = this.current_run_for(&bot);
                let records: Vec<&RunEntry> =
                    this.entries.iter().filter(|e| e.bot_id == bot.id).collect();
                let idx = records
                    .iter()
                    .position(|e| Some(e.id) == current.as_ref().map(|r| r.id))
                    .unwrap_or(0);
                this.history_scroll
                    .scroll_to_item(idx, gpui::ScrollStrategy::Top);
                this.history_selected_bot = Some(bot.id.clone());
                this.history_modal_open = true;
                cx.notify();
            }
        }));

    let entry = app
        .entries
        .iter()
        .find(|e| e.id == run.id && e.bot_id == bot.id)
        .cloned();
    let mut heading = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .mb(px(20.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(history_btn)
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(status_color)
                        .child(run_status_label(lang, &run.status)),
                )
                .when(is_historical, |this| {
                    this.child(ui::mono_pill(
                        t_en(lang, "历史快照", "Snapshot"),
                        &pal,
                        None,
                    ))
                }),
        );
    if let Some(entry) = entry {
        let starred = entry.starred;
        let bot_id = bot.id.clone();
        let run_id = run.id;
        heading = heading.child(
            div()
                .id(SharedString::from(format!("result-star-{}", run.id)))
                .size(px(28.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_size(px(20.))
                .text_color(if starred { pal.amber } else { pal.ink_muted })
                .child(if starred { "★" } else { "☆" })
                .on_click(cx.listener(move |this, _ev, _window, _cx| {
                    this.mark_run_starred(&bot_id, run_id, !starred);
                })),
        );
    }

    let mut column = div().flex().flex_col().w_full().child(heading);

    // provenance chip
    if let (Some(parent_bot_id), Some(parent_run_id)) =
        (run.parent_bot_id.clone(), run.parent_run_id)
    {
        let parent_name = app
            .bots
            .iter()
            .find(|b| b.id == parent_bot_id)
            .map(|b| b.name.clone())
            .unwrap_or_else(|| parent_bot_id.clone());
        let text = if lang == UiLanguage::En {
            format!("↳ Triggered by {parent_name} #{parent_run_id}")
        } else {
            format!("↳ 由「{parent_name}」#{parent_run_id} 协同触发")
        };
        let pid = parent_bot_id.clone();
        column = column.child(
            div().mb(px(12.)).child(
                div()
                    .id("provenance-chip")
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(pal.hairline_strong)
                    .bg(pal.pill_bg)
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(pal.ink)
                    .child(text)
                    .on_click(cx.listener(move |this, _ev, _window, cx| {
                        this.open_saved(&pid, parent_run_id, cx);
                    })),
            ),
        );
    }

    // failure summary card
    if matches!(run.status.as_str(), "failed" | "partial") {
        column = column.child(render_failure_card(app, bot, &run, &pal, cx));
    }

    let mut prose: Vec<AnyElement> = Vec::new();
    let mut findings_el: Option<AnyElement> = None;
    let slim = is_slim_run(&run);
    if slim {
        if !run.output.summary.is_empty() {
            prose.push(ui::hint_text(run.output.summary.clone(), &pal).into_any_element());
        }
        prose.push(ui::report_skeleton(&pal));
    } else if run.output.kind == "observation" {
        let mut show_work_details = true;
        let observations: Vec<serde_json::Value> = run
            .output
            .payload
            .get("observations")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        for (obs_idx, obs) in observations.iter().enumerate() {
            let sample_kind = obs
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let payload = obs.get("payload").cloned().unwrap_or(serde_json::Value::Null);
            if sample_kind == "agent_text" {
                if let Some(text) = payload.get("text").and_then(|v| v.as_str()) {
                    if !text.trim().is_empty() {
                        prose.push(
                            div()
                                .w_full()
                                .mb(px(14.))
                                .child(markdown_view(
                                    app,
                                    text,
                                    &format!("obs-{}-{}-{obs_idx}", bot.id, run.id),
                                    cx,
                                ))
                                .into_any_element(),
                        );
                    }
                }
            }
        }
        if kind == "cli_task"
            && observations.len() == 1
            && observations[0].get("kind").and_then(|v| v.as_str()) == Some("cli")
        {
            show_work_details = false;
            let payload = observations[0]
                .get("payload")
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            prose.clear();
            prose.push(render_script_output(
                app,
                &payload,
                matches!(run.status.as_str(), "failed" | "partial"),
                &pal,
                cx,
            ));
        }
        if show_work_details {
            if let Some(err) = run
                .error
                .as_deref()
                .filter(|e| !e.trim().is_empty() && !matches!(run.status.as_str(), "failed" | "partial"))
            {
                prose.push(
                    div()
                        .mb(px(12.))
                        .text_size(px(14.))
                        .text_color(pal.crit)
                        .child(err.to_string())
                        .into_any_element(),
                );
            }
            if prose.is_empty() && !run.output.summary.is_empty() {
                prose.push(
                    div()
                        .mb(px(14.))
                        .text_size(px(14.))
                        .line_height(px(24.))
                        .text_color(pal.ink)
                        .child(run.output.summary.clone())
                        .into_any_element(),
                );
            }
        }
        if show_work_details {
            let findings = unified_findings(&run);
            if !findings.is_empty() {
                let mut stream = div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .border_t_1()
                    .border_color(pal.hairline)
                    .mb(px(16.));
                for finding in findings {
                    let id = format!("observation:{}", finding.id);
                    let expanded = app.expanded_finding_id.as_deref() == Some(id.as_str());
                    let fid = id.clone();
                    let row = div()
                        .id(SharedString::from(format!("finding-{}", finding.id)))
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap(px(14.))
                        .px(px(10.))
                        .mx(px(-10.))
                        .py(px(13.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .when(expanded, |this| this.bg(pal.active_bg))
                        .hover(move |s| s.bg(pal.hover_bg))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(ui::mono_pill(finding.severity.as_str(), &pal, None))
                                        .child(
                                            div()
                                                .text_size(px(14.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(pal.ink)
                                                .child(finding.title.clone()),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(pal.ink_secondary)
                                        .child(finding.subject.clone()),
                                ),
                        )
                        .child(icons::icon(
                            if expanded { "chevronDown" } else { "chevronRight" },
                            15.,
                            pal.ink_muted,
                        ))
                        .on_click(cx.listener(move |this, _ev, _window, cx| {
                            if this.expanded_finding_id.as_deref() == Some(fid.as_str()) {
                                this.expanded_finding_id = None;
                            } else {
                                this.expanded_finding_id = Some(fid.clone());
                            }
                            cx.notify();
                        }));
                    let mut item = div()
                        .flex()
                        .flex_col()
                        .border_b_1()
                        .border_color(pal.hairline)
                        .child(row);
                    if expanded {
                        item = item.child(
                            div()
                                .mb(px(10.))
                                .p(px(12.))
                                .rounded(px(8.))
                                .border_1()
                                .border_color(pal.hairline)
                                .bg(pal.well_bg)
                                .child(markdown_view(
                                    app,
                                    &finding.summary,
                                    &format!("finding-{}-{}", finding.id, expanded as i32),
                                    cx,
                                )),
                        );
                    }
                    stream = stream.child(item);
                }
                findings_el = Some(stream.into_any_element());
            }
        }
    } else {
        if !run.output.markdown.trim().is_empty() {
            prose.push(
                div()
                    .w_full()
                    .mb(px(14.))
                    .child(markdown_view(
                        app,
                        &run.output.markdown,
                        &format!("run-{}-{}", bot.id, run.id),
                        cx,
                    ))
                    .into_any_element(),
            );
        } else {
            let text = if !run.output.summary.is_empty() {
                run.output.summary.clone()
            } else {
                run.error.clone().unwrap_or_default()
            };
            if !text.is_empty() {
                prose.push(
                    div()
                        .mb(px(14.))
                        .text_size(px(14.))
                        .line_height(px(24.))
                        .text_color(pal.ink)
                        .child(text)
                        .into_any_element(),
                );
            }
        }
    }

    for el in prose {
        column = column.child(el);
    }
    if let Some(f) = findings_el {
        column = column.child(f);
    }

    if app.execution_details_open {
        column = column.child(render_execution_details(
            app,
            bot,
            &run,
            &trigger_text,
            &pal,
            cx,
        ));
    }

    content_wrap(column).into_any_element()
}

fn render_progress(
    app: &mut AppState,
    bot: &BotRecord,
    pal: &Palette,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let lang = app.language;
    let logs = app.run_logs.get(&bot.id).cloned().unwrap_or_default();
    let latest_msg = logs
        .last()
        .map(|e| e.message.clone())
        .unwrap_or_else(|| t(lang, "等待执行输出…"));
    let step_idx = progress_step_index(&logs);
    let phase_label = progress_phase_label(lang, step_idx);
    let elapsed = app
        .running_started_at
        .get(&bot.id)
        .copied()
        .map(format_elapsed_seconds)
        .unwrap_or_else(|| "0s".into());
    let stream_collapsed = app.live_stream_collapsed.contains(&bot.id);
    let can_takeover = app
        .running_sessions
        .get(&bot.id)
        .is_some_and(|sess| {
            faro_core::agent_cli::resume_cli_args(&sess.cli_id, &sess.model, &sess.session_id)
                .is_some()
        });
    let bot_id_takeover = bot.id.clone();
    let bot_id_toggle = bot.id.clone();

    let mut steps = div()
        .flex()
        .justify_between()
        .mt(px(10.))
        .text_size(px(11.))
        .text_color(pal.ink_muted);
    for (i, label) in [
        t_en(lang, "开始执行", "Start"),
        t_en(lang, "处理任务", "Process"),
        t(lang, "生成结果"),
    ]
    .into_iter()
    .enumerate()
    {
        steps = steps.child(
            div()
                .text_color(if i <= step_idx { pal.sky } else { pal.ink_muted })
                .child(label),
        );
    }

    // Build rows only when expanded so collapsed runs do zero list layout work.
    let stream_panel: Option<AnyElement> = if stream_collapsed {
        None
    } else {
        let mut log_rows = div().flex().flex_col().gap(px(4.)).w_full();
        if logs.is_empty() {
            log_rows = log_rows.child(
                div()
                    .text_size(px(12.))
                    .text_color(pal.ink_muted)
                    .child(t(lang, "等待实时执行流…")),
            );
        }
        for ev in &logs {
            let (tag_label, tag_color, msg_color) = match ev.phase.as_str() {
                "tool" => ("$", pal.sky, pal.ink),
                "output" => ("◆", pal.ok, pal.ink),
                "error" => ("!", pal.crit, pal.crit),
                "session" => ("●", pal.ok, pal.ok),
                _ => ("·", pal.ink_muted, pal.ink_secondary),
            };
            let mut row = div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .py(px(3.))
                .border_b_1()
                .border_color(pal.hairline)
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(11.))
                                .text_color(pal.ink_muted)
                                .child(ev.ts.clone()),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .w(px(12.))
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tag_color)
                                .child(tag_label),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .text_size(px(12.))
                                .text_color(msg_color)
                                .child(ev.message.clone()),
                        ),
                );
            if let Some(detail) = ev.detail.as_ref().filter(|d| !d.is_empty()) {
                let is_stderr = detail == "stderr" || ev.phase == "error";
                row = row.child(
                    div()
                        .w_full()
                        .pl(px(68.))
                        .text_size(px(11.5))
                        .text_color(if is_stderr {
                            pal.crit
                        } else if ev.phase == "tool" {
                            pal.ink
                        } else {
                            pal.ink_secondary
                        })
                        .child(detail.clone()),
                );
            }
            log_rows = log_rows.child(row);
        }
        Some(
            div()
                .mt(px(10.))
                .rounded(px(10.))
                .border_1()
                .border_color(pal.hairline)
                .bg(pal.canvas_bg)
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(12.))
                        .py(px(7.))
                        .border_b_1()
                        .border_color(pal.hairline)
                        .bg(pal.well_bg)
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(pal.ink_secondary)
                                .child(if lang == UiLanguage::En {
                                    format!("Live stream · {} events", logs.len())
                                } else {
                                    format!("实时执行流 · {} 条事件", logs.len())
                                }),
                        )
                        .child(
                            div()
                                .font_family(theme::mono_font())
                                .text_size(px(11.))
                                .text_color(pal.ink_muted)
                                .child(t_en(lang, "内存缓冲 ≤ 128 KB · 不落库", "In-memory ≤ 128 KB")),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .px(px(12.))
                        .py(px(8.))
                        .max_h(px(360.))
                        .font_family(theme::mono_font())
                        .text_size(px(12.))
                        .child(log_rows)
                        .overflow_y_scrollbar()
                        .id("bot-run-log"),
                )
                .into_any_element(),
        )
    };

    let mut header_actions = div().ml_auto().flex().items_center().gap(px(8.));
    if can_takeover {
        header_actions = header_actions.child(ui::with_tooltip(
            ui::button(
                "btn-takeover-terminal",
                t_en(lang, "转入终端接管", "Take over in terminal"),
                pal,
                ui::BtnKind::Primary,
                false,
            )
            .on_click(cx.listener(move |this, _ev, _window, cx| {
                this.take_over_running_bot(&bot_id_takeover, cx);
            })),
            t_en(
                lang,
                "停止后台运行，并携带当前会话无缝转入右侧交互终端",
                "Stop the background run and resume this exact session in the interactive terminal",
            ),
        ));
    }
    header_actions = header_actions.child(
        ui::button(
            "btn-toggle-live-stream",
            if stream_collapsed {
                t_en(lang, "展开实时流", "Show live stream")
            } else {
                t_en(lang, "收起实时流", "Hide stream")
            },
            pal,
            ui::BtnKind::Normal,
            false,
        )
        .on_click(cx.listener(move |this, _ev, _window, cx| {
            if !this.live_stream_collapsed.remove(&bot_id_toggle) {
                this.live_stream_collapsed.insert(bot_id_toggle.clone());
            }
            cx.notify();
        })),
    );

    content_wrap(
        div()
            .mt(px(28.))
            .p(px(20.))
            .rounded(px(12.))
            .border_1()
            .border_color(pal.hairline_strong)
            .bg(pal.well_bg)
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(ui::spinner(
                        SharedString::from(format!("bot-run-spinner-{}", bot.id)),
                        14.,
                        pal.hairline_strong,
                        pal.sky,
                    ))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.ink)
                            .child(phase_label),
                    )
                    .child(ui::mono_pill(elapsed, pal, None))
                    .child(header_actions),
            )
            .child(
                div()
                    .mt(px(6.))
                    .font_family(theme::mono_font())
                    .text_size(px(11.5))
                    .text_color(pal.ink_muted)
                    .truncate()
                    .child(latest_msg),
            )
            .child(
                div()
                    .mt(px(12.))
                    .h(px(4.))
                    .w_full()
                    .rounded(px(2.))
                    .bg(pal.hairline)
                    .overflow_hidden()
                    .relative()
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .w(relative(0.38))
                            .rounded(px(2.))
                            .bg(linear_gradient(
                                90.,
                                linear_color_stop(pal.sky, 0.),
                                linear_color_stop(pal.ok, 1.),
                            ))
                            .with_animation(
                                SharedString::from(format!("bot-run-progress-{}", bot.id)),
                                Animation::new(Duration::from_millis(1600))
                                    .repeat()
                                    .with_easing(ease_in_out),
                                move |el, t| el.left(relative(-0.38 + t * 1.38)),
                            ),
                    ),
            )
            .child(steps)
            .when_some(stream_panel, |this, panel| this.child(panel)),
    )
    .into_any_element()
}

fn render_failure_card(
    app: &AppState,
    bot: &BotRecord,
    run: &BotRunRecord,
    pal: &Palette,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let lang = app.language;
    let (summary, full, exit_code, duration_ms, attempts) = extract_run_error_text(lang, run);
    let last_ok = app
        .entries
        .iter()
        .find(|e| e.bot_id == bot.id && e.status == "ok" && e.id != run.id)
        .cloned();
    let mut meta = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(pal.crit)
        .child(run_status_label(lang, &run.status));
    if let Some(code) = exit_code {
        meta = meta.child(ui::mono_pill(
            format!("{} {code}", t_en(lang, "退出码", "Exit")),
            pal,
            Some(pal.crit),
        ));
    }
    if let Some(ms) = duration_ms {
        meta = meta.child(ui::mono_pill(format!("{ms} ms"), pal, None));
    }
    if attempts > 1 {
        meta = meta.child(ui::mono_pill(
            if lang == UiLanguage::En {
                format!("{attempts} attempts")
            } else {
                format!("共尝试 {attempts} 次")
            },
            pal,
            None,
        ));
    }
    let full_copy = full.clone();
    let mut actions = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .child(
            ui::button(
                "copy-run-error",
                t_en(lang, "复制错误", "Copy error"),
                pal,
                ui::BtnKind::Ghost,
                false,
            )
            .child(icons::icon("copy", 13., pal.ink_secondary))
            .on_click(cx.listener(move |this, _ev, _window, cx| {
                this.copy_text(
                    &full_copy,
                    t_en(this.language, "已复制错误信息", "Error copied"),
                    cx,
                );
            })),
        );
    if let Some(ok) = last_ok {
        let run_id = run.id;
        actions = actions.child(
            ui::button(
                "compare-last-ok",
                t_en(lang, "对比最近成功", "Compare last OK"),
                pal,
                ui::BtnKind::Ghost,
                false,
            )
            .child(icons::icon("history", 13., pal.ink_secondary))
            .on_click(cx.listener(move |this, _ev, _window, cx| {
                this.open_compare(run_id, Some(ok.id), cx);
            })),
        );
    }
    div()
        .w_full()
        .mb(px(18.))
        .p(px(14.))
        .rounded(px(12.))
        .border_1()
        .border_color(pal.crit)
        .bg(pal.crit_tint)
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(meta)
                .child(actions),
        )
        .child(
            div()
                .p(px(10.))
                .rounded(px(8.))
                .border_1()
                .border_color(pal.hairline)
                .bg(pal.canvas_bg)
                .child(render_plain_pre("run-summary-pre", &summary, pal)),
        )
        .into_any_element()
}

fn render_script_output(
    app: &AppState,
    payload: &serde_json::Value,
    prioritize_stderr: bool,
    pal: &Palette,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let lang = app.language;
    let stdout = payload
        .get("stdout")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let stderr = payload
        .get("stderr")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let exit_code = payload.get("exit_code").and_then(|v| v.as_i64());
    let duration = payload.get("duration_ms").and_then(|v| v.as_i64());
    let attempts = payload.get("attempts").and_then(|v| v.as_i64()).unwrap_or(0);
    let truncated = payload
        .get("truncated")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let error = payload
        .get("error")
        .and_then(|v| v.as_str())
        .filter(|e| !e.is_empty());
    let stderr_is_error = prioritize_stderr
        || exit_code.map(|c| c != 0).unwrap_or(false)
        || error.is_some();

    let log_block = |log_id: &'static str, title: String, body: &str, color: Option<gpui::Rgba>, cx: &mut Context<AppState>| {
        let copy_body = body.to_string();
        div()
            .w_full()
            .my(px(8.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color.unwrap_or(pal.ink_secondary))
                            .child(title),
                    )
                    .child(
                        ui::button(
                            SharedString::from(format!("copy-script-{log_id}")),
                            t_en(lang, "复制", "Copy"),
                            pal,
                            ui::BtnKind::Ghost,
                            false,
                        )
                        .h(px(24.))
                        .px(px(8.))
                        .text_size(px(12.))
                        .child(icons::icon("copy", 12., pal.ink_muted))
                        .on_click(cx.listener(move |this, _ev, _window, cx| {
                            this.copy_text(
                                &copy_body,
                                t_en(this.language, "已复制输出", "Output copied"),
                                cx,
                            );
                        })),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(pal.hairline)
                    .bg(pal.well_bg)
                    .overflow_hidden()
                    .child(
                        div()
                            .w_full()
                            .p(px(12.))
                            .max_h(px(360.))
                            .child(render_plain_pre(
                                SharedString::from(format!("script-log-{log_id}")),
                                body,
                                pal,
                            ))
                            .overflow_y_scrollbar()
                            .id(SharedString::from(format!("task-log-pre-{log_id}"))),
                    ),
            )
    };

    let mut wrap = div().w_full().flex().flex_col();
    if !prioritize_stderr {
        let mut meta_nodes: Vec<String> = Vec::new();
        if let Some(code) = exit_code {
            meta_nodes.push(format!("{} {code}", t_en(lang, "退出码", "Exit code")));
        }
        if let Some(ms) = duration {
            meta_nodes.push(format!("{ms} ms"));
        }
        if attempts > 1 {
            meta_nodes.push(if lang == UiLanguage::En {
                format!("{attempts} attempts")
            } else {
                format!("共尝试 {attempts} 次")
            });
        }
        if truncated {
            meta_nodes.push(t(lang, "输出已截断"));
        }
        if !meta_nodes.is_empty() {
            wrap = wrap.child(
                div()
                    .flex()
                    .gap(px(14.))
                    .text_size(px(13.))
                    .text_color(pal.ink_secondary)
                    .child(meta_nodes.join("   ")),
            );
        }
    }
    if let Some(err) = error {
        if exit_code.is_none() && !prioritize_stderr {
            wrap = wrap.child(
                div()
                    .text_size(px(14.))
                    .text_color(pal.crit)
                    .child(err.to_string()),
            );
        }
    }
    let stdout_block = if !stdout.is_empty() {
        Some(log_block("stdout", t(lang, "标准输出"), stdout, None, cx))
    } else {
        None
    };
    let stderr_block = if !stderr.is_empty() {
        Some(log_block(
            "stderr",
            if stderr_is_error {
                t(lang, "错误输出")
            } else {
                t_en(lang, "诊断输出 (stderr)", "Diagnostic output (stderr)")
            },
            stderr,
            if stderr_is_error {
                Some(pal.crit)
            } else {
                None
            },
            cx,
        ))
    } else {
        None
    };
    let mut logs = div().flex().flex_col();
    if prioritize_stderr {
        if let Some(block) = stderr_block {
            logs = logs.child(block);
        }
        if let Some(block) = stdout_block {
            logs = logs.child(block);
        }
    } else {
        if let Some(block) = stdout_block {
            logs = logs.child(block);
        }
        if let Some(block) = stderr_block {
            logs = logs.child(block);
        }
    }
    wrap = wrap.child(logs);
    if stdout.is_empty() && stderr.is_empty() {
        wrap = wrap.child(ui::hint_text(t(lang, "这次运行没有输出。"), pal));
    }
    wrap.into_any_element()
}

fn render_execution_details(
    app: &mut AppState,
    bot: &BotRecord,
    run: &BotRunRecord,
    trigger_text: &str,
    pal: &Palette,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let lang = app.language;
    let mut section = div()
        .w_full()
        .mt(px(18.))
        .pt(px(14.))
        .border_t_1()
        .border_color(pal.hairline)
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .mb(px(10.))
                .child(
                    div()
                        .text_size(px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.ink)
                        .child(t(lang, "执行详情")),
                )
                .child(
                    ui::button(
                        "hide-details",
                        t_en(lang, "收起", "Collapse"),
                        pal,
                        ui::BtnKind::Ghost,
                        false,
                    )
                    .on_click(cx.listener(|this, _ev, _window, cx| {
                        this.execution_details_open = false;
                        cx.notify();
                    })),
                ),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(pal.ink_muted)
                .mb(px(8.))
                .child(format!("{trigger_text} · #{}", run.id)),
        );
    if let Some(exported) = run.output.payload.get("exported").and_then(|v| v.as_str()) {
        section = section.child(
            div()
                .text_size(px(12.))
                .text_color(pal.ink_muted)
                .mb(px(8.))
                .child(format!("{} · {exported}", t_en(lang, "已导出", "Exported"))),
        );
    }
    let delta = run.output.payload.get("delta").and_then(|v| v.as_str());
    if delta == Some("unchanged") || delta == Some("changed") {
        section = section.child(
            div()
                .mb(px(8.))
                .child(ui::mono_pill(
                    if delta == Some("unchanged") {
                        t(lang, "无变化静默")
                    } else {
                        t(lang, "有新增变化")
                    },
                    pal,
                    Some(if delta == Some("unchanged") { pal.ink_secondary } else { pal.sky }),
                )),
        );
    }
    section = section.child(render_chain_stage(app, bot, cx));
    if run.output.kind == "observation" && !is_slim_run(run) {
        let observations: Vec<serde_json::Value> = run
            .output
            .payload
            .get("observations")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        if !observations.is_empty() {
            section = section.child(
                div()
                    .mb(px(8.))
                    .text_size(px(13.))
                    .text_color(pal.ink_secondary)
                    .child(format!(
                        "{} {} {}",
                        t_en(lang, "查看", "View"),
                        observations.len(),
                        t_en(lang, "条观察详情", "observation(s)")
                    )),
            );
            let mut list = div()
                .flex()
                .flex_col()
                .gap(px(7.))
                .pl(px(12.))
                .ml(px(6.))
                .border_l_1()
                .border_color(pal.hairline_strong);
            for (obs_idx, obs) in observations.iter().enumerate() {
                let subject = obs.get("subject").and_then(|v| v.as_str()).unwrap_or("");
                let source_id = obs.get("source_id").and_then(|v| v.as_str()).unwrap_or("");
                let sample_kind = obs.get("kind").and_then(|v| v.as_str()).unwrap_or("");
                let payload = obs.get("payload").cloned().unwrap_or(serde_json::Value::Null);
                let name = payload
                    .get("name")
                    .and_then(|v| v.as_str())
                    .or_else(|| payload.get("tool_name").and_then(|v| v.as_str()))
                    .unwrap_or(subject);
                let detail = if sample_kind == "http_probe" {
                    let parts = [
                        payload.get("status_code").map(|v| v.to_string()),
                        payload.get("latency_ms").and_then(|v| v.as_i64()).map(|ms| format!("{ms} ms")),
                        payload.get("error").and_then(|v| v.as_str()).map(str::to_string),
                    ];
                    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
                } else {
                    let parts = [
                        payload.get("status").map(|v| v.as_str().unwrap_or("").to_string()),
                        payload.get("exit_code").map(|v| v.to_string()),
                        payload.get("error").and_then(|v| v.as_str()).map(str::to_string),
                    ];
                    parts.into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
                };
                let body = [
                    payload.get("text").and_then(|v| v.as_str()),
                    payload.get("stdout").and_then(|v| v.as_str()),
                    payload.get("stderr").and_then(|v| v.as_str()),
                ]
                .into_iter()
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .collect::<Vec<_>>()
                .join("\n");
                let body_text = if body.is_empty() {
                    serde_json::to_string_pretty(&payload).unwrap_or_default()
                } else {
                    body
                };
                list = list.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(pal.ink)
                                .child(name.to_string()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(pal.ink_muted)
                                .child(if detail.is_empty() {
                                    source_id.to_string()
                                } else {
                                    detail
                                }),
                        )
                        .child(
                            div()
                                .mt(px(4.))
                                .p(px(8.))
                                .rounded(px(6.))
                                .border_1()
                                .border_color(pal.hairline)
                                .bg(pal.well_bg)
                                .child(render_plain_pre(
                                    SharedString::from(format!("source-body-pre-{obs_idx}")),
                                    &body_text,
                                    pal,
                                )),
                        ),
                );
            }
            section = section.child(list);
        }
    }
    section.into_any_element()
}
