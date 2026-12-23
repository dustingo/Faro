
use gpui::prelude::*;
use gpui::{
    div, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Rgba, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::chart::AreaChart;
use gpui_component::diff::{Diff, DiffFile, DiffMode, DiffState};
use gpui_component::scroll::ScrollableElement;

use crate::i18n::{t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::state::{AppState, CompareAiState, CompareState, DropdownOption};
use crate::theme::{self, Palette};
use crate::ui;
use crate::views::markdown_view::markdown_view;

pub fn build_unified_patch(left_name: &str, right_name: &str, diff: &[(char, String)]) -> String {
    if diff.is_empty() {
        return String::new();
    }
    let old_count = diff.iter().filter(|(s, _)| *s == ' ' || *s == '-').count();
    let new_count = diff.iter().filter(|(s, _)| *s == ' ' || *s == '+').count();
    let old_start = if old_count == 0 { 0 } else { 1 };
    let new_start = if new_count == 0 { 0 } else { 1 };
    let mut out = format!(
        "--- a/{left_name}\n+++ b/{right_name}\n@@ -{old_start},{old_count} +{new_start},{new_count} @@\n"
    );
    for (sign, line) in diff {
        let sign = match *sign {
            '+' | '-' | ' ' => *sign,
            _ => ' ',
        };
        let clean = line.trim_end_matches('\r');
        out.push(sign);
        out.push_str(clean);
        out.push('\n');
    }
    out
}

#[derive(Clone)]
struct TrendPoint {
    label: String,
    value: f64,
}

fn metric_meta(key: &str) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match key {
        "exit_code" => ("退出码", "Exit code", ""),
        "duration_ms" => ("执行耗时", "Duration", "ms"),
        "latency_ms" => ("响应延迟", "Latency", "ms"),
        "status_code" => ("HTTP 状态码", "HTTP status", ""),
        "failed" => ("失败数", "Failures", ""),
        "disk_pct" => ("磁盘使用率", "Disk usage", "%"),
        "cpu_pct" => ("CPU 使用率", "CPU usage", "%"),
        "mem_pct" => ("内存使用率", "Memory usage", "%"),
        _ => return None,
    })
}

fn format_metric_display(lang: UiLanguage, raw_key: &str) -> (String, String, String) {
    let sep = " · ";
    let (subject, base_key) = match raw_key.rfind(sep) {
        Some(idx) => (&raw_key[..idx], &raw_key[idx + sep.len()..]),
        None => ("", raw_key),
    };
    let meta = metric_meta(base_key);
    let base_label = meta
        .map(|(zh, en, _)| if lang == UiLanguage::En { en } else { zh })
        .unwrap_or(base_key);
    let unit = meta.map(|(_, _, u)| u).unwrap_or("");
    let with_unit = if unit.is_empty() {
        base_label.to_string()
    } else {
        format!("{base_label} ({unit})")
    };
    let label = if subject.is_empty() {
        with_unit
    } else {
        format!("{subject} · {with_unit}")
    };
    (label, unit.to_string(), raw_key.to_string())
}

impl AppState {
    pub fn open_compare(&mut self, run_id: i64, baseline: Option<i64>, cx: &mut Context<Self>) {
        let Some(current) = self.entries.iter().find(|e| e.id == run_id).cloned() else {
            return;
        };
        let runs: Vec<RunEntry> = self
            .entries
            .iter()
            .filter(|r| r.bot_id == current.bot_id)
            .cloned()
            .collect();
        let idx = runs.iter().position(|r| r.id == run_id).unwrap_or(0);
        let explicit_base = baseline.and_then(|bid| runs.iter().find(|r| r.id == bid).cloned());
        let next_run = runs.get(idx + 1).cloned();
        let default_left = explicit_base
            .clone()
            .or_else(|| next_run.clone())
            .unwrap_or_else(|| current.clone());
        let default_right = if explicit_base.is_some() || next_run.is_some() {
            current.clone()
        } else {
            idx.checked_sub(1)
                .and_then(|p| runs.get(p).cloned())
                .unwrap_or_else(|| current.clone())
        };
        let mut state = CompareState::new(
            current.bot_id.clone(),
            runs,
            default_left.id,
            default_right.id,
        );
        let request_id = self.next_request_id;
        self.next_request_id += 1;
        state.load_request = request_id;
        self.compare = Some(state);
        if default_left.id == default_right.id {
            if let Some(c) = self.compare.as_mut() {
                c.loading = false;
            }
        } else {
            self.bridge.read_runs(
                vec![
                    (current.bot_id.clone(), default_left.id),
                    (current.bot_id.clone(), default_right.id),
                ],
                request_id,
            );
        }
        cx.notify();
    }

    pub fn compare_reload(&mut self, cx: &mut Context<Self>) {
        let Some(compare) = self.compare.as_mut() else {
            return;
        };
        if compare.left_id == compare.right_id {
            compare.loading = false;
            compare.records = None;
            compare.contents = None;
            compare.failure = None;
            compare.diff.clear();
            compare.trends = None;
            compare.trends_open = false;
            compare.trends_loading = false;
            compare.trend_request = 0;
            compare.ai = None;
            cx.notify();
            return;
        }
        let bot_id = compare.bot_id.clone();
        let left = compare.left_id;
        let right = compare.right_id;
        compare.loading = true;
        compare.failure = None;
        compare.records = None;
        compare.contents = None;
        compare.diff.clear();
        compare.trends = None;
        compare.trends_open = false;
        compare.trends_loading = false;
        compare.trend_request = 0;
        compare.ai = None;
        let request_id = self.next_request_id;
        self.next_request_id += 1;
        compare.load_request = request_id;
        self.bridge
            .read_runs(vec![(bot_id.clone(), left), (bot_id, right)], request_id);
        cx.notify();
    }

    pub fn close_compare(&mut self, cx: &mut Context<Self>) {
        self.compare = None;
        self.pending_focus_root = true;
        cx.notify();
    }

    pub fn handle_runs_read(
        &mut self,
        request_id: u64,
        result: Result<Vec<BotRunRecord>, String>,
        cx: &mut Context<Self>,
    ) {
        // Snapshot navigation
        let snapshot_match = self
            .pending_snapshot
            .as_ref()
            .map(|(rid, _, _, _)| *rid == request_id)
            .unwrap_or(false);
        if snapshot_match {
            let (_, bot_id, run_id, origin) = self.pending_snapshot.take().unwrap();
            match result {
                Ok(mut runs) => {
                    if let Some(run) = runs.pop() {
                        self.bridge
                            .mark_run(bot_id.clone(), run.id, Some(true), None);
                        self.bridge.refresh_entries();
                        if self.center == origin {
                            self.remember_non_settings_center();
                            self.center = CenterMode::Bot {
                                bot_id: bot_id.clone(),
                            };
                            self.selected_snapshot = Some(run);
                            self.expanded_finding_id = None;
                            self.inspector_collapsed = true;
                            self.history_modal_open = false;
                        }
                    }
                }
                Err(err) => {
                    let _ = run_id;
                    self.toast(err);
                }
            }
            return;
        }

        // Context menu fetch
        let menu_match = self
            .pending_run_menu
            .as_ref()
            .map(|(rid, _, _, _, _)| *rid == request_id)
            .unwrap_or(false);
        if menu_match {
            let (_, bot_id, run_id, x, y) = self.pending_run_menu.take().unwrap();
            match result {
                Ok(mut runs) => {
                    if let Some(run) = runs.pop() {
                        self.open_run_context_menu(&run, &bot_id, x, y, cx);
                    }
                }
                Err(err) => {
                    let _ = run_id;
                    self.toast(err);
                }
            }
            return;
        }

        // Compare loads
        let compare_load = self
            .compare
            .as_ref()
            .map(|c| c.load_request == request_id)
            .unwrap_or(false);
        if compare_load {
            match result {
                Ok(runs) if runs.len() >= 2 => {
                    let a = crate::comparison::content_of(&runs[0]);
                    let b = crate::comparison::content_of(&runs[1]);
                    let diff = crate::comparison::line_diff(&a.text, &b.text);
                    let left_label = format!("run-{}.md", runs[0].id);
                    let right_label = format!("run-{}.md", runs[1].id);
                    let patch = build_unified_patch(&left_label, &right_label, &diff);
                    let parsed_files = if patch.is_empty() {
                        Vec::new()
                    } else {
                        DiffFile::parse(&patch).unwrap_or_default()
                    };
                    let mode = self
                        .compare
                        .as_ref()
                        .map(|c| c.diff_mode)
                        .unwrap_or(DiffMode::Unified);
                    let diff_state = if parsed_files.is_empty() {
                        None
                    } else {
                        Some(cx.new(|cx| DiffState::new(parsed_files, cx).with_mode(mode)))
                    };
                    if let Some(compare) = self.compare.as_mut() {
                        compare.loading = false;
                        compare.failure = None;
                        compare.records = Some((runs[0].clone(), runs[1].clone()));
                        compare.contents = Some((a, b));
                        compare.diff = diff;
                        compare.diff_shown = 600;
                        compare.diff_state = diff_state;
                        compare.trends = None;
                    }
                }
                Ok(_) => {
                    if let Some(compare) = self.compare.as_mut() {
                        compare.loading = false;
                        compare.failure = Some(t_en(
                            self.language,
                            "请选择两次不同的运行",
                            "Select two different runs",
                        ));
                    }
                }
                Err(err) => {
                    if let Some(compare) = self.compare.as_mut() {
                        compare.loading = false;
                        compare.failure = Some(err);
                    }
                }
            }
            return;
        }

        let trend_match = self
            .compare
            .as_ref()
            .map(|c| c.trend_request == request_id)
            .unwrap_or(false);
        if trend_match {
            if let Some(compare) = self.compare.as_mut() {
                compare.trends_loading = false;
                match result {
                    Ok(runs) => {
                        let samples = self.compare_trend_samples.clone();
                        let contents: Vec<crate::comparison::RunContent> =
                            runs.iter().map(crate::comparison::content_of).collect();
                        let mut keys: Vec<String> = Vec::new();
                        for c in &contents {
                            for k in c.metrics.keys() {
                                if !keys.contains(k) {
                                    keys.push(k.clone());
                                }
                            }
                        }
                        let trends: Vec<(String, Vec<Option<f64>>, Vec<String>)> = keys
                            .into_iter()
                            .map(|k| {
                                let values: Vec<Option<f64>> =
                                    contents.iter().map(|c| c.metrics.get(&k).copied()).collect();
                                let times: Vec<String> = samples
                                    .iter()
                                    .map(|(_, _, t)| t.clone())
                                    .collect();
                                (k, values, times)
                            })
                            .collect();
                        compare.trends = Some(trends);
                    }
                    Err(err) => {
                        compare.trends = Some(vec![(
                            err,
                            Vec::new(),
                            Vec::new(),
                        )]);
                    }
                }
            }
            return;
        }

        // Hydration read or other events fallback
        let _ = result;
    }

    pub fn handle_consult_result(&mut self, request_id: u64, result: Result<String, String>) {
        if let Some((key, rid)) = self.connection_test_pending.clone() {
            if rid == request_id {
                self.connection_test_pending = None;
                self.connection_test_result = Some(match result {
                    Ok(text) => {
                        let snippet: String = text.trim().chars().take(120).collect();
                        (
                            key,
                            true,
                            if snippet.is_empty() {
                                "模型已响应".to_string()
                            } else {
                                format!("已响应 · {snippet}")
                            },
                        )
                    }
                    Err(err) => {
                        let snippet: String = err.chars().take(400).collect();
                        (key, false, format!("调用失败 · {snippet}"))
                    }
                });
                return;
            }
        }
        if let Some(compare) = self.compare.as_mut() {
            if let Some(ai) = compare.ai.as_mut() {
                if ai.request_id == request_id && ai.stage == 2 {
                    match result {
                        Ok(text) => {
                            ai.stage = 3;
                            ai.answer = Some(text);
                            ai.error = None;
                        }
                        Err(err) => {
                            ai.stage = 4;
                            ai.error = Some(err);
                        }
                    }
                }
            }
        }
    }

    pub fn render_compare_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let compare = self.compare.clone()?;
        let pal = *theme::palette(self.theme);
        let lang = self.language;
        let bot_name = self
            .bots
            .iter()
            .find(|b| b.id == compare.bot_id)
            .map(|b| b.name.clone())
            .unwrap_or_default();
        let vw = window.viewport_size().width.as_f32();
        let vh = window.viewport_size().height.as_f32();
        let w = 850.0_f32.min(vw * 0.94);

        // Range selectors
        let runs = compare.runs.clone();
        let left_label = runs
            .iter()
            .find(|r| r.id == compare.left_id)
            .map(|r| {
                format!(
                    "#{} · {} · {}",
                    r.id,
                    r.finished_at.get(0..19).unwrap_or("").replace('T', " "),
                    run_status_label(lang, &r.status)
                )
            })
            .unwrap_or_else(|| format!("#{}", compare.left_id));
        let right_label = runs
            .iter()
            .find(|r| r.id == compare.right_id)
            .map(|r| {
                format!(
                    "#{} · {} · {}",
                    r.id,
                    r.finished_at.get(0..19).unwrap_or("").replace('T', " "),
                    run_status_label(lang, &r.status)
                )
            })
            .unwrap_or_else(|| format!("#{}", compare.right_id));
        let runs_left = runs.clone();
        let lang_left = lang;
        let left_select = self.select_control(
            "compare-left",
            left_label,
            move || {
                runs_left
                    .iter()
                    .map(|r| {
                        let id = r.id;
                        DropdownOption {
                            value: id.to_string(),
                            label: format!(
                                "#{} · {} · {}",
                                r.id,
                                r.finished_at.get(0..19).unwrap_or("").replace('T', " "),
                                run_status_label(lang_left, &r.status)
                            ),
                            on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                if let Some(c) = this.compare.as_mut() {
                                    c.left_id = id;
                                }
                                this.compare_reload(cx);
                            }),
                        }
                    })
                    .collect()
            },
            cx,
        );
        let runs_right = runs.clone();
        let lang_right = lang;
        let right_select = self.select_control(
            "compare-right",
            right_label,
            move || {
                runs_right
                    .iter()
                    .map(|r| {
                        let id = r.id;
                        DropdownOption {
                            value: id.to_string(),
                            label: format!(
                                "#{} · {} · {}",
                                r.id,
                                r.finished_at.get(0..19).unwrap_or("").replace('T', " "),
                                run_status_label(lang_right, &r.status)
                            ),
                            on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                if let Some(c) = this.compare.as_mut() {
                                    c.right_id = id;
                                }
                                this.compare_reload(cx);
                            }),
                        }
                    })
                    .collect()
            },
            cx,
        );

        let mut area = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .flex_1()
            .min_h(px(0.))
            .px(px(22.))
            .pb(px(18.));

        if compare.loading {
            area = area.child(div().py(px(14.)).child(ui::report_skeleton(&pal)));
        } else if compare.left_id == compare.right_id {
            area = area.child(
                div()
                    .py(px(20.))
                    .text_size(px(13.))
                    .text_color(pal.ink_muted)
                    .child(t_en(
                        lang,
                        "请选择两次不同的运行",
                        "Select two different runs",
                    )),
            );
        } else if let Some(failure) = &compare.failure {
            area = area.child(
                div()
                    .py(px(20.))
                    .text_size(px(13.))
                    .text_color(pal.crit)
                    .child(failure.clone()),
            );
        } else if let (Some((rec_a, rec_b)), Some((content_a, content_b))) =
            (&compare.records, &compare.contents)
        {
            let added = compare.diff.iter().filter(|(s, _)| *s == '+').count();
            let removed = compare.diff.iter().filter(|(s, _)| *s == '-').count();
            let mut status_row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .child(status_pill(&pal, lang, &rec_a.status))
                .child(
                    div()
                        .text_color(pal.ink_muted)
                        .child("→"),
                )
                .child(status_pill(&pal, lang, &rec_b.status));
            let before_ok = rec_a.status == "ok";
            let after_ok = rec_b.status == "ok";
            let after_bad = matches!(rec_b.status.as_str(), "failed" | "partial");
            let before_bad = matches!(rec_a.status.as_str(), "failed" | "partial");
            if before_ok && after_bad {
                status_row = status_row.child(change_tag(
                    &pal,
                    t_en(lang, "状态退化", "Regressed"),
                    pal.crit_tint,
                    pal.crit,
                ));
            } else if before_bad && after_ok {
                status_row = status_row.child(change_tag(
                    &pal,
                    t_en(lang, "已恢复", "Recovered"),
                    pal.ok_tint,
                    pal.ok,
                ));
            } else if rec_a.status != rec_b.status {
                status_row = status_row.child(change_tag(
                    &pal,
                    t_en(lang, "状态变化", "Status changed"),
                    pal.pill_bg,
                    pal.ink_secondary,
                ));
            }
            status_row = status_row.child(
                div()
                    .text_size(px(13.))
                    .text_color(pal.ink_muted)
                    .child(if lang == UiLanguage::En {
                        format!("+{added} added / -{removed} removed")
                    } else {
                        format!("新增 {added} 行 · 移除 {removed} 行")
                    }),
            );

            let ids = (compare.left_id, compare.right_id);
            let rec_a_clone = rec_a.clone();
            let rec_b_clone = rec_b.clone();
            let content_a_clone = content_a.clone();
            let content_b_clone = content_b.clone();
            let ai_btn_label = match compare.ai.as_ref().map(|a| a.stage) {
                Some(1) => t_en(lang, "确认发送", "Confirm & send"),
                _ => t_en(lang, "用 AI 分析差异", "Analyze diff with AI"),
            };
            let ai_btn_busy = compare
                .ai
                .as_ref()
                .map(|a| a.stage == 2)
                .unwrap_or(false);
            let ai_btn = ui::button(
                "ai-compare",
                ai_btn_label,
                &pal,
                ui::BtnKind::Normal,
                ai_btn_busy,
            )
            .on_click(cx.listener(move |this, _ev, _window, cx| {
                this.compare_ai_click(
                    ids.0,
                    ids.1,
                    rec_a_clone.clone(),
                    rec_b_clone.clone(),
                    content_a_clone.clone(),
                    content_b_clone.clone(),
                    cx,
                );
            }));
            area = area.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .mt(px(8.))
                    .child(status_row)
                    .child(ai_btn),
            );

            // AI answer/controls
            if let Some(ai) = &compare.ai {
                match ai.stage {
                    1 => {
                        let clis = self.agent_clis.clone().unwrap_or_default();
                        if clis.is_empty() {
                            self.ensure_agent_clis_loaded();
                            area = area.child(ui::hint_text(
                                t_en(
                                    lang,
                                    "正在探测或未发现可运行的本机 CLI，请稍后重试。",
                                    "Detecting local CLIs or none available; please try again shortly.",
                                ),
                                &pal,
                            ));
                        } else {
                            let selected_cli = if clis.iter().any(|c| c.id == ai.cli_id) {
                                ai.cli_id.clone()
                            } else {
                                clis[0].id.clone()
                            };
                            let selected_model = ai.model.clone();
                            let label_cli = clis
                                .iter()
                                .find(|c| c.id == selected_cli)
                                .map(|c| c.name.clone())
                                .unwrap_or_else(|| selected_cli.clone());
                            let current_model_label = {
                                let _cli_name = label_cli.clone();
                                match clis
                                    .iter()
                                    .find(|c| c.id == selected_cli)
                                    .and_then(|c| c.models.iter().find(|m| m.id == selected_model))
                                {
                                    Some(m) => m.label.clone(),
                                    None => if selected_model.is_empty() {
                                        t_en(lang, "CLI 默认模型", "CLI default model")
                                    } else {
                                        selected_model.clone()
                                    },
                                }
                            };
                            let model_label = format!("{label_cli} / {current_model_label}");
                            let clis_cb = clis.clone();
                            let cli_select = self.select_control(
                                "compare-cli",
                                label_cli,
                                move || {
                                    clis_cb
                                        .iter()
                                        .map(|c| {
                                            let cid = c.id.clone();
                                            DropdownOption {
                                                value: cid.clone(),
                                                label: c.name.clone(),
                                                on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                                    if let Some(cmp) = this.compare.as_mut() {
                                                        if let Some(ai) = cmp.ai.as_mut() {
                                                            ai.cli_id = cid.clone();
                                                            ai.model.clear();
                                                        }
                                                    }
                                                    cx.notify();
                                                }),
                                            }
                                        })
                                        .collect()
                                },
                                cx,
                            );
                            let clis_cb2 = clis.clone();
                            let cli_for_models = selected_cli.clone();
                            let model_options = {
                                let cli = clis.iter().find(|c| c.id == cli_for_models);
                                let mut opts = vec![DropdownOption {
                                    value: String::new(),
                                    label: t_en(lang, "CLI 默认模型", "CLI default model"),
                                    on_select: std::rc::Rc::new(|this: &mut AppState, cx| {
                                        if let Some(cmp) = this.compare.as_mut() {
                                            if let Some(ai) = cmp.ai.as_mut() {
                                                ai.model.clear();
                                            }
                                        }
                                        cx.notify();
                                    }),
                                }];
                                if let Some(cli) = cli {
                                    for m in cli.models.iter().filter(|m| !m.id.is_empty() && m.id != "default") {
                                        let mid = m.id.clone();
                                        opts.push(DropdownOption {
                                            value: mid.clone(),
                                            label: if m.label.is_empty() { mid.clone() } else { m.label.clone() },
                                            on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                                if let Some(cmp) = this.compare.as_mut() {
                                                    if let Some(ai) = cmp.ai.as_mut() {
                                                        ai.model = mid.clone();
                                                    }
                                                }
                                                cx.notify();
                                            }),
                                        });
                                    }
                                }
                                opts
                            };
                            let _ = clis_cb2;
                            let model_select = self.select_control("compare-model", model_label, move || model_options.clone(), cx);
                            area = area.child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .child(div().flex_1().child(cli_select))
                                    .child(div().flex_1().child(model_select)),
                            );
                            area = area.child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(pal.ink_secondary)
                                    .child(if lang == UiLanguage::En {
                                        format!(
                                            "Will send the first 6,000 chars and metrics of #{} and #{}; may incur model charges.",
                                            compare.left_id, compare.right_id
                                        )
                                    } else {
                                        format!(
                                            "将发送 #{} 和 #{} 的结果各前 6000 字及指标，可能产生费用。",
                                            compare.left_id, compare.right_id
                                        )
                                    }),
                            );
                        }
                    }
                    2 => {
                        area = area.child(
                            div()
                                .text_size(px(14.))
                                .text_color(pal.ink)
                                .child(t_en(lang, "正在分析两次记录…", "Analyzing both runs…")),
                        );
                    }
                    3 => {
                        if let Some(answer) = &ai.answer {
                            area = area.child(markdown_view(
                                self,
                                answer,
                                &format!("compare-ai-{}-{}", compare.left_id, compare.right_id),
                                cx,
                            ));
                        }
                    }
                    4 => {
                        if let Some(err) = &ai.error {
                            area = area.child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(pal.crit)
                                    .child(err.clone()),
                            );
                        }
                    }
                    _ => {}
                }
            }

            // Metrics table
            let mut keys: Vec<String> = content_a
                .metrics
                .keys()
                .chain(content_b.metrics.keys())
                .cloned()
                .collect();
            keys.sort();
            keys.dedup();
            if !keys.is_empty() {
                let mut table = div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .border_1()
                    .border_color(pal.hairline)
                    .rounded(px(8.))
                    .overflow_hidden();
                table = table.child(
                    div()
                        .flex()
                        .bg(pal.well_bg)
                        .border_b_1()
                        .border_color(pal.hairline)
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.ink)
                        .child(table_cell(t_en(lang, "指标", "Metric"), 2, &pal, true))
                        .child(table_cell(t_en(lang, "基准", "Baseline"), 1, &pal, true))
                        .child(table_cell(t_en(lang, "对比", "Compared"), 1, &pal, true))
                        .child(table_cell(t_en(lang, "差值", "Delta"), 1, &pal, true)),
                );
                for k in &keys {
                    let x = content_a.metrics.get(k).copied();
                    let y = content_b.metrics.get(k).copied();
                    let (label, unit, title) = format_metric_display(lang, k);
                    let delta_text = match (x, y) {
                        (Some(x), Some(y)) => {
                            let d = y - x;
                            let d = (d * 1e6).round() / 1e6;
                            format!(
                                "{}{}{}",
                                if d > 0.0 { "+" } else { "" },
                                d,
                                if unit.is_empty() {
                                    String::new()
                                } else {
                                    format!(" {unit}")
                                }
                            )
                        }
                        _ => "—".to_string(),
                    };
                    let fmt = |v: Option<f64>| match v {
                        Some(v) => {
                            if unit.is_empty() {
                                format!("{v}")
                            } else {
                                format!("{v} {unit}")
                            }
                        }
                        None => "—".to_string(),
                    };
                    table = table.child(
                        div()
                            .flex()
                            .border_b_1()
                            .border_color(pal.hairline)
                            .text_size(px(13.))
                            .text_color(pal.ink)
                            .child(table_cell(label, 2, &pal, false))
                            .child(table_cell(fmt(x), 1, &pal, true))
                            .child(table_cell(fmt(y), 1, &pal, true))
                            .child(table_cell(delta_text, 1, &pal, false))
                            .when(!title.is_empty(), |this| this),
                    );
                }
                area = area.child(table);

                // Trends
                let compare_trends_open = compare.trends_open;
                let right_id = compare.right_id;
                let samples: Vec<(String, i64, String)> = {
                    let mut filtered: Vec<&RunEntry> = runs
                        .iter()
                        .filter(|r| r.id <= right_id)
                        .collect();
                    filtered.truncate(10);
                    filtered.reverse();
                    filtered
                        .iter()
                        .map(|r| (r.bot_id.clone(), r.id, r.finished_at.clone()))
                        .collect()
                };
                let open_cb_samples = samples.clone();
                area = area.child(
                    div()
                        .id("compare-trends-toggle")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(pal.ink_secondary)
                        .child(icons::icon(
                            if compare_trends_open { "chevronDown" } else { "chevronRight" },
                            13.,
                            pal.ink_secondary,
                        ))
                        .child(t_en(
                            lang,
                            "指标趋势 · 截至对比记录的最近 10 次",
                            "Metric trends · last 10 runs up to compared run",
                        ))
                        .on_click(cx.listener(move |this, _ev, _window, cx| {
                            let mut load_needed = false;
                            if let Some(c) = this.compare.as_mut() {
                                c.trends_open = !c.trends_open;
                                if c.trends_open && c.trends.is_none() && !c.trends_loading {
                                    c.trends_loading = true;
                                    load_needed = true;
                                }
                            }
                            if load_needed {
                                let request_id = this.next_request_id;
                                this.next_request_id += 1;
                                this.compare_trend_samples = open_cb_samples.clone();
                                if let Some(c) = this.compare.as_mut() {
                                    c.trend_request = request_id;
                                }
                                this.bridge.read_runs(
                                    open_cb_samples
                                        .iter()
                                        .map(|(b, id, _)| (b.clone(), *id))
                                        .collect(),
                                    request_id,
                                );
                            }
                            cx.notify();
                        })),
                );
                if compare_trends_open {
                    if compare.trends_loading {
                        area = area.child(div().py(px(8.)).child(ui::report_skeleton(&pal)));
                    } else if let Some(trends) = &compare.trends {
                        let mut trend_box = div()
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .p(px(12.))
                            .rounded(px(8.))
                            .bg(pal.well_bg)
                            .text_size(px(12.))
                            .text_color(pal.ink_secondary);
                        for (idx, (k, values, times)) in trends.iter().enumerate() {
                            let (label, unit, _) = format_metric_display(lang, k);
                            let present: Vec<f64> = values.iter().filter_map(|v| *v).collect();
                            let min = present.iter().cloned().fold(f64::INFINITY, f64::min);
                            let max = present.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                            let latest_text = present
                                .last()
                                .map(|v| {
                                    if unit.is_empty() {
                                        format!("{v}")
                                    } else {
                                        format!("{v} {unit}")
                                    }
                                })
                                .unwrap_or_else(|| "—".to_string());
                            let points: Vec<TrendPoint> = values
                                .iter()
                                .enumerate()
                                .filter_map(|(i, v)| {
                                    let val = (*v)?;
                                    let raw_time = times.get(i).map(String::as_str).unwrap_or("");
                                    let short_time = raw_time
                                        .get(5..16)
                                        .unwrap_or(raw_time)
                                        .replace('T', " ");
                                    let lbl = if short_time.is_empty() {
                                        format!("#{}", i + 1)
                                    } else {
                                        short_time
                                    };
                                    Some(TrendPoint { label: lbl, value: val })
                                })
                                .collect();
                            let mut card = div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(pal.ink)
                                                .child(label),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(pal.ink_muted)
                                                .child(if present.is_empty() {
                                                    "—".to_string()
                                                } else {
                                                    format!(
                                                        "{} {} · min {min} / max {max}",
                                                        t_en(lang, "最新", "Latest"),
                                                        latest_text
                                                    )
                                                }),
                                        ),
                                );
                            if points.len() >= 2 {
                                let fill_color = Rgba {
                                    a: 0.18,
                                    ..pal.sky
                                };
                                card = card.child(
                                    div().w_full().h(px(116.)).child(
                                        AreaChart::new(points)
                                            .id(SharedString::from(format!("trend-area-{idx}-{k}")))
                                            .x(|p| p.label.clone())
                                            .y(|p| p.value)
                                            .stroke(pal.sky)
                                            .fill(fill_color)
                                            .natural()
                                            .grid(true)
                                            .grid_dashed(true)
                                            .interactive(true),
                                    ),
                                );
                            } else {
                                let seq = values
                                    .iter()
                                    .map(|v| match v {
                                        Some(v) => {
                                            if unit.is_empty() {
                                                format!("{v}")
                                            } else {
                                                format!("{v}{unit}")
                                            }
                                        }
                                        None => "—".to_string(),
                                    })
                                    .collect::<Vec<_>>()
                                    .join(" → ");
                                card = card.child(div().child(seq));
                            }
                            trend_box = trend_box.child(card);
                        }
                        area = area.child(trend_box);
                    }
                }
            }

            // Diff header + mode switch (Unified / Split)
            let diff_mode = compare.diff_mode;
            let diff_mode_toggle = if compare.diff_state.is_some() {
                let mut bar = div()
                    .flex()
                    .items_center()
                    .p(px(2.))
                    .rounded(px(7.))
                    .bg(pal.pill_bg)
                    .gap(px(2.));
                for (mode, label_zh, label_en) in [
                    (DiffMode::Unified, "单栏", "Unified"),
                    (DiffMode::Split, "并排", "Split"),
                ] {
                    let active = diff_mode == mode;
                    let id = if mode == DiffMode::Unified {
                        "compare-mode-unified"
                    } else {
                        "compare-mode-split"
                    };
                    bar = bar.child(
                        div()
                            .id(id)
                            .h(px(22.))
                            .px(px(8.))
                            .rounded(px(5.))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .bg(if active { pal.canvas_bg } else { crate::theme::clear() })
                            .text_size(px(11.5))
                            .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                            .text_color(if active { pal.ink } else { pal.ink_muted })
                            .child(t_en(lang, label_zh, label_en))
                            .on_click(cx.listener(move |this, _ev, _window, cx| {
                                if let Some(c) = this.compare.as_mut() {
                                    c.diff_mode = mode;
                                    if let Some(ds) = &c.diff_state {
                                        ds.update(cx, |s, cx| s.set_mode(mode, cx));
                                    }
                                }
                                cx.notify();
                            })),
                    );
                }
                Some(bar)
            } else {
                None
            };

            area = area.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .text_size(px(12.))
                            .text_color(pal.ink_muted)
                            .child(format!(
                                "+ {}",
                                t_en(lang, "本次新增文本（非健康度）", "Added text (not health)")
                            ))
                            .child(format!(
                                "- {}",
                                t_en(lang, "基准移除文本", "Removed from baseline")
                            )),
                    )
                    .when_some(diff_mode_toggle, |this, el| this.child(el)),
            );

            if let Some(diff_state) = &compare.diff_state {
                area = area.child(
                    div()
                        .w_full()
                        .h(px(380.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(pal.hairline)
                        .overflow_hidden()
                        .child(
                            Diff::new(diff_state)
                                .line_number(true)
                                .change_background(true)
                                .soft_wrap(true)
                                .header_visible(false),
                        ),
                );
            } else {
                let shown = compare.diff_shown.min(compare.diff.len());
                let mut diff_box = div()
                    .w_full()
                    .max_h(px(360.))
                    .p(px(10.))
                    .font_family(theme::mono_font())
                    .text_size(px(12.))
                    .flex()
                    .flex_col();
                for (sign, line) in compare.diff.iter().take(shown) {
                    let (fg, bg) = match sign {
                        '+' => (pal.ink, pal.sky_tint),
                        '-' => (pal.ink_secondary, pal.pill_bg),
                        _ => (pal.ink_secondary, crate::theme::clear()),
                    };
                    diff_box = diff_box.child(
                        div()
                            .px(px(6.))
                            .bg(bg)
                            .text_color(fg)
                            .child(format!("{sign} {line}")),
                    );
                }
                area = area.child(
                    div()
                        .w_full()
                        .rounded(px(8.))
                        .bg(pal.well_bg)
                        .overflow_hidden()
                        .child(diff_box.overflow_y_scrollbar().id("compare-diff")),
                );
                if shown < compare.diff.len() {
                    let more = format!(
                        "{}（{} / {}）",
                        t_en(lang, "继续显示", "Show more"),
                        shown,
                        compare.diff.len()
                    );
                    area = area.child(
                        ui::button("compare-more-lines", more, &pal, ui::BtnKind::Normal, false)
                            .on_click(cx.listener(|this, _ev, _window, cx| {
                                if let Some(c) = this.compare.as_mut() {
                                    c.diff_shown += 600;
                                }
                                cx.notify();
                            })),
                    );
                }
            }
        }

        let panel = div()
            .id("compare-panel")
            .w(px(w))
            .max_h(px(vh * 0.88))
            .rounded(px(20.))
            .border_1()
            .border_color(pal.sheet_border)
            .bg(pal.sheet_bg)
            .shadow_lg()
            .flex()
            .flex_col()
            .overflow_hidden()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _window, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(22.))
                    .pt(px(16.))
                    .pb(px(12.))
                    .border_b_1()
                    .border_color(pal.hairline)
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.ink)
                            .child(format!(
                                "{} · {}",
                                t_en(lang, "对比", "Compare"),
                                bot_name
                            )),
                    )
                    .child(
                        ui::button(
                            "compare-close",
                            t_en(lang, "关闭", "Close"),
                            &pal,
                            ui::BtnKind::Ghost,
                            false,
                        )
                        .on_click(cx.listener(|this, _ev, _window, cx| {
                            this.close_compare(cx);
                        })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .px(px(22.))
                    .pt(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(pal.ink_secondary)
                                    .child(t_en(lang, "基准记录", "Baseline run")),
                            )
                            .child(left_select),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(pal.ink_secondary)
                                    .child(t_en(lang, "对比记录", "Compared run")),
                            )
                            .child(right_select),
                    ),
            )
            .child(area.overflow_y_scrollbar().id("compare-body"));

        Some(
            div()
                .absolute()
                .inset_0()
                .bg(pal.backdrop_bg)
                .flex()
                .items_center()
                .justify_center()
                .child(ui::animate_modal_card("modal-anim-compare", panel.into_any_element()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _window, cx| {
                        this.close_compare(cx);
                    }),
                )
                .into_any_element(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn compare_ai_click(
        &mut self,
        left_id: i64,
        right_id: i64,
        rec_a: BotRunRecord,
        rec_b: BotRunRecord,
        content_a: crate::comparison::RunContent,
        content_b: crate::comparison::RunContent,
        cx: &mut Context<Self>,
    ) {
        let Some(compare) = self.compare.clone() else {
            return;
        };
        let lang = self.language;
        match compare.ai.as_ref().map(|a| a.stage) {
            None | Some(3) | Some(4) => {
                self.ensure_agent_clis_loaded();
                let clis = self.agent_clis.clone().unwrap_or_default();
                let runtime = self
                    .bots
                    .iter()
                    .find(|b| b.id == compare.bot_id)
                    .and_then(|b| b.config.agent_runtime.clone());
                let cli_id = clis
                    .iter()
                    .find(|c| Some(c.id.clone()) == runtime.as_ref().map(|r| r.cli_id.clone()))
                    .or_else(|| clis.first())
                    .map(|c| c.id.clone())
                    .unwrap_or_default();
                let model = runtime
                    .as_ref()
                    .filter(|r| r.cli_id == cli_id)
                    .map(|r| r.model.clone())
                    .unwrap_or_default();
                if let Some(c) = self.compare.as_mut() {
                    c.ai = Some(CompareAiState {
                        stage: 1,
                        cli_id,
                        model,
                        answer: None,
                        error: None,
                        request_id: 0,
                    });
                }
            }
            Some(1) => {
                let mut ai = compare.ai.clone().unwrap();
                if ai.cli_id.is_empty() {
                    if let Some(first_cli) = self.agent_clis.as_ref().and_then(|v| v.first()) {
                        ai.cli_id = first_cli.id.clone();
                        if let Some(c) = self.compare.as_mut() {
                            if let Some(state_ai) = c.ai.as_mut() {
                                state_ai.cli_id = ai.cli_id.clone();
                            }
                        }
                    } else {
                        return;
                    }
                }
                let excerpts: Vec<serde_json::Value> = [(&rec_a, &content_a), (&rec_b, &content_b)]
                    .into_iter()
                    .map(|(r, c)| {
                        let metrics: Vec<(String, f64)> = c
                            .metrics
                            .iter()
                            .take(50)
                            .map(|(k, v)| (k.clone(), *v))
                            .collect();
                        let text: String = c.text.chars().take(6000).collect();
                        serde_json::json!({
                            "id": r.id,
                            "time": r.finished_at,
                            "status": r.status,
                            "metrics": metrics,
                            "text": text,
                        })
                    })
                    .collect();
                let prompt_prefix = if lang == UiLanguage::En {
                    "Compare these two run excerpts in English, summarizing changes, evidence, and uncertainty.\n"
                } else {
                    "请用中文比较以下两条运行记录的节选，说明变化、证据与不确定性。\n"
                };
                let prompt = format!(
                    "{prompt_prefix}{}",
                    serde_json::to_string(&excerpts).unwrap_or_default()
                );
                let request_id = self.next_request_id;
                self.next_request_id += 1;
                if let Some(c) = self.compare.as_mut() {
                    if let Some(ai) = c.ai.as_mut() {
                        ai.stage = 2;
                        ai.request_id = request_id;
                        ai.error = None;
                        ai.answer = None;
                    }
                }
                let _ = (left_id, right_id);
                self.bridge
                    .consult_model(request_id, ai.cli_id, ai.model, Some(prompt));
            }
            _ => {}
        }
        cx.notify();
    }
}

fn table_cell(text: impl Into<SharedString>, flex: u32, pal: &Palette, align_right: bool) -> AnyElement {
    let _ = pal;
    div()
        .flex_grow(flex as f32)
        .flex_basis(px(0.))
        .min_w(px(0.))
        .px(px(8.))
        .py(px(7.))
        .text_size(px(13.))
        .when(align_right, |this| this.text_right())
        .child(text.into())
        .into_any_element()
}

fn status_pill(pal: &Palette, lang: UiLanguage, status: &str) -> AnyElement {
    let (bg, fg) = match status {
        "ok" => (pal.ok_tint, pal.ok),
        "failed" | "partial" => (pal.crit_tint, pal.crit),
        _ => (pal.pill_bg, pal.ink_secondary),
    };
    div()
        .px(px(8.))
        .py(px(2.))
        .rounded(px(10.))
        .bg(bg)
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .child(run_status_label(lang, status))
        .into_any_element()
}

fn change_tag(pal: &Palette, text: String, bg: gpui::Rgba, fg: gpui::Rgba) -> AnyElement {
    let _ = pal;
    div()
        .px(px(8.))
        .py(px(2.))
        .rounded(px(10.))
        .bg(bg)
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .child(text)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_unified_patch_formats_valid_hunk_parseable_by_diff_file() {
        let diff = vec![
            (' ', "line 1".to_string()),
            ('-', "old value".to_string()),
            ('+', "new value".to_string()),
            (' ', "line 3".to_string()),
        ];
        let patch = build_unified_patch("run-1.md", "run-2.md", &diff);
        let files = DiffFile::parse(&patch).expect("patch should parse cleanly");
        assert_eq!(files.len(), 1);
        assert!(build_unified_patch("run-1.md", "run-2.md", &[]).is_empty());
    }
}
