use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    div, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::ScrollableElement;

use crate::i18n::{t, t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::state::{AppState, DropdownOption};
use crate::theme::{self, Palette};
use crate::ui;

pub fn render_center_automations(app: &mut AppState, window: &mut Window, cx: &mut Context<AppState>) -> AnyElement {
    let (pal, lang) = (*theme::palette(app.theme), app.language);
    let q = app.schedule_search.trim().to_lowercase();
    let filtered: Vec<_> = app.schedules.iter().filter(|s| {
        q.is_empty() || s.name.to_lowercase().contains(&q)
            || s.bot_ids.iter().any(|bid| app.bots.iter().find(|b| &b.id == bid).is_some_and(|b| b.name.to_lowercase().contains(&q)))
    }).cloned().collect();

    let mut list = ui::vstack(0.).w_full();
    if app.schedules.is_empty() {
        list = list.child(ui::empty_state(t(lang, "定时计划"), t(lang, "暂无定时计划，点击右上角「新建计划」创建。"), &pal));
    } else if filtered.is_empty() {
        list = list.child(ui::empty_state(t(lang, "定时计划"), t_en(lang, "没有匹配的定时计划", "No matching schedules"), &pal));
    } else {
        for s in filtered { list = list.child(render_schedule_item(app, &s, &pal, cx)); }
    }

    let search = app.input_widget("automations:search", &app.schedule_search.clone(), &t_en(lang, "搜索计划或 Bot…", "Search schedules or Bots…"), false, 34., window, cx);
    ui::vstack(0.).w_full().max_w(px(1080.)).mx_auto().px(px(32.)).pt(px(26.)).pb(px(40.))
        .child(div().mb(px(8.)).flex().child(
            ui::button("btn-back-settings", "", &pal, ui::BtnKind::Ghost, false)
                .child(icons::icon("chevronLeft", 14., pal.ink_secondary))
                .child(t_en(lang, "设置", "Settings"))
                .when(app.settings_dirty, |el| el.child(format!(" ({})", t_en(lang, "未保存", "Unsaved"))))
                .on_click(cx.listener(|this, _, _, cx| this.navigate(CenterMode::Settings, cx))),
        ))
        .child(ui::row_between(12.).mb(px(12.))
            .child(div().text_size(px(14.)).text_color(pal.ink_secondary).child(t(lang, "查看、编辑和执行定时计划。")))
            .child(ui::hstack(8.).child(div().w(px(220.)).child(search))
                .child(ui::button("btn-new-sched", t(lang, "新建计划"), &pal, ui::BtnKind::Primary, false)
                    .child(icons::icon("plus", 14., pal.primary_fg))
                    .on_click(cx.listener(|this, _, _, cx| this.open_new_schedule(cx))))))
        .child(div().w_full().rounded(px(12.)).border_1().border_color(pal.hairline).bg(pal.well_bg).overflow_hidden().child(list))
        .into_any_element()
}

fn render_schedule_item(app: &AppState, s: &ScheduleRecord, pal: &Palette, cx: &mut Context<AppState>) -> AnyElement {
    let lang = app.language;
    let target_bots: Vec<_> = s.bot_ids.iter().filter_map(|bid| app.bots.iter().find(|b| &b.id == bid)).collect();
    let primary = target_bots.first().copied();
    let is_multi = s.bot_ids.len() > 1;
    let next_text = if s.enabled && !s.next_run_at.is_empty() {
        format!("{} {}", t(lang, "下次"), s.next_run_at.get(5..16).unwrap_or("").replace('T', " "))
    } else if s.enabled { t_en(lang, "暂无下次运行", "No upcoming run") } else { t(lang, "已暂停") };

    let mut head = ui::hstack(8.);
    if let Some(bot) = primary { head = head.child(ui::avatar((!bot.config.avatar.is_empty()).then_some(bot.config.avatar.as_str()), 24.)); }
    head = head.child(div().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(s.name.clone()));
    if let Some(bot) = primary {
        if !is_multi && s.name.trim() != bot.name.trim() { head = head.child(ui::mono_pill(bot.name.clone(), pal, None)); }
        if !bot.enabled { head = head.child(ui::mono_pill(t_en(lang, "Bot 已暂停", "Bot paused"), pal, None)); }
    } else if !is_multi {
        head = head.child(ui::mono_pill(t_en(lang, "未绑定 Bot", "Unassigned"), pal, None));
    }
    let in_backoff = s.enabled && s.backoff_until.as_deref()
        .and_then(|raw| chrono::DateTime::parse_from_rfc3339(raw).ok())
        .is_some_and(|dt| dt > chrono::Local::now().fixed_offset());
    if !s.enabled { head = head.child(ui::mono_pill(t(lang, "已暂停"), pal, None)); }
    if in_backoff {
        head = head.child(ui::badge_pill(
            if lang == UiLanguage::En { format!("Backoff · {} fails", s.consecutive_failures) } else { format!("退避中 · 连续失败 {} 次", s.consecutive_failures) },
            pal.amber_tint, pal.amber,
        ).text_size(px(11.)));
    }
    if let Some(ea) = s.ends_at.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        let short = ea.get(5..16).unwrap_or(ea).replace('T', " ");
        head = head.child(ui::mono_pill(format!("{} {short}", t_en(lang, "截止", "Ends")), pal, None));
    }
    match s.missed_policy.trim() {
        "skip" => head = head.child(ui::mono_pill(t_en(lang, "漏跑跳过", "Skip missed"), pal, None)),
        "run_once" => head = head.child(ui::mono_pill(t_en(lang, "漏跑补跑", "Run missed once"), pal, None)),
        _ => {}
    }

    let mut main_col = ui::vstack(5.).flex_1().min_w(px(0.)).child(head)
        .child(ui::hstack(6.).text_size(px(13.)).text_color(pal.ink_muted).child(schedule_label(lang, s)).child("·").child(next_text));
    if let Some(reason) = s.auto_paused_reason.as_deref().filter(|r| !s.enabled && !r.trim().is_empty()) {
        let is_soft = matches!(s.failure_kind.as_str(), "ended" | "self_paused");
        main_col = main_col.child(div().text_size(px(12.)).text_color(if is_soft { pal.amber } else { pal.crit }).child(reason.to_string()));
    }
    if is_multi {
        let names = s.bot_ids.iter().map(|bid| app.bots.iter().find(|b| &b.id == bid).map(|b| b.name.as_str()).unwrap_or(bid)).collect::<Vec<_>>().join(if lang == UiLanguage::En { ", " } else { "、" });
        main_col = main_col.child(div().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(12.)).text_color(pal.ink_muted).child(names));
    }

    let (sid_edit, sid_run, sid_tog, sid_resume, enabled, sched_menu) = (s.id.clone(), s.id.clone(), s.id.clone(), s.id.clone(), s.enabled, s.clone());
    let auth_fix_bot = (!s.enabled && s.auto_paused_reason.is_some() && s.failure_kind == "auth_quota" && target_bots.len() == 1)
        .then(|| target_bots[0].clone());
    let show_resume = !s.enabled && s.auto_paused_reason.is_some();
    let actions = ui::hstack(4.)
        .when_some(auth_fix_bot, |el, bot| {
            let sid = s.id.clone();
            el.child(ui::button(SharedString::from(format!("sched-fix-model-{sid}")), t_en(lang, "修改模型", "Change model"), pal, ui::BtnKind::Ghost, false).h(px(30.)).px(px(8.))
                .child(icons::icon("spark", 13., pal.crit))
                .on_click(cx.listener(move |this, _, _, cx| this.edit_task_or_inspector(&bot, cx))))
        })
        .when(show_resume, |el| {
            el.child(ui::button(SharedString::from(format!("sched-resume-{sid_resume}")), t_en(lang, "恢复值守", "Resume"), pal, ui::BtnKind::Normal, false).h(px(30.)).px(px(10.))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_schedule(&sid_resume, true, cx))))
        })
        .child(ui::button(SharedString::from(format!("sched-edit-{}", s.id)), t(lang, "编辑"), pal, ui::BtnKind::Ghost, false).h(px(30.)).px(px(8.))
            .child(icons::icon("sliders", 13., pal.ink_secondary))
            .on_click(cx.listener(move |this, _, _, cx| if let Some(x) = this.schedules.iter().find(|x| x.id == sid_edit).cloned() { this.open_schedule_modal_for(&x, cx); })))
        .child(ui::button(SharedString::from(format!("sched-run-{}", s.id)), t_en(lang, "运行", "Run"), pal, ui::BtnKind::Ghost, false).h(px(30.)).px(px(8.))
            .child(icons::icon("play", 13., pal.ink_secondary))
            .on_click(cx.listener(move |this, _, _, cx| this.ask_run_schedule(&sid_run, cx))))
        .child(ui::switch_control(SharedString::from(format!("sched-toggle-{}", s.id)), enabled, pal)
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_schedule(&sid_tog, !enabled, cx))));

    div().id(SharedString::from(format!("sched-item-{}", s.id))).w_full().flex().items_center().justify_between()
        .gap(px(12.)).px(px(18.)).py(px(15.)).border_b_1().border_color(pal.hairline)
        .when(!s.enabled, |el| el.opacity(0.68)).hover(move |st| st.bg(pal.hover_bg))
        .child(main_col).child(actions)
        .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
            this.open_schedule_context_menu(&sched_menu, ev.position.x.into(), ev.position.y.into(), cx);
            cx.stop_propagation();
        })).into_any_element()
}

pub fn render_schedule_modal(app: &mut AppState, window: &mut Window, cx: &mut Context<AppState>) -> Option<AnyElement> {
    let draft = app.schedule_modal.clone()?;
    let (pal, lang) = (*theme::palette(app.theme), app.language);
    let vp = window.viewport_size();
    let sheet_w = 560.0_f32.min(vp.width.as_f32() * 0.92);
    let max_body_h = (vp.height.as_f32() - 182.0).max(240.0);
    let title = if draft.for_bot { t(lang, "运行时间") } else if !draft.id.is_empty() { t(lang, "编辑定时计划") } else { t(lang, "新建定时计划") };
    let header = ui::row_between(8.).px(px(22.)).pt(px(18.)).pb(px(14.)).border_b_1().border_color(pal.hairline)
        .child(div().text_size(px(19.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(title))
        .child(ui::icon_button("sched-close", "x", 16., &pal, Some(pal.ink_secondary)).on_click(cx.listener(|this, _, _, cx| { this.schedule_modal = None; cx.notify(); })));

    let mut body = ui::vstack(0.).flex_1().min_h(px(0.)).max_h(px(max_body_h)).px(px(22.)).py(px(16.));
    if !draft.for_bot { body = body.child(ui::field_wrap(t(lang, "名称"), &pal, app.input_widget("schedule:name", &draft.name, "", false, 38., window, cx))); }

    let kind_labels = [
        ("", t_en(lang, "每天或指定星期", "Daily or selected weekdays")),
        ("interval", t_en(lang, "固定间隔", "Fixed interval")),
        ("monthly", t_en(lang, "每月", "Monthly")),
        ("once", t_en(lang, "仅一次", "Once")),
        ("cron", t_en(lang, "自定义 Cron", "Custom Cron")),
    ];
    let cur_kind = kind_labels.iter().find(|(k, _)| *k == app.schedule_rule_kind).map(|(_, l)| l.clone()).unwrap_or_else(|| kind_labels[0].1.clone());
    let kinds_cb = kind_labels.clone();
    let kind_sel = app.select_control("rule-kind", cur_kind, move || {
        kinds_cb.iter().map(|(v, l)| {
            let val = *v;
            DropdownOption {
                value: val.into(), label: l.clone(),
                on_select: Rc::new(move |this, cx| { this.schedule_rule_kind = val.into(); this.schedule_error.clear(); cx.notify(); }),
            }
        }).collect()
    }, cx);
    let tz = faro_core::config::local_tz_label();
    body = body.child(ui::field_wrap(if lang == UiLanguage::En { format!("Repeat · {tz}") } else { format!("重复方式 · 本地时间 ({tz})") }, &pal, kind_sel));

    match app.schedule_rule_kind.as_str() {
        "interval" => {
            let unit_lbl = if app.schedule_interval_hours { t_en(lang, "小时", "Hours") } else { t_en(lang, "分钟", "Minutes") };
            let unit_sel = app.select_control("rule-unit", unit_lbl, move || vec![
                DropdownOption { value: "1".into(), label: t_en(lang, "分钟", "Minutes"), on_select: Rc::new(|this, cx| { this.schedule_interval_hours = false; cx.notify(); }) },
                DropdownOption { value: "60".into(), label: t_en(lang, "小时", "Hours"), on_select: Rc::new(|this, cx| { this.schedule_interval_hours = true; cx.notify(); }) },
            ], cx);
            let every = app.input_widget("schedule:every", &app.schedule_interval_value.clone(), "30", false, 38., window, cx);
            body = body.child(ui::field_wrap(t_en(lang, "间隔（从保存时刻所在分钟起算）", "Interval (starts from current minute)"), &pal,
                div().flex().gap(px(8.)).child(div().flex_1().child(every)).child(div().w(px(120.)).child(unit_sel))));
        }
        "monthly" => {
            let day = app.input_widget("schedule:day", &app.schedule_monthly_day.clone(), "1", false, 38., window, cx);
            body = body.child(ui::field_wrap(t_en(lang, "日期（当月没有这一天时跳过）", "Day of month (skipped if month has fewer days)"), &pal, day));
        }
        "once" => {
            let once = app.input_widget("schedule:once", &app.schedule_once.clone(), "2026-01-01T09:00", false, 38., window, cx);
            body = body.child(ui::field_wrap(t_en(lang, "运行日期与时间", "Date and time"), &pal, once));
        }
        "cron" => {
            let cron = app.input_widget("schedule:cron", &app.schedule_cron.clone(), "*/15 9-18 * * 1-5", false, 38., window, cx);
            body = body.child(ui::field_wrap(t_en(lang, "分 时 日 月 星期（0 或 7 为周日）", "Min Hour Day Month Weekday (0 or 7 = Sun)"), &pal, cron));
        }
        _ => {}
    }

    if matches!(app.schedule_rule_kind.as_str(), "" | "monthly") {
        let time_in = app.input_widget("schedule:time", &format!("{:02}:{:02}", draft.hour, draft.minute), "09:00", false, 38., window, cx);
        body = body.child(ui::field_wrap(if lang == UiLanguage::En { format!("Time (Local, {tz})") } else { format!("时间（本地时间 {tz}）") }, &pal, time_in));
    }

    if app.schedule_rule_kind.is_empty() {
        let names = if lang == UiLanguage::En { ["", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] } else { ["", "一", "二", "三", "四", "五", "六", "日"] };
        let mut strip = div().flex().w_full().rounded(px(7.)).border_1().border_color(pal.hairline_strong).overflow_hidden();
        for day in 1..=7u8 {
            let active = draft.weekdays.contains(&day);
            strip = strip.child(div().id(SharedString::from(format!("wd-{day}"))).flex_1().h(px(32.))
                .when(day != 7, |el| el.border_r_1().border_color(pal.hairline))
                .bg(if active { pal.primary_bg } else { pal.canvas_bg })
                .flex().items_center().justify_center().cursor_pointer().text_size(px(13.))
                .text_color(if active { pal.primary_fg } else { pal.ink_muted }).child(names[day as usize])
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(d) = this.schedule_modal.as_mut() {
                        if let Some(pos) = d.weekdays.iter().position(|w| *w == day) { d.weekdays.remove(pos); }
                        else { d.weekdays.push(day); d.weekdays.sort_unstable(); }
                    }
                    cx.notify();
                })));
        }
        body = body.child(ui::field_wrap(t_en(lang, "重复星期", "Repeat on"), &pal, strip));
    }

    if matches!(app.schedule_rule_kind.as_str(), "interval" | "cron") {
        let win_on = draft.active_window_enabled;
        body = body.child(
            ui::switch_row(
                "sched-active-window",
                t_en(lang, "限定活跃时间窗", "Limit active hours"),
                Some(t_en(lang, "关闭时全天运行；开启后仅在指定时段内触发（支持跨午夜，如 22:00–06:00）。", "Runs all day when off; when on, triggers only within the window (supports overnight, e.g. 22:00–06:00).").into()),
                win_on, &pal,
            ).py(px(8.))
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(d) = this.schedule_modal.as_mut() { d.active_window_enabled = !d.active_window_enabled; }
                cx.notify();
            })),
        );
        if win_on {
            let ws_in = app.input_widget("schedule:active_start", &draft.active_start, "09:00", false, 36., window, cx);
            let we_in = app.input_widget("schedule:active_end", &draft.active_end, "18:00", false, 36., window, cx);
            let est_hint = (app.schedule_rule_kind == "interval").then(|| {
                let every = app.input_value("schedule:every", cx).trim().parse::<u32>().unwrap_or(30).max(1);
                let mins = every.saturating_mul(if app.schedule_interval_hours { 60 } else { 1 }).min(525_600);
                let s_val = app.input_value("schedule:active_start", cx);
                let e_val = app.input_value("schedule:active_end", cx);
                let s_eff = if s_val.trim().is_empty() { &draft.active_start } else { s_val.trim() };
                let e_eff = if e_val.trim().is_empty() { &draft.active_end } else { e_val.trim() };
                faro_core::recurrence::estimate_runs_per_day(mins, Some(s_eff), Some(e_eff)).map(|n| {
                    if lang == UiLanguage::En { format!("Approx. {n} runs/day") } else { format!("每天约运行 {n} 次") }
                })
            }).flatten();
            body = body.child(ui::field_wrap(t_en(lang, "活跃时段（本地时间 HH:MM）", "Active hours (local HH:MM)"), &pal,
                ui::vstack(4.)
                    .child(ui::hstack(8.)
                        .child(div().flex_1().child(ws_in))
                        .child(div().text_size(px(13.)).text_color(pal.ink_muted).child("–"))
                        .child(div().flex_1().child(we_in)))
                    .when_some(est_hint, |el, h| el.child(ui::hint_text(h, &pal)))));
        }
    }

    let missed_opts = [
        ("", t_en(lang, "跟随全局设置", "Follow global setting")),
        ("skip", t_en(lang, "跳过本次（超过 2 分钟不再补跑）", "Skip missed (no catch-up after 2m)")),
        ("run_once", t_en(lang, "醒来补跑一次（合并漏跑）", "Run once after wake (coalesced)")),
    ];
    let cur_missed = missed_opts.iter().find(|(k, _)| *k == draft.missed_policy.as_str()).map(|(_, l)| l.clone()).unwrap_or_else(|| missed_opts[0].1.clone());
    let missed_cb = missed_opts.clone();
    let missed_sel = app.select_control("sched-missed-policy", cur_missed, move || {
        missed_cb.iter().map(|(v, l)| {
            let val = *v;
            DropdownOption {
                value: val.into(), label: l.clone(),
                on_select: Rc::new(move |this, cx| {
                    if let Some(d) = this.schedule_modal.as_mut() { d.missed_policy = val.into(); }
                    cx.notify();
                }),
            }
        }).collect()
    }, cx);
    body = body.child(ui::field_wrap(t_en(lang, "休眠漏跑策略", "If missed while asleep"), &pal, missed_sel));

    if app.schedule_rule_kind != "once" {
        let ends_in = app.input_widget("schedule:ends_at", &draft.ends_at, "2026-12-31 18:00", false, 36., window, cx);
        body = body.child(ui::field_wrap(
            t_en(lang, "临时值守截止时间（可选，到期自动暂停）", "Auto-stop at (optional, pauses automatically)"),
            &pal, ends_in,
        ));
    }

    if draft.for_bot {
        body = body.child(ui::row_between(8.).py(px(8.))
            .child(div().text_size(px(12.)).text_color(pal.ink_muted).child(t_en(lang, "需要查看或管理全部定时计划？", "Need to view or manage all schedules?")))
            .child(ui::button("sched-open-all", t_en(lang, "管理全部计划", "Manage all schedules"), &pal, ui::BtnKind::Ghost, false)
                .on_click(cx.listener(|this, _, _, cx| { this.schedule_modal = None; this.navigate(CenterMode::Automations, cx); }))));
    } else if !draft.id.is_empty() && draft.bot_ids.len() == 1 && app.bots.iter().any(|b| b.id == draft.bot_ids[0]) {
        let bot = app.bots.iter().find(|b| b.id == draft.bot_ids[0]).unwrap();
        body = body.child(ui::field_wrap(t_en(lang, "所属 Bot", "Bot"), &pal,
            ui::hstack(10.).p(px(10.)).rounded(px(9.)).border_1().border_color(pal.hairline).bg(pal.well_bg)
                .child(ui::avatar((!bot.config.avatar.is_empty()).then_some(bot.config.avatar.as_str()), 26.))
                .child(ui::vstack(0.)
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(bot.name.clone()))
                    .child(div().text_size(px(12.)).text_color(pal.ink_muted).child(format!("{}{}", icons::bot_type_label(lang, &bot.bot_type),
                        if bot.enabled { String::new() } else { format!(" · {}", t(lang, "已暂停")) }))))));
    } else {
        let sel_id = draft.bot_ids.iter().find(|id| app.bots.iter().any(|b| &b.id == *id)).cloned().or_else(|| app.bots.first().map(|b| b.id.clone()));
        let sel_lbl = sel_id.as_ref().and_then(|id| app.bots.iter().find(|b| &b.id == id))
            .map(|b| format!("{}{}", b.name, if b.enabled { "" } else { " (已暂停)" }))
            .unwrap_or_else(|| t_en(lang, "选择 Bot", "Select a Bot"));
        let bots_cb = app.bots.clone();
        let bot_sel = app.select_control("sched-bot", sel_lbl, move || bots_cb.iter().map(|b| {
            let bid = b.id.clone();
            DropdownOption {
                value: bid.clone(), label: format!("{}{}", b.name, if b.enabled { "" } else { " (已暂停)" }),
                on_select: Rc::new(move |this, cx| { if let Some(d) = this.schedule_modal.as_mut() { d.bot_ids = vec![bid.clone()]; } cx.notify(); }),
            }
        }).collect(), cx);
        let legacy_multi = !draft.id.is_empty() && draft.bot_ids.len() > 1;
        body = body.child(ui::field_wrap(t_en(lang, "所属 Bot", "Bot"), &pal,
            ui::vstack(4.)
                .child(if app.bots.is_empty() { ui::hint_text(t_en(lang, "暂无可用 Bot，请先创建一个 Bot。", "No Bots available yet. Create a Bot first."), &pal).into_any_element() } else { bot_sel.into_any_element() })
                .when(legacy_multi, |el| el.child(ui::hint_text(t_en(lang, "该历史计划原绑定了多个 Bot，保存后将转为仅绑定所选 Bot。", "This legacy schedule targeted multiple Bots. Saving will bind it to the selected Bot only."), &pal)))));
    }

    body = body.child(ui::switch_row("sched-enabled", t(lang, "启用定时"), None, draft.enabled, &pal).py(px(8.))
        .on_click(cx.listener(|this, _, _, cx| { if let Some(d) = this.schedule_modal.as_mut() { d.enabled = !d.enabled; } cx.notify(); })));
    if !app.schedule_error.is_empty() {
        body = body.child(div().mt(px(8.)).text_size(px(13.)).text_color(pal.crit).child(app.schedule_error.clone()));
    }

    let time_val = app.input_value("schedule:time", cx);
    let mut parts = time_val.split(':');
    let hour = parts.next().and_then(|v| v.parse::<u32>().ok()).filter(|&h| h <= 23).unwrap_or(9);
    let minute = parts.next().and_then(|v| v.parse::<u32>().ok()).filter(|&m| m <= 59).unwrap_or(0);
    let recurrence = app.schedule_current_recurrence(cx);
    let use_win = draft.active_window_enabled && matches!(app.schedule_rule_kind.as_str(), "interval" | "cron");
    let preview_policy = SchedulePolicy {
        active_start: use_win.then(|| {
            let v = app.input_value("schedule:active_start", cx);
            if v.trim().is_empty() { draft.active_start.clone() } else { v.trim().to_string() }
        }),
        active_end: use_win.then(|| {
            let v = app.input_value("schedule:active_end", cx);
            if v.trim().is_empty() { draft.active_end.clone() } else { v.trim().to_string() }
        }),
        missed_policy: draft.missed_policy.clone(),
        ends_at: (app.schedule_rule_kind != "once").then(|| {
            let v = app.input_value("schedule:ends_at", cx);
            let t = v.trim();
            if t.is_empty() { None } else { Some(t.to_string()) }
        }).flatten(),
    };
    let preview = preview_schedule_trigger_with_policy(lang, &recurrence, hour, minute, &draft.weekdays, draft.enabled, draft.bot_ids.len(), &preview_policy);
    let mut summary = Vec::new();
    if !draft.for_bot && draft.bot_ids.len() == 1 {
        if let Some(b) = app.bots.iter().find(|b| b.id == draft.bot_ids[0]) { summary.push(b.name.clone()); }
    }
    summary.push(preview.cadence);
    if !draft.enabled { summary.push(t(lang, "已暂停")); }
    else if preview.invalid_reason.is_some() { summary.push(t_en(lang, "待完善", "Incomplete")); }
    else if draft.bot_ids.is_empty() { summary.push(t_en(lang, "请先选择所属 Bot", "Select a Bot")); }
    else if let Some(next) = preview.next_run { summary.push(format!("{} {next}", t(lang, "下次"))); }

    let footer = ui::row_between(10.).px(px(22.)).pt(px(14.)).pb(px(18.)).border_t_1().border_color(pal.hairline)
        .child(div().flex_1().min_w(px(0.)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(12.)).text_color(pal.ink_muted).child(summary.join(" · ")))
        .child(ui::hstack(8.)
            .child(ui::button("sched-cancel", t(lang, "取消"), &pal, ui::BtnKind::Ghost, false).on_click(cx.listener(|this, _, _, cx| { this.schedule_modal = None; cx.notify(); })))
            .child(ui::button("sched-save", t(lang, "保存计划"), &pal, ui::BtnKind::Primary, false).min_h(px(38.)).px(px(18.)).rounded(px(13.))
                .on_click(cx.listener(|this, _, w, cx| this.save_schedule(w, cx)))));

    let sheet = div().id("sched-sheet").w(px(sheet_w)).max_h(px(vp.height.as_f32() - 32.0)).rounded(px(20.))
        .border_1().border_color(pal.sheet_border).bg(pal.sheet_bg).shadow_lg().flex().flex_col().overflow_hidden().occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(header).child(body.overflow_y_scrollbar().id("sched-body")).child(footer);

    Some(div().absolute().inset_0().bg(pal.backdrop_bg).flex().items_center().justify_center()
        .child(ui::animate_modal_card("modal-anim-schedule", sheet.into_any_element(), app.reduced_motion))
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| { this.schedule_modal = None; cx.notify(); }))
        .into_any_element())
}
