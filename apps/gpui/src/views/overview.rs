//! Native, static data-visualization overview (KPIs, run trend, status mix, Bot pulse).

use chrono::{Duration, Local, NaiveDate};
use gpui::prelude::*;
use gpui::{
    div, px, relative, AnyElement, Context, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Rgba, SharedString, StatefulInteractiveElement, Styled, Window,
};

use crate::i18n::{t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::state::AppState;
use crate::theme::{self, Palette};
use crate::ui;
use crate::views::rail_width;

const TREND_DAYS: usize = 14;
const BOT_PULSE_RUNS: usize = 12;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DayStats {
    pub ok: usize,
    pub partial: usize,
    pub failed: usize,
    pub other: usize,
}

impl DayStats {
    pub fn total(&self) -> usize {
        self.ok + self.partial + self.failed + self.other
    }

    fn add_status(&mut self, status: &str) {
        match status {
            "ok" => self.ok += 1,
            "partial" => self.partial += 1,
            "failed" => self.failed += 1,
            _ => self.other += 1,
        }
    }

    pub fn from_entries(entries: &[RunEntry]) -> Self {
        let mut stats = Self::default();
        for entry in entries {
            stats.add_status(&entry.status);
        }
        stats
    }

    pub fn success_pct(&self) -> Option<u32> {
        let total = self.total();
        if total == 0 {
            None
        } else {
            Some(((self.ok as f32 / total as f32) * 100.0).round() as u32)
        }
    }
}

/// Buckets entries into the last `days` days ending at `today` (oldest first).
pub fn daily_activity(
    entries: &[RunEntry],
    today: NaiveDate,
    days: usize,
) -> Vec<(NaiveDate, DayStats)> {
    let days = days.max(1);
    let start = today - Duration::days((days - 1) as i64);
    let mut out: Vec<(NaiveDate, DayStats)> = (0..days)
        .map(|idx| (start + Duration::days(idx as i64), DayStats::default()))
        .collect();
    for entry in entries {
        let Some(day_str) = entry.finished_at.get(0..10) else {
            continue;
        };
        let Ok(date) = NaiveDate::parse_from_str(day_str, "%Y-%m-%d") else {
            continue;
        };
        if date < start || date > today {
            continue;
        }
        let idx = (date - start).num_days() as usize;
        if let Some((_, stats)) = out.get_mut(idx) {
            stats.add_status(&entry.status);
        }
    }
    out
}

/// Recent statuses for one Bot, oldest to newest (entries are newest-first).
pub fn bot_recent_statuses(entries: &[RunEntry], bot_id: &str, limit: usize) -> Vec<String> {
    let mut statuses: Vec<String> = entries
        .iter()
        .filter(|entry| entry.bot_id == bot_id)
        .take(limit)
        .map(|entry| entry.status.clone())
        .collect();
    statuses.reverse();
    statuses
}

fn status_colors(status: &str, pal: &Palette) -> (Rgba, Rgba) {
    match status {
        "ok" => (pal.ok, pal.ok_tint),
        "partial" => (pal.amber, pal.amber_tint),
        "skipped" => (pal.ink_muted, pal.pill_bg),
        _ => (pal.crit, pal.crit_tint),
    }
}

fn status_dot_color(status: &str, pal: &Palette) -> Rgba {
    match status {
        "ok" => pal.ok,
        "partial" => pal.amber,
        "skipped" => pal.ink_muted,
        _ => pal.crit,
    }
}

fn short_time(finished_at: &str) -> String {
    finished_at.get(5..16).unwrap_or("").replace('T', " ")
}

struct BotPulse {
    bot: BotRecord,
    running: bool,
    statuses: Vec<String>,
    total_runs: usize,
    success_rate: Option<u32>,
    latest_id: Option<i64>,
    latest_time: Option<String>,
    latest_status: Option<String>,
    latest_focus: i64,
}

fn build_bot_pulses(
    bots: &[BotRecord],
    entries: &[RunEntry],
    running_bots: &std::collections::HashSet<String>,
) -> Vec<BotPulse> {
    let mut pulses: Vec<BotPulse> = bots
        .iter()
        .map(|bot| {
            let bot_entries: Vec<&RunEntry> = entries
                .iter()
                .filter(|entry| entry.bot_id == bot.id)
                .collect();
            let total_runs = bot_entries.len();
            let ok_runs = bot_entries
                .iter()
                .filter(|entry| entry.status == "ok")
                .count();
            let success_rate = if total_runs == 0 {
                None
            } else {
                Some(((ok_runs as f32 / total_runs as f32) * 100.0).round() as u32)
            };
            let statuses = bot_recent_statuses(entries, &bot.id, BOT_PULSE_RUNS);
            let latest = bot_entries.first().copied();
            BotPulse {
                bot: bot.clone(),
                running: running_bots.contains(&bot.id),
                statuses,
                total_runs,
                success_rate,
                latest_id: latest.map(|entry| entry.id),
                latest_time: latest.map(|entry| short_time(&entry.finished_at)),
                latest_status: latest.map(|entry| entry.status.clone()),
                latest_focus: latest.map(|entry| entry.focus_count).unwrap_or(0),
            }
        })
        .collect();
    pulses.sort_by(|a, b| {
        b.running
            .cmp(&a.running)
            .then_with(|| b.bot.enabled.cmp(&a.bot.enabled))
            .then_with(|| b.latest_id.cmp(&a.latest_id))
            .then_with(|| a.bot.name.cmp(&b.bot.name))
    });
    pulses
}

fn kpi_card(
    pal: &Palette,
    icon_name: &'static str,
    fg: Rgba,
    tint: Rgba,
    label: String,
    value: String,
    sub: String,
) -> AnyElement {
    div()
        .flex_1()
        .min_w(px(176.))
        .p(px(14.))
        .rounded(px(14.))
        .border_1()
        .border_color(pal.hairline)
        .bg(pal.well_bg)
        .flex()
        .flex_col()
        .gap(px(9.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .size(px(28.))
                        .rounded(px(9.))
                        .bg(tint)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(icon_name, 14., fg)),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(pal.ink_muted)
                        .child(label),
                ),
        )
        .child(
            div()
                .text_size(px(25.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(pal.ink)
                .line_height(px(29.))
                .child(value),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(pal.ink_muted)
                .line_height(px(16.))
                .child(sub),
        )
        .into_any_element()
}

fn legend_item(pal: &Palette, color: Rgba, label: String) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .child(div().size(px(7.)).rounded(px(3.5)).bg(color))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(pal.ink_muted)
                .child(label),
        )
        .into_any_element()
}

fn status_row(pal: &Palette, color: Rgba, label: String, count: usize, total: usize) -> AnyElement {
    let pct = if total == 0 {
        0.0
    } else {
        count as f32 * 100.0 / total as f32
    };
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().size(px(8.)).rounded(px(4.)).bg(color).flex_shrink_0())
        .child(
            div()
                .flex_1()
                .text_size(px(12.5))
                .text_color(pal.ink_secondary)
                .child(label),
        )
        .child(
            div()
                .font_family(theme::mono_font())
                .text_size(px(11.5))
                .text_color(pal.ink_muted)
                .child(format!("{count} · {pct:.0}%")),
        )
        .into_any_element()
}

fn build_trend_card(
    pal: &Palette,
    lang: UiLanguage,
    days: &[(NaiveDate, DayStats)],
    recent_14: usize,
) -> AnyElement {
    let max_total = days
        .iter()
        .map(|(_, stats)| stats.total())
        .max()
        .unwrap_or(0)
        .max(1) as f32;
    let grid = div()
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .justify_between()
        .children((0..4).map(|_| div().w_full().h(px(1.)).bg(pal.hairline)));
    let bars = div()
        .absolute()
        .inset_0()
        .flex()
        .items_end()
        .gap(px(4.))
        .children(days.iter().enumerate().map(|(idx, (date, stats))| {
            let total = stats.total();
            let bar_h = if total == 0 {
                2.0
            } else {
                ((total as f32 / max_total) * 122.0).max(4.0)
            };
            let seg_h = |count: usize| -> f32 {
                if total == 0 || count == 0 {
                    0.0
                } else {
                    (count as f32 / total as f32) * bar_h
                }
            };
            let tip = if total == 0 {
                format!(
                    "{} · {}",
                    date.format("%m-%d"),
                    t_en(lang, "无运行", "No runs")
                )
            } else if lang == UiLanguage::En {
                format!(
                    "{} · {} ok · {} partial · {} failed",
                    date.format("%m-%d"),
                    stats.ok,
                    stats.partial,
                    stats.failed
                )
            } else {
                format!(
                    "{} · 成功 {} · 部分 {} · 失败 {}",
                    date.format("%m-%d"),
                    stats.ok,
                    stats.partial,
                    stats.failed
                )
            };
            let col = div()
                .id(SharedString::from(format!("overview-day-{idx}")))
                .flex_1()
                .h_full()
                .flex()
                .flex_col()
                .justify_end()
                .items_center()
                .rounded(px(6.))
                .hover(move |style| style.bg(pal.hover_bg))
                .child(
                    div()
                        .w(px(18.))
                        .h(px(bar_h))
                        .rounded(px(4.))
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .when(total == 0, |this| this.bg(pal.hairline))
                        .when(stats.failed > 0, |this| {
                            this.child(
                                div()
                                    .w_full()
                                    .h(px(seg_h(stats.failed)))
                                    .bg(pal.crit),
                            )
                        })
                        .when(stats.partial > 0, |this| {
                            this.child(
                                div()
                                    .w_full()
                                    .h(px(seg_h(stats.partial)))
                                    .bg(pal.amber),
                            )
                        })
                        .when(stats.other > 0, |this| {
                            this.child(
                                div()
                                    .w_full()
                                    .h(px(seg_h(stats.other)))
                                    .bg(pal.ink_muted),
                            )
                        })
                        .when(stats.ok > 0, |this| {
                            this.child(
                                div().w_full().h(px(seg_h(stats.ok))).bg(pal.ok),
                            )
                        }),
                );
            ui::with_tooltip(col, tip)
        }));
    let labels = div().flex().gap(px(4.)).children(days.iter().map(|(date, _)| {
        div()
            .flex_1()
            .flex()
            .justify_center()
            .text_size(px(10.5))
            .text_color(pal.ink_muted)
            .child(date.format("%m/%d").to_string())
    }));
    div()
        .w_full()
        .p(px(16.))
        .rounded(px(14.))
        .border_1()
        .border_color(pal.hairline)
        .bg(pal.well_bg)
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(14.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(pal.ink)
                                .child(t_en(lang, "运行趋势", "Run trend")),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(pal.ink_muted)
                                .child(if lang == UiLanguage::En {
                                    format!("Last 14 days · {recent_14} runs")
                                } else {
                                    format!("近 14 天 · {recent_14} 次运行")
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(legend_item(pal, pal.ok, t_en(lang, "成功", "OK")))
                        .child(legend_item(pal, pal.amber, t_en(lang, "部分", "Partial")))
                        .child(legend_item(pal, pal.crit, t_en(lang, "失败", "Failed"))),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(132.))
                        .child(grid)
                        .child(bars),
                )
                .child(labels),
        )
        .into_any_element()
}

fn build_status_card(pal: &Palette, lang: UiLanguage, totals: &DayStats) -> AnyElement {
    let total = totals.total();
    let mut bar = div()
        .h(px(10.))
        .w_full()
        .rounded(px(5.))
        .bg(pal.hairline)
        .overflow_hidden()
        .flex();
    if total > 0 {
        if totals.ok > 0 {
            bar = bar.child(
                div()
                    .h_full()
                    .w(relative(totals.ok as f32 / total as f32))
                    .bg(pal.ok),
            );
        }
        if totals.partial > 0 {
            bar = bar.child(
                div()
                    .h_full()
                    .w(relative(totals.partial as f32 / total as f32))
                    .bg(pal.amber),
            );
        }
        if totals.failed > 0 {
            bar = bar.child(
                div()
                    .h_full()
                    .w(relative(totals.failed as f32 / total as f32))
                    .bg(pal.crit),
            );
        }
        if totals.other > 0 {
            bar = bar.child(
                div()
                    .h_full()
                    .w(relative(totals.other as f32 / total as f32))
                    .bg(pal.ink_muted),
            );
        }
    }
    let mut rows = div()
        .flex()
        .flex_col()
        .gap(px(7.))
        .child(status_row(
            pal,
            pal.ok,
            t_en(lang, "成功", "Succeeded"),
            totals.ok,
            total,
        ))
        .child(status_row(
            pal,
            pal.amber,
            t_en(lang, "部分完成", "Partial"),
            totals.partial,
            total,
        ))
        .child(status_row(
            pal,
            pal.crit,
            t_en(lang, "失败", "Failed"),
            totals.failed,
            total,
        ));
    if totals.other > 0 {
        rows = rows.child(status_row(
            pal,
            pal.ink_muted,
            t_en(lang, "其他", "Other"),
            totals.other,
            total,
        ));
    }
    div()
        .w_full()
        .p(px(16.))
        .rounded(px(14.))
        .border_1()
        .border_color(pal.hairline)
        .bg(pal.well_bg)
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(14.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.ink)
                        .child(t_en(lang, "状态分布", "Status mix")),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(pal.ink_muted)
                        .child(if lang == UiLanguage::En {
                            format!("{total} runs total")
                        } else {
                            format!("全部 {total} 次运行")
                        }),
                ),
        )
        .child(bar)
        .child(rows)
        .into_any_element()
}

fn render_bot_card(
    pulse: &BotPulse,
    pal: &Palette,
    lang: UiLanguage,
    width: f32,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let (pill_label, pill_fg, pill_bg) = if pulse.running {
        (t_en(lang, "运行中", "Running"), pal.sky, pal.sky_tint)
    } else if !pulse.bot.enabled {
        (t_en(lang, "已暂停", "Paused"), pal.ink_muted, pal.pill_bg)
    } else if let Some(status) = pulse.latest_status.as_deref() {
        let (fg, bg) = status_colors(status, pal);
        (run_status_label(lang, status), fg, bg)
    } else {
        (t_en(lang, "待运行", "Idle"), pal.ink_muted, pal.pill_bg)
    };
    let subtitle = if let Some(time) = &pulse.latest_time {
        if lang == UiLanguage::En {
            format!("Last run {time}")
        } else {
            format!("最近运行 {time}")
        }
    } else {
        t_en(lang, "尚未运行", "No runs yet")
    };
    let mut dots = div().flex().items_center().gap(px(4.)).h(px(12.));
    for _ in 0..BOT_PULSE_RUNS.saturating_sub(pulse.statuses.len()) {
        dots = dots.child(div().size(px(10.)).rounded(px(3.)).bg(pal.pill_bg));
    }
    for status in &pulse.statuses {
        dots = dots.child(
            div()
                .size(px(10.))
                .rounded(px(3.))
                .bg(status_dot_color(status, pal)),
        );
    }
    let stats_text = if let Some(rate) = pulse.success_rate {
        if lang == UiLanguage::En {
            format!(
                "Last {} · {}% ok · {} total",
                pulse.statuses.len(),
                rate,
                pulse.total_runs
            )
        } else {
            format!(
                "近 {} 次 · 成功率 {}% · 共 {} 次",
                pulse.statuses.len(),
                rate,
                pulse.total_runs
            )
        }
    } else {
        t_en(lang, "暂无运行记录", "No runs yet")
    };
    let footer_right = if pulse.latest_focus > 0 {
        Some(
            div()
                .px(px(6.))
                .py(px(1.))
                .rounded(px(6.))
                .bg(pal.amber_tint)
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(pal.amber)
                .child(if lang == UiLanguage::En {
                    format!("{} flagged", pulse.latest_focus)
                } else {
                    format!("{} 项关注", pulse.latest_focus)
                })
                .into_any_element(),
        )
    } else {
        None
    };
    let avatar_id = if pulse.bot.config.avatar.is_empty() {
        None
    } else {
        Some(pulse.bot.config.avatar.as_str())
    };
    let bot_id = pulse.bot.id.clone();
    div()
        .id(SharedString::from(format!("overview-bot-{}", pulse.bot.id)))
        .w(px(width))
        .p(px(14.))
        .rounded(px(14.))
        .border_1()
        .border_color(pal.hairline)
        .bg(pal.well_bg)
        .flex()
        .flex_col()
        .gap(px(12.))
        .cursor_pointer()
        .when(!pulse.bot.enabled && !pulse.running, |this| this.opacity(0.82))
        .hover(move |style| style.bg(pal.hover_bg).border_color(pal.hairline_strong))
        .on_click(cx.listener(move |this, _ev, _window, cx| {
            this.show_bot(&bot_id, None, cx);
        }))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(ui::avatar(avatar_id, 36.))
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
                                .text_color(pal.ink)
                                .child(pulse.bot.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(pal.ink_muted)
                                .child(subtitle),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(7.))
                        .bg(pill_bg)
                        .flex_shrink_0()
                        .when(pulse.running, |this| {
                            this.child(div().size(px(6.)).rounded(px(3.)).bg(pill_fg))
                        })
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(pill_fg)
                                .child(pill_label),
                        ),
                ),
        )
        .child(dots)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(pal.ink_muted)
                        .child(stats_text),
                )
                .when_some(footer_right, |this, el| this.child(el)),
        )
        .into_any_element()
}

pub fn render_overview(
    app: &mut AppState,
    window: &mut Window,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let pal = *theme::palette(app.theme);
    let lang = app.language;
    let vw = window.viewport_size().width.as_f32();
    let available = (vw - rail_width(vw)).max(320.0);
    let inner_w = (available.min(1080.0) - 64.0).max(240.0);

    let attention = collect_attention_items(lang, &app.bots, &app.latest_runs, &app.entries);
    let today = Local::now().date_naive();
    let days = daily_activity(&app.entries, today, TREND_DAYS);
    let totals = DayStats::from_entries(&app.entries);
    let recent_14: usize = days.iter().map(|(_, day)| day.total()).sum();
    let unread = app.entries.iter().filter(|entry| !entry.read).count();
    let enabled_bots = app.bots.iter().filter(|bot| bot.enabled).count();
    let running_count = app.running_bots.len();
    let active_schedules = app.schedules.iter().filter(|schedule| schedule.enabled).count();
    let total = totals.total();

    let refresh = ui::button(
        "overview-refresh",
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
    }));
    let header = div()
        .flex()
        .items_end()
        .justify_between()
        .gap(px(12.))
        .mb(px(16.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(22.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.ink)
                        .child(t_en(lang, "运行脉搏", "Run pulse")),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(pal.ink_muted)
                        .child(t_en(
                            lang,
                            "最近 14 天运行趋势、状态分布与 Bot 健康度",
                            "14-day trends, status mix, and Bot health",
                        )),
                ),
        )
        .child(refresh);

    let mut page = div()
        .w_full()
        .max_w(px(1080.))
        .mx_auto()
        .px(px(32.))
        .pt(px(22.))
        .pb(px(30.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(header);

    if total == 0 && app.bots.is_empty() {
        let create = ui::button(
            "overview-create-bot",
            t_en(lang, "新建第一个 Bot", "Create first Bot"),
            &pal,
            ui::BtnKind::Primary,
            false,
        )
        .h(px(36.))
        .px(px(14.))
        .on_click(cx.listener(|this, _ev, _window, cx| {
            this.open_create_bot_modal_request(cx);
        }));
        return page
            .child(
                div()
                    .w_full()
                    .mt(px(12.))
                    .p(px(40.))
                    .rounded(px(18.))
                    .border_1()
                    .border_color(pal.hairline)
                    .bg(pal.well_bg)
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .size(px(52.))
                            .rounded(px(16.))
                            .bg(pal.sky_tint)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon("barChart", 24., pal.sky)),
                    )
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.ink)
                            .child(t_en(lang, "让自动化开始运转", "Put your automations to work")),
                    )
                    .child(
                        div()
                            .max_w(px(360.))
                            .text_center()
                            .text_size(px(13.))
                            .line_height(px(20.))
                            .text_color(pal.ink_muted)
                            .child(t_en(
                                lang,
                                "创建第一个 Bot 后，这里会出现运行趋势、状态分布和每个 Bot 的健康度。",
                                "Create your first Bot and run trends, status mix, and per-Bot health will appear here.",
                            )),
                    )
                    .child(div().mt(px(4.)).child(create)),
            )
            .into_any_element();
    }

    let success_value = totals
        .success_pct()
        .map(|pct| format!("{pct}%"))
        .unwrap_or_else(|| "—".to_string());
    let kpis = div()
        .flex()
        .flex_wrap()
        .gap(px(12.))
        .w_full()
        .child(kpi_card(
            &pal,
            "activity",
            pal.sky,
            pal.sky_tint,
            t_en(lang, "运行总数", "Total runs"),
            total.to_string(),
            if lang == UiLanguage::En {
                format!("{recent_14} in the last 14 days")
            } else {
                format!("近 14 天 {recent_14} 次")
            },
        ))
        .child(kpi_card(
            &pal,
            "shield",
            pal.ok,
            pal.ok_tint,
            t_en(lang, "成功率", "Success rate"),
            success_value,
            if lang == UiLanguage::En {
                format!(
                    "{} ok · {} issues",
                    totals.ok,
                    totals.partial + totals.failed
                )
            } else {
                format!(
                    "成功 {} · 异常 {}",
                    totals.ok,
                    totals.partial + totals.failed
                )
            },
        ))
        .child(kpi_card(
            &pal,
            "alertTriangle",
            pal.amber,
            pal.amber_tint,
            t_en(lang, "待关注", "Needs attention"),
            attention.len().to_string(),
            if lang == UiLanguage::En {
                format!("{unread} unread")
            } else {
                format!("未读 {unread} 条")
            },
        ))
        .child(kpi_card(
            &pal,
            "spark",
            pal.ink_secondary,
            pal.pill_bg,
            t_en(lang, "在岗 Bot", "Active Bots"),
            format!("{enabled_bots}/{}", app.bots.len()),
            if lang == UiLanguage::En {
                format!("{running_count} running · {active_schedules} schedules")
            } else {
                format!("运行中 {running_count} · 计划 {active_schedules}")
            },
        ));

    let trend_el = build_trend_card(&pal, lang, &days, recent_14);
    let status_el = build_status_card(&pal, lang, &totals);
    let charts_row = if inner_w < 760.0 {
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .w_full()
            .child(trend_el)
            .child(status_el)
    } else {
        div()
            .flex()
            .gap(px(12.))
            .w_full()
            .child(div().flex_1().min_w(px(0.)).child(trend_el))
            .child(div().w(px(300.)).flex_shrink_0().child(status_el))
    };

    let pulses = build_bot_pulses(&app.bots, &app.entries, &app.running_bots);
    let gap = 12.0_f32;
    let cols = if inner_w >= 920.0 {
        3.0
    } else if inner_w >= 600.0 {
        2.0
    } else {
        1.0
    };
    let card_w = ((inner_w - gap * (cols - 1.0)) / cols).floor().max(220.0);
    let mut cards = div().flex().flex_wrap().gap(px(gap)).w_full();
    if pulses.is_empty() {
        cards = cards.child(
            div()
                .w_full()
                .py(px(24.))
                .text_center()
                .text_size(px(13.))
                .text_color(pal.ink_muted)
                .child(t_en(lang, "还没有 Bot", "No Bots yet")),
        );
    } else {
        for pulse in &pulses {
            cards = cards.child(render_bot_card(pulse, &pal, lang, card_w, cx));
        }
    }
    let bot_section = div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .w_full()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(14.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.ink)
                        .child(t_en(lang, "Bot 脉搏", "Bot pulse")),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(pal.ink_muted)
                        .child(t_en(
                            lang,
                            "最近 12 次运行状态 · 点击卡片查看详情",
                            "Last 12 run statuses · click a card for details",
                        )),
                ),
        )
        .child(cards);

    page = page.child(kpis).child(charts_row).child(bot_section);
    page.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: i64, bot_id: &str, finished_at: &str, status: &str) -> RunEntry {
        RunEntry {
            id,
            bot_id: bot_id.into(),
            trigger_type: "schedule".into(),
            status: status.into(),
            finished_at: finished_at.into(),
            summary: "summary".into(),
            focus_count: 0,
            read: false,
            starred: false,
        }
    }

    #[test]
    fn daily_activity_buckets_by_day_and_drops_out_of_window() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
        let entries = vec![
            entry(1, "b1", "2026-12-18T10:00:00", "ok"),
            entry(2, "b1", "2026-12-18T09:00:00", "failed"),
            entry(3, "b1", "2026-12-17T09:00:00", "partial"),
            entry(4, "b1", "2026-12-04T09:00:00", "ok"),
            entry(5, "b1", "2026-12-19T09:00:00", "ok"),
        ];
        let days = daily_activity(&entries, today, TREND_DAYS);
        assert_eq!(days.len(), TREND_DAYS);
        assert_eq!(days.last().unwrap().0, today);
        let (_, d18) = days.last().unwrap();
        assert_eq!((d18.ok, d18.failed, d18.total()), (1, 1, 2));
        let (_, d17) = &days[days.len() - 2];
        assert_eq!((d17.partial, d17.total()), (1, 1));
        let total: usize = days.iter().map(|(_, day)| day.total()).sum();
        assert_eq!(total, 3);
    }

    #[test]
    fn bot_recent_statuses_returns_chronological_window() {
        let entries = vec![
            entry(5, "b1", "2026-12-18T10:00:00", "ok"),
            entry(4, "b1", "2026-12-17T10:00:00", "failed"),
            entry(3, "b2", "2026-12-16T10:00:00", "ok"),
            entry(2, "b1", "2026-12-15T10:00:00", "partial"),
            entry(1, "b1", "2026-12-14T10:00:00", "ok"),
        ];
        let statuses = bot_recent_statuses(&entries, "b1", 2);
        assert_eq!(statuses, vec!["failed".to_string(), "ok".to_string()]);
    }

    #[test]
    fn success_pct_handles_empty_and_mixed_statuses() {
        assert_eq!(DayStats::default().success_pct(), None);
        let stats = DayStats {
            ok: 3,
            partial: 1,
            failed: 0,
            other: 0,
        };
        assert_eq!(stats.success_pct(), Some(75));
    }
}
