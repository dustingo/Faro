use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    div, px, size, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Rgba, SharedString, StatefulInteractiveElement, Styled, Window,
};
use chrono::{Datelike, NaiveDate};
use gpui_component::scroll::Scrollbar;
use gpui_component::v_virtual_list;

use crate::i18n::{t, t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::state::AppState;
use crate::theme::{self, Palette};
use crate::ui;

const INBOX_DAY_HEADER_H: f32 = 42.0;
const INBOX_RUN_ROW_H: f32 = 104.0;

fn run_status_style(status: &str, pal: &Palette) -> (&'static str, Rgba, Rgba) {
    match status {
        "ok" => ("check", pal.ok, pal.ok_tint),
        "partial" => ("activity", pal.amber, pal.amber_tint),
        "skipped" => ("clock", pal.ink_muted, pal.pill_bg),
        _ => ("x", pal.crit, pal.crit_tint),
    }
}

fn day_label(day: &str, lang: UiLanguage) -> String {
    let Ok(date) = NaiveDate::parse_from_str(day, "%Y-%m-%d") else {
        return day.to_string();
    };
    if lang == UiLanguage::En {
        const WD: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
        format!("{day} · {}", WD[date.weekday().num_days_from_monday() as usize])
    } else {
        const WD: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
        format!("{day} · {}", WD[date.weekday().num_days_from_monday() as usize])
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RunRowsSection {
    Inbox,
    History,
}

#[derive(Clone, Debug)]
pub enum RunListRow {
    DayHeader(String),
    Run { entry: RunEntry, run_idx: usize },
}

pub fn build_inbox_rows(items: &[RunEntry], section: RunRowsSection) -> Vec<RunListRow> {
    let mut rows = Vec::with_capacity(items.len() + 8);
    let mut last_day = String::new();
    for (run_idx, entry) in items.iter().enumerate() {
        if section == RunRowsSection::Inbox {
            let day = entry.finished_at.get(0..10).unwrap_or("").to_string();
            if day != last_day {
                rows.push(RunListRow::DayHeader(day.clone()));
                last_day = day;
            }
        }
        rows.push(RunListRow::Run {
            entry: entry.clone(),
            run_idx,
        });
    }
    rows
}

pub struct InboxDerived {
    rev: u64,
    lang: UiLanguage,
    filter: usize,
    bot_filter: Option<String>,
    pub filtered: Rc<Vec<RunEntry>>,
    pub rows: Rc<Vec<RunListRow>>,
    pub item_sizes: Rc<Vec<gpui::Size<gpui::Pixels>>>,
    pub names: Rc<HashMap<String, String>>,
    pub unread_in_scope: usize,
}

pub fn inbox_derived(app: &mut AppState) -> Rc<InboxDerived> {
    let filter = app.inbox_filter.min(3);
    let bot_filter = app
        .inbox_bot_filter
        .as_ref()
        .filter(|id| app.bots.iter().any(|b| b.id == **id))
        .cloned();
    if let Some(cached) = &app.inbox_cache {
        if cached.rev == app.data_rev
            && cached.lang == app.language
            && cached.filter == filter
            && cached.bot_filter == bot_filter
        {
            return cached.clone();
        }
    }
    let attention = app.attention_items();
    let alerts: HashSet<i64> = attention
        .iter()
        .filter_map(|item| {
            item.run_id
                .or_else(|| app.latest_runs.get(&item.bot_id).map(|r| r.id))
        })
        .collect();
    let unread_in_scope = app
        .entries
        .iter()
        .filter(|r| !r.read && bot_filter.as_deref().is_none_or(|b| b == r.bot_id))
        .count();
    let filtered: Vec<RunEntry> = app
        .entries
        .iter()
        .filter(|r| bot_filter.as_deref().is_none_or(|b| b == r.bot_id))
        .filter(|r| match filter {
            0 => true,
            1 => !r.read,
            2 => is_error_status(&r.status) || alerts.contains(&r.id) || r.focus_count > 0,
            _ => r.starred,
        })
        .cloned()
        .collect();
    let filtered = Rc::new(filtered);
    let rows = Rc::new(build_inbox_rows(&filtered, RunRowsSection::Inbox));
    let item_sizes = Rc::new(
        rows.iter()
            .map(|r| match r {
                RunListRow::DayHeader(_) => size(px(1080.), px(INBOX_DAY_HEADER_H)),
                RunListRow::Run { .. } => size(px(1080.), px(INBOX_RUN_ROW_H)),
            })
            .collect(),
    );
    let names = Rc::new(
        app.bots
            .iter()
            .map(|b| (b.id.clone(), b.name.clone()))
            .collect(),
    );
    let derived = Rc::new(InboxDerived {
        rev: app.data_rev,
        lang: app.language,
        filter,
        bot_filter,
        filtered,
        rows,
        item_sizes,
        names,
        unread_in_scope,
    });
    app.inbox_cache = Some(derived.clone());
    derived
}

pub fn filtered_inbox_entries(app: &mut AppState) -> Rc<Vec<RunEntry>> {
    inbox_derived(app).filtered.clone()
}

pub fn is_error_status(status: &str) -> bool {
    matches!(status, "partial" | "failed")
}

pub fn render_inbox(
    app: &mut AppState,
    _window: &mut Window,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let pal = *theme::palette(app.theme);
    let lang = app.language;
    let derived = inbox_derived(app);
    let filtered = derived.filtered.clone();
    let filter = app.inbox_filter.min(3);
    let count_label = if lang == UiLanguage::En {
        format!(
            "{} run{}",
            filtered.len(),
            if filtered.len() == 1 { "" } else { "s" }
        )
    } else {
        format!("{} 条记录", filtered.len())
    };

    let keys: [(&str, &str); 4] = [
        ("全部", "All"),
        ("未读", "Unread"),
        ("异常", "Issues"),
        ("收藏", "Starred"),
    ];
    let mut segmented = div()
        .flex()
        .items_center()
        .p(px(2.))
        .rounded(px(7.))
        .bg(pal.pill_bg)
        .gap(px(0.));
    for (idx, (zh, en)) in keys.iter().enumerate() {
        let active = idx == filter;
        segmented = segmented.child(
            div()
                .id(SharedString::from(format!("inbox-filter-{idx}")))
                .h(px(24.))
                .px(px(10.))
                .rounded(px(5.))
                .flex()
                .items_center()
                .cursor_pointer()
                .bg(if active { pal.canvas_bg } else { crate::theme::clear() })
                .text_size(px(13.))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if active { pal.ink } else { pal.ink_muted })
                .child(t_en(lang, zh, en))
                .on_click(cx.listener(move |this, _ev, _window, cx| {
                    this.inbox_filter = idx;
                    this.inbox_selected_index = None;
                    this.inbox_scroll
                        .scroll_to_item(0, gpui::ScrollStrategy::Top);
                    cx.notify();
                })),
        );
    }

    let unread_in_scope = derived.unread_in_scope;
    let bot_filter_now = derived.bot_filter.clone();
    let bot_filter_label = bot_filter_now
        .as_deref()
        .and_then(|id| derived.names.get(id).cloned())
        .unwrap_or_else(|| t_en(lang, "全部 Bot", "All Bots").to_string());
    let bots_for_filter: Vec<(String, String)> = app
        .bots
        .iter()
        .map(|b| (b.id.clone(), b.name.clone()))
        .collect();
    let bot_select = app.select_control(
        "inbox-bot-filter",
        bot_filter_label,
        move || {
            let mut opts = vec![crate::state::DropdownOption {
                value: String::new(),
                label: t_en(lang, "全部 Bot", "All Bots").to_string(),
                on_select: Rc::new(|this: &mut AppState, cx| {
                    this.inbox_bot_filter = None;
                    this.inbox_selected_index = None;
                    this.inbox_scroll
                        .scroll_to_item(0, gpui::ScrollStrategy::Top);
                    cx.notify();
                }),
            }];
            for (bid, bname) in &bots_for_filter {
                let id_c = bid.clone();
                opts.push(crate::state::DropdownOption {
                    value: bid.clone(),
                    label: bname.clone(),
                    on_select: Rc::new(move |this: &mut AppState, cx| {
                        this.inbox_bot_filter = Some(id_c.clone());
                        this.inbox_selected_index = None;
                        this.inbox_scroll
                            .scroll_to_item(0, gpui::ScrollStrategy::Top);
                        cx.notify();
                    }),
                });
            }
            opts
        },
        cx,
    );

    let mark_all_scope = bot_filter_now.clone();
    let mark_all_btn = ui::button(
        "inbox-mark-all-read",
        t_en(lang, "全部已读", "Mark all read"),
        &pal,
        ui::BtnKind::Ghost,
        unread_in_scope == 0,
    )
    .h(px(30.))
    .px(px(10.))
    .on_click(cx.listener(move |this, _ev, _window, cx| {
        if unread_in_scope > 0 {
            this.mark_all_runs_read(mark_all_scope.clone(), cx);
        }
    }));

    let tools = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .my(px(10.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(segmented)
                .child(div().w(px(164.)).child(bot_select))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(pal.ink_muted)
                        .child(count_label),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(mark_all_btn)
                .child(
                    ui::button(
                        "inbox-refresh",
                        t_en(lang, "刷新", "Refresh"),
                        &pal,
                        ui::BtnKind::Ghost,
                        false,
                    )
                    .h(px(30.))
                    .px(px(10.))
                    .on_click(cx.listener(|this, _ev, _window, _cx| {
                        this.bridge.bootstrap();
                        this.bridge.refresh_entries();
                    })),
                ),
        );

    let rows = render_run_rows_cached(
        app,
        &filtered,
        RunRowsSection::Inbox,
        None,
        &pal,
        cx,
        Some(&derived),
    );
    let mut wrap = div()
        .size_full()
        .flex()
        .flex_col()
        .min_h(px(0.))
        .max_w(px(1080.))
        .mx_auto()
        .px(px(32.))
        .pt(px(22.))
        .pb(px(18.))
        .child(tools);
    wrap = wrap.child(rows);
    wrap.into_any_element()
}

pub fn render_run_rows(
    app: &mut AppState,
    items: &[RunEntry],
    section: RunRowsSection,
    selected: Option<i64>,
    pal: &Palette,
    cx: &mut Context<AppState>,
) -> AnyElement {
    render_run_rows_cached(app, items, section, selected, pal, cx, None)
}

fn render_run_rows_cached(
    app: &mut AppState,
    items: &[RunEntry],
    section: RunRowsSection,
    selected: Option<i64>,
    pal: &Palette,
    cx: &mut Context<AppState>,
    cached: Option<&InboxDerived>,
) -> AnyElement {
    let lang = app.language;
    if items.is_empty() {
        return div()
            .py(px(56.))
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .child(
                div()
                    .size(px(42.))
                    .rounded(px(14.))
                    .bg(pal.pill_bg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .mb(px(2.))
                    .child(icons::icon("inbox", 19., pal.ink_muted)),
            )
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.ink)
                    .child(t_en(lang, "还没有运行报告", "No run reports yet")),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(pal.ink_muted)
                    .child(t_en(
                        lang,
                        "创建 Bot 并点击「立即运行」，结果会出现在这里。",
                        "Create a Bot and click Run now — reports will appear here.",
                    )),
            )
            .into_any_element();
    }
    let (rows_rc, item_sizes, names) = if let Some(c) = cached {
        (c.rows.clone(), c.item_sizes.clone(), c.names.clone())
    } else {
        let rows_data = build_inbox_rows(items, section);
        let item_sizes: Rc<Vec<gpui::Size<gpui::Pixels>>> = Rc::new(
            rows_data
                .iter()
                .map(|r| match r {
                    RunListRow::DayHeader(_) => size(px(1080.), px(INBOX_DAY_HEADER_H)),
                    RunListRow::Run { .. } => size(px(1080.), px(INBOX_RUN_ROW_H)),
                })
                .collect(),
        );
        let names: Rc<HashMap<String, String>> = Rc::new(
            app.bots
                .iter()
                .map(|b| (b.id.clone(), b.name.clone()))
                .collect(),
        );
        (Rc::new(rows_data), item_sizes, names)
    };
    let scroll_handle = match section {
        RunRowsSection::Inbox => app.inbox_scroll.clone(),
        RunRowsSection::History => app.history_scroll.clone(),
    };
    let list_id = match section {
        RunRowsSection::Inbox => "inbox-vlist",
        RunRowsSection::History => "history-vlist",
    };
    let pal_copy = *pal;

    let vlist = v_virtual_list(
        cx.entity(),
        list_id,
        item_sizes,
        move |this, range, _window, cx| {
            let mut out = Vec::with_capacity(range.len());
            let lang = this.language;
            let kb_sel = if section == RunRowsSection::Inbox {
                this.inbox_selected_index
            } else {
                None
            };
            for idx in range {
                let Some(item) = rows_rc.get(idx) else {
                    continue;
                };
                match item {
                    RunListRow::DayHeader(day) => {
                        out.push(
                            div()
                                .h(px(INBOX_DAY_HEADER_H))
                                .w_full()
                                .flex()
                                .items_end()
                                .pb(px(8.))
                                .gap(px(10.))
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(pal_copy.ink_secondary)
                                        .child(day_label(day, lang)),
                                )
                                .child(div().flex_1().h(px(1.)).mb(px(4.)).bg(pal_copy.hairline))
                                .into_any_element(),
                        );
                    }
                    RunListRow::Run { entry: row, run_idx } => {
                        let title = if section == RunRowsSection::History {
                            row.finished_at.get(5..16).unwrap_or("").replace('T', " ")
                        } else {
                            names
                                .get(&row.bot_id)
                                .cloned()
                                .unwrap_or_else(|| row.bot_id.clone())
                        };
                        let excerpt = {
                            let stripped =
                                crate::markdown::strip_markdown_excerpt(Some(&row.summary));
                            if stripped.is_empty() {
                                t_en(lang, "无摘要", "No summary")
                            } else {
                                stripped
                            }
                        };
                        let trigger_label = match row.trigger_type.as_str() {
                            "schedule" => t(lang, "定时"),
                            "manual" => t(lang, "手动"),
                            "chain" => t(lang, "协同"),
                            other => other.to_string(),
                        };
                        let right_label = if section == RunRowsSection::History {
                            format!("#{}", row.id)
                        } else {
                            row.finished_at.get(11..16).unwrap_or("").to_string()
                        };
                        let status_label = run_status_label(lang, &row.status);
                        let (status_icon, status_fg, status_bg) =
                            run_status_style(&row.status, &pal_copy);
                        let is_unread = section == RunRowsSection::Inbox && !row.read;
                        let focus_count = row.focus_count;
                        let bot_id = row.bot_id.clone();
                        let run_id = row.id;
                        let run_idx = *run_idx;
                        let is_kb_selected = kb_sel == Some(run_idx);
                        let is_selected = selected == Some(row.id) || is_kb_selected;
                        let title_color = if is_unread {
                            pal_copy.ink
                        } else {
                            pal_copy.ink_secondary
                        };
                        let title_weight = if is_unread {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        };
                        let excerpt_color = if is_unread {
                            pal_copy.ink_secondary
                        } else {
                            pal_copy.ink_muted
                        };
                        let border_color = if is_selected {
                            pal_copy.sky
                        } else if is_unread {
                            pal_copy.hairline_strong
                        } else {
                            pal_copy.hairline
                        };

                        let mut sub_meta = div()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .text_size(px(11.))
                            .text_color(pal_copy.ink_muted)
                            .child(trigger_label);
                        if focus_count > 0 {
                            sub_meta = sub_meta.child(
                                div()
                                    .px(px(5.))
                                    .py(px(1.))
                                    .rounded(px(5.))
                                    .bg(pal_copy.amber_tint)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(pal_copy.amber)
                                    .child(if lang == UiLanguage::En {
                                        format!("{focus_count} flagged")
                                    } else {
                                        format!("{focus_count} 项关注")
                                    }),
                            );
                        }
                        let right_meta = div()
                            .flex()
                            .flex_col()
                            .items_end()
                            .justify_center()
                            .gap(px(5.))
                            .flex_shrink_0()
                            .min_w(px(86.))
                            .child(
                                div()
                                    .font_family(theme::mono_font())
                                    .text_size(px(12.))
                                    .text_color(pal_copy.ink_secondary)
                                    .child(right_label),
                            )
                            .child(
                                div()
                                    .px(px(7.))
                                    .py(px(2.))
                                    .rounded(px(6.))
                                    .bg(status_bg)
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(status_fg)
                                    .child(status_label),
                            )
                            .child(sub_meta);

                        let open_btn = div()
                            .id(SharedString::from(format!(
                                "run-open-{}-{}",
                                row.bot_id, row.id
                            )))
                            .flex_1()
                            .min_w(px(0.))
                            .h_full()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .cursor_pointer()
                            .child(
                                div()
                                    .size(px(36.))
                                    .rounded(px(11.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .bg(status_bg)
                                    .child(icons::icon(status_icon, 16., status_fg)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(7.))
                                            .min_w(px(0.))
                                            .child(
                                                div()
                                                    .size(px(6.))
                                                    .rounded(px(3.))
                                                    .flex_shrink_0()
                                                    .bg(if is_unread {
                                                        pal_copy.sky
                                                    } else {
                                                        crate::theme::clear()
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w(px(0.))
                                                    .overflow_hidden()
                                                    .text_ellipsis()
                                                    .whitespace_nowrap()
                                                    .text_size(px(14.5))
                                                    .font_weight(title_weight)
                                                    .text_color(title_color)
                                                    .child(title),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .whitespace_normal()
                                            .line_clamp(2)
                                            .overflow_hidden()
                                            .text_size(px(13.))
                                            .line_height(px(19.))
                                            .text_color(excerpt_color)
                                            .child(excerpt),
                                    ),
                            )
                            .child(right_meta)
                            .on_click(cx.listener(move |this, _ev, _window, cx| {
                                if section == RunRowsSection::Inbox {
                                    this.inbox_selected_index = Some(run_idx);
                                }
                                this.open_saved(&bot_id, run_id, cx);
                            }))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener({
                                    let bot_id = row.bot_id.clone();
                                    move |this, ev: &gpui::MouseDownEvent, _window, cx| {
                                        let x: f32 = ev.position.x.into();
                                        let y: f32 = ev.position.y.into();
                                        let request_id = this.next_request_id;
                                        this.next_request_id += 1;
                                        this.pending_run_menu =
                                            Some((request_id, bot_id.clone(), run_id, x, y));
                                        this.bridge
                                            .read_runs(vec![(bot_id.clone(), run_id)], request_id);
                                        cx.stop_propagation();
                                    }
                                }),
                            );

                        let mut card = div()
                            .h(px(96.))
                            .w_full()
                            .rounded(px(13.))
                            .border_1()
                            .border_color(border_color)
                            .bg(pal_copy.well_bg)
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .px(px(14.))
                            .when(is_selected, |this| this.bg(pal_copy.hover_bg))
                            .hover(move |style| {
                                style
                                    .bg(pal_copy.hover_bg)
                                    .border_color(pal_copy.hairline_strong)
                            })
                            .child(open_btn);
                        if section == RunRowsSection::Inbox {
                            let starred = row.starred;
                            card = card.child(
                                div()
                                    .id(SharedString::from(format!(
                                        "run-star-{}-{}",
                                        row.bot_id, row.id
                                    )))
                                    .size(px(30.))
                                    .rounded(px(9.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .text_size(px(18.))
                                    .text_color(if starred {
                                        pal_copy.amber
                                    } else {
                                        pal_copy.ink_muted
                                    })
                                    .hover(move |style| style.bg(pal_copy.active_bg))
                                    .child(if starred { "★" } else { "☆" })
                                    .on_click({
                                        let bot_id_star = row.bot_id.clone();
                                        let id_star = row.id;
                                        cx.listener(move |this, _ev, _window, _cx| {
                                            this.mark_run_starred(
                                                &bot_id_star,
                                                id_star,
                                                !starred,
                                            );
                                        })
                                    }),
                            );
                        } else if row.starred {
                            card = card.child(
                                div()
                                    .w(px(22.))
                                    .flex()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .text_size(px(15.))
                                    .text_color(pal_copy.amber)
                                    .child("★"),
                            );
                        }
                        out.push(
                            div()
                                .h(px(INBOX_RUN_ROW_H))
                                .w_full()
                                .pb(px(8.))
                                .child(card)
                                .into_any_element(),
                        );
                    }
                }
            }
            out
        },
    )
    .track_scroll(&scroll_handle);

    div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .w_full()
        .h_full()
        .child(vlist)
        .child(Scrollbar::vertical(&scroll_handle))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry(id: i64, finished_at: &str) -> RunEntry {
        RunEntry {
            id,
            bot_id: "b1".into(),
            trigger_type: "manual".into(),
            status: "ok".into(),
            finished_at: finished_at.into(),
            summary: "ok".into(),
            focus_count: 0,
            read: false,
            starred: false,
        }
    }

    #[test]
    fn build_inbox_rows_inserts_day_headers_for_inbox_only() {
        let entries = vec![
            sample_entry(1, "2026-12-18T10:00:00"),
            sample_entry(2, "2026-12-18T09:00:00"),
            sample_entry(3, "2026-12-17T20:00:00"),
        ];
        let inbox_rows = build_inbox_rows(&entries, RunRowsSection::Inbox);
        assert_eq!(inbox_rows.len(), 5);
        assert!(matches!(&inbox_rows[0], RunListRow::DayHeader(d) if d == "2026-12-18"));
        assert!(matches!(&inbox_rows[3], RunListRow::DayHeader(d) if d == "2026-12-17"));

        let hist_rows = build_inbox_rows(&entries, RunRowsSection::History);
        assert_eq!(hist_rows.len(), 3);
        assert!(hist_rows.iter().all(|r| matches!(r, RunListRow::Run { .. })));
    }
}
