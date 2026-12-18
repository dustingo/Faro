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
use crate::models::CenterMode;
use crate::rail_sort::{build_ordered_bot_groups, ActiveRelayLike};
use crate::state::{ActiveDrag, AppState, LaunchPhase};
use crate::theme;
use crate::ui;
use crate::views;

actions!(
    faro,
    [
        QuitAppAction,
        ToggleThemeAction,
        ShowStudioAction,
        ShowAutomationsAction,
        NextBotAction,
        PrevBotAction,
        OpenPaletteAction,
        NewBotAction,
        ShowInboxAction,
        ShowOverviewAction,
        OpenSettingsAction,
        GlobalEscapeAction,
        TerminalEscapeAction
    ]
);

fn render_launch_icon(pal: theme::Palette, animate_pulse: bool) -> AnyElement {
    let mut box_el = div()
        .relative()
        .size(px(88.))
        .flex_shrink_0()
        .rounded(px(17.6))
        .border_1()
        .border_color(pal.hairline)
        .bg(pal.canvas_bg)
        .shadow_lg()
        .overflow_hidden();
    if let Some(icon) = crate::assets::app_icon_image() {
        box_el = box_el.child(img(icon).size_full().rounded(px(17.6)));
    }
    if animate_pulse {
        // Center the gold lighthouse beacon pulse at (70.3%, 54.7%) of the 88x88 icon.
        box_el = box_el.child(
            div()
                .absolute()
                .inset_0()
                .with_animation(
                    SharedString::from("launch-icon-pulse"),
                    Animation::new(Duration::from_millis(1100)).repeat(),
                    |el, t| {
                        let ease = 1.0 - (1.0 - t) * (1.0 - t);
                        let scale = 1.0 + ease * 1.8;
                        let d = 11.7 * scale;
                        let alpha = 0.75 * (1.0 - ease);
                        el.child(
                            div()
                                .absolute()
                                .left(px(61.86 - d * 0.5))
                                .top(px(48.14 - d * 0.5))
                                .size(px(d))
                                .rounded(px(d * 0.5))
                                .bg(Rgba {
                                    a: alpha,
                                    ..rgb(0xe3aa40)
                                }),
                        )
                    },
                ),
        );
    }
    box_el.into_any_element()
}

impl AppState {
    pub fn attach_window_observers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::tray::sync_window_appearance(self.theme);
        window.focus(&self.focus_handle, cx);
        let weak = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_window, cx| {
            crate::tray::hide_windows();
            let _ = weak.update(cx, |this, cx| {
                this.window_visible = false;
                this.studio.last_frame = None;
                cx.notify();
            });
            false
        });
        let sub = cx.observe_window_visibility(window, |this, visibility, _window, cx| {
            this.window_visible = matches!(visibility, WindowVisibility::Visible);
            if !this.window_visible {
                this.studio.last_frame = None;
            } else {
                this.sync_studio(cx);
                this.sync_tray(cx);
                if matches!(this.center, CenterMode::Studio) {
                    this.wake_studio_ticker();
                }
            }
            cx.notify();
        });
        self.subscriptions_push(sub);
    }

    pub fn subscriptions_push(&mut self, sub: gpui::Subscription) {
        // Stored inside state to keep the observer alive for the window lifetime.
        // Kept in a separate Vec to avoid exposing private fields.
        self.keep_subscription(sub);
    }

    pub fn handle_global_escape(&mut self, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            self.close_command_palette(cx);
            return;
        }
        if self.context_menu.is_some() {
            self.context_menu = None;
            self.dropdown = None;
            self.pending_focus_root = true;
            cx.notify();
            return;
        }
        if self.dropdown.is_some() {
            self.dropdown = None;
            self.pending_focus_root = true;
            cx.notify();
            return;
        }
        if self.confirm_dialog.is_some() {
            self.confirm_dialog = None;
            self.pending_focus_root = true;
            cx.notify();
            return;
        }
        if self.model_picker.is_some() {
            self.close_model_picker(cx);
            return;
        }
        if self.schedule_modal.is_some() {
            self.schedule_modal = None;
            self.remove_inputs_with_prefix("schedule:");
            self.pending_focus_root = true;
            cx.notify();
            return;
        }
        if self.create_draft.is_some() {
            self.close_create_bot(cx);
            return;
        }
        if self.compare.is_some() {
            self.close_compare(cx);
            return;
        }
        if matches!(self.center, CenterMode::Settings) {
            self.close_settings();
            cx.notify();
            return;
        }
        if !self.inspector_collapsed {
            self.close_inspector(cx);
            return;
        }
        if matches!(self.center, CenterMode::Studio) {
            if self.studio.move_desk.is_some() {
                self.studio.move_desk = None;
                self.toast(t_en(self.language, "已取消移动", "Move cancelled"));
                cx.notify();
                return;
            }
            if self.studio.focused_bot_id.is_some() {
                self.studio.focused_bot_id = None;
                cx.notify();
                return;
            }
        }
        let _ = self.collapse_follow_up(cx);
    }

    pub fn step_selected_bot(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.bots.is_empty() {
            return;
        }
        let relays: std::collections::HashMap<String, ActiveRelayLike> = self
            .active_relays
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    ActiveRelayLike {
                        from_bot_id: v.from_bot_id.clone(),
                        to_bot_id: v.to_bot_id.clone(),
                        phase: v.phase.clone(),
                        ts: v.ts,
                    },
                )
            })
            .collect();
        let groups = build_ordered_bot_groups(
            &self.bots,
            &self.running_bots,
            &self.running_started_at,
            &relays,
            None,
        );
        fn push_tree(
            bot: &crate::models::BotRecord,
            children: &std::collections::HashMap<String, Vec<crate::models::BotRecord>>,
            visited: &mut std::collections::HashSet<String>,
            out: &mut Vec<String>,
        ) {
            if !visited.insert(bot.id.clone()) {
                return;
            }
            out.push(bot.id.clone());
            if let Some(kids) = children.get(&bot.id) {
                for k in kids {
                    push_tree(k, children, visited, out);
                }
            }
        }
        let mut order = Vec::with_capacity(self.bots.len());
        let mut visited = std::collections::HashSet::new();
        for b in &groups.running_roots {
            push_tree(b, &groups.children_by_parent, &mut visited, &mut order);
        }
        for b in &groups.idle_roots {
            push_tree(b, &groups.children_by_parent, &mut visited, &mut order);
        }
        for b in &self.bots {
            if visited.insert(b.id.clone()) {
                order.push(b.id.clone());
            }
        }
        if order.is_empty() {
            return;
        }
        let cur = match &self.center {
            CenterMode::Bot { bot_id } => order.iter().position(|id| id == bot_id),
            _ => None,
        };
        let next_idx = match cur {
            Some(i) => ((i as isize + delta).rem_euclid(order.len() as isize)) as usize,
            None => {
                if delta >= 0 {
                    0
                } else {
                    order.len() - 1
                }
            }
        };
        let next_id = order[next_idx].clone();
        self.show_bot(&next_id, None, cx);
    }

    pub fn handle_root_key_down(
        &mut self,
        ev: &gpui::KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.launch_phase, LaunchPhase::Done)
            || self.palette.is_some()
            || self.create_draft.is_some()
            || self.schedule_modal.is_some()
            || self.confirm_dialog.is_some()
            || self.compare.is_some()
            || self.model_picker.is_some()
            || self.context_menu.is_some()
            || self.dropdown.is_some()
            || self.history_modal_open
            || !self.inspector_collapsed
        {
            return;
        }
        let mods = ev.keystroke.modifiers;
        if mods.platform || mods.control || mods.alt {
            return;
        }
        if !matches!(self.center, CenterMode::Inbox) {
            return;
        }
        let filtered = views::inbox::filtered_inbox_entries(self);
        if filtered.is_empty() {
            return;
        }
        let key = ev.keystroke.key.as_str();
        let next_run_idx = match key {
            "j" | "down" => Some(match self.inbox_selected_index {
                Some(i) => (i + 1).min(filtered.len() - 1),
                None => 0,
            }),
            "k" | "up" => Some(match self.inbox_selected_index {
                Some(i) => i.saturating_sub(1),
                None => 0,
            }),
            "enter" => {
                if let Some(sel) = self.inbox_selected_index.and_then(|i| filtered.get(i)) {
                    self.open_saved(&sel.bot_id, sel.id, cx);
                    cx.stop_propagation();
                }
                return;
            }
            _ => None,
        };
        if let Some(target_run_idx) = next_run_idx {
            self.inbox_selected_index = Some(target_run_idx);
            let rows = views::inbox::build_inbox_rows(&filtered, views::inbox::RunRowsSection::Inbox);
            if let Some(vlist_idx) = rows.iter().position(|r| {
                matches!(r, views::inbox::RunListRow::Run { run_idx, .. } if *run_idx == target_run_idx)
            }) {
                self.inbox_scroll
                    .scroll_to_item(vlist_idx, gpui::ScrollStrategy::Nearest);
            }
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn render_launch_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if matches!(self.launch_phase, LaunchPhase::Done) {
            return None;
        }
        let pal = *theme::palette(self.theme);
        let lang = self.language;

        let overlay = match &self.launch_phase {
            LaunchPhase::Intro {
                error: Some(err), ..
            } => {
                let err_msg = format!(
                    "{}: {err}",
                    t_en(lang, "初始化失败", "Initialization failed")
                );
                div()
                    .id("launch-overlay")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(pal.canvas_bg)
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(18.))
                    .child(
                        div()
                            .max_w(px(440.))
                            .px(px(24.))
                            .text_center()
                            .text_size(px(14.))
                            .text_color(pal.ink)
                            .child(err_msg),
                    )
                    .child(
                        ui::button(
                            "launch-retry",
                            t_en(lang, "重试", "Retry"),
                            &pal,
                            ui::BtnKind::Primary,
                            false,
                        )
                        .on_click(cx.listener(|this, _ev, _window, cx| {
                            this.retry_launch_bootstrap(cx);
                        })),
                    )
                    .into_any_element()
            }
            LaunchPhase::Intro {
                min_intro_done,
                error: None,
            } => {
                let show_status = *min_intro_done && self.loading;
                let brand = div()
                    .relative()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.))
                    .child(render_launch_icon(pal, true))
                    .child(
                        div()
                            .text_size(px(26.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.ink)
                            .child("Faro"),
                    )
                    .when(show_status, |this| {
                        this.child(
                            div()
                                .absolute()
                                .top(px(140.))
                                .left(px(-140.))
                                .right(px(-140.))
                                .flex()
                                .justify_center()
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(pal.ink_muted)
                                        .whitespace_nowrap()
                                        .child(t_en(lang, "正在准备工作台…", "Preparing workspace…"))
                                        .with_animation(
                                            SharedString::from("launch-status-in"),
                                            Animation::new(Duration::from_millis(200))
                                                .with_easing(ease_out_quint()),
                                            |el, t| {
                                                el.opacity(t).relative().top(px(4.0 * (1.0 - t)))
                                            },
                                        ),
                                ),
                        )
                    })
                    .with_animation(
                        SharedString::from("launch-brand-in"),
                        Animation::new(Duration::from_millis(540)).with_easing(ease_out_quint()),
                        |el, t| {
                            el.opacity(0.45 + 0.55 * t)
                                .relative()
                                .top(px(10.0 * (1.0 - t)))
                        },
                    );
                div()
                    .id("launch-overlay")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(pal.canvas_bg)
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(brand)
                    .into_any_element()
            }
            LaunchPhase::Revealing => {
                let canvas_bg = pal.canvas_bg;
                let ink = pal.ink;
                div()
                    .id("launch-overlay")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .with_animation(
                                SharedString::from("launch-reveal"),
                                Animation::new(Duration::from_millis(760)),
                                move |el, t| {
                                    let ms = t * 760.0;
                                    let u = (ms / 320.0).clamp(0.0, 1.0);
                                    let brand_t = ease_in_out(u);
                                    let v = ((ms - 80.0) / 680.0).clamp(0.0, 1.0);
                                    let bg_t = ease_in_out(v);
                                    el.bg(Rgba {
                                        a: 1.0 - bg_t,
                                        ..canvas_bg
                                    })
                                    .child(
                                        div()
                                            .relative()
                                            .top(px(-10.0 * brand_t))
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .gap(px(14.))
                                            .opacity(1.0 - brand_t)
                                            .child(render_launch_icon(pal, false))
                                            .child(
                                                div()
                                                    .text_size(px(26.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(ink)
                                                    .child("Faro"),
                                            ),
                                    )
                                },
                            ),
                    )
                    .into_any_element()
            }
            LaunchPhase::Done => return None,
        };

        Some(overlay)
    }

    fn render_main_content(
        &mut self,
        effective_center: &CenterMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.loading {
            return div()
                .flex()
                .items_center()
                .justify_center()
                .w_full()
                .py(px(80.))
                .text_size(px(13.))
                .text_color(theme::palette(self.theme).ink_muted)
                .child(t(self.language, "正在初始化工作台..."))
                .into_any_element();
        }
        match effective_center {
            CenterMode::Inbox => views::inbox::render_inbox(self, window, cx),
            CenterMode::Overview => views::overview::render_overview(self, window, cx),
            CenterMode::Bot { bot_id } => {
                let bot = self
                    .bots
                    .iter()
                    .find(|b| &b.id == bot_id)
                    .or_else(|| self.bots.first())
                    .cloned();
                match bot {
                    Some(bot) => views::timeline::render_bot_content(self, &bot, window, cx),
                    None => {
                        let pal = *theme::palette(self.theme);
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w_full()
                            .py(px(80.))
                            .text_size(px(13.))
                            .text_color(pal.ink_muted)
                            .child(t_en(
                                self.language,
                                "点击左上角 + 新建第一个 Bot。",
                                "Click + in the upper-left corner to create your first Bot.",
                            ))
                            .into_any_element()
                    }
                }
            }
            CenterMode::Automations => views::schedules::render_center_automations(self, window, cx),
            CenterMode::Studio => views::studio_view::render_studio_view(self, window, cx),
            CenterMode::Settings => div().into_any_element(),
        }
    }
}

impl Render for AppState {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = *theme::palette(self.theme);

        if self.pending_focus_root {
            self.pending_focus_root = false;
            window.focus(&self.focus_handle, cx);
        }
        if self.pending_focus_terminal {
            self.pending_focus_terminal = false;
            window.focus(&self.terminal_focus, cx);
        }
        if self.pending_focus_model_picker {
            self.pending_focus_model_picker = false;
            window.focus(&self.model_picker_focus, cx);
        }

        let rail = views::rail::render_rail(self, window, cx);
        let toolbar = views::toolbar::render_toolbar(self, window, cx);
        let effective_center = if matches!(self.center, CenterMode::Settings) {
            self.last_non_settings_center.clone()
        } else {
            self.center.clone()
        };

        // Terminal dock layout determines content sizing.
        let dock = self.dock_visible_for_current();
        let dock_layout = dock.as_ref().map(|d| d.layout);
        let inspector_open = !self.inspector_collapsed && matches!(self.center, CenterMode::Bot { .. });
        let inspector_width = if inspector_open {
            self.inspector_width.clamp(280., 640.)
        } else {
            0.0
        };
        let rail_w = views::rail_width(window.viewport_size().width.as_f32());
        let content_area_w =
            (window.viewport_size().width.as_f32() - rail_w - inspector_width).max(240.0);

        let content = self.render_main_content(&effective_center, window, cx);
        let content_el: AnyElement =
            if matches!(effective_center, CenterMode::Studio | CenterMode::Inbox) {
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .min_w(px(0.))
                    .overflow_hidden()
                    .child(content)
                    .into_any_element()
            } else {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .min_w(px(0.))
                .child(content)
                .overflow_y_scrollbar()
                .id("content")
                .into_any_element()
        };

        let layout = dock_layout.unwrap_or(crate::models::TerminalLayout::Fold);
        let vertical_split =
            layout == crate::models::TerminalLayout::Split && dock.is_some() && content_area_w < 815.0;
        let mut workspace = div()
            .flex()
            .map(|this| if vertical_split { this.flex_col() } else { this.flex_row() })
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .overflow_hidden();
        if layout != crate::models::TerminalLayout::Focus {
            if layout == crate::models::TerminalLayout::Split && dock.is_some() {
                let ratio = self.follow_up_split_ratio.clamp(0.25, 0.72);
                if vertical_split {
                    let content_area_h = (window.viewport_size().height.as_f32() - 90.0).max(320.0);
                    let max_top = (content_area_h - 180.0).max(160.0);
                    let top_h = (content_area_h * ratio).clamp(160.0, max_top);
                    let dragging_split =
                        matches!(self.active_drag, Some(ActiveDrag::FollowUpVertical { .. }));
                    workspace = workspace
                        .child(
                            div()
                                .w_full()
                                .h(px(top_h))
                                .flex_shrink_0()
                                .min_h(px(0.))
                                .flex()
                                .child(content_el),
                        )
                        .child(
                            div()
                                .id("follow-up-splitter")
                                .h(px(6.))
                                .w_full()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor(CursorStyle::ResizeRow)
                                .group("split-handle")
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(if dragging_split { 2.0 } else { 1.0 }))
                                        .bg(if dragging_split { pal.sky } else { pal.hairline })
                                        .group_hover("split-handle", move |s| s.h(px(2.0)).bg(pal.sky)),
                                )
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, ev: &gpui::MouseDownEvent, _window, cx| {
                                        if ev.click_count >= 2 {
                                            this.follow_up_split_ratio = 0.40;
                                            this.prefs.follow_up_split_ratio = 0.40;
                                            this.save_prefs();
                                            this.active_drag = None;
                                        } else {
                                            this.active_drag = Some(ActiveDrag::FollowUpVertical {
                                                start_y: ev.position.y.into(),
                                                start_ratio: this.follow_up_split_ratio,
                                                avail_h: content_area_h,
                                            });
                                        }
                                        cx.stop_propagation();
                                        cx.notify();
                                    }),
                                ),
                        );
                } else {
                    let max_left = (content_area_w - 280.0).max(240.0);
                    let left_w = (content_area_w * ratio).clamp(240.0, max_left);
                    let dragging_split =
                        matches!(self.active_drag, Some(ActiveDrag::FollowUpHorizontal { .. }));
                    workspace = workspace
                        .child(
                            div()
                                .w(px(left_w))
                                .flex_shrink_0()
                                .min_h(px(0.))
                                .flex()
                                .child(content_el),
                        )
                        .child(
                            div()
                                .id("follow-up-splitter")
                                .w(px(6.))
                                .h_full()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor(CursorStyle::ResizeColumn)
                                .group("split-handle")
                                .child(
                                    div()
                                        .h_full()
                                        .w(px(if dragging_split { 2.0 } else { 1.0 }))
                                        .bg(if dragging_split { pal.sky } else { pal.hairline })
                                        .group_hover("split-handle", move |s| s.w(px(2.0)).bg(pal.sky)),
                                )
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, ev: &gpui::MouseDownEvent, _window, cx| {
                                        if ev.click_count >= 2 {
                                            this.follow_up_split_ratio = 0.40;
                                            this.prefs.follow_up_split_ratio = 0.40;
                                            this.save_prefs();
                                            this.active_drag = None;
                                        } else {
                                            this.active_drag = Some(ActiveDrag::FollowUpHorizontal {
                                                start_x: ev.position.x.into(),
                                                start_ratio: this.follow_up_split_ratio,
                                                avail_w: content_area_w,
                                            });
                                        }
                                        cx.stop_propagation();
                                        cx.notify();
                                    }),
                                ),
                        );
                }
            } else {
                workspace = workspace.child(content_el);
            }
        }
        if let Some(dock_el) = self.render_dock(vertical_split, window, cx) {
            workspace = workspace.child(dock_el);
        }

        let composer = self.render_composer(window, cx);
        let mut canvas_col = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .bg(pal.canvas_bg)
            .overflow_hidden()
            .child(toolbar)
            .child(workspace);
        if let Some(composer_el) = composer {
            canvas_col = canvas_col.child(composer_el);
        }
        let inspector = self.render_inspector(window, cx);

        // Overlays (rendered after main layout so they stack on top)
        let settings_overlay = self.render_settings_overlay(window, cx);
        let create_overlay = self.render_create_bot_modal(window, cx);
        let schedule_overlay = views::schedules::render_schedule_modal(self, window, cx);
        let confirm_overlay = self.render_confirm_dialog(window, cx);
        let compare_overlay = self.render_compare_overlay(window, cx);
        let picker_overlay = self.render_model_picker(window, cx);
        let palette_overlay = self.render_command_palette(window, cx);
        let history_overlay = self.render_history_modal(window, cx);
        let context_overlay = self.render_context_menu(window, cx);
        let dropdown_open = self.dropdown.is_some();
        let dropdown_overlay = self.render_dropdown_overlay(window, cx);
        let launch_overlay = self.render_launch_overlay(cx);
        let launch_done = matches!(self.launch_phase, LaunchPhase::Done);

        let title_ctx = match effective_center {
            CenterMode::Bot { bot_id } => self
                .bots
                .iter()
                .find(|b| b.id == *bot_id)
                .map(|b| b.name.clone())
                .unwrap_or_else(|| t(self.language, "Bot").to_string()),
            CenterMode::Studio => t(self.language, "值班室"),
            CenterMode::Inbox => t_en(self.language, "收件箱", "Inbox"),
            CenterMode::Overview => t_en(self.language, "数据概览", "Overview"),
            CenterMode::Automations => t(self.language, "定时计划"),
            CenterMode::Settings => t_en(self.language, "全局设置", "Settings"),
        };
        let title_bar = TitleBar::new()
            .bg(pal.rail_bg)
            .border_color(pal.hairline)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .pr(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .min_w(px(0.))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(pal.ink)
                                    .child("Faro"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(pal.ink_muted)
                                    .child("/"),
                            )
                            .child(
                                div()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_size(px(12.))
                                    .text_color(pal.ink_secondary)
                                    .child(title_ctx),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                ui::with_tooltip(
                                    div()
                                        .id("titlebar-palette")
                                        .h(px(22.))
                                        .px(px(8.))
                                        .rounded(px(6.))
                                        .border_1()
                                        .border_color(pal.hairline)
                                        .bg(pal.canvas_bg)
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(pal.hover_bg))
                                        .child(icons::icon("search", 12., pal.ink_muted))
                                        .child(Kbd::label("⌘K"))
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation();
                                        })
                                        .on_click(cx.listener(|this, _ev, window, cx| {
                                            this.open_command_palette(window, cx);
                                        })),
                                    t_en(self.language, "命令面板 (⌘K)", "Command palette (⌘K)"),
                                ),
                            ),
                    ),
            );

        let shell_el: AnyElement = div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .flex()
            .flex_row()
            .overflow_hidden()
            .child(rail)
            .child(canvas_col)
            .into_any_element();

        let main_row = div()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_row()
            .overflow_hidden()
            .child(shell_el)
            .when_some(inspector, |this, inspector_el| this.child(inspector_el));

        let outlet = div()
            .relative()
            .size_full()
            .bg(pal.canvas_bg)
            .text_color(pal.ink)
            .text_size(px(14.))
            .font_family(theme::sans_font())
            .line_height(px(21.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .key_context("Root")
            .on_action(cx.listener(move |this, _: &ToggleThemeAction, _window, cx| {
                if launch_done {
                    this.toggle_theme(cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &ShowStudioAction, _window, cx| {
                if launch_done
                    && this.create_draft.is_none()
                    && this.schedule_modal.is_none()
                    && this.confirm_dialog.is_none()
                    && this.compare.is_none()
                    && this.palette.is_none()
                {
                    if this.prefs.studio_enabled {
                        this.navigate(CenterMode::Studio, cx);
                    } else {
                        this.settings_section = "general".to_string();
                        this.toast(t_en(
                            this.language,
                            "值班室已在设置中关闭，可在通用设置里开启",
                            "Watchroom is off. Enable it in General settings.",
                        ));
                        this.navigate(CenterMode::Settings, cx);
                    }
                }
            }))
            .on_action(cx.listener(move |this, _: &ShowOverviewAction, _window, cx| {
                if launch_done
                    && this.create_draft.is_none()
                    && this.schedule_modal.is_none()
                    && this.confirm_dialog.is_none()
                    && this.compare.is_none()
                    && this.palette.is_none()
                {
                    this.navigate(CenterMode::Overview, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &ShowAutomationsAction, _window, cx| {
                if launch_done
                    && this.create_draft.is_none()
                    && this.schedule_modal.is_none()
                    && this.confirm_dialog.is_none()
                    && this.compare.is_none()
                    && this.palette.is_none()
                {
                    this.navigate(CenterMode::Automations, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &NextBotAction, _window, cx| {
                if launch_done
                    && this.create_draft.is_none()
                    && this.schedule_modal.is_none()
                    && this.confirm_dialog.is_none()
                    && this.compare.is_none()
                    && this.palette.is_none()
                {
                    this.step_selected_bot(1, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &PrevBotAction, _window, cx| {
                if launch_done
                    && this.create_draft.is_none()
                    && this.schedule_modal.is_none()
                    && this.confirm_dialog.is_none()
                    && this.compare.is_none()
                    && this.palette.is_none()
                {
                    this.step_selected_bot(-1, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &OpenPaletteAction, window, cx| {
                if launch_done {
                    this.open_command_palette(window, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &NewBotAction, _window, cx| {
                if launch_done
                    && this.create_draft.is_none()
                    && this.schedule_modal.is_none()
                    && this.confirm_dialog.is_none()
                    && this.compare.is_none()
                    && this.palette.is_none()
                    && !matches!(this.center, CenterMode::Settings)
                {
                    this.open_create_bot_modal_request(cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &ShowInboxAction, _window, cx| {
                if launch_done
                    && this.create_draft.is_none()
                    && this.schedule_modal.is_none()
                    && this.confirm_dialog.is_none()
                    && this.compare.is_none()
                    && this.palette.is_none()
                {
                    this.navigate(CenterMode::Inbox, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &OpenSettingsAction, _window, cx| {
                if launch_done
                    && this.create_draft.is_none()
                    && this.schedule_modal.is_none()
                    && this.confirm_dialog.is_none()
                    && this.compare.is_none()
                    && this.palette.is_none()
                    && !matches!(this.center, CenterMode::Settings)
                {
                    this.navigate(CenterMode::Settings, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &GlobalEscapeAction, _window, cx| {
                if launch_done {
                    this.handle_global_escape(cx);
                }
            }))
            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, window, cx| {
                this.handle_root_key_down(ev, window, cx);
            }))
            .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, _window, cx| {
                if matches!(this.launch_phase, LaunchPhase::Done)
                    && this.create_draft.is_none()
                    && this.schedule_modal.is_none()
                    && this.confirm_dialog.is_none()
                    && this.compare.is_none()
                    && this.palette.is_none()
                    && !matches!(this.center, CenterMode::Settings)
                {
                    if let Some(first) = paths.paths().first() {
                        this.open_create_script_bot_from_path(first, cx);
                        this.toast(t_en(
                            this.language,
                            "已从拖入文件预填脚本任务",
                            "Prefilled script task from dropped file",
                        ));
                    }
                }
            }))
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _window, cx| {
                let Some(drag) = this.active_drag.clone() else {
                    return;
                };
                if ev.pressed_button != Some(MouseButton::Left) {
                    if !matches!(drag, ActiveDrag::TextareaHeight { .. }) {
                        this.prefs.follow_up_split_ratio = this.follow_up_split_ratio;
                        this.prefs.inspector_width = this.inspector_width;
                        this.save_prefs();
                    }
                    this.active_drag = None;
                    cx.notify();
                    return;
                }
                match drag {
                    ActiveDrag::FollowUpHorizontal {
                        start_x,
                        start_ratio,
                        avail_w,
                    } => {
                        let x: f32 = ev.position.x.into();
                        let delta = x - start_x;
                        let denom = avail_w.max(240.0);
                        this.follow_up_split_ratio = (start_ratio + delta / denom).clamp(0.25, 0.72);
                        cx.notify();
                    }
                    ActiveDrag::FollowUpVertical {
                        start_y,
                        start_ratio,
                        avail_h,
                    } => {
                        let y: f32 = ev.position.y.into();
                        let delta = y - start_y;
                        let denom = avail_h.max(240.0);
                        this.follow_up_split_ratio = (start_ratio + delta / denom).clamp(0.25, 0.72);
                        cx.notify();
                    }
                    ActiveDrag::InspectorWidth {
                        start_x,
                        start_width,
                    } => {
                        let x: f32 = ev.position.x.into();
                        this.inspector_width = (start_width + (start_x - x)).clamp(280.0, 640.0);
                        cx.notify();
                    }
                    ActiveDrag::TextareaHeight {
                        key,
                        start_y,
                        start_height,
                        min_height,
                    } => {
                        let y: f32 = ev.position.y.into();
                        let next_h = crate::state::clamp_textarea_height(
                            start_height + (y - start_y),
                            min_height,
                        );
                        this.textarea_heights.insert(key, next_h);
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &gpui::MouseUpEvent, _window, cx| {
                    if let Some(drag) = this.active_drag.take() {
                        if !matches!(drag, ActiveDrag::TextareaHeight { .. }) {
                            this.prefs.follow_up_split_ratio = this.follow_up_split_ratio;
                            this.prefs.inspector_width = this.inspector_width;
                            this.save_prefs();
                        }
                        cx.notify();
                    }
                }),
            )
            .child(title_bar)
            .child(main_row);
        let mut outlet = outlet;
        if let Some(el) = settings_overlay {
            outlet = outlet.child(el);
        }
        if let Some(el) = create_overlay {
            outlet = outlet.child(el);
        }
        if let Some(el) = schedule_overlay {
            outlet = outlet.child(el);
        }
        if let Some(el) = confirm_overlay {
            outlet = outlet.child(el);
        }
        if let Some(el) = compare_overlay {
            outlet = outlet.child(el);
        }
        if let Some(el) = picker_overlay {
            outlet = outlet.child(el);
        }
        if let Some(el) = palette_overlay {
            outlet = outlet.child(el);
        }
        if let Some(el) = history_overlay {
            outlet = outlet.child(el);
        }
        if let Some(el) = context_overlay {
            outlet = outlet.child(el);
        }
        if dropdown_open {
            outlet = outlet.child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _window, cx| {
                            this.dropdown = None;
                            cx.notify();
                        }),
                    ),
            );
        }
        if let Some(el) = dropdown_overlay {
            outlet = outlet.child(el);
        }

        // Toast
        if let Some((message, created)) = &self.toast {
            if created.elapsed().as_secs_f32() < 3.4 {
                let message = message.clone();
                outlet = outlet.child(
                    div()
                        .absolute()
                        .bottom(px(72.))
                        .left(px(0.))
                        .right(px(0.))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .max_w(px(440.))
                                .px(px(14.))
                                .py(px(9.))
                                .rounded(px(10.))
                                .bg(pal.ink)
                                .text_color(pal.canvas_bg)
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .shadow_lg()
                                .child(message),
                        ),
                );
            }
        }

        if let Some(el) = launch_overlay {
            outlet = outlet.child(el);
        }

        outlet
    }
}
