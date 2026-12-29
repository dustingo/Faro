use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    div, ease_out_quint, px, rgb, Animation, AnimationExt, AnyElement, Bounds, Context, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Pixels, Rgba,
    SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::kbd::Kbd;
use gpui_component::scroll::ScrollableElement;
use gpui_component::skeleton::Skeleton;

use crate::i18n::{t, t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::state::{AppState, ModelPickerState, ModelPickerTarget};
use crate::theme::{self, Palette};
use crate::ui;

const CLI_MONOGRAMS: &[(&str, &str)] = &[
    ("agy", "AG"), ("claude", "CL"), ("codex", "CX"), ("gemini", "GM"), ("pi", "PI"),
    ("opencode", "OC"), ("qwen", "QW"), ("cursor", "CR"), ("copilot", "CP"), ("grok", "GK"),
    ("kimi", "KM"), ("amp", "AM"), ("droid", "DR"), ("crush", "CS"), ("goose", "GS"),
];

pub fn cli_badge_code(id: &str) -> String {
    CLI_MONOGRAMS.iter().find(|(k, _)| *k == id).map(|(_, v)| (*v).into()).unwrap_or_else(|| {
        let up = id.chars().take(2).collect::<String>().to_uppercase();
        if up.is_empty() { "AI".into() } else { up }
    })
}

fn binary_name(cmd: &str) -> String { cmd.rsplit(['/', '\\']).next().unwrap_or(cmd).into() }
fn same_model(a: &str, b: &str) -> bool { (if a == "default" { "" } else { a }) == (if b == "default" { "" } else { b }) }

pub fn model_name(app: &AppState, cli_id: &str, model: &str) -> String {
    let cli = app.agent_clis.as_ref().and_then(|l| l.iter().find(|c| c.id == cli_id));
    let cli_name = cli.map(|c| c.name.as_str()).unwrap_or(cli_id);
    let model_part = if model.is_empty() || model == "default" {
        t_en(app.language, "默认模型", "Default")
    } else {
        cli.and_then(|c| c.models.iter().find(|m| m.id == model)).map(|m| m.label.as_str()).filter(|l| !l.is_empty()).unwrap_or(model).into()
    };
    format!("{cli_name} / {model_part}")
}

fn cli_badge_colors(cli_id: &str, pal: &Palette) -> (Rgba, Rgba, Rgba) {
    match cli_id {
        "agy" => (ui::rgba_of(98, 173, 255, 0.14), pal.sky, ui::rgba_of(98, 173, 255, 0.25)),
        "claude" => (ui::rgba_of(251, 191, 36, 0.14), pal.amber, ui::rgba_of(251, 191, 36, 0.25)),
        "codex" => (ui::rgba_of(52, 211, 153, 0.14), pal.ok, ui::rgba_of(52, 211, 153, 0.25)),
        "gemini" => (ui::rgba_of(167, 139, 250, 0.15), rgb(0xa78bfa), ui::rgba_of(167, 139, 250, 0.28)),
        "pi" => (ui::rgba_of(244, 114, 182, 0.14), rgb(0xf472b6), ui::rgba_of(244, 114, 182, 0.26)),
        _ => (pal.pill_bg, pal.ink_secondary, pal.hairline),
    }
}

fn cli_badge(cli_id: &str, size: f32, radius: f32, fs: f32, icon_name: Option<&'static str>, pal: &Palette) -> gpui::Div {
    let (bg, fg, border) = cli_badge_colors(cli_id, pal);
    div().size(px(size)).rounded(px(radius)).bg(bg).border_1().border_color(border)
        .flex().items_center().justify_center().flex_shrink_0()
        .font_family(theme::mono_font()).text_size(px(fs)).font_weight(FontWeight::BOLD).text_color(fg)
        .child(match icon_name {
            Some(ic) if cli_id.is_empty() || ic == "plug" => icons::icon(ic, size * 0.52, fg).into_any_element(),
            _ => cli_badge_code(cli_id).into_any_element(),
        })
}

fn section_head(label: impl Into<String>, count: Option<String>, pal: &Palette) -> AnyElement {
    ui::row_between(6.).px(px(10.)).pt(px(10.)).pb(px(4.)).text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD).text_color(pal.ink_muted)
        .child(label.into()).when_some(count, |el, c| el.child(c)).into_any_element()
}

#[derive(Clone)]
enum ModelRowAction {
    EnterCli { cli_id: String, runtime_id: String, label: String },
    SelectModel { cli: DetectedAgentCli, model_id: String, runtime_id: String },
}

impl AppState {
    fn runtime_label_for(&self, runtime_id: &str) -> String {
        if runtime_id.is_empty() { return String::new(); }
        self.settings.as_ref().and_then(|s| s.agent_runtimes.iter().find(|r| r.id == runtime_id)).map(|r| r.name.clone()).unwrap_or_default()
    }

    pub fn open_model_picker(&mut self, target: ModelPickerTarget, anchored: bool, anchor_bounds: Option<Bounds<Pixels>>, cx: &mut Context<Self>) {
        self.ensure_agent_clis_loaded();
        self.dropdown = None;
        self.remove_inputs_with_prefix("mp:");
        let (cli_id, model_id, runtime_id) = match &target {
            ModelPickerTarget::BotAgent { bot_id } => {
                let rt = self.edit_draft.as_ref().filter(|d| &d.bot_id == bot_id).and_then(|d| d.config.as_ref()).and_then(|c| c.agent_runtime.clone())
                    .or_else(|| self.bots.iter().find(|b| &b.id == bot_id).and_then(|b| b.config.agent_runtime.clone()));
                (rt.as_ref().map(|r| r.cli_id.clone()), rt.as_ref().map(|r| r.model.clone()).unwrap_or_default(), String::new())
            }
            ModelPickerTarget::BotFallbackAdd { .. } => (None, String::new(), String::new()),
            ModelPickerTarget::CreateAgent => {
                let rt = self.create_draft.as_ref().and_then(|d| d.runtime.clone());
                (rt.as_ref().map(|r| r.cli_id.clone()), rt.as_ref().map(|r| r.model.clone()).unwrap_or_default(), String::new())
            }
            ModelPickerTarget::BotBuilder => {
                let sel = self.resolved_builder_model();
                (sel.as_ref().map(|m| m.cli_id.clone()), sel.as_ref().map(|m| m.model.clone()).unwrap_or_default(), sel.and_then(|m| m.runtime_id).unwrap_or_default())
            }
            ModelPickerTarget::FollowUp { run_id, .. } | ModelPickerTarget::TerminalModel { run_id } => {
                let sel = self.active_bot().and_then(|b| self.current_run_for(&b).map(|r| (b, r)))
                    .filter(|(_, r)| r.id == *run_id).and_then(|(b, r)| self.selected_follow_up_model(&b, &r));
                (sel.as_ref().map(|m| m.cli_id.clone()), sel.as_ref().map(|m| m.model.clone()).unwrap_or_default(), sel.and_then(|m| m.runtime_id).unwrap_or_default())
            }
        };
        let has_initial = cli_id.is_some();
        let (initial_cli_id, runtime_label) = (cli_id.clone().unwrap_or_default(), self.runtime_label_for(&runtime_id));
        self.model_picker = Some(ModelPickerState {
            target, anchored, anchor_bounds, level: 1, cli_id,
            runtime_id: runtime_id.clone(), runtime_label, filter: String::new(), selected_index: 0,
            has_initial, initial_cli_id, initial_model_id: model_id, initial_runtime_id: runtime_id,
        });
        self.pending_focus_model_picker = true;
        cx.notify();
    }

    pub fn close_model_picker(&mut self, cx: &mut Context<Self>) {
        self.model_picker = None; self.remove_inputs_with_prefix("mp:"); self.pending_focus_root = true; cx.notify();
    }

    pub fn model_picker_enter_cli(&mut self, cli_id: String, runtime_id: String, label: String, cx: &mut Context<Self>) {
        if let Some(p) = self.model_picker.as_mut() {
            p.level = 2; p.cli_id = Some(cli_id); p.runtime_id = runtime_id; p.runtime_label = label;
            p.filter.clear(); p.selected_index = 0;
        }
        self.remove_inputs_with_prefix("mp:search"); self.pending_focus_model_picker = true; cx.notify();
    }

    pub fn model_picker_back(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.model_picker.as_mut() {
            p.level = 1; p.cli_id = None; p.runtime_id.clear(); p.runtime_label.clear();
            p.filter.clear(); p.selected_index = 0;
        }
        self.remove_inputs_with_prefix("mp:search"); self.pending_focus_model_picker = true; cx.notify();
    }

    pub fn model_picker_select(&mut self, cli: &DetectedAgentCli, model_id: String, runtime_id: String, cx: &mut Context<Self>) {
        let Some(picker) = self.model_picker.take() else { return };
        self.remove_inputs_with_prefix("mp:");
        let local = LocalModel { cli_id: cli.id.clone(), command: cli.command.clone(), model: model_id.clone() };
        let make_fu = || FollowUpModel {
            cli_id: cli.id.clone(), model: model_id.clone(), command: cli.command.clone(),
            runtime_id: (!runtime_id.is_empty()).then(|| runtime_id.clone()),
        };
        match picker.target {
            ModelPickerTarget::BotAgent { bot_id } => {
                if let Some(d) = self.edit_draft.as_mut().filter(|d| d.bot_id == bot_id) {
                    let c = d.config.get_or_insert_with(|| self.bots.iter().find(|b| b.id == bot_id).map(|b| b.config.clone()).unwrap_or_default());
                    c.agent_runtime = Some(local.to_resolved()); c.inherit_agent_runtime = false; c.agent_runtime_id.clear();
                }
                self.remember_model(&local);
            }
            ModelPickerTarget::BotFallbackAdd { bot_id } => {
                fn norm_m(m: &str) -> &str { let t = m.trim(); if t == "default" { "" } else { t } }
                if let Some(d) = self.edit_draft.as_mut().filter(|d| d.bot_id == bot_id) {
                    let c = d.config.get_or_insert_with(|| self.bots.iter().find(|b| b.id == bot_id).map(|b| b.config.clone()).unwrap_or_default());
                    let cand = local.to_resolved();
                    let is_primary = c.agent_runtime.as_ref().is_some_and(|p| p.cli_id == cand.cli_id && norm_m(&p.model) == norm_m(&cand.model));
                    let is_dup = c.fallback_runtimes.iter().any(|f| f.cli_id == cand.cli_id && norm_m(&f.model) == norm_m(&cand.model));
                    if !is_primary && !is_dup && c.fallback_runtimes.len() < 3 {
                        c.fallback_runtimes.push(cand);
                    } else if is_primary || is_dup {
                        self.toast(t_en(self.language, "该模型已在主模型或备用列表中", "That model is already configured"));
                    }
                }
                self.remember_model(&local);
            }
            ModelPickerTarget::CreateAgent => {
                if let Some(d) = self.create_draft.as_mut() {
                    d.runtime = Some(local.clone());
                    if d.error == t_en(self.language, "请选择本机 CLI 和模型", "Select a local CLI and model") { d.error.clear(); }
                }
                self.remember_model(&local);
            }
            ModelPickerTarget::BotBuilder => {
                let fu = make_fu();
                self.bot_builder.selected_model = Some(fu.clone());
                self.prefs.set_last_follow_up(&fu); self.save_prefs();
                if self.terminal_dock.as_ref().is_some_and(|d| d.run_id == BUILDER_RUN_ID) {
                    self.terminal_confirm_action(t_en(self.language, "切换模型", "Switch model"), ConfirmAction::TerminalSwitchModel { run_id: BUILDER_RUN_ID, model: fu, anchor: None }, cx);
                } else if self.terminal_dock.as_ref().is_some_and(|d| d.run_id != BUILDER_RUN_ID && matches!(d.status, TerminalStatus::Starting | TerminalStatus::Running)) {
                    let lang = self.language;
                    self.confirm_dialog = Some(ConfirmDialogState {
                        title: t_en(lang, "切换至 AI 创建", "Switch to AI Builder"),
                        message: t_en(lang, "当前追问终端将停止。", "The active follow-up terminal will stop."),
                        confirm_label: t_en(lang, "切换", "Switch"), danger: false,
                        action: ConfirmAction::TerminalRestart { run_id: BUILDER_RUN_ID },
                    });
                } else { self.start_builder_session(None, cx); }
            }
            ModelPickerTarget::FollowUp { run_id, submit_question } => {
                let fu = make_fu();
                self.follow_up_choices.insert(run_id, fu.clone());
                self.prefs.set_last_follow_up(&fu); self.save_prefs();
                if let Some(q) = submit_question { self.start_follow_up_with_model(run_id, fu, q, cx); }
            }
            ModelPickerTarget::TerminalModel { run_id } => {
                let fu = make_fu();
                self.follow_up_choices.insert(run_id, fu.clone());
                self.prefs.set_last_follow_up(&fu); self.save_prefs();
                self.terminal_confirm_action(t_en(self.language, "切换模型", "Switch model"), ConfirmAction::TerminalSwitchModel { run_id, model: fu, anchor: None }, cx);
            }
        }
        cx.notify();
    }

    pub fn render_model_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let picker = self.model_picker.clone()?;
        let (pal, lang, vp) = (*theme::palette(self.theme), self.language, window.viewport_size());
        let (vw, vh) = (vp.width.as_f32(), vp.height.as_f32());
        let probing = self.agent_clis.is_none() || self.probing_agent_clis;
        let clis = self.agent_clis.clone().unwrap_or_default();
        let w = if picker.anchored { 356.0_f32.min((vw - 16.0).max(200.0)) } else { 420.0_f32.min(vw * 0.92) };
        let max_body_h = if picker.anchored { (vh * 0.46).min(340.0) } else { (vh * 0.56).min(420.0) };
        let search_val = self.input_value("mp:search", cx);
        let filter_text = if picker.filter.is_empty() { search_val.trim().to_string() } else { picker.filter.trim().to_string() };
        let q = filter_text.to_lowercase();

        let mut header_left = ui::hstack(8.).flex_1().min_w(px(0.));
        let mut header_actions = ui::hstack(4.).flex_shrink_0();
        let mut body = ui::vstack(2.).flex_1().min_h(px(0.)).max_h(px(max_body_h)).px(px(8.)).pb(px(10.)).pt(px(6.));
        let mut row_actions: Vec<ModelRowAction> = Vec::new();
        let mut show_search = !filter_text.is_empty();

        if picker.level == 1 {
            let title = match &picker.target {
                ModelPickerTarget::FollowUp { submit_question: Some(_), .. } => t_en(lang, "选择模型并发送", "Select a model and send"),
                ModelPickerTarget::BotFallbackAdd { .. } => t_en(lang, "添加备用容灾模型", "Add backup model"),
                ModelPickerTarget::BotBuilder => t_en(lang, "选择 Agent", "Select Agent"),
                _ => t_en(lang, "选择模型", "Select a model"),
            };
            let is_fu = matches!(picker.target, ModelPickerTarget::FollowUp { .. } | ModelPickerTarget::TerminalModel { .. } | ModelPickerTarget::BotBuilder);
            let visible: Vec<_> = if is_fu { clis.iter().filter(|c| ["agy", "pi", "codex", "gemini", "claude"].contains(&c.id.as_str())).cloned().collect() } else { clis.clone() };
            show_search |= !probing && !visible.is_empty() && (picker.anchored || visible.len() > 4);
            header_left = header_left.child(icons::icon("spark", 15., pal.ink))
                .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).overflow_hidden().text_ellipsis().whitespace_nowrap().child(title))
                .child(ui::badge_pill(if probing { t_en(lang, "扫描中…", "Scanning…") } else { format!("{} CLI", visible.len()) }, if probing { pal.sky_tint } else { pal.pill_bg }, if probing { pal.sky } else { pal.ink_muted }));
            header_actions = header_actions
                .child(ui::icon_button("mp-refresh", "refresh", 14., &pal, Some(pal.ink_secondary)).on_click(cx.listener(|this, _, _, cx| { this.refresh_agent_clis(); cx.notify(); })))
                .child(ui::icon_button("mp-close", "x", 14., &pal, Some(pal.ink_secondary)).on_click(cx.listener(|this, _, _, cx| this.close_model_picker(cx))));
            if probing {
                show_search = false;
                body = body.child(ui::vstack(10.).px(px(10.)).pt(px(12.)).pb(px(8.))
                    .child(ui::hstack(10.).child(ui::spinner_opt("mp-probing-spin", 16., pal.hairline_strong, pal.sky, self.reduced_motion))
                        .child(ui::vstack(0.).child(div().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).text_color(pal.ink).child(t_en(lang, "正在探测本机 Agent CLI…", "Scanning local Agent CLIs…")))
                            .child(div().text_size(px(12.)).text_color(pal.ink_muted).child(t_en(lang, "读取已安装工具与可用模型目录", "Checking installed CLIs and model catalogs")))))
                    .child(ui::vstack(6.).child(Skeleton::new().h(px(44.)).rounded(px(10.))).child(Skeleton::new().secondary().h(px(44.)).rounded(px(10.))).child(Skeleton::new().secondary().h(px(44.)).rounded(px(10.)))));
            } else if visible.is_empty() {
                show_search = false;
                body = body.child(ui::vstack(8.).items_center().py(px(24.))
                    .child(div().size(px(40.)).rounded(px(12.)).bg(pal.well_bg).border_1().border_color(pal.hairline).flex().items_center().justify_center().child(icons::icon("plug", 18., pal.ink_muted)))
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(if self.agent_cli_probe_error { t_en(lang, "探测本机 CLI 失败", "CLI detection failed") } else { t_en(lang, "未发现可用的本机 CLI", "No local CLIs detected") }))
                    .child(div().max_w(px(280.)).text_center().text_size(px(12.5)).text_color(pal.ink_muted).child(t_en(lang, "请先在系统终端安装并登录 CLI（如 Claude Code、Codex、Gemini、Antigravity），然后重新探测。", "Install and sign in to a CLI in your terminal first, then detect again.")))
                    .child(ui::button("mp-rescan-empty", t_en(lang, "重新探测", "Detect again"), &pal, ui::BtnKind::Primary, false).on_click(cx.listener(|this, _, _, cx| { this.refresh_agent_clis(); cx.notify(); }))));
            } else {
                type PickerRow = (bool, &'static str, String, String, String, String, bool, bool, ModelRowAction);
                type PickerItem = (Option<(String, Option<String>)>, Option<usize>);
                let mut rows: Vec<PickerRow> = Vec::new();
                let mut items: Vec<PickerItem> = Vec::new();
                if is_fu && q.is_empty() {
                    let profiles: Vec<_> = self.settings.as_ref().map(|s| s.agent_runtimes.iter().filter(|r| visible.iter().any(|c| c.id == r.cli_id)).cloned().collect()).unwrap_or_default();
                    if !profiles.is_empty() {
                        items.push((Some((t_en(lang, "共享环境", "Shared environments"), Some(profiles.len().to_string()))), None));
                        for p in profiles {
                            if let Some(cli) = visible.iter().find(|c| c.id == p.cli_id) {
                                let label = format!("{} · {}", cli.name, if p.name.is_empty() { &p.id } else { &p.name });
                                let sub = if cli.models.is_empty() { t_en(lang, "CLI 默认模型", "CLI default model") } else if lang == UiLanguage::En { format!("{} models", cli.models.len()) } else { format!("{} 个模型", cli.models.len()) };
                                let act = ModelRowAction::EnterCli { cli_id: cli.id.clone(), runtime_id: p.id.clone(), label: label.clone() };
                                items.push((None, Some(rows.len())));
                                rows.push((false, "plug", cli.id.clone(), label, String::new(), sub, picker.has_initial && picker.initial_runtime_id == p.id, true, act.clone()));
                                row_actions.push(act);
                            }
                        }
                    }
                }
                let recent: Vec<_> = self.prefs.recent_models.iter().filter(|m| visible.iter().any(|c| c.id == m.cli_id))
                    .filter(|m| q.is_empty() || model_name(self, &m.cli_id, &m.model).to_lowercase().contains(&q)).cloned().collect();
                if !recent.is_empty() {
                    items.push((Some((t_en(lang, "最近使用", "Recent"), None)), None));
                    for m in recent {
                        if let Some(cli) = visible.iter().find(|c| c.id == m.cli_id) {
                            let sel = picker.has_initial && picker.initial_runtime_id.is_empty() && picker.initial_cli_id == m.cli_id && same_model(&picker.initial_model_id, &m.model);
                            let act = ModelRowAction::SelectModel { cli: cli.clone(), model_id: m.model.clone(), runtime_id: String::new() };
                            items.push((None, Some(rows.len())));
                            rows.push((false, "spark", cli.id.clone(), model_name(self, &m.cli_id, &m.model), String::new(), binary_name(&m.command), sel, false, act.clone()));
                            row_actions.push(act);
                        }
                    }
                }
                let filtered: Vec<_> = visible.iter().filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q) || c.id.to_lowercase().contains(&q)).cloned().collect();
                items.push((Some((t_en(lang, "本机 CLI", "Local CLI"), Some(filtered.len().to_string()))), None));
                if filtered.is_empty() { items.push((Some((t_en(lang, "没有匹配的 CLI", "No matching CLIs"), None)), None)); }
                for cli in filtered {
                    let cnt = if cli.models.is_empty() { t_en(lang, "CLI 默认模型", "CLI default model") } else if lang == UiLanguage::En { format!("{} models", cli.models.len()) } else { format!("{} 个可用模型", cli.models.len()) };
                    let sel = picker.has_initial && picker.initial_runtime_id.is_empty() && picker.initial_cli_id == cli.id;
                    let act = ModelRowAction::EnterCli { cli_id: cli.id.clone(), runtime_id: String::new(), label: cli.name.clone() };
                    items.push((None, Some(rows.len())));
                    rows.push((false, "spark", cli.id.clone(), cli.name.clone(), cli.version.clone(), format!("{cnt} · {}", binary_name(&cli.command)), sel, true, act.clone()));
                    row_actions.push(act);
                }
                let clamped = picker.selected_index.min(row_actions.len().saturating_sub(1));
                for (head, ridx) in items {
                    if let Some((l, c)) = head { body = body.child(section_head(l, c, &pal)); }
                    if let Some(i) = ridx {
                        let (sb, ic, cid, title, pill, sub, sel, chev, act) = rows[i].clone();
                        body = body.child(self.model_row(&pal, sb, ic, &cid, title, pill, sub, sel, i == clamped, chev, act, cx));
                    }
                }
            }
        } else {
            let cli_id = picker.cli_id.clone().unwrap_or_default();
            let cli = clis.iter().find(|c| c.id == cli_id).cloned();
            let display = if picker.runtime_label.is_empty() { cli.as_ref().map(|c| c.name.clone()).unwrap_or_else(|| cli_id.clone()) } else { picker.runtime_label.clone() };
            header_left = header_left
                .child(ui::icon_button("mp-back", "chevronLeft", 15., &pal, Some(pal.ink_secondary)).on_click(cx.listener(|this, _, _, cx| this.model_picker_back(cx))))
                .child(cli_badge(&cli_id, 22., 6., 9.5, None, &pal))
                .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).overflow_hidden().text_ellipsis().whitespace_nowrap().child(display))
                .when_some(cli.as_ref().filter(|c| !c.version.is_empty()), |el, c| el.child(ui::mono_pill(c.version.clone(), &pal, Some(pal.ink_muted))));
            header_actions = header_actions.child(ui::icon_button("mp-close2", "x", 14., &pal, Some(pal.ink_secondary)).on_click(cx.listener(|this, _, _, cx| this.close_model_picker(cx))));
            if let Some(cli) = cli {
                if !cli.note.is_empty() {
                    body = body.child(div().mx(px(6.)).my(px(4.)).px(px(10.)).py(px(8.)).rounded(px(9.)).border_1().border_color(pal.hairline).bg(pal.well_bg).text_size(px(12.)).text_color(pal.ink_secondary).child(cli.note.clone()));
                }
                let mut opts = vec![AgentModel { id: String::new(), label: t_en(lang, "CLI 默认模型", "CLI default model"), description: t_en(lang, "使用该 CLI 当前默认配置", "Use the CLI default model") }];
                opts.extend(cli.models.iter().filter(|m| !m.id.is_empty() && m.id != "default").cloned());
                show_search |= opts.len() > 6;
                let filtered: Vec<_> = opts.iter().filter(|m| q.is_empty() || m.label.to_lowercase().contains(&q) || m.id.to_lowercase().contains(&q) || m.description.to_lowercase().contains(&q)).cloned().collect();
                if filtered.is_empty() { body = body.child(section_head(t_en(lang, "没有匹配的模型", "No matching models"), None, &pal)); }
                let clamped = picker.selected_index.min(filtered.len().saturating_sub(1));
                for (ridx, m) in filtered.into_iter().enumerate() {
                    let sel = picker.has_initial && picker.initial_cli_id == cli.id && picker.initial_runtime_id == picker.runtime_id && same_model(&picker.initial_model_id, &m.id);
                    let label = if !m.label.is_empty() && opts.iter().filter(|v| v.label == m.label).count() == 1 { m.label.clone() } else { m.id.clone() };
                    let pill = if !m.id.is_empty() && m.id != label && !m.description.is_empty() { m.id.clone() } else { String::new() };
                    let sub = if !m.description.is_empty() { m.description.clone() } else if !m.id.is_empty() && m.id != label { m.id.clone() } else { String::new() };
                    let act = ModelRowAction::SelectModel { cli: cli.clone(), model_id: m.id.clone(), runtime_id: picker.runtime_id.clone() };
                    row_actions.push(act.clone());
                    body = body.child(self.model_row(&pal, true, "spark", &cli.id, label, pill, sub, sel, ridx == clamped, false, act, cx));
                }
            }
        }

        let footer_left = ui::hstack(8.).text_size(px(11.5)).text_color(pal.ink_muted)
            .child(ui::hstack(4.).child(Kbd::label("↑↓")).child(t_en(lang, "选择", "Navigate")))
            .child(ui::hstack(4.).child(Kbd::label("↵")).child(t_en(lang, "确认", "Select")))
            .when(picker.level == 2, |el| el.child(ui::hstack(4.).child(Kbd::label("←")).child(t_en(lang, "返回", "Back"))));
        let mut panel = div().id("model-picker-panel").w(px(w)).rounded(px(if picker.anchored { 15. } else { 18. }))
            .border_1().border_color(pal.sheet_border).bg(pal.sheet_bg).shadow_lg().flex().flex_col().overflow_hidden().occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(ui::row_between(8.).px(px(if picker.anchored { 12. } else { 14. })).py(px(if picker.anchored { 10. } else { 12. }))
                .border_b_1().border_color(pal.hairline).child(header_left).child(header_actions));
        if show_search {
            let ph = if picker.level == 2 { t_en(lang, "筛选模型名称或 ID…", "Filter model name or ID…") } else { t_en(lang, "筛选本机 CLI…", "Filter local CLIs…") };
            panel = panel.child(div().px(px(12.)).pt(px(8.)).pb(px(4.)).child(self.input_widget("mp:search", &picker.filter, &ph, false, 34., window, cx)));
        }
        panel = panel.child(body.overflow_y_scrollbar().id("mp-body"))
            .child(ui::row_between(8.).px(px(14.)).py(px(8.)).border_t_1().border_color(pal.hairline).bg(pal.well_bg).child(footer_left)
                .when(!probing, |el| el.child(ui::button("mp-rescan", t_en(lang, "重新探测", "Detect again"), &pal, ui::BtnKind::Ghost, false).h(px(24.)).px(px(8.))
                    .on_click(cx.listener(|this, _, _, cx| { this.refresh_agent_clis(); cx.notify(); })))));

        let (lvl, f_empty) = (picker.level, filter_text.is_empty());
        let base = div().id("model-picker-overlay").absolute().inset_0().track_focus(&self.model_picker_focus)
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                let len = row_actions.len();
                match ev.keystroke.key.as_str() {
                    "down" if len > 0 => { if let Some(p) = this.model_picker.as_mut() { p.selected_index = (p.selected_index + 1) % len; } cx.stop_propagation(); cx.notify(); }
                    "up" if len > 0 => { if let Some(p) = this.model_picker.as_mut() { p.selected_index = if p.selected_index == 0 { len - 1 } else { p.selected_index - 1 }; } cx.stop_propagation(); cx.notify(); }
                    "enter" if len > 0 => {
                        if let Some(act) = this.model_picker.as_ref().and_then(|p| row_actions.get(p.selected_index.min(len - 1))).cloned() {
                            match act {
                                ModelRowAction::EnterCli { cli_id, runtime_id, label } => this.model_picker_enter_cli(cli_id, runtime_id, label, cx),
                                ModelRowAction::SelectModel { cli, model_id, runtime_id } => this.model_picker_select(&cli, model_id, runtime_id, cx),
                            }
                            cx.stop_propagation();
                        }
                    }
                    "right" if lvl == 1 && len > 0 => {
                        if let Some(ModelRowAction::EnterCli { cli_id, runtime_id, label }) = this.model_picker.as_ref().and_then(|p| row_actions.get(p.selected_index.min(len - 1))).cloned() {
                            this.model_picker_enter_cli(cli_id, runtime_id, label, cx); cx.stop_propagation();
                        }
                    }
                    "left" if lvl == 2 => { this.model_picker_back(cx); cx.stop_propagation(); }
                    "backspace" if lvl == 2 && f_empty => { this.model_picker_back(cx); cx.stop_propagation(); }
                    _ => {}
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_model_picker(cx)));

        let overlay = if picker.anchored {
            let (bl, bt, bb) = picker.anchor_bounds.map_or(((vw - w) * 0.5, vh - 116.0, vh - 32.0), |b| (b.origin.x.as_f32(), b.origin.y.as_f32(), b.origin.y.as_f32() + b.size.height.as_f32()));
            let above = bt > (vh - bb);
            let avail_h = (if above { bt } else { vh - bb } - 16.0).max(160.0);
            let anchored_el = div().absolute().left(px(bl.min(vw - w - 8.0).max(8.0)))
                .when(above, |el| el.bottom(px((vh - bt + 6.0).max(8.0))))
                .when(!above, |el| el.top(px((bb + 6.0).max(8.0))))
                .child(panel.max_h(px(avail_h)));
            let popover = if self.reduced_motion {
                anchored_el.into_any_element()
            } else {
                anchored_el.with_animation(SharedString::from("mp-popover-in"), Animation::new(Duration::from_millis(150)).with_easing(ease_out_quint()),
                    move |el, t| el.opacity(t).mt(px((1.0 - t) * if above { 6.0 } else { -6.0 }))).into_any_element()
            };
            base.bg(theme::clear()).child(popover)
        } else {
            base.flex().items_center().justify_center().bg(pal.backdrop_bg).child(panel)
        };
        Some(overlay.into_any_element())
    }

    #[allow(clippy::too_many_arguments)]
    fn model_row(
        &mut self, pal: &Palette, small: bool, icon_name: &'static str, cli_id: &str,
        title: String, pill: String, sub: String, selected: bool, active: bool, chevron: bool,
        action: ModelRowAction, cx: &mut Context<Self>,
    ) -> AnyElement {
        let hbg = pal.hover_bg;
        let row = ui::hstack(10.).id(SharedString::from(format!("mp-row-{cli_id}-{title}-{sub}"))).w_full().px(px(10.)).py(px(8.))
            .rounded(px(10.)).cursor_pointer().border_1()
            .border_color(if active { pal.hairline_strong } else if selected { pal.hairline } else { theme::clear() })
            .when(active, |el| el.bg(pal.hover_bg)).when(!active && selected, |el| el.bg(pal.active_bg)).hover(move |s| s.bg(hbg))
            .child(cli_badge(cli_id, if small { 22. } else { 28. }, if small { 6. } else { 8. }, if small { 9.5 } else { 10.5 }, Some(icon_name), pal))
            .child(ui::vstack(1.).flex_1().min_w(px(0.))
                .child(ui::hstack(6.)
                    .child(div().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).text_color(pal.ink).child(title))
                    .when(!pill.is_empty(), |el| el.child(ui::mono_pill(pill, pal, Some(pal.ink_muted)))))
                .when(!sub.is_empty(), |el| el.child(div().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(11.5)).text_color(pal.ink_muted).child(sub))))
            .when(selected, |el| el.child(icons::icon("check", 15., pal.ok)))
            .when(chevron, |el| el.child(icons::icon("chevronRight", 14., pal.ink_muted)));
        match action {
            ModelRowAction::EnterCli { cli_id, runtime_id, label } => row.on_click(cx.listener(move |this, _, _, cx| this.model_picker_enter_cli(cli_id.clone(), runtime_id.clone(), label.clone(), cx))),
            ModelRowAction::SelectModel { cli, model_id, runtime_id } => row.on_click(cx.listener(move |this, _, _, cx| this.model_picker_select(&cli, model_id.clone(), runtime_id.clone(), cx))),
        }.into_any_element()
    }
}

pub fn model_selector_field(
    app: &mut AppState, prefix: &'static str, target: ModelPickerTarget, runtime: Option<&LocalModel>,
    _window: &mut Window, cx: &mut Context<AppState>,
) -> AnyElement {
    let (pal, lang) = (*theme::palette(app.theme), app.language);
    let current = match runtime {
        Some(rt) if !rt.cli_id.is_empty() => model_name(app, &rt.cli_id, &rt.model),
        _ => t_en(lang, "选择本机 CLI 和模型", "Select CLI and model"),
    };
    let trigger = ui::row_between(8.).id(SharedString::from(format!("{prefix}-choose"))).w_full().px(px(10.)).py(px(8.))
        .rounded(px(7.)).border_1().border_color(pal.hairline_strong).bg(pal.canvas_bg).cursor_pointer()
        .hover(move |s| s.border_color(pal.ink_muted))
        .child(div().flex_1().min_w(px(0.)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(13.))
            .text_color(if runtime.is_some() { pal.ink } else { pal.ink_muted }).child(current))
        .child(icons::icon("chevronDown", 14., pal.ink_muted))
        .on_click(cx.listener(move |this, _, _, cx| this.open_model_picker(target.clone(), false, None, cx)));
    let mut field = ui::field_wrap(t(lang, "模型"), &pal, trigger);
    if let Some(rt) = runtime.filter(|r| !r.cli_id.is_empty()) {
        let key = format!("{prefix}:test");
        let status = app.connection_test_result.clone().filter(|(k, _, _)| k == &key).map(|(_, ok, msg)| (ok, msg));
        let busy = app.connection_test_pending.as_ref().is_some_and(|(k, _)| k == &key);
        let (cli_id, model, key_cb) = (rt.cli_id.clone(), rt.model.clone(), key);
        field = field.child(ui::hstack(8.)
            .child(ui::button(SharedString::from(format!("{prefix}-test-btn")), if busy { t_en(lang, "正在调用模型…", "Calling model…") } else { t_en(lang, "测试连接", "Test connection") }, &pal, ui::BtnKind::Ghost, busy)
                .h(px(26.)).px(px(8.)).on_click(cx.listener(move |this, _, _, cx| {
                    let req = this.next_request_id; this.next_request_id += 1;
                    this.connection_test_pending = Some((key_cb.clone(), req));
                    this.bridge.consult_model(req, cli_id.clone(), model.clone(), None); cx.notify();
                })))
            .when_some(status, |el, (ok, msg)| el.child(div().flex_1().min_w(px(0.)).text_size(px(12.)).text_color(if ok { pal.ok } else { pal.crit }).child(msg))));
    }
    field.into_any_element()
}
