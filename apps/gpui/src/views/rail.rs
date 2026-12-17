use std::collections::{HashMap, HashSet};

use gpui::prelude::*;
use gpui::{
    div, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, StatefulInteractiveElement, Styled, Window,
};

use crate::i18n::{t, t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::rail_sort::{build_ordered_bot_groups, valid_chain_upstream, ActiveRelayLike};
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

pub fn render_rail(app: &AppState, window: &mut Window, cx: &mut Context<AppState>) -> AnyElement {
    let pal = *theme::palette(app.theme);
    let lang = app.language;
    let vw = window.viewport_size().width.as_f32();
    let width = rail_width(vw);

    let attention = collect_attention_items(lang, &app.bots, &app.latest_runs, &app.entries);
    let mut current_attention: HashMap<String, i64> = HashMap::new();
    let mut hist_attention: HashMap<String, i64> = HashMap::new();
    for item in &attention {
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
    let active_bot_id = if matches!(app.center, CenterMode::Bot { .. }) {
        app.active_bot().map(|b| b.id)
    } else {
        None
    };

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
    let mut group_started = app.group_run_started_at.clone();
    let groups = build_ordered_bot_groups(
        &app.bots,
        &app.running_bots,
        &app.running_started_at,
        &relays,
        Some(&mut group_started),
    );
    let data = RailNodeData {
        current_attention,
        hist_attention,
        excerpts,
        relays,
    };

    let unread_count = app.entries.iter().filter(|r| !r.read).count();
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
            ui::icon_button("rail-commands", "search", 16., &pal, Some(pal.ink_secondary))
                .on_click(cx.listener(|this, _ev, window, cx| {
                    this.open_command_palette(window, cx);
                })),
        )
        .child(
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
        );

    // ---- studio tiles (inbox + watchroom; learning center removed) ----
    let inbox_active = matches!(center_kind, CenterMode::Inbox);
    let studio_active = matches!(center_kind, CenterMode::Studio);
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
    let studio_trailing = if !app.running_bots.is_empty() {
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(pal.sky)
                .child(div().size(px(6.)).rounded(px(3.)).bg(pal.sky))
                .child(app.running_bots.len().to_string())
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
                "rail-studio",
                "radar",
                t(lang, "值班室"),
                studio_active,
                studio_trailing,
            )
            .on_click(cx.listener(|this, _ev, _window, cx| {
                this.navigate(CenterMode::Studio, cx);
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
                &data,
                &bot_map,
                bot,
                0,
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
                &data,
                &bot_map,
                bot,
                0,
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
                    &data,
                    &bot_map,
                    bot,
                    0,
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
            ui::icon_button("rail-new-bot", "plus", 19., &pal, Some(pal.ink_secondary))
                .on_click(cx.listener(|this, _ev, _window, cx| {
                    this.open_create_bot_modal_request(cx);
                })),
        );

    let bots_scroll = div()
        .id("rail-bots-scroll")
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .px(px(10.))
        .pt(px(6.))
        .pb(px(12.))
        .child(bot_tree);

    let footer = div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(8.))
        .border_t_1()
        .border_color(pal.hairline)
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

#[allow(clippy::too_many_arguments)]
fn render_rail_node(
    app: &AppState,
    data: &RailNodeData,
    bot_map: &HashMap<String, BotRecord>,
    bot: &BotRecord,
    depth: usize,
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
    let is_relay_active = relay
        .map(|r| r.phase == "relaying" || r.phase == "streaming")
        .unwrap_or(false);
    let has_current_issue =
        current_attn > 0 || matches!(bot.last_status.as_deref(), Some("failed") | Some("partial"));
    let rail_state = if !bot.enabled && !is_running {
        "paused"
    } else if pulse.map(|p| p.phase.as_str()) == Some("sending") {
        "sending"
    } else if pulse.map(|p| p.phase.as_str()) == Some("receiving") {
        "receiving"
    } else if pulse.map(|p| p.phase.as_str()) == Some("done") {
        "done"
    } else if is_running {
        "running"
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
    let sub_text = if is_running {
        t(lang, "运行中")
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
    let sub_color = if is_running {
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
        "running" => pal.amber,
        _ => pal.ink_muted,
    };

    let mut item = div()
        .id(gpui::SharedString::from(format!("rail-bot-{}", bot.id)))
        .w_full()
        .min_h(px(56.))
        .px(px(10.))
        .py(px(10.))
        .rounded(px(13.))
        .flex()
        .items_center()
        .gap(px(11.))
        .cursor_pointer()
        .bg(match rail_state {
            "running" => pal.amber_tint,
            _ if is_selected => pal.active_bg,
            _ => crate::theme::clear(),
        })
        .hover(move |s| s.bg(pal.hover_bg))
        .when(!bot.enabled && !is_running, |this| this.opacity(0.65))
        .child(ui::avatar(
            if bot.config.avatar.is_empty() {
                None
            } else {
                Some(bot.config.avatar.as_str())
            },
            35.,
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
                                .font_weight(if is_selected {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(pal.ink)
                                .child(bot.name.clone()),
                        )
                        .child(if show_live_dot {
                            div()
                                .size(px(7.))
                                .rounded(px(3.5))
                                .bg(dot_color)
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
                        .text_size(px(13.))
                        .text_color(sub_color)
                        .child(if rail_state == "paused" {
                            rail_state_label.clone()
                        } else {
                            sub_text
                        }),
                ),
        );
    if rail_state == "attention" {
        item = item.child(
            div()
                .w(px(2.))
                .h(px(28.))
                .rounded(px(1.))
                .bg(pal.crit)
                .flex_shrink_0(),
        );
    }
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
    if up_id.is_some() {
        let elbow_color = if is_relay_active { pal.sky } else { pal.hairline_strong };
        node_children.push(
            div()
                .w(px(16.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(1.))
                        .h(px(38.))
                        .bg(elbow_color)
                        .child(
                            div()
                                .w(px(5.))
                                .h(px(5.))
                                .rounded(px(2.5))
                                .bg(elbow_color)
                                .ml(px(-2.)),
                        ),
                )
                .into_any_element(),
        );
    }
    node_children.push(item.into_any_element());

    let child_bots: Vec<BotRecord> = children_by_parent
        .get(&bot.id)
        .map(|list| {
            list.iter()
                .filter(|c| !visited.contains(&c.id))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let children_el = if child_bots.is_empty() {
        div().into_any_element()
    } else {
        let mut child_els = Vec::new();
        for child in &child_bots {
            child_els.push(render_rail_node(
                app,
                data,
                bot_map,
                child,
                depth + 1,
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
            .pl(px(if depth >= 2 { 6. } else { 12. }))
            .children(child_els)
            .into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .child(div().flex().items_center().children(node_children))
        .child(children_el)
        .into_any_element()
}
