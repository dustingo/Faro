use gpui::prelude::*;
use gpui::{
    div, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, StatefulInteractiveElement, Styled,
};

use crate::i18n::{t, t_en, UiLanguage};
use crate::icons;
use crate::models::{bot_schedule_label, spec_of, CenterMode};
use crate::state::{AppState, AvatarPickerState};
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
        let av_bid = b.id.clone();
        let picker_open = app.avatar_picker.as_ref().is_some_and(|p| p.bot_id == b.id);
        let is_run = app.running_bots.contains(&b.id);
        let is_relay = app.node_pulse.get(&b.id).is_some_and(|p| matches!(p.phase.as_str(), "sending" | "receiving"))
            || app.active_relays.values().any(|r| (r.from_bot_id == b.id || r.to_bot_id == b.id) && matches!(r.phase.as_str(), "relaying" | "streaming"));
        let is_wait = app.pending_approvals.iter().any(|a| a.child_bot_id == b.id);
        let tb_mood = if is_relay { ui::AvatarMood::Relaying }
            else if is_run { ui::AvatarMood::Working }
            else if is_wait { ui::AvatarMood::Waiting }
            else if !b.enabled { ui::AvatarMood::Paused }
            else { ui::AvatarMood::Idle };
        let tb_hk = format!("toolbar:{}", b.id);
        let tb_nonce = app.avatar_hover_bounce.get(&tb_hk).copied();
        let tb_hk_ev = tb_hk;
        title_row = title_row.child(ui::with_tooltip(
            div().id("toolbar-bot-avatar").p(px(2.)).rounded(px(10.)).flex().items_center().justify_center()
                .flex_shrink_0().cursor_pointer().border_1()
                .border_color(if picker_open { pal.sky } else { theme::clear() })
                .bg(if picker_open { pal.active_bg } else { theme::clear() })
                .hover(move |s| s.bg(pal.hover_bg))
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.trigger_avatar_hover(&tb_hk_ev, *hovered, cx)))
                .child(ui::animated_avatar(
                    format!("tb-av-{}", b.id),
                    (!b.config.avatar.is_empty()).then_some(b.config.avatar.as_str()),
                    30., tb_mood, &pal, app.reduced_motion, tb_nonce,
                ))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                    this.context_menu = None;
                    this.dropdown = None;
                    if this.avatar_picker.as_ref().is_some_and(|p| p.bot_id == av_bid) {
                        this.avatar_picker = None;
                    } else {
                        let (x, y): (f32, f32) = (ev.position.x.into(), ev.position.y.into());
                        this.avatar_picker = Some(AvatarPickerState { bot_id: av_bid.clone(), x: (x - 16.0).max(8.0), y: y + 18.0 });
                    }
                    cx.stop_propagation();
                    cx.notify();
                })),
            t_en(lang, "点击更换守塔员形象", "Click to change watch crew avatar"),
        ));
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

impl AppState {
    pub fn render_avatar_picker_overlay(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let picker = self.avatar_picker.clone()?;
        let bot = self.bots.iter().find(|b| b.id == picker.bot_id)?.clone();
        let (pal, lang, vp) = (*theme::palette(self.theme), self.language, window.viewport_size());
        let selected = crate::views::inspector::resolve_avatar_id(&bot.config.avatar);
        let popover_w = 296.0_f32;
        let x = picker.x.clamp(8.0, (vp.width.as_f32() - popover_w - 8.0).max(8.0));
        let y = picker.y.clamp(8.0, (vp.height.as_f32() - 210.0).max(8.0));
        let mut grid = div().flex().flex_wrap().gap(px(6.));
        for crew in crate::avatars::CREW_AVATARS {
            let (bid, sid, active) = (bot.id.clone(), crew.id.to_string(), selected == crew.id);
            let lbl = if lang == UiLanguage::En { crew.label_en } else { crew.label };
            grid = grid.child(
                div().id(gpui::SharedString::from(format!("tb-avatar-{sid}"))).w(px(63.)).py(px(7.)).px(px(4.))
                    .rounded(px(10.)).border_1()
                    .border_color(if active { pal.sky } else { pal.hairline })
                    .bg(if active { pal.active_bg } else { pal.canvas_bg })
                    .flex().flex_col().items_center().gap(px(4.)).cursor_pointer()
                    .hover(move |s| s.bg(pal.hover_bg))
                    .child(ui::avatar(Some(crew.id), 36.))
                    .child(div().w_full().truncate().text_center().text_size(px(10.5))
                        .text_color(if active { pal.ink } else { pal.ink_secondary }).child(lbl))
                    .on_click(cx.listener(move |this, _, _, cx| this.change_bot_avatar(&bid, &sid, cx))),
            );
        }
        let panel = ui::vstack(10.).id("avatar-picker-popover").absolute().left(px(x)).top(px(y)).w(px(popover_w))
            .p(px(12.)).rounded(px(14.)).border_1().border_color(pal.sheet_border).bg(pal.sheet_elevated)
            .shadow_lg().occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(ui::row_between(8.)
                .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink)
                    .child(t_en(lang, "选择守塔员形象", "Choose crew avatar")))
                .child(ui::icon_button("avatar-picker-close", "x", 13., &pal, Some(pal.ink_muted))
                    .on_click(cx.listener(|this, _, _, cx| { this.avatar_picker = None; cx.notify(); }))))
            .child(grid);
        Some(div().absolute().inset_0().occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| { this.avatar_picker = None; cx.notify(); }))
            .child(panel).into_any_element())
    }
}
