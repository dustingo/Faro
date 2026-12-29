use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    actions, div, ease_in_out, ease_out_quint, img, px, rgb, Animation, AnimationExt, AnyElement,
    Context, CursorStyle, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Render, Rgba, SharedString, Styled, Window, WindowVisibility,
};
use gpui_component::kbd::Kbd;
use gpui_component::scroll::ScrollableElement;
use gpui_component::TitleBar;

use crate::i18n::{t, t_en};
use crate::icons;
use crate::models::{CenterMode, TerminalLayout};
use crate::rail_sort::{build_ordered_bot_groups, ActiveRelayLike};
use crate::state::{ActiveDrag, AppState, LaunchPhase};
use crate::theme;
use crate::ui;
use crate::views;

actions!(
    faro,
    [
        QuitAppAction, ToggleThemeAction, ShowAutomationsAction, NextBotAction, PrevBotAction,
        OpenPaletteAction, NewBotAction, ShowInboxAction, ShowOverviewAction, OpenSettingsAction,
        GlobalEscapeAction, TerminalEscapeAction
    ]
);

fn render_launch_icon(pal: theme::Palette, animate_pulse: bool) -> AnyElement {
    let mut el = div().relative().size(px(88.)).flex_shrink_0().rounded(px(17.6))
        .border_1().border_color(pal.hairline).bg(pal.canvas_bg).shadow_lg().overflow_hidden();
    if let Some(icon) = crate::assets::app_icon_image() { el = el.child(img(icon).size_full().rounded(px(17.6))); }
    if animate_pulse {
        el = el.child(div().absolute().inset_0().with_animation(
            SharedString::from("launch-icon-pulse"), Animation::new(Duration::from_millis(1100)).repeat(),
            |el, t| {
                let ease = 1.0 - (1.0 - t) * (1.0 - t);
                let d = 11.7 * (1.0 + ease * 1.8);
                el.child(div().absolute().left(px(61.86 - d * 0.5)).top(px(48.14 - d * 0.5))
                    .size(px(d)).rounded(px(d * 0.5)).bg(Rgba { a: 0.75 * (1.0 - ease), ..rgb(0xe3aa40) }))
            },
        ));
    }
    el.into_any_element()
}

fn push_tree(bot: &crate::models::BotRecord, children: &HashMap<String, Vec<crate::models::BotRecord>>, visited: &mut HashSet<String>, out: &mut Vec<String>) {
    if !visited.insert(bot.id.clone()) { return; }
    out.push(bot.id.clone());
    if let Some(kids) = children.get(&bot.id) { for k in kids { push_tree(k, children, visited, out); } }
}

impl AppState {
    pub fn attach_window_observers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::tray::sync_window_appearance(self.theme);
        window.focus(&self.focus_handle, cx);
        window.on_window_should_close(cx, |_, _| { crate::tray::hide_windows(); false });
        let sub = cx.observe_window_visibility(window, |this, vis, _, cx| {
            if matches!(vis, WindowVisibility::Visible) {
                this.reduced_motion = crate::tray::prefers_reduced_motion();
                this.sync_tray(cx);
            }
            cx.notify();
        });
        self.subscriptions_push(sub);
    }

    pub fn subscriptions_push(&mut self, sub: gpui::Subscription) { self.keep_subscription(sub); }

    fn no_modal_open(&self) -> bool {
        self.create_draft.is_none() && self.schedule_modal.is_none() && self.confirm_dialog.is_none()
            && self.compare.is_none() && self.palette.is_none() && self.avatar_picker.is_none()
    }

    pub fn handle_global_escape(&mut self, cx: &mut Context<Self>) {
        if self.palette.is_some() { self.close_command_palette(cx); return; }
        if self.avatar_picker.take().is_some() { self.pending_focus_root = true; cx.notify(); return; }
        if self.context_menu.take().is_some() { self.dropdown = None; self.pending_focus_root = true; cx.notify(); return; }
        if self.dropdown.take().is_some() { self.pending_focus_root = true; cx.notify(); return; }
        if self.confirm_dialog.take().is_some() { self.pending_focus_root = true; cx.notify(); return; }
        if self.model_picker.is_some() { self.close_model_picker(cx); return; }
        if self.history_modal_open { self.history_modal_open = false; self.pending_focus_root = true; cx.notify(); return; }
        if self.schedule_modal.take().is_some() { self.remove_inputs_with_prefix("schedule:"); self.pending_focus_root = true; cx.notify(); return; }
        if self.import_modal.is_some() { self.close_import_bots_modal(cx); return; }
        if self.create_draft.is_some() { self.close_create_bot(cx); return; }
        if self.compare.is_some() { self.close_compare(cx); return; }
        if matches!(self.center, CenterMode::Settings) { self.close_settings(); cx.notify(); return; }
        if !self.inspector_collapsed { self.close_inspector(cx); return; }
        let _ = self.collapse_follow_up(cx);
    }

    pub fn step_selected_bot(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.bots.is_empty() { return; }
        let relays: HashMap<_, _> = self.active_relays.iter().map(|(k, v)| (k.clone(), ActiveRelayLike {
            from_bot_id: v.from_bot_id.clone(), to_bot_id: v.to_bot_id.clone(), phase: v.phase.clone(), ts: v.ts,
        })).collect();
        let groups = build_ordered_bot_groups(&self.bots, &self.running_bots, &self.running_started_at, &relays, None);
        let (mut order, mut visited) = (Vec::with_capacity(self.bots.len()), HashSet::new());
        for b in groups.running_roots.iter().chain(&groups.idle_roots) { push_tree(b, &groups.children_by_parent, &mut visited, &mut order); }
        for b in &self.bots { if visited.insert(b.id.clone()) { order.push(b.id.clone()); } }
        if order.is_empty() { return; }
        let cur = match &self.center { CenterMode::Bot { bot_id } => order.iter().position(|id| id == bot_id), _ => None };
        let next_idx = match cur {
            Some(i) => (i as isize + delta).rem_euclid(order.len() as isize) as usize,
            None => if delta >= 0 { 0 } else { order.len() - 1 },
        };
        let next_id = order[next_idx].clone();
        self.show_bot(&next_id, None, cx);
    }

    pub fn handle_root_key_down(&mut self, ev: &gpui::KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.launch_phase, LaunchPhase::Done) || !self.no_modal_open()
            || self.import_modal.is_some() || self.model_picker.is_some() || self.context_menu.is_some()
            || self.dropdown.is_some() || self.history_modal_open || !self.inspector_collapsed
            || !matches!(self.center, CenterMode::Inbox)
        { return; }
        let m = ev.keystroke.modifiers;
        if m.platform || m.control || m.alt { return; }
        let derived = views::inbox::inbox_derived(self);
        let visible: Vec<(usize, usize)> = derived.rows.iter().enumerate().filter_map(|(vlist_idx, r)| match r {
            views::inbox::RunListRow::Run { run_idx, .. } => Some((vlist_idx, *run_idx)),
            _ => None,
        }).collect();
        if visible.is_empty() { return; }
        let cur_pos = self.inbox_selected_index.and_then(|sel| visible.iter().position(|(_, ri)| *ri == sel));
        let next_pos = match ev.keystroke.key.as_str() {
            "j" | "down" => Some(cur_pos.map_or(0, |p| (p + 1).min(visible.len() - 1))),
            "k" | "up" => Some(cur_pos.map_or(0, |p| p.saturating_sub(1))),
            "enter" => {
                if let Some(sel) = self.inbox_selected_index.and_then(|i| derived.filtered.get(i)) {
                    self.open_saved(&sel.bot_id, sel.id, cx);
                    cx.stop_propagation();
                }
                return;
            }
            _ => None,
        };
        if let Some(pos) = next_pos {
            let (vlist_idx, target) = visible[pos];
            self.inbox_selected_index = Some(target);
            self.inbox_scroll.scroll_to_item(vlist_idx, gpui::ScrollStrategy::Nearest);
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn render_launch_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if matches!(self.launch_phase, LaunchPhase::Done) { return None; }
        let (pal, lang) = (*theme::palette(self.theme), self.language);
        let base = || div().id("launch-overlay").absolute().inset_0().occlude();
        let el = match &self.launch_phase {
            LaunchPhase::Intro { error: Some(err), .. } => base().bg(pal.canvas_bg).flex().flex_col().items_center().justify_center().gap(px(18.))
                .child(div().max_w(px(440.)).px(px(24.)).text_center().text_size(px(14.)).text_color(pal.ink)
                    .child(format!("{}: {err}", t_en(lang, "初始化失败", "Initialization failed"))))
                .child(ui::button("launch-retry", t_en(lang, "重试", "Retry"), &pal, ui::BtnKind::Primary, false)
                    .on_click(cx.listener(|this, _, _, cx| this.retry_launch_bootstrap(cx)))),
            LaunchPhase::Intro { min_intro_done, error: None } => {
                let show_status = *min_intro_done && self.loading;
                let brand = ui::vstack(14.).relative().items_center().child(render_launch_icon(pal, !self.reduced_motion))
                    .child(div().text_size(px(26.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child("Faro"))
                    .when(show_status, |this| {
                        let status_txt = div().text_size(px(12.)).text_color(pal.ink_muted).whitespace_nowrap()
                            .child(t_en(lang, "正在准备工作台…", "Preparing workspace…"));
                        let status_el = if self.reduced_motion {
                            status_txt.into_any_element()
                        } else {
                            status_txt.with_animation(SharedString::from("launch-status-in"), Animation::new(Duration::from_millis(200)).with_easing(ease_out_quint()),
                                |el, t| el.opacity(t).relative().top(px(4.0 * (1.0 - t)))).into_any_element()
                        };
                        this.child(
                            div().absolute().top(px(140.)).left(px(-140.)).right(px(-140.)).flex().justify_center().child(status_el),
                        )
                    });
                let brand_el = if self.reduced_motion {
                    brand.into_any_element()
                } else {
                    brand.with_animation(SharedString::from("launch-brand-in"), Animation::new(Duration::from_millis(540)).with_easing(ease_out_quint()),
                        |el, t| el.opacity(0.45 + 0.55 * t).relative().top(px(10.0 * (1.0 - t)))).into_any_element()
                };
                base().bg(pal.canvas_bg).flex().flex_col().items_center().justify_center().child(brand_el)
            }
            LaunchPhase::Revealing => {
                if self.reduced_motion {
                    base().bg(Rgba { a: 0.0, ..pal.canvas_bg })
                } else {
                    let (canvas_bg, ink) = (pal.canvas_bg, pal.ink);
                    base().child(div().absolute().inset_0().flex().items_center().justify_center().with_animation(
                        SharedString::from("launch-reveal"), Animation::new(Duration::from_millis(760)),
                        move |el, t| {
                            let ms = t * 760.0;
                            let brand_t = ease_in_out((ms / 320.0).clamp(0.0, 1.0));
                            let bg_t = ease_in_out(((ms - 80.0) / 680.0).clamp(0.0, 1.0));
                            el.bg(Rgba { a: 1.0 - bg_t, ..canvas_bg }).child(
                                ui::vstack(14.).relative().top(px(-10.0 * brand_t)).items_center().opacity(1.0 - brand_t)
                                    .child(render_launch_icon(pal, false))
                                    .child(div().text_size(px(26.)).font_weight(FontWeight::SEMIBOLD).text_color(ink).child("Faro")),
                            )
                        },
                    ))
                }
            }
            LaunchPhase::Done => return None,
        };
        Some(el.into_any_element())
    }

    fn render_main_content(&mut self, effective: &CenterMode, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.loading {
            return div().flex().items_center().justify_center().w_full().py(px(80.))
                .text_size(px(13.)).text_color(theme::palette(self.theme).ink_muted)
                .child(t(self.language, "正在初始化工作台...")).into_any_element();
        }
        match effective {
            CenterMode::Inbox => views::inbox::render_inbox(self, window, cx),
            CenterMode::Overview => views::overview::render_overview(self, window, cx),
            CenterMode::BotBuilder => views::bot_builder::render_bot_builder(self, window, cx),
            CenterMode::Bot { bot_id } => match self.bots.iter().find(|b| &b.id == bot_id).or_else(|| self.bots.first()).cloned() {
                Some(bot) => views::timeline::render_bot_content(self, &bot, window, cx),
                None => {
                    let pal = *theme::palette(self.theme);
                    div().w_full().py(px(32.)).px(px(24.)).child(crate::templates::render_empty_onboarding(self, &pal, cx)).into_any_element()
                }
            },
            CenterMode::Automations => views::schedules::render_center_automations(self, window, cx),
            CenterMode::Settings => div().into_any_element(),
        }
    }
}

impl Render for AppState {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = *theme::palette(self.theme);
        if self.pending_focus_root { self.pending_focus_root = false; window.focus(&self.focus_handle, cx); }
        if self.pending_focus_terminal { self.pending_focus_terminal = false; window.focus(&self.terminal_focus, cx); }
        if self.pending_focus_model_picker { self.pending_focus_model_picker = false; window.focus(&self.model_picker_focus, cx); }

        let rail = views::rail::render_rail(self, window, cx);
        let toolbar = views::toolbar::render_toolbar(self, window, cx);
        let effective = if matches!(self.center, CenterMode::Settings) { self.last_non_settings_center.clone() } else { self.center.clone() };
        let dock = self.dock_visible_for_current();
        let layout = dock.as_ref().map(|d| d.layout).unwrap_or(TerminalLayout::Fold);
        let inspector_w = if !self.inspector_collapsed && matches!(self.center, CenterMode::Bot { .. }) { self.inspector_width.clamp(280., 640.) } else { 0.0 };
        let vp = window.viewport_size();
        let content_area_w = (vp.width.as_f32() - views::rail_width(vp.width.as_f32()) - inspector_w).max(240.0);

        let content = self.render_main_content(&effective, window, cx);
        let content_el: AnyElement = if matches!(effective, CenterMode::Inbox | CenterMode::BotBuilder) {
            div().flex().flex_1().min_h(px(0.)).min_w(px(0.)).overflow_hidden().child(content).into_any_element()
        } else {
            div().flex().flex_col().flex_1().min_h(px(0.)).min_w(px(0.)).child(content).overflow_y_scrollbar().id("content").into_any_element()
        };

        let vertical_split = layout == TerminalLayout::Split && dock.is_some() && content_area_w < 815.0;
        let mut workspace = div().flex().map(|el| if vertical_split { el.flex_col() } else { el.flex_row() })
            .flex_1().min_h(px(0.)).min_w(px(0.)).overflow_hidden();
        if layout != TerminalLayout::Focus {
            if layout == TerminalLayout::Split && dock.is_some() {
                let ratio = self.follow_up_split_ratio.clamp(0.25, 0.72);
                let avail_h = (vp.height.as_f32() - 90.0).max(320.0);
                let (size_px, dragging) = if vertical_split {
                    ((avail_h * ratio).clamp(160.0, (avail_h - 180.0).max(160.0)), matches!(self.active_drag, Some(ActiveDrag::FollowUpVertical { .. })))
                } else {
                    ((content_area_w * ratio).clamp(240.0, (content_area_w - 280.0).max(240.0)), matches!(self.active_drag, Some(ActiveDrag::FollowUpHorizontal { .. })))
                };
                let pane = if vertical_split { div().w_full().h(px(size_px)) } else { div().w(px(size_px)) };
                let bar = if vertical_split {
                    div().w_full().h(px(if dragging { 2.0 } else { 1.0 })).bg(if dragging { pal.sky } else { pal.hairline })
                        .group_hover("split-handle", move |s| s.h(px(2.0)).bg(pal.sky))
                } else {
                    div().h_full().w(px(if dragging { 2.0 } else { 1.0 })).bg(if dragging { pal.sky } else { pal.hairline })
                        .group_hover("split-handle", move |s| s.w(px(2.0)).bg(pal.sky))
                };
                let splitter = div().id("follow-up-splitter").flex_shrink_0().flex().items_center().justify_center().group("split-handle")
                    .map(|el| if vertical_split { el.h(px(6.)).w_full().cursor(CursorStyle::ResizeRow) } else { el.w(px(6.)).h_full().cursor(CursorStyle::ResizeColumn) })
                    .child(bar)
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                        if ev.click_count >= 2 {
                            this.follow_up_split_ratio = 0.40; this.prefs.follow_up_split_ratio = 0.40; this.save_prefs(); this.active_drag = None;
                        } else {
                            this.active_drag = Some(if vertical_split {
                                ActiveDrag::FollowUpVertical { start_y: ev.position.y.into(), start_ratio: this.follow_up_split_ratio, avail_h }
                            } else {
                                ActiveDrag::FollowUpHorizontal { start_x: ev.position.x.into(), start_ratio: this.follow_up_split_ratio, avail_w: content_area_w }
                            });
                        }
                        cx.stop_propagation(); cx.notify();
                    }));
                workspace = workspace.child(pane.flex_shrink_0().min_h(px(0.)).flex().child(content_el)).child(splitter);
            } else {
                workspace = workspace.child(content_el);
            }
        }
        if let Some(dock_el) = self.render_dock(vertical_split, window, cx) { workspace = workspace.child(dock_el); }

        let composer = self.render_composer(window, cx);
        let canvas_col = div().flex().flex_col().flex_1().min_w(px(0.)).h_full().bg(pal.canvas_bg).overflow_hidden()
            .child(toolbar).child(workspace).when_some(composer, |el, c| el.child(c));
        let inspector = self.render_inspector(window, cx);

        let dropdown_open = self.dropdown.is_some();
        let overlays: Vec<Option<AnyElement>> = vec![
            self.render_settings_overlay(window, cx),
            self.render_create_bot_modal(window, cx),
            views::schedules::render_schedule_modal(self, window, cx),
            self.render_confirm_dialog(window, cx),
            self.render_compare_overlay(window, cx),
            self.render_model_picker(window, cx),
            self.render_command_palette(window, cx),
            self.render_history_modal(window, cx),
            self.render_import_bots_modal(window, cx),
            self.render_avatar_picker_overlay(window, cx),
            self.render_context_menu(window, cx),
        ];
        let dropdown_overlay = self.render_dropdown_overlay(window, cx);
        let launch_overlay = self.render_launch_overlay(cx);
        let launch_done = matches!(self.launch_phase, LaunchPhase::Done);

        let title_ctx = match &effective {
            CenterMode::Bot { bot_id } => self.bots.iter().find(|b| b.id == *bot_id).map(|b| b.name.clone()).unwrap_or_else(|| t(self.language, "Bot")),
            CenterMode::Inbox => t_en(self.language, "收件箱", "Inbox"),
            CenterMode::Overview => t_en(self.language, "数据概览", "Overview"),
            CenterMode::BotBuilder => t_en(self.language, "AI 创建工作台", "AI Bot Builder"),
            CenterMode::Automations => t(self.language, "定时计划"),
            CenterMode::Settings => t_en(self.language, "全局设置", "Settings"),
        };
        let title_bar = TitleBar::new().bg(pal.rail_bg).border_color(pal.hairline).child(
            ui::row_between(8.).flex_1().min_w(px(0.)).pr(px(12.))
                .child(ui::hstack(8.).min_w(px(0.))
                    .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child("Faro"))
                    .child(div().text_size(px(12.)).text_color(pal.ink_muted).child("/"))
                    .child(div().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(12.)).text_color(pal.ink_secondary).child(title_ctx)))
                .child(ui::with_tooltip(
                    div().id("titlebar-palette").h(px(22.)).px(px(8.)).rounded(px(6.)).border_1().border_color(pal.hairline)
                        .bg(pal.canvas_bg).flex().items_center().gap(px(6.)).cursor_pointer().hover(move |s| s.bg(pal.hover_bg))
                        .child(icons::icon("search", 12., pal.ink_muted)).child(Kbd::label("⌘K"))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, w, cx| this.open_command_palette(w, cx))),
                    t_en(self.language, "命令面板 (⌘K)", "Command palette (⌘K)"),
                )),
        );

        let main_row = div().flex_1().min_h(px(0.)).w_full().flex().flex_row().overflow_hidden()
            .child(div().flex_1().min_w(px(0.)).h_full().flex().flex_row().overflow_hidden().child(rail).child(canvas_col))
            .when_some(inspector, |el, i| el.child(i));

        let mut outlet = div().relative().size_full().bg(pal.canvas_bg).text_color(pal.ink).text_size(px(14.))
            .font_family(theme::sans_font()).line_height(px(21.)).flex().flex_col().overflow_hidden()
            .track_focus(&self.focus_handle).key_context("Root")
            .on_action(cx.listener(move |this, _: &ToggleThemeAction, _, cx| { if launch_done { this.toggle_theme(cx); } }))
            .on_action(cx.listener(move |this, _: &ShowOverviewAction, _, cx| { if launch_done && this.no_modal_open() { this.navigate(CenterMode::Overview, cx); } }))
            .on_action(cx.listener(move |this, _: &ShowAutomationsAction, _, cx| { if launch_done && this.no_modal_open() { this.navigate(CenterMode::Automations, cx); } }))
            .on_action(cx.listener(move |this, _: &NextBotAction, _, cx| { if launch_done && this.no_modal_open() { this.step_selected_bot(1, cx); } }))
            .on_action(cx.listener(move |this, _: &PrevBotAction, _, cx| { if launch_done && this.no_modal_open() { this.step_selected_bot(-1, cx); } }))
            .on_action(cx.listener(move |this, _: &OpenPaletteAction, w, cx| { if launch_done { this.open_command_palette(w, cx); } }))
            .on_action(cx.listener(move |this, _: &NewBotAction, _, cx| { if launch_done && this.no_modal_open() && !matches!(this.center, CenterMode::Settings) { this.open_create_bot_modal_request(cx); } }))
            .on_action(cx.listener(move |this, _: &ShowInboxAction, _, cx| { if launch_done && this.no_modal_open() { this.navigate(CenterMode::Inbox, cx); } }))
            .on_action(cx.listener(move |this, _: &OpenSettingsAction, _, cx| { if launch_done && this.no_modal_open() && !matches!(this.center, CenterMode::Settings) { this.navigate(CenterMode::Settings, cx); } }))
            .on_action(cx.listener(move |this, _: &GlobalEscapeAction, _, cx| { if launch_done { this.handle_global_escape(cx); } }))
            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, w, cx| this.handle_root_key_down(ev, w, cx)))
            .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, _, cx| {
                if matches!(this.launch_phase, LaunchPhase::Done) && this.no_modal_open() && !matches!(this.center, CenterMode::Settings) {
                    if let Some(first) = paths.paths().first() {
                        this.open_create_script_bot_from_path(first, cx);
                        this.toast(t_en(this.language, "已从拖入文件预填脚本任务", "Prefilled script task from dropped file"));
                    }
                }
            }))
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| this.handle_drag_mouse_move(ev, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.finish_active_drag(cx)))
            .child(title_bar).child(main_row);

        for el in overlays.into_iter().flatten() { outlet = outlet.child(el); }
        if dropdown_open {
            outlet = outlet.child(div().absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| { this.dropdown = None; cx.notify(); })));
        }
        if let Some(el) = dropdown_overlay { outlet = outlet.child(el); }
        if let Some((msg, created)) = &self.toast {
            if created.elapsed().as_secs_f32() < 3.4 {
                outlet = outlet.child(div().absolute().bottom(px(72.)).left(px(0.)).right(px(0.)).flex().justify_center().child(
                    div().max_w(px(440.)).px(px(14.)).py(px(9.)).rounded(px(10.)).bg(pal.ink).text_color(pal.canvas_bg)
                        .text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).shadow_lg().child(msg.clone()),
                ));
            }
        }
        if let Some(el) = launch_overlay { outlet = outlet.child(el); }
        outlet
    }
}
