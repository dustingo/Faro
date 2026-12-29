use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    div, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Rgba, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::chart::AreaChart;
use gpui_component::diff::{Diff, DiffFile, DiffMode, DiffState};
use gpui_component::scroll::ScrollableElement;
use serde_json::json;

use crate::comparison::{content_of, line_diff, RunContent};
use crate::i18n::{t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::state::{AppState, CompareAiState, CompareState, DropdownOption};
use crate::theme::{self, Palette};
use crate::ui;
use crate::views::markdown_view::markdown_view;

#[derive(Clone)]
struct TrendPoint { label: String, value: f64 }

pub fn build_unified_patch(left_name: &str, right_name: &str, diff: &[(char, String)]) -> String {
    if diff.is_empty() { return String::new(); }
    let old_n = diff.iter().filter(|(s, _)| matches!(s, ' ' | '-')).count();
    let new_n = diff.iter().filter(|(s, _)| matches!(s, ' ' | '+')).count();
    let mut out = format!("--- a/{left_name}\n+++ b/{right_name}\n@@ -{},{old_n} +{},{} @@\n", usize::from(old_n > 0), usize::from(new_n > 0), new_n);
    for (sign, line) in diff {
        out.push(if matches!(sign, '+' | '-' | ' ') { *sign } else { ' ' });
        out.push_str(line.trim_end_matches('\r'));
        out.push('\n');
    }
    out
}

fn format_metric_display(lang: UiLanguage, raw_key: &str) -> (String, &'static str) {
    let sep = " · ";
    let (subject, base) = raw_key.rfind(sep).map_or(("", raw_key), |i| (&raw_key[..i], &raw_key[i + sep.len()..]));
    let meta = match base {
        "exit_code" => Some(("退出码", "Exit code", "")), "duration_ms" => Some(("执行耗时", "Duration", "ms")),
        "latency_ms" => Some(("响应延迟", "Latency", "ms")), "status_code" => Some(("HTTP 状态码", "HTTP status", "")),
        "failed" => Some(("失败数", "Failures", "")), "disk_pct" => Some(("磁盘使用率", "Disk usage", "%")),
        "cpu_pct" => Some(("CPU 使用率", "CPU usage", "%")), "mem_pct" => Some(("内存使用率", "Memory usage", "%")),
        _ => None,
    };
    let name = meta.map_or(base, |(z, e, _)| if lang == UiLanguage::En { e } else { z });
    let unit = meta.map_or("", |(_, _, u)| u);
    let wu = if unit.is_empty() { name.to_string() } else { format!("{name} ({unit})") };
    (if subject.is_empty() { wu } else { format!("{subject} · {wu}") }, unit)
}

fn run_label(lang: UiLanguage, r: &RunEntry) -> String {
    format!("#{} · {} · {}", r.id, r.finished_at.get(0..19).unwrap_or("").replace('T', " "), run_status_label(lang, &r.status))
}
fn table_cell(text: impl Into<SharedString>, flex: u32, align_right: bool) -> AnyElement {
    div().flex_grow(flex as f32).flex_basis(px(0.)).min_w(px(0.)).px(px(8.)).py(px(7.))
        .text_size(px(13.)).when(align_right, |el| el.text_right()).child(text.into()).into_any_element()
}
fn status_pill(pal: &Palette, lang: UiLanguage, status: &str) -> AnyElement {
    let (bg, fg) = match status { "ok" => (pal.ok_tint, pal.ok), "failed" | "partial" => (pal.crit_tint, pal.crit), _ => (pal.pill_bg, pal.ink_secondary) };
    ui::badge_pill(run_status_label(lang, status), bg, fg).text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).into_any_element()
}

impl AppState {
    pub fn open_compare(&mut self, run_id: i64, baseline: Option<i64>, cx: &mut Context<Self>) {
        let Some(cur) = self.entries.iter().find(|e| e.id == run_id).cloned() else { return };
        let runs: Vec<_> = self.entries.iter().filter(|r| r.bot_id == cur.bot_id).cloned().collect();
        let idx = runs.iter().position(|r| r.id == run_id).unwrap_or(0);
        let base = baseline.and_then(|bid| runs.iter().find(|r| r.id == bid).cloned());
        let next = runs.get(idx + 1).cloned();
        let left = base.clone().or_else(|| next.clone()).unwrap_or_else(|| cur.clone());
        let right = if base.is_some() || next.is_some() { cur.clone() } else { idx.checked_sub(1).and_then(|p| runs.get(p).cloned()).unwrap_or_else(|| cur.clone()) };
        let mut state = CompareState::new(cur.bot_id.clone(), runs, left.id, right.id);
        let req = self.next_request_id; self.next_request_id += 1; state.load_request = req;
        if left.id == right.id { state.loading = false; } else { self.bridge.read_runs(vec![(cur.bot_id.clone(), left.id), (cur.bot_id, right.id)], req); }
        self.compare = Some(state); cx.notify();
    }

    pub fn compare_reload(&mut self, cx: &mut Context<Self>) {
        let Some(c) = self.compare.as_mut() else { return };
        c.failure = None; c.records = None; c.contents = None; c.diff.clear();
        c.trends = None; c.trends_open = false; c.trends_loading = false; c.trend_request = 0; c.ai = None;
        if c.left_id == c.right_id { c.loading = false; cx.notify(); return; }
        let (bid, l, r) = (c.bot_id.clone(), c.left_id, c.right_id);
        c.loading = true;
        let req = self.next_request_id; self.next_request_id += 1; c.load_request = req;
        self.bridge.read_runs(vec![(bid.clone(), l), (bid, r)], req); cx.notify();
    }

    pub fn close_compare(&mut self, cx: &mut Context<Self>) { self.compare = None; self.pending_focus_root = true; cx.notify(); }

    pub fn handle_runs_read(&mut self, req_id: u64, result: Result<Vec<BotRunRecord>, String>, cx: &mut Context<Self>) {
        if self.pending_snapshot.as_ref().is_some_and(|(r, ..)| *r == req_id) {
            let (_, bot_id, _, origin) = self.pending_snapshot.take().unwrap();
            match result {
                Ok(mut runs) => if let Some(run) = runs.pop() {
                    self.bridge.mark_run(bot_id.clone(), run.id, Some(true), None);
                    self.bridge.refresh_entries();
                    if self.center == origin {
                        self.remember_non_settings_center(); self.center = CenterMode::Bot { bot_id };
                        self.selected_snapshot = Some(run); self.expanded_finding_id = None;
                        self.inspector_collapsed = true; self.history_modal_open = false;
                    }
                },
                Err(err) => self.toast(err),
            }
            return;
        }
        if self.pending_run_menu.as_ref().is_some_and(|(r, ..)| *r == req_id) {
            let (_, bot_id, _, x, y) = self.pending_run_menu.take().unwrap();
            match result { Ok(mut runs) => if let Some(r) = runs.pop() { self.open_run_context_menu(&r, &bot_id, x, y, cx); }, Err(e) => self.toast(e) }
            return;
        }
        if self.compare.as_ref().is_some_and(|c| c.load_request == req_id) {
            match result {
                Ok(runs) if runs.len() >= 2 => {
                    let (a, b) = (content_of(&runs[0]), content_of(&runs[1]));
                    let diff = line_diff(&a.text, &b.text);
                    let patch = build_unified_patch(&format!("run-{}.md", runs[0].id), &format!("run-{}.md", runs[1].id), &diff);
                    let files = if patch.is_empty() { Vec::new() } else { DiffFile::parse(&patch).unwrap_or_default() };
                    let mode = self.compare.as_ref().map_or(DiffMode::Unified, |c| c.diff_mode);
                    let diff_state = (!files.is_empty()).then(|| cx.new(|cx| DiffState::new(files, cx).with_mode(mode)));
                    if let Some(c) = self.compare.as_mut() {
                        c.loading = false; c.failure = None; c.records = Some((runs[0].clone(), runs[1].clone()));
                        c.contents = Some((a, b)); c.diff = diff; c.diff_shown = 600; c.diff_state = diff_state; c.trends = None;
                    }
                }
                Ok(_) => if let Some(c) = self.compare.as_mut() { c.loading = false; c.failure = Some(t_en(self.language, "请选择两次不同的运行", "Select two different runs")); },
                Err(e) => if let Some(c) = self.compare.as_mut() { c.loading = false; c.failure = Some(e); },
            }
            return;
        }
        if self.compare.as_ref().is_some_and(|c| c.trend_request == req_id) {
            let samples = self.compare_trend_samples.clone();
            if let Some(c) = self.compare.as_mut() {
                c.trends_loading = false;
                c.trends = Some(match result {
                    Ok(runs) => {
                        let contents: Vec<_> = runs.iter().map(content_of).collect();
                        let mut keys = Vec::new();
                        for ct in &contents { for k in ct.metrics.keys() { if !keys.contains(k) { keys.push(k.clone()); } } }
                        let times: Vec<_> = samples.iter().map(|(_, _, t)| t.clone()).collect();
                        keys.into_iter().map(|k| { let vals = contents.iter().map(|ct| ct.metrics.get(&k).copied()).collect(); (k, vals, times.clone()) }).collect()
                    }
                    Err(e) => vec![(e, Vec::new(), Vec::new())],
                });
            }
        }
    }

    pub fn handle_consult_result(&mut self, req_id: u64, result: Result<String, String>) {
        if self.connection_test_pending.as_ref().is_some_and(|(_, r)| *r == req_id) {
            let (key, _) = self.connection_test_pending.take().unwrap();
            self.connection_test_result = Some(match result {
                Ok(t) => { let s: String = t.trim().chars().take(120).collect(); (key, true, if s.is_empty() { "模型已响应".into() } else { format!("已响应 · {s}") }) }
                Err(e) => (key, false, format!("调用失败 · {}", e.chars().take(400).collect::<String>())),
            });
            return;
        }
        if let Some(ai) = self.compare.as_mut().and_then(|c| c.ai.as_mut()).filter(|a| a.request_id == req_id && a.stage == 2) {
            match result { Ok(t) => { ai.stage = 3; ai.answer = Some(t); ai.error = None; } Err(e) => { ai.stage = 4; ai.error = Some(e); } }
        }
    }

    fn run_selector(&mut self, id: &'static str, runs: &[RunEntry], cur_id: i64, is_left: bool, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let lang = self.language;
        let lbl = runs.iter().find(|r| r.id == cur_id).map(|r| run_label(lang, r)).unwrap_or_else(|| format!("#{cur_id}"));
        let rs = runs.to_vec();
        self.select_control(id, lbl, move || rs.iter().map(|r| {
            let rid = r.id;
            DropdownOption {
                value: rid.to_string(), label: run_label(lang, r),
                on_select: Rc::new(move |this, cx| {
                    if let Some(c) = this.compare.as_mut() { if is_left { c.left_id = rid; } else { c.right_id = rid; } }
                    this.compare_reload(cx);
                }),
            }
        }).collect(), cx)
    }

    pub fn render_compare_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let compare = self.compare.clone()?;
        let (pal, lang, vp) = (*theme::palette(self.theme), self.language, window.viewport_size());
        let bot_name = self.bots.iter().find(|b| b.id == compare.bot_id).map(|b| b.name.clone()).unwrap_or_default();
        let left_sel = self.run_selector("compare-left", &compare.runs, compare.left_id, true, cx);
        let right_sel = self.run_selector("compare-right", &compare.runs, compare.right_id, false, cx);

        let mut area = ui::vstack(10.).flex_1().min_h(px(0.)).px(px(22.)).pb(px(18.));
        if compare.loading {
            area = area.child(div().py(px(14.)).child(ui::report_skeleton(&pal)));
        } else if compare.left_id == compare.right_id {
            area = area.child(div().py(px(20.)).text_size(px(13.)).text_color(pal.ink_muted).child(t_en(lang, "请选择两次不同的运行", "Select two different runs")));
        } else if let Some(err) = &compare.failure {
            area = area.child(div().py(px(20.)).text_size(px(13.)).text_color(pal.crit).child(err.clone()));
        } else if let (Some((rec_a, rec_b)), Some((ca, cb))) = (&compare.records, &compare.contents) {
            let added = compare.diff.iter().filter(|(s, _)| *s == '+').count();
            let removed = compare.diff.iter().filter(|(s, _)| *s == '-').count();
            let (a_ok, b_ok) = (rec_a.status == "ok", rec_b.status == "ok");
            let (a_bad, b_bad) = (matches!(rec_a.status.as_str(), "failed" | "partial"), matches!(rec_b.status.as_str(), "failed" | "partial"));
            let tag = if a_ok && b_bad { Some((t_en(lang, "状态退化", "Regressed"), pal.crit_tint, pal.crit)) }
                else if a_bad && b_ok { Some((t_en(lang, "已恢复", "Recovered"), pal.ok_tint, pal.ok)) }
                else if rec_a.status != rec_b.status { Some((t_en(lang, "状态变化", "Status changed"), pal.pill_bg, pal.ink_secondary)) }
                else { None };
            let status_row = div().flex().flex_wrap().items_center().gap(px(6.))
                .child(status_pill(&pal, lang, &rec_a.status)).child(div().text_color(pal.ink_muted).child("→")).child(status_pill(&pal, lang, &rec_b.status))
                .when_some(tag, |el, (t, bg, fg)| el.child(ui::badge_pill(t, bg, fg).px(px(8.)).text_size(px(12.)).font_weight(FontWeight::SEMIBOLD)))
                .child(div().text_size(px(13.)).text_color(pal.ink_muted).child(if lang == UiLanguage::En { format!("+{added} added / -{removed} removed") } else { format!("新增 {added} 行 · 移除 {removed} 行") }));

            let (ra, rb, ca_c, cb_c) = (rec_a.clone(), rec_b.clone(), ca.clone(), cb.clone());
            let ai_lbl = if compare.ai.as_ref().is_some_and(|a| a.stage == 1) { t_en(lang, "确认发送", "Confirm & send") } else { t_en(lang, "用 AI 分析差异", "Analyze diff with AI") };
            let ai_btn = ui::button("ai-compare", ai_lbl, &pal, ui::BtnKind::Normal, compare.ai.as_ref().is_some_and(|a| a.stage == 2))
                .on_click(cx.listener(move |this, _, _, cx| this.compare_ai_click(ra.clone(), rb.clone(), ca_c.clone(), cb_c.clone(), cx)));
            area = area.child(div().flex().flex_wrap().items_center().justify_between().gap(px(8.)).mt(px(8.)).child(status_row).child(ai_btn));

            if let Some(ai) = &compare.ai { area = self.render_compare_ai_area(area, &compare, ai, &pal, cx); }

            let mut keys: Vec<String> = ca.metrics.keys().chain(cb.metrics.keys()).cloned().collect();
            keys.sort(); keys.dedup();
            if !keys.is_empty() {
                let mut table = ui::vstack(0.).w_full().border_1().border_color(pal.hairline).rounded(px(8.)).overflow_hidden()
                    .child(div().flex().bg(pal.well_bg).border_b_1().border_color(pal.hairline).text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink)
                        .child(table_cell(t_en(lang, "指标", "Metric"), 2, true)).child(table_cell(t_en(lang, "基准", "Baseline"), 1, true))
                        .child(table_cell(t_en(lang, "对比", "Compared"), 1, true)).child(table_cell(t_en(lang, "差值", "Delta"), 1, true)));
                for (idx, k) in keys.iter().enumerate() {
                    let (x, y) = (ca.metrics.get(k).copied(), cb.metrics.get(k).copied());
                    let (lbl, unit) = format_metric_display(lang, k);
                    let fmt = |v: Option<f64>| v.map_or("—".into(), |v| if unit.is_empty() { format!("{v}") } else { format!("{v} {unit}") });
                    let delta = match (x, y) { (Some(x), Some(y)) => { let d = ((y - x) * 1e6).round() / 1e6; format!("{}{d}{}", if d > 0.0 { "+" } else { "" }, if unit.is_empty() { String::new() } else { format!(" {unit}") }) } _ => "—".into() };
                    let quote = if lang == UiLanguage::En {
                        format!("Regarding metric diff \"{lbl}\" (baseline {} -> current {}, delta {delta}): ", fmt(x), fmt(y))
                    } else {
                        format!("针对对比指标「{lbl}」（基准 {} → 当前 {}，变化 {delta}）：", fmt(x), fmt(y))
                    };
                    let (right_id, bot_id, hover_bg) = (compare.right_id, compare.bot_id.clone(), pal.hover_bg);
                    let row = div().id(SharedString::from(format!("compare-metric-row-{idx}")))
                        .flex().border_b_1().border_color(pal.hairline).cursor_pointer().hover(move |s| s.bg(hover_bg))
                        .text_size(px(13.)).text_color(pal.ink)
                        .child(table_cell(lbl, 2, false)).child(table_cell(fmt(x), 1, true)).child(table_cell(fmt(y), 1, true)).child(table_cell(delta, 1, false))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.compare = None;
                            if this.active_bot().and_then(|b| this.current_run_for(&b)).is_some_and(|r| r.id == right_id) {
                                this.quote_into_follow_up(quote.clone(), window, cx);
                            } else {
                                this.open_saved(&bot_id, right_id, cx);
                                this.follow_up_questions.insert(right_id, quote.clone());
                                this.toast(t_en(this.language, "已引用此差异，切回运行后可发送追问", "Quoted diff; send follow-up once loaded"));
                            }
                            cx.notify();
                        }));
                    table = table.child(ui::with_tooltip(row, t_en(lang, "点击引用此差异到追问框", "Click to quote this diff into follow-up")));
                }
                area = area.child(table);
                area = self.render_compare_trends(area, &compare, &pal, cx);
            }

            let mode_toggle = compare.diff_state.is_some().then(|| {
                let mut bar = ui::hstack(2.).p(px(2.)).rounded(px(7.)).bg(pal.pill_bg);
                for (m, z, e, id) in [(DiffMode::Unified, "单栏", "Unified", "compare-mode-unified"), (DiffMode::Split, "并排", "Split", "compare-mode-split")] {
                    let active = compare.diff_mode == m;
                    bar = bar.child(div().id(id).h(px(22.)).px(px(8.)).rounded(px(5.)).flex().items_center().cursor_pointer()
                        .bg(if active { pal.canvas_bg } else { theme::clear() }).text_size(px(11.5))
                        .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                        .text_color(if active { pal.ink } else { pal.ink_muted }).child(t_en(lang, z, e))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(c) = this.compare.as_mut() { c.diff_mode = m; if let Some(ds) = &c.diff_state { ds.update(cx, |s, cx| s.set_mode(m, cx)); } }
                            cx.notify();
                        })));
                }
                bar
            });
            area = area.child(ui::row_between(10.)
                .child(ui::hstack(10.).text_size(px(12.)).text_color(pal.ink_muted)
                    .child(format!("+ {}", t_en(lang, "本次新增文本（非健康度）", "Added text (not health)")))
                    .child(format!("- {}", t_en(lang, "基准移除文本", "Removed from baseline"))))
                .when_some(mode_toggle, |el, t| el.child(t)));

            if let Some(ds) = &compare.diff_state {
                area = area.child(div().w_full().h(px(380.)).rounded(px(8.)).border_1().border_color(pal.hairline).overflow_hidden()
                    .child(Diff::new(ds).line_number(true).change_background(true).soft_wrap(true).header_visible(false)));
            } else {
                let shown = compare.diff_shown.min(compare.diff.len());
                let mut dbox = ui::vstack(0.).w_full().max_h(px(360.)).p(px(10.)).font_family(theme::mono_font()).text_size(px(12.));
                for (sign, line) in compare.diff.iter().take(shown) {
                    let (fg, bg) = match sign { '+' => (pal.ink, pal.sky_tint), '-' => (pal.ink_secondary, pal.pill_bg), _ => (pal.ink_secondary, theme::clear()) };
                    dbox = dbox.child(div().px(px(6.)).bg(bg).text_color(fg).child(format!("{sign} {line}")));
                }
                area = area.child(div().w_full().rounded(px(8.)).bg(pal.well_bg).overflow_hidden().child(dbox.overflow_y_scrollbar().id("compare-diff")));
                if shown < compare.diff.len() {
                    area = area.child(ui::button("compare-more-lines", format!("{}（{shown} / {}）", t_en(lang, "继续显示", "Show more"), compare.diff.len()), &pal, ui::BtnKind::Normal, false)
                        .on_click(cx.listener(|this, _, _, cx| { if let Some(c) = this.compare.as_mut() { c.diff_shown += 600; } cx.notify(); })));
                }
            }
        }

        let panel = div().id("compare-panel").w(px(850.0_f32.min(vp.width.as_f32() * 0.94))).max_h(px(vp.height.as_f32() * 0.88))
            .rounded(px(20.)).border_1().border_color(pal.sheet_border).bg(pal.sheet_bg).shadow_lg().flex().flex_col().overflow_hidden().occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(ui::row_between(8.).px(px(22.)).pt(px(16.)).pb(px(12.)).border_b_1().border_color(pal.hairline)
                .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(format!("{} · {bot_name}", t_en(lang, "对比", "Compare"))))
                .child(ui::button("compare-close", t_en(lang, "关闭", "Close"), &pal, ui::BtnKind::Ghost, false).on_click(cx.listener(|this, _, _, cx| this.close_compare(cx)))))
            .child(ui::hstack(8.).px(px(22.)).pt(px(12.))
                .child(ui::vstack(6.).flex_1().child(div().text_size(px(13.)).text_color(pal.ink_secondary).child(t_en(lang, "基准记录", "Baseline run"))).child(left_sel))
                .child(ui::vstack(6.).flex_1().child(div().text_size(px(13.)).text_color(pal.ink_secondary).child(t_en(lang, "对比记录", "Compared run"))).child(right_sel)))
            .child(area.overflow_y_scrollbar().id("compare-body"));

        Some(div().absolute().inset_0().bg(pal.backdrop_bg).flex().items_center().justify_center()
            .child(ui::animate_modal_card("modal-anim-compare", panel.into_any_element(), self.reduced_motion))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_compare(cx))).into_any_element())
    }

    fn render_compare_ai_area(&mut self, mut area: gpui::Div, compare: &CompareState, ai: &CompareAiState, pal: &Palette, cx: &mut Context<Self>) -> gpui::Div {
        let lang = self.language;
        match ai.stage {
            1 => {
                let clis = self.agent_clis.clone().unwrap_or_default();
                if clis.is_empty() {
                    self.ensure_agent_clis_loaded();
                    return area.child(ui::hint_text(t_en(lang, "正在探测或未发现可运行的本机 CLI，请稍后重试。", "Detecting local CLIs or none available; please try again shortly."), pal));
                }
                let sel_cli = if clis.iter().any(|c| c.id == ai.cli_id) { ai.cli_id.clone() } else { clis[0].id.clone() };
                let cli_obj = clis.iter().find(|c| c.id == sel_cli).cloned();
                let cli_name = cli_obj.as_ref().map(|c| c.name.clone()).unwrap_or_else(|| sel_cli.clone());
                let cur_m = cli_obj.as_ref().and_then(|c| c.models.iter().find(|m| m.id == ai.model)).map(|m| m.label.clone())
                    .unwrap_or_else(|| if ai.model.is_empty() { t_en(lang, "CLI 默认模型", "CLI default model") } else { ai.model.clone() });
                let cli_sel = self.select_control("compare-cli", cli_name.clone(), move || clis.iter().map(|c| {
                    let cid = c.id.clone();
                    DropdownOption { value: cid.clone(), label: c.name.clone(), on_select: Rc::new(move |this, cx| { if let Some(a) = this.compare.as_mut().and_then(|c| c.ai.as_mut()) { a.cli_id = cid.clone(); a.model.clear(); } cx.notify(); }) }
                }).collect(), cx);
                let mut m_opts = vec![DropdownOption { value: String::new(), label: t_en(lang, "CLI 默认模型", "CLI default model"), on_select: Rc::new(|this, cx| { if let Some(a) = this.compare.as_mut().and_then(|c| c.ai.as_mut()) { a.model.clear(); } cx.notify(); }) }];
                if let Some(c) = cli_obj {
                    for m in c.models.into_iter().filter(|m| !m.id.is_empty() && m.id != "default") {
                        let mid = m.id;
                        m_opts.push(DropdownOption { value: mid.clone(), label: if m.label.is_empty() { mid.clone() } else { m.label }, on_select: Rc::new(move |this, cx| { if let Some(a) = this.compare.as_mut().and_then(|c| c.ai.as_mut()) { a.model = mid.clone(); } cx.notify(); }) });
                    }
                }
                let model_sel = self.select_control("compare-model", format!("{cli_name} / {cur_m}"), move || m_opts.clone(), cx);
                let hint = if lang == UiLanguage::En { format!("Will send the first 6,000 chars and metrics of #{} and #{}; may incur model charges.", compare.left_id, compare.right_id) }
                    else { format!("将发送 #{} 和 #{} 的结果各前 6000 字及指标，可能产生费用。", compare.left_id, compare.right_id) };
                area = area.child(ui::hstack(8.).child(div().flex_1().child(cli_sel)).child(div().flex_1().child(model_sel)))
                    .child(div().text_size(px(13.)).text_color(pal.ink_secondary).child(hint));
            }
            2 => area = area.child(div().text_size(px(14.)).text_color(pal.ink).child(t_en(lang, "正在分析两次记录…", "Analyzing both runs…"))),
            3 => if let Some(ans) = &ai.answer { area = area.child(markdown_view(self, ans, &format!("compare-ai-{}-{}", compare.left_id, compare.right_id), cx)); },
            4 => if let Some(err) = &ai.error { area = area.child(div().text_size(px(13.)).text_color(pal.crit).child(err.clone())); },
            _ => {}
        }
        area
    }

    fn render_compare_trends(&mut self, mut area: gpui::Div, compare: &CompareState, pal: &Palette, cx: &mut Context<Self>) -> gpui::Div {
        let lang = self.language;
        let mut samples: Vec<_> = compare.runs.iter().filter(|r| r.id <= compare.right_id).take(10).map(|r| (r.bot_id.clone(), r.id, r.finished_at.clone())).collect();
        samples.reverse();
        area = area.child(ui::hstack(6.).id("compare-trends-toggle").cursor_pointer().text_size(px(13.)).text_color(pal.ink_secondary)
            .child(icons::icon(if compare.trends_open { "chevronDown" } else { "chevronRight" }, 13., pal.ink_secondary))
            .child(t_en(lang, "指标趋势 · 截至对比记录的最近 10 次", "Metric trends · last 10 runs up to compared run"))
            .on_click(cx.listener(move |this, _, _, cx| {
                let mut load = false;
                if let Some(c) = this.compare.as_mut() { c.trends_open = !c.trends_open; if c.trends_open && c.trends.is_none() && !c.trends_loading { c.trends_loading = true; load = true; } }
                if load {
                    let req = this.next_request_id; this.next_request_id += 1;
                    this.compare_trend_samples = samples.clone();
                    if let Some(c) = this.compare.as_mut() { c.trend_request = req; }
                    this.bridge.read_runs(samples.iter().map(|(b, id, _)| (b.clone(), *id)).collect(), req);
                }
                cx.notify();
            })));
        if !compare.trends_open { return area; }
        if compare.trends_loading { return area.child(div().py(px(8.)).child(ui::report_skeleton(pal))); }
        if let Some(trends) = &compare.trends {
            let mut tbox = ui::vstack(10.).p(px(12.)).rounded(px(8.)).bg(pal.well_bg).text_size(px(12.)).text_color(pal.ink_secondary);
            for (idx, (k, values, times)) in trends.iter().enumerate() {
                let (lbl, unit) = format_metric_display(lang, k);
                let present: Vec<f64> = values.iter().filter_map(|v| *v).collect();
                let (min, max) = (present.iter().copied().fold(f64::INFINITY, f64::min), present.iter().copied().fold(f64::NEG_INFINITY, f64::max));
                let summary = present.last().map_or("—".into(), |v| format!("{} {v}{} · min {min} / max {max}", t_en(lang, "最新", "Latest"), if unit.is_empty() { String::new() } else { format!(" {unit}") }));
                let pts: Vec<_> = values.iter().enumerate().filter_map(|(i, v)| {
                    let rt = times.get(i).map(String::as_str).unwrap_or("");
                    let st = rt.get(5..16).unwrap_or(rt).replace('T', " ");
                    Some(TrendPoint { label: if st.is_empty() { format!("#{}", i + 1) } else { st }, value: (*v)? })
                }).collect();
                let mut card = ui::vstack(6.).child(ui::row_between(8.).child(div().font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(lbl)).child(div().text_size(px(11.5)).text_color(pal.ink_muted).child(summary)));
                card = if pts.len() >= 2 {
                    card.child(div().w_full().h(px(116.)).child(AreaChart::new(pts).id(SharedString::from(format!("trend-area-{idx}-{k}"))).x(|p| p.label.clone()).y(|p| p.value).stroke(pal.sky).fill(Rgba { a: 0.18, ..pal.sky }).natural().grid(true).grid_dashed(true).interactive(true)))
                } else {
                    card.child(div().child(values.iter().map(|v| v.map_or("—".into(), |v| format!("{v}{unit}"))).collect::<Vec<_>>().join(" → ")))
                };
                tbox = tbox.child(card);
            }
            area = area.child(tbox);
        }
        area
    }

    fn compare_ai_click(&mut self, rec_a: BotRunRecord, rec_b: BotRunRecord, ca: RunContent, cb: RunContent, cx: &mut Context<Self>) {
        let Some(compare) = self.compare.clone() else { return };
        match compare.ai.as_ref().map(|a| a.stage) {
            None | Some(3 | 4) => {
                self.ensure_agent_clis_loaded();
                let clis = self.agent_clis.clone().unwrap_or_default();
                let rt = self.bots.iter().find(|b| b.id == compare.bot_id).and_then(|b| b.config.agent_runtime.clone());
                let cli_id = clis.iter().find(|c| rt.as_ref().is_some_and(|r| r.cli_id == c.id)).or_else(|| clis.first()).map(|c| c.id.clone()).unwrap_or_default();
                let model = rt.filter(|r| r.cli_id == cli_id).map(|r| r.model).unwrap_or_default();
                if let Some(c) = self.compare.as_mut() { c.ai = Some(CompareAiState { stage: 1, cli_id, model, answer: None, error: None, request_id: 0 }); }
            }
            Some(1) => {
                let mut ai = compare.ai.unwrap();
                if ai.cli_id.is_empty() {
                    let Some(first) = self.agent_clis.as_ref().and_then(|v| v.first()) else { return };
                    ai.cli_id = first.id.clone();
                }
                let excerpts: Vec<_> = [(&rec_a, &ca), (&rec_b, &cb)].into_iter().map(|(r, c)| {
                    let metrics: Vec<_> = c.metrics.iter().take(50).map(|(k, v)| (k.clone(), *v)).collect();
                    json!({ "id": r.id, "time": r.finished_at, "status": r.status, "metrics": metrics, "text": c.text.chars().take(6000).collect::<String>() })
                }).collect();
                let prefix = if self.language == UiLanguage::En { "Compare these two run excerpts in English, summarizing changes, evidence, and uncertainty.\n" }
                    else { "请用中文比较以下两条运行记录的节选，说明变化、证据与不确定性。\n" };
                let req = self.next_request_id; self.next_request_id += 1;
                if let Some(a) = self.compare.as_mut().and_then(|c| c.ai.as_mut()) { a.cli_id = ai.cli_id.clone(); a.stage = 2; a.request_id = req; a.error = None; a.answer = None; }
                self.bridge.consult_model(req, ai.cli_id, ai.model, Some(format!("{prefix}{}", serde_json::to_string(&excerpts).unwrap_or_default())));
            }
            _ => {}
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_unified_patch_formats_valid_hunk_parseable_by_diff_file() {
        let diff = vec![(' ', "line 1".into()), ('-', "old value".into()), ('+', "new value".into()), (' ', "line 3".into())];
        let files = DiffFile::parse(&build_unified_patch("run-1.md", "run-2.md", &diff)).expect("patch should parse cleanly");
        assert_eq!(files.len(), 1);
        assert!(build_unified_patch("run-1.md", "run-2.md", &[]).is_empty());
    }
}
