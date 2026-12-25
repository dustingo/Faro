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

fn paint_conduit(pulse_t: Option<f32>, track_color: Rgba, arrow_base: Rgba, sky: Rgba) -> AnyElement {
    let wa = |c: Rgba, a: f32| Rgba { a, ..c };
    canvas(|_, _, _| {}, move |bounds, _, window, _| {
        let x0 = bounds.origin.x.as_f32() + 2.0;
        let x_tip = bounds.origin.x.as_f32() + bounds.size.width.as_f32() - 2.0;
        let y_mid = bounds.origin.y.as_f32() + bounds.size.height.as_f32() * 0.5;
        let (arrow_w, arrow_h) = (5.5_f32, 3.2_f32);
        let x_end = (x_tip - arrow_w + 0.6).max(x0 + 2.0);
        let total = (x_end - x0).max(1.0);

        let mut tp = PathBuilder::stroke(px(1.65));
        tp.move_to(point(px(x0), px(y_mid)));
        tp.line_to(point(px(x_end), px(y_mid)));
        if let Ok(path) = tp.build() { window.paint_path(path, track_color); }

        let mut tip_boost = 0.0_f32;
        if let Some(t) = pulse_t.filter(|t| *t < 0.72) {
            let u = (t / 0.72).clamp(0.0, 1.0);
            let beam = (total * 0.34).max(18.0);
            let head = (u * u * (3.0 - 2.0 * u)) * (total + beam);
            let tail = head - beam;
            for seg in 0..12 {
                let d0 = (tail + (seg as f32 / 12.0) * beam).clamp(0.0, total);
                let d1 = (tail + ((seg + 1) as f32 / 12.0) * beam).clamp(0.0, total);
                if d1 - d0 <= 0.2 { continue; }
                let frac = (seg as f32 + 0.5) / 12.0;
                let env = if frac < 0.82 { (frac / 0.82).powi(2) } else { 1.0 - 0.25 * ((frac - 0.82) / 0.18) };
                for (w, a) in [(4.2, env * 0.96 * 0.22), (2.15, env * 0.96)] {
                    let mut pb = PathBuilder::stroke(px(w));
                    pb.move_to(point(px(x0 + d0), px(y_mid)));
                    pb.line_to(point(px(x0 + d1), px(y_mid)));
                    if let Ok(path) = pb.build() { window.paint_path(path, wa(sky, a)); }
                }
            }
            let dist = (head - total).abs();
            if dist < beam * 0.55 { tip_boost = (1.0 - dist / (beam * 0.55)).clamp(0.0, 1.0); }
        }
        let arrow_color = if tip_boost > 0.01 { wa(sky, (0.5 + 0.5 * tip_boost).clamp(0.0, 1.0)) } else { arrow_base };
        let mut ap = PathBuilder::fill();
        ap.move_to(point(px(x_tip), px(y_mid)));
        ap.line_to(point(px(x_tip - arrow_w), px(y_mid - arrow_h)));
        ap.line_to(point(px(x_tip - arrow_w), px(y_mid + arrow_h)));
        ap.close();
        if let Ok(path) = ap.build() { window.paint_path(path, arrow_color); }
    }).size_full().into_any_element()
}

pub fn render_chain_stage(app: &AppState, bot: &BotRecord, cx: &mut Context<AppState>) -> AnyElement {
    let bot_map = build_bot_map(&app.bots);
    let Some(graph) = collect_chain_graph_with_map(&app.bots, &bot_map, bot) else { return div().into_any_element() };
    let (pal, lang) = (*theme::palette(app.theme), app.language);
    let all_nodes: Vec<&BotRecord> = graph.levels.iter().flatten().copied().collect();
    let wa = |c: Rgba, a: f32| Rgba { a, ..c };
    let active_relays: Vec<_> = app.active_relays.values()
        .filter(|r| all_nodes.iter().any(|n| n.id == r.from_bot_id) && all_nodes.iter().any(|n| n.id == r.to_bot_id)).collect();
    let any_running = all_nodes.iter().any(|n| app.running_bots.contains(&n.id));
    let live_relay = active_relays.iter().find(|r| matches!(r.phase.as_str(), "relaying" | "streaming"));
    let done_relay = active_relays.iter().find(|r| r.phase == "done");
    let is_live = live_relay.is_some() || any_running;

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
        let pulse_phase = app.node_pulse.get(&n.id).map(|p| p.phase.as_str());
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
            Some(ui::spinner(SharedString::from(format!("chain-node-spin-{}", n.id)), 13., wa(pal.sky, 0.18), pal.sky))
        } else if is_done {
            Some(icons::icon("check", 12., pal.ok).into_any_element())
        } else { None };
        ui::hstack(10.).id(SharedString::from(format!("chain-node-{}", n.id))).w_full().px(px(12.)).py(px(8.))
            .rounded(px(10.)).border_1().border_color(border).bg(bg).cursor_pointer()
            .hover(move |s| s.border_color(pal.hairline_strong).bg(pal.hover_bg)).when(!n.enabled, |el| el.opacity(0.6))
            .child(div().size(px(28.)).flex().items_center().justify_center().flex_shrink_0()
                .child(ui::avatar((!n.config.avatar.is_empty()).then_some(n.config.avatar.as_str()), 26.)))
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
                let parent_id = valid_chain_upstream(target, &bot_map).unwrap_or_default();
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
                let sky = pal.sky;
                let box_el = if is_rel {
                    let eid = SharedString::from(format!("chain-conduit-beam-{parent_id}-{}", target.id));
                    div().w_full().h(px(14.)).child(div().size_full().with_animation(eid, Animation::new(Duration::from_millis(1050)).repeat(), move |el, t| el.child(paint_conduit(Some(t), track, arrow, sky))))
                } else {
                    div().w_full().h(px(14.)).child(paint_conduit(None, track, arrow, sky))
                };
                stack = stack.child(ui::vstack(4.).items_center().child(pill).child(box_el));
            }
            flow = flow.child(stack);
        }
        let mut col_el = ui::vstack(8.).flex_1().min_w(px(0.)).justify_center();
        for &n in col { col_el = col_el.child(render_node(n)); }
        flow = flow.child(col_el);
    }

    ui::vstack(0.).w_full().mb(px(18.)).p(px(14.)).rounded(px(12.))
        .border_1().border_color(if is_live { wa(pal.sky, 0.38) } else { pal.hairline }).bg(pal.well_bg)
        .child(ui::row_between(12.).mb(px(12.))
            .child(ui::hstack(6.).text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink_secondary)
                .child(icons::icon("spark", 13., pal.ink_secondary)).child(t(lang, "协作链路")))
            .child(head_status))
        .child(flow).into_any_element()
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
