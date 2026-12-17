use gpui::prelude::*;
use gpui::{
    actions, div, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, Styled, Window, WindowVisibility,
};

use crate::i18n::{t, t_en};
use crate::models::CenterMode;
use crate::state::AppState;
use crate::theme;
use crate::views;

actions!(
    faro,
    [
        OpenPaletteAction,
        NewBotAction,
        ShowInboxAction,
        OpenSettingsAction,
        GlobalEscapeAction,
        TerminalEscapeAction
    ]
);

impl AppState {
    pub fn attach_window_observers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        let content_el: AnyElement = if matches!(effective_center, CenterMode::Studio) {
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
                .id("content")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .min_w(px(0.))
                .overflow_y_scroll()
                .child(content)
                .into_any_element()
        };

        let mut workspace = div()
            .flex()
            .flex_row()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .overflow_hidden();
        let layout = dock_layout.unwrap_or(crate::models::TerminalLayout::Fold);
        if layout != crate::models::TerminalLayout::Focus {
            if layout == crate::models::TerminalLayout::Split && dock.is_some() {
                workspace = workspace.child(
                    div()
                        .w(px((content_area_w * 0.40).max(240.0)))
                        .flex_shrink_0()
                        .min_h(px(0.))
                        .flex()
                        .child(content_el),
                );
            } else {
                workspace = workspace.child(content_el);
            }
        }
        if let Some(dock_el) = self.render_dock(window, cx) {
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

        let outlet = div()
            .relative()
            .size_full()
            .bg(pal.canvas_bg)
            .text_color(pal.ink)
            .text_size(px(14.))
            .font_family(theme::sans_font())
            .line_height(px(21.))
            .flex()
            .flex_row()
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .key_context("Root")
            .on_action(cx.listener(|this, _: &OpenPaletteAction, window, cx| {
                this.open_command_palette(window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewBotAction, _window, cx| {
                if this.create_draft.is_none()
                    && this.schedule_modal.is_none()
                    && this.confirm_dialog.is_none()
                    && this.compare.is_none()
                    && this.palette.is_none()
                    && !matches!(this.center, CenterMode::Settings)
                {
                    this.open_create_bot_modal_request(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ShowInboxAction, _window, cx| {
                if this.create_draft.is_none()
                    && this.schedule_modal.is_none()
                    && this.confirm_dialog.is_none()
                    && this.compare.is_none()
                    && this.palette.is_none()
                {
                    this.navigate(CenterMode::Inbox, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &OpenSettingsAction, _window, cx| {
                if this.create_draft.is_none()
                    && this.schedule_modal.is_none()
                    && this.confirm_dialog.is_none()
                    && this.compare.is_none()
                    && this.palette.is_none()
                    && !matches!(this.center, CenterMode::Settings)
                {
                    this.navigate(CenterMode::Settings, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &GlobalEscapeAction, _window, cx| {
                this.handle_global_escape(cx);
            }))
            .child(rail)
            .child(canvas_col);
        let mut outlet = outlet;
        if let Some(inspector_el) = inspector {
            outlet = outlet.child(inspector_el);
        }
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

        outlet
    }
}
