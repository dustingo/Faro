use gpui::prelude::*;
use gpui::{
    div, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, StatefulInteractiveElement, Styled,
};

use crate::i18n::{t, t_en};
use crate::icons;
use crate::models::{bot_schedule_label, spec_of, CenterMode};
use crate::state::AppState;
use crate::theme;
use crate::ui;

pub fn render_toolbar(app: &AppState, window: &mut gpui::Window, cx: &mut Context<AppState>) -> AnyElement {
    let (pal, lang) = (*theme::palette(app.theme), app.language);
    let eff = if matches!(app.center, CenterMode::Settings) { &app.last_non_settings_center } else { &app.center };
    let bot = match eff {
        CenterMode::Bot { bot_id } => app.bots.iter().find(|b| &b.id == bot_id).or_else(|| app.bots.first()).cloned(),
        _ => None,
    };
    let title = bot.as_ref().map(|b| b.name.clone()).unwrap_or_else(|| match eff {
        CenterMode::Inbox => t_en(lang, "收件箱", "Inbox"),
        CenterMode::Overview => t_en(lang, "数据概览", "Overview"),
        CenterMode::BotBuilder => t_en(lang, "AI 创建工作台", "AI Bot Builder"),
        CenterMode::Automations => t(lang, "定时计划"),
        CenterMode::Settings => t_en(lang, "设置", "Settings"),
        CenterMode::Bot { .. } => "Faro".into(),
    });
    let compact = window.viewport_size().width.as_f32() < 900.0;

    let mut title_row = ui::hstack(10.).flex_1().min_w(px(0.));
    if let Some(b) = &bot {
        title_row = title_row.child(ui::avatar((!b.config.avatar.is_empty()).then_some(b.config.avatar.as_str()), 30.));
    } else if matches!(eff, CenterMode::BotBuilder) {
        title_row = title_row.child(icons::icon("spark", 19., pal.sky));
    }
    title_row = title_row.child(div().flex_1().min_w(px(0.)).truncate().text_size(px(if compact { 17. } else { 19. }))
        .font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(title));

    let mut bar = ui::hstack(if compact { 6. } else { 10. }).min_h(px(64.))
        .px(px(if compact { 12. } else { 22. })).py(px(12.)).flex_shrink_0()
        .border_b_1().border_color(pal.hairline).child(title_row);

    if let Some(bot) = bot {
        let (running, stopping) = (app.running_bots.contains(&bot.id), app.stopping_bots.contains(&bot.id));
        let can_run = bot.enabled && spec_of(&bot).sources.iter().any(|s| s.enabled);
        let show_run_btn = running || app.current_run_for(&bot).is_some() || !can_run;
        let (bid, bid_run, bid_stop) = (bot.id.clone(), bot.id.clone(), bot.id.clone());
        let schedule_label = bot_schedule_label(lang, &app.schedules, &bot.id);
        let mut actions = ui::hstack(5.).child(ui::with_tooltip(
            ui::button("toolbar-schedule", "", &pal, ui::BtnKind::Ghost, false).px(px(9.))
                .child(icons::icon("clock", 16., pal.ink_secondary))
                .when(!compact, |el| el.child(div().text_size(px(13.)).child(schedule_label.clone())))
                .on_click(cx.listener(move |this, _, _, cx| this.open_bot_schedule(&bid, cx))),
            t(lang, "运行时间"),
        ));
        if running {
            let stop_btn = ui::with_tooltip(
                ui::hstack(6.).id("toolbar-stop").h(px(34.)).px(px(9.)).rounded(px(11.))
                    .text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(pal.crit)
                    .cursor_pointer().hover(move |s| s.bg(pal.crit_tint))
                    .child(icons::icon("square", 14., pal.crit))
                    .when(!compact, |el| el.child(if stopping { t(lang, "正在停止…") } else { t(lang, "停止运行") }))
                    .on_click(cx.listener(move |this, _, _, cx| this.stop_bot(&bid_stop, cx))),
                t(lang, "停止运行"),
            );
            actions = actions.child(if stopping { stop_btn.opacity(0.5) } else { stop_btn });
        } else if show_run_btn {
            let tip = if !bot.enabled { t(lang, "已暂停") } else if !can_run { t_en(lang, "请先启用数据源", "Enable a source first") } else { t(lang, "立即运行") };
            let run_btn = ui::with_tooltip(
                ui::hstack(6.).id("toolbar-run").h(px(34.)).px(px(if compact { 9. } else { 12. })).rounded(px(9.))
                    .bg(pal.pill_bg).text_color(pal.ink).text_size(px(13.)).font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer().hover(move |s| s.bg(pal.active_bg))
                    .child(icons::icon("play", 16., pal.ink))
                    .when(!compact, |el| el.child(t(lang, "立即运行")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if can_run && !this.running_bots.contains(&bid_run) { this.run_bot(&bid_run, cx); }
                    })),
                tip,
            );
            actions = actions.child(if can_run { run_btn } else { run_btn.opacity(0.5) });
        }
        let bot_for_more = bot.clone();
        actions = actions.child(ui::with_tooltip(
            div().id("toolbar-more").size(px(28.)).rounded(px(7.)).flex().items_center().justify_center()
                .cursor_pointer().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink_muted)
                .hover(move |s| s.bg(pal.active_bg).text_color(pal.ink)).child("•••")
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                    let (x, y): (f32, f32) = (ev.position.x.into(), ev.position.y.into());
                    this.open_show_more_menu(&bot_for_more, (x - 210.0).max(8.0), y + 5.0, cx);
                    cx.stop_propagation();
                })),
            t_en(lang, "更多操作", "More actions"),
        ));
        bar = bar.child(actions);
    }
    bar.into_any_element()
}
