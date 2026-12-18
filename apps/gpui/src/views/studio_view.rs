use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    canvas, div, fill, point, px, size, AnyElement, Context, FontWeight, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Render, StatefulInteractiveElement, Styled, Window,
};

use crate::i18n::t_en;
use crate::models::{ContextAction, ContextMenuItem, ContextMenuState};
use crate::state::AppState;
use crate::studio::canvas_view::{studio_canvas, StudioCanvasCache, StudioSnapshot};
use crate::studio::types::StudioTheme;
use crate::theme::{self};
use crate::ui;
use crate::views::rail_width;

pub struct StudioCanvasView {
    snapshot: Rc<RefCell<StudioSnapshot>>,
    cache: Rc<RefCell<StudioCanvasCache>>,
}

impl StudioCanvasView {
    pub fn new(
        snapshot: Rc<RefCell<StudioSnapshot>>,
        cache: Rc<RefCell<StudioCanvasCache>>,
    ) -> Self {
        Self { snapshot, cache }
    }

    pub fn rebind(
        &mut self,
        snapshot: Rc<RefCell<StudioSnapshot>>,
        cache: Rc<RefCell<StudioCanvasCache>>,
    ) {
        self.snapshot = snapshot;
        self.cache = cache;
    }
}

impl Render for StudioCanvasView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        studio_canvas(self.snapshot.clone(), self.cache.clone(), 0.0)
    }
}

pub fn render_studio_view(
    app: &mut AppState,
    window: &mut Window,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let pal = *theme::palette(app.theme);
    let lang = app.language;
    let viewport = window.viewport_size();
    let vw = viewport.width.as_f32();
    let vh = viewport.height.as_f32();
    let rail = rail_width(vw);
    let content_w = (vw - rail).max(1.0);
    let content_h = (vh - 98.0).max(1.0);
    let canvas_w = content_w.min(content_h * 16.0 / 9.0);
    let canvas_h = (content_w * 9.0 / 16.0).min(content_h);

    let partition = app.studio_partition();
    let floor_idx = app.prefs.studio_floor_index.min(partition.floors.len().saturating_sub(1));
    let floor = partition.floors.get(floor_idx);

    let snapshot = StudioSnapshot {
        desks: app.studio.world.desks.clone(),
        actors: app.studio.world.actors.clone(),
        pylons: app.studio.world.pylons.clone(),
        packets: app.studio.world.packets.clone(),
        planes: app.studio.world.planes.clone(),
        time_sec: app.studio.world.time_sec,
        theme: if app.theme == theme::ThemeKind::Light {
            StudioTheme::Light
        } else {
            StudioTheme::Dark
        },
        selected_bot_id: app.studio.focused_bot_id.clone(),
        unread: app.studio.unread.clone(),
        palette: pal,
    };
    let studio_theme = snapshot.theme;
    *app.studio.snapshot.borrow_mut() = snapshot;
    let studio_view = app.studio_view.clone();
    let _ = app.studio_view.update(cx, |_, cx| cx.notify());
    let backdrop_cache = app.studio.canvas.clone();
    let backdrop_tint = if studio_theme.is_light() {
        gpui::Rgba { r: 1.0, g: 1.0, b: 1.0, a: 0.28 }
    } else {
        gpui::Rgba { r: 0.04, g: 0.04, b: 0.06, a: 0.55 }
    };
    let backdrop_el = div()
        .absolute()
        .inset_0()
        .child(
            canvas(
                move |_bounds, _window, _cx| {},
                move |bounds, _, window, _cx| {
                    if let Some(img) = backdrop_cache.borrow_mut().ensure_backdrop(studio_theme) {
                        let bw = bounds.size.width.as_f32();
                        let bh = bounds.size.height.as_f32();
                        let scale = (bw / 480.0).max(bh / 270.0);
                        let w = 480.0 * scale;
                        let h = 270.0 * scale;
                        let x = bounds.origin.x.as_f32() + (bw - w) * 0.5;
                        let y = bounds.origin.y.as_f32() + (bh - h) * 0.5;
                        let rect = gpui::Bounds {
                            origin: point(px(x), px(y)),
                            size: size(px(w), px(h)),
                        };
                        let _ = window.paint_image(
                            rect,
                            rect,
                            gpui::Corners::default(),
                            img,
                            0,
                            false,
                        );
                    }
                    window.paint_quad(fill(bounds, backdrop_tint));
                },
            )
            .size_full(),
        )
        .into_any_element();
    let canvas_el = div()
        .id("faro-studio-canvas")
        .relative()
        .w(px(canvas_w))
        .h(px(canvas_h))
        .shadow_lg()
        .track_focus(&app.studio_focus)
        .key_context("StudioCanvas")
        .child(studio_view)
        .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, window, cx| {
            this.handle_studio_key_down(ev, window, cx);
        }))
        .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _window, cx| {
            let x: f32 = ev.position.x.into();
            let y: f32 = ev.position.y.into();
            let hover_id = this.studio_hit_test(x, y);
            let mut changed = false;
            for actor in &mut this.studio.world.actors {
                let next = hover_id.as_deref() == Some(actor.bot_id.as_str());
                if actor.hovered != next {
                    actor.hovered = next;
                    changed = true;
                }
            }
            if changed {
                cx.notify();
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, ev: &gpui::MouseDownEvent, window, cx| {
                window.focus(&this.studio_focus, cx);
                let x: f32 = ev.position.x.into();
                let y: f32 = ev.position.y.into();
                if let Some(bot_id) = this.studio.move_desk.clone() {
                    // Convert window coords into 480x270 logical coords of the canvas rect.
                    let Some((ox, oy, cw, ch)) = this.studio_world_to_viewport(x, y) else {
                        return;
                    };
                    let wx = ((x - ox) * 480.0 / cw).round();
                    let wy = ((y - oy) * 270.0 / ch).round();
                    let overlaps = this.studio.world.desks.iter().any(|d| {
                        d.bot_id != bot_id
                            && (wx - d.x).abs() < 48.0
                            && (wy - d.y).abs() < 41.0
                    });
                    if !(142.0..=425.0).contains(&wx)
                        || !(109.0..=237.0).contains(&wy)
                        || overlaps
                    {
                        this.toast(t_en(
                            this.language,
                            "请选择办公区内不与其他工位重叠的空位",
                            "Pick an empty spot in the office that does not overlap other desks",
                        ));
                        return;
                    }
                    this.prefs
                        .desk_positions
                        .insert(bot_id.clone(), [wx, wy]);
                    this.save_prefs();
                    this.studio.move_desk = None;
                    this.toast(t_en(this.language, "工位已保存", "Desk position saved"));
                    this.sync_studio(cx);
                    cx.notify();
                    return;
                }
                if let Some(hit) = this.studio_hit_test(x, y) {
                    this.show_bot(&hit, None, cx);
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, ev: &gpui::MouseDownEvent, _window, cx| {
                let x: f32 = ev.position.x.into();
                let y: f32 = ev.position.y.into();
                let Some(hit) = this.studio_hit_test(x, y) else {
                    return;
                };
                let Some(bot) = this.bots.iter().find(|b| b.id == hit).cloned() else {
                    return;
                };
                this.open_studio_context_menu(&bot, x, y, cx);
            }),
        );

    // ---- HUD ----
    let running = app.running_bots.len();
    let mut parts: Vec<String> = vec![if lang == crate::i18n::UiLanguage::En {
        format!("{} on duty", partition.active_count)
    } else {
        format!("{} 在岗", partition.active_count)
    }];
    if running > 0 {
        parts.push(if lang == crate::i18n::UiLanguage::En {
            format!("{running} running")
        } else {
            format!("{running} 运行中")
        });
    }
    if partition.paused_count > 0 {
        parts.push(if lang == crate::i18n::UiLanguage::En {
            format!("{} paused", partition.paused_count)
        } else {
            format!("{} 已暂停", partition.paused_count)
        });
    }
    let status_text = parts.join(" · ");

    let mut hud_left = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(15.))
                .h(px(36.))
                .rounded(px(18.))
                .bg(pal.inspector_bg)
                .border_1()
                .border_color(pal.hairline_strong)
                .child(
                    div()
                        .size(px(7.))
                        .rounded(px(3.5))
                        .bg(if running > 0 { pal.sky } else { pal.ink_muted }),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(pal.ink)
                        .child(status_text),
                ),
        );

    if partition.floors.len() > 1 {
        let mut tabs = div()
            .flex()
            .items_center()
            .gap(px(3.))
            .p(px(2.))
            .rounded(px(18.))
            .bg(pal.inspector_bg)
            .border_1()
            .border_color(pal.hairline_strong);
        for f in &partition.floors {
            let idx = f.floor_index;
            let active = idx == floor_idx;
            let mut btn = div()
                .id(gpui::SharedString::from(format!("studio-floor-{idx}")))
                .h(px(22.))
                .px(px(9.))
                .rounded(px(11.))
                .flex()
                .items_center()
                .gap(px(5.))
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if active { pal.ink } else { pal.ink_muted })
                .bg(if active { pal.active_bg } else { crate::theme::clear() });
            if f.has_running {
                btn = btn.child(div().size(px(6.)).rounded(px(3.)).bg(pal.sky));
            }
            btn = btn.child(f.label.clone()).on_click(cx.listener(move |this, _ev, _window, cx| {
                if idx == this.prefs.studio_floor_index {
                    return;
                }
                this.studio.move_desk = None;
                this.prefs.studio_floor_index = idx;
                this.save_prefs();
                this.sync_studio(cx);
                cx.notify();
            }));
            tabs = tabs.child(btn);
        }
        hud_left = hud_left.child(tabs);
    }

    let hud = div()
        .absolute()
        .top(px(12.))
        .left(px(16.))
        .right(px(16.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .child(hud_left);

    // ---- Empty banner ----
    let empty_banner = if app.bots.is_empty() {
        Some(
            div()
                .absolute()
                .bottom(px(18.))
                .left(px(0.))
                .right(px(0.))
                .flex()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(14.))
                        .py(px(7.))
                        .rounded(px(20.))
                        .bg(pal.inspector_bg)
                        .border_1()
                        .border_color(pal.hairline_strong)
                        .text_size(px(13.))
                        .text_color(pal.ink)
                        .child(t_en(
                            lang,
                            "选择 AI 任务或本机脚本，创建后点「立即运行」试跑。",
                            "Create an AI or script Bot, then click Run now to try it.",
                        ))
                        .child(
                            ui::button(
                                "studio-new-bot",
                                t_en(lang, "新建第一个 Bot", "Create first Bot"),
                                &pal,
                                ui::BtnKind::Primary,
                                false,
                            )
                            .h(px(26.))
                            .px(px(10.))
                            .rounded(px(8.))
                            .on_click(cx.listener(|this, _ev, _window, cx| {
                                this.open_create_bot_modal_request(cx);
                            })),
                        ),
                )
                .into_any_element(),
        )
    } else if partition.active_count == 0 {
        Some(
            div()
                .absolute()
                .bottom(px(18.))
                .left(px(0.))
                .right(px(0.))
                .flex()
                .justify_center()
                .child(
                    div()
                        .px(px(14.))
                        .py(px(7.))
                        .rounded(px(20.))
                        .bg(pal.inspector_bg)
                        .border_1()
                        .border_color(pal.hairline_strong)
                        .text_size(px(13.))
                        .text_color(pal.ink)
                        .child(if lang == crate::i18n::UiLanguage::En {
                            format!(
                                "All {} Bots are paused. Enable one to join the Watchroom.",
                                partition.paused_count
                            )
                        } else {
                            format!(
                                "当前 {} 个 Bot 均已暂停，启用后即进入值班室",
                                partition.paused_count
                            )
                        }),
                )
                .into_any_element(),
        )
    } else {
        None
    };

    let _ = floor;
    let backdrop = if app.theme == theme::ThemeKind::Light {
        gpui::rgb(0xd8d0c0)
    } else {
        gpui::rgb(0x15141a)
    };
    let mut root = div()
        .relative()
        .flex_1()
        .min_h(px(0.))
        .w_full()
        .bg(backdrop)
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .child(backdrop_el)
        .child(canvas_el)
        .child(hud);
    if let Some(banner) = empty_banner {
        root = root.child(banner);
    }
    root.into_any_element()
}

impl AppState {
    pub fn handle_studio_key_down(
        &mut self,
        ev: &gpui::KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = ev.keystroke.key.as_str();
        if matches!(key, "left" | "up" | "right" | "down") {
            let mut ordered: Vec<(String, f32, f32)> = self
                .studio
                .world
                .actors
                .iter()
                .map(|a| (a.bot_id.clone(), a.y, a.x))
                .collect();
            if ordered.is_empty() {
                return;
            }
            ordered.sort_by(|a, b| {
                a.1.partial_cmp(&b.1)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal))
            });
            let cur = self
                .studio
                .focused_bot_id
                .as_ref()
                .and_then(|id| ordered.iter().position(|(bid, _, _)| bid == id));
            let step: i64 = if matches!(key, "right" | "down") { 1 } else { -1 };
            let next = match cur {
                Some(i) => ((i as i64 + step + ordered.len() as i64) % ordered.len() as i64) as usize,
                None => if step > 0 { 0 } else { ordered.len() - 1 },
            };
            self.studio.focused_bot_id = Some(ordered[next].0.clone());
            cx.stop_propagation();
            cx.notify();
        } else if matches!(key, "enter" | " ") {
            if let Some(id) = self.studio.focused_bot_id.clone() {
                cx.stop_propagation();
                self.show_bot(&id, None, cx);
            }
        }
    }

    pub fn open_studio_context_menu(
        &mut self,
        bot: &crate::models::BotRecord,
        x: f32,
        y: f32,
        cx: &mut Context<Self>,
    ) {
        let pal = *theme::palette(self.theme);
        let _ = pal;
        let lang = self.language;
        let items = vec![
            ContextMenuItem::action(
                t_en(lang, "名字与形象", "Name & avatar"),
                "sliders",
                ContextAction::StudioOpenBotSettings(bot.id.clone()),
            ),
            ContextMenuItem::action(
                t_en(lang, "移动工位", "Move desk"),
                "panelRight",
                ContextAction::StudioMoveDesk(bot.id.clone()),
            ),
            ContextMenuItem::action(
                t_en(lang, "恢复自动布局", "Restore auto layout"),
                "history",
                ContextAction::StudioResetDesk(bot.id.clone()),
            ),
        ];
        self.open_context_menu(
            ContextMenuState {
                x,
                y,
                header_title: bot.name.clone(),
                header_sub: String::new(),
                items,
            },
            cx,
        );
    }
}
