use gpui::prelude::*;
use gpui::{
    div, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::ScrollableElement;

use crate::i18n::{t, t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::state::AppState;
use crate::theme::{self, Palette};
use crate::ui;

pub fn render_center_automations(
    app: &mut AppState,
    window: &mut Window,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let pal = *theme::palette(app.theme);
    let lang = app.language;
    let q = app.schedule_search.trim().to_lowercase();
    let filtered: Vec<ScheduleRecord> = app
        .schedules
        .iter()
        .filter(|s| {
            if q.is_empty() {
                return true;
            }
            if s.name.to_lowercase().contains(&q) {
                return true;
            }
            s.bot_ids.iter().any(|bid| {
                app.bots
                    .iter()
                    .find(|b| &b.id == bid)
                    .map(|b| b.name.to_lowercase().contains(&q))
                    .unwrap_or(false)
            })
        })
        .cloned()
        .collect();

    let mut list = div().flex().flex_col().w_full();
    if app.schedules.is_empty() {
        list = list.child(
            div()
                .py(px(40.))
                .w_full()
                .text_center()
                .text_size(px(13.))
                .text_color(pal.ink_muted)
                .child(t(
                    lang,
                    "暂无定时计划，点击右上角「新建计划」创建。",
                )),
        );
    } else if filtered.is_empty() {
        list = list.child(
            div()
                .py(px(40.))
                .w_full()
                .text_center()
                .text_size(px(13.))
                .text_color(pal.ink_muted)
                .child(t_en(lang, "没有匹配的定时计划", "No matching schedules")),
        );
    } else {
        for s in filtered {
            list = list.child(render_schedule_item(app, &s, &pal, cx));
        }
    }

    let search_default = app.schedule_search.clone();
    let search = app.input_widget(
        "automations:search",
        &search_default,
        &t_en(lang, "搜索计划或 Bot…", "Search schedules or Bots…"),
        false,
        34.,
        window,
        cx,
    );

    let mut wrap = div()
        .flex()
        .flex_col()
        .w_full()
        .max_w(px(1080.))
        .mx_auto()
        .px(px(32.))
        .pt(px(26.))
        .pb(px(40.))
        .child(
            div().mb(px(8.)).flex().child(
                ui::button(
                    "btn-back-settings",
                    "",
                    &pal,
                    ui::BtnKind::Ghost,
                    false,
                )
                .child(icons::icon("chevronLeft", 14., pal.ink_secondary))
                .child(t_en(lang, "设置", "Settings"))
                .when(app.settings_dirty, |this| {
                    this.child(format!(" ({})", t_en(lang, "未保存", "Unsaved")))
                })
                .on_click(cx.listener(|this, _ev, _window, cx| {
                    this.navigate(CenterMode::Settings, cx);
                })),
            ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .mb(px(12.))
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(pal.ink_secondary)
                        .child(t(lang, "查看、编辑和执行定时计划。")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().w(px(220.)).child(search))
                        .child(
                            ui::button(
                                "btn-new-sched",
                                t(lang, "新建计划"),
                                &pal,
                                ui::BtnKind::Primary,
                                false,
                            )
                            .child(icons::icon("plus", 14., pal.primary_fg))
                            .on_click(cx.listener(|this, _ev, _window, cx| {
                                this.open_new_schedule(cx);
                            })),
                        ),
                ),
        )
        .child(
            div()
                .w_full()
                .rounded(px(12.))
                .border_1()
                .border_color(pal.hairline)
                .bg(pal.well_bg)
                .overflow_hidden()
                .child(list),
        );
    wrap = wrap.child(div());
    wrap.into_any_element()
}

fn render_schedule_item(
    app: &AppState,
    s: &ScheduleRecord,
    pal: &Palette,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let lang = app.language;
    let target_bots: Vec<BotRecord> = s
        .bot_ids
        .iter()
        .filter_map(|bid| app.bots.iter().find(|b| &b.id == bid).cloned())
        .collect();
    let primary = target_bots.first().cloned();
    let is_legacy_multi = s.bot_ids.len() > 1;
    let show_bot_pill = primary
        .as_ref()
        .map(|b| !is_legacy_multi && s.name.trim() != b.name.trim())
        .unwrap_or(false);
    let next_text = if s.enabled && !s.next_run_at.is_empty() {
        format!(
            "{} {}",
            t(lang, "下次"),
            s.next_run_at.get(5..16).unwrap_or("").replace('T', " ")
        )
    } else if s.enabled {
        t_en(lang, "暂无下次运行", "No upcoming run")
    } else {
        t(lang, "已暂停")
    };

    let mut head = div().flex().items_center().gap(px(8.));
    if let Some(bot) = &primary {
        head = head.child(ui::avatar(
            if bot.config.avatar.is_empty() {
                None
            } else {
                Some(bot.config.avatar.as_str())
            },
            24.,
        ));
    }
    head = head.child(
        div()
            .overflow_hidden()
            .text_ellipsis()
            .whitespace_nowrap()
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(pal.ink)
            .child(s.name.clone()),
    );
    if show_bot_pill {
        if let Some(bot) = &primary {
            head = head.child(ui::mono_pill(bot.name.clone(), pal, None));
        }
    }
    if primary.is_none() && !is_legacy_multi {
        head = head.child(ui::mono_pill(t_en(lang, "未绑定 Bot", "Unassigned"), pal, None));
    }
    if let Some(bot) = &primary {
        if !bot.enabled {
            head = head.child(ui::mono_pill(t_en(lang, "Bot 已暂停", "Bot paused"), pal, None));
        }
    }
    if !s.enabled {
        head = head.child(ui::mono_pill(t(lang, "已暂停"), pal, None));
    }

    let mut main_col = div()
        .flex_1()
        .min_w(px(0.))
        .flex()
        .flex_col()
        .gap(px(5.))
        .child(head)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(13.))
                .text_color(pal.ink_muted)
                .child(schedule_label(lang, s))
                .child("·")
                .child(next_text),
        );
    if is_legacy_multi {
        let sep = if lang == UiLanguage::En { ", " } else { "、" };
        let names = s
            .bot_ids
            .iter()
            .map(|bid| {
                app.bots
                    .iter()
                    .find(|b| &b.id == bid)
                    .map(|b| b.name.clone())
                    .unwrap_or_else(|| bid.clone())
            })
            .collect::<Vec<_>>()
            .join(sep);
        main_col = main_col.child(
            div()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(12.))
                .text_color(pal.ink_muted)
                .child(names),
        );
    }

    let sid = s.id.clone();
    let sid_edit = s.id.clone();
    let sid_run = s.id.clone();
    let sid_toggle = s.id.clone();
    let enabled = s.enabled;
    let sched_for_menu = s.clone();

    let actions = div()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(
            ui::button(
                SharedString::from(format!("sched-edit-{}", s.id)),
                t(lang, "编辑"),
                pal,
                ui::BtnKind::Ghost,
                false,
            )
            .h(px(30.))
            .px(px(8.))
            .child(icons::icon("sliders", 13., pal.ink_secondary))
            .on_click(cx.listener(move |this, _ev, _window, cx| {
                if let Some(schedule) = this.schedules.iter().find(|x| x.id == sid_edit).cloned() {
                    this.open_schedule_modal_for(&schedule, cx);
                }
            })),
        )
        .child(
            ui::button(
                SharedString::from(format!("sched-run-{}", s.id)),
                t_en(lang, "运行", "Run"),
                pal,
                ui::BtnKind::Ghost,
                false,
            )
            .h(px(30.))
            .px(px(8.))
            .child(icons::icon("play", 13., pal.ink_secondary))
            .on_click(cx.listener(move |this, _ev, _window, cx| {
                this.ask_run_schedule(&sid_run, cx);
            })),
        )
        .child(
            ui::switch_control(
                SharedString::from(format!("sched-toggle-{}", s.id)),
                enabled,
                pal,
            )
            .on_click(cx.listener(move |this, _ev, _window, cx| {
                this.toggle_schedule(&sid_toggle, !enabled, cx);
            })),
        );

    let item = div()
        .id(SharedString::from(format!("sched-item-{}", s.id)))
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .px(px(18.))
        .py(px(15.))
        .border_b_1()
        .border_color(pal.hairline)
        .when(!s.enabled, |this| this.opacity(0.68))
        .hover(move |s| s.bg(pal.hover_bg))
        .child(main_col)
        .child(actions)
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, ev: &gpui::MouseDownEvent, _window, cx| {
                let x: f32 = ev.position.x.into();
                let y: f32 = ev.position.y.into();
                this.open_schedule_context_menu(&sched_for_menu, x, y, cx);
                cx.stop_propagation();
            }),
        );
    let _ = sid;
    item.into_any_element()
}

pub fn render_schedule_modal(
    app: &mut AppState,
    window: &mut Window,
    cx: &mut Context<AppState>,
) -> Option<AnyElement> {
    let draft = app.schedule_modal.clone()?;
    let pal = *theme::palette(app.theme);
    let lang = app.language;
    let vw = window.viewport_size().width.as_f32();
    let vh = window.viewport_size().height.as_f32();
    let sheet_w = 560.0_f32.min(vw * 0.92);
    let max_body_h = (vh - 32.0 - 150.0).max(240.0);

    let title = if draft.for_bot {
        t(lang, "运行时间")
    } else if !draft.id.is_empty() {
        t(lang, "编辑定时计划")
    } else {
        t(lang, "新建定时计划")
    };
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(22.))
        .pt(px(18.))
        .pb(px(14.))
        .border_b_1()
        .border_color(pal.hairline)
        .child(
            div()
                .text_size(px(19.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(pal.ink)
                .child(title),
        )
        .child(
            ui::icon_button("sched-close", "x", 16., &pal, Some(pal.ink_secondary))
                .on_click(cx.listener(|this, _ev, _window, cx| {
                    this.schedule_modal = None;
                    cx.notify();
                })),
        );

    let mut body = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .max_h(px(max_body_h))
        .px(px(22.))
        .py(px(16.));

    if !draft.for_bot {
        body = body.child(ui::field_wrap(
            t(lang, "名称"),
            &pal,
            app.input_widget("schedule:name", &draft.name, "", false, 38., window, cx),
        ));
    }

    let kind_labels: Vec<(String, String)> = vec![
        (String::new(), t_en(lang, "每天或指定星期", "Daily or selected weekdays")),
        ("interval".into(), t_en(lang, "固定间隔", "Fixed interval")),
        ("monthly".into(), t_en(lang, "每月", "Monthly")),
        ("once".into(), t_en(lang, "仅一次", "Once")),
        ("cron".into(), t_en(lang, "自定义 Cron", "Custom Cron")),
    ];
    let kind = app.schedule_rule_kind.clone();
    let current_kind_label = kind_labels
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, l)| l.clone())
        .unwrap_or_else(|| kind_labels[0].1.clone());
    let lang_k = lang;
    let kind_select = app.select_control(
        "rule-kind",
        current_kind_label,
        move || {
            kind_labels
                .iter()
                .map(|(value, label)| {
                    let value = value.clone();
                    crate::state::DropdownOption {
                        value: value.clone(),
                        label: label.clone(),
                        on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                            this.schedule_rule_kind = value.clone();
                            this.schedule_error.clear();
                            cx.notify();
                        }),
                    }
                })
                .collect()
        },
        cx,
    );
    let tz_label = faro_core::config::local_tz_label();
    let repeat_label = if lang == UiLanguage::En {
        format!("Repeat · {tz_label}")
    } else {
        format!("重复方式 · 本地时间 ({tz_label})")
    };
    body = body.child(ui::field_wrap(
        repeat_label,
        &pal,
        kind_select,
    ));

    match app.schedule_rule_kind.as_str() {
        "interval" => {
            let unit_label = if app.schedule_interval_hours {
                t_en(lang, "小时", "Hours")
            } else {
                t_en(lang, "分钟", "Minutes")
            };
            let unit_select = app.select_control(
                "rule-unit",
                unit_label,
                move || {
                    vec![
                        crate::state::DropdownOption {
                            value: "1".into(),
                            label: t_en(lang_k, "分钟", "Minutes"),
                            on_select: std::rc::Rc::new(|this: &mut AppState, cx| {
                                this.schedule_interval_hours = false;
                                cx.notify();
                            }),
                        },
                        crate::state::DropdownOption {
                            value: "60".into(),
                            label: t_en(lang_k, "小时", "Hours"),
                            on_select: std::rc::Rc::new(|this: &mut AppState, cx| {
                                this.schedule_interval_hours = true;
                                cx.notify();
                            }),
                        },
                    ]
                },
                cx,
            );
            let interval_default = app.schedule_interval_value.clone();
            let every = app.input_widget(
                "schedule:every",
                &interval_default,
                "30",
                false,
                38.,
                window,
                cx,
            );
            body = body.child(ui::field_wrap(
                t_en(
                    lang,
                    "间隔（从保存时刻所在分钟起算）",
                    "Interval (starts from current minute)",
                ),
                &pal,
                div()
                    .flex()
                    .gap(px(8.))
                    .child(div().flex_1().child(every))
                    .child(div().w(px(120.)).child(unit_select)),
            ));
        }
        "monthly" => {
            let monthly_default = app.schedule_monthly_day.clone();
            let day = app.input_widget(
                "schedule:day",
                &monthly_default,
                "1",
                false,
                38.,
                window,
                cx,
            );
            body = body.child(ui::field_wrap(
                t_en(
                    lang,
                    "日期（当月没有这一天时跳过）",
                    "Day of month (skipped if month has fewer days)",
                ),
                &pal,
                day,
            ));
        }
        "once" => {
            let once_default = app.schedule_once.clone();
            let once = app.input_widget(
                "schedule:once",
                &once_default,
                "2026-01-01T09:00",
                false,
                38.,
                window,
                cx,
            );
            body = body.child(ui::field_wrap(
                t_en(lang, "运行日期与时间", "Date and time"),
                &pal,
                once,
            ));
        }
        "cron" => {
            let cron_default = app.schedule_cron.clone();
            let cron = app.input_widget(
                "schedule:cron",
                &cron_default,
                "*/15 9-18 * * 1-5",
                false,
                38.,
                window,
                cx,
            );
            body = body.child(ui::field_wrap(
                t_en(
                    lang,
                    "分 时 日 月 星期（0 或 7 为周日）",
                    "Min Hour Day Month Weekday (0 or 7 = Sun)",
                ),
                &pal,
                cron,
            ));
        }
        _ => {}
    }

    if matches!(app.schedule_rule_kind.as_str(), "" | "monthly") {
        let time_default = format!("{:02}:{:02}", draft.hour, draft.minute);
        let time_input = app.input_widget(
            "schedule:time",
            &time_default,
            "09:00",
            false,
            38.,
            window,
            cx,
        );
        let time_label = if lang == UiLanguage::En {
            format!("Time (Local, {tz_label})")
        } else {
            format!("时间（本地时间 {tz_label}）")
        };
        body = body.child(ui::field_wrap(
            time_label,
            &pal,
            time_input,
        ));
    }

    if app.schedule_rule_kind.is_empty() {
        let day_names: [&str; 8] = if lang == UiLanguage::En {
            ["", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
        } else {
            ["", "一", "二", "三", "四", "五", "六", "日"]
        };
        let mut strip = div()
            .flex()
            .w_full()
            .rounded(px(7.))
            .border_1()
            .border_color(pal.hairline_strong)
            .overflow_hidden();
        for day in 1..=7u8 {
            let active = draft.weekdays.contains(&day);
            strip = strip.child(
                div()
                    .id(SharedString::from(format!("wd-{day}")))
                    .flex_1()
                    .h(px(32.))
                    .when(day != 7, |this| this.border_r_1().border_color(pal.hairline))
                    .bg(if active {
                        pal.primary_bg
                    } else {
                        pal.canvas_bg
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(if active { pal.primary_fg } else { pal.ink_muted })
                    .child(day_names[day as usize])
                    .on_click(cx.listener(move |this, _ev, _window, cx| {
                        if let Some(d) = this.schedule_modal.as_mut() {
                            if let Some(pos) = d.weekdays.iter().position(|w| *w == day) {
                                d.weekdays.remove(pos);
                            } else {
                                d.weekdays.push(day);
                                d.weekdays.sort_unstable();
                            }
                        }
                        cx.notify();
                    })),
            );
        }
        body = body.child(ui::field_wrap(
            t_en(lang, "重复星期", "Repeat on"),
            &pal,
            strip,
        ));
    }

    if draft.for_bot {
        body = body.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .py(px(8.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(pal.ink_muted)
                        .child(t_en(
                            lang,
                            "需要查看或管理全部定时计划？",
                            "Need to view or manage all schedules?",
                        )),
                )
                .child(
                    ui::button(
                        "sched-open-all",
                        t_en(lang, "管理全部计划", "Manage all schedules"),
                        &pal,
                        ui::BtnKind::Ghost,
                        false,
                    )
                    .on_click(cx.listener(|this, _ev, _window, cx| {
                        this.schedule_modal = None;
                        this.navigate(CenterMode::Automations, cx);
                    })),
                ),
        );
    } else {
        let owner_bot = if draft.bot_ids.len() == 1 {
            app.bots
                .iter()
                .find(|b| b.id == draft.bot_ids[0])
                .cloned()
        } else {
            None
        };
        let is_readonly_owner = !draft.id.is_empty() && owner_bot.is_some();
        if is_readonly_owner {
            let bot = owner_bot.unwrap();
            body = body.child(ui::field_wrap(
                t_en(lang, "所属 Bot", "Bot"),
                &pal,
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .p(px(10.))
                    .rounded(px(9.))
                    .border_1()
                    .border_color(pal.hairline)
                    .bg(pal.well_bg)
                    .child(ui::avatar(
                        if bot.config.avatar.is_empty() {
                            None
                        } else {
                            Some(bot.config.avatar.as_str())
                        },
                        26.,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(pal.ink)
                                    .child(bot.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(pal.ink_muted)
                                    .child(format!(
                                        "{}{}",
                                        icons::bot_type_label(lang, &bot.bot_type),
                                        if bot.enabled {
                                            String::new()
                                        } else {
                                            format!(" · {}", t(lang, "已暂停"))
                                        }
                                    )),
                            ),
                    ),
            ));
        } else {
            let selected_bot = draft
                .bot_ids
                .iter()
                .find(|id| app.bots.iter().any(|b| &b.id == *id))
                .cloned()
                .or_else(|| app.bots.first().map(|b| b.id.clone()));
            let selected_label = selected_bot
                .as_ref()
                .and_then(|id| app.bots.iter().find(|b| &b.id == id))
                .map(|b| {
                    format!(
                        "{}{}",
                        b.name,
                        if b.enabled {
                            ""
                        } else {
                            " (已暂停)"
                        }
                    )
                })
                .unwrap_or_else(|| t_en(lang, "选择 Bot", "Select a Bot"));
            let bots_cb = app.bots.clone();
            let bot_select = app.select_control(
                "sched-bot",
                selected_label,
                move || {
                    bots_cb
                        .iter()
                        .map(|b| {
                            let bid = b.id.clone();
                            crate::state::DropdownOption {
                                value: bid.clone(),
                                label: format!(
                                    "{}{}",
                                    b.name,
                                    if b.enabled { "" } else { " (已暂停)" }
                                ),
                                on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                    if let Some(d) = this.schedule_modal.as_mut() {
                                        d.bot_ids = vec![bid.clone()];
                                    }
                                    cx.notify();
                                }),
                            }
                        })
                        .collect()
                },
                cx,
            );
            let legacy_multi = !draft.id.is_empty() && draft.bot_ids.len() > 1;
            body = body.child(ui::field_wrap(
                t_en(lang, "所属 Bot", "Bot"),
                &pal,
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(if app.bots.is_empty() {
                        ui::hint_text(
                            t_en(
                                lang,
                                "暂无可用 Bot，请先创建一个 Bot。",
                                "No Bots available yet. Create a Bot first.",
                            ),
                            &pal,
                        )
                        .into_any_element()
                    } else {
                        bot_select.into_any_element()
                    })
                    .when(legacy_multi, |this| {
                        this.child(ui::hint_text(
                            t_en(
                                lang,
                                "该历史计划原绑定了多个 Bot，保存后将转为仅绑定所选 Bot。",
                                "This legacy schedule targeted multiple Bots. Saving will bind it to the selected Bot only.",
                            ),
                            &pal,
                        ))
                    }),
            ));
        }
    }

    // Enabled switch
    let enabled = draft.enabled;
    body = body.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .py(px(8.))
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(pal.ink)
                    .child(t(lang, "启用定时")),
            )
            .child(
                ui::switch_control("sched-enabled", enabled, &pal).on_click(cx.listener(
                    move |this, _ev, _window, cx| {
                        if let Some(d) = this.schedule_modal.as_mut() {
                            d.enabled = !d.enabled;
                        }
                        cx.notify();
                    },
                )),
            ),
    );
    if !app.schedule_error.is_empty() {
        body = body.child(
            div()
                .mt(px(8.))
                .text_size(px(13.))
                .text_color(pal.crit)
                .child(app.schedule_error.clone()),
        );
    }

    // Live summary
    let time_val = app.input_value("schedule:time", cx);
    let parts: Vec<&str> = time_val.split(':').collect();
    let hour = parts
        .first()
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|h| *h <= 23)
        .unwrap_or(9);
    let minute = parts
        .get(1)
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|m| *m <= 59)
        .unwrap_or(0);
    let recurrence = if let Some(d) = app.schedule_modal.as_ref() {
        let _ = d;
        match app.schedule_rule_kind.as_str() {
            "interval" => {
                let every = app
                    .input_value("schedule:every", cx)
                    .trim()
                    .parse::<u32>()
                    .unwrap_or(30);
                format!(
                    "interval:{}",
                    every.max(1) * if app.schedule_interval_hours { 60 } else { 1 }
                )
            }
            "monthly" => {
                let day = app
                    .input_value("schedule:day", cx)
                    .trim()
                    .parse::<u32>()
                    .unwrap_or(1);
                format!("monthly:{day}")
            }
            "once" => format!("once:{}", app.input_value("schedule:once", cx).trim()),
            "cron" => format!("cron:{}", app.input_value("schedule:cron", cx).trim()),
            _ => String::new(),
        }
    } else {
        String::new()
    };
    let preview = preview_schedule_trigger(
        lang,
        &recurrence,
        hour,
        minute,
        &draft.weekdays,
        draft.enabled,
        draft.bot_ids.len(),
    );
    let mut summary_parts: Vec<String> = Vec::new();
    if !draft.for_bot && draft.bot_ids.len() == 1 {
        if let Some(bot) = app.bots.iter().find(|b| b.id == draft.bot_ids[0]) {
            summary_parts.push(bot.name.clone());
        }
    }
    summary_parts.push(preview.cadence.clone());
    if !draft.enabled {
        summary_parts.push(t(lang, "已暂停"));
    } else if preview.invalid_reason.is_some() {
        summary_parts.push(t_en(lang, "待完善", "Incomplete"));
    } else if draft.bot_ids.is_empty() {
        summary_parts.push(t_en(lang, "请先选择所属 Bot", "Select a Bot"));
    } else if let Some(next) = preview.next_run.clone() {
        summary_parts.push(format!("{} {next}", t(lang, "下次")));
    }

    let footer = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .px(px(22.))
        .pt(px(14.))
        .pb(px(18.))
        .border_t_1()
        .border_color(pal.hairline)
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(12.))
                .text_color(pal.ink_muted)
                .child(summary_parts.join(" · ")),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    ui::button(
                        "sched-cancel",
                        t(lang, "取消"),
                        &pal,
                        ui::BtnKind::Ghost,
                        false,
                    )
                    .on_click(cx.listener(|this, _ev, _window, cx| {
                        this.schedule_modal = None;
                        cx.notify();
                    })),
                )
                .child(
                    ui::button(
                        "sched-save",
                        t(lang, "保存计划"),
                        &pal,
                        ui::BtnKind::Primary,
                        false,
                    )
                    .min_h(px(38.))
                    .px(px(18.))
                    .rounded(px(13.))
                    .on_click(cx.listener(|this, _ev, window, cx| {
                        this.save_schedule(window, cx);
                    })),
                ),
        );

    let sheet = div()
        .id("sched-sheet")
        .w(px(sheet_w))
        .max_h(px(vh - 32.0))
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
        .child(header)
        .child(body.overflow_y_scrollbar().id("sched-body"))
        .child(footer);

    Some(
        div()
            .absolute()
            .inset_0()
            .bg(pal.backdrop_bg)
            .flex()
            .items_center()
            .justify_center()
            .child(ui::animate_modal_card("modal-anim-schedule", sheet.into_any_element()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, _window, cx| {
                    this.schedule_modal = None;
                    cx.notify();
                }),
            )
            .into_any_element(),
    )
}
