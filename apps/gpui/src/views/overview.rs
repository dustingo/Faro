use std::collections::HashMap;
use std::rc::Rc;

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
pub struct DayStats { pub ok: usize, pub partial: usize, pub failed: usize, pub other: usize }

impl DayStats {
    pub fn total(&self) -> usize { self.ok + self.partial + self.failed + self.other }
    fn add_status(&mut self, status: &str) {
        match status { "ok" => self.ok += 1, "partial" => self.partial += 1, "failed" => self.failed += 1, _ => self.other += 1 }
    }
    pub fn from_entries(entries: &[RunEntry]) -> Self {
        let mut s = Self::default();
        for e in entries { s.add_status(&e.status); }
        s
    }
    pub fn success_pct(&self) -> Option<u32> {
        let decisive = self.ok + self.partial + self.failed;
        (decisive > 0).then(|| ((self.ok as f32 / decisive as f32) * 100.0).round() as u32)
    }
}

pub fn count_active_schedules(schedules: &[ScheduleRecord], bots: &[BotRecord]) -> usize {
    schedules.iter().filter(|s| {
        s.enabled && !s.next_run_at.is_empty() && s.bot_ids.iter().any(|bid| bots.iter().any(|b| &b.id == bid && b.enabled))
    }).count()
}

pub fn daily_activity(entries: &[RunEntry], today: NaiveDate, days: usize) -> Vec<(NaiveDate, DayStats)> {
    let days = days.max(1);
    let start = today - Duration::days((days - 1) as i64);
    let mut out: Vec<_> = (0..days).map(|i| (start + Duration::days(i as i64), DayStats::default())).collect();
    for e in entries {
        let Some(Ok(d)) = e.finished_at.get(0..10).map(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d")) else { continue };
        if d >= start && d <= today { out[(d - start).num_days() as usize].1.add_status(&e.status); }
    }
    out
}

#[cfg(test)]
pub fn bot_recent_statuses(entries: &[RunEntry], bot_id: &str, limit: usize) -> Vec<String> {
    let mut out: Vec<_> = entries.iter().filter(|e| e.bot_id == bot_id).take(limit).map(|e| e.status.clone()).collect();
    out.reverse(); out
}

fn status_colors(status: &str, pal: &Palette) -> (Rgba, Rgba) {
    match status {
        "ok" => (pal.ok, pal.ok_tint), "partial" => (pal.amber, pal.amber_tint),
        "skipped" => (pal.ink_muted, pal.pill_bg), _ => (pal.crit, pal.crit_tint),
    }
}
fn short_time(s: &str) -> String { s.get(5..16).unwrap_or("").replace('T', " ") }
fn rate_pct(ok: usize, partial: usize, failed: usize) -> Option<u32> {
    let d = ok + partial + failed;
    (d > 0).then(|| ((ok as f32 / d as f32) * 100.0).round() as u32)
}

struct BotPulse {
    bot: BotRecord, running: bool, statuses: Vec<String>, total_runs: usize,
    success_rate: Option<u32>, latest_id: Option<i64>, latest_time: Option<String>,
    latest_status: Option<String>, latest_focus: i64,
}

pub struct OverviewDerived {
    attention_len: usize, days: Vec<(NaiveDate, DayStats)>, totals: DayStats, recent_14: usize,
    unread: usize, enabled_bots: usize, running_count: usize, active_schedules: usize, pulses: Vec<BotPulse>,
}

pub struct OverviewCache { rev: u64, lang: UiLanguage, today: NaiveDate, derived: Rc<OverviewDerived> }

fn sort_pulses(pulses: &mut [BotPulse]) {
    pulses.sort_by(|a, b| b.running.cmp(&a.running).then_with(|| b.bot.enabled.cmp(&a.bot.enabled))
        .then_with(|| b.latest_id.cmp(&a.latest_id)).then_with(|| a.bot.name.cmp(&b.bot.name)));
}

fn build_bot_pulses_from_stats(
    bots: &[BotRecord], by_bot: &HashMap<String, faro_core::db::BotOverviewStats>, running_bots: &std::collections::HashSet<String>,
) -> Vec<BotPulse> {
    let mut pulses: Vec<_> = bots.iter().map(|bot| {
        let a = by_bot.get(&bot.id);
        BotPulse {
            bot: bot.clone(), running: running_bots.contains(&bot.id),
            statuses: a.map(|a| a.recent_statuses.clone()).unwrap_or_default(),
            total_runs: a.map(|a| a.total_runs).unwrap_or(0),
            success_rate: a.and_then(|a| rate_pct(a.ok_runs, a.partial_runs, a.failed_runs)),
            latest_id: a.and_then(|a| a.latest_id),
            latest_time: a.and_then(|a| a.latest_finished_at.as_deref()).map(short_time),
            latest_status: a.and_then(|a| a.latest_status.clone()),
            latest_focus: a.map(|a| a.latest_focus_count).unwrap_or(0),
        }
    }).collect();
    sort_pulses(&mut pulses); pulses
}

fn build_bot_pulses(bots: &[BotRecord], entries: &[RunEntry], running_bots: &std::collections::HashSet<String>) -> Vec<BotPulse> {
    #[derive(Default)]
    struct Acc<'a> { total: usize, ok: usize, partial: usize, failed: usize, recent: Vec<&'a str>, latest: Option<&'a RunEntry> }
    let mut map: HashMap<&str, Acc<'_>> = HashMap::with_capacity(bots.len());
    for e in entries {
        let a = map.entry(e.bot_id.as_str()).or_default();
        a.total += 1;
        match e.status.as_str() { "ok" => a.ok += 1, "partial" => a.partial += 1, "failed" => a.failed += 1, _ => {} }
        if a.latest.is_none() { a.latest = Some(e); }
        if a.recent.len() < BOT_PULSE_RUNS { a.recent.push(&e.status); }
    }
    let mut pulses: Vec<_> = bots.iter().map(|bot| {
        let a = map.get(bot.id.as_str());
        let latest = a.and_then(|a| a.latest);
        BotPulse {
            bot: bot.clone(), running: running_bots.contains(&bot.id),
            statuses: a.map(|a| a.recent.iter().rev().map(|s| (*s).to_string()).collect()).unwrap_or_default(),
            total_runs: a.map(|a| a.total).unwrap_or(0),
            success_rate: a.and_then(|a| rate_pct(a.ok, a.partial, a.failed)),
            latest_id: latest.map(|e| e.id), latest_time: latest.map(|e| short_time(&e.finished_at)),
            latest_status: latest.map(|e| e.status.clone()), latest_focus: latest.map(|e| e.focus_count).unwrap_or(0),
        }
    }).collect();
    sort_pulses(&mut pulses); pulses
}

fn overview_derived(app: &mut AppState) -> Rc<OverviewDerived> {
    let today = Local::now().date_naive();
    if let Some(c) = &app.overview_cache {
        if c.rev == app.data_rev && c.lang == app.language && c.today == today { return c.derived.clone(); }
    }
    let attention_len = app.attention_items().len();
    let (days, totals, unread, pulses) = if let Some(stats) = &app.overview_stats {
        let start = today - Duration::days((TREND_DAYS - 1) as i64);
        let dm: HashMap<&str, _> = stats.daily.iter().map(|(d, c)| (d.as_str(), *c)).collect();
        let days = (0..TREND_DAYS).map(|i| {
            let d = start + Duration::days(i as i64);
            let c = dm.get(d.format("%Y-%m-%d").to_string().as_str()).copied().unwrap_or_default();
            (d, DayStats { ok: c.ok, partial: c.partial, failed: c.failed, other: c.other })
        }).collect();
        let t = stats.totals;
        (days, DayStats { ok: t.ok, partial: t.partial, failed: t.failed, other: t.other }, stats.unread,
            build_bot_pulses_from_stats(&app.bots, &stats.by_bot, &app.running_bots))
    } else {
        (daily_activity(&app.entries, today, TREND_DAYS), DayStats::from_entries(&app.entries),
            app.entries.iter().filter(|e| !e.read).count(), build_bot_pulses(&app.bots, &app.entries, &app.running_bots))
    };
    let derived = Rc::new(OverviewDerived {
        attention_len, recent_14: days.iter().map(|(_, d)| d.total()).sum(), days, totals, unread,
        enabled_bots: app.bots.iter().filter(|b| b.enabled).count(),
        running_count: app.running_bots.len(),
        active_schedules: count_active_schedules(&app.schedules, &app.bots), pulses,
    });
    app.overview_cache = Some(OverviewCache { rev: app.data_rev, lang: app.language, today, derived: derived.clone() });
    derived
}

fn kpi_card(pal: &Palette, icon: &'static str, fg: Rgba, tint: Rgba, label: String, value: String, sub: String) -> AnyElement {
    ui::vstack(9.).flex_1().min_w(px(176.)).p(px(14.)).rounded(px(14.)).border_1().border_color(pal.hairline).bg(pal.well_bg)
        .child(ui::hstack(8.)
            .child(div().size(px(28.)).rounded(px(9.)).bg(tint).flex().items_center().justify_center().child(icons::icon(icon, 14., fg)))
            .child(div().text_size(px(12.5)).text_color(pal.ink_muted).child(label)))
        .child(div().text_size(px(25.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).line_height(px(29.)).child(value))
        .child(div().text_size(px(11.5)).text_color(pal.ink_muted).line_height(px(16.)).child(sub))
        .into_any_element()
}

fn legend_item(pal: &Palette, color: Rgba, label: String) -> AnyElement {
    ui::hstack(5.).child(ui::status_dot(7., color)).child(div().text_size(px(11.5)).text_color(pal.ink_muted).child(label)).into_any_element()
}

fn status_row(pal: &Palette, color: Rgba, label: String, count: usize, total: usize) -> AnyElement {
    let pct = if total == 0 { 0.0 } else { count as f32 * 100.0 / total as f32 };
    ui::hstack(8.).child(ui::status_dot(8., color))
        .child(div().flex_1().text_size(px(12.5)).text_color(pal.ink_secondary).child(label))
        .child(div().font_family(theme::mono_font()).text_size(px(11.5)).text_color(pal.ink_muted).child(format!("{count} · {pct:.0}%")))
        .into_any_element()
}

fn build_trend_card(pal: &Palette, lang: UiLanguage, days: &[(NaiveDate, DayStats)], recent_14: usize) -> gpui::Div {
    let max_t = days.iter().map(|(_, s)| s.total()).max().unwrap_or(0).max(1) as f32;
    let grid = ui::vstack(0.).absolute().inset_0().justify_between().children((0..4).map(|_| div().w_full().h(px(1.)).bg(pal.hairline)));
    let bars = div().absolute().inset_0().flex().items_end().gap(px(4.)).children(days.iter().enumerate().map(|(i, (d, s))| {
        let total = s.total();
        let bar_h = if total == 0 { 2.0 } else { ((total as f32 / max_t) * 122.0).max(4.0) };
        let seg = |c: usize| (total > 0 && c > 0).then(|| div().w_full().h(px((c as f32 / total as f32) * bar_h)));
        let tip = if total == 0 { format!("{} · {}", d.format("%m-%d"), t_en(lang, "无运行", "No runs")) }
            else if lang == UiLanguage::En { format!("{} · {} ok · {} partial · {} failed{}", d.format("%m-%d"), s.ok, s.partial, s.failed, if s.other > 0 { format!(" · {} other", s.other) } else { String::new() }) }
            else { format!("{} · 成功 {} · 部分 {} · 失败 {}{}", d.format("%m-%d"), s.ok, s.partial, s.failed, if s.other > 0 { format!(" · 其他 {}", s.other) } else { String::new() }) };
        let mut stack = ui::vstack(0.).w(px(18.)).h(px(bar_h)).rounded(px(4.)).overflow_hidden().justify_end().when(total == 0, |el| el.bg(pal.hairline));
        for (c, col) in [(s.failed, pal.crit), (s.partial, pal.amber), (s.other, pal.ink_muted), (s.ok, pal.ok)] {
            if let Some(el) = seg(c) { stack = stack.child(el.bg(col)); }
        }
        ui::with_tooltip(ui::vstack(0.).id(SharedString::from(format!("overview-day-{i}"))).flex_1().h_full().justify_end().items_center().rounded(px(6.)).hover(move |st| st.bg(pal.hover_bg)).child(stack), tip)
    }));
    let labels = div().flex().gap(px(4.)).children(days.iter().map(|(d, _)| div().flex_1().flex().justify_center().text_size(px(10.5)).text_color(pal.ink_muted).child(d.format("%m/%d").to_string())));
    ui::vstack(14.).p(px(16.)).rounded(px(14.)).border_1().border_color(pal.hairline).bg(pal.well_bg).justify_between()
        .child(ui::row_between(8.)
            .child(ui::vstack(2.)
                .child(div().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(t_en(lang, "运行趋势", "Run trend")))
                .child(div().text_size(px(11.5)).text_color(pal.ink_muted).child(if lang == UiLanguage::En { format!("Last 14 days · {recent_14} runs") } else { format!("近 14 天 · {recent_14} 次运行") })))
            .child(ui::hstack(10.)
                .child(legend_item(pal, pal.ok, t_en(lang, "成功", "OK")))
                .child(legend_item(pal, pal.amber, t_en(lang, "部分", "Partial")))
                .child(legend_item(pal, pal.crit, t_en(lang, "失败", "Failed")))
                .when(days.iter().any(|(_, d)| d.other > 0), |el| el.child(legend_item(pal, pal.ink_muted, t_en(lang, "其他", "Other"))))))
        .child(ui::vstack(6.).child(div().relative().w_full().h(px(132.)).child(grid).child(bars)).child(labels))
}

fn build_status_card(pal: &Palette, lang: UiLanguage, totals: &DayStats, recent_14: usize) -> gpui::Div {
    let total = totals.total();
    let mut bar = div().h(px(10.)).w_full().rounded(px(5.)).bg(pal.hairline).overflow_hidden().flex();
    let mut rows = ui::vstack(9.);
    for (c, col, zh, en) in [(totals.ok, pal.ok, "成功", "Succeeded"), (totals.partial, pal.amber, "部分完成", "Partial"), (totals.failed, pal.crit, "失败", "Failed"), (totals.other, pal.ink_muted, "其他", "Other")] {
        if c > 0 && total > 0 { bar = bar.child(div().h_full().w(relative(c as f32 / total as f32)).bg(col)); }
        if en != "Other" || c > 0 { rows = rows.child(status_row(pal, col, t_en(lang, zh, en), c, total)); }
    }
    let share = if total == 0 { "—".into() } else { format!("{recent_14}/{total} · {:.0}%", (recent_14.min(total) as f32 * 100.0 / total as f32).round()) };
    ui::vstack(14.).p(px(16.)).rounded(px(14.)).border_1().border_color(pal.hairline).bg(pal.well_bg).justify_between()
        .child(ui::vstack(14.)
            .child(ui::vstack(2.)
                .child(div().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(t_en(lang, "状态分布", "Status mix")))
                .child(div().text_size(px(11.5)).text_color(pal.ink_muted).child(if lang == UiLanguage::En { format!("{total} runs total") } else { format!("全部 {total} 次运行") })))
            .child(bar).child(rows))
        .child(ui::row_between(8.).pt(px(10.)).border_t_1().border_color(pal.hairline)
            .child(div().text_size(px(11.5)).text_color(pal.ink_muted).child(t_en(lang, "近 14 天占比", "Last 14d share")))
            .child(div().font_family(theme::mono_font()).text_size(px(11.5)).text_color(pal.ink_secondary).child(share)))
}

fn render_bot_card(pulse: &BotPulse, pal: &Palette, lang: UiLanguage, width: f32, cx: &mut Context<AppState>) -> AnyElement {
    let (pill_label, pill_fg, pill_bg) = if pulse.running { (t_en(lang, "运行中", "Running"), pal.sky, pal.sky_tint) }
        else if !pulse.bot.enabled { (t_en(lang, "已暂停", "Paused"), pal.ink_muted, pal.pill_bg) }
        else if let Some(s) = pulse.latest_status.as_deref() { let (fg, bg) = status_colors(s, pal); (run_status_label(lang, s), fg, bg) }
        else { (t_en(lang, "待运行", "Idle"), pal.ink_muted, pal.pill_bg) };
    let subtitle = pulse.latest_time.as_ref().map(|t| if lang == UiLanguage::En { format!("Last run {t}") } else { format!("最近运行 {t}") }).unwrap_or_else(|| t_en(lang, "尚未运行", "No runs yet"));
    let mut dots = ui::hstack(4.).h(px(12.));
    for _ in 0..BOT_PULSE_RUNS.saturating_sub(pulse.statuses.len()) { dots = dots.child(div().size(px(10.)).rounded(px(3.)).bg(pal.pill_bg)); }
    for s in &pulse.statuses { dots = dots.child(div().size(px(10.)).rounded(px(3.)).bg(status_colors(s, pal).0)); }
    let stats_text = if pulse.total_runs == 0 { t_en(lang, "暂无运行记录", "No runs yet") }
        else if let Some(r) = pulse.success_rate { if lang == UiLanguage::En { format!("{} total · {r}% ok", pulse.total_runs) } else { format!("累计 {} 次 · 成功率 {r}%", pulse.total_runs) } }
        else if lang == UiLanguage::En { format!("{} total", pulse.total_runs) } else { format!("累计 {} 次", pulse.total_runs) };
    let focus_badge = (pulse.latest_focus > 0).then(|| ui::badge_pill(if lang == UiLanguage::En { format!("{} flagged", pulse.latest_focus) } else { format!("{} 项关注", pulse.latest_focus) }, pal.amber_tint, pal.amber).text_size(px(11.)));
    let bid = pulse.bot.id.clone();
    ui::vstack(12.).id(SharedString::from(format!("overview-bot-{bid}"))).w(px(width)).p(px(14.)).rounded(px(14.))
        .border_1().border_color(pal.hairline).bg(pal.well_bg).cursor_pointer()
        .when(!pulse.bot.enabled && !pulse.running, |el| el.opacity(0.82))
        .hover(move |s| s.bg(pal.hover_bg).border_color(pal.hairline_strong))
        .on_click(cx.listener(move |this, _, _, cx| this.show_bot(&bid, None, cx)))
        .child(ui::hstack(10.)
            .child(ui::avatar((!pulse.bot.config.avatar.is_empty()).then_some(pulse.bot.config.avatar.as_str()), 36.))
            .child(ui::vstack(2.).flex_1().min_w(px(0.))
                .child(div().truncate().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(pulse.bot.name.clone()))
                .child(div().text_size(px(11.5)).text_color(pal.ink_muted).child(subtitle)))
            .child(ui::hstack(5.).px(px(8.)).py(px(3.)).rounded(px(7.)).bg(pill_bg).flex_shrink_0()
                .when(pulse.running, |el| el.child(ui::status_dot(6., pill_fg)))
                .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(pill_fg).child(pill_label))))
        .child(dots)
        .child(ui::row_between(8.).child(div().text_size(px(11.5)).text_color(pal.ink_muted).child(stats_text)).when_some(focus_badge, |el, b| el.child(b)))
        .into_any_element()
}

pub fn render_overview(app: &mut AppState, window: &mut Window, cx: &mut Context<AppState>) -> AnyElement {
    let (pal, lang, vw) = (*theme::palette(app.theme), app.language, window.viewport_size().width.as_f32());
    let inner_w = ((vw - rail_width(vw)).clamp(320.0, 1080.0) - 64.0).max(240.0);
    let today_str = Local::now().date_naive().format("%Y-%m-%d").to_string();
    if app.overview_stats.as_ref().is_some_and(|s| s.today != today_str) && app.overview_refresh_requested_day.as_deref() != Some(today_str.as_str()) {
        app.overview_refresh_requested_day = Some(today_str); app.bridge.refresh_entries();
    }
    let data = overview_derived(app);
    let (totals, recent_14, total) = (data.totals, data.recent_14, data.totals.total());
    let header = ui::row_between(12.).items_end().mb(px(16.))
        .child(ui::vstack(3.)
            .child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(t_en(lang, "运行脉搏", "Run pulse")))
            .child(div().text_size(px(13.)).text_color(pal.ink_muted).child(t_en(lang, "最近 14 天运行趋势、状态分布与 Bot 健康度", "14-day trends, status mix, and Bot health"))))
        .child(ui::button("overview-refresh", t_en(lang, "刷新", "Refresh"), &pal, ui::BtnKind::Ghost, false).h(px(30.)).px(px(10.))
            .on_click(cx.listener(|this, _, _, _| this.bridge.bootstrap())));
    let page = ui::vstack(16.).w_full().max_w(px(1080.)).mx_auto().px(px(32.)).pt(px(22.)).pb(px(30.)).child(header);
    if total == 0 && app.bots.is_empty() {
        return page.child(ui::vstack(10.).w_full().mt(px(12.)).p(px(40.)).rounded(px(18.)).border_1().border_color(pal.hairline).bg(pal.well_bg).items_center()
            .child(div().size(px(52.)).rounded(px(16.)).bg(pal.sky_tint).flex().items_center().justify_center().child(icons::icon("barChart", 24., pal.sky)))
            .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(t_en(lang, "让自动化开始运转", "Put your automations to work")))
            .child(div().max_w(px(360.)).text_center().text_size(px(13.)).line_height(px(20.)).text_color(pal.ink_muted)
                .child(t_en(lang, "创建第一个 Bot 后，这里会出现运行趋势、状态分布和每个 Bot 的健康度。", "Create your first Bot and run trends, status mix, and per-Bot health will appear here.")))
            .child(ui::button("overview-create-bot", t_en(lang, "新建第一个 Bot", "Create first Bot"), &pal, ui::BtnKind::Primary, false).h(px(36.)).px(px(14.)).mt(px(4.))
                .on_click(cx.listener(|this, _, _, cx| this.open_create_bot_modal_request(cx))))).into_any_element();
    }
    let success_val = totals.success_pct().map(|p| format!("{p}%")).unwrap_or_else(|| "—".into());
    let kpis = div().flex().flex_wrap().gap(px(12.)).w_full()
        .child(kpi_card(&pal, "activity", pal.sky, pal.sky_tint, t_en(lang, "运行总数", "Total runs"), total.to_string(),
            if lang == UiLanguage::En { format!("{recent_14} in the last 14 days") } else { format!("近 14 天 {recent_14} 次") }))
        .child(kpi_card(&pal, "shield", pal.ok, pal.ok_tint, t_en(lang, "成功率", "Success rate"), success_val,
            if lang == UiLanguage::En { format!("{} ok · {} issues", totals.ok, totals.partial + totals.failed) } else { format!("成功 {} · 异常 {}", totals.ok, totals.partial + totals.failed) }))
        .child(kpi_card(&pal, "alertTriangle", pal.amber, pal.amber_tint, t_en(lang, "待关注", "Needs attention"), data.attention_len.to_string(),
            if lang == UiLanguage::En { format!("{} unread", data.unread) } else { format!("未读 {} 条", data.unread) }))
        .child(kpi_card(&pal, "spark", pal.ink_secondary, pal.pill_bg, t_en(lang, "在岗 Bot", "Active Bots"), format!("{}/{}", data.enabled_bots, app.bots.len()),
            if lang == UiLanguage::En { format!("{} running · {} schedules", data.running_count, data.active_schedules) } else { format!("运行中 {} · 计划 {}", data.running_count, data.active_schedules) }));
    let (trend, status) = (build_trend_card(&pal, lang, &data.days, recent_14), build_status_card(&pal, lang, &totals, recent_14));
    let charts = if inner_w < 760.0 { ui::vstack(12.).w_full().child(trend.w_full()).child(status.w_full()) }
        else { div().flex().items_stretch().gap(px(12.)).w_full().child(trend.flex_1().min_w(px(0.))).child(status.w(px(300.)).flex_shrink_0()) };
    let (gap, cols) = (12.0_f32, if inner_w >= 920.0 { 3.0 } else if inner_w >= 600.0 { 2.0 } else { 1.0 });
    let card_w = ((inner_w - gap * (cols - 1.0)) / cols).floor().max(220.0);
    let mut cards = div().flex().flex_wrap().gap(px(gap)).w_full();
    if data.pulses.is_empty() { cards = cards.child(div().w_full().py(px(24.)).text_center().text_size(px(13.)).text_color(pal.ink_muted).child(t_en(lang, "还没有 Bot", "No Bots yet"))); }
    else { for p in &data.pulses { cards = cards.child(render_bot_card(p, &pal, lang, card_w, cx)); } }
    page.child(kpis).child(charts).child(ui::vstack(10.).w_full()
        .child(ui::vstack(2.)
            .child(div().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(t_en(lang, "Bot 脉搏", "Bot pulse")))
            .child(div().text_size(px(11.5)).text_color(pal.ink_muted).child(t_en(lang, "最近 12 次运行状态 · 点击卡片查看详情", "Last 12 run statuses · click a card for details"))))
        .child(cards)).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entry(id: i64, bot_id: &str, finished_at: &str, status: &str) -> RunEntry {
        RunEntry { id, bot_id: bot_id.into(), trigger_type: "schedule".into(), status: status.into(), finished_at: finished_at.into(), summary: "summary".into(), summary_plain: "summary".into(), focus_count: 0, read: false, starred: false }
    }
    fn sample_bot(id: &str, name: &str) -> BotRecord {
        BotRecord { id: id.into(), name: name.into(), description: String::new(), bot_type: "cli_task".into(), enabled: true, config: BotConfig::default(), spec: None, created_at: "2026-12-01T00:00:00".into(), updated_at: "2026-12-01T00:00:00".into(), last_run_at: None, last_status: None, last_focus_count: 0, last_secondary_count: 0, last_error: None }
    }
    #[test]
    fn daily_activity_buckets_by_day_and_drops_out_of_window() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
        let entries = vec![entry(1, "b1", "2026-12-18T10:00:00", "ok"), entry(2, "b1", "2026-12-18T09:00:00", "failed"), entry(3, "b1", "2026-12-17T09:00:00", "partial"), entry(4, "b1", "2026-12-04T09:00:00", "ok"), entry(5, "b1", "2026-12-19T09:00:00", "ok")];
        let days = daily_activity(&entries, today, TREND_DAYS);
        assert_eq!((days.len(), days.last().unwrap().0), (TREND_DAYS, today));
        assert_eq!((days.last().unwrap().1.ok, days.last().unwrap().1.failed, days.last().unwrap().1.total()), (1, 1, 2));
        assert_eq!((days[days.len() - 2].1.partial, days[days.len() - 2].1.total()), (1, 1));
        assert_eq!(days.iter().map(|(_, d)| d.total()).sum::<usize>(), 3);
    }
    #[test]
    fn bot_recent_statuses_returns_chronological_window() {
        let entries = vec![entry(5, "b1", "2026-12-18T10:00:00", "ok"), entry(4, "b1", "2026-12-17T10:00:00", "failed"), entry(3, "b2", "2026-12-16T10:00:00", "ok"), entry(2, "b1", "2026-12-15T10:00:00", "partial"), entry(1, "b1", "2026-12-14T10:00:00", "ok")];
        assert_eq!(bot_recent_statuses(&entries, "b1", 2), vec!["failed", "ok"]);
    }
    #[test]
    fn success_pct_handles_empty_and_mixed_statuses() {
        assert_eq!(DayStats::default().success_pct(), None);
        assert_eq!((DayStats { ok: 3, partial: 1, failed: 0, other: 0 }).success_pct(), Some(75));
        assert_eq!((DayStats { ok: 3, partial: 1, failed: 0, other: 6 }).success_pct(), Some(75));
        assert_eq!((DayStats { ok: 0, partial: 0, failed: 0, other: 2 }).success_pct(), None);
    }
    #[test]
    fn count_active_schedules_excludes_empty_paused_missing_and_expired() {
        let mut paused = sample_bot("paused", "Paused"); paused.enabled = false;
        let bots = vec![sample_bot("active", "Active"), paused];
        let sched = |id: &str, enabled: bool, bot_ids: Vec<&str>, next_run_at: &str| ScheduleRecord {
            id: id.into(), name: id.into(), enabled, hour: 9, minute: 0, weekdays: vec![1, 2, 3, 4, 5], recurrence: String::new(),
            bot_ids: bot_ids.into_iter().map(String::from).collect(), last_run_date: None, last_run_at: None, last_status: None,
            next_run_at: next_run_at.into(), created_at: String::new(), updated_at: String::new(),
        };
        let schedules = vec![
            sched("valid", true, vec!["active"], "2026-12-25T09:00:00+08:00"),
            sched("disabled", false, vec!["active"], "2026-12-25T09:00:00+08:00"),
            sched("empty", true, vec![], "2026-12-25T09:00:00+08:00"),
            sched("paused_bot", true, vec!["paused"], "2026-12-25T09:00:00+08:00"),
            sched("missing_bot", true, vec!["ghost"], "2026-12-25T09:00:00+08:00"),
            sched("expired", true, vec!["active"], ""),
            sched("mixed_valid", true, vec!["paused", "active"], "2026-12-25T09:00:00+08:00"),
        ];
        assert_eq!(count_active_schedules(&schedules, &bots), 2);
    }
    #[test]
    fn build_bot_pulses_matches_single_bot_summary_in_chronological_order() {
        let bots = vec![sample_bot("b1", "One"), sample_bot("b2", "Two")];
        let entries = vec![entry(4, "b1", "2026-12-18T10:00:00", "ok"), entry(3, "b2", "2026-12-17T10:00:00", "failed"), entry(2, "b1", "2026-12-16T10:00:00", "ok"), entry(1, "b1", "2026-12-15T10:00:00", "failed")];
        let pulses = build_bot_pulses(&bots, &entries, &std::collections::HashSet::new());
        let (one, two) = (pulses.iter().find(|p| p.bot.id == "b1").unwrap(), pulses.iter().find(|p| p.bot.id == "b2").unwrap());
        assert_eq!((one.total_runs, one.success_rate, &one.statuses, one.latest_id), (3, Some(67), &vec!["failed".into(), "ok".into(), "ok".into()], Some(4)));
        assert_eq!((two.total_runs, two.success_rate, &two.statuses), (1, Some(0), &vec!["failed".into()]));
    }
}
