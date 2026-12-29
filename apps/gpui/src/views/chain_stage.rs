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
use crate::models::{run_status_label, BotRecord};
use crate::rail_sort::valid_chain_upstream;
use crate::state::AppState;
use crate::theme;
use crate::ui;

pub struct ChainGraph<'a> {
    pub levels: Vec<Vec<&'a BotRecord>>,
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

fn build_bot_map(bots: &[BotRecord]) -> HashMap<String, BotRecord> {
    bots.iter().map(|b| (b.id.clone(), b.clone())).collect()
}

pub fn would_form_chain_cycle(bots: &[BotRecord], candidate_id: &str, upstream_id: &str) -> bool {
    if upstream_id.is_empty() || upstream_id == candidate_id { return true; }
    let bot_map = build_bot_map(bots);
    let mut seen: HashSet<String> = HashSet::from([candidate_id.to_string()]);
    let mut cur = Some(upstream_id.to_string());
    while let Some(id) = cur {
        if !seen.insert(id.clone()) { return true; }
        cur = bot_map.get(&id).and_then(|b| valid_chain_upstream(b, &bot_map));
    }
    false
}

pub fn collect_chain_graph<'a>(bots: &'a [BotRecord], anchor: &'a BotRecord) -> Option<ChainGraph<'a>> {
    let bot_map = build_bot_map(bots);
    collect_chain_graph_with_map(bots, &bot_map, anchor)
}

fn collect_chain_graph_with_map<'a>(bots: &'a [BotRecord], bot_map: &HashMap<String, BotRecord>, anchor: &'a BotRecord) -> Option<ChainGraph<'a>> {
    let mut children_map: HashMap<String, Vec<&'a BotRecord>> = HashMap::new();
    for b in bots {
        if let Some(up) = valid_chain_upstream(b, bot_map) {
            children_map.entry(up).or_default().push(b);
        }
    }
    let mut root = anchor;
    let mut guard: HashSet<&str> = HashSet::from([root.id.as_str()]);
    while let Some(up) = valid_chain_upstream(root, bot_map) {
        let Some(parent) = bots.iter().find(|b| b.id == up) else { break };
        if !guard.insert(parent.id.as_str()) { break; }
        root = parent;
    }
    if root.id == anchor.id && children_map.get(&root.id).is_none_or(Vec::is_empty) { return None; }
    let (mut levels, mut visited, mut frontier) = (Vec::new(), HashSet::new(), vec![root]);
    while !frontier.is_empty() && levels.len() < 5 {
        for b in &frontier { visited.insert(b.id.as_str()); }
        let mut next = Vec::new();
        for p in &frontier {
            if let Some(children) = children_map.get(&p.id) {
                for &c in children {
                    if visited.insert(c.id.as_str()) { next.push(c); }
                }
            }
        }
        levels.push(frontier);
        frontier = next;
    }
    let node_count: usize = levels.iter().map(Vec::len).sum();
    (node_count > 1).then_some(ChainGraph { levels, node_count })
}

#[derive(Clone, Copy, Debug)]
enum ConduitMotion { Static, Relaying(f32), Streaming(f32) }

fn paint_circle(window: &mut gpui::Window, cx_p: f32, cy_p: f32, r: f32, color: Rgba) {
    let mut pb = PathBuilder::fill();
    let tau = std::f32::consts::TAU;
    for i in 0..10usize {
        let a = (i as f32 / 10.0) * tau;
        let p = point(px(cx_p + r * a.cos()), px(cy_p + r * a.sin()));
        if i == 0 { pb.move_to(p); } else { pb.line_to(p); }
    }
    pb.close();
    if let Ok(path) = pb.build() { window.paint_path(path, color); }
}

fn paint_conduit(motion: ConduitMotion, track_color: Rgba, chevron_base: Rgba, sky: Rgba) -> AnyElement {
    let wa = |c: Rgba, a: f32| Rgba { a, ..c };
    canvas(|_, _, _| {}, move |bounds, _, window, _| {
        let x0 = bounds.origin.x.as_f32() + 2.0;
        let x_tip = bounds.origin.x.as_f32() + bounds.size.width.as_f32() - 2.5;
        let y_mid = bounds.origin.y.as_f32() + bounds.size.height.as_f32() * 0.5;
        let x_end = (x_tip - 1.5).max(x0 + 2.0);
        let total = (x_end - x0).max(1.0);

        let mut tp = PathBuilder::stroke(px(1.25));
        tp.move_to(point(px(x0), px(y_mid)));
        tp.line_to(point(px(x_end), px(y_mid)));
        if let Ok(path) = tp.build() { window.paint_path(path, track_color); }

        let mut chev_boost = 0.0_f32;
        let comet_cfg = match motion {
            ConduitMotion::Static => None,
            ConduitMotion::Relaying(t) if t < 0.78 => Some(((t / 0.78).clamp(0.0, 1.0), (total * 0.34).clamp(10.0, 22.0), 0.92_f32, 0.32_f32, 0.35_f32)),
            ConduitMotion::Streaming(t) if t < 0.88 => Some(((t / 0.88).clamp(0.0, 1.0), (total * 0.42).clamp(12.0, 24.0), 0.44_f32, 0.16_f32, 0.16_f32)),
            _ => None,
        };
        if let Some((u, beam, core_a, halo_a, chev_gain)) = comet_cfg {
            let fade_in = (u / 0.12).clamp(0.0, 1.0);
            let fade_out = ((1.0 - u) / 0.16).clamp(0.0, 1.0);
            let env_global = fade_in * fade_out;
            let eased = u * u * (3.0 - 2.0 * u);
            let head = eased * total;
            let tail = (head - beam).max(0.0);
            let span = (head - tail).max(0.0);
            if span > 0.4 {
                for seg in 0..8 {
                    let f0 = seg as f32 / 8.0;
                    let f1 = (seg + 1) as f32 / 8.0;
                    let d0 = tail + f0 * span;
                    let d1 = tail + f1 * span;
                    let mid = (f0 + f1) * 0.5;
                    let a = env_global * core_a * mid.powi(2) * 0.58;
                    let mut pb = PathBuilder::stroke(px(1.4));
                    pb.move_to(point(px(x0 + d0), px(y_mid)));
                    pb.line_to(point(px(x0 + d1), px(y_mid)));
                    if let Ok(path) = pb.build() { window.paint_path(path, wa(sky, a)); }
                }
            }
            if env_global > 0.02 {
                let hx = x0 + head;
                paint_circle(window, hx, y_mid, 3.4, wa(sky, halo_a * env_global));
                paint_circle(window, hx, y_mid, 1.8, wa(sky, core_a * env_global));
            }
            let dist = (total - head).max(0.0);
            let hit = (1.0 - dist / beam.max(10.0)).clamp(0.0, 1.0);
            chev_boost = hit * chev_gain * fade_in;
        }
        let chev_color = if chev_boost > 0.01 {
            wa(sky, (chevron_base.a + chev_boost).clamp(0.0, 1.0))
        } else { chevron_base };
        let mut cp = PathBuilder::stroke(px(1.35));
        cp.move_to(point(px(x_tip - 4.0), px(y_mid - 3.2)));
        cp.line_to(point(px(x_tip), px(y_mid)));
        cp.line_to(point(px(x_tip - 4.0), px(y_mid + 3.2)));
        if let Ok(path) = cp.build() { window.paint_path(path, chev_color); }
    }).size_full().into_any_element()
}

fn conduit_element(id_key: String, phase: &str, track: Rgba, arrow: Rgba, sky: Rgba, reduced_motion: bool, h_px: f32) -> AnyElement {
    let wrap = div().w_full().h(px(h_px));
    if !reduced_motion && phase == "relaying" {
        wrap.child(div().size_full().with_animation(
            SharedString::from(format!("chain-conduit-beam-{id_key}")),
            Animation::new(Duration::from_millis(1050)).repeat(),
            move |el, t| el.child(paint_conduit(ConduitMotion::Relaying(t), track, arrow, sky)),
        )).into_any_element()
    } else if !reduced_motion && phase == "streaming" {
        wrap.child(div().size_full().with_animation(
            SharedString::from(format!("chain-conduit-stream-{id_key}")),
            Animation::new(Duration::from_millis(2400)).repeat(),
            move |el, t| el.child(paint_conduit(ConduitMotion::Streaming(t), track, arrow, sky)),
        )).into_any_element()
    } else {
        wrap.child(paint_conduit(ConduitMotion::Static, track, arrow, sky)).into_any_element()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CompactSlot {
    level_idx: usize,
    bot_id: String,
    overflow_count: usize,
}

fn select_compact_level_nodes(
    levels: &[Vec<&BotRecord>],
    current_bot_id: &str,
    active_ids: &HashSet<&str>,
    narrow: bool,
) -> (Vec<CompactSlot>, bool) {
    let mut all_slots = Vec::with_capacity(levels.len());
    for (idx, col) in levels.iter().enumerate() {
        let rep = col.iter().copied().find(|n| n.id == current_bot_id)
            .or_else(|| col.iter().copied().find(|n| active_ids.contains(n.id.as_str())))
            .or_else(|| col.first().copied());
        if let Some(node) = rep {
            all_slots.push(CompactSlot {
                level_idx: idx,
                bot_id: node.id.clone(),
                overflow_count: col.len().saturating_sub(1),
            });
        }
    }
    if narrow && all_slots.len() > 3 {
        let last_idx = all_slots.len() - 1;
        let cur_idx = all_slots.iter().position(|s| s.bot_id == current_bot_id);
        let mut keep = vec![0usize];
        if let Some(ci) = cur_idx {
            if ci != 0 && ci != last_idx { keep.push(ci); }
        }
        if !keep.contains(&last_idx) { keep.push(last_idx); }
        if keep.len() == 2 && last_idx >= 2 { keep.insert(1, 1); }
        let compressed: Vec<CompactSlot> = keep.into_iter().map(|i| all_slots[i].clone()).collect();
        return (compressed, true);
    }
    (all_slots, false)
}

pub fn render_chain_banner(app: &AppState, bot: &BotRecord, viewport_w: f32, cx: &mut Context<AppState>) -> AnyElement {
    let bot_map = build_bot_map(&app.bots);
    let Some(graph) = collect_chain_graph_with_map(&app.bots, &bot_map, bot) else { return div().into_any_element() };
    let root_id = graph.levels[0][0].id.clone();
    let all_nodes: Vec<&BotRecord> = graph.levels.iter().flatten().copied().collect();
    let any_running = all_nodes.iter().any(|n| app.running_bots.contains(&n.id));
    let has_live_relay = app.active_relays.values().any(|r| {
        matches!(r.phase.as_str(), "relaying" | "streaming")
            && all_nodes.iter().any(|n| n.id == r.from_bot_id)
            && all_nodes.iter().any(|n| n.id == r.to_bot_id)
    });
    let is_live = any_running || has_live_relay;
    let show_full = (is_live && !app.chain_stage_collapsed_live.contains(&root_id))
        || app.chain_stage_expanded.contains(&root_id);
    if show_full {
        return render_chain_stage_inner(app, &bot_map, &graph, bot, &root_id, is_live, cx);
    }
    render_compact_chain_strip(app, &bot_map, &graph, bot, &root_id, viewport_w < 900.0, cx)
}

fn render_compact_chain_strip(
    app: &AppState,
    bot_map: &HashMap<String, BotRecord>,
    graph: &ChainGraph<'_>,
    bot: &BotRecord,
    root_id: &str,
    narrow: bool,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let (pal, lang) = (*theme::palette(app.theme), app.language);
    let wa = |c: Rgba, a: f32| Rgba { a, ..c };
    let active_ids: HashSet<&str> = app.running_bots.iter().map(String::as_str)
        .chain(app.node_pulse.iter().filter(|(_, p)| matches!(p.phase.as_str(), "sending" | "receiving")).map(|(k, _)| k.as_str()))
        .collect();
    let (slots, elided) = select_compact_level_nodes(&graph.levels, &bot.id, &active_ids, narrow);
    let name_max_w = if narrow { 92.0 } else { 132.0 };
    let pipe_w = if narrow { 24.0 } else { 34.0 };

    let mut row = ui::hstack(6.).flex_1().min_w(px(0.)).overflow_hidden();
    for (idx, slot) in slots.iter().enumerate() {
        if idx > 0 {
            let prev = &slots[idx - 1];
            let jumped = elided && slot.level_idx > prev.level_idx + 1;
            if jumped {
                row = row.child(div().px(px(5.)).py(px(1.)).rounded(px(6.)).bg(pal.pill_bg)
                    .text_size(px(11.)).text_color(pal.ink_muted).flex_shrink_0().child("…"));
            }
            let target_bot = bot_map.get(&slot.bot_id);
            let parent_id = target_bot.and_then(|t| valid_chain_upstream(t, bot_map)).unwrap_or_else(|| prev.bot_id.clone());
            let relay = app.active_relays.get(&format!("{parent_id}->{}", slot.bot_id));
            let phase = relay.map(|r| r.phase.as_str()).unwrap_or_else(|| {
                if app.running_bots.contains(&parent_id) || app.running_bots.contains(&slot.bot_id) { "streaming" } else { "idle" }
            });
            let (is_rel, is_str, is_done) = (phase == "relaying", phase == "streaming", phase == "done");
            let track = if is_rel { wa(pal.sky, 0.28) } else if is_str { wa(pal.sky, 0.68) } else if is_done { wa(pal.ok, 0.85) } else { pal.hairline_strong };
            let arrow = if is_rel { wa(pal.sky, 0.5) } else { track };
            row = row.child(div().w(px(pipe_w)).flex_shrink_0().child(
                conduit_element(format!("mini-{parent_id}-{}", slot.bot_id), phase, track, arrow, pal.sky, app.reduced_motion, 14.),
            ));
        }

        let Some(node) = bot_map.get(&slot.bot_id) else { continue };
        let is_cur = node.id == bot.id;
        let is_run = app.running_bots.contains(&node.id);
        let pulse = app.node_pulse.get(&node.id);
        let pulse_phase = pulse.map(|p| p.phase.as_str());
        let is_active = is_run || matches!(pulse_phase, Some("sending" | "receiving"));
        let is_done = pulse_phase == Some("done");
        let is_issue = !is_active && !is_done && matches!(node.last_status.as_deref(), Some("failed" | "partial"));
        let nid = node.id.clone();

        let badge: Option<AnyElement> = if is_active {
            Some(ui::spinner_opt(SharedString::from(format!("mini-spin-{}", node.id)), 11., wa(pal.sky, 0.2), pal.sky, app.reduced_motion))
        } else if is_done {
            let chk = icons::icon("check", 11., pal.ok).into_any_element();
            if let Some(p) = pulse.filter(|p| !p.settled) {
                Some(ui::animate_one_shot_settle(SharedString::from(format!("mini-done-{}-{}", node.id, p.ts)), chk, 2.0, app.reduced_motion))
            } else { Some(chk) }
        } else if is_issue {
            Some(ui::status_dot(6., pal.crit).into_any_element())
        } else { None };

        let border = if is_active { wa(pal.sky, 0.36) } else if is_done { wa(pal.ok, 0.36) } else if is_cur { pal.hairline_strong } else { theme::clear() };
        let bg = if is_cur { pal.active_bg } else if is_active { wa(pal.sky, 0.08) } else if is_done { wa(pal.ok, 0.08) } else { theme::clear() };
        let has_approval_gate = node.config.chain_trigger.as_ref().is_some_and(|t| t.enabled && t.require_approval);
        let is_wait_node = app.pending_approvals.iter().any(|a| a.child_bot_id == node.id);
        let mini_mood = if matches!(pulse_phase, Some("sending" | "receiving")) { ui::AvatarMood::Relaying }
            else if is_run { ui::AvatarMood::Working }
            else if is_wait_node { ui::AvatarMood::Waiting }
            else if is_done && pulse.is_some_and(|p| !p.settled) { ui::AvatarMood::Done }
            else if !node.enabled { ui::AvatarMood::Paused }
            else { ui::AvatarMood::Idle };
        let chip = ui::hstack(6.).id(SharedString::from(format!("mini-chain-node-{}", node.id)))
            .h(px(28.)).pl(px(5.)).pr(px(8.)).rounded(px(8.)).border_1().border_color(border).bg(bg)
            .flex_shrink_0().cursor_pointer().hover(move |s| s.bg(pal.hover_bg))
            .child(ui::animated_avatar(
                format!("mini-av-{}", node.id),
                (!node.config.avatar.is_empty()).then_some(node.config.avatar.as_str()),
                20., mini_mood, &pal, app.reduced_motion, None,
            ))
            .child(div().max_w(px(name_max_w)).truncate().text_size(px(12.))
                .font_weight(if is_cur || is_active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                .text_color(if is_cur || is_active { pal.ink } else { pal.ink_secondary }).child(node.name.clone()))
            .when(has_approval_gate, |el| el.child(icons::icon("shield", 11., pal.amber)))
            .when_some(badge, |el, b| el.child(b))
            .on_click(cx.listener(move |this, _, _, cx| this.show_bot(&nid, None, cx)));
        row = row.child(chip);

        if slot.overflow_count > 0 {
            let siblings = graph.levels.get(slot.level_idx)
                .map(|col| col.iter().filter(|n| n.id != node.id).map(|n| n.name.as_str()).collect::<Vec<_>>().join("、"))
                .unwrap_or_default();
            let tip = if siblings.is_empty() { t_en(lang, "同层分支", "Sibling branches") } else { siblings };
            row = row.child(ui::with_tooltip(
                div().id(SharedString::from(format!("mini-chain-more-{}", slot.level_idx)))
                    .h(px(22.)).px(px(6.)).rounded(px(6.)).bg(pal.pill_bg).flex().items_center()
                    .flex_shrink_0().text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(pal.ink_muted)
                    .child(format!("+{}", slot.overflow_count)),
                tip,
            ));
        }
    }

    let rid_expand = root_id.to_string();
    ui::row_between(8.).w_full().h(px(42.)).px(px(10.)).mb(px(14.)).rounded(px(11.))
        .border_1().border_color(pal.hairline).bg(pal.well_bg)
        .child(ui::hstack(7.).flex_1().min_w(px(0.)).overflow_hidden()
            .child(icons::icon("spark", 12., pal.ink_muted))
            .child(row))
        .child(ui::with_tooltip(
            ui::hstack(3.).id("chain-banner-expand").h(px(24.)).px(px(7.)).rounded(px(7.))
                .flex_shrink_0().cursor_pointer().text_size(px(11.5)).text_color(pal.ink_muted)
                .hover(move |s| s.bg(pal.hover_bg).text_color(pal.ink))
                .when(!narrow, |el| el.child(format!("{} Bot", graph.node_count)))
                .child(icons::icon("chevronDown", 13., pal.ink_muted))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.chain_stage_collapsed_live.remove(&rid_expand);
                    this.chain_stage_expanded.insert(rid_expand.clone());
                    cx.notify();
                })),
            t_en(lang, "展开协作链路", "Expand chain"),
        ))
        .into_any_element()
}

#[allow(dead_code)]
pub fn render_chain_stage(app: &AppState, bot: &BotRecord, cx: &mut Context<AppState>) -> AnyElement {
    let bot_map = build_bot_map(&app.bots);
    let Some(graph) = collect_chain_graph_with_map(&app.bots, &bot_map, bot) else { return div().into_any_element() };
    let root_id = graph.levels[0][0].id.clone();
    let all_nodes: Vec<&BotRecord> = graph.levels.iter().flatten().copied().collect();
    let any_running = all_nodes.iter().any(|n| app.running_bots.contains(&n.id));
    let has_live = any_running || app.active_relays.values().any(|r| matches!(r.phase.as_str(), "relaying" | "streaming") && all_nodes.iter().any(|n| n.id == r.from_bot_id) && all_nodes.iter().any(|n| n.id == r.to_bot_id));
    render_chain_stage_inner(app, &bot_map, &graph, bot, &root_id, has_live, cx)
}

fn render_chain_stage_inner(
    app: &AppState, bot_map: &HashMap<String, BotRecord>, graph: &ChainGraph<'_>,
    bot: &BotRecord, root_id: &str, is_live: bool, cx: &mut Context<AppState>,
) -> AnyElement {
    let (pal, lang) = (*theme::palette(app.theme), app.language);
    let all_nodes: Vec<&BotRecord> = graph.levels.iter().flatten().copied().collect();
    let wa = |c: Rgba, a: f32| Rgba { a, ..c };
    let active_relays: Vec<_> = app.active_relays.values()
        .filter(|r| all_nodes.iter().any(|n| n.id == r.from_bot_id) && all_nodes.iter().any(|n| n.id == r.to_bot_id)).collect();
    let any_running = all_nodes.iter().any(|n| app.running_bots.contains(&n.id));
    let live_relay = active_relays.iter().find(|r| matches!(r.phase.as_str(), "relaying" | "streaming"));
    let done_relay = active_relays.iter().find(|r| r.phase == "done");

    let head_status = if let Some(relay) = live_relay {
        ui::hstack(6.).px(px(8.)).py(px(2.)).rounded(px(10.)).bg(pal.sky_tint).text_size(px(11.)).text_color(pal.sky)
            .child(ui::status_dot(6., pal.sky))
            .child(if relay.reason.is_empty() { t(lang, "传递信号") } else { relay.reason.clone() }).into_any_element()
    } else if any_running {
        ui::hstack(6.).px(px(8.)).py(px(2.)).rounded(px(10.)).bg(pal.sky_tint).text_size(px(11.)).text_color(pal.sky)
            .child(ui::status_dot(6., pal.sky)).child(t_en(lang, "协同流转中…", "Chain in progress…")).into_any_element()
    } else if done_relay.is_some() {
        ui::hstack(5.).px(px(8.)).py(px(2.)).rounded(px(10.)).bg(pal.ok_tint).text_size(px(11.)).text_color(pal.ok)
            .child(icons::icon("check", 11., pal.ok)).child(t(lang, "已协同完成")).into_any_element()
    } else {
        ui::badge_pill(format!("{} · {} Bot", t(lang, "待命"), graph.node_count), pal.pill_bg, pal.ink_muted).text_size(px(11.)).into_any_element()
    };

    let render_node = |n: &BotRecord| -> AnyElement {
        let (is_cur, is_run) = (n.id == bot.id, app.running_bots.contains(&n.id));
        let pulse = app.node_pulse.get(&n.id);
        let pulse_phase = pulse.map(|p| p.phase.as_str());
        let latest = app.latest_runs.get(&n.id);
        let unchanged = latest.and_then(|r| r.output.payload.get("delta")).and_then(|v| v.as_str()) == Some("unchanged");
        let status_text = if is_run { t(lang, "正在执行") }
            else if pulse_phase == Some("sending") { t(lang, "传递信号") }
            else if pulse_phase == Some("receiving") { t(lang, "接收协同") }
            else if pulse_phase == Some("done") { t(lang, "已协同完成") }
            else if unchanged { t(lang, "无变化静默") }
            else if let Some(l) = latest.filter(|l| !l.finished_at.is_empty()) { run_status_label(lang, &l.status) }
            else if n.enabled { t(lang, "待命") } else { t(lang, "已暂停") };
        let is_active = is_run || matches!(pulse_phase, Some("sending" | "receiving"));
        let is_done = pulse_phase == Some("done");
        let border = if is_active { wa(pal.sky, 0.34) } else if is_done { wa(pal.ok, 0.34) } else if is_cur { pal.hairline_strong } else { pal.hairline };
        let bg = if is_active && !is_cur { wa(pal.sky, 0.05) } else if is_done && !is_cur { wa(pal.ok, 0.05) } else if is_cur { pal.active_bg } else { pal.canvas_bg };
        let nid = n.id.clone();
        let trailing = if is_active {
            Some(ui::spinner_opt(SharedString::from(format!("chain-node-spin-{}", n.id)), 13., wa(pal.sky, 0.18), pal.sky, app.reduced_motion))
        } else if is_done {
            let chk = icons::icon("check", 12., pal.ok).into_any_element();
            if let Some(p) = pulse.filter(|p| !p.settled) {
                Some(ui::animate_one_shot_settle(SharedString::from(format!("chain-done-{}-{}", n.id, p.ts)), chk, 2.5, app.reduced_motion))
            } else { Some(chk) }
        } else { None };
        let is_wait_node = app.pending_approvals.iter().any(|a| a.child_bot_id == n.id);
        let chain_mood = if matches!(pulse_phase, Some("sending" | "receiving")) { ui::AvatarMood::Relaying }
            else if is_run { ui::AvatarMood::Working }
            else if is_wait_node { ui::AvatarMood::Waiting }
            else if is_done && pulse.is_some_and(|p| !p.settled) { ui::AvatarMood::Done }
            else if !n.enabled { ui::AvatarMood::Paused }
            else { ui::AvatarMood::Idle };
        ui::hstack(10.).id(SharedString::from(format!("chain-node-{}", n.id))).w_full().px(px(12.)).py(px(8.))
            .rounded(px(10.)).border_1().border_color(border).bg(bg).cursor_pointer()
            .hover(move |s| s.border_color(pal.hairline_strong).bg(pal.hover_bg)).when(!n.enabled, |el| el.opacity(0.6))
            .child(div().size(px(28.)).flex().items_center().justify_center().flex_shrink_0()
                .child(ui::animated_avatar(
                    format!("chain-av-{}", n.id),
                    (!n.config.avatar.is_empty()).then_some(n.config.avatar.as_str()),
                    26., chain_mood, &pal, app.reduced_motion, None,
                )))
            .child(ui::vstack(0.).flex_1().min_w(px(0.))
                .child(div().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(n.name.clone()))
                .child(div().text_size(px(11.)).text_color(if is_active { pal.sky } else if is_done { pal.ok } else { pal.ink_muted }).child(status_text)))
            .when_some(trailing, |el, t| el.child(t))
            .on_click(cx.listener(move |this, _, _, cx| this.show_bot(&nid, None, cx))).into_any_element()
    };

    let mut flow = div().flex().items_stretch().gap(px(6.)).pt(px(4.));
    for (idx, col) in graph.levels.iter().enumerate() {
        if idx > 0 {
            let mut stack = ui::vstack(8.).justify_center().flex_shrink_0().w(px(132.));
            for target in col {
                let parent_id = valid_chain_upstream(target, bot_map).unwrap_or_default();
                let relay = app.active_relays.get(&format!("{parent_id}->{}", target.id));
                let phase = relay.map(|r| r.phase.as_str()).unwrap_or_else(|| {
                    if app.running_bots.contains(&parent_id) || app.running_bots.contains(&target.id) { "streaming" } else { "idle" }
                });
                let pill_text = match relay.map(|r| r.phase.as_str()) {
                    Some("relaying") => {
                        let c = relay.map(|r| r.item_count).unwrap_or(0);
                        if c == 0 { t(lang, "传递信号") }
                        else if lang == UiLanguage::En { format!("{c} signal(s)") } else { format!("{c} 条信号") }
                    }
                    Some("streaming") => t(lang, "接收协同"),
                    Some("done") => t(lang, "已协同完成"),
                    Some("skipped") => t(lang, "跳过"),
                    _ => chain_when_label(lang, target.config.chain_trigger.as_ref().map(|c| c.when.as_str())),
                };
                let (is_rel, is_str, is_done) = (phase == "relaying", phase == "streaming", phase == "done");
                let active = is_rel || is_str;
                let track = if is_rel { wa(pal.sky, 0.26) } else if is_str { wa(pal.sky, 0.72) } else if is_done { wa(pal.ok, 0.85) } else { pal.hairline_strong };
                let arrow = if is_rel { wa(pal.sky, 0.5) } else { track };
                let pill = ui::hstack(5.).px(px(8.)).py(px(2.)).rounded(px(10.)).text_size(px(11.))
                    .bg(if active { pal.sky_tint } else if is_done { pal.ok_tint } else { pal.pill_bg })
                    .text_color(if active { pal.sky } else if is_done { pal.ok } else { pal.ink_secondary })
                    .when(active, |el| el.child(ui::status_dot(5., pal.sky)))
                    .when(!active && is_done, |el| el.child(icons::icon("check", 11., pal.ok)))
                    .child(pill_text);
                let box_el = conduit_element(format!("{parent_id}-{}", target.id), phase, track, arrow, pal.sky, app.reduced_motion, 14.);
                stack = stack.child(ui::vstack(4.).items_center().child(pill).child(box_el));
            }
            flow = flow.child(stack);
        }
        let mut col_el = ui::vstack(8.).flex_1().min_w(px(0.)).justify_center();
        for &n in col { col_el = col_el.child(render_node(n)); }
        flow = flow.child(col_el);
    }

    let rid_collapse = root_id.to_string();
    ui::vstack(0.).w_full().mb(px(16.)).p(px(14.)).rounded(px(12.))
        .border_1().border_color(if is_live { wa(pal.sky, 0.38) } else { pal.hairline }).bg(pal.well_bg)
        .child(ui::row_between(12.).mb(px(12.))
            .child(ui::hstack(6.).text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink_secondary)
                .child(icons::icon("spark", 13., pal.ink_secondary)).child(t(lang, "协作链路")))
            .child(ui::hstack(6.).child(head_status)
                .child(ui::with_tooltip(
                    ui::button("chain-banner-collapse", t_en(lang, "收起", "Compact"), &pal, ui::BtnKind::Ghost, false)
                        .h(px(22.)).px(px(7.)).text_size(px(11.5))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.chain_stage_expanded.remove(&rid_collapse);
                            if is_live { this.chain_stage_collapsed_live.insert(rid_collapse.clone()); }
                            cx.notify();
                        })),
                    t_en(lang, "收起为单行迷你图", "Collapse to compact mini-graph"),
                ))))
        .child(flow).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot(id: &str) -> BotRecord {
        BotRecord {
            id: id.into(), name: id.into(), description: String::new(), bot_type: "cli_task".into(),
            enabled: true, config: crate::models::BotConfig::default(), spec: None,
            created_at: String::new(), updated_at: String::new(), last_run_at: None, last_status: None,
            last_focus_count: 0, last_secondary_count: 0, last_error: None,
        }
    }

    #[test]
    fn chain_when_label_supports_success_in_both_languages() {
        assert_eq!(chain_when_label(UiLanguage::Zh, Some("on_success")), "仅成功时");
        assert_eq!(chain_when_label(UiLanguage::En, Some("on_success")), "On success");
    }

    #[test]
    fn compact_level_nodes_collapses_fanout_and_compresses_narrow_deep_chains() {
        let (a, b1, b2, c, d) = (bot("a"), bot("b1"), bot("b2"), bot("c"), bot("d"));
        let levels = vec![vec![&a], vec![&b1, &b2], vec![&c], vec![&d]];
        let active: HashSet<&str> = HashSet::from(["b2"]);

        let (wide, elided_wide) = select_compact_level_nodes(&levels, "a", &active, false);
        assert!(!elided_wide);
        assert_eq!(wide.len(), 4);
        assert_eq!(wide[1].bot_id, "b2"); // prefers active sibling
        assert_eq!(wide[1].overflow_count, 1);

        let (narrow, elided_narrow) = select_compact_level_nodes(&levels, "c", &active, true);
        assert!(elided_narrow);
        assert_eq!(narrow.len(), 3);
        assert_eq!(narrow.iter().map(|s| s.bot_id.as_str()).collect::<Vec<_>>(), vec!["a", "c", "d"]);
    }
}
