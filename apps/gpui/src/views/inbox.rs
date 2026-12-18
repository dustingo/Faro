use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    div, px, size, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::Scrollbar;
use gpui_component::v_virtual_list;

use crate::i18n::{t, t_en, UiLanguage};
use crate::models::*;
use crate::state::AppState;
use crate::theme::{self, Palette};
use crate::ui;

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

pub fn filtered_inbox_entries(app: &AppState) -> Vec<RunEntry> {
    let lang = app.language;
    let alerts: HashSet<i64> =
        collect_attention_items(lang, &app.bots, &app.latest_runs, &app.entries)
            .into_iter()
            .filter_map(|item| {
                item.run_id
                    .or_else(|| app.latest_runs.get(&item.bot_id).map(|r| r.id))
            })
            .collect();
    let filter = app.inbox_filter.min(3);
    app.entries
        .iter()
        .filter(|r| match filter {
            0 => true,
            1 => !r.read,
            2 => is_error_status(&r.status) || alerts.contains(&r.id) || r.focus_count > 0,
            _ => r.starred,
        })
        .cloned()
        .collect()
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
    let filtered = filtered_inbox_entries(app);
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
                    this.inbox_page = 0;
                    this.inbox_selected_index = None;
                    cx.notify();
                })),
        );
    }

    let tools = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .my(px(8.))
        .child(segmented)
        .child(
            div()
                .text_size(px(13.))
                .text_color(pal.ink_muted)
                .child(count_label),
        )
        .child(
            ui::button(
                "inbox-refresh",
                t_en(lang, "刷新", "Refresh"),
                &pal,
                ui::BtnKind::Ghost,
                false,
            )
            .on_click(cx.listener(|this, _ev, _window, _cx| {
                this.bridge.bootstrap();
                this.bridge.refresh_entries();
            })),
        );

    let rows = render_run_rows(app, &filtered, RunRowsSection::Inbox, None, &pal, cx);
    let mut wrap = div()
        .size_full()
        .flex()
        .flex_col()
        .min_h(px(0.))
        .max_w(px(1080.))
        .mx_auto()
        .px(px(32.))
        .pt(px(26.))
        .pb(px(16.))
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
    let lang = app.language;
    if items.is_empty() {
        return div()
            .py(px(40.))
            .w_full()
            .text_center()
            .text_size(px(13.))
            .text_color(pal.ink_muted)
            .child(t_en(
                lang,
                "没有符合条件的运行记录",
                "No matching run records",
            ))
            .into_any_element();
    }
    let rows_data = build_inbox_rows(items, section);
    let item_sizes: Rc<Vec<gpui::Size<gpui::Pixels>>> = Rc::new(
        rows_data
            .iter()
            .map(|r| match r {
                RunListRow::DayHeader(_) => size(px(1080.), px(36.)),
                RunListRow::Run { .. } => size(px(1080.), px(62.)),
            })
            .collect(),
    );
    let names: Rc<HashMap<String, String>> = Rc::new(
        app.bots
            .iter()
            .map(|b| (b.id.clone(), b.name.clone()))
            .collect(),
    );
    let rows_rc = Rc::new(rows_data);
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
                                .h(px(36.))
                                .w_full()
                                .flex()
                                .items_end()
                                .pb(px(6.))
                                .text_size(px(13.))
                                .text_color(pal_copy.ink_secondary)
                                .child(day.clone())
                                .into_any_element(),
                        );
                    }
                    RunListRow::Run { entry: row, run_idx } => {
                        let title = if section == RunRowsSection::History {
                            row.finished_at.get(0..19).unwrap_or("").replace('T', " ")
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
                            trigger_label
                        } else {
                            row.finished_at.get(11..16).unwrap_or("").to_string()
                        };
                        let status_label = run_status_label(lang, &row.status);
                        let status_color =
                            if section == RunRowsSection::History && is_error_status(&row.status) {
                                pal_copy.crit
                            } else {
                                pal_copy.ink_muted
                            };

                        let bot_id = row.bot_id.clone();
                        let run_id = row.id;
                        let run_idx = *run_idx;
                        let is_kb_selected = kb_sel == Some(run_idx);
                        let open_btn = div()
                            .id(SharedString::from(format!(
                                "run-open-{}-{}",
                                row.bot_id, row.id
                            )))
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .cursor_pointer()
                            .when(row.read, |this| this.opacity(0.78))
                            .child(
                                div()
                                    .size(px(7.))
                                    .rounded(px(3.5))
                                    .flex_shrink_0()
                                    .bg(if row.read {
                                        crate::theme::clear()
                                    } else {
                                        pal_copy.ink
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .whitespace_nowrap()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(pal_copy.ink)
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .whitespace_nowrap()
                                            .text_size(px(13.))
                                            .text_color(pal_copy.ink_muted)
                                            .child(excerpt),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .items_end()
                                    .flex_shrink_0()
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .text_color(pal_copy.ink_secondary)
                                            .child(right_label),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(status_color)
                                            .child(status_label),
                                    ),
                            )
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

                        let mut row_el = div()
                            .h(px(62.))
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .px(px(8.))
                            .border_b_1()
                            .border_color(pal_copy.hairline)
                            .when(selected == Some(row.id) || is_kb_selected, |this| {
                                this.bg(pal_copy.hover_bg)
                            })
                            .when(is_kb_selected, |this| {
                                this.border_l_2().border_color(pal_copy.sky)
                            })
                            .hover(move |s| s.bg(pal_copy.hover_bg))
                            .child(open_btn);
                        if section == RunRowsSection::Inbox {
                            let starred = row.starred;
                            row_el = row_el.child(
                                div()
                                    .id(SharedString::from(format!(
                                        "run-star-{}-{}",
                                        row.bot_id, row.id
                                    )))
                                    .size(px(28.))
                                    .rounded(px(7.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .text_size(px(20.))
                                    .text_color(if starred {
                                        pal_copy.amber
                                    } else {
                                        pal_copy.ink_muted
                                    })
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
                            row_el = row_el.child(
                                div()
                                    .px(px(6.))
                                    .text_size(px(16.))
                                    .text_color(pal_copy.amber)
                                    .child("★"),
                            );
                        }
                        out.push(row_el.into_any_element());
                    }
                }
            }
            out
        },
    )
    .track_scroll(&scroll_handle);

    div()
        .relative()
        .flex_1()
        .min_h(px(0.))
        .w_full()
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
            task_version: None,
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
