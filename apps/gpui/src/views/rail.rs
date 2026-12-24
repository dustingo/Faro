use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    canvas, div, point, px, Animation, AnimationExt, AnyElement, Context, FontWeight,
    InteractiveElement, IntoElement, MouseButton, ParentElement, PathBuilder, Rgba, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::ScrollableElement;

use crate::i18n::{t, t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::rail_sort::{
    build_ordered_bot_groups, valid_chain_upstream, ActiveRelayLike, OrderedBotGroups,
};
use crate::state::AppState;
use crate::theme::{self, Palette};
use crate::ui;
use crate::views::rail_width;

struct RailNodeData {
    current_attention: HashMap<String, i64>,
    hist_attention: HashMap<String, i64>,
    excerpts: HashMap<String, String>,
    relays: HashMap<String, ActiveRelayLike>,
}

pub struct RailDerived {
    data: RailNodeData,
    bot_map: HashMap<String, BotRecord>,
    groups: OrderedBotGroups,
    unread_count: usize,
}

fn rail_derived(app: &mut AppState) -> Rc<RailDerived> {
    if let Some((rev, lang, derived)) = &app.rail_cache {
        if *rev == app.data_rev && *lang == app.language {
            return derived.clone();
        }
    }
    let attention = app.attention_items();
    let mut current_attention: HashMap<String, i64> = HashMap::new();
    let mut hist_attention: HashMap<String, i64> = HashMap::new();
    for item in attention.iter() {
        if item.run_id.is_some() {
            *hist_attention.entry(item.bot_id.clone()).or_insert(0) += 1;
        } else {
            *current_attention.entry(item.bot_id.clone()).or_insert(0) += 1;
        }
    }
    let mut excerpts: HashMap<String, String> = HashMap::new();
    for row in &app.entries {
        excerpts
            .entry(row.bot_id.clone())
            .or_insert_with(|| row.summary.clone());
    }
    let bot_map: HashMap<String, BotRecord> = app
        .bots
        .iter()
        .map(|b| (b.id.clone(), b.clone()))
        .collect();
    let relays: HashMap<String, ActiveRelayLike> = app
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
        &app.bots,
        &app.running_bots,
        &app.running_started_at,
        &relays,
        None,
    );
    let unread_count = app.entries.iter().filter(|r| !r.read).count();
    let data = RailNodeData {
        current_attention,
        hist_attention,
        excerpts,
        relays,
    };
    let derived = Rc::new(RailDerived {
        data,
        bot_map,
        groups,
        unread_count,
    });
    app.rail_cache = Some((app.data_rev, app.language, derived.clone()));
    derived
}

pub fn render_rail(
    app: &mut AppState,
    window: &mut Window,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let pal = *theme::palette(app.theme);
    let lang = app.language;
    let vw = window.viewport_size().width.as_f32();
    let width = rail_width(vw);

    let derived = rail_derived(app);
    let data = &derived.data;
    let bot_map = &derived.bot_map;
    let groups = &derived.groups;
    let active_bot_id = if matches!(app.center, CenterMode::Bot { .. }) {
        app.active_bot().map(|b| b.id)
    } else {
        None
    };

    let unread_count = derived.unread_count;
    let center_kind = if matches!(app.center, CenterMode::Settings) {
        app.last_non_settings_center.clone()
    } else {
        app.center.clone()
    };

    // ---- rail top ----
    let top = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(4.))
        .pt(px(14.))
        .pb(px(14.))
        .pl(px(18.))
        .pr(px(14.))
        .child(
            div()
                .flex_1()
                .text_size(px(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(pal.ink)
                .child("Faro"),
        )
        .child(
            ui::with_tooltip(
                ui::icon_button("rail-commands", "search", 16., &pal, Some(pal.ink_secondary))
                    .on_click(cx.listener(|this, _ev, window, cx| {
                        this.open_command_palette(window, cx);
                    })),
                t_en(lang, "命令面板 (⌘K)", "Command palette (⌘K)"),
            ),
        )
        .child(
            ui::with_tooltip(
                ui::icon_button(
                    "rail-theme",
                    if app.theme == theme::ThemeKind::Dark {
                        "sun"
                    } else {
                        "moon"
                    },
                    15.,
                    &pal,
                    Some(pal.ink_secondary),
                )
                .on_click(cx.listener(|this, _ev, _window, cx| {
                    this.toggle_theme(cx);
                })),
                t_en(lang, "切换主题", "Toggle theme"),
            ),
        );

    // ---- top-level tiles (inbox + overview) ----
    let inbox_active = matches!(center_kind, CenterMode::Inbox);
    let overview_active = matches!(center_kind, CenterMode::Overview);
    let tile = |id: &'static str,
                icon_name: &'static str,
                label: String,
                active: bool,
                trailing: Option<AnyElement>| {
        let mut el = div()
            .id(id)
            .w_full()
            .h(px(42.))
            .px(px(12.))
            .rounded(px(12.))
            .flex()
            .items_center()
            .justify_between()
            .cursor_pointer()
            .bg(if active { pal.active_bg } else { crate::theme::clear() })
            .hover(move |s| s.bg(pal.hover_bg))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.ink)
                    .child(icons::icon(icon_name, 19., pal.ink))
                    .child(label),
            );
        if let Some(trailing) = trailing {
            el = el.child(trailing);
        }
        el
    };

    let inbox_trailing = if unread_count > 0 {
        Some(
            div()
                .text_size(px(13.))
                .text_color(pal.ink_muted)
                .child(unread_count.to_string())
                .into_any_element(),
        )
    } else {
        None
    };

    let tiles = div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .px(px(10.))
        .pb(px(10.))
        .pt(px(4.))
        .child(
            tile(
                "rail-inbox",
                "inbox",
                t_en(lang, "收件箱", "Inbox"),
                inbox_active,
                inbox_trailing,
            )
            .on_click(cx.listener(|this, _ev, _window, cx| {
                this.navigate(CenterMode::Inbox, cx);
            })),
        )
        .child(
            tile(
                "rail-overview",
                "barChart",
                t_en(lang, "数据概览", "Overview"),
                overview_active,
                None,
            )
            .on_click(cx.listener(|this, _ev, _window, cx| {
                this.navigate(CenterMode::Overview, cx);
            })),
        );

    // ---- bots tree ----
    let bot_tree = if !app.bots_expanded {
        div().into_any_element()
    } else if app.bots.is_empty() {
        div()
            .p(px(18.))
            .text_size(px(13.))
            .text_color(pal.ink_muted)
            .child(t_en(
                lang,
                "用 + 新建 Bot",
                "Click + in the upper-right corner to create a Bot",
            ))
            .into_any_element()
    } else {
        let mut visited: HashSet<String> = HashSet::new();
        let mut children: Vec<AnyElement> = Vec::new();
        for bot in &groups.running_roots {
            children.push(render_rail_node(
                app,
                data,
                bot_map,
                bot,
                0,
                true,
                &mut visited,
                &groups.children_by_parent,
                active_bot_id.as_deref(),
                &pal,
                lang,
                cx,
            ));
        }
        if !groups.running_roots.is_empty() && !groups.idle_roots.is_empty() {
            children.push(
                div()
                    .h(px(1.))
                    .w_full()
                    .my(px(6.))
                    .bg(pal.hairline_strong)
                    .opacity(0.7)
                    .into_any_element(),
            );
        }
        for bot in &groups.idle_roots {
            children.push(render_rail_node(
                app,
                data,
                bot_map,
                bot,
                0,
                true,
                &mut visited,
                &groups.children_by_parent,
                active_bot_id.as_deref(),
                &pal,
                lang,
                cx,
            ));
        }
        for bot in &app.bots {
            if !visited.contains(&bot.id) {
                children.push(render_rail_node(
                    app,
                    data,
                    bot_map,
                    bot,
                    0,
                    true,
                    &mut visited,
                    &groups.children_by_parent,
                    active_bot_id.as_deref(),
                    &pal,
                    lang,
                    cx,
                ));
            }
        }
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(children)
            .into_any_element()
    };

    let bots_head = div()
        .flex()
        .items_center()
        .justify_between()
        .pt(px(10.))
        .pb(px(4.))
        .pl(px(14.))
        .pr(px(10.))
        .border_t_1()
        .border_color(pal.hairline)
        .child(
            div()
                .id("rail-toggle-bots")
                .flex()
                .items_center()
                .gap(px(5.))
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(pal.ink_muted)
                .hover(move |s| s.text_color(pal.ink))
                .child(icons::icon(
                    if app.bots_expanded {
                        "chevronDown"
                    } else {
                        "chevronRight"
                    },
                    13.,
                    pal.ink_muted,
                ))
                .child(t(lang, "Bots"))
                .on_click(cx.listener(|this, _ev, _window, cx| {
                    this.bots_expanded = !this.bots_expanded;
                    cx.notify();
                })),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .child(ui::with_tooltip(
                    ui::icon_button("rail-import-bot", "import", 15., &pal, Some(pal.ink_secondary))
                        .on_click(cx.listener(|this, _ev, _window, cx| {
                            this.open_import_bots_modal(cx);
                        })),
                    t_en(lang, "导入 Bot 配置", "Import Bot config"),
                ))
                .child(ui::with_tooltip(
                    ui::icon_button("rail-new-bot", "plus", 19., &pal, Some(pal.ink_secondary))
                        .on_click(cx.listener(|this, _ev, _window, cx| {
                            this.open_create_bot_modal_request(cx);
                        })),
                    t_en(lang, "新建 Bot (⌘N)", "New Bot (⌘N)"),
                )),
        );

    let bots_scroll = div()
        .flex_1()
        .min_h(px(0.))
        .px(px(10.))
        .pt(px(6.))
        .pb(px(12.))
        .child(bot_tree)
        .overflow_y_scrollbar()
        .id("rail-bots-scroll");

    let hidden_followup_dock = app
        .terminal_dock
        .as_ref()
        .filter(|_| app.dock_visible_for_current().is_none())
        .cloned();

    let update_available_ver = app
        .update_result
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .filter(|r| r.update_available)
        .map(|r| r.latest.clone());

    let footer = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(8.))
        .border_t_1()
        .border_color(pal.hairline)
        .when_some(hidden_followup_dock, |this, dock| {
            let is_live = matches!(
                dock.status,
                crate::models::TerminalStatus::Starting | crate::models::TerminalStatus::Running
            );
            let dot_color = if is_live { pal.ok } else { pal.ink_muted };
            let sub = if dock.run_time.is_empty() {
                dock.bot_name.clone()
            } else {
                format!("{} · {}", dock.bot_name, dock.run_time)
            };
            this.child(
                div()
                    .id("rail-followup-return")
                    .w_full()
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(9.))
                    .bg(pal.sky_tint)
                    .border_1()
                    .border_color(pal.hairline_strong)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(pal.hover_bg))
                    .on_click(cx.listener(|this, _ev, _window, cx| {
                        this.jump_to_terminal_dock(cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .min_w(px(0.))
                            .flex_1()
                            .child(
                                div()
                                    .w(px(7.))
                                    .h(px(7.))
                                    .rounded(px(99.))
                                    .bg(dot_color)
                                    .flex_shrink_0(),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w(px(0.))
                                    .flex_1()
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(pal.ink)
                                            .truncate()
                                            .child(t_en(lang, "AI 追问进行中 · 返回", "Follow-up active · Return")),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(pal.ink_muted)
                                            .truncate()
                                            .child(sub),
                                    ),
                            ),
                    ),
            )
        })
        .when_some(
            update_available_ver.filter(|_| !app.update_banner_dismissed),
            |this, ver| {
                this.child(
                    div()
                        .id("rail-update-notice")
                        .w_full()
                        .px(px(10.))
                        .py(px(7.))
                        .rounded(px(9.))
                        .bg(pal.amber_tint)
                        .border_1()
                        .border_color(pal.hairline_strong)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(pal.hover_bg))
                        .on_click(cx.listener(|this, _ev, _window, cx| {
                            this.settings_section = "general".to_string();
                            this.navigate(CenterMode::Settings, cx);
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(7.))
                                .min_w(px(0.))
                                .flex_1()
                                .child(
                                    div()
                                        .w(px(7.))
                                        .h(px(7.))
                                        .rounded(px(99.))
                                        .bg(pal.amber)
                                        .flex_shrink_0(),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(pal.ink)
                                        .truncate()
                                        .child(if lang == UiLanguage::En {
                                            format!("Update available · v{ver}")
                                        } else {
                                            format!("发现新版本 · v{ver}")
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .id("rail-update-dismiss")
                                .w(px(18.))
                                .h(px(18.))
                                .rounded(px(5.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(move |s| s.bg(pal.active_bg))
                                .child(icons::icon("x", 11., pal.ink_muted))
                                .on_click(cx.listener(|this, _ev, _window, cx| {
                                    cx.stop_propagation();
                                    this.update_banner_dismissed = true;
                                    cx.notify();
                                })),
                        ),
                )
            },
        )
        .child(
            div()
                .id("rail-settings")
                .w_full()
                .h(px(37.))
                .px(px(10.))
                .rounded(px(10.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .cursor_pointer()
                .bg(if matches!(app.center, CenterMode::Settings | CenterMode::Automations) {
                    pal.active_bg
                } else {
                    crate::theme::clear()
                })
                .hover(move |s| s.bg(pal.hover_bg))
                .text_color(if matches!(
                    app.center,
                    CenterMode::Settings | CenterMode::Automations
                ) {
                    pal.ink
                } else {
                    pal.ink_secondary
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(icons::icon("sliders", 17., pal.ink_secondary))
                        .child(t_en(lang, "设置", "Settings")),
                )
                .on_click(cx.listener(|this, _ev, _window, cx| {
                    this.navigate(CenterMode::Settings, cx);
                })),
        );

    div()
        .id("sidebar")
        .w(px(width))
        .flex_shrink_0()
        .h_full()
        .bg(pal.rail_bg)
        .border_r_1()
        .border_color(pal.hairline)
        .flex()
        .flex_col()
        .min_h(px(0.))
        .child(top)
        .child(tiles)
        .child(bots_head)
        .child(bots_scroll)
        .child(footer)
        .into_any_element()
}

fn with_alpha(c: Rgba, alpha: f32) -> Rgba {
    Rgba { a: alpha, ..c }
}

fn render_rail_avatar(
    bot_id: &str,
    avatar_id: Option<&str>,
    rail_state: &str,
    is_relay_active: bool,
    pal: &Palette,
) -> AnyElement {
    let avatar_el = ui::avatar(avatar_id, 35.);
    let active_color = if is_relay_active || rail_state == "sending" || rail_state == "receiving" {
        pal.sky
    } else if rail_state == "running" {
        pal.amber
    } else if rail_state == "done" {
        pal.ok
    } else if rail_state == "attention" {
        pal.crit
    } else {
        return div()
            .size(px(39.))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .child(avatar_el)
            .into_any_element();
    };

    let mut wrap = div()
        .relative()
        .size(px(39.))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .child(avatar_el);

    if rail_state == "sending" || rail_state == "receiving" {
        let anim_id = SharedString::from(format!("rail-avatar-wave-{bot_id}-{rail_state}"));
        wrap = wrap.child(
            div()
                .absolute()
                .inset_0()
                .with_animation(
                    anim_id,
                    Animation::new(Duration::from_millis(950)).repeat(),
                    move |el, t| {
                        let pad = -t * 3.0;
                        let alpha = (1.0 - t) * 0.85;
                        el.child(
                            div()
                                .absolute()
                                .top(px(pad))
                                .bottom(px(pad))
                                .left(px(pad))
                                .right(px(pad))
                                .rounded(px(12. + t * 2.))
                                .border(px(1.8))
                                .border_color(with_alpha(active_color, alpha)),
                        )
                    },
                ),
        );
    } else if rail_state == "running" {
        let anim_id = SharedString::from(format!("rail-avatar-orbit-{bot_id}"));
        wrap = wrap.child(
            div()
                .absolute()
                .inset_0()
                .with_animation(
                    anim_id,
                    Animation::new(Duration::from_millis(1100)).repeat(),
                    move |el, t| {
                        let start_angle = t * std::f32::consts::TAU;
                        let sweep = std::f32::consts::TAU * 0.62;
                        el.child(
                            canvas(
                                move |_bounds, _window, _cx| {},
                                move |bounds, _, window, _| {
                                    let cx_p = bounds.origin.x.as_f32()
                                        + bounds.size.width.as_f32() * 0.5;
                                    let cy_p = bounds.origin.y.as_f32()
                                        + bounds.size.height.as_f32() * 0.5;
                                    let r = bounds.size.width.as_f32() * 0.5 - 0.5;
                                    let mut track_pb = PathBuilder::stroke(px(1.5));
                                    for i in 0..=24 {
                                        let a = (i as f32 / 24.0) * std::f32::consts::TAU;
                                        let pt = point(px(cx_p + r * a.cos()), px(cy_p + r * a.sin()));
                                        if i == 0 {
                                            track_pb.move_to(pt);
                                        } else {
                                            track_pb.line_to(pt);
                                        }
                                    }
                                    if let Ok(path) = track_pb.build() {
                                        window.paint_path(path, with_alpha(active_color, 0.22));
                                    }

                                    let mut arc_pb = PathBuilder::stroke(px(2.0));
                                    for i in 0..=18 {
                                        let a = start_angle + (i as f32 / 18.0) * sweep;
                                        let pt = point(px(cx_p + r * a.cos()), px(cy_p + r * a.sin()));
                                        if i == 0 {
                                            arc_pb.move_to(pt);
                                        } else {
                                            arc_pb.line_to(pt);
                                        }
                                    }
                                    if let Ok(path) = arc_pb.build() {
                                        window.paint_path(path, active_color);
                                    }
                                },
                            )
                            .size_full(),
                        )
                    },
                ),
        );
    } else if rail_state == "done" {
        wrap = wrap.child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(12.))
                .border(px(2.))
                .border_color(active_color),
        );
    } else if rail_state == "attention" {
        wrap = wrap.child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(12.))
                .border(px(1.5))
                .border_color(with_alpha(active_color, 0.8)),
        );
    }

    wrap.into_any_element()
}

fn render_radar_dot(bot_id: &str, color: Rgba, fast: bool) -> AnyElement {
    let dur = if fast { 750 } else { 1150 };
    div()
        .relative()
        .size(px(12.))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .child(
            div()
                .absolute()
                .inset_0()
                .with_animation(
                    SharedString::from(format!("rail-dot-pulse-{bot_id}")),
                    Animation::new(Duration::from_millis(dur)).repeat(),
                    move |el, t| {
                        let d = 6.0 + t * 6.0;
                        let alpha = (1.0 - t) * 0.55;
                        el.flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .size(px(d))
                                    .rounded(px(d * 0.5))
                                    .bg(with_alpha(color, alpha)),
                            )
                    },
                ),
        )
        .child(div().size(px(6.)).rounded(px(3.)).bg(color))
        .into_any_element()
}

fn sample_polyline(pts: &[(f32, f32)], cum: &[f32], target_dist: f32) -> (f32, f32) {
    if pts.is_empty() {
        return (0.0, 0.0);
    }
    let total = *cum.last().unwrap_or(&0.0);
    if target_dist <= 0.0 || total <= f32::EPSILON {
        return pts[0];
    }
    if target_dist >= total {
        return *pts.last().unwrap();
    }
    for i in 1..cum.len() {
        if target_dist <= cum[i] {
            let seg_len = (cum[i] - cum[i - 1]).max(f32::EPSILON);
            let frac = ((target_dist - cum[i - 1]) / seg_len).clamp(0.0, 1.0);
            let (x0, y0) = pts[i - 1];
            let (x1, y1) = pts[i];
            return (x0 + (x1 - x0) * frac, y0 + (y1 - y0) * frac);
        }
    }
    *pts.last().unwrap()
}

fn render_chain_elbow(
    bot_id: &str,
    is_last_child: bool,
    is_highlighted: bool,
    relay_phase: &str,
    pal: &Palette,
) -> AnyElement {
    let is_relaying = relay_phase == "relaying";
    let is_streaming = relay_phase == "streaming";
    let track_color = if is_relaying {
        with_alpha(pal.sky, 0.28)
    } else if is_streaming {
        with_alpha(pal.sky, 0.72)
    } else if relay_phase == "done" {
        with_alpha(pal.ok, 0.85)
    } else if is_highlighted {
        with_alpha(pal.sky, 0.55)
    } else {
        pal.hairline_strong
    };
    let arrow_base_color = if is_relaying {
        with_alpha(pal.sky, 0.45)
    } else {
        track_color
    };
    let stroke_w = if is_relaying || is_streaming || relay_phase == "done" {
        1.65
    } else {
        1.4
    };

    let hairline_strong = pal.hairline_strong;
    let sky = pal.sky;
    let paint_elbow = move |pulse_t: Option<f32>| {
        canvas(
            move |_bounds, _window, _cx| {},
            move |bounds, _, window, _| {
                let x0 = bounds.origin.x.as_f32() + 6.5;
                let y_top = bounds.origin.y.as_f32() - 2.0;
                let y_mid = bounds.origin.y.as_f32() + bounds.size.height.as_f32() * 0.5;
                let x_tip = bounds.origin.x.as_f32() + bounds.size.width.as_f32() - 1.5;
                let arrow_w = 4.2_f32;
                let arrow_h = 2.6_f32;
                let x_line_end = (x_tip - arrow_w + 0.6).max(x0 + 2.0);
                let r = 5.5_f32.min((x_line_end - x0) * 0.85).max(2.0);

                // Build equal-arc-length polyline for smooth corner travel.
                let mut pts: Vec<(f32, f32)> = Vec::with_capacity(12);
                pts.push((x0, y_top));
                pts.push((x0, y_mid - r));
                let corner_steps = 8;
                for s in 1..=corner_steps {
                    let u = s as f32 / corner_steps as f32;
                    let inv = 1.0 - u;
                    let qx = inv * inv * x0 + 2.0 * inv * u * x0 + u * u * (x0 + r);
                    let qy = inv * inv * (y_mid - r) + 2.0 * inv * u * y_mid + u * u * y_mid;
                    pts.push((qx, qy));
                }
                if x_line_end > x0 + r + 0.2 {
                    pts.push((x_line_end, y_mid));
                }

                // Base elbow stroke
                let mut pb = PathBuilder::stroke(px(stroke_w));
                for (i, &(px_x, px_y)) in pts.iter().enumerate() {
                    if i == 0 {
                        pb.move_to(point(px(px_x), px(px_y)));
                    } else {
                        pb.line_to(point(px(px_x), px(px_y)));
                    }
                }
                if let Ok(path) = pb.build() {
                    window.paint_path(path, track_color);
                }

                // Vertical trunk continuation for non-last siblings
                if !is_last_child {
                    let mut cont_pb = PathBuilder::stroke(px(1.4));
                    cont_pb.move_to(point(px(x0), px(y_mid - r)));
                    cont_pb.line_to(point(
                        px(x0),
                        px(bounds.origin.y.as_f32() + bounds.size.height.as_f32() + 4.0),
                    ));
                    if let Ok(path) = cont_pb.build() {
                        window.paint_path(path, hairline_strong);
                    }
                }

                // Tapered fiber-optic light pulse strictly hugging the elbow curve
                let mut tip_boost = 0.0_f32;
                if let Some(t) = pulse_t {
                    let travel_frac = 0.72_f32;
                    if t < travel_frac {
                        let u = (t / travel_frac).clamp(0.0, 1.0);
                        let eased = u * u * (3.0 - 2.0 * u);

                        let mut cum = Vec::with_capacity(pts.len());
                        cum.push(0.0_f32);
                        for i in 1..pts.len() {
                            let dx = pts[i].0 - pts[i - 1].0;
                            let dy = pts[i].1 - pts[i - 1].1;
                            cum.push(cum[i - 1] + (dx * dx + dy * dy).sqrt());
                        }
                        let total = *cum.last().unwrap_or(&0.0);
                        if total > 1.0 {
                            let beam_len = (total * 0.42).max(10.0);
                            let head = eased * (total + beam_len);
                            let tail = head - beam_len;

                            let segs = 10;
                            for seg in 0..segs {
                                let d0 = (tail + (seg as f32 / segs as f32) * beam_len)
                                    .clamp(0.0, total);
                                let d1 = (tail + ((seg + 1) as f32 / segs as f32) * beam_len)
                                    .clamp(0.0, total);
                                if d1 - d0 <= 0.15 {
                                    continue;
                                }
                                let frac = (seg as f32 + 0.5) / segs as f32;
                                let env = if frac < 0.82 {
                                    (frac / 0.82).powi(2)
                                } else {
                                    1.0 - 0.25 * ((frac - 0.82) / 0.18)
                                };
                                let p0 = sample_polyline(&pts, &cum, d0);
                                let p1 = sample_polyline(&pts, &cum, d1);

                                let mut glow_pb = PathBuilder::stroke(px(3.4));
                                glow_pb.move_to(point(px(p0.0), px(p0.1)));
                                glow_pb.line_to(point(px(p1.0), px(p1.1)));
                                if let Ok(path) = glow_pb.build() {
                                    window.paint_path(path, with_alpha(sky, env * 0.24));
                                }

                                let mut core_pb = PathBuilder::stroke(px(2.0));
                                core_pb.move_to(point(px(p0.0), px(p0.1)));
                                core_pb.line_to(point(px(p1.0), px(p1.1)));
                                if let Ok(path) = core_pb.build() {
                                    window.paint_path(path, with_alpha(sky, env * 0.96));
                                }
                            }

                            let dist_to_tip = (head - total).abs();
                            if dist_to_tip < beam_len * 0.6 {
                                tip_boost = (1.0 - dist_to_tip / (beam_len * 0.6)).clamp(0.0, 1.0);
                            }
                        }
                    }
                }

                // Crisp filled micro-arrowhead flush with the horizontal segment
                let arrow_color = if tip_boost > 0.01 {
                    with_alpha(sky, (0.45 + 0.55 * tip_boost).clamp(0.0, 1.0))
                } else {
                    arrow_base_color
                };
                let mut arrow_pb = PathBuilder::fill();
                arrow_pb.move_to(point(px(x_tip), px(y_mid)));
                arrow_pb.line_to(point(px(x_tip - arrow_w), px(y_mid - arrow_h)));
                arrow_pb.line_to(point(px(x_tip - arrow_w), px(y_mid + arrow_h)));
                arrow_pb.close();
                if let Ok(path) = arrow_pb.build() {
                    window.paint_path(path, arrow_color);
                }
            },
        )
        .size_full()
    };

    let container = div().w(px(18.)).min_h(px(56.)).h_full().flex_shrink_0();
    // Pulse only during the brief `relaying` handoff; settle into a calm solid line once streaming.
    if is_relaying {
        container
            .child(
                div().size_full().with_animation(
                    SharedString::from(format!("rail-elbow-beam-{bot_id}")),
                    Animation::new(Duration::from_millis(1100)).repeat(),
                    move |el, t| el.child(paint_elbow(Some(t))),
                ),
            )
            .into_any_element()
    } else {
        container.child(paint_elbow(None)).into_any_element()
    }
}

fn subtree_stats(
    bot_id: &str,
    app: &AppState,
    data: &RailNodeData,
    children_by_parent: &HashMap<String, Vec<BotRecord>>,
    seen: &mut HashSet<String>,
) -> (usize, bool) {
    let Some(children) = children_by_parent.get(bot_id) else {
        return (0, false);
    };
    let mut count = 0usize;
    let mut active = false;
    for child in children {
        if !seen.insert(child.id.clone()) {
            continue;
        }
        count += 1;
        if app.running_bots.contains(&child.id)
            || app.node_pulse.contains_key(&child.id)
            || data
                .relays
                .values()
                .any(|r| r.from_bot_id == child.id || r.to_bot_id == child.id)
        {
            active = true;
        }
        let (sub_c, sub_a) = subtree_stats(&child.id, app, data, children_by_parent, seen);
        count += sub_c;
        active |= sub_a;
    }
    (count, active)
}

fn mark_subtree_visited(
    children: &[BotRecord],
    children_by_parent: &HashMap<String, Vec<BotRecord>>,
    visited: &mut HashSet<String>,
) {
    for c in children {
        if visited.insert(c.id.clone()) {
            if let Some(sub) = children_by_parent.get(&c.id) {
                mark_subtree_visited(sub, children_by_parent, visited);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_rail_node(
    app: &AppState,
    data: &RailNodeData,
    bot_map: &HashMap<String, BotRecord>,
    bot: &BotRecord,
    depth: usize,
    is_last_child: bool,
    visited: &mut HashSet<String>,
    children_by_parent: &HashMap<String, Vec<BotRecord>>,
    active_bot_id: Option<&str>,
    pal: &Palette,
    lang: UiLanguage,
    cx: &mut Context<AppState>,
) -> AnyElement {
    if !visited.insert(bot.id.clone()) {
        return div().into_any_element();
    }
    let is_selected = active_bot_id == Some(bot.id.as_str());
    let is_running = app.running_bots.contains(&bot.id);
    let current_attn = *data.current_attention.get(&bot.id).unwrap_or(&0);
    let hist_attn = *data.hist_attention.get(&bot.id).unwrap_or(&0);
    let latest = app.latest_runs.get(&bot.id);
    let up_id = valid_chain_upstream(bot, bot_map);
    let relay = up_id
        .as_ref()
        .and_then(|up| data.relays.get(&format!("{up}->{}", bot.id)));
    let pulse = app.node_pulse.get(&bot.id);
    let relay_phase = relay.map(|r| r.phase.as_str()).unwrap_or("");
    let is_relay_active = relay_phase == "relaying" || relay_phase == "streaming";
    let has_current_issue =
        current_attn > 0 || matches!(bot.last_status.as_deref(), Some("failed") | Some("partial"));
    let rail_state = if !bot.enabled && !is_running {
        "paused"
    } else if pulse.map(|p| p.phase.as_str()) == Some("receiving") {
        "receiving"
    } else if is_running {
        "running"
    } else if pulse.map(|p| p.phase.as_str()) == Some("sending") {
        "sending"
    } else if pulse.map(|p| p.phase.as_str()) == Some("done") {
        "done"
    } else if has_current_issue {
        "attention"
    } else {
        "idle"
    };
    let rail_state_label = match rail_state {
        "running" => t(lang, "执行中"),
        "sending" => t_en(lang, "发送中", "Sending"),
        "receiving" => t_en(lang, "接收中", "Receiving"),
        "done" => t_en(lang, "刚刚完成", "Just finished"),
        "attention" => t_en(lang, "当前异常", "Current issue"),
        "paused" => t(lang, "已暂停"),
        _ => t(lang, "待命"),
    };
    let elapsed = app
        .running_started_at
        .get(&bot.id)
        .copied()
        .map(format_elapsed_seconds)
        .unwrap_or_else(|| "0s".into());
    let plain_excerpt = latest
        .map(|r| {
            crate::markdown::strip_markdown_excerpt(Some(
                r.error
                    .as_deref()
                    .filter(|e| !e.is_empty())
                    .or_else(|| data.excerpts.get(&bot.id).map(String::as_str))
                    .unwrap_or(r.output.summary.as_str()),
            ))
        })
        .unwrap_or_default();
    let sub_text = if rail_state == "sending" {
        t_en(lang, "传递信号 →", "Sending signal →")
    } else if rail_state == "receiving" && is_running {
        format!("{} · {}", t_en(lang, "协同执行中", "Chained run"), elapsed)
    } else if rail_state == "receiving" {
        t_en(lang, "接收协同…", "Receiving handoff…")
    } else if is_running {
        format!("{} · {}", t(lang, "运行中"), elapsed)
    } else if rail_state == "done" {
        t_en(lang, "✓ 协同完成", "✓ Chain done")
    } else if current_attn > 0 {
        if lang == UiLanguage::En {
            format!("{current_attn} current issue{}", if current_attn > 1 { "s" } else { "" })
        } else {
            format!("当前 {current_attn} 项异常")
        }
    } else if hist_attn > 0 {
        if lang == UiLanguage::En {
            format!(
                "{hist_attn} unread past error{}",
                if hist_attn > 1 { "s" } else { "" }
            )
        } else {
            format!("{hist_attn} 条历史异常未读")
        }
    } else if let Some(latest) = latest {
        if !plain_excerpt.is_empty() {
            plain_excerpt
        } else {
            run_status_label(lang, &latest.status)
        }
    } else {
        let type_label = icons::bot_type_label(lang, &bot.bot_type);
        if type_label == bot.name {
            t_en(lang, "尚未运行", "No runs yet")
        } else {
            type_label
        }
    };
    let sub_color = if is_relay_active || rail_state == "sending" || rail_state == "receiving" {
        pal.sky
    } else if rail_state == "done" {
        pal.ok
    } else if is_running {
        pal.amber
    } else if current_attn > 0 {
        pal.ink_secondary
    } else {
        pal.ink_muted
    };
    let show_live_dot = is_running || rail_state == "sending" || rail_state == "receiving";
    let dot_color = match rail_state {
        "sending" | "receiving" => pal.sky,
        "done" => pal.ok,
        "attention" => pal.crit,
        "running" if is_relay_active => pal.sky,
        "running" => pal.amber,
        _ => pal.ink_muted,
    };

    let row_bg = if is_relay_active || rail_state == "sending" || rail_state == "receiving" {
        pal.sky_tint
    } else if rail_state == "running" {
        pal.amber_tint
    } else if rail_state == "done" {
        with_alpha(pal.ok, 0.08)
    } else if is_selected {
        pal.active_bg
    } else {
        crate::theme::clear()
    };
    let row_border = if is_relay_active || rail_state == "sending" || rail_state == "receiving" {
        with_alpha(pal.sky, 0.38)
    } else if rail_state == "running" {
        with_alpha(pal.amber, 0.38)
    } else if rail_state == "done" {
        with_alpha(pal.ok, 0.34)
    } else if is_selected {
        pal.hairline
    } else {
        crate::theme::clear()
    };

    let accent_bar: Option<AnyElement> = match rail_state {
        "sending" | "receiving" => Some(
            div()
                .absolute()
                .left(px(2.))
                .top(px(8.))
                .bottom(px(8.))
                .w(px(3.))
                .rounded(px(2.))
                .bg(pal.sky)
                .with_animation(
                    SharedString::from(format!("rail-accent-sky-{}", bot.id)),
                    Animation::new(Duration::from_millis(850)).repeat(),
                    |el, t| {
                        let op = 0.55 + 0.45 * (0.5 - 0.5 * (t * std::f32::consts::TAU).cos());
                        el.opacity(op)
                    },
                )
                .into_any_element(),
        ),
        "running" => {
            let bar_color = if is_relay_active { pal.sky } else { pal.amber };
            Some(
                div()
                    .absolute()
                    .left(px(2.))
                    .top(px(8.))
                    .bottom(px(8.))
                    .w(px(3.))
                    .rounded(px(2.))
                    .bg(bar_color)
                    .with_animation(
                        SharedString::from(format!("rail-accent-run-{}", bot.id)),
                        Animation::new(Duration::from_millis(1200)).repeat(),
                        |el, t| {
                            let op = 0.5 + 0.5 * (0.5 - 0.5 * (t * std::f32::consts::TAU).cos());
                            el.opacity(op)
                        },
                    )
                    .into_any_element(),
            )
        }
        "done" => Some(
            div()
                .absolute()
                .left(px(2.))
                .top(px(8.))
                .bottom(px(8.))
                .w(px(3.))
                .rounded(px(2.))
                .bg(pal.ok)
                .into_any_element(),
        ),
        "attention" => Some(
            div()
                .absolute()
                .left(px(2.))
                .top(px(8.))
                .bottom(px(8.))
                .w(px(3.))
                .rounded(px(2.))
                .bg(pal.crit)
                .into_any_element(),
        ),
        _ => None,
    };

    let avatar_id = if bot.config.avatar.is_empty() {
        None
    } else {
        Some(bot.config.avatar.as_str())
    };
    let child_bots: Vec<BotRecord> = children_by_parent
        .get(&bot.id)
        .map(|list| {
            list.iter()
                .filter(|c| !visited.contains(&c.id))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let (descendant_count, subtree_active) = if child_bots.is_empty() {
        (0, false)
    } else {
        let mut seen = visited.clone();
        subtree_stats(&bot.id, app, data, children_by_parent, &mut seen)
    };
    let is_collapsed =
        !child_bots.is_empty() && app.collapsed_chains.contains(&bot.id) && !subtree_active;

    let mut item = div()
        .id(gpui::SharedString::from(format!("rail-bot-{}", bot.id)))
        .relative()
        .flex_1()
        .min_w(px(0.))
        .min_h(px(56.))
        .pl(px(12.))
        .pr(px(10.))
        .py(px(8.))
        .rounded(px(13.))
        .border_1()
        .border_color(row_border)
        .flex()
        .items_center()
        .gap(px(10.))
        .cursor_pointer()
        .bg(row_bg)
        .hover(move |s| s.bg(pal.hover_bg))
        .when(!bot.enabled && !is_running, |this| this.opacity(0.65))
        .when_some(accent_bar, |this, bar| this.child(bar))
        .child(render_rail_avatar(
            &bot.id,
            avatar_id,
            rail_state,
            is_relay_active,
            pal,
        ))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_size(px(14.))
                                .font_weight(if is_selected || is_running {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(pal.ink)
                                .child(bot.name.clone()),
                        )
                        .when(!child_bots.is_empty(), |this| {
                            let toggle_id = bot.id.clone();
                            this.child(
                                ui::with_tooltip(
                                    div()
                                        .id(SharedString::from(format!("rail-chain-toggle-{}", bot.id)))
                                        .h(px(18.))
                                        .px(px(5.))
                                        .rounded(px(5.))
                                        .flex()
                                        .items_center()
                                        .gap(px(2.))
                                        .bg(pal.pill_bg)
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(pal.active_bg))
                                        .child(icons::icon(
                                            if is_collapsed {
                                                "chevronRight"
                                            } else {
                                                "chevronDown"
                                            },
                                            11.,
                                            pal.ink_muted,
                                        ))
                                        .when(is_collapsed && descendant_count > 0, |this| {
                                            this.child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .text_color(pal.ink_muted)
                                                    .child(format!("+{descendant_count}")),
                                            )
                                        })
                                        .on_mouse_down(MouseButton::Left, |_ev, _window, cx| {
                                            cx.stop_propagation();
                                        })
                                        .on_click(cx.listener(move |this, _ev, _window, cx| {
                                            if this.collapsed_chains.contains(&toggle_id) {
                                                this.collapsed_chains.remove(&toggle_id);
                                            } else {
                                                this.collapsed_chains.insert(toggle_id.clone());
                                            }
                                            cx.notify();
                                        })),
                                    t_en(lang, "折叠/展开下游联动", "Collapse/expand chain"),
                                ),
                            )
                        })
                        .child(if show_live_dot {
                            render_radar_dot(
                                &bot.id,
                                dot_color,
                                rail_state == "sending" || rail_state == "receiving",
                            )
                        } else if rail_state == "done" {
                            div()
                                .px(px(5.))
                                .rounded(px(6.))
                                .bg(pal.ok_tint)
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(pal.ok)
                                .child("✓")
                                .into_any_element()
                        } else if !is_running && hist_attn > 0 {
                            div()
                                .px(px(5.))
                                .rounded(px(6.))
                                .bg(pal.crit_tint)
                                .text_size(px(11.))
                                .text_color(pal.crit)
                                .child(hist_attn.to_string())
                                .into_any_element()
                        } else {
                            div().into_any_element()
                        }),
                )
                .child(
                    div()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(12.5))
                        .text_color(sub_color)
                        .child(if rail_state == "paused" {
                            rail_state_label.clone()
                        } else {
                            sub_text
                        }),
                ),
        );
    let bot_id = bot.id.clone();
    let bot_for_menu = bot.clone();
    item = item
        .on_click(cx.listener(move |this, _ev, _window, cx| {
            this.show_bot(&bot_id, None, cx);
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, ev: &gpui::MouseDownEvent, _window, cx| {
                let x: f32 = ev.position.x.into();
                let y: f32 = ev.position.y.into();
                let bid = bot_for_menu.id.clone();
                let bot_clone = bot_for_menu.clone();
                this.open_bot_context_menu(
                    &bot_clone,
                    x,
                    y,
                    ContextAction::EditBotTask(bid),
                    cx,
                );
                cx.stop_propagation();
            }),
        );

    let mut node_children: Vec<AnyElement> = Vec::new();
    if let Some(up) = up_id.as_ref() {
        let is_highlighted = is_selected || active_bot_id == Some(up.as_str());
        node_children.push(render_chain_elbow(
            &bot.id,
            is_last_child,
            is_highlighted,
            relay_phase,
            pal,
        ));
    }
    node_children.push(item.into_any_element());

    let children_el = if child_bots.is_empty() {
        div().into_any_element()
    } else if is_collapsed {
        mark_subtree_visited(&child_bots, children_by_parent, visited);
        div().into_any_element()
    } else {
        let mut child_els = Vec::new();
        let total = child_bots.len();
        for (idx, child) in child_bots.iter().enumerate() {
            child_els.push(render_rail_node(
                app,
                data,
                bot_map,
                child,
                depth + 1,
                idx + 1 == total,
                visited,
                children_by_parent,
                active_bot_id,
                pal,
                lang,
                cx,
            ));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .pl(px(if depth >= 2 { 6. } else { 10. }))
            .children(child_els)
            .into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .child(div().flex().items_stretch().children(node_children))
        .child(children_el)
        .into_any_element()
}
