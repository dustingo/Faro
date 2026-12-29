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
use crate::rail_sort::{build_ordered_bot_groups, valid_chain_upstream, ActiveRelayLike, OrderedBotGroups};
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

fn with_alpha(c: Rgba, a: f32) -> Rgba { Rgba { a, ..c } }

fn rail_derived(app: &mut AppState) -> Rc<RailDerived> {
    if let Some((rev, lang, d)) = &app.rail_cache {
        if *rev == app.data_rev && *lang == app.language { return d.clone(); }
    }
    let (mut cur_a, mut hist_a) = (HashMap::new(), HashMap::new());
    for item in app.attention_items().iter() {
        let map = if item.run_id.is_some() { &mut hist_a } else { &mut cur_a };
        *map.entry(item.bot_id.clone()).or_insert(0) += 1;
    }
    let mut excerpts: HashMap<String, String> = HashMap::new();
    for row in &app.entries {
        excerpts.entry(row.bot_id.clone()).or_insert_with(|| row.summary_plain.clone());
    }
    let bot_map: HashMap<String, BotRecord> = app.bots.iter().map(|b| (b.id.clone(), b.clone())).collect();
    let relays: HashMap<String, ActiveRelayLike> = app.active_relays.iter().map(|(k, v)| (k.clone(), ActiveRelayLike {
        from_bot_id: v.from_bot_id.clone(), to_bot_id: v.to_bot_id.clone(), phase: v.phase.clone(), ts: v.ts,
    })).collect();
    let groups = build_ordered_bot_groups(&app.bots, &app.running_bots, &app.running_started_at, &relays, None);
    let unread_count = app.entries.iter().filter(|r| !r.read).count();
    let derived = Rc::new(RailDerived { data: RailNodeData { current_attention: cur_a, hist_attention: hist_a, excerpts, relays }, bot_map, groups, unread_count });
    app.rail_cache = Some((app.data_rev, app.language, derived.clone()));
    derived
}

pub fn render_rail(app: &mut AppState, window: &mut Window, cx: &mut Context<AppState>) -> AnyElement {
    let (pal, lang, width) = (*theme::palette(app.theme), app.language, rail_width(window.viewport_size().width.as_f32()));
    let derived = rail_derived(app);
    let (data, bot_map, groups) = (&derived.data, &derived.bot_map, &derived.groups);
    let active_bot_id = matches!(app.center, CenterMode::Bot { .. }).then(|| app.active_bot().map(|b| b.id)).flatten();
    let center_kind = if matches!(app.center, CenterMode::Settings) { &app.last_non_settings_center } else { &app.center };

    let top = ui::row_between(4.).pt(px(14.)).pb(px(14.)).pl(px(18.)).pr(px(14.))
        .child(div().flex_1().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child("Faro"))
        .child(ui::with_tooltip(ui::icon_button("rail-commands", "search", 16., &pal, Some(pal.ink_secondary))
            .on_click(cx.listener(|this, _, window, cx| this.open_command_palette(window, cx))), t_en(lang, "命令面板 (⌘K)", "Command palette (⌘K)")))
        .child(ui::with_tooltip(ui::icon_button("rail-theme", if app.theme == theme::ThemeKind::Dark { "sun" } else { "moon" }, 15., &pal, Some(pal.ink_secondary))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_theme(cx))), t_en(lang, "切换主题", "Toggle theme")));

    let tile = |id: &'static str, icon: &'static str, label: String, active: bool, trailing: Option<AnyElement>| {
        ui::row_between(8.).id(id).w_full().h(px(42.)).px(px(12.)).rounded(px(12.)).cursor_pointer()
            .bg(if active { pal.active_bg } else { theme::clear() }).hover(move |s| s.bg(pal.hover_bg))
            .child(ui::hstack(9.).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(icons::icon(icon, 19., pal.ink)).child(label))
            .when_some(trailing, |el, t| el.child(t))
    };
    let unread_el = (derived.unread_count > 0).then(|| div().text_size(px(13.)).text_color(pal.ink_muted).child(derived.unread_count.to_string()).into_any_element());
    let tiles = ui::vstack(2.).px(px(10.)).pb(px(10.)).pt(px(4.))
        .child(tile("rail-inbox", "inbox", t_en(lang, "收件箱", "Inbox"), matches!(center_kind, CenterMode::Inbox), unread_el)
            .on_click(cx.listener(|this, _, _, cx| this.navigate(CenterMode::Inbox, cx))))
        .child(tile("rail-overview", "barChart", t_en(lang, "数据概览", "Overview"), matches!(center_kind, CenterMode::Overview), None)
            .on_click(cx.listener(|this, _, _, cx| this.navigate(CenterMode::Overview, cx))));

    let bot_tree = if !app.bots_expanded { div().into_any_element() }
        else if app.bots.is_empty() {
            div().p(px(18.)).text_size(px(13.)).text_color(pal.ink_muted)
                .child(t_en(lang, "用 + 新建 Bot", "Click + in the upper-right corner to create a Bot")).into_any_element()
        } else {
            let (mut visited, mut children) = (HashSet::new(), Vec::new());
            for b in &groups.running_roots {
                children.push(render_rail_node(app, data, bot_map, b, 0, true, true, &mut visited, &groups.children_by_parent, active_bot_id.as_deref(), &pal, lang, cx));
            }
            if !groups.running_roots.is_empty() && !groups.idle_roots.is_empty() {
                children.push(div().h(px(1.)).w_full().my(px(6.)).bg(pal.hairline_strong).opacity(0.7).into_any_element());
            }
            let buckets = crate::rail_sort::partition_idle_roots_by_group(&groups.idle_roots);
            let is_flat = buckets.len() == 1 && buckets[0].0.is_empty();
            if is_flat {
                for b in buckets[0].1.iter().chain(app.bots.iter()) {
                    if !visited.contains(&b.id) {
                        children.push(render_rail_node(app, data, bot_map, b, 0, true, true, &mut visited, &groups.children_by_parent, active_bot_id.as_deref(), &pal, lang, cx));
                    }
                }
            } else {
                fn subtree_has_issue(bot: &BotRecord, data: &RailNodeData, cbp: &HashMap<String, Vec<BotRecord>>, seen: &mut HashSet<String>) -> bool {
                    if !seen.insert(bot.id.clone()) { return false; }
                    if *data.current_attention.get(&bot.id).unwrap_or(&0) > 0 || matches!(bot.last_status.as_deref(), Some("failed" | "partial")) {
                        return true;
                    }
                    cbp.get(&bot.id).is_some_and(|ch| ch.iter().any(|c| subtree_has_issue(c, data, cbp, seen)))
                }
                for (gi, (group_name, roots)) in buckets.iter().enumerate() {
                    let display_label = if group_name.is_empty() { t_en(lang, "未分组", "Ungrouped") } else { group_name.clone() };
                    let collapse_key = if group_name.is_empty() { "__ungrouped__".to_string() } else { group_name.clone() };
                    let is_collapsed = app.prefs.collapsed_groups.iter().any(|g| g == &collapse_key);
                    let mut issue_seen = HashSet::new();
                    let has_issue = is_collapsed && roots.iter().any(|r| subtree_has_issue(r, data, &groups.children_by_parent, &mut issue_seen));
                    let show_top_rule = gi > 0 || !groups.running_roots.is_empty();
                    let ck = collapse_key.clone();
                    let hdr = ui::row_between(6.)
                        .id(SharedString::from(format!("rail-folder-{gi}")))
                        .w_full().px(px(10.)).pt(if show_top_rule { px(10.) } else { px(4.) }).pb(px(5.))
                        .mt(if show_top_rule { px(8.) } else { px(0.) })
                        .when(show_top_rule, |el| el.border_t_1().border_color(pal.hairline))
                        .rounded(px(7.))
                        .cursor_pointer().hover(move |s| s.bg(pal.hover_bg))
                        .child(div().truncate().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD)
                            .text_color(if is_collapsed { pal.ink_secondary } else { pal.ink }).child(display_label))
                        .child(ui::hstack(6.).flex_shrink_0()
                            .when(has_issue, |el| el.child(ui::status_dot(6., pal.crit)))
                            .when(is_collapsed, |el| el.child(
                                div().px(px(5.)).py(px(1.)).rounded(px(6.)).bg(pal.pill_bg)
                                    .text_size(px(10.5)).font_weight(FontWeight::MEDIUM).text_color(pal.ink_muted)
                                    .child(roots.len().to_string()),
                            ))
                            .child(icons::icon("folder", 14., if is_collapsed { pal.ink_secondary } else { pal.ink_muted })))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(pos) = this.prefs.collapsed_groups.iter().position(|g| g == &ck) {
                                this.prefs.collapsed_groups.remove(pos);
                            } else {
                                this.prefs.collapsed_groups.push(ck.clone());
                            }
                            this.prefs.save_async(&this.paths.data_dir);
                            cx.notify();
                        }));
                    children.push(hdr.into_any_element());
                    if is_collapsed {
                        for r in roots {
                            visited.insert(r.id.clone());
                            if let Some(ch) = groups.children_by_parent.get(&r.id) {
                                mark_subtree_visited(ch, &groups.children_by_parent, &mut visited);
                            }
                        }
                    } else {
                        for r in roots {
                            if !visited.contains(&r.id) {
                                children.push(render_rail_node(app, data, bot_map, r, 0, true, true, &mut visited, &groups.children_by_parent, active_bot_id.as_deref(), &pal, lang, cx));
                            }
                        }
                    }
                }
                for b in &app.bots {
                    if !visited.contains(&b.id) {
                        children.push(render_rail_node(app, data, bot_map, b, 0, true, true, &mut visited, &groups.children_by_parent, active_bot_id.as_deref(), &pal, lang, cx));
                    }
                }
            }
            ui::vstack(4.).children(children).into_any_element()
        };

    let bots_head = ui::row_between(8.).pt(px(10.)).pb(px(4.)).pl(px(14.)).pr(px(10.)).border_t_1().border_color(pal.hairline)
        .child(ui::hstack(5.).id("rail-toggle-bots").cursor_pointer().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD)
            .text_color(pal.ink_muted).hover(move |s| s.text_color(pal.ink))
            .child(icons::icon(if app.bots_expanded { "chevronDown" } else { "chevronRight" }, 13., pal.ink_muted)).child(t(lang, "Bots"))
            .on_click(cx.listener(|this, _, _, cx| { this.bots_expanded = !this.bots_expanded; cx.notify(); })))
        .child(ui::hstack(2.)
            .child(ui::with_tooltip(ui::icon_button("rail-import-bot", "import", 15., &pal, Some(pal.ink_secondary))
                .on_click(cx.listener(|this, _, _, cx| this.open_import_bots_modal(cx))), t_en(lang, "导入 Bot 配置", "Import Bot config")))
            .child(ui::with_tooltip(
                ui::icon_button("rail-new-bot", "plus", 19., &pal, Some(pal.ink_secondary))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                        let (x, y): (f32, f32) = (ev.position.x.into(), ev.position.y.into());
                        let lang = this.language;
                        let mut items = vec![
                            ContextMenuItem::action(t_en(lang, "用 AI 一句话搭建", "Build with AI"), "spark", ContextAction::OpenBotBuilder),
                            ContextMenuItem::action(t_en(lang, "手动新建 Bot (⌘N)", "New Bot (⌘N)"), "plus", ContextAction::OpenCreateBot),
                            ContextMenuItem::divider(),
                        ];
                        for tpl in crate::templates::STARTER_TEMPLATES {
                            let label = if lang == UiLanguage::En { tpl.menu_en } else { tpl.menu_zh };
                            items.push(ContextMenuItem::action(label, tpl.icon, ContextAction::ImportStarterTemplate(tpl.id.into())));
                        }
                        items.push(ContextMenuItem::divider());
                        items.push(ContextMenuItem::action(t_en(lang, "导入 Bot 配置 (JSON)", "Import Bot config (JSON)"), "import", ContextAction::OpenImportBots));
                        this.open_context_menu(ContextMenuState {
                            x: x.max(8.0),
                            y: y + 10.0,
                            header_title: t_en(lang, "新建或一键导入模板", "Create or import template"),
                            header_sub: t_en(lang, "只读安全 · 可随时编辑或删除", "Read-only safe · edit or remove anytime"),
                            items,
                        }, cx);
                        cx.stop_propagation();
                    })),
                t_en(lang, "新建 Bot 或模板 (⌘N)", "New Bot or template (⌘N)"),
            )));

    let hidden_dock = app.terminal_dock.as_ref().filter(|d| {
        if d.run_id == BUILDER_RUN_ID { !matches!(app.center, CenterMode::BotBuilder) } else { app.dock_visible_for_current().is_none() }
    }).cloned();
    let update_ver = app.update_result.as_ref().and_then(|r| r.as_ref().ok()).filter(|r| r.update_available).map(|r| r.latest.clone());
    let settings_active = matches!(app.center, CenterMode::Settings | CenterMode::Automations);

    let footer = ui::vstack(4.).p(px(8.)).border_t_1().border_color(pal.hairline)
        .when_some(hidden_dock, |el, dock| {
            let is_live = matches!(dock.status, TerminalStatus::Starting | TerminalStatus::Running);
            let is_builder = dock.run_id == BUILDER_RUN_ID;
            let title = if is_builder { t_en(lang, "AI 创建 · 返回", "AI Builder · Return") } else { t_en(lang, "AI 追问进行中 · 返回", "Follow-up active · Return") };
            let sub = if is_builder {
                if !app.bot_builder.imported_bot_ids.is_empty() && app.bot_builder.bundle_dirty_since_import { t_en(lang, "待更新", "Update ready") }
                else if matches!(app.bot_builder.bundle_status, BuilderBundleStatus::Ready { .. }) && app.bot_builder.imported_bot_ids.is_empty() { t_en(lang, "待导入", "Ready") }
                else { dock.cli_id.clone() }
            } else if dock.run_time.is_empty() { dock.bot_name.clone() } else { format!("{} · {}", dock.bot_name, dock.run_time) };
            el.child(ui::hstack(7.).id("rail-followup-return").w_full().px(px(10.)).py(px(7.)).rounded(px(9.))
                .bg(pal.sky_tint).border_1().border_color(pal.hairline_strong).cursor_pointer().hover(move |s| s.bg(pal.hover_bg))
                .on_click(cx.listener(|this, _, _, cx| this.jump_to_terminal_dock(cx)))
                .child(ui::status_dot(7., if is_live { pal.ok } else { pal.ink_muted }))
                .child(ui::vstack(0.).min_w(px(0.)).flex_1()
                    .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(pal.ink).truncate().child(title))
                    .child(div().text_size(px(11.)).text_color(pal.ink_muted).truncate().child(sub))))
        })
        .when_some(update_ver.filter(|_| !app.update_banner_dismissed), |el, ver| {
            let lbl = if lang == UiLanguage::En { format!("Update available · v{ver}") } else { format!("发现新版本 · v{ver}") };
            el.child(ui::row_between(6.).id("rail-update-notice").w_full().px(px(10.)).py(px(7.)).rounded(px(9.))
                .bg(pal.amber_tint).border_1().border_color(pal.hairline_strong).cursor_pointer().hover(move |s| s.bg(pal.hover_bg))
                .on_click(cx.listener(|this, _, _, cx| { this.settings_section = "general".into(); this.navigate(CenterMode::Settings, cx); }))
                .child(ui::hstack(7.).min_w(px(0.)).flex_1().child(ui::status_dot(7., pal.amber))
                    .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(pal.ink).truncate().child(lbl)))
                .child(div().id("rail-update-dismiss").size(px(18.)).rounded(px(5.)).flex().items_center().justify_center()
                    .cursor_pointer().hover(move |s| s.bg(pal.active_bg)).child(icons::icon("x", 11., pal.ink_muted))
                    .on_click(cx.listener(|this, _, _, cx| { cx.stop_propagation(); this.update_banner_dismissed = true; cx.notify(); }))))
        })
        .child(ui::hstack(9.).id("rail-settings").w_full().h(px(37.)).px(px(10.)).rounded(px(10.)).cursor_pointer()
            .bg(if settings_active { pal.active_bg } else { theme::clear() }).hover(move |s| s.bg(pal.hover_bg))
            .text_color(if settings_active { pal.ink } else { pal.ink_secondary })
            .text_size(px(13.)).font_weight(FontWeight::MEDIUM)
            .child(icons::icon("sliders", 17., pal.ink_secondary)).child(t_en(lang, "设置", "Settings"))
            .on_click(cx.listener(|this, _, _, cx| this.navigate(CenterMode::Settings, cx))));

    ui::vstack(0.).id("sidebar").w(px(width)).flex_shrink_0().h_full().bg(pal.rail_bg)
        .border_r_1().border_color(pal.hairline).min_h(px(0.))
        .child(top).child(tiles).child(bots_head)
        .child(div().flex_1().min_h(px(0.)).px(px(10.)).pt(px(6.)).pb(px(12.)).child(bot_tree).overflow_y_scrollbar().id("rail-bots-scroll"))
        .child(footer).into_any_element()
}

fn sample_polyline(pts: &[(f32, f32)], cum: &[f32], dist: f32) -> (f32, f32) {
    let total = *cum.last().unwrap_or(&0.0);
    if pts.is_empty() { return (0.0, 0.0); }
    if dist <= 0.0 || total <= f32::EPSILON { return pts[0]; }
    for i in 1..cum.len() {
        if dist <= cum[i] {
            let f = ((dist - cum[i - 1]) / (cum[i] - cum[i - 1]).max(f32::EPSILON)).clamp(0.0, 1.0);
            return (pts[i - 1].0 + (pts[i].0 - pts[i - 1].0) * f, pts[i - 1].1 + (pts[i].1 - pts[i - 1].1) * f);
        }
    }
    *pts.last().unwrap()
}

fn paint_dot(w: &mut gpui::Window, cx_p: f32, cy_p: f32, r: f32, color: Rgba) {
    let mut pb = PathBuilder::fill();
    let tau = std::f32::consts::TAU;
    for i in 0..10usize {
        let a = (i as f32 / 10.0) * tau;
        let p = point(px(cx_p + r * a.cos()), px(cy_p + r * a.sin()));
        if i == 0 { pb.move_to(p); } else { pb.line_to(p); }
    }
    pb.close();
    if let Ok(path) = pb.build() { w.paint_path(path, color); }
}

fn render_chain_elbow(bot_id: &str, is_first: bool, is_last: bool, is_hi: bool, phase: &str, pal: &Palette, reduced_motion: bool) -> AnyElement {
    let (is_rel, is_str, is_done) = (phase == "relaying", phase == "streaming", phase == "done");
    let track = if is_rel { with_alpha(pal.sky, 0.30) } else if is_str { with_alpha(pal.sky, 0.62) }
        else if is_done { with_alpha(pal.ok, 0.78) } else if is_hi { with_alpha(pal.sky, 0.45) } else { pal.hairline_strong };
    let (stroke_w, hs, sky) = (if is_rel || is_str || is_done { 1.35 } else { 1.25 }, pal.hairline_strong, pal.sky);
    let paint = move |pulse: Option<(f32, bool)>| canvas(|_, _, _| {}, move |b, _, w, _| {
        let x0 = b.origin.x.as_f32() + 6.5;
        let y_top = if is_first { b.origin.y.as_f32() + 2.0 } else { b.origin.y.as_f32() - 4.0 };
        let y_mid = b.origin.y.as_f32() + b.size.height.as_f32() * 0.5;
        let x_end = (b.origin.x.as_f32() + b.size.width.as_f32() - 3.5).max(x0 + 2.0);
        let r = 6.0_f32.min((x_end - x0) * 0.85).max(2.0);
        let mut pts = vec![(x0, y_top), (x0, y_mid - r)];
        for s in 1..=8 {
            let u = s as f32 / 8.0;
            let inv = 1.0 - u;
            pts.push((inv * inv * x0 + 2.0 * inv * u * x0 + u * u * (x0 + r), inv * inv * (y_mid - r) + 2.0 * inv * u * y_mid + u * u * y_mid));
        }
        if x_end > x0 + r + 0.2 { pts.push((x_end, y_mid)); }
        let mut pb = PathBuilder::stroke(px(stroke_w));
        for (i, &(x, y)) in pts.iter().enumerate() { if i == 0 { pb.move_to(point(px(x), px(y))); } else { pb.line_to(point(px(x), px(y))); } }
        if let Ok(path) = pb.build() { w.paint_path(path, track); }
        if !is_last {
            let mut cp = PathBuilder::stroke(px(1.25));
            cp.move_to(point(px(x0), px(y_mid - r)));
            cp.line_to(point(px(x0), px(b.origin.y.as_f32() + b.size.height.as_f32() + 4.0)));
            if let Ok(path) = cp.build() { w.paint_path(path, hs); }
        }
        if let Some((t, streaming)) = pulse {
            let cutoff = if streaming { 0.88 } else { 0.78 };
            if t < cutoff {
                let u = (t / cutoff).clamp(0.0, 1.0);
                let fade_in = (u / 0.12).clamp(0.0, 1.0);
                let fade_out = ((1.0 - u) / 0.16).clamp(0.0, 1.0);
                let env_global = fade_in * fade_out;
                let mut cum = Vec::with_capacity(pts.len()); cum.push(0.0_f32);
                for i in 1..pts.len() { cum.push(cum[i - 1] + (pts[i].0 - pts[i - 1].0).hypot(pts[i].1 - pts[i - 1].1)); }
                let total = *cum.last().unwrap_or(&0.0);
                if total > 1.0 && env_global > 0.02 {
                    let beam = (total * if streaming { 0.40 } else { 0.34 }).clamp(8.0, 18.0);
                    let (core_a, halo_a) = if streaming { (0.42_f32, 0.15_f32) } else { (0.92_f32, 0.30_f32) };
                    let head = (u * u * (3.0 - 2.0 * u)) * total;
                    let tail = (head - beam).max(0.0);
                    let span = (head - tail).max(0.0);
                    if span > 0.4 {
                        for seg in 0..8 {
                            let f0 = seg as f32 / 8.0;
                            let f1 = (seg + 1) as f32 / 8.0;
                            let (p0, p1) = (sample_polyline(&pts, &cum, tail + f0 * span), sample_polyline(&pts, &cum, tail + f1 * span));
                            let a = env_global * core_a * ((f0 + f1) * 0.5).powi(2) * 0.55;
                            let mut bp = PathBuilder::stroke(px(1.35));
                            bp.move_to(point(px(p0.0), px(p0.1))); bp.line_to(point(px(p1.0), px(p1.1)));
                            if let Ok(path) = bp.build() { w.paint_path(path, with_alpha(sky, a)); }
                        }
                    }
                    let hp = sample_polyline(&pts, &cum, head);
                    paint_dot(w, hp.0, hp.1, 3.0, with_alpha(sky, halo_a * env_global));
                    paint_dot(w, hp.0, hp.1, 1.6, with_alpha(sky, core_a * env_global));
                }
            }
        }
    }).size_full();
    // Use absolute inset_0 so Taffy gives the canvas the exact stretched height of the row (avoiding 0-height collapse inside min_h + flex items_stretch).
    let box_el = div().relative().w(px(18.)).min_h(px(56.)).flex_shrink_0();
    let inner = if is_rel && !reduced_motion {
        div().absolute().inset_0().child(div().size_full().with_animation(SharedString::from(format!("rail-elbow-beam-{bot_id}")), Animation::new(Duration::from_millis(1100)).repeat(), move |el, t| el.child(paint(Some((t, false)))))).into_any_element()
    } else if is_str && !reduced_motion {
        div().absolute().inset_0().child(div().size_full().with_animation(SharedString::from(format!("rail-elbow-stream-{bot_id}")), Animation::new(Duration::from_millis(2400)).repeat(), move |el, t| el.child(paint(Some((t, true)))))).into_any_element()
    } else {
        div().absolute().inset_0().child(paint(None)).into_any_element()
    };
    box_el.child(inner).into_any_element()
}

fn subtree_stats(bot_id: &str, app: &AppState, data: &RailNodeData, cbp: &HashMap<String, Vec<BotRecord>>, seen: &mut HashSet<String>) -> (usize, bool) {
    let Some(children) = cbp.get(bot_id) else { return (0, false) };
    let (mut count, mut active) = (0, false);
    for c in children {
        if !seen.insert(c.id.clone()) { continue; }
        count += 1;
        active |= app.running_bots.contains(&c.id) || app.node_pulse.contains_key(&c.id) || data.relays.values().any(|r| r.from_bot_id == c.id || r.to_bot_id == c.id);
        let (sc, sa) = subtree_stats(&c.id, app, data, cbp, seen);
        count += sc; active |= sa;
    }
    (count, active)
}

fn mark_subtree_visited(children: &[BotRecord], cbp: &HashMap<String, Vec<BotRecord>>, visited: &mut HashSet<String>) {
    for c in children {
        if visited.insert(c.id.clone()) { if let Some(sub) = cbp.get(&c.id) { mark_subtree_visited(sub, cbp, visited); } }
    }
}

fn collect_cluster_avatars(bot: &BotRecord, cbp: &HashMap<String, Vec<BotRecord>>, seen: &mut HashSet<String>, out: &mut Vec<String>) {
    if !seen.insert(bot.id.clone()) { return; }
    out.push(bot.config.avatar.clone());
    if let Some(ch) = cbp.get(&bot.id) {
        for c in ch { collect_cluster_avatars(c, cbp, seen, out); }
    }
}

fn rail_role_badge(bot: &BotRecord, lang: UiLanguage) -> Option<String> {
    let has_agent = bot.bot_type == "agent_task"
        || bot.config.agent_runtime.is_some()
        || bot.spec.as_ref().is_some_and(|s| s.sources.iter().any(|src| src.adapter == "agent"));
    if has_agent {
        let cli = bot.config.agent_runtime.as_ref().map(|r| r.cli_id.trim()).unwrap_or("");
        return Some(match cli {
            "claude" => "Claude".into(),
            "codex" => "Codex".into(),
            "gemini" => "Gemini".into(),
            "pi" => "Pi".into(),
            "agy" => "Agy".into(),
            other if !other.is_empty() => other.to_string(),
            _ => "AI".into(),
        });
    }
    let first_adapter = bot.spec.as_ref().and_then(|s| s.sources.first()).map(|s| s.adapter.as_str()).unwrap_or("");
    Some(match first_adapter {
        "http-probe" => t_en(lang, "探测", "Probe"),
        "cli" => t_en(lang, "脚本", "Script"),
        _ if bot.bot_type == "cli_task" => t_en(lang, "脚本", "Script"),
        _ => t_en(lang, "自定义", "Custom"),
    })
}

fn rail_short_time(ts: Option<&str>) -> String {
    let Some(s) = ts.filter(|s| s.len() >= 10) else { return String::new() };
    let today = chrono::Local::now().date_naive().format("%Y-%m-%d").to_string();
    if s.starts_with(&today) && s.len() >= 16 {
        s[11..16].to_string()
    } else {
        s[5..10].to_string()
    }
}

#[allow(clippy::too_many_arguments)]
fn render_rail_node(
    app: &AppState, data: &RailNodeData, bot_map: &HashMap<String, BotRecord>, bot: &BotRecord,
    depth: usize, is_first_child: bool, is_last_child: bool, visited: &mut HashSet<String>, cbp: &HashMap<String, Vec<BotRecord>>,
    active_bot_id: Option<&str>, pal: &Palette, lang: UiLanguage, cx: &mut Context<AppState>,
) -> AnyElement {
    if !visited.insert(bot.id.clone()) { return div().into_any_element(); }
    let (is_sel, is_run) = (active_bot_id == Some(bot.id.as_str()), app.running_bots.contains(&bot.id));
    let (cur_attn, hist_attn) = (*data.current_attention.get(&bot.id).unwrap_or(&0), *data.hist_attention.get(&bot.id).unwrap_or(&0));
    let latest = app.latest_runs.get(&bot.id);
    let up_id = valid_chain_upstream(bot, bot_map);
    let relay_phase = up_id.as_ref().and_then(|up| data.relays.get(&format!("{up}->{}", bot.id))).map(|r| r.phase.as_str()).unwrap_or("");
    let pulse = app.node_pulse.get(&bot.id);
    let pulse_phase = pulse.map(|p| p.phase.as_str());
    let is_relay_active = matches!(relay_phase, "relaying" | "streaming");
    let has_issue = cur_attn > 0 || matches!(bot.last_status.as_deref(), Some("failed" | "partial"));
    let state = if !bot.enabled && !is_run { "paused" } else if pulse_phase == Some("receiving") { "receiving" }
        else if is_run { "running" } else if pulse_phase == Some("sending") { "sending" }
        else if pulse_phase == Some("done") { "done" } else if has_issue { "attention" } else { "idle" };
    let elapsed = app.running_started_at.get(&bot.id).copied().map(format_elapsed_seconds).unwrap_or_else(|| "0s".into());
    let plain_excerpt = latest.map(|r| {
        if let Some(e) = r.error.as_deref().filter(|e| !e.is_empty()) { crate::markdown::strip_markdown_excerpt(Some(e)) }
        else { data.excerpts.get(&bot.id).cloned().unwrap_or_else(|| crate::markdown::strip_markdown_excerpt(Some(&r.output.summary))) }
    }).unwrap_or_default();
    let sub_text = match state {
        "paused" => t(lang, "已暂停"),
        "sending" => t_en(lang, "传递信号 →", "Sending signal →"),
        "receiving" if is_run => format!("{} · {elapsed}", t_en(lang, "协同执行中", "Chained run")),
        "receiving" => t_en(lang, "接收协同…", "Receiving handoff…"),
        "running" if is_relay_active => format!("{} · {elapsed}", t_en(lang, "协同执行中", "Chained run")),
        "running" => format!("{} · {elapsed}", t(lang, "运行中")),
        "done" => t_en(lang, "✓ 协同完成", "✓ Chain done"),
        _ if cur_attn > 0 => if lang == UiLanguage::En { format!("{cur_attn} current issue{}", if cur_attn > 1 { "s" } else { "" }) } else { format!("当前 {cur_attn} 项异常") },
        _ if hist_attn > 0 => if lang == UiLanguage::En { format!("{hist_attn} unread past error{}", if hist_attn > 1 { "s" } else { "" }) } else { format!("{hist_attn} 条历史异常未读") },
        _ => if let Some(l) = latest { if !plain_excerpt.is_empty() { plain_excerpt } else { run_status_label(lang, &l.status) } }
            else { t_en(lang, "尚未运行", "No runs yet") },
    };
    let is_sky = is_relay_active || matches!(state, "sending" | "receiving");
    let sub_color = if is_sky { pal.sky } else if state == "done" { pal.ok } else if is_run { pal.amber } else if cur_attn > 0 { pal.ink_secondary } else { pal.ink_muted };
    let row_bg = if is_sky { with_alpha(pal.sky, 0.08) } else if state == "running" { with_alpha(pal.amber, 0.08) }
        else if state == "done" { with_alpha(pal.ok, 0.07) } else if is_sel { pal.active_bg } else { theme::clear() };
    let blend_bg = |base: Rgba, ov: Rgba| -> Rgba {
        let a = ov.a;
        Rgba { r: ov.r * a + base.r * (1.0 - a), g: ov.g * a + base.g * (1.0 - a), b: ov.b * a + base.b * (1.0 - a), a: 1.0 }
    };
    let ring_bg = blend_bg(pal.rail_bg, row_bg);
    let child_bots: Vec<_> = cbp.get(&bot.id).map(|l| l.iter().filter(|c| !visited.contains(&c.id)).cloned().collect()).unwrap_or_default();
    let (desc_c, sub_active) = if child_bots.is_empty() { (0, false) } else { subtree_stats(&bot.id, app, data, cbp, &mut visited.clone()) };
    let is_collapsed = !child_bots.is_empty() && app.collapsed_chains.contains(&bot.id) && !sub_active;
    let spin_color = if is_sky { pal.sky } else { pal.amber };
    let avatar_badge = if is_run || matches!(state, "sending" | "receiving") {
        Some(ui::AvatarBadge::Running(SharedString::from(format!("rail-spin-{}", bot.id)), spin_color))
    } else if state == "done" {
        Some(ui::AvatarBadge::Done(
            SharedString::from(format!("rail-done-{}-{}", bot.id, pulse.map(|p| p.ts).unwrap_or(0))),
            pulse.is_none_or(|p| p.settled),
        ))
    } else if cur_attn > 0 || state == "attention" {
        Some(ui::AvatarBadge::Error(cur_attn.max(1)))
    } else if hist_attn > 0 {
        Some(ui::AvatarBadge::Count(hist_attn))
    } else {
        None
    };
    let is_waiting = app.pending_approvals.iter().any(|a| a.child_bot_id == bot.id);
    let recent_run = app.recent_completions.get(&bot.id).copied();
    let (av_mood, av_anim_id) = if is_relay_active || matches!(state, "sending" | "receiving") {
        (ui::AvatarMood::Relaying, SharedString::from(format!("rail-av-relay-{}", bot.id)))
    } else if is_run {
        (ui::AvatarMood::Working, SharedString::from(format!("rail-av-work-{}", bot.id)))
    } else if is_waiting {
        (ui::AvatarMood::Waiting, SharedString::from(format!("rail-av-wait-{}", bot.id)))
    } else if state == "done" && pulse.is_some_and(|p| !p.settled) {
        (ui::AvatarMood::Done, SharedString::from(format!("rail-av-done-{}-{}", bot.id, pulse.map(|p| p.ts).unwrap_or(0))))
    } else if let Some(rid) = recent_run.filter(|rid| latest.is_some_and(|r| r.id == *rid)) {
        let ok = latest.is_some_and(|r| r.status == "ok");
        (if ok { ui::AvatarMood::Done } else { ui::AvatarMood::Failed }, SharedString::from(format!("rail-av-fin-{}-{rid}", bot.id)))
    } else if cur_attn > 0 || state == "attention" {
        (ui::AvatarMood::Failed, SharedString::from(format!("rail-av-fail-{}", bot.id)))
    } else if !bot.enabled {
        (ui::AvatarMood::Paused, SharedString::from(format!("rail-av-pause-{}", bot.id)))
    } else {
        (ui::AvatarMood::Idle, SharedString::from(format!("rail-av-idle-{}", bot.id)))
    };
    let hover_key = format!("rail:{}", bot.id);
    let hover_nonce = app.avatar_hover_bounce.get(&hover_key).copied();
    let avatar_core = if is_collapsed && !child_bots.is_empty() {
        let mut seen_av = HashSet::new();
        let mut av_owned = Vec::new();
        collect_cluster_avatars(bot, cbp, &mut seen_av, &mut av_owned);
        let av_refs: Vec<Option<&str>> = av_owned.iter().map(|s| (!s.is_empty()).then_some(s.as_str())).collect();
        ui::avatar_cluster(&av_refs, 38., ring_bg, pal)
    } else {
        ui::animated_avatar(
            av_anim_id,
            (!bot.config.avatar.is_empty()).then_some(bot.config.avatar.as_str()),
            38., av_mood, pal, app.reduced_motion, hover_nonce,
        )
    };
    let hk_ev = hover_key;
    let avatar_el = div().id(SharedString::from(format!("rail-av-hit-{}", bot.id))).flex_shrink_0()
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.trigger_avatar_hover(&hk_ev, *hovered, cx)))
        .child(ui::avatar_badge_overlay(avatar_core, 38., avatar_badge, ring_bg, pal, app.reduced_motion));
    let role_pill = rail_role_badge(bot, lang);
    let short_time = rail_short_time(latest.map(|r| r.finished_at.as_str()).or(bot.last_run_at.as_deref()));

    let (bid, bot_menu) = (bot.id.clone(), bot.clone());
    let item = ui::hstack(10.).id(SharedString::from(format!("rail-bot-{}", bot.id))).relative().flex_1().min_w(px(0.)).min_h(px(56.))
        .px(px(10.)).py(px(8.)).rounded(px(12.)).border_1().border_color(if is_sel { pal.hairline } else { theme::clear() })
        .cursor_pointer().bg(row_bg).hover(move |s| s.bg(pal.hover_bg)).when(!bot.enabled && !is_run, |el| el.opacity(0.65))
        .child(avatar_el)
        .child(ui::vstack(2.).flex_1().min_w(px(0.))
            .child(ui::row_between(6.)
                .child(ui::hstack(5.).flex_1().min_w(px(0.)).items_center()
                    .child(div().min_w(px(0.)).truncate().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(bot.name.clone()))
                    .when_some(role_pill, |el, lbl| el.child(
                        div().flex_shrink_0().px(px(5.)).py(px(0.5)).rounded(px(5.))
                            .border_1().border_color(pal.hairline).bg(pal.pill_bg)
                            .text_size(px(10.5)).font_weight(FontWeight::MEDIUM).text_color(pal.ink_muted)
                            .child(lbl),
                    ))
                    .when(!child_bots.is_empty(), |el| {
                        let tid = bot.id.clone();
                        el.child(ui::with_tooltip(ui::hstack(2.).id(SharedString::from(format!("rail-chain-toggle-{tid}"))).flex_shrink_0().h(px(17.)).px(px(4.5)).rounded(px(5.)).bg(pal.pill_bg).cursor_pointer().hover(move |s| s.bg(pal.active_bg))
                            .child(icons::icon(if is_collapsed { "chevronRight" } else { "chevronDown" }, 10., pal.ink_muted))
                            .when(is_collapsed && desc_c > 0, |el| el.child(div().text_size(px(10.)).text_color(pal.ink_muted).child(format!("+{desc_c}"))))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| { if !this.collapsed_chains.remove(&tid) { this.collapsed_chains.insert(tid.clone()); } cx.notify(); })),
                            t_en(lang, "折叠/展开下游联动", "Collapse/expand chain")))
                    }))
                .when(!short_time.is_empty(), |el| el.child(
                    div().flex_shrink_0().font_family(theme::mono_font()).text_size(px(11.)).text_color(pal.ink_muted).child(short_time),
                )))
            .child(div().truncate().text_size(px(12.5)).text_color(sub_color).child(sub_text)))
        .on_click(cx.listener(move |this, _, _, cx| this.show_bot(&bid, None, cx)))
        .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
            this.open_bot_context_menu(&bot_menu, ev.position.x.into(), ev.position.y.into(), ContextAction::EditBotTask(bot_menu.id.clone()), cx);
            cx.stop_propagation();
        }));

    let mut row_els = Vec::new();
    if let Some(up) = &up_id { row_els.push(render_chain_elbow(&bot.id, is_first_child, is_last_child, is_sel || active_bot_id == Some(up.as_str()), relay_phase, pal, app.reduced_motion)); }
    row_els.push(item.into_any_element());
    let children_el = if child_bots.is_empty() { div().into_any_element() }
        else if is_collapsed { mark_subtree_visited(&child_bots, cbp, visited); div().into_any_element() }
        else {
            let total = child_bots.len();
            let els: Vec<_> = child_bots.iter().enumerate().map(|(i, c)| render_rail_node(app, data, bot_map, c, depth + 1, i == 0, i + 1 == total, visited, cbp, active_bot_id, pal, lang, cx)).collect();
            ui::vstack(4.).pl(px(if depth >= 2 { 6. } else { 10. })).children(els).into_any_element()
        };
    ui::vstack(0.).child(div().flex().items_stretch().children(row_els)).child(children_el).into_any_element()
}
