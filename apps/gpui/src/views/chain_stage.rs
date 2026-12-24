use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    canvas, div, point, px, Animation, AnimationExt, AnyElement, Context, FontWeight,
    InteractiveElement, IntoElement, ParentElement, PathBuilder, Rgba, SharedString,
    StatefulInteractiveElement, Styled,
};

use crate::i18n::{t, t_en, UiLanguage};
use crate::icons;
use crate::models::{BotRecord, ChainRelayState};
use crate::rail_sort::valid_chain_upstream;
use crate::state::AppState;
use crate::theme::{self};
use crate::ui;

pub struct ChainGraph {
    pub levels: Vec<Vec<BotRecord>>,
    pub node_count: usize,
}

pub fn chain_when_label(lang: UiLanguage, when: Option<&str>) -> String {
    match when {
        Some("on_success") => t_en(lang, "仅成功时", "On success"),
        Some("on_findings") => t_en(lang, "有新发现", "On findings"),
        Some("on_failure") => t_en(lang, "失败时", "On failure"),
        Some("always") => t_en(lang, "完成后", "Always"),
        _ => t_en(lang, "异常时", "On alert"),
    }
}

pub fn would_form_chain_cycle(bots: &[BotRecord], candidate_id: &str, upstream_id: &str) -> bool {
    if upstream_id.is_empty() || upstream_id == candidate_id {
        return true;
    }
    let bot_map: HashMap<String, BotRecord> = bots
        .iter()
        .map(|b| (b.id.clone(), b.clone()))
        .collect();
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(candidate_id.to_string());
    let mut cur = Some(upstream_id.to_string());
    while let Some(id) = cur {
        if seen.contains(&id) {
            return true;
        }
        seen.insert(id.clone());
        cur = bot_map
            .get(&id)
            .and_then(|b| valid_chain_upstream(b, &bot_map));
    }
    false
}

pub fn collect_chain_graph(bots: &[BotRecord], anchor: &BotRecord) -> Option<ChainGraph> {
    let bot_map: HashMap<String, BotRecord> = bots
        .iter()
        .map(|b| (b.id.clone(), b.clone()))
        .collect();
    let mut children_map: HashMap<String, Vec<BotRecord>> = HashMap::new();
    for b in bots {
        if let Some(up) = valid_chain_upstream(b, &bot_map) {
            children_map.entry(up).or_default().push(b.clone());
        }
    }
    let mut root = anchor.clone();
    let mut guard: HashSet<String> = HashSet::new();
    guard.insert(root.id.clone());
    while let Some(up) = valid_chain_upstream(&root, &bot_map) {
        if guard.contains(&up) {
            break;
        }
        guard.insert(up.clone());
        let Some(parent) = bot_map.get(&up) else {
            break;
        };
        root = parent.clone();
    }
    let has_upstream = root.id != anchor.id;
    let has_children = children_map
        .get(&root.id)
        .map(|v| !v.is_empty())
        .unwrap_or(false);
    if !has_upstream && !has_children {
        return None;
    }
    let mut levels: Vec<Vec<BotRecord>> = Vec::new();
    let mut visited: HashSet<String> = HashSet::new();
    let mut frontier = vec![root];
    while !frontier.is_empty() && levels.len() < 5 {
        levels.push(frontier.clone());
        for b in &frontier {
            visited.insert(b.id.clone());
        }
        let mut next = Vec::new();
        for parent in &frontier {
            if let Some(children) = children_map.get(&parent.id) {
                for child in children {
                    if !visited.contains(&child.id) {
                        visited.insert(child.id.clone());
                        next.push(child.clone());
                    }
                }
            }
        }
        frontier = next;
    }
    let node_count: usize = levels.iter().map(|l| l.len()).sum();
    if node_count <= 1 {
        None
    } else {
        Some(ChainGraph { levels, node_count })
    }
}

pub fn render_chain_stage(
    app: &AppState,
    bot: &BotRecord,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let Some(graph) = collect_chain_graph(&app.bots, bot) else {
        return div().into_any_element();
    };
    let pal = *theme::palette(app.theme);
    let lang = app.language;
    let all_nodes: Vec<&BotRecord> = graph.levels.iter().flatten().collect();
    let bot_map: HashMap<String, BotRecord> = app
        .bots
        .iter()
        .map(|b| (b.id.clone(), b.clone()))
        .collect();
    let active_relays: Vec<&ChainRelayState> = app
        .active_relays
        .values()
        .filter(|r| {
            all_nodes.iter().any(|n| n.id == r.from_bot_id)
                && all_nodes.iter().any(|n| n.id == r.to_bot_id)
        })
        .collect();
    let any_running = all_nodes.iter().any(|n| app.running_bots.contains(&n.id));
    let live_relay = active_relays
        .iter()
        .find(|r| r.phase == "relaying" || r.phase == "streaming");
    let done_relay = active_relays.iter().find(|r| r.phase == "done");
    let is_live = live_relay.is_some() || any_running;

    let with_alpha = |c: Rgba, alpha: f32| Rgba { a: alpha, ..c };
    let head_status: AnyElement = if let Some(relay) = live_relay {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .py(px(2.))
            .rounded(px(10.))
            .bg(pal.sky_tint)
            .text_size(px(11.))
            .text_color(pal.sky)
            .child(
                div().size(px(6.)).rounded(px(3.)).bg(pal.sky).with_animation(
                    SharedString::from(format!("chain-head-dot-{}", bot.id)),
                    Animation::new(Duration::from_millis(900)).repeat(),
                    |el, t| {
                        let op = 0.4 + 0.6 * (0.5 - 0.5 * (t * std::f32::consts::TAU).cos());
                        el.opacity(op)
                    },
                ),
            )
            .child(if relay.reason.is_empty() {
                t(lang, "传递信号")
            } else {
                relay.reason.clone()
            })
            .into_any_element()
    } else if any_running {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .py(px(2.))
            .rounded(px(10.))
            .bg(pal.sky_tint)
            .text_size(px(11.))
            .text_color(pal.sky)
            .child(
                div().size(px(6.)).rounded(px(3.)).bg(pal.sky).with_animation(
                    SharedString::from(format!("chain-head-dot-run-{}", bot.id)),
                    Animation::new(Duration::from_millis(900)).repeat(),
                    |el, t| {
                        let op = 0.4 + 0.6 * (0.5 - 0.5 * (t * std::f32::consts::TAU).cos());
                        el.opacity(op)
                    },
                ),
            )
            .child(t_en(lang, "协同流转中…", "Chain in progress…"))
            .into_any_element()
    } else if done_relay.is_some() {
        div()
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(8.))
            .py(px(2.))
            .rounded(px(10.))
            .bg(pal.ok_tint)
            .text_size(px(11.))
            .text_color(pal.ok)
            .child(icons::icon("check", 11., pal.ok))
            .child(t(lang, "已协同完成"))
            .into_any_element()
    } else {
        div()
            .px(px(8.))
            .py(px(2.))
            .rounded(px(10.))
            .bg(pal.pill_bg)
            .text_size(px(11.))
            .text_color(pal.ink_muted)
            .child(format!("{} · {} Bot", t(lang, "待命"), graph.node_count))
            .into_any_element()
    };

    let render_node = |n: &BotRecord| -> AnyElement {
        let is_current = n.id == bot.id;
        let is_running = app.running_bots.contains(&n.id);
        let pulse = app.node_pulse.get(&n.id);
        let latest = app.latest_runs.get(&n.id);
        let is_unchanged = latest
            .and_then(|r| r.output.payload.get("delta"))
            .and_then(|v| v.as_str())
            == Some("unchanged");
        let status_text = if app.running_bots.contains(&n.id) {
            t(lang, "正在执行")
        } else if pulse.map(|p| p.phase.as_str()) == Some("sending") {
            t(lang, "传递信号")
        } else if pulse.map(|p| p.phase.as_str()) == Some("receiving") {
            t(lang, "接收协同")
        } else if pulse.map(|p| p.phase.as_str()) == Some("done") {
            t(lang, "已协同完成")
        } else if is_unchanged {
            t(lang, "无变化静默")
        } else if let Some(latest) = latest {
            if !latest.finished_at.is_empty() {
                crate::models::run_status_label(lang, &latest.status)
            } else {
                if n.enabled { t(lang, "待命") } else { t(lang, "已暂停") }
            }
        } else if n.enabled {
            t(lang, "待命")
        } else {
            t(lang, "已暂停")
        };
        let border = if is_running || matches!(pulse.map(|p| p.phase.as_str()), Some("sending") | Some("receiving"))
        {
            pal.sky
        } else if pulse.map(|p| p.phase.as_str()) == Some("done") {
            pal.ok
        } else if is_current {
            pal.hairline_strong
        } else {
            pal.hairline
        };
        let bg = if is_current { pal.active_bg } else { pal.canvas_bg };
        let nid = n.id.clone();
        let avatar_id = if n.config.avatar.is_empty() {
            None
        } else {
            Some(n.config.avatar.as_str())
        };
        let is_pulsing = matches!(
            pulse.map(|p| p.phase.as_str()),
            Some("sending") | Some("receiving")
        );
        let mut avatar_wrap = div()
            .relative()
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .child(ui::avatar(avatar_id, 26.));
        if is_running || is_pulsing {
            let ring_color = pal.sky;
            avatar_wrap = avatar_wrap.child(
                div()
                    .absolute()
                    .inset_0()
                    .with_animation(
                        SharedString::from(format!("chain-node-ring-{}", n.id)),
                        Animation::new(Duration::from_millis(1050)).repeat(),
                        move |el, t| {
                            let start_angle = t * std::f32::consts::TAU;
                            let sweep = std::f32::consts::TAU * 0.65;
                            el.child(
                                canvas(
                                    move |_bounds, _window, _cx| {},
                                    move |bounds, _, window, _| {
                                        let cx_p = bounds.origin.x.as_f32()
                                            + bounds.size.width.as_f32() * 0.5;
                                        let cy_p = bounds.origin.y.as_f32()
                                            + bounds.size.height.as_f32() * 0.5;
                                        let r = bounds.size.width.as_f32() * 0.5 - 0.5;
                                        let mut arc_pb = PathBuilder::stroke(px(1.8));
                                        for i in 0..=18 {
                                            let a = start_angle + (i as f32 / 18.0) * sweep;
                                            let pt = point(
                                                px(cx_p + r * a.cos()),
                                                px(cy_p + r * a.sin()),
                                            );
                                            if i == 0 {
                                                arc_pb.move_to(pt);
                                            } else {
                                                arc_pb.line_to(pt);
                                            }
                                        }
                                        if let Ok(path) = arc_pb.build() {
                                            window.paint_path(path, ring_color);
                                        }
                                    },
                                )
                                .size_full(),
                            )
                        },
                    ),
            );
        }
        div()
            .id(SharedString::from(format!("chain-node-{}", n.id)))
            .w_full()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(10.))
            .border_1()
            .border_color(border)
            .bg(bg)
            .cursor_pointer()
            .hover(move |s| s.border_color(pal.hairline_strong).bg(pal.hover_bg))
            .when(!n.enabled, |this| this.opacity(0.6))
            .child(avatar_wrap)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.ink)
                            .child(n.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(if is_running { pal.sky } else { pal.ink_muted })
                            .child(status_text),
                    ),
            )
            .on_click(cx.listener(move |this, _ev, _window, cx| {
                this.show_bot(&nid, None, cx);
            }))
            .into_any_element()
    };

    let mut flow = div().flex().items_stretch().gap(px(6.)).pt(px(4.));
    for (idx, col) in graph.levels.iter().enumerate() {
        if idx > 0 {
            let mut conduit_stack = div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .justify_center()
                .flex_shrink_0()
                .w(px(132.));
            for target in col {
                let parent_id = valid_chain_upstream(target, &bot_map).unwrap_or_default();
                let relay = app
                    .active_relays
                    .get(&format!("{parent_id}->{}", target.id));
                let parent_running = app.running_bots.contains(&parent_id);
                let child_running = app.running_bots.contains(&target.id);
                let phase = relay
                    .map(|r| r.phase.clone())
                    .unwrap_or_else(|| {
                        if parent_running || child_running {
                            "streaming".to_string()
                        } else {
                            "idle".to_string()
                        }
                    });
                let pill_text = match relay.map(|r| r.phase.as_str()) {
                    Some("relaying") => {
                        let r = relay.unwrap();
                        if r.item_count > 0 {
                            if lang == UiLanguage::En {
                                format!("{} signal(s)", r.item_count)
                            } else {
                                format!("{} 条信号", r.item_count)
                            }
                        } else {
                            t(lang, "传递信号")
                        }
                    }
                    Some("streaming") => t(lang, "接收协同"),
                    Some("done") => t(lang, "已协同完成"),
                    Some("skipped") => t(lang, "跳过"),
                    _ => chain_when_label(
                        lang,
                        target.config.chain_trigger.as_ref().map(|c| c.when.as_str()),
                    ),
                };
                let is_relaying = phase == "relaying";
                let active = is_relaying || phase == "streaming";
                let is_done = phase == "done";
                let track_color = if active {
                    with_alpha(pal.sky, 0.24)
                } else if is_done {
                    with_alpha(pal.ok, 0.85)
                } else {
                    pal.hairline_strong
                };
                let arrow_base_color = if active {
                    with_alpha(pal.sky, 0.5)
                } else {
                    track_color
                };
                let sky = pal.sky;
                let paint_conduit = move |pulse_t: Option<f32>| {
                    canvas(
                        move |_bounds, _window, _cx| {},
                        move |bounds, _, window, _| {
                            let x0 = bounds.origin.x.as_f32() + 2.0;
                            let x_tip = bounds.origin.x.as_f32() + bounds.size.width.as_f32() - 2.0;
                            let y_mid = bounds.origin.y.as_f32() + bounds.size.height.as_f32() * 0.5;
                            let arrow_w = 5.5_f32;
                            let arrow_h = 3.2_f32;
                            let x_line_end = (x_tip - arrow_w + 0.6).max(x0 + 2.0);
                            let total = (x_line_end - x0).max(1.0);

                            // Seamless base track line flush with arrowhead
                            let mut track_pb = PathBuilder::stroke(px(1.65));
                            track_pb.move_to(point(px(x0), px(y_mid)));
                            track_pb.line_to(point(px(x_line_end), px(y_mid)));
                            if let Ok(path) = track_pb.build() {
                                window.paint_path(path, track_color);
                            }

                            // Fiber-optic tapered light pulse with ease-in-out and calm breath pause
                            let mut tip_boost = 0.0_f32;
                            if let Some(t) = pulse_t {
                                let travel_frac = if is_relaying { 0.72_f32 } else { 0.62_f32 };
                                let peak_alpha = if is_relaying { 0.96_f32 } else { 0.70_f32 };
                                if t < travel_frac {
                                    let u = (t / travel_frac).clamp(0.0, 1.0);
                                    let eased = u * u * (3.0 - 2.0 * u);
                                    let beam_len = (total * 0.34).max(18.0);
                                    let head = eased * (total + beam_len);
                                    let tail = head - beam_len;

                                    let segs = 12;
                                    for seg in 0..segs {
                                        let d0 = (tail + (seg as f32 / segs as f32) * beam_len)
                                            .clamp(0.0, total);
                                        let d1 = (tail
                                            + ((seg + 1) as f32 / segs as f32) * beam_len)
                                            .clamp(0.0, total);
                                        if d1 - d0 <= 0.2 {
                                            continue;
                                        }
                                        let frac = (seg as f32 + 0.5) / segs as f32;
                                        let env = if frac < 0.82 {
                                            (frac / 0.82).powi(2)
                                        } else {
                                            1.0 - 0.25 * ((frac - 0.82) / 0.18)
                                        };
                                        let sx0 = x0 + d0;
                                        let sx1 = x0 + d1;

                                        let mut glow_pb = PathBuilder::stroke(px(4.2));
                                        glow_pb.move_to(point(px(sx0), px(y_mid)));
                                        glow_pb.line_to(point(px(sx1), px(y_mid)));
                                        if let Ok(path) = glow_pb.build() {
                                            window.paint_path(
                                                path,
                                                with_alpha(sky, env * peak_alpha * 0.22),
                                            );
                                        }

                                        let mut core_pb = PathBuilder::stroke(px(2.15));
                                        core_pb.move_to(point(px(sx0), px(y_mid)));
                                        core_pb.line_to(point(px(sx1), px(y_mid)));
                                        if let Ok(path) = core_pb.build() {
                                            window.paint_path(
                                                path,
                                                with_alpha(sky, env * peak_alpha),
                                            );
                                        }
                                    }

                                    let dist_to_tip = (head - total).abs();
                                    if dist_to_tip < beam_len * 0.55 {
                                        tip_boost =
                                            (1.0 - dist_to_tip / (beam_len * 0.55)).clamp(0.0, 1.0);
                                    }
                                }
                            }

                            // Crisp filled arrowhead flush with track
                            let arrow_color = if tip_boost > 0.01 {
                                with_alpha(sky, (0.5 + 0.5 * tip_boost).clamp(0.0, 1.0))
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

                let mut pill = div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .px(px(8.))
                    .py(px(2.))
                    .rounded(px(10.))
                    .bg(if active {
                        pal.sky_tint
                    } else if is_done {
                        pal.ok_tint
                    } else {
                        pal.pill_bg
                    })
                    .text_size(px(11.))
                    .text_color(if active {
                        pal.sky
                    } else if is_done {
                        pal.ok
                    } else {
                        pal.ink_secondary
                    });
                if active {
                    pill = pill.child(div().size(px(5.)).rounded(px(2.5)).bg(pal.sky));
                } else if is_done {
                    pill = pill.child(icons::icon("check", 11., pal.ok));
                }
                pill = pill.child(pill_text);

                conduit_stack = conduit_stack.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(4.))
                        .child(pill)
                        .child({
                            let track_box = div().w_full().h(px(14.));
                            if active {
                                let dur = if is_relaying { 1050 } else { 1850 };
                                let edge_id = SharedString::from(format!(
                                    "chain-conduit-beam-{}-{}",
                                    parent_id, target.id
                                ));
                                track_box.child(
                                    div().size_full().with_animation(
                                        edge_id,
                                        Animation::new(Duration::from_millis(dur)).repeat(),
                                        move |el, t| el.child(paint_conduit(Some(t))),
                                    ),
                                )
                            } else {
                                track_box.child(paint_conduit(None))
                            }
                        }),
                );
            }
            flow = flow.child(conduit_stack);
        }
        let mut col_el = div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(8.)).justify_center();
        for n in col {
            col_el = col_el.child(render_node(n));
        }
        flow = flow.child(col_el);
    }

    div()
        .w_full()
        .mb(px(18.))
        .p(px(14.))
        .rounded(px(12.))
        .border_1()
        .border_color(if is_live {
            pal.sky
        } else {
            pal.hairline
        })
        .bg(pal.well_bg)
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .mb(px(12.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.ink_secondary)
                        .child(icons::icon("spark", 13., pal.ink_secondary))
                        .child(t(lang, "协作链路")),
                )
                .child(head_status),
        )
        .child(flow)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_when_label_supports_success_in_both_languages() {
        assert_eq!(chain_when_label(UiLanguage::Zh, Some("on_success")), "仅成功时");
        assert_eq!(chain_when_label(UiLanguage::En, Some("on_success")), "On success");
    }
}
