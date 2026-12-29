use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use chrono::{Datelike, NaiveDate};
use gpui::prelude::*;
use gpui::{
    div, px, size, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Rgba, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::{ScrollableElement, Scrollbar};
use gpui_component::v_virtual_list;

use crate::i18n::{t, t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::state::AppState;
use crate::theme::{self, Palette};
use crate::ui;

const INBOX_DAY_HEADER_H: f32 = 42.0;
const INBOX_RUN_ROW_H: f32 = 104.0;
const INBOX_COLLAPSED_ROW_H: f32 = 44.0;

fn run_status_style(status: &str, pal: &Palette) -> (&'static str, Rgba, Rgba) {
    match status {
        "ok" => ("check", pal.ok, pal.ok_tint),
        "partial" => ("activity", pal.amber, pal.amber_tint),
        "skipped" => ("clock", pal.ink_muted, pal.pill_bg),
        _ => ("x", pal.crit, pal.crit_tint),
    }
}

fn day_label(day: &str, lang: UiLanguage) -> String {
    let Ok(date) = NaiveDate::parse_from_str(day, "%Y-%m-%d") else { return day.to_string() };
    let wd = if lang == UiLanguage::En { ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] }
        else { ["周一", "周二", "周三", "周四", "周五", "周六", "周日"] };
    format!("{day} · {}", wd[date.weekday().num_days_from_monday() as usize])
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RunRowsSection { Inbox, History }

#[derive(Clone, Debug)]
pub enum RunListRow {
    DayHeader(String),
    Run { entry: RunEntry, run_idx: usize },
    CollapsedGroup { key: String, bot_id: String, count: usize, latest_time: String, earliest_time: String },
}

pub fn build_inbox_rows(items: &[RunEntry], section: RunRowsSection) -> Vec<RunListRow> {
    build_inbox_rows_with_fold(items, section, false, &HashSet::new())
}

pub fn build_inbox_rows_with_fold(
    items: &[RunEntry], section: RunRowsSection, fold_enabled: bool, expanded: &HashSet<String>,
) -> Vec<RunListRow> {
    if section != RunRowsSection::Inbox || !fold_enabled {
        let (mut rows, mut last_day) = (Vec::with_capacity(items.len() + 8), String::new());
        for (run_idx, entry) in items.iter().enumerate() {
            if section == RunRowsSection::Inbox {
                let day = entry.finished_at.get(0..10).unwrap_or("");
                if day != last_day {
                    rows.push(RunListRow::DayHeader(day.to_string()));
                    last_day = day.to_string();
                }
            }
            rows.push(RunListRow::Run { entry: entry.clone(), run_idx });
        }
        return rows;
    }

    // First pass: count foldable (older clean read ok, not flagged, not starred) entries per (day, bot_id).
    let mut seen_first: HashSet<(String, String)> = HashSet::new();
    let mut foldable_groups: HashMap<(String, String), Vec<(usize, String)>> = HashMap::new();
    for (run_idx, entry) in items.iter().enumerate() {
        let day = entry.finished_at.get(0..10).unwrap_or("").to_string();
        let dk = (day, entry.bot_id.clone());
        let is_first = seen_first.insert(dk.clone());
        let is_clean_old = !is_first && entry.read && !is_error_status(&entry.status) && entry.focus_count == 0 && !entry.starred;
        if is_clean_old {
            let hhmm = entry.finished_at.get(11..16).unwrap_or("").to_string();
            foldable_groups.entry(dk).or_default().push((run_idx, hhmm));
        }
    }

    let mut rows = Vec::with_capacity(items.len() + 8);
    let mut last_day = String::new();
    let mut emitted_group: HashSet<(String, String)> = HashSet::new();
    for (run_idx, entry) in items.iter().enumerate() {
        let day = entry.finished_at.get(0..10).unwrap_or("").to_string();
        if day != last_day {
            rows.push(RunListRow::DayHeader(day.clone()));
            last_day = day.clone();
        }
        let dk = (day.clone(), entry.bot_id.clone());
        let key = format!("{day}|{}", entry.bot_id);
        let group = foldable_groups.get(&dk);
        let should_fold = group.is_some_and(|g| g.len() >= 2) && !expanded.contains(&key);
        let is_foldable_member = group.is_some_and(|g| g.iter().any(|(i, _)| *i == run_idx));
        if should_fold && is_foldable_member {
            if emitted_group.insert(dk) {
                let g = group.unwrap();
                let latest_time = g.first().map(|(_, t)| t.clone()).unwrap_or_default();
                let earliest_time = g.last().map(|(_, t)| t.clone()).unwrap_or_default();
                rows.push(RunListRow::CollapsedGroup {
                    key, bot_id: entry.bot_id.clone(), count: g.len(), latest_time, earliest_time,
                });
            }
            continue;
        }
        rows.push(RunListRow::Run { entry: entry.clone(), run_idx });
    }
    rows
}

pub struct InboxDerived {
    rev: u64,
    lang: UiLanguage,
    filter: usize,
    bot_filter: Option<String>,
    expanded_rev: u64,
    pub filtered: Rc<Vec<RunEntry>>,
    pub rows: Rc<Vec<RunListRow>>,
    pub item_sizes: Rc<Vec<gpui::Size<gpui::Pixels>>>,
    pub names: Rc<HashMap<String, String>>,
    pub avatars: Rc<HashMap<String, String>>,
    pub unread_in_scope: usize,
}

fn make_row_sizes(rows: &[RunListRow]) -> Rc<Vec<gpui::Size<gpui::Pixels>>> {
    Rc::new(rows.iter().map(|r| match r {
        RunListRow::DayHeader(_) => size(px(1080.), px(INBOX_DAY_HEADER_H)),
        RunListRow::Run { .. } => size(px(1080.), px(INBOX_RUN_ROW_H)),
        RunListRow::CollapsedGroup { .. } => size(px(1080.), px(INBOX_COLLAPSED_ROW_H)),
    }).collect())
}

pub fn inbox_derived(app: &mut AppState) -> Rc<InboxDerived> {
    let filter = app.inbox_filter.min(3);
    let bot_filter = app.inbox_bot_filter.as_ref().filter(|id| app.bots.iter().any(|b| b.id == **id)).cloned();
    if let Some(c) = &app.inbox_cache {
        if c.rev == app.data_rev && c.lang == app.language && c.filter == filter && c.bot_filter == bot_filter && c.expanded_rev == app.expanded_inbox_groups_rev {
            return c.clone();
        }
    }
    let alerts: HashSet<i64> = app.attention_items().iter()
        .filter_map(|item| item.run_id.or_else(|| app.latest_runs.get(&item.bot_id).map(|r| r.id))).collect();
    let unread_in_scope = app.entries.iter().filter(|r| !r.read && bot_filter.as_deref().is_none_or(|b| b == r.bot_id)).count();
    let filtered: Rc<Vec<RunEntry>> = Rc::new(app.entries.iter()
        .filter(|r| bot_filter.as_deref().is_none_or(|b| b == r.bot_id))
        .filter(|r| match filter {
            0 => true,
            1 => !r.read,
            2 => is_error_status(&r.status) || alerts.contains(&r.id) || r.focus_count > 0,
            _ => r.starred,
        }).cloned().collect());
    let rows = Rc::new(build_inbox_rows_with_fold(&filtered, RunRowsSection::Inbox, filter == 0, &app.expanded_inbox_groups));
    let item_sizes = make_row_sizes(&rows);
    let names = Rc::new(app.bots.iter().map(|b| (b.id.clone(), b.name.clone())).collect());
    let avatars = Rc::new(app.bots.iter().map(|b| (b.id.clone(), b.config.avatar.clone())).collect());
    let derived = Rc::new(InboxDerived {
        rev: app.data_rev, lang: app.language, filter, bot_filter,
        expanded_rev: app.expanded_inbox_groups_rev, filtered, rows, item_sizes, names, avatars, unread_in_scope,
    });
    app.inbox_cache = Some(derived.clone());
    derived
}

pub fn is_error_status(status: &str) -> bool { matches!(status, "partial" | "failed") }

pub fn render_approval_cards(app: &AppState, filter_bot_id: Option<&str>, pal: &Palette, cx: &mut Context<AppState>) -> Option<AnyElement> {
    let lang = app.language;
    let items: Vec<_> = app.pending_approvals.iter()
        .filter(|a| filter_bot_id.is_none_or(|bid| a.parent_bot_id == bid || a.child_bot_id == bid))
        .cloned().collect();
    if items.is_empty() { return None; }
    let mut stack = ui::vstack(8.).w_full().mb(px(12.));
    for a in items {
        let (id_ok, id_no) = (a.id, a.id);
        let stamp = a.created_at.get(5..16).unwrap_or("").replace('T', " ");
        stack = stack.child(
            div().w_full().px(px(14.)).py(px(10.)).rounded(px(11.))
                .border_1().border_color(pal.amber).bg(pal.amber_tint)
                .flex().flex_wrap().items_center().justify_between().gap(px(10.))
                .child(ui::hstack(9.).flex_1().min_w(px(0.))
                    .child(icons::icon("shield", 16., pal.amber))
                    .child(ui::vstack(2.).flex_1().min_w(px(0.))
                        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink)
                            .child(if lang == UiLanguage::En {
                                format!("Approval required · {} → {}", a.parent_bot_name, a.child_bot_name)
                            } else {
                                format!("待人工审批 · {} → {}", a.parent_bot_name, a.child_bot_name)
                            }))
                        .child(div().truncate().text_size(px(12.)).text_color(pal.ink_secondary).child(format!("{stamp} · {}", a.reason)))))
                .child(ui::hstack(6.).flex_shrink_0()
                    .child(ui::button(SharedString::from(format!("approval-reject-{id_no}")), t_en(lang, "拒绝", "Reject"), pal, ui::BtnKind::Ghost, false).h(px(28.)).px(px(10.))
                        .on_click(cx.listener(move |this, _, _, _| this.bridge.reject_chain_handoff(id_no))))
                    .child(ui::button(SharedString::from(format!("approval-approve-{id_ok}")), t_en(lang, "批准并执行", "Approve & run"), pal, ui::BtnKind::Primary, false).h(px(28.)).px(px(12.))
                        .on_click(cx.listener(move |this, _, _, _| this.bridge.approve_chain_handoff(id_ok))))),
        );
    }
    Some(stack.into_any_element())
}

pub fn render_inbox(app: &mut AppState, _window: &mut Window, cx: &mut Context<AppState>) -> AnyElement {
    let (pal, lang, derived) = (*theme::palette(app.theme), app.language, inbox_derived(app));
    let (filtered, filter) = (derived.filtered.clone(), app.inbox_filter.min(3));
    let count_label = if lang == UiLanguage::En {
        format!("{} run{}", filtered.len(), if filtered.len() == 1 { "" } else { "s" })
    } else {
        format!("{} 条记录", filtered.len())
    };
    let mut segmented = ui::hstack(0.).p(px(2.)).rounded(px(7.)).bg(pal.pill_bg);
    for (idx, (zh, en)) in [("全部", "All"), ("未读", "Unread"), ("异常", "Issues"), ("收藏", "Starred")].iter().enumerate() {
        let active = idx == filter;
        segmented = segmented.child(
            div().id(SharedString::from(format!("inbox-filter-{idx}"))).h(px(24.)).px(px(10.)).rounded(px(5.))
                .flex().items_center().cursor_pointer().bg(if active { pal.canvas_bg } else { theme::clear() })
                .text_size(px(13.)).font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                .text_color(if active { pal.ink } else { pal.ink_muted }).child(t_en(lang, zh, en))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.inbox_filter = idx; this.inbox_selected_index = None;
                    this.inbox_scroll.scroll_to_item(0, gpui::ScrollStrategy::Top); cx.notify();
                })),
        );
    }

    let (unread_in_scope, bot_filter_now) = (derived.unread_in_scope, derived.bot_filter.clone());
    let bot_label = bot_filter_now.as_deref().and_then(|id| derived.names.get(id).cloned())
        .unwrap_or_else(|| t_en(lang, "全部 Bot", "All Bots"));
    let bots_for_filter: Vec<(String, String)> = app.bots.iter().map(|b| (b.id.clone(), b.name.clone())).collect();
    let bot_select = app.select_control("inbox-bot-filter", bot_label, move || {
        let mut opts = vec![crate::state::DropdownOption {
            value: String::new(), label: t_en(lang, "全部 Bot", "All Bots"),
            on_select: Rc::new(|this, cx| {
                this.inbox_bot_filter = None; this.inbox_selected_index = None;
                this.inbox_scroll.scroll_to_item(0, gpui::ScrollStrategy::Top); cx.notify();
            }),
        }];
        for (bid, bname) in &bots_for_filter {
            let id_c = bid.clone();
            opts.push(crate::state::DropdownOption {
                value: bid.clone(), label: bname.clone(),
                on_select: Rc::new(move |this, cx| {
                    this.inbox_bot_filter = Some(id_c.clone()); this.inbox_selected_index = None;
                    this.inbox_scroll.scroll_to_item(0, gpui::ScrollStrategy::Top); cx.notify();
                }),
            });
        }
        opts
    }, cx);

    let mark_scope = bot_filter_now.clone();
    let tools = ui::row_between(10.).my(px(10.))
        .child(ui::hstack(10.).child(segmented).child(div().w(px(164.)).child(bot_select))
            .child(div().text_size(px(12.5)).text_color(pal.ink_muted).child(count_label)))
        .child(ui::hstack(6.)
            .child(ui::button("inbox-mark-all-read", t_en(lang, "全部已读", "Mark all read"), &pal, ui::BtnKind::Ghost, unread_in_scope == 0)
                .h(px(30.)).px(px(10.))
                .on_click(cx.listener(move |this, _, _, cx| if unread_in_scope > 0 { this.mark_all_runs_read(mark_scope.clone(), cx); })))
            .child(ui::button("inbox-refresh", t_en(lang, "刷新", "Refresh"), &pal, ui::BtnKind::Ghost, false)
                .h(px(30.)).px(px(10.))
                .on_click(cx.listener(|this, _, _, _| this.bridge.bootstrap()))));

    let show_tools = !(app.bots.is_empty() && app.entries.is_empty());
    let approval_banner = render_approval_cards(app, None, &pal, cx);
    let rows = render_run_rows_cached(app, &filtered, RunRowsSection::Inbox, None, &pal, cx, Some(&derived));
    ui::vstack(0.).size_full().min_h(px(0.)).max_w(px(1080.)).mx_auto().px(px(32.)).pt(px(22.)).pb(px(18.))
        .when(show_tools, |el| el.child(tools))
        .when_some(approval_banner, |el, b| el.child(b))
        .child(rows).into_any_element()
}

pub fn render_run_rows(app: &mut AppState, items: &[RunEntry], section: RunRowsSection, selected: Option<i64>, pal: &Palette, cx: &mut Context<AppState>) -> AnyElement {
    render_run_rows_cached(app, items, section, selected, pal, cx, None)
}

fn render_run_rows_cached(
    app: &mut AppState, items: &[RunEntry], section: RunRowsSection, selected: Option<i64>,
    pal: &Palette, cx: &mut Context<AppState>, cached: Option<&InboxDerived>,
) -> AnyElement {
    let lang = app.language;
    if items.is_empty() {
        if section == RunRowsSection::Inbox && app.bots.is_empty() {
            return div().flex_1().min_h(px(0.)).w_full().overflow_y_scrollbar().id("inbox-onboarding-scroll")
                .child(div().w_full().py(px(12.)).child(crate::templates::render_empty_onboarding(app, pal, cx)))
                .into_any_element();
        }
        return ui::vstack(8.).py(px(56.)).w_full().items_center().justify_center()
            .child(div().size(px(42.)).rounded(px(14.)).bg(pal.pill_bg).flex().items_center().justify_center().mb(px(2.))
                .child(icons::icon("inbox", 19., pal.ink_muted)))
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink)
                .child(t_en(lang, "还没有运行报告", "No run reports yet")))
            .child(div().text_size(px(13.)).text_color(pal.ink_muted)
                .child(t_en(lang, "创建 Bot 并点击「立即运行」，结果会出现在这里。", "Create a Bot and click Run now — reports will appear here.")))
            .into_any_element();
    }
    let (rows_rc, item_sizes, names, avatars) = match cached {
        Some(c) => (c.rows.clone(), c.item_sizes.clone(), c.names.clone(), c.avatars.clone()),
        None => {
            let rows_data = build_inbox_rows(items, section);
            let sizes = make_row_sizes(&rows_data);
            let names = Rc::new(app.bots.iter().map(|b| (b.id.clone(), b.name.clone())).collect());
            let avatars = Rc::new(app.bots.iter().map(|b| (b.id.clone(), b.config.avatar.clone())).collect());
            (Rc::new(rows_data), sizes, names, avatars)
        }
    };
    let (scroll_handle, list_id, pal_c) = match section {
        RunRowsSection::Inbox => (app.inbox_scroll.clone(), "inbox-vlist", *pal),
        RunRowsSection::History => (app.history_scroll.clone(), "history-vlist", *pal),
    };

    let vlist = v_virtual_list(cx.entity(), list_id, item_sizes, move |this, range, _, cx| {
        let (mut out, lang) = (Vec::with_capacity(range.len()), this.language);
        let kb_sel = (section == RunRowsSection::Inbox).then_some(this.inbox_selected_index).flatten();
        for idx in range {
            let Some(item) = rows_rc.get(idx) else { continue };
            match item {
                RunListRow::DayHeader(day) => out.push(
                    ui::hstack(10.).h(px(INBOX_DAY_HEADER_H)).w_full().items_end().pb(px(8.))
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(pal_c.ink_secondary).child(day_label(day, lang)))
                        .child(div().flex_1().h(px(1.)).mb(px(4.)).bg(pal_c.hairline)).into_any_element(),
                ),
                RunListRow::CollapsedGroup { key, bot_id, count, latest_time, earliest_time, .. } => {
                    let bname = names.get(bot_id).cloned().unwrap_or_else(|| bot_id.clone());
                    let txt = if lang == UiLanguage::En {
                        format!("{bname} · {count} earlier clean runs ({earliest_time} – {latest_time}) · Click to expand")
                    } else {
                        format!("{bname} · 已折叠 {count} 条较早的正常记录（{earliest_time} – {latest_time}）· 点击展开")
                    };
                    let key_c = key.clone();
                    let hover_bg = pal_c.hover_bg;
                    out.push(
                        div().h(px(INBOX_COLLAPSED_ROW_H)).w_full().pb(px(6.)).child(
                            ui::hstack(8.).id(SharedString::from(format!("inbox-fold-{key}")))
                                .h_full().w_full().px(px(14.)).rounded(px(10.))
                                .border_1().border_color(pal_c.hairline).bg(pal_c.canvas_bg)
                                .cursor_pointer().hover(move |s| s.bg(hover_bg).border_color(pal_c.hairline_strong))
                                .child(icons::icon("chevronRight", 13., pal_c.ink_muted))
                                .child(div().text_size(px(12.5)).text_color(pal_c.ink_muted).truncate().child(txt))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !this.expanded_inbox_groups.remove(&key_c) {
                                        this.expanded_inbox_groups.insert(key_c.clone());
                                    }
                                    this.expanded_inbox_groups_rev = this.expanded_inbox_groups_rev.wrapping_add(1);
                                    cx.notify();
                                })),
                        ).into_any_element(),
                    );
                }
                RunListRow::Run { entry: row, run_idx } => {
                    let is_hist = section == RunRowsSection::History;
                    let title = if is_hist { row.finished_at.get(5..16).unwrap_or("").replace('T', " ") }
                        else { names.get(&row.bot_id).cloned().unwrap_or_else(|| row.bot_id.clone()) };
                    let excerpt = if row.summary_plain.is_empty() { t_en(lang, "无摘要", "No summary") } else { row.summary_plain.clone() };
                    let trigger_lbl = match row.trigger_type.as_str() {
                        "schedule" => t(lang, "定时"), "manual" => t(lang, "手动"), "chain" => t(lang, "协同"), other => other.to_string(),
                    };
                    let right_lbl = if is_hist { format!("#{}", row.id) } else { row.finished_at.get(11..16).unwrap_or("").to_string() };
                    let (status_icon, status_fg, status_bg) = run_status_style(&row.status, &pal_c);
                    let (is_unread, is_sel) = (!is_hist && !row.read, selected == Some(row.id) || kb_sel == Some(*run_idx));
                    let (bot_id, run_id, run_idx) = (row.bot_id.clone(), row.id, *run_idx);

                    let mut sub_meta = ui::hstack(5.).text_size(px(11.)).text_color(pal_c.ink_muted).child(trigger_lbl);
                    if row.focus_count > 0 {
                        let ftxt = if lang == UiLanguage::En { format!("{} flagged", row.focus_count) } else { format!("{} 项关注", row.focus_count) };
                        sub_meta = sub_meta.child(div().px(px(5.)).py(px(1.)).rounded(px(5.)).bg(pal_c.amber_tint).font_weight(FontWeight::MEDIUM).text_color(pal_c.amber).child(ftxt));
                    }
                    let right_meta = ui::vstack(5.).items_end().justify_center().flex_shrink_0().min_w(px(86.))
                        .child(div().font_family(theme::mono_font()).text_size(px(12.)).text_color(pal_c.ink_secondary).child(right_lbl))
                        .child(div().px(px(7.)).py(px(2.)).rounded(px(6.)).bg(status_bg).text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(status_fg).child(run_status_label(lang, &row.status)))
                        .child(sub_meta);

                    let leading_slot = if is_hist {
                        div().size(px(36.)).rounded(px(11.)).flex().items_center().justify_center().flex_shrink_0().bg(status_bg)
                            .child(icons::icon(status_icon, 16., status_fg)).into_any_element()
                    } else {
                        let av_id = avatars.get(&row.bot_id).filter(|s| !s.is_empty()).map(String::as_str);
                        ui::avatar_with_status(av_id, 36., &row.status, pal_c.well_bg, &pal_c)
                    };

                    let open_btn = ui::hstack(12.).id(SharedString::from(format!("run-open-{}-{run_id}", row.bot_id)))
                        .flex_1().min_w(px(0.)).h_full().cursor_pointer()
                        .child(leading_slot)
                        .child(ui::vstack(5.).flex_1().min_w(px(0.))
                            .child(ui::hstack(7.).min_w(px(0.))
                                .child(ui::status_dot(6., if is_unread { pal_c.sky } else { theme::clear() }))
                                .child(div().flex_1().min_w(px(0.)).truncate().text_size(px(14.5))
                                    .font_weight(if is_unread { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                                    .text_color(if is_unread { pal_c.ink } else { pal_c.ink_secondary }).child(title)))
                            .child(div().whitespace_normal().line_clamp(2).overflow_hidden().text_size(px(13.)).line_height(px(19.))
                                .text_color(if is_unread { pal_c.ink_secondary } else { pal_c.ink_muted }).child(excerpt)))
                        .child(right_meta)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !is_hist { this.inbox_selected_index = Some(run_idx); }
                            this.open_saved(&bot_id, run_id, cx);
                        }))
                        .on_mouse_down(MouseButton::Right, cx.listener({
                            let bid = row.bot_id.clone();
                            move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                let req = this.next_request_id; this.next_request_id += 1;
                                this.pending_run_menu = Some((req, bid.clone(), run_id, ev.position.x.into(), ev.position.y.into()));
                                this.bridge.read_runs(vec![(bid.clone(), run_id)], req);
                                cx.stop_propagation();
                            }
                        }));

                    let border = if is_sel { pal_c.sky } else if is_unread { pal_c.hairline_strong } else { pal_c.hairline };
                    let mut card = ui::hstack(4.).h(px(96.)).w_full().rounded(px(13.)).border_1().border_color(border).bg(pal_c.well_bg).px(px(14.))
                        .when(is_sel, |el| el.bg(pal_c.hover_bg)).hover(move |s| s.bg(pal_c.hover_bg).border_color(pal_c.hairline_strong)).child(open_btn);
                    if !is_hist {
                        let (starred, bid_s) = (row.starred, row.bot_id.clone());
                        card = card.child(div().id(SharedString::from(format!("run-star-{bid_s}-{run_id}"))).size(px(30.)).rounded(px(9.))
                            .flex().items_center().justify_center().flex_shrink_0().cursor_pointer().text_size(px(18.))
                            .text_color(if starred { pal_c.amber } else { pal_c.ink_muted }).hover(move |s| s.bg(pal_c.active_bg))
                            .child(if starred { "★" } else { "☆" })
                            .on_click(cx.listener(move |this, _, _, _| this.mark_run_starred(&bid_s, run_id, !starred))));
                    } else if row.starred {
                        card = card.child(div().w(px(22.)).flex().justify_center().flex_shrink_0().text_size(px(15.)).text_color(pal_c.amber).child("★"));
                    }
                    out.push(div().h(px(INBOX_RUN_ROW_H)).w_full().pb(px(8.)).child(card).into_any_element());
                }
            }
        }
        out
    }).track_scroll(&scroll_handle);

    ui::vstack(0.).relative().flex_1().min_h(px(0.)).size_full().child(vlist).child(Scrollbar::vertical(&scroll_handle)).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry(id: i64, finished_at: &str) -> RunEntry {
        RunEntry { id, bot_id: "b1".into(), trigger_type: "manual".into(), status: "ok".into(), finished_at: finished_at.into(), summary: "ok".into(), summary_plain: "ok".into(), focus_count: 0, read: false, starred: false }
    }

    #[test]
    fn build_inbox_rows_inserts_day_headers_for_inbox_only() {
        let entries = vec![sample_entry(1, "2026-12-18T10:00:00"), sample_entry(2, "2026-12-18T09:00:00"), sample_entry(3, "2026-12-17T20:00:00")];
        let inbox_rows = build_inbox_rows(&entries, RunRowsSection::Inbox);
        assert_eq!(inbox_rows.len(), 5);
        assert!(matches!(&inbox_rows[0], RunListRow::DayHeader(d) if d == "2026-12-18"));
        assert!(matches!(&inbox_rows[3], RunListRow::DayHeader(d) if d == "2026-12-17"));
        let hist_rows = build_inbox_rows(&entries, RunRowsSection::History);
        assert_eq!(hist_rows.len(), 3);
        assert!(hist_rows.iter().all(|r| matches!(r, RunListRow::Run { .. })));
    }

    #[test]
    fn build_inbox_rows_with_fold_collapses_only_older_clean_read_runs() {
        let e = |id: i64, time: &str, read: bool, status: &str, starred: bool, focus: i64| RunEntry {
            id, bot_id: "b1".into(), trigger_type: "schedule".into(), status: status.into(),
            finished_at: format!("2026-12-18T{time}:00"), summary: "s".into(), summary_plain: "s".into(),
            focus_count: focus, read, starred,
        };
        let items = vec![
            e(6, "12:00", true, "ok", false, 0),     // newest: never fold
            e(5, "11:00", false, "ok", false, 0),    // unread: never fold
            e(4, "10:00", true, "failed", false, 0), // error: never fold
            e(3, "09:00", true, "ok", true, 0),      // starred: never fold
            e(2, "08:00", true, "ok", false, 0),     // foldable
            e(1, "07:00", true, "ok", false, 0),     // foldable
        ];
        let rows = build_inbox_rows_with_fold(&items, RunRowsSection::Inbox, true, &HashSet::new());
        // DayHeader + 4 pinned runs + 1 CollapsedGroup(count=2)
        assert_eq!(rows.len(), 6);
        assert!(matches!(&rows[5], RunListRow::CollapsedGroup { count: 2, latest_time, earliest_time, .. } if latest_time == "08:00" && earliest_time == "07:00"));

        // Expanding reveals all 6 individual run rows + DayHeader = 7.
        let exp = HashSet::from(["2026-12-18|b1".to_string()]);
        let expanded_rows = build_inbox_rows_with_fold(&items, RunRowsSection::Inbox, true, &exp);
        assert_eq!(expanded_rows.len(), 7);
    }
}
