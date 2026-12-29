use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    div, px, AnyElement, Context, CursorStyle, FontWeight, InteractiveElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::ScrollableElement;
use serde_json::{json, Value};

use crate::bot_fields::{coerce_params, fields_by_source, parse_arguments_text, FieldKind, FieldValue};
use crate::bridge::CreateBotRequest;
use crate::i18n::{t, t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::state::{ActiveDrag, AppState, BotUpdateContext, DropdownOption, ModelPickerTarget};
use crate::theme::{self, Palette};
use crate::ui;
use crate::views::chain_stage::would_form_chain_cycle;
use crate::views::modals::execution_fields_ui;
use crate::views::model_picker::model_selector_field;

pub const ADAPTER_CATALOG: &[(&str, &str)] = &[("http-probe", "HTTP 探测"), ("cli", "CLI 脚本"), ("agent", "Agent")];
const CUSTOM_METRIC_SENTINEL: &str = "__custom__";

fn adapter_label(id: &str) -> &str { ADAPTER_CATALOG.iter().find(|(k, _)| *k == id).map(|(_, l)| *l).unwrap_or(id) }
fn adapter_metrics(adapter: &str) -> &'static [(&'static str, &'static str)] {
    match adapter {
        "http-probe" => &[("failed", "请求失败 (0/1)"), ("status_code", "HTTP 状态码"), ("latency_ms", "响应耗时 (ms)")],
        "cli" => &[("failed", "命令失败 (0/1)"), ("exit_code", "退出码"), ("duration_ms", "执行耗时 (ms)")],
        _ => &[],
    }
}
fn supports_custom_metrics(sources: &[SourceSpec]) -> bool { sources.iter().any(|s| s.adapter != "http-probe") }
fn bot_uses_agent(bot: &BotRecord, spec: &BotSpec) -> bool {
    normalize_bot_type(&bot.bot_type) == "agent_task" || spec.sources.iter().any(|s| s.adapter == "agent")
}
fn dd_opt(v: impl Into<String>, label: impl Into<String>, f: impl Fn(&mut AppState, &mut Context<AppState>) + 'static) -> DropdownOption {
    DropdownOption { value: v.into(), label: label.into(), on_select: Rc::new(f) }
}
fn edit_draft_mut<'a>(this: &'a mut AppState, bot_id: &str) -> Option<&'a mut EditBotDraft> {
    this.edit_draft.as_mut().filter(|d| d.bot_id == bot_id)
}
fn edit_pred_mut<'a>(this: &'a mut AppState, bot_id: &str, idx: usize) -> Option<&'a mut Predicate> {
    edit_draft_mut(this, bot_id)?.spec.as_mut()?.judge.predicates.get_mut(idx)
}
fn section_title(label: impl Into<SharedString>, pal: &Palette) -> gpui::Div {
    div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink_muted).child(label.into())
}
fn section_wrap(pal: &Palette) -> gpui::Div {
    ui::vstack(8.).pb(px(14.)).mb(px(14.)).border_b_1().border_color(pal.hairline)
}
fn mini_field(label: impl Into<SharedString>, pal: &Palette, el: impl IntoElement) -> gpui::Div {
    ui::vstack(3.).flex_1().min_w(px(0.)).child(div().text_size(px(11.)).text_color(pal.ink_muted).child(label.into())).child(el)
}
fn json_str_arr(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

fn collect_predicate_metrics(spec: &BotSpec, latest_obs: &[Value], lang: UiLanguage) -> Vec<(String, String)> {
    let mut map: Vec<(String, String)> = Vec::new();
    let push_uniq = |map: &mut Vec<(String, String)>, k: &str, l: String| {
        if !k.is_empty() && k != CUSTOM_METRIC_SENTINEL && !map.iter().any(|(ek, _)| ek == k) { map.push((k.into(), l)); }
    };
    for s in &spec.sources { for &(k, l) in adapter_metrics(&s.adapter) { push_uniq(&mut map, k, l.into()); } }
    let prefix = t_en(lang, "自定义", "Custom");
    for obs in latest_obs {
        for k in json_str_arr(obs.get("payload").and_then(|p| p.get("custom_metrics"))) {
            let kt = k.trim();
            push_uniq(&mut map, kt, format!("{prefix} · {kt}"));
        }
    }
    for p in &spec.judge.predicates {
        let kt = p.metric.trim();
        push_uniq(&mut map, kt, format!("{prefix} · {kt}"));
    }
    map
}

fn resolve_predicate_metric(cur: &str, custom: Option<&str>) -> (String, bool) {
    if cur == CUSTOM_METRIC_SENTINEL || cur.trim().is_empty() {
        return match custom.map(str::trim).filter(|s| !s.is_empty()) {
            Some(c) => (c.into(), true),
            None => (CUSTOM_METRIC_SENTINEL.into(), false),
        };
    }
    (cur.into(), false)
}

fn has_incomplete_predicate_metric(preds: &[Predicate]) -> bool {
    preds.iter().any(|p| p.metric.trim().is_empty() || p.metric == CUSTOM_METRIC_SENTINEL)
}

fn build_metric_dropdown_options(metric_map: &[(String, String)], bot_id: &str, idx: usize, custom_key: &str, allow_custom: bool, lang: UiLanguage) -> Vec<DropdownOption> {
    let mut opts: Vec<DropdownOption> = metric_map.iter().map(|(k, l)| {
        let (key, bid, ck) = (k.clone(), bot_id.to_string(), custom_key.to_string());
        dd_opt(key.clone(), l.clone(), move |this, cx| {
            if let Some(p) = edit_pred_mut(this, &bid, idx) { p.metric = key.clone(); }
            this.inputs.remove(&ck); cx.notify();
        })
    }).collect();
    if allow_custom {
        let (bid, ck) = (bot_id.to_string(), custom_key.to_string());
        opts.push(dd_opt(CUSTOM_METRIC_SENTINEL, t_en(lang, "自定义指标…", "Custom metric…"), move |this, cx| {
            if let Some(p) = edit_pred_mut(this, &bid, idx) { p.metric = CUSTOM_METRIC_SENTINEL.into(); }
            this.inputs.remove(&ck); cx.notify();
        }));
    }
    opts
}

pub fn resolve_avatar_id(avatar: &str) -> String {
    crate::avatars::resolve_crew_avatar((!avatar.trim().is_empty()).then_some(avatar)).id.into()
}

impl AppState {
    pub fn init_edit_draft(&self, bot: &BotRecord) -> EditBotDraft {
        EditBotDraft {
            bot_id: bot.id.clone(), avatar: resolve_avatar_id(&bot.config.avatar),
            name: bot.name.clone(), description: bot.description.clone(),
            spec: Some(spec_of(bot)), config: Some(bot.config.clone()),
        }
    }

    pub fn open_bot_inspector(&mut self, bot_id: &str, cx: &mut Context<Self>) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id).cloned() else { return };
        if self.active_bot().is_none_or(|b| b.id != bot_id) { self.selected_snapshot = None; self.expanded_finding_id = None; }
        self.ensure_agent_clis_loaded();
        self.remember_non_settings_center();
        self.center = CenterMode::Bot { bot_id: bot_id.into() };
        self.edit_draft = Some(self.init_edit_draft(&bot));
        self.inspector_error.clear();
        self.inspector_collapsed = false;
        self.exec_edits.remove(&format!("insp:{bot_id}:exec"));
        self.remove_inputs_with_prefix(&format!("insp:{bot_id}:"));
        self.bridge.load_bot_memory(bot_id.into());
        cx.notify();
    }

    pub fn close_inspector(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.edit_draft.take().map(|d| d.bot_id) { self.exec_edits.remove(&format!("insp:{id}:exec")); }
        self.inspector_collapsed = true;
        self.inspector_error.clear();
        self.pending_focus_root = true;
        cx.notify();
    }

    pub fn discard_inspector_draft(&mut self, cx: &mut Context<Self>) {
        if let Some(bot) = self.active_bot() {
            self.edit_draft = Some(self.init_edit_draft(&bot));
            self.inspector_error.clear();
            self.remove_inputs_with_prefix(&format!("insp:{}:", bot.id));
            self.exec_edits.clear();
            cx.notify();
        }
    }

    pub fn sync_edit_draft_from_inputs(&mut self, bot_id: &str, cx: &mut Context<Self>) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id).cloned() else { return };
        let Some(mut draft) = self.edit_draft.clone().filter(|d| d.bot_id == bot_id) else { return };
        let prefix = format!("insp:{bot_id}:");
        if self.inputs.contains_key(&format!("{prefix}name")) { draft.name = self.input_value(&format!("{prefix}name"), cx); }
        if self.inputs.contains_key(&format!("{prefix}desc")) { draft.description = self.input_value(&format!("{prefix}desc"), cx); }
        let mut config = draft.config.clone().unwrap_or_else(|| bot.config.clone());
        if let Ok(exec) = self.collect_execution(&format!("{prefix}exec"), &config.execution, false, cx) { config.execution = exec; }
        let mut spec = draft.spec.clone().unwrap_or_else(|| spec_of(&bot));
        for (i, src) in spec.sources.iter_mut().enumerate() {
            let sp = format!("{prefix}src:{i}:");
            if self.inputs.contains_key(&format!("{sp}target")) { src.target = self.input_value(&format!("{sp}target"), cx).trim().into(); }
            if self.inputs.contains_key(&format!("{sp}every")) {
                if let Ok(v) = self.input_value(&format!("{sp}every"), cx).trim().parse::<u64>() { src.every_seconds = v.max(60); }
            }
            if self.inputs.contains_key(&format!("{sp}window")) {
                if let Ok(v) = self.input_value(&format!("{sp}window"), cx).trim().parse::<u64>() { src.window_seconds = v.max(60); }
            }
            if self.inputs.contains_key(&format!("{sp}params")) {
                let raw = self.input_value(&format!("{sp}params"), cx);
                match serde_json::from_str::<Value>(if raw.trim().is_empty() { "{}" } else { &raw }) {
                    Ok(v @ Value::Object(_)) => src.params = v,
                    Ok(_) => self.inspector_error = "参数需要是 JSON 对象".into(),
                    Err(e) => self.inspector_error = format!("参数 JSON 解析失败：{e}"),
                }
                continue;
            }
            if src.adapter == "cli" {
                let ck = format!("{sp}param:script_command");
                if self.inputs.contains_key(&ck) {
                    let cmd = self.input_value(&ck, cx).trim().to_string();
                    let prev = json_str_arr(src.params.get("script_args"));
                    let prev_t = prev.join("\n");
                    let ak = format!("{sp}param:script_args");
                    let args_raw = self.inputs.contains_key(&ak).then(|| self.input_value(&ak, cx));
                    if let Some(obj) = src.params.as_object_mut() {
                        obj.insert("script_command".into(), Value::String(cmd.clone()));
                        if let Some(raw) = args_raw {
                            let parsed = parse_arguments_text(&raw, Some(&prev), Some(&prev_t), Some(&cmd));
                            obj.insert("script_args".into(), json!(parsed));
                        }
                    }
                }
                continue;
            }
            set_source_params_from_inputs(self, cx, &sp, &src.adapter, &mut src.params);
        }
        if !bot_uses_agent(&bot, &spec) {
            let mut clear = Vec::new();
            spec.judge.predicates = spec.judge.predicates.iter().enumerate().map(|(i, p)| {
                let pp = format!("{prefix}pred:{i}:");
                let ck = format!("{pp}metric_custom");
                let (metric, do_clear) = resolve_predicate_metric(&p.metric, self.inputs.contains_key(&ck).then(|| self.input_value(&ck, cx)).as_deref());
                if do_clear { clear.push(ck); }
                let value = self.input_value(&format!("{pp}value"), cx).trim().parse::<f64>().unwrap_or(p.value);
                let require_windows = self.input_value(&format!("{pp}windows"), cx).trim().parse::<u32>().unwrap_or(p.require_windows).max(1);
                Predicate { metric, value, require_windows, ..p.clone() }
            }).collect();
            for k in clear { self.inputs.remove(&k); }
        }
        let gk = format!("{prefix}chain:metric_expr");
        if self.inputs.contains_key(&gk) {
            let tr = config.chain_trigger.get_or_insert_with(ChainTrigger::default);
            tr.metric_expr = self.input_value(&gk, cx).trim().to_string();
        }
        let fk = format!("{prefix}group");
        if self.inputs.contains_key(&fk) {
            config.group = self.input_value(&fk, cx).trim().to_string();
        }
        draft.name = draft.name.trim().into();
        draft.description = draft.description.trim().into();
        draft.config = Some(config); draft.spec = Some(spec);
        self.edit_draft = Some(draft);
    }

    pub fn save_inspector(&mut self, bot_id: &str, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id).cloned() else { return };
        self.inspector_error.clear();
        self.sync_edit_draft_from_inputs(bot_id, cx);
        let Some(draft) = self.edit_draft.clone().filter(|d| d.bot_id == bot_id) else { return };
        let name = draft.name.trim().to_string();
        if name.is_empty() { self.inspector_error = "Bot 名称不能为空".into(); cx.notify(); return; }
        if !self.inspector_error.is_empty() { cx.notify(); return; }
        let mut config = draft.config.unwrap_or_else(|| bot.config.clone());
        let mut spec = draft.spec.unwrap_or_else(|| spec_of(&bot));
        config.notify_channels.retain(|c| c != "__pick__");
        for r in &mut spec.routes { r.channels.retain(|c| c != "__pick__"); }
        if !bot_uses_agent(&bot, &spec) && has_incomplete_predicate_metric(&spec.judge.predicates) {
            self.inspector_error = t_en(self.language, "请填写自定义指标名，或删除空白告警规则", "Enter a custom metric name or remove the empty alert rule");
            cx.notify(); return;
        }
        let exec_prefix = format!("insp:{bot_id}:exec");
        match self.collect_execution(&exec_prefix, &config.execution, true, cx) {
            Ok(exec) => config.execution = exec,
            Err(err) => { self.inspector_error = format!("{}：{err}", t_en(self.language, "保存失败", "Save failed")); cx.notify(); return; }
        }
        config.avatar = draft.avatar;
        self.pending_bot_update = Some(BotUpdateContext::InspectorSave);
        self.bridge.update_bot(CreateBotRequest {
            id: bot.id, name, description: draft.description.trim().into(),
            bot_type: normalize_bot_type(&bot.bot_type).into(), enabled: bot.enabled, config, spec: Some(spec),
        });
        cx.notify();
    }

    pub fn render_inspector(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.inspector_collapsed || !matches!(self.center, CenterMode::Bot { .. }) { return None; }
        let bot = self.active_bot()?;
        let (bot_id, pal, lang) = (bot.id.clone(), *theme::palette(self.theme), self.language);
        if self.edit_draft.as_ref().is_none_or(|d| d.bot_id != bot_id) { self.edit_draft = Some(self.init_edit_draft(&bot)); }
        let draft = self.edit_draft.clone().unwrap();
        let bot_cfg = draft.config.clone().unwrap_or_else(|| bot.config.clone());
        let spec = draft.spec.clone().unwrap_or_else(|| spec_of(&bot));
        let selected_avatar = if draft.avatar.is_empty() { resolve_avatar_id(&bot_cfg.avatar) } else { draft.avatar.clone() };
        let has_agent = bot_uses_agent(&bot, &spec);
        let prefix = format!("insp:{bot_id}:");

        let header = ui::row_between(10.).px(px(14.)).py(px(10.)).border_b_1().border_color(pal.hairline)
            .child(div().flex_1().min_w(px(0.)).overflow_hidden().text_ellipsis().whitespace_nowrap()
                .text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink)
                .child(format!("{} · {}", t(lang, "编辑"), bot.name)))
            .child(ui::with_tooltip(ui::icon_button("close-inspector", "x", 15., &pal, Some(pal.ink_muted))
                .on_click(cx.listener(|this, _, _, cx| this.close_inspector(cx))), t_en(lang, "关闭检查器 (Esc)", "Close inspector (Esc)")));

        let existing_groups: Vec<String> = {
            let mut set = std::collections::BTreeSet::new();
            for b in &self.bots {
                let g = b.config.group.trim();
                if !g.is_empty() { set.insert(g.to_string()); }
            }
            set.into_iter().take(8).collect()
        };
        let mut group_pills = div().flex().flex_wrap().gap(px(5.)).mt(px(5.));
        for (gi, gname) in existing_groups.iter().enumerate() {
            let is_cur = bot_cfg.group.trim() == gname.as_str();
            let (bid_g, g_val, hover_bg) = (bot_id.clone(), gname.clone(), pal.active_bg);
            group_pills = group_pills.child(
                div().id(SharedString::from(format!("insp-group-pill-{gi}"))).px(px(7.)).py(px(2.)).rounded(px(6.))
                    .border_1().border_color(if is_cur { pal.sky } else { pal.hairline })
                    .bg(if is_cur { pal.sky_tint } else { pal.pill_bg })
                    .text_size(px(11.)).text_color(if is_cur { pal.sky } else { pal.ink_secondary })
                    .cursor_pointer().hover(move |s| s.bg(hover_bg))
                    .child(gname.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sync_edit_draft_from_inputs(&bid_g, cx);
                        if let Some(c) = edit_draft_mut(this, &bid_g).and_then(|d| d.config.as_mut()) {
                            c.group = if c.group.trim() == g_val.as_str() { String::new() } else { g_val.clone() };
                        }
                        this.inputs.remove(&format!("insp:{bid_g}:group"));
                        cx.notify();
                    })),
            );
        }
        let mut body = ui::vstack(0.).flex_1().min_h(px(0.)).p(px(16.))
            .child(section_wrap(&pal).gap(px(0.))
                .child(ui::field_wrap(t(lang, "名称"), &pal, self.input_widget(&format!("{prefix}name"), &draft.name, "", false, 34., window, cx)))
                .child(ui::field_wrap(t(lang, "职责说明"), &pal, self.input_widget(&format!("{prefix}desc"), &draft.description, "", false, 34., window, cx)))
                .child(ui::field_wrap(t_en(lang, "分组（可选）", "Folder (optional)"), &pal,
                    ui::vstack(0.)
                        .child(self.input_widget(&format!("{prefix}group"), &bot_cfg.group, &t_en(lang, "例如 运维 / 研发 / 日报", "e.g. Ops / Eng / Daily"), false, 34., window, cx))
                        .when(!existing_groups.is_empty(), |el| el.child(group_pills)))));

        let single_simple = spec.sources.len() == 1 && (has_agent || spec.sources[0].params.get("script_command").and_then(Value::as_str).is_some());
        let bid_add = bot_id.clone();
        let mut sources_sec = section_wrap(&pal).gap(px(0.)).child(ui::row_between(8.).mb(px(8.))
            .child(section_title(if single_simple { t_en(lang, "任务", "Task") } else { format!("{} ({})", t(lang, "数据源"), spec.sources.len()) }, &pal))
            .child(ui::button("btn-add-source", t_en(lang, "添加数据源", "Add source"), &pal, ui::BtnKind::Ghost, false).h(px(26.)).px(px(8.))
                .child(icons::icon("plus", 12., pal.ink_secondary))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.sync_edit_draft_from_inputs(&bid_add, cx);
                    if let Some(s) = edit_draft_mut(this, &bid_add).and_then(|d| d.spec.as_mut()) {
                        s.sources.push(SourceSpec { id: format!("src_{}", now_ms()), adapter: "http-probe".into(), target: String::new(), enabled: true, every_seconds: 300, window_seconds: 3600, auth_ref: String::new(), params: json!({}) });
                    }
                    cx.notify();
                }))));
        if spec.sources.is_empty() {
            sources_sec = sources_sec.child(ui::hint_text(t_en(lang, "添加数据源后可配置并执行 Bot。", "Add a source to configure and run this Bot."), &pal));
        }
        for (i, src) in spec.sources.iter().enumerate() {
            sources_sec = sources_sec.child(self.render_source_card(&bot_id, i, src, &pal, window, cx));
        }
        body = body.child(sources_sec);

        if has_agent {
            let rt = bot_cfg.agent_runtime.as_ref().map(LocalModel::from_config).or_else(|| {
                if !bot_cfg.inherit_agent_runtime { return None; }
                let runtimes = self.settings.as_ref()?.agent_runtimes.as_slice();
                let id = if !bot_cfg.agent_runtime_id.is_empty() { &bot_cfg.agent_runtime_id } else { &self.settings.as_ref()?.default_agent_runtime_id };
                runtimes.iter().find(|r| r.id == *id).or_else(|| runtimes.first())
                    .map(|r| LocalModel { cli_id: r.cli_id.clone(), command: r.command.clone(), model: r.model.clone() })
            });
            let fallbacks = bot_cfg.fallback_runtimes.clone();
            fn norm_m(m: &str) -> &str { let t = m.trim(); if t == "default" { "" } else { t } }
            let primary_pair = rt.as_ref().map(|r| (r.cli_id.clone(), r.model.clone()));
            let matching_others = primary_pair.as_ref().map(|(pc, pm)| {
                self.bots.iter().filter(|b| {
                    b.id != bot_id && b.config.agent_runtime.as_ref().is_some_and(|r| r.cli_id == *pc && norm_m(&r.model) == norm_m(pm))
                }).count()
            }).unwrap_or(0);
            let mut fb_box = ui::vstack(6.).mt(px(10.)).pt(px(10.)).border_t_1().border_color(pal.hairline)
                .child(ui::row_between(6.)
                    .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(pal.ink_secondary).child(t_en(lang, "备用容灾模型（主模型受限自动切换）", "Backup models (auto-failover)")))
                    .when(fallbacks.len() < 3, |el| {
                        let bid_fb = bot_id.clone();
                        el.child(ui::button("btn-add-fallback", t_en(lang, "添加", "Add"), &pal, ui::BtnKind::Ghost, false).h(px(24.)).px(px(8.))
                            .child(icons::icon("plus", 12., pal.ink_secondary))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_model_picker(ModelPickerTarget::BotFallbackAdd { bot_id: bid_fb.clone() }, false, None, cx);
                            })))
                    }));
            for (fi, fb) in fallbacks.iter().enumerate() {
                let lbl = crate::views::model_picker::model_name(self, &fb.cli_id, &fb.model);
                let (b_up, b_dn, b_rm) = (bot_id.clone(), bot_id.clone(), bot_id.clone());
                fb_box = fb_box.child(ui::row_between(6.).px(px(8.)).py(px(5.)).rounded(px(7.)).border_1().border_color(pal.hairline).bg(pal.canvas_bg)
                    .child(ui::hstack(6.).flex_1().min_w(px(0.))
                        .child(div().font_family(theme::mono_font()).text_size(px(11.)).text_color(pal.ink_muted).child(format!("{}.", fi + 1)))
                        .child(div().truncate().text_size(px(12.5)).text_color(pal.ink).child(lbl)))
                    .child(ui::hstack(2.).flex_shrink_0()
                        .when(fi > 0, |el| el.child(ui::icon_button(SharedString::from(format!("fb-up-{fi}")), "chevronUp", 12., &pal, Some(pal.ink_muted))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(c) = edit_draft_mut(this, &b_up).and_then(|d| d.config.as_mut()) {
                                    if fi < c.fallback_runtimes.len() { c.fallback_runtimes.swap(fi - 1, fi); }
                                }
                                cx.notify();
                            }))))
                        .when(fi + 1 < fallbacks.len(), |el| el.child(ui::icon_button(SharedString::from(format!("fb-dn-{fi}")), "chevronDown", 12., &pal, Some(pal.ink_muted))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(c) = edit_draft_mut(this, &b_dn).and_then(|d| d.config.as_mut()) {
                                    if fi + 1 < c.fallback_runtimes.len() { c.fallback_runtimes.swap(fi, fi + 1); }
                                }
                                cx.notify();
                            }))))
                        .child(ui::icon_button(SharedString::from(format!("fb-rm-{fi}")), "x", 12., &pal, Some(pal.ink_muted))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(c) = edit_draft_mut(this, &b_rm).and_then(|d| d.config.as_mut()) {
                                    if fi < c.fallback_runtimes.len() { c.fallback_runtimes.remove(fi); }
                                }
                                cx.notify();
                            })))));
            }
            if !fallbacks.is_empty() && matching_others > 0 {
                if let Some((pc, pm)) = primary_pair {
                    let (bid_bulk, fbs_c) = (bot_id.clone(), fallbacks.clone());
                    let lbl = if lang == UiLanguage::En { format!("Copy backups to {matching_others} Bot(s) on same model") } else { format!("套用到其余 {matching_others} 个同主模型 Bot") };
                    fb_box = fb_box.child(ui::button("btn-bulk-fallback", lbl, &pal, ui::BtnKind::Normal, false).h(px(28.)).px(px(10.))
                        .on_click(cx.listener(move |this, _, _, _| {
                            this.bridge.bulk_apply_fallback_runtimes(bid_bulk.clone(), pc.clone(), pm.clone(), fbs_c.clone());
                        })));
                }
            }
            body = body.child(section_wrap(&pal).gap(px(0.))
                .child(ui::row_between(8.).mb(px(8.))
                    .child(section_title(t_en(lang, "本机模型", "Local model"), &pal))
                    .child(ui::button("refresh-agent-clis", t_en(lang, "重新探测", "Detect again"), &pal, ui::BtnKind::Ghost, self.agent_clis.is_none()).h(px(26.)).px(px(8.))
                        .on_click(cx.listener(|this, _, _, cx| if this.agent_clis.is_some() { this.refresh_agent_clis(); cx.notify(); }))))
                .child(model_selector_field(self, "bot-agent", ModelPickerTarget::BotAgent { bot_id: bot_id.clone() }, rt.as_ref(), window, cx))
                .child(fb_box));
        }

        let adv = self.inspector_advanced_open;
        body = body.child(ui::hstack(6.).id("insp-advanced-toggle").py(px(6.)).cursor_pointer()
            .text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(pal.ink_muted)
            .child(icons::icon(if adv { "chevronDown" } else { "chevronRight" }, 13., pal.ink_muted))
            .child(t(lang, "高级设置"))
            .on_click(cx.listener(|this, _, _, cx| { this.inspector_advanced_open = !this.inspector_advanced_open; cx.notify(); })));

        if adv {
            body = body.child(self.render_chain_section(&bot, &bot_cfg, &pal, window, cx));
            if has_agent { body = body.child(self.render_memory_section(&bot_id, &bot_cfg, &pal, cx)); }
            if spec.sources.iter().any(|s| matches!(s.adapter.as_str(), "agent" | "cli")) {
                let exec_ui = execution_fields_ui(self, &format!("{prefix}exec"), &bot_cfg.execution, window, cx);
                body = body.child(section_wrap(&pal).gap(px(0.)).child(exec_ui));
            }
            let mut av_grid = div().flex().flex_wrap().gap(px(8.));
            for crew in crate::avatars::CREW_AVATARS {
                let (sid, active, bid) = (crew.id.to_string(), selected_avatar == crew.id, bot_id.clone());
                let lbl = if lang == UiLanguage::En { crew.label_en } else { crew.label };
                av_grid = av_grid.child(ui::with_tooltip(
                    div().id(SharedString::from(format!("avatar-{sid}"))).w(px(58.)).py(px(7.)).rounded(px(9.)).border_1()
                        .border_color(if active { pal.ink } else { pal.hairline }).bg(if active { pal.active_bg } else { pal.canvas_bg })
                        .flex().items_center().justify_center().cursor_pointer().hover(move |s| s.bg(pal.hover_bg))
                        .child(ui::avatar(Some(crew.id), 36.))
                        .on_click(cx.listener(move |this, _, _, cx| { if let Some(d) = edit_draft_mut(this, &bid) { d.avatar = sid.clone(); } cx.notify(); })),
                    lbl,
                ));
            }
            body = body.child(section_wrap(&pal).child(section_title(t(lang, "头像"), &pal)).child(av_grid));
            if !has_agent { body = body.child(self.render_predicates_section(&bot_id, &spec, &pal, window, cx)); }
            let deliv = self.render_bot_delivery_fields(&bot_id, &pal, window, cx);
            body = body.child(ui::vstack(0.).pb(px(14.)).child(deliv));
        }

        let bid_save = bot_id.clone();
        let footer = ui::vstack(6.).px(px(16.)).py(px(10.)).border_t_1().border_color(pal.hairline)
            .when(!self.inspector_error.is_empty(), |el| el.child(div().text_size(px(12.)).text_color(pal.crit).child(self.inspector_error.clone())))
            .child(ui::hstack(8.)
                .child(ui::button("discard-draft", t_en(lang, "放弃草稿", "Discard draft"), &pal, ui::BtnKind::Ghost, false).flex_1().h(px(38.))
                    .on_click(cx.listener(|this, _, _, cx| this.discard_inspector_draft(cx))))
                .child(ui::button("btn-save-bot", t(lang, "保存配置"), &pal, ui::BtnKind::Primary, false).flex_1().min_h(px(38.)).rounded(px(13.))
                    .on_click(cx.listener(move |this, _, w, cx| this.save_inspector(&bid_save, w, cx)))));

        let dragging = matches!(self.active_drag, Some(ActiveDrag::InspectorWidth { .. }));
        let handle = div().id("inspector-resize-handle").absolute().left(px(-3.)).top_0().bottom_0().w(px(6.))
            .flex().items_center().justify_center().cursor(CursorStyle::ResizeColumn).group("insp-resize")
            .child(div().h_full().w(px(if dragging { 2.0 } else { 1.0 })).bg(if dragging { pal.sky } else { theme::clear() })
                .group_hover("insp-resize", move |s| s.w(px(2.0)).bg(pal.sky)))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                if ev.click_count >= 2 { this.inspector_width = 344.0; this.prefs.inspector_width = 344.0; this.save_prefs(); this.active_drag = None; }
                else { this.active_drag = Some(ActiveDrag::InspectorWidth { start_x: ev.position.x.into(), start_width: this.inspector_width }); }
                cx.stop_propagation(); cx.notify();
            }));

        Some(div().id("inspector").relative().w(px(self.inspector_width.clamp(280., 640.))).flex_shrink_0().h_full().min_h(px(0.))
            .bg(pal.inspector_bg).border_l_1().border_color(pal.hairline).flex().flex_col()
            .child(header).child(body.overflow_y_scrollbar().id("insp-body")).child(footer).child(handle).into_any_element())
    }

    fn render_source_card(&mut self, bot_id: &str, i: usize, src: &SourceSpec, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (lang, kind, sp) = (self.language, src.adapter.clone(), format!("insp:{bot_id}:src:{i}:"));
        let (bid_ad, bid_en, bid_del, enabled) = (bot_id.to_string(), bot_id.to_string(), bot_id.to_string(), src.enabled);
        let ad_sel = self.select_control(SharedString::from(format!("{sp}adapter-sel")), adapter_label(&kind), move || {
            ADAPTER_CATALOG.iter().map(|&(id, lbl)| {
                let bid = bid_ad.clone();
                dd_opt(id, lbl, move |this, cx| {
                    this.sync_edit_draft_from_inputs(&bid, cx);
                    if let Some(s) = edit_draft_mut(this, &bid).and_then(|d| d.spec.as_mut()).and_then(|s| s.sources.get_mut(i)) { s.adapter = id.into(); }
                    this.remove_inputs_with_prefix(&format!("insp:{bid}:src:{i}:")); cx.notify();
                })
            }).collect()
        }, cx);
        let mut card = ui::vstack(8.).p(px(10.)).mb(px(8.)).rounded(px(8.)).border_1().border_color(pal.hairline).bg(pal.well_bg)
            .child(ui::hstack(6.).child(div().flex_1().child(ad_sel))
                .child(ui::checkbox_control(SharedString::from(format!("{sp}enabled")), enabled, pal, t(lang, "启用"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sync_edit_draft_from_inputs(&bid_en, cx);
                        if let Some(s) = edit_draft_mut(this, &bid_en).and_then(|d| d.spec.as_mut()).and_then(|s| s.sources.get_mut(i)) { s.enabled = !enabled; }
                        cx.notify();
                    })))
                .child(ui::icon_button(SharedString::from(format!("{sp}del")), "trash", 13., pal, Some(pal.ink_muted))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sync_edit_draft_from_inputs(&bid_del, cx);
                        if let Some(s) = edit_draft_mut(this, &bid_del).and_then(|d| d.spec.as_mut()) { if i < s.sources.len() { s.sources.remove(i); } }
                        this.remove_inputs_with_prefix(&format!("insp:{bid_del}:")); cx.notify();
                    }))));
        if kind == "http-probe" {
            card = card.child(ui::field_wrap("目标 URL", pal, self.input_widget(&format!("{sp}target"), &src.target, "https://example.com/health", false, 32., window, cx)));
        }
        card = card.child(ui::field_wrap(t_en(lang, "检查间隔（秒）", "Check interval (seconds)"), pal, self.input_widget(&format!("{sp}every"), &src.every_seconds.to_string(), "300", false, 32., window, cx)));
        if kind == "cli" {
            let cmd = src.params.get("script_command").and_then(Value::as_str).unwrap_or("");
            let args = json_str_arr(src.params.get("script_args")).join("\n");
            card = card.child(ui::field_wrap(t_en(lang, "命令或可执行脚本", "Command or executable script"), pal, self.input_widget(&format!("{sp}param:script_command"), cmd, "/path/to/check-backup.sh", false, 32., window, cx)))
                .child(ui::field_wrap(t_en(lang, "参数（可选，每行一个）", "Arguments (optional, one per line)"), pal, self.textarea_widget(&format!("{sp}param:script_args"), &args, "", 3, window, cx)));
        } else if let (Some(fields), false) = (fields_by_source(&kind), kind == "http-probe" && src.params.get("targets").and_then(Value::as_array).is_some()) {
            let coerced = coerce_params(&kind, &src.params);
            for f in fields {
                let (key, label) = (format!("{sp}param:{}", f.key), t(lang, f.label));
                match f.kind {
                    FieldKind::Checkbox => {
                        let checked = coerced.get(f.key).and_then(Value::as_bool).unwrap_or(matches!(f.fallback, Some(FieldValue::Bool(true))));
                        let (bid, fk) = (bot_id.to_string(), f.key.to_string());
                        card = card.child(ui::checkbox_control(SharedString::from(key), checked, pal, label).on_click(cx.listener(move |this, _, _, cx| {
                            this.sync_edit_draft_from_inputs(&bid, cx);
                            if let Some(obj) = edit_draft_mut(this, &bid).and_then(|d| d.spec.as_mut()).and_then(|s| s.sources.get_mut(i)).and_then(|s| s.params.as_object_mut()) {
                                obj.insert(fk.clone(), Value::Bool(!checked));
                            }
                            cx.notify();
                        })));
                    }
                    FieldKind::Number => {
                        let val = coerced.get(f.key).map(|v| v.as_i64().map(|n| n.to_string()).or_else(|| v.as_f64().map(|n| n.to_string())).unwrap_or_default())
                            .or_else(|| match f.fallback { Some(FieldValue::Num(n)) => Some(n.to_string()), _ => None }).unwrap_or_default();
                        card = card.child(ui::field_wrap(label, pal, self.input_widget(&key, &val, "", false, 32., window, cx)));
                    }
                    FieldKind::Lines | FieldKind::Arguments | FieldKind::Textarea => {
                        let val = coerced.get(f.key).map(|v| if v.is_array() { json_str_arr(Some(v)).join("\n") } else { v.as_str().unwrap_or("").into() }).unwrap_or_default();
                        card = card.child(ui::field_wrap(label, pal, self.textarea_widget(&key, &val, "", 3, window, cx)));
                    }
                    FieldKind::Text | FieldKind::Password => {
                        let val = coerced.get(f.key).and_then(Value::as_str).unwrap_or("").to_string();
                        card = card.child(ui::field_wrap(label, pal, self.input_widget(&key, &val, "", f.kind == FieldKind::Password, 32., window, cx)));
                    }
                }
            }
        } else {
            let raw = serde_json::to_string_pretty(&src.params).unwrap_or_default();
            card = card.child(ui::field_wrap(t_en(lang, "参数 JSON", "Parameters JSON"), pal, self.textarea_widget(&format!("{sp}params"), &raw, "{}", 4, window, cx)));
        }
        card.into_any_element()
    }

    fn render_chain_section(&mut self, bot: &BotRecord, cfg: &BotConfig, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (lang, ct, bid) = (self.language, cfg.chain_trigger.clone().unwrap_or_default(), bot.id.clone());
        let bid_en = bid.clone();
        let mut sec = section_wrap(pal).child(section_title(t(lang, "协作联动（上游触发）"), pal))
            .child(ui::switch_row("edit-chain-enabled", t(lang, "由上游 Bot 完成后自动触发"), None, ct.enabled, pal)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(c) = edit_draft_mut(this, &bid_en).and_then(|d| d.config.as_mut()) {
                        let tr = c.chain_trigger.get_or_insert_with(ChainTrigger::default);
                        tr.enabled = !ct.enabled;
                    }
                    cx.notify();
                })));
        if ct.enabled {
            let eligible: Vec<_> = self.bots.iter().filter(|c| !would_form_chain_cycle(&self.bots, &bot.id, &c.id)).cloned().collect();
            let up_lbl = if ct.upstream_bot_id.is_empty() { t_en(lang, "选择上游 Bot", "Select upstream Bot") }
                else { eligible.iter().find(|b| b.id == ct.upstream_bot_id).map(|b| b.name.clone()).unwrap_or_else(|| ct.upstream_bot_id.clone()) };
            let (bid_up, elig_cb) = (bid.clone(), eligible.clone());
            let up_sel = self.select_control("edit-chain-upstream", up_lbl, move || {
                let b0 = bid_up.clone();
                let mut opts = vec![dd_opt("", t_en(lang, "选择上游 Bot", "Select upstream Bot"), move |this, cx| {
                    if let Some(t) = edit_draft_mut(this, &b0).and_then(|d| d.config.as_mut()).and_then(|c| c.chain_trigger.as_mut()) { t.upstream_bot_id.clear(); }
                    cx.notify();
                })];
                for b in &elig_cb {
                    let (id, bid) = (b.id.clone(), bid_up.clone());
                    opts.push(dd_opt(id.clone(), b.name.clone(), move |this, cx| {
                        if let Some(t) = edit_draft_mut(this, &bid).and_then(|d| d.config.as_mut()).and_then(|c| c.chain_trigger.as_mut()) { t.upstream_bot_id = id.clone(); }
                        cx.notify();
                    }));
                }
                opts
            }, cx);
            let whens = [
                ("on_attention", "有异常或需关注时（推荐）"), ("on_success", "仅上游成功完成时（无报错）"),
                ("on_findings", "有新发现或状态变动时"), ("on_failure", "仅上游失败或部分异常时"), ("always", "上游每次完成后"),
            ];
            let cur_when = whens.iter().find(|(k, _)| *k == ct.when).map(|(_, l)| *l).unwrap_or(whens[0].1);
            let bid_w = bid.clone();
            let when_sel = self.select_control("edit-chain-when", t(lang, cur_when), move || {
                whens.into_iter().map(|(v, l)| {
                    let bid = bid_w.clone();
                    dd_opt(v, t(lang, l), move |this, cx| {
                        if let Some(t) = edit_draft_mut(this, &bid).and_then(|d| d.config.as_mut()).and_then(|c| c.chain_trigger.as_mut()) { t.when = v.into(); }
                        cx.notify();
                    })
                }).collect()
            }, cx);
            let bid_app = bid.clone();
            let expr_key = format!("insp:{}:chain:metric_expr", bot.id);
            let expr_in = self.input_widget(&expr_key, &ct.metric_expr, "disk_pct > 85 and exit_code == 0", false, 34., window, cx);
            sec = sec.child(ui::field_wrap(t(lang, "上游 Bot"), pal, up_sel))
                .child(ui::field_wrap(t(lang, "触发条件"), pal, when_sel))
                .child(ui::field_wrap(t_en(lang, "指标条件表达式（可选）", "Metric condition (optional)"), pal, expr_in))
                .child(ui::switch_row(
                    "edit-chain-approval",
                    t_en(lang, "交棒前需人工审批", "Require approval before handoff"),
                    Some(t_en(lang, "开启后上游触发时暂停等待你在收件箱或详情页批准再执行本 Bot。", "Pauses handoff until you approve or reject it in Inbox or Bot detail.").into()),
                    ct.require_approval, pal,
                ).on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(t) = edit_draft_mut(this, &bid_app).and_then(|d| d.config.as_mut()).and_then(|c| c.chain_trigger.as_mut()) {
                        t.require_approval = !ct.require_approval;
                    }
                    cx.notify();
                })));
        }
        sec.into_any_element()
    }

    fn render_memory_section(&mut self, bot_id: &str, cfg: &BotConfig, pal: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.language;
        let (b1, b2, b3, bc) = (bot_id.to_string(), bot_id.to_string(), bot_id.to_string(), bot_id.to_string());
        let (alert_on, mem_on, quiet) = (cfg.alert_enabled, cfg.memory_enabled, cfg.quiet_when_unchanged);
        let mut sec = section_wrap(pal).child(section_title(t_en(lang, "AI 告警判定与跨次记忆", "AI alerts & cross-run memory"), pal))
            .child(ui::switch_row("edit-agent-alert-enabled", t_en(lang, "允许 AI 自主判定告警级别", "Allow AI to emit alert severity"),
                Some(t_en(lang, "开启后 AI 可按严重度输出告警，直接配合「仅异常告警」模式与冷却去重。", "Lets AI emit structured alert severity for only-alerts delivery and cooldowns.").into()), alert_on, pal)
                .on_click(cx.listener(move |this, _, _, cx| { if let Some(c) = edit_draft_mut(this, &b1).and_then(|d| d.config.as_mut()) { c.alert_enabled = !alert_on; } cx.notify(); })))
            .child(ui::switch_row("edit-memory-enabled", t(lang, "启用跨次记忆与增量对比"), None, mem_on, pal)
                .on_click(cx.listener(move |this, _, _, cx| { if let Some(c) = edit_draft_mut(this, &b2).and_then(|d| d.config.as_mut()) { c.memory_enabled = !mem_on; } cx.notify(); })))
            .child(ui::switch_row("edit-quiet-unchanged", t(lang, "无新增变化时静默通知"), None, quiet, pal)
                .on_click(cx.listener(move |this, _, _, cx| { if let Some(c) = edit_draft_mut(this, &b3).and_then(|d| d.config.as_mut()) { c.quiet_when_unchanged = !quiet; } cx.notify(); })));
        if let Some(mem) = self.bot_memory_cache.get(bot_id).cloned().flatten().filter(|m| !m.summary_md.trim().is_empty()) {
            sec = sec.child(ui::vstack(6.).p(px(8.)).rounded(px(8.)).border_1().border_color(pal.hairline).bg(pal.well_bg)
                .child(div().text_size(px(12.)).text_color(pal.ink_secondary).child(format!("当前记忆摘要 ({})", mem.updated_at.get(5..16).unwrap_or("").replace('T', " "))))
                .child(div().font_family(theme::mono_font()).text_size(px(12.)).text_color(pal.ink).child(mem.summary_md))
                .child(ui::button("btn-clear-bot-memory", t(lang, "清空记忆"), pal, ui::BtnKind::Ghost, false).h(px(26.))
                    .on_click(cx.listener(move |this, _, _, cx| { this.bridge.clear_bot_memory(bc.clone()); cx.notify(); }))));
        }
        sec.child(ui::hint_text(t_en(lang, "暂无历史记忆基线，下次运行成功后自动生成。", "No baseline memory yet; saved automatically after the next Agent run."), pal)).into_any_element()
    }

    fn render_predicates_section(&mut self, bot_id: &str, spec: &BotSpec, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.language;
        let latest_obs = self.latest_runs.get(bot_id).and_then(|r| r.output.payload.get("observations")).and_then(Value::as_array).cloned().unwrap_or_default();
        let metric_map = collect_predicate_metrics(spec, &latest_obs, lang);
        let allow_custom = supports_custom_metrics(&spec.sources);
        const OPS: [(&str, &str, &str); 8] = [("gt", ">", ">"), ("gte", "≥", "≥"), ("lt", "<", "<"), ("lte", "≤", "≤"), ("eq", "=", "="), ("ne", "≠", "≠"), ("is_new", "新出现", "New"), ("changed", "有变化", "Changed")];
        const SEVS: [(&str, &str, &str); 5] = [("info", "提示", "Info"), ("low", "低", "Low"), ("medium", "中", "Med"), ("high", "高", "High"), ("critical", "严重", "Crit")];

        let (bid_add, spec_cb) = (bot_id.to_string(), spec.clone());
        let mut sec = section_wrap(pal).gap(px(0.)).child(ui::row_between(8.).mb(px(8.))
            .child(section_title(t_en(lang, "告警条件", "Alert rules"), pal))
            .child(ui::button("btn-add-pred", t_en(lang, "规则", "Rule"), pal, ui::BtnKind::Ghost, false).h(px(24.)).px(px(8.))
                .child(icons::icon("plus", 12., pal.ink_secondary))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.sync_edit_draft_from_inputs(&bid_add, cx);
                    let first = spec_cb.sources.iter().flat_map(|s| adapter_metrics(&s.adapter).iter().map(|(k, _)| *k)).next().unwrap_or("failed").into();
                    if let Some(s) = edit_draft_mut(this, &bid_add).and_then(|d| d.spec.as_mut()) {
                        s.judge.predicates.push(Predicate { metric: first, op: CompareOp::Gt, value: 0.0, severity: Severity::High, require_windows: 1, title_template: String::new() });
                    }
                    cx.notify();
                }))));
        if spec.judge.predicates.is_empty() {
            sec = sec.child(ui::hint_text(t_en(lang, "未配置自定义规则，默认规则：失败即判为「高」。", "No custom rules. Default: failures alert as High."), pal));
        }
        for (i, p) in spec.judge.predicates.iter().enumerate() {
            let pp = format!("insp:{bot_id}:pred:{i}:");
            let ck = format!("{pp}metric_custom");
            let use_custom = p.metric == CUSTOM_METRIC_SENTINEL || p.metric.trim().is_empty();
            let metric_ctrl: AnyElement = if !use_custom {
                let lbl = metric_map.iter().find(|(k, _)| k == &p.metric).map(|(_, l)| l.clone()).unwrap_or_else(|| p.metric.clone());
                let (bid, mm, ck2) = (bot_id.to_string(), metric_map.clone(), ck.clone());
                self.select_control(SharedString::from(format!("{pp}metric")), lbl, move || build_metric_dropdown_options(&mm, &bid, i, &ck2, allow_custom, lang), cx).h(px(30.)).py(px(0.)).into_any_element()
            } else {
                let (bid, mm, ck2) = (bot_id.to_string(), metric_map.clone(), ck.clone());
                ui::hstack(4.).w_full()
                    .child(div().flex_1().min_w(px(0.)).child(self.input_widget(&ck, "", &t_en(lang, "如 disk_pct", "e.g. disk_pct"), false, 28., window, cx)))
                    .child(ui::with_tooltip(
                        div().id(SharedString::from(format!("{pp}metric_list"))).w(px(28.)).h(px(30.)).flex_shrink_0().rounded(px(7.))
                            .border_1().border_color(pal.hairline_strong).bg(pal.canvas_bg).flex().items_center().justify_center().cursor_pointer()
                            .hover(move |s| s.border_color(pal.ink_muted)).child(icons::icon("chevronDown", 14., pal.ink_muted))
                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                this.open_dropdown(ev.position.x.into(), ev.position.y.into(), build_metric_dropdown_options(&mm, &bid, i, &ck2, allow_custom, lang));
                                cx.stop_propagation(); cx.notify();
                            })),
                        t_en(lang, "从列表选择指标", "Choose from metric list"),
                    )).into_any_element()
            };
            let op_lbl = OPS.iter().find(|(k, _, _)| p.op.op_matches(k)).map(|(_, z, e)| if lang == UiLanguage::En { *e } else { *z }).unwrap_or(">");
            let bid_op = bot_id.to_string();
            let op_sel = self.select_control(SharedString::from(format!("{pp}op")), op_lbl, move || OPS.iter().map(|&(v, z, e)| {
                let op = match v { "gte" => CompareOp::Gte, "lt" => CompareOp::Lt, "lte" => CompareOp::Lte, "eq" => CompareOp::Eq, "ne" => CompareOp::Ne, "is_new" => CompareOp::IsNew, "changed" => CompareOp::Changed, _ => CompareOp::Gt };
                let bid = bid_op.clone();
                dd_opt(v, if lang == UiLanguage::En { e } else { z }, move |this, cx| { if let Some(p) = edit_pred_mut(this, &bid, i) { p.op = op; } cx.notify(); })
            }).collect(), cx).h(px(30.)).py(px(0.));
            let sev_lbl = SEVS.iter().find(|(k, _, _)| *k == p.severity.as_str()).map(|(_, z, e)| if lang == UiLanguage::En { *e } else { *z }).unwrap_or("Medium");
            let bid_sv = bot_id.to_string();
            let sev_sel = self.select_control(SharedString::from(format!("{pp}sev")), sev_lbl, move || SEVS.iter().map(|&(v, z, e)| {
                let (sev, bid) = (Severity::parse(v), bid_sv.clone());
                dd_opt(v, if lang == UiLanguage::En { e } else { z }, move |this, cx| { if let Some(p) = edit_pred_mut(this, &bid, i) { p.severity = sev; } cx.notify(); })
            }).collect(), cx).h(px(30.)).py(px(0.));
            let no_th = matches!(p.op, CompareOp::IsNew | CompareOp::Changed);
            let val_in = self.input_widget(&format!("{pp}value"), &p.value.to_string(), "0", false, 28., window, cx);
            let win_in = self.input_widget(&format!("{pp}windows"), &p.require_windows.to_string(), "1", false, 28., window, cx);
            let bid_del = bot_id.to_string();
            sec = sec.child(ui::vstack(6.).p(px(8.)).mb(px(8.)).rounded(px(8.)).border_1().border_color(pal.hairline).bg(pal.well_bg)
                .child(div().flex().items_end().gap(px(6.))
                    .child(mini_field(t(lang, "指标"), pal, metric_ctrl))
                    .child(mini_field(t_en(lang, "条件", "Condition"), pal, op_sel).flex_none().w(px(76.)))
                    .child(ui::icon_button(SharedString::from(format!("{pp}del")), "trash", 13., pal, Some(pal.ink_muted)).h(px(30.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.sync_edit_draft_from_inputs(&bid_del, cx);
                            if let Some(s) = edit_draft_mut(this, &bid_del).and_then(|d| d.spec.as_mut()) { if i < s.judge.predicates.len() { s.judge.predicates.remove(i); } }
                            this.remove_inputs_with_prefix(&format!("insp:{bid_del}:pred:")); cx.notify();
                        }))))
                .child(ui::hstack(6.)
                    .child(mini_field(t(lang, "阈值"), pal, div().when(no_th, |d| d.opacity(0.45)).child(val_in)))
                    .child(mini_field(t(lang, "级别"), pal, sev_sel))
                    .child(mini_field(t_en(lang, "连续次数", "Consecutive"), pal, win_in))));
        }
        sec.into_any_element()
    }
}

trait CompareOpExt { fn op_matches(&self, raw: &str) -> bool; }
impl CompareOpExt for CompareOp {
    fn op_matches(&self, raw: &str) -> bool {
        matches!((self, raw), (CompareOp::Gt, "gt") | (CompareOp::Gte, "gte") | (CompareOp::Lt, "lt") | (CompareOp::Lte, "lte") | (CompareOp::Eq, "eq") | (CompareOp::Ne, "ne") | (CompareOp::IsNew, "is_new") | (CompareOp::Changed, "changed"))
    }
}

fn set_source_params_from_inputs(app: &AppState, cx: &gpui::App, sp: &str, kind: &str, params: &mut Value) {
    if let Some(fields) = fields_by_source(kind) {
        for f in fields {
            let key = format!("{sp}param:{}", f.key);
            if !app.inputs.contains_key(&key) { continue; }
            let raw = app.input_value(&key, cx);
            let Some(obj) = params.as_object_mut() else { continue };
            match f.kind {
                FieldKind::Checkbox => {}
                FieldKind::Number => match raw.trim().parse::<f64>().ok() {
                    Some(n) if !raw.trim().is_empty() => { obj.insert(f.key.into(), json!(crate::bot_fields::clamp_number(f, n))); }
                    _ => { obj.remove(f.key); }
                },
                FieldKind::Lines => { obj.insert(f.key.into(), json!(raw.split('\n').map(str::trim).filter(|v| !v.is_empty()).collect::<Vec<_>>())); }
                FieldKind::Arguments => {
                    let prev = json_str_arr(obj.get(f.key));
                    let cmd = (f.key == "script_args").then(|| obj.get("script_command").and_then(Value::as_str)).flatten();
                    obj.insert(f.key.into(), json!(parse_arguments_text(&raw, Some(&prev), Some(&prev.join("\n")), cmd)));
                }
                FieldKind::Text | FieldKind::Textarea | FieldKind::Password => { obj.insert(f.key.into(), Value::String(raw.trim().into())); }
            }
        }
    }
    let step_re = format!("{sp}step:");
    let max_idx = app.inputs.keys().filter_map(|k| k.strip_prefix(&step_re)?.split(':').next()?.parse::<usize>().ok()).map(|n| n + 1).max().unwrap_or(0);
    if max_idx == 0 { return; }
    let prev_steps = params.get("steps").and_then(Value::as_array).cloned().unwrap_or_default();
    let steps: Vec<Value> = (0..max_idx).filter_map(|n| {
        let (ak, tk) = (format!("{step_re}{n}:args"), format!("{step_re}{n}:timeout"));
        let prev = prev_steps.get(n).cloned().unwrap_or_else(|| json!({}));
        if !app.inputs.contains_key(&ak) && !app.inputs.contains_key(&tk) { return prev_steps.get(n).cloned(); }
        let pa = json_str_arr(prev.get("args"));
        let args = if app.inputs.contains_key(&ak) { parse_arguments_text(&app.input_value(&ak, cx), Some(&pa), Some(&pa.join("\n")), None) } else { pa };
        let timeout = if app.inputs.contains_key(&tk) { app.input_value(&tk, cx).trim().parse::<i64>().ok().map(|v| v.clamp(1, 86_400)) } else { prev.get("timeout_seconds").and_then(Value::as_i64) };
        Some(json!({ "tool_id": prev.get("tool_id").and_then(Value::as_str).unwrap_or(""), "args": args, "timeout_seconds": timeout, "accept_nonzero": prev.get("accept_nonzero").and_then(Value::as_bool).unwrap_or(false) }))
    }).collect();
    if let Some(obj) = params.as_object_mut() { obj.insert("steps".into(), Value::Array(steps)); }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source_with_adapter(adapter: &str) -> SourceSpec { SourceSpec { adapter: adapter.into(), ..Default::default() } }
    fn predicate_with_metric(metric: &str) -> Predicate {
        Predicate { metric: metric.into(), op: CompareOp::Gt, value: 0.0, severity: Severity::High, require_windows: 1, title_template: String::new() }
    }

    #[test]
    fn supports_custom_metrics_only_for_non_http_probe_sources() {
        assert!(!supports_custom_metrics(&[]));
        assert!(!supports_custom_metrics(&[source_with_adapter("http-probe")]));
        assert!(supports_custom_metrics(&[source_with_adapter("cli")]));
        assert!(supports_custom_metrics(&[source_with_adapter("http-probe"), source_with_adapter("cli")]));
    }

    #[test]
    fn collect_predicate_metrics_merges_builtin_observed_and_saved_without_duplicates() {
        let mut spec = BotSpec { sources: vec![source_with_adapter("cli")], ..Default::default() };
        spec.judge.predicates = vec![
            predicate_with_metric("disk_pct"), predicate_with_metric("queue_len"),
            predicate_with_metric(CUSTOM_METRIC_SENTINEL), predicate_with_metric("  "),
            predicate_with_metric("failed"),
        ];
        let latest_obs = vec![json!({ "payload": { "custom_metrics": ["disk_pct", "api.p99", "", "exit_code"] } })];
        let metrics = collect_predicate_metrics(&spec, &latest_obs, UiLanguage::Zh);
        let keys: Vec<&str> = metrics.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, vec!["failed", "exit_code", "duration_ms", "disk_pct", "api.p99", "queue_len"]);
        assert_eq!(metrics[3].1, "自定义 · disk_pct");
        assert_eq!(metrics[4].1, "自定义 · api.p99");
        assert_eq!(metrics[5].1, "自定义 · queue_len");
        assert_eq!(collect_predicate_metrics(&spec, &latest_obs, UiLanguage::En)[3].1, "Custom · disk_pct");
    }

    #[test]
    fn resolve_predicate_metric_ignores_stale_custom_input_and_tracks_incomplete() {
        assert_eq!(resolve_predicate_metric("failed", Some("old_custom")), ("failed".into(), false));
        assert_eq!(resolve_predicate_metric(CUSTOM_METRIC_SENTINEL, Some(" disk_pct ")), ("disk_pct".into(), true));
        assert_eq!(resolve_predicate_metric(CUSTOM_METRIC_SENTINEL, Some("   ")), (CUSTOM_METRIC_SENTINEL.into(), false));
        assert_eq!(resolve_predicate_metric(CUSTOM_METRIC_SENTINEL, None), (CUSTOM_METRIC_SENTINEL.into(), false));
        assert_eq!(resolve_predicate_metric("", Some("latency_p95")), ("latency_p95".into(), true));
        assert!(!has_incomplete_predicate_metric(&[predicate_with_metric("failed")]));
        assert!(has_incomplete_predicate_metric(&[predicate_with_metric(CUSTOM_METRIC_SENTINEL)]));
        assert!(has_incomplete_predicate_metric(&[predicate_with_metric("  ")]));
    }
}
