use gpui::prelude::*;
use gpui::{
    div, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::kbd::Kbd;
use gpui_component::scroll::ScrollableElement;

use crate::i18n::{t, t_en};
use crate::models::*;
use crate::state::{AppState, PaletteState};
use crate::theme::{self};
use crate::ui;

#[derive(Clone)]
enum PaletteChoice {
    Inbox,
    Overview,
    BotBuilder,
    NewBot,
    ImportBots,
    Automations,
    Settings,
    ShowBot(String),
    EditBot(String),
    ScheduleBot(String),
    RunBot(String),
}

fn base_choices(app: &AppState, query: &str) -> Vec<(String, PaletteChoice, String)> {
    let lang = app.language;
    let q = query.trim().to_lowercase();
    let mut out: Vec<(String, PaletteChoice, String)> = vec![
        (
            t_en(lang, "收件箱", "Inbox"),
            PaletteChoice::Inbox,
            "⌘I".into(),
        ),
        (
            t_en(lang, "数据概览", "Overview"),
            PaletteChoice::Overview,
            "⌘4".into(),
        ),
        (
            t_en(lang, "用 AI 创建 Bot", "Build Bot with AI"),
            PaletteChoice::BotBuilder,
            String::new(),
        ),
        (t(lang, "新建 Bot"), PaletteChoice::NewBot, "⌘N".into()),
        (
            t_en(lang, "导入 Bot 配置", "Import Bot config"),
            PaletteChoice::ImportBots,
            String::new(),
        ),
    ];
    out.extend([
        (
            t(lang, "定时计划"),
            PaletteChoice::Automations,
            String::new(),
        ),
        (
            t_en(lang, "全局设置", "Settings"),
            PaletteChoice::Settings,
            "⌘,".into(),
        ),
    ]);
    for b in &app.bots {
        out.push((
            b.name.clone(),
            PaletteChoice::ShowBot(b.id.clone()),
            String::new(),
        ));
    }
    if let Some(bot) = app.active_bot() {
        out.push((
            t_en(lang, "编辑当前 Bot", "Edit current Bot"),
            PaletteChoice::EditBot(bot.id.clone()),
            String::new(),
        ));
        out.push((
            t(lang, "运行时间"),
            PaletteChoice::ScheduleBot(bot.id.clone()),
            String::new(),
        ));
        out.push((
            if lang == crate::i18n::UiLanguage::En {
                format!("Run \"{}\" now", bot.name)
            } else {
                format!("立即运行「{}」", bot.name)
            },
            PaletteChoice::RunBot(bot.id.clone()),
            String::new(),
        ));
    }
    if !q.is_empty() {
        out.retain(|(name, _, _)| name.to_lowercase().contains(&q));
    }
    out
}

impl AppState {
    pub fn open_command_palette(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        if self.create_draft.is_some()
            || self.schedule_modal.is_some()
            || self.confirm_dialog.is_some()
            || self.compare.is_some()
            || self.model_picker.is_some()
            || matches!(self.center, CenterMode::Settings)
        {
            return;
        }
        self.remove_inputs_with_prefix("palette");
        self.palette = Some(PaletteState {
            index: 0,
            hits: Vec::new(),
            limit: 20,
            last_query: String::new(),
        });
        self.pending_focus_palette = true;
        cx.notify();
    }

    pub fn close_command_palette(&mut self, cx: &mut Context<Self>) {
        self.palette = None;
        self.remove_inputs_with_prefix("palette");
        self.pending_focus_root = true;
        cx.notify();
    }

    pub fn palette_visible_count(&self, cx: &gpui::App) -> usize {
        let Some(palette) = self.palette.as_ref() else {
            return 0;
        };
        let query = self.input_value("palette", cx);
        let base = base_choices(self, &query).len();
        let hits_shown = palette.hits.iter().take(palette.limit).count();
        let more = palette.hits.len() > palette.limit;
        base + hits_shown + if more { 1 } else { 0 }
    }

    pub fn palette_activate_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(palette) = self.palette.as_ref() else {
            return;
        };
        let idx = palette.index;
        self.palette_activate_index(idx, window, cx);
    }

    pub fn palette_activate_index(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let query = self.input_value("palette", cx);
        let base = base_choices(self, &query);
        let (hits, limit) = self
            .palette
            .as_ref()
            .map(|p| (p.hits.clone(), p.limit))
            .unwrap_or_default();
        if idx < base.len() {
            let (_, choice, _) = base[idx].clone();
            self.close_command_palette(cx);
            self.run_palette_choice(choice, window, cx);
            return;
        }
        let hit_idx = idx - base.len();
        if hit_idx < hits.iter().take(limit).count() {
            if let Some(run) = hits.get(hit_idx).cloned() {
                self.close_command_palette(cx);
                self.open_saved(&run.bot_id, run.id, cx);
            }
            return;
        }
        if hits.len() > limit {
            if let Some(p) = self.palette.as_mut() {
                p.limit += 20;
            }
            cx.notify();
        }
    }

    fn run_palette_choice(&mut self, choice: PaletteChoice, window: &mut Window, cx: &mut Context<Self>) {
        match choice {
            PaletteChoice::Inbox => self.navigate(CenterMode::Inbox, cx),
            PaletteChoice::Overview => self.navigate(CenterMode::Overview, cx),
            PaletteChoice::BotBuilder => self.open_bot_builder(cx),
            PaletteChoice::NewBot => self.open_create_bot_modal_request(cx),
            PaletteChoice::ImportBots => self.open_import_bots_modal(cx),
            PaletteChoice::Automations => self.navigate(CenterMode::Automations, cx),
            PaletteChoice::Settings => self.navigate(CenterMode::Settings, cx),
            PaletteChoice::ShowBot(id) => self.show_bot(&id, None, cx),
            PaletteChoice::EditBot(id) => {
                if let Some(bot) = self.bots.iter().find(|b| b.id == id).cloned() {
                    self.edit_task_or_inspector(&bot, cx);
                }
            }
            PaletteChoice::ScheduleBot(id) => self.open_bot_schedule(&id, cx),
            PaletteChoice::RunBot(id) => self.run_bot(&id, cx),
        }
        let _ = window;
    }

    pub fn handle_palette_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev.keystroke.key.as_str() {
            "escape" => {
                self.close_command_palette(cx);
                cx.stop_propagation();
            }
            "down" | "up" => {
                let count = self.palette_visible_count(cx);
                if count > 0 {
                    if let Some(p) = self.palette.as_mut() {
                        let step: i64 = if ev.keystroke.key == "down" { 1 } else { -1 };
                        p.index = ((p.index as i64 + step + count as i64) % count as i64) as usize;
                    }
                    cx.stop_propagation();
                    cx.notify();
                }
            }
            _ => {}
        }
        let _ = window;
    }

    pub fn render_command_palette(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let palette = self.palette.clone()?;
        let pal = *theme::palette(self.theme);
        let lang = self.language;
        let query = self.input_value("palette", cx);
        let vw = window.viewport_size().width.as_f32();
        let vh = window.viewport_size().height.as_f32();
        let w = 850.0_f32.min(vw * 0.94);
        let input_entity = self.single_input(
            "palette",
            "",
            &t_en(
                lang,
                "搜索 Bot、命令、报告和日志…",
                "Search Bots, commands, reports, and logs…",
            ),
            false,
            window,
            cx,
        );
        if self.pending_focus_palette {
            self.pending_focus_palette = false;
            input_entity.update(cx, |state, cx| state.focus(window, cx));
        }
        let input_el = ui::render_input_ref(
            &crate::state::InputRef::Single(input_entity),
            &pal,
            40.,
        );

        let base = base_choices(self, &query);
        let mut rows: Vec<(String, String)> = Vec::new();
        for (name, _, shortcut) in &base {
            rows.push((name.clone(), shortcut.clone()));
        }
        let names: std::collections::HashMap<String, String> = self
            .bots
            .iter()
            .map(|b| (b.id.clone(), b.name.clone()))
            .collect();
        let shown_hits = palette.hits.iter().take(palette.limit).collect::<Vec<_>>();
        for run in &shown_hits {
            let name = names
                .get(&run.bot_id)
                .cloned()
                .unwrap_or_else(|| run.bot_id.clone());
            let excerpt = crate::markdown::strip_markdown_excerpt(Some(&run.summary));
            let label = format!(
                "{name} · {}",
                if excerpt.is_empty() {
                    run_status_label(lang, &run.status)
                } else {
                    excerpt
                }
            );
            let time = run.finished_at.get(5..16).unwrap_or("").replace('T', " ");
            rows.push((label, time));
        }
        if palette.hits.len() > palette.limit {
            rows.push((t_en(lang, "显示更多记录", "Show more results"), String::new()));
        }

        let mut list = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .flex_1()
            .min_h(px(0.))
            .max_h(px(vh * 0.70 - 80.0))
            .p(px(8.));
        if rows.is_empty() {
            list = list.child(
                div()
                    .p(px(14.))
                    .text_size(px(13.))
                    .text_color(pal.ink_muted)
                    .child(t_en(lang, "没有匹配的命令", "No matching commands")),
            );
        }
        for (i, (label, shortcut)) in rows.iter().enumerate() {
            let active = i == palette.index;
            let idx = i;
            list = list.child(
                div()
                    .id(SharedString::from(format!("palette-row-{i}")))
                    .h(px(35.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .cursor_pointer()
                    .bg(if active {
                        pal.active_bg
                    } else {
                        crate::theme::clear()
                    })
                    .hover(move |s| s.bg(pal.hover_bg))
                    .text_size(px(14.))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if active { pal.ink } else { pal.ink_secondary })
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(label.clone()),
                    )
                    .when(!shortcut.is_empty(), |this| {
                        this.child(if idx < base.len() {
                            Kbd::label(shortcut.clone()).into_any_element()
                        } else {
                            div()
                                .text_size(px(12.))
                                .text_color(pal.ink_muted)
                                .child(shortcut.clone())
                                .into_any_element()
                        })
                    })
                    .on_click(cx.listener(move |this, _ev, window, cx| {
                        this.palette_activate_index(idx, window, cx);
                    })),
            );
        }

        let panel = div()
            .id("palette-panel")
            .w(px(w))
            .max_h(px(vh * 0.88))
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
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                this.handle_palette_key_down(ev, window, cx);
            }))
            .child(div().px(px(14.)).pt(px(12.)).pb(px(8.)).child(input_el))
            .child(ui::divider(&pal))
            .child(list.overflow_y_scrollbar().id("palette-list"));

        Some(
            div()
                .absolute()
                .inset_0()
                .bg(pal.backdrop_bg)
                .flex()
                .items_center()
                .justify_center()
                .child(ui::animate_modal_card("modal-anim-palette", panel.into_any_element()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _window, cx| {
                        this.close_command_palette(cx);
                    }),
                )
                .into_any_element(),
        )
    }
}
