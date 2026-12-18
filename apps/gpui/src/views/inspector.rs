
use gpui::prelude::*;
use gpui::{
    div, px, AnyElement, Context, CursorStyle, FontWeight, InteractiveElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::ScrollableElement;

use crate::bot_fields::{coerce_params, fields_by_source, parse_arguments_text, FieldKind, FieldValue};
use crate::bridge::CreateBotRequest;
use crate::i18n::{t, t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::state::{ActiveDrag, AppState, BotUpdateContext};
use crate::theme::{self, Palette};
use crate::ui;
use crate::views::chain_stage::would_form_chain_cycle;
use crate::views::modals::execution_fields_ui;
use crate::views::model_picker::model_selector_field;

pub const ADAPTER_CATALOG: &[(&str, &str)] = &[
    ("http-probe", "HTTP 探测"),
    ("cli", "CLI 脚本 / 工具"),
    ("agent", "Agent"),
    ("bot-findings", "上游 Bot"),
    ("test", "自检源"),
];

fn adapter_label(id: &str) -> &str {
    ADAPTER_CATALOG
        .iter()
        .find(|(k, _)| *k == id)
        .map(|(_, l)| *l)
        .unwrap_or(id)
}

fn adapter_metrics(adapter: &str) -> &'static [(&'static str, &'static str)] {
    match adapter {
        "http-probe" => &[
            ("failed", "请求失败 (0/1)"),
            ("status_code", "HTTP 状态码"),
            ("latency_ms", "响应耗时 (ms)"),
        ],
        "cli" => &[
            ("failed", "命令失败 (0/1)"),
            ("exit_code", "退出码"),
            ("duration_ms", "执行耗时 (ms)"),
        ],
        "bot-findings" => &[
            ("severity_rank", "上游严重级别 (0~4)"),
            ("confidence", "置信度 (0~1)"),
        ],
        _ => &[],
    }
}

pub fn resolve_avatar_id(avatar: &str) -> String {
    let species = crate::animal_sprites::resolve_animal_species(if avatar.trim().is_empty() {
        None
    } else {
        Some(avatar)
    });
    species.id.to_string()
}

impl AppState {
    pub fn init_edit_draft(&self, bot: &BotRecord) -> EditBotDraft {
        EditBotDraft {
            bot_id: bot.id.clone(),
            avatar: resolve_avatar_id(&bot.config.avatar),
            name: bot.name.clone(),
            description: bot.description.clone(),
            spec: Some(spec_of(bot)),
            config: Some(bot.config.clone()),
        }
    }

    pub fn open_bot_inspector(&mut self, bot_id: &str, cx: &mut Context<Self>) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id).cloned() else {
            return;
        };
        if self.active_bot().map(|b| b.id) != Some(bot_id.to_string()) {
            self.selected_snapshot = None;
            self.expanded_finding_id = None;
        }
        self.ensure_agent_clis_loaded();
        self.remember_non_settings_center();
        self.center = CenterMode::Bot {
            bot_id: bot_id.to_string(),
        };
        self.edit_draft = Some(self.init_edit_draft(&bot));
        self.inspector_error.clear();
        self.inspector_collapsed = false;
        self.remove_inputs_with_prefix(&format!("insp:{bot_id}:"));
        self.bridge.load_bot_memory(bot_id.to_string());
        cx.notify();
    }

    pub fn close_inspector(&mut self, cx: &mut Context<Self>) {
        self.inspector_collapsed = true;
        self.edit_draft = None;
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
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id).cloned() else {
            return;
        };
        let Some(mut draft) = self.edit_draft.clone().filter(|d| d.bot_id == bot_id) else {
            return;
        };
        let prefix = format!("insp:{bot_id}:");
        if self.inputs.contains_key(&format!("{prefix}name")) {
            draft.name = self.input_value(&format!("{prefix}name"), cx);
        }
        if self.inputs.contains_key(&format!("{prefix}desc")) {
            draft.description = self.input_value(&format!("{prefix}desc"), cx);
        }
        let mut config = draft
            .config
            .clone()
            .unwrap_or_else(|| bot.config.clone());
        let exec_prefix = format!("{prefix}exec");
        if let Ok(exec) = self.collect_execution(&exec_prefix, &config.execution, false, cx) {
            config.execution = exec;
        }
        let mut spec = draft.spec.clone().unwrap_or_else(|| spec_of(&bot));
        let legacy = spec.sources.iter().any(|s| s.adapter == "legacy");
        for (i, source) in spec.sources.iter_mut().enumerate() {
            let kind = if source.adapter == "legacy" {
                normalize_bot_type(&bot.bot_type).to_string()
            } else {
                source.adapter.clone()
            };
            let src_prefix = format!("{prefix}src:{i}:");
            if self.inputs.contains_key(&format!("{src_prefix}target")) {
                source.target = self.input_value(&format!("{src_prefix}target"), cx).trim().to_string();
            }
            if self.inputs.contains_key(&format!("{src_prefix}every")) {
                if let Ok(v) = self.input_value(&format!("{src_prefix}every"), cx).trim().parse::<u64>() {
                    source.every_seconds = v.max(60);
                }
            }
            if self.inputs.contains_key(&format!("{src_prefix}window")) {
                if let Ok(v) = self.input_value(&format!("{src_prefix}window"), cx).trim().parse::<u64>() {
                    source.window_seconds = v.max(60);
                }
            }
            if self.inputs.contains_key(&format!("{src_prefix}params")) {
                let raw = self.input_value(&format!("{src_prefix}params"), cx);
                match serde_json::from_str::<serde_json::Value>(if raw.trim().is_empty() { "{}" } else { &raw }) {
                    Ok(serde_json::Value::Object(map)) => {
                        source.params = serde_json::Value::Object(map);
                    }
                    Ok(_) => {
                        self.inspector_error = "参数需要是 JSON 对象".to_string();
                    }
                    Err(err) => {
                        self.inspector_error = format!("参数 JSON 解析失败：{err}");
                    }
                }
                continue;
            }
            let is_script = kind == "cli"
                && (source
                    .params
                    .get("script_command")
                    .and_then(|v| v.as_str())
                    .is_some()
                    || source
                        .params
                        .get("steps")
                        .and_then(|v| v.as_array())
                        .map(|a| a.is_empty())
                        .unwrap_or(true));
            if is_script {
                if self.inputs.contains_key(&format!("{src_prefix}param:script_command")) {
                    let cmd = self
                        .input_value(&format!("{src_prefix}param:script_command"), cx)
                        .trim()
                        .to_string();
                    let prev = source
                        .params
                        .get("script_args")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_str().map(str::to_string))
                                .collect::<Vec<_>>()
                        });
                    let prev_text = prev.as_ref().map(|a| a.join("\n"));
                    let args_raw = if self.inputs.contains_key(&format!("{src_prefix}param:script_args")) {
                        Some(self.input_value(&format!("{src_prefix}param:script_args"), cx))
                    } else {
                        None
                    };
                    if let Some(obj) = source.params.as_object_mut() {
                        obj.insert("script_command".into(), serde_json::Value::String(cmd.clone()));
                        if let Some(raw) = args_raw {
                            let parsed = parse_arguments_text(
                                &raw,
                                prev.as_deref(),
                                prev_text.as_deref(),
                                Some(&cmd),
                            );
                            obj.insert(
                                "script_args".into(),
                                serde_json::to_value(parsed).unwrap_or(serde_json::Value::Null),
                            );
                        }
                    }
                }
                continue;
            }
            set_source_params_from_inputs(
                self,
                cx,
                &src_prefix,
                kind.as_str(),
                &mut source.params,
                None,
                &spec.judge,
            );
        }
        // predicates
        let is_agent = bot_uses_agent(&bot, &spec);
        if !is_agent && !legacy {
            let mut new_preds = Vec::new();
            for (i, p) in spec.judge.predicates.iter().cloned().enumerate() {
                let pred_prefix = format!("{prefix}pred:{i}:");
                let mut metric = p.metric.clone();
                let custom_key = format!("{pred_prefix}metric_custom");
                if self.inputs.contains_key(&custom_key) {
                    let custom = self.input_value(&custom_key, cx).trim().to_string();
                    if !custom.is_empty() {
                        metric = custom;
                    }
                }
                let value = self
                    .input_value(&format!("{pred_prefix}value"), cx)
                    .trim()
                    .parse::<f64>()
                    .unwrap_or(p.value);
                let windows = self
                    .input_value(&format!("{pred_prefix}windows"), cx)
                    .trim()
                    .parse::<u32>()
                    .unwrap_or(p.require_windows)
                    .max(1);
                if metric.trim().is_empty() {
                    continue;
                }
                new_preds.push(Predicate {
                    metric,
                    op: p.op,
                    value,
                    severity: p.severity,
                    require_windows: windows,
                    title_template: p.title_template.clone(),
                });
            }
            spec.judge.predicates = new_preds;
        }
        draft.name = draft.name.trim().to_string();
        draft.description = draft.description.trim().to_string();
        draft.config = Some(config);
        draft.spec = Some(spec);
        self.edit_draft = Some(draft);
    }

    pub fn save_inspector(&mut self, bot_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id).cloned() else {
            return;
        };
        self.inspector_error.clear();
        self.sync_edit_draft_from_inputs(bot_id, cx);
        let Some(draft) = self.edit_draft.clone().filter(|d| d.bot_id == bot_id) else {
            return;
        };
        let name = draft.name.trim().to_string();
        if name.is_empty() {
            self.inspector_error = "Bot 名称不能为空".to_string();
            cx.notify();
            return;
        }
        if !self.inspector_error.is_empty() {
            cx.notify();
            return;
        }
        let mut config = draft.config.unwrap_or_else(|| bot.config.clone());
        let spec = draft.spec.unwrap_or_else(|| spec_of(&bot));
        let exec_prefix = format!("insp:{bot_id}:exec");
        if let Ok(exec) = self.collect_execution(&exec_prefix, &config.execution, true, cx) {
            config.execution = exec;
        } else {
            self.inspector_error = format!(
                "{}：{}",
                t_en(self.language, "保存失败", "Save failed"),
                self.exec_edits_error(&exec_prefix, &config.execution, cx)
            );
            cx.notify();
            return;
        }
        if let Some(legacy_source) = spec.sources.iter().find(|s| s.adapter == "legacy").cloned() {
            config.params = legacy_source.params;
        }
        config.avatar = draft.avatar.clone();
        self.pending_bot_update = Some(BotUpdateContext::InspectorSave);
        self.bridge.update_bot(CreateBotRequest {
            id: bot.id.clone(),
            name,
            description: draft.description.trim().to_string(),
            bot_type: normalize_bot_type(&bot.bot_type).to_string(),
            enabled: bot.enabled,
            config,
            spec: Some(spec),
        });
        let _ = window;
        cx.notify();
    }

    fn exec_edits_error(&self, prefix: &str, base: &Execution, cx: &gpui::App) -> String {
        self.collect_execution(prefix, base, true, cx)
            .err()
            .unwrap_or_default()
    }

    pub fn render_inspector(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.inspector_collapsed || !matches!(self.center, CenterMode::Bot { .. }) {
            return None;
        }
        let bot = self.active_bot()?;
        let bot_id = bot.id.clone();
        let pal = *theme::palette(self.theme);
        let lang = self.language;
        if self.edit_draft.as_ref().map(|d| d.bot_id != bot_id).unwrap_or(true) {
            self.edit_draft = Some(self.init_edit_draft(&bot));
        }
        let draft = self.edit_draft.clone().unwrap();
        let bot_cfg = draft.config.clone().unwrap_or_else(|| bot.config.clone());
        let spec = draft.spec.clone().unwrap_or_else(|| spec_of(&bot));
        let legacy = spec.sources.iter().any(|s| s.adapter == "legacy");
        let selected_avatar = if draft.avatar.is_empty() {
            resolve_avatar_id(&bot_cfg.avatar)
        } else {
            draft.avatar.clone()
        };
        let has_agent_source = bot_uses_agent(&bot, &spec);
        let width = self.inspector_width.clamp(280., 640.);

        let prefix = format!("insp:{bot_id}:");

        // header
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .px(px(14.))
            .py(px(10.))
            .border_b_1()
            .border_color(pal.hairline)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.ink)
                    .child(format!("{} · {}", t(lang, "编辑"), bot.name)),
            )
            .child(
                ui::with_tooltip(
                    ui::icon_button("close-inspector", "x", 15., &pal, Some(pal.ink_muted))
                        .on_click(cx.listener(|this, _ev, _window, cx| {
                            this.close_inspector(cx);
                        })),
                    t_en(lang, "关闭检查器 (Esc)", "Close inspector (Esc)"),
                ),
            );

        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .p(px(16.));

        // name/description
        body = body.child(
            div()
                .flex()
                .flex_col()
                .pb(px(14.))
                .mb(px(14.))
                .border_b_1()
                .border_color(pal.hairline)
                .child(ui::field_wrap(
                    t(lang, "名称"),
                    &pal,
                    self.input_widget(
                        &format!("{prefix}name"),
                        &draft.name,
                        "",
                        false,
                        34.,
                        window,
                        cx,
                    ),
                ))
                .child(ui::field_wrap(
                    t(lang, "职责说明"),
                    &pal,
                    self.input_widget(
                        &format!("{prefix}desc"),
                        &draft.description,
                        "",
                        false,
                        34.,
                        window,
                        cx,
                    ),
                )),
        );

        // sources section
        let single_simple = spec.sources.len() == 1
            && (has_agent_source
                || spec.sources[0]
                    .params
                    .get("script_command")
                    .and_then(|v| v.as_str())
                    .is_some());
        let mut sources_section = div()
            .flex()
            .flex_col()
            .pb(px(14.))
            .mb(px(14.))
            .border_b_1()
            .border_color(pal.hairline)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .mb(px(8.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.ink_muted)
                            .child(if single_simple {
                                t_en(lang, "任务", "Task").to_string()
                            } else {
                                format!("{} ({})", t(lang, "数据源"), spec.sources.len())
                            }),
                    )
                    .when(!legacy, |this| {
                        let bot_id_add = bot_id.clone();
                        this.child(
                            ui::button(
                                "btn-add-source",
                                t_en(lang, "添加数据源", "Add source"),
                                &pal,
                                ui::BtnKind::Ghost,
                                false,
                            )
                            .h(px(26.))
                            .px(px(8.))
                            .child(icons::icon("plus", 12., pal.ink_secondary))
                            .on_click(cx.listener(move |this, _ev, _window, cx| {
                                this.sync_edit_draft_from_inputs(&bot_id_add, cx);
                                let suffix = crate::models::now_ms();
                                if let Some(d) = this.edit_draft.as_mut() {
                                    if let Some(s) = d.spec.as_mut() {
                                        s.sources.push(SourceSpec {
                                            id: format!("src_{suffix}"),
                                            adapter: "http-probe".to_string(),
                                            target: String::new(),
                                            enabled: true,
                                            every_seconds: 300,
                                            window_seconds: 3600,
                                            auth_ref: String::new(),
                                            params: serde_json::json!({}),
                                        });
                                    }
                                }
                                cx.notify();
                            })),
                        )
                    }),
            );
        if spec.sources.is_empty() {
            sources_section = sources_section.child(ui::hint_text(
                t_en(
                    lang,
                    "添加数据源后可配置并执行 Bot。",
                    "Add a source to configure and run this Bot.",
                ),
                &pal,
            ));
        }
        let sources_snapshot = spec.sources.clone();
        for (i, source) in sources_snapshot.iter().enumerate() {
            let builtin = source.adapter == "legacy";
            let kind = if builtin {
                normalize_bot_type(&bot.bot_type).to_string()
            } else {
                source.adapter.clone()
            };
            let params = source.params.clone();
            let src_prefix = format!("{prefix}src:{i}:");
            let mut card = div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(10.))
                .px(px(10.))
                .mb(px(8.))
                .rounded(px(8.))
                .border_1()
                .border_color(pal.hairline)
                .bg(pal.well_bg);

            let mut head = div().flex().items_center().gap(px(6.));
            if builtin {
                head = head.child(
                    div()
                        .flex_1()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.ink)
                        .child(crate::icons::bot_type_label(lang, &bot.bot_type)),
                );
            } else {
                let adapter = source.adapter.clone();
                let bot_id_ad = bot_id.clone();
                let label = adapter_label(&source.adapter);
                let adapter_select = self.select_control(
                    SharedString::from(format!("{prefix}src:{i}:adapter-sel")),
                    label,
                    move || {
                        ADAPTER_CATALOG
                            .iter()
                            .filter(|(id, _)| *id != "test")
                            .map(|(id, label)| {
                                let id_s = id.to_string();
                                let bot_id = bot_id_ad.clone();
                                let adapter_now = adapter.clone();
                                crate::state::DropdownOption {
                                    value: id_s.clone(),
                                    label: label.to_string(),
                                    on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                        this.sync_edit_draft_from_inputs(&bot_id, cx);
                                        if let Some(d) = this.edit_draft.as_mut() {
                                            if let Some(s) = d.spec.as_mut() {
                                                if let Some(src) = s.sources.get_mut(i) {
                                                    src.adapter = id_s.clone();
                                                    let _ = adapter_now;
                                                }
                                            }
                                        }
                                        cx.notify();
                                    }),
                                }
                            })
                            .collect()
                    },
                    cx,
                );
                head = head.child(div().flex_1().child(adapter_select));
            }
            let enabled = source.enabled;
            let bot_id_en = bot_id.clone();
            head = head.child(
                ui::checkbox_control(
                    SharedString::from(format!("{prefix}src:{i}:enabled")),
                    enabled,
                    &pal,
                    t(lang, "启用"),
                )
                .on_click(cx.listener(move |this, _ev, _window, cx| {
                    this.sync_edit_draft_from_inputs(&bot_id_en, cx);
                    if let Some(d) = this.edit_draft.as_mut() {
                        if let Some(s) = d.spec.as_mut() {
                            if let Some(src) = s.sources.get_mut(i) {
                                src.enabled = !enabled;
                            }
                        }
                    }
                    cx.notify();
                })),
            );
            if !builtin {
                let bot_id_del = bot_id.clone();
                head = head.child(
                    ui::icon_button(
                        SharedString::from(format!("{prefix}src:{i}:del")),
                        "trash",
                        13.,
                        &pal,
                        Some(pal.ink_muted),
                    )
                    .on_click(cx.listener(move |this, _ev, _window, cx| {
                        this.sync_edit_draft_from_inputs(&bot_id_del, cx);
                        if let Some(d) = this.edit_draft.as_mut() {
                            if let Some(s) = d.spec.as_mut() {
                                if i < s.sources.len() {
                                    s.sources.remove(i);
                                }
                            }
                        }
                        this.remove_inputs_with_prefix(&format!("insp:{bot_id_del}:"));
                        cx.notify();
                    })),
                );
            }
            card = card.child(head);

            if source.adapter == "http-probe" {
                card = card.child(ui::field_wrap(
                    "目标 URL",
                    &pal,
                    self.input_widget(
                        &format!("{src_prefix}target"),
                        &source.target,
                        "https://example.com/health",
                        false,
                        32.,
                        window,
                        cx,
                    ),
                ));
            } else if source.adapter == "bot-findings" {
                let upstreams: Vec<BotRecord> = self
                    .bots
                    .iter()
                    .filter(|b| b.id != bot.id)
                    .cloned()
                    .collect();
                let label = if source.target.is_empty() {
                    t_en(lang, "选择要读取的 Bot", "Select a Bot").to_string()
                } else {
                    upstreams
                        .iter()
                        .find(|b| b.id == source.target)
                        .map(|b| b.name.clone())
                        .unwrap_or_else(|| format!("{}（已删除）", source.target))
                };
                let target_sel = self.select_control(
                    SharedString::from(format!("{src_prefix}target")),
                    label,
                    move || {
                        let mut opts: Vec<crate::state::DropdownOption> = vec![crate::state::DropdownOption {
                            value: String::new(),
                            label: t_en(lang, "选择要读取的 Bot", "Select a Bot").to_string(),
                            on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                if let Some(d) = this.edit_draft.as_mut() {
                                    if let Some(s) = d.spec.as_mut() {
                                        if let Some(src) = s.sources.get_mut(i) {
                                            src.target.clear();
                                        }
                                    }
                                }
                                cx.notify();
                            }),
                        }];
                        for b in &upstreams {
                            let bid = b.id.clone();
                            opts.push(crate::state::DropdownOption {
                                value: bid.clone(),
                                label: b.name.clone(),
                                on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                    if let Some(d) = this.edit_draft.as_mut() {
                                        if let Some(s) = d.spec.as_mut() {
                                            if let Some(src) = s.sources.get_mut(i) {
                                                src.target = bid.clone();
                                            }
                                        }
                                    }
                                    cx.notify();
                                }),
                            });
                        }
                        opts
                    },
                    cx,
                );
                card = card.child(ui::field_wrap(
                    t_en(lang, "上游 Bot", "Upstream Bot"),
                    &pal,
                    target_sel,
                ));
            }
            if !builtin {
                card = card.child(ui::field_wrap(
                    t_en(lang, "检查间隔（秒）", "Check interval (seconds)"),
                    &pal,
                    self.input_widget(
                        &format!("{src_prefix}every"),
                        &source.every_seconds.to_string(),
                        "300",
                        false,
                        32.,
                        window,
                        cx,
                    ),
                ));
                if source.adapter == "bot-findings" {
                    card = card.child(ui::field_wrap(
                        t_en(lang, "只读取最近多少秒内的结论", "Only read findings within seconds"),
                        &pal,
                        self.input_widget(
                            &format!("{src_prefix}window"),
                            &source.window_seconds.to_string(),
                            "3600",
                            false,
                            32.,
                            window,
                            cx,
                        ),
                    ));
                }
            }

            let fields = fields_by_source(&kind);
            let is_script = kind == "cli"
                && (params.get("script_command").and_then(|v| v.as_str()).is_some()
                    || params
                        .get("steps")
                        .and_then(|v| v.as_array())
                        .map(|a| a.is_empty())
                        .unwrap_or(true));
            if is_script {
                let cmd = params
                    .get("script_command")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let args = params
                    .get("script_args")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default();
                card = card.child(ui::field_wrap(
                    t_en(lang, "命令或可执行脚本", "Command or executable script"),
                    &pal,
                    self.input_widget(
                        &format!("{src_prefix}param:script_command"),
                        cmd,
                        "/path/to/check-backup.sh",
                        false,
                        32.,
                        window,
                        cx,
                    ),
                ));
                card = card.child(ui::field_wrap(
                    t_en(lang, "参数（可选，每行一个）", "Arguments (optional, one per line)"),
                    &pal,
                    self.textarea_widget(
                        &format!("{src_prefix}param:script_args"),
                        &args,
                        "",
                        3,
                        window,
                        cx,
                    ),
                ));
            } else if let Some(fields) = fields {
                if source.adapter == "http-probe"
                    && params.get("targets").and_then(|v| v.as_array()).is_some()
                {
                    let raw = serde_json::to_string_pretty(&params).unwrap_or_default();
                    card = card.child(ui::field_wrap(
                        t_en(lang, "参数 JSON", "Parameters JSON"),
                        &pal,
                        self.textarea_widget(
                            &format!("{src_prefix}params"),
                            &raw,
                            "{}",
                            4,
                            window,
                            cx,
                        ),
                    ));
                } else {
                    let coerced = coerce_params(&kind, &params);
                    for field in fields {
                        let key = format!("{src_prefix}param:{}", field.key);
                        let label = t(lang, field.label);
                        match field.kind {
                            FieldKind::Checkbox => {
                                let checked = coerced
                                    .get(field.key)
                                    .and_then(|v| v.as_bool())
                                    .unwrap_or(match field.fallback {
                                        Some(FieldValue::Bool(b)) => b,
                                        _ => false,
                                    });
                                let bot_id_cb = bot_id.clone();
                                let field_key = field.key.to_string();
                                card = card.child(
                                    ui::checkbox_control(
                                        SharedString::from(key.clone()),
                                        checked,
                                        &pal,
                                        label,
                                    )
                                    .on_click(cx.listener(move |this, _ev, _window, cx| {
                                        this.sync_edit_draft_from_inputs(&bot_id_cb, cx);
                                        if let Some(d) = this.edit_draft.as_mut() {
                                            if let Some(s) = d.spec.as_mut() {
                                                if let Some(src) = s.sources.get_mut(i) {
                                                    if let Some(obj) = src.params.as_object_mut() {
                                                        obj.insert(
                                                            field_key.clone(),
                                                            serde_json::Value::Bool(!checked),
                                                        );
                                                    }
                                                }
                                            }
                                        }
                                        cx.notify();
                                    })),
                                );
                            }
                            FieldKind::Number => {
                                let val = coerced
                                    .get(field.key)
                                    .map(|v| {
                                        v.as_i64()
                                            .map(|n| n.to_string())
                                            .or_else(|| v.as_f64().map(|n| n.to_string()))
                                            .unwrap_or_default()
                                    })
                                    .or_else(|| match field.fallback {
                                        Some(FieldValue::Num(n)) => Some(n.to_string()),
                                        _ => None,
                                    })
                                    .unwrap_or_default();
                                card = card.child(ui::field_wrap(
                                    label,
                                    &pal,
                                    self.input_widget(&key, &val, "", false, 32., window, cx),
                                ));
                            }
                            FieldKind::Lines | FieldKind::Arguments | FieldKind::Textarea => {
                                let val = coerced
                                    .get(field.key)
                                    .map(|v| {
                                        if let Some(arr) = v.as_array() {
                                            arr.iter()
                                                .filter_map(|x| x.as_str().map(str::to_string))
                                                .collect::<Vec<_>>()
                                                .join("\n")
                                        } else {
                                            v.as_str().unwrap_or("").to_string()
                                        }
                                    })
                                    .unwrap_or_default();
                                card = card.child(ui::field_wrap(
                                    label,
                                    &pal,
                                    self.textarea_widget(&key, &val, "", 3, window, cx),
                                ));
                            }
                            FieldKind::Text | FieldKind::Password => {
                                let val = coerced
                                    .get(field.key)
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                card = card.child(ui::field_wrap(
                                    label,
                                    &pal,
                                    self.input_widget(
                                        &key,
                                        &val,
                                        "",
                                        field.kind == FieldKind::Password,
                                        32.,
                                        window,
                                        cx,
                                    ),
                                ));
                            }
                        }
                    }
                }
                if kind == "cli" {
                    card = card.child(
                        div()
                            .p(px(5.))
                            .px(px(8.))
                            .rounded(px(6.))
                            .bg(pal.amber_tint)
                            .text_size(px(12.))
                            .text_color(pal.amber)
                            .child("没有已注册的 CLI 工具。请通过 CLI（faro tools）注册，或改用直接脚本命令。"),
                    );
                    let steps = params
                        .get("steps")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    for (n, step) in steps.iter().enumerate() {
                        let step_prefix = format!("{src_prefix}step:{n}:");
                        let tool_id = step
                            .get("tool_id")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let step_args = step
                            .get("args")
                            .and_then(|v| v.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|v| v.as_str().map(str::to_string))
                                    .collect::<Vec<_>>()
                                    .join("\n")
                            })
                            .unwrap_or_default();
                        let timeout = step
                            .get("timeout_seconds")
                            .and_then(|v| v.as_i64())
                            .map(|v| v.to_string())
                            .unwrap_or_default();
                        let accept_nonzero = step
                            .get("accept_nonzero")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        let bot_id_step = bot_id.clone();
                        card = card.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .p(px(8.))
                                .rounded(px(8.))
                                .border_1()
                                .border_color(pal.hairline)
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(pal.ink_secondary)
                                        .child(format!("第 {} 步：{}", n + 1, tool_id)),
                                )
                                .child(ui::field_wrap(
                                    t_en(lang, "追加参数（每行一个）", "Additional arguments (one per line)"),
                                    &pal,
                                    self.textarea_widget(
                                        &format!("{step_prefix}args"),
                                        &step_args,
                                        "",
                                        2,
                                        window,
                                        cx,
                                    ),
                                ))
                                .child(ui::field_wrap(
                                    t_en(lang, "超时秒数（留空用工具设置）", "Timeout (leave blank for tool setting)"),
                                    &pal,
                                    self.input_widget(
                                        &format!("{step_prefix}timeout"),
                                        &timeout,
                                        "",
                                        false,
                                        32.,
                                        window,
                                        cx,
                                    ),
                                ))
                                .child(
                                    ui::checkbox_control(
                                        SharedString::from(format!("{step_prefix}nonzero")),
                                        accept_nonzero,
                                        &pal,
                                        t_en(lang, "允许非零退出码", "Allow non-zero exit code"),
                                    )
                                    .on_click(cx.listener(move |this, _ev, _window, cx| {
                                        if let Some(d) = this.edit_draft.as_mut() {
                                            if let Some(s) = d.spec.as_mut() {
                                                if let Some(src) = s.sources.get_mut(i) {
                                                    if let Some(steps) = src
                                                        .params
                                                        .get_mut("steps")
                                                        .and_then(|v| v.as_array_mut())
                                                    {
                                                        if let Some(st) = steps.get_mut(n) {
                                                            if let Some(obj) = st.as_object_mut() {
                                                                obj.insert(
                                                                    "accept_nonzero".into(),
                                                                    serde_json::Value::Bool(!accept_nonzero),
                                                                );
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        let _ = &bot_id_step;
                                        cx.notify();
                                    })),
                                )
                                .child(
                                    ui::button(
                                        SharedString::from(format!("{step_prefix}del")),
                                        format!(
                                            "{} {}",
                                            t_en(lang, "删除第", "Delete step"),
                                            n + 1
                                        ),
                                        &pal,
                                        ui::BtnKind::Ghost,
                                        false,
                                    )
                                    .h(px(26.))
                                    .px(px(8.))
                                    .on_click(cx.listener(move |this, _ev, _window, cx| {
                                        if let Some(d) = this.edit_draft.as_mut() {
                                            if let Some(s) = d.spec.as_mut() {
                                                if let Some(src) = s.sources.get_mut(i) {
                                                    if let Some(steps) = src
                                                        .params
                                                        .get_mut("steps")
                                                        .and_then(|v| v.as_array_mut())
                                                    {
                                                        if n < steps.len() {
                                                            steps.remove(n);
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        cx.notify();
                                    })),
                                ),
                        );
                    }
                }
            } else {
                let raw = serde_json::to_string_pretty(&params).unwrap_or_default();
                card = card.child(ui::field_wrap(
                    t_en(lang, "参数 JSON", "Parameters JSON"),
                    &pal,
                    self.textarea_widget(
                        &format!("{src_prefix}params"),
                        &raw,
                        "{}",
                        4,
                        window,
                        cx,
                    ),
                ));
            }
            sources_section = sources_section.child(card);
        }
        body = body.child(sources_section);

        // Agent picker for agent sources
        let agent_runtime_for_picker = |app: &AppState| -> Option<LocalModel> {
            if has_agent_source {
                if let Some(rt) = bot_cfg.agent_runtime.clone() {
                    return Some(LocalModel::from_config(&rt));
                }
                if bot_cfg.inherit_agent_runtime {
                    let legacy_id = if !bot_cfg.agent_runtime_id.is_empty() {
                        bot_cfg.agent_runtime_id.clone()
                    } else {
                        app.settings
                            .as_ref()
                            .map(|s| s.default_agent_runtime_id.clone())
                            .unwrap_or_default()
                    };
                    let runtimes = app
                        .settings
                        .as_ref()
                        .map(|s| s.agent_runtimes.clone())
                        .unwrap_or_default();
                    let rt = runtimes
                        .iter()
                        .find(|r| r.id == legacy_id)
                        .or_else(|| runtimes.first());
                    if let Some(rt) = rt {
                        return Some(crate::models::LocalModel {
                            cli_id: rt.cli_id.clone(),
                            command: rt.command.clone(),
                            model: rt.model.clone(),
                        });
                    }
                }
            }
            None
        };
        let agent_picker_runtime = agent_runtime_for_picker(self);
        body = body.child(
            div()
                .flex()
                .flex_col()
                .pb(px(14.))
                .mb(px(14.))
                .border_b_1()
                .border_color(pal.hairline)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .mb(px(8.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(pal.ink_muted)
                                .child(t_en(lang, "本机模型", "Local model")),
                        )
                        .child(
                            ui::button(
                                "refresh-agent-clis",
                                t_en(lang, "重新探测", "Detect again"),
                                &pal,
                                ui::BtnKind::Ghost,
                                false,
                            )
                            .when(self.agent_clis.is_none(), |this| this.opacity(0.5))
                            .h(px(26.))
                            .px(px(8.))
                            .on_click(cx.listener(|this, _ev, _window, cx| {
                                if this.agent_clis.is_none() {
                                    return;
                                }
                                this.refresh_agent_clis();
                                cx.notify();
                            })),
                        ),
                )
                .child(model_selector_field(
                    self,
                    "bot-agent",
                    crate::state::ModelPickerTarget::BotAgent {
                        bot_id: bot_id.clone(),
                    },
                    agent_picker_runtime.as_ref(),
                    window,
                    cx,
                )),
        );

        // Advanced toggle
        let advanced_open = self.inspector_advanced_open;
        body = body.child(
            div()
                .id("insp-advanced-toggle")
                .flex()
                .items_center()
                .gap(px(6.))
                .py(px(6.))
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(pal.ink_muted)
                .child(icons::icon(
                    if advanced_open {
                        "chevronDown"
                    } else {
                        "chevronRight"
                    },
                    13.,
                    pal.ink_muted,
                ))
                .child(t(lang, "高级设置"))
                .on_click(cx.listener(|this, _ev, _window, cx| {
                    this.inspector_advanced_open = !this.inspector_advanced_open;
                    cx.notify();
                })),
        );

        if advanced_open {
            // chain trigger
            let ct = bot_cfg
                .chain_trigger
                .clone()
                .unwrap_or_default();
            let chain_enabled = ct.enabled;
            let bot_id_chain = bot_id.clone();
            let mut chain_section = div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .pb(px(14.))
                .mb(px(14.))
                .border_b_1()
                .border_color(pal.hairline)
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.ink_muted)
                        .child(t(lang, "协作联动（上游触发）")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(pal.ink)
                                .child(t(lang, "由上游 Bot 完成后自动触发")),
                        )
                        .child(
                            ui::switch_control("edit-chain-enabled", chain_enabled, &pal)
                                .on_click(cx.listener(move |this, _ev, _window, cx| {
                                    if let Some(d) = this.edit_draft.as_mut() {
                                        if d.bot_id == bot_id_chain {
                                            if let Some(c) = d.config.as_mut() {
                                                let trigger = c
                                                    .chain_trigger
                                                    .get_or_insert_with(ChainTrigger::default);
                                                trigger.enabled = !chain_enabled;
                                            }
                                        }
                                    }
                                    cx.notify();
                                })),
                        ),
                );
            if chain_enabled {
                let eligible: Vec<BotRecord> = self
                    .bots
                    .iter()
                    .filter(|candidate| {
                        !would_form_chain_cycle(&self.bots, &bot.id, &candidate.id)
                    })
                    .cloned()
                    .collect();
                let up_label = if ct.upstream_bot_id.is_empty() {
                    t_en(lang, "选择上游 Bot", "Select upstream Bot").to_string()
                } else {
                    eligible
                        .iter()
                        .find(|b| b.id == ct.upstream_bot_id)
                        .map(|b| b.name.clone())
                        .unwrap_or_else(|| ct.upstream_bot_id.clone())
                };
                let bot_id_up = bot_id.clone();
                let eligible_cb = eligible.clone();
                let up_select = self.select_control(
                    "edit-chain-upstream",
                    up_label,
                    move || {
                        let bot_id_first = bot_id_up.clone();
                        let mut opts: Vec<crate::state::DropdownOption> = vec![crate::state::DropdownOption {
                            value: String::new(),
                            label: t_en(lang, "选择上游 Bot", "Select upstream Bot").to_string(),
                            on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                if let Some(d) = this.edit_draft.as_mut() {
                                    if d.bot_id == bot_id_first {
                                        if let Some(c) = d.config.as_mut() {
                                            if let Some(t) = c.chain_trigger.as_mut() {
                                                t.upstream_bot_id.clear();
                                            }
                                        }
                                    }
                                }
                                cx.notify();
                            }),
                        }];
                        for b in &eligible_cb {
                            let bid = b.id.clone();
                            let bot_id_cb = bot_id_up.clone();
                            opts.push(crate::state::DropdownOption {
                                value: bid.clone(),
                                label: b.name.clone(),
                                on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                    if let Some(d) = this.edit_draft.as_mut() {
                                        if d.bot_id == bot_id_cb {
                                            if let Some(c) = d.config.as_mut() {
                                                if let Some(t) = c.chain_trigger.as_mut() {
                                                    t.upstream_bot_id = bid.clone();
                                                }
                                            }
                                        }
                                    }
                                    cx.notify();
                                }),
                            });
                        }
                        opts
                    },
                    cx,
                );
                chain_section = chain_section.child(ui::field_wrap(
                    t(lang, "上游 Bot"),
                    &pal,
                    up_select,
                ));
                let when_label = match ct.when.as_str() {
                    "on_success" => t(lang, "仅上游成功完成时（无报错）"),
                    "on_findings" => t(lang, "有新发现或状态变动时"),
                    "on_failure" => t(lang, "仅上游失败或部分异常时"),
                    "always" => t(lang, "上游每次完成后"),
                    _ => t(lang, "有异常或需关注时（推荐）"),
                };
                let bot_id_when = bot_id.clone();
                let when_select = self.select_control(
                    "edit-chain-when",
                    when_label,
                    move || {
                        [
                            ("on_attention", t(lang, "有异常或需关注时（推荐）").to_string()),
                            ("on_success", t(lang, "仅上游成功完成时（无报错）").to_string()),
                            ("on_findings", t(lang, "有新发现或状态变动时").to_string()),
                            ("on_failure", t(lang, "仅上游失败或部分异常时").to_string()),
                            ("always", t(lang, "上游每次完成后").to_string()),
                        ]
                        .into_iter()
                        .map(|(value, label)| {
                            let bot_id_cb = bot_id_when.clone();
                            crate::state::DropdownOption {
                                value: value.to_string(),
                                label,
                                on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                    if let Some(d) = this.edit_draft.as_mut() {
                                        if d.bot_id == bot_id_cb {
                                            if let Some(c) = d.config.as_mut() {
                                                if let Some(t) = c.chain_trigger.as_mut() {
                                                    t.when = value.to_string();
                                                }
                                            }
                                        }
                                    }
                                    cx.notify();
                                }),
                            }
                        })
                        .collect()
                    },
                    cx,
                );
                chain_section = chain_section.child(ui::field_wrap(
                    t(lang, "触发条件"),
                    &pal,
                    when_select,
                ));
            }
            body = body.child(chain_section);

            // memory
            if has_agent_source {
                let mem_enabled = bot_cfg.memory_enabled;
                let quiet = bot_cfg.quiet_when_unchanged;
                let bot_id_mem = bot_id.clone();
                let bot_id_q = bot_id.clone();
                let memory = self.bot_memory_cache.get(&bot_id).cloned().flatten();
                let mut mem_section = div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .pb(px(14.))
                    .mb(px(14.))
                    .border_b_1()
                    .border_color(pal.hairline)
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.ink_muted)
                            .child(t(lang, "跨次记忆与增量对比")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(pal.ink)
                                    .child(t(lang, "启用跨次记忆与增量对比")),
                            )
                            .child(
                                ui::switch_control("edit-memory-enabled", mem_enabled, &pal)
                                    .on_click(cx.listener(move |this, _ev, _window, cx| {
                                        if let Some(d) = this.edit_draft.as_mut() {
                                            if d.bot_id == bot_id_mem {
                                                if let Some(c) = d.config.as_mut() {
                                                    c.memory_enabled = !mem_enabled;
                                                }
                                            }
                                        }
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(pal.ink)
                                    .child(t(lang, "无新增变化时静默通知")),
                            )
                            .child(
                                ui::switch_control("edit-quiet-unchanged", quiet, &pal)
                                    .on_click(cx.listener(move |this, _ev, _window, cx| {
                                        if let Some(d) = this.edit_draft.as_mut() {
                                            if d.bot_id == bot_id_q {
                                                if let Some(c) = d.config.as_mut() {
                                                    c.quiet_when_unchanged = !quiet;
                                                }
                                            }
                                        }
                                        cx.notify();
                                    })),
                            ),
                    );
                if let Some(mem) = memory {
                    if !mem.summary_md.trim().is_empty() {
                        let bot_id_clear = bot_id.clone();
                        mem_section = mem_section.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .p(px(8.))
                                .rounded(px(8.))
                                .border_1()
                                .border_color(pal.hairline)
                                .bg(pal.well_bg)
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(pal.ink_secondary)
                                        .child(format!(
                                            "当前记忆摘要 ({})",
                                            mem.updated_at.get(5..16).unwrap_or("").replace('T', " ")
                                        )),
                                )
                                .child(
                                    div()
                                        .font_family(theme::mono_font())
                                        .text_size(px(12.))
                                        .text_color(pal.ink)
                                        .child(mem.summary_md.clone()),
                                )
                                .child(
                                    ui::button(
                                        "btn-clear-bot-memory",
                                        t(lang, "清空记忆"),
                                        &pal,
                                        ui::BtnKind::Ghost,
                                        false,
                                    )
                                    .h(px(26.))
                                    .on_click(cx.listener(move |this, _ev, _window, cx| {
                                        this.bridge.clear_bot_memory(bot_id_clear.clone());
                                        cx.notify();
                                    })),
                                ),
                        );
                    }
                }
                mem_section = mem_section.child(ui::hint_text(
                    t_en(
                        lang,
                        "暂无历史记忆基线，下次运行成功后自动生成。",
                        "No baseline memory yet; saved automatically after the next Agent run.",
                    ),
                    &pal,
                ));
                body = body.child(mem_section);
            }

            // execution fields
            let has_exec_source = spec.sources.iter().any(|s| {
                s.adapter == "agent"
                    || (s.adapter == "cli"
                        && s.params.get("script_command").and_then(|v| v.as_str()).is_some())
                    || s.adapter == "legacy"
            });
            if has_exec_source {
                let exec_ui = execution_fields_ui(
                    self,
                    &format!("{prefix}exec"),
                    &bot_cfg.execution,
                    window,
                    cx,
                );
                body = body.child(
                    div()
                        .pb(px(14.))
                        .mb(px(14.))
                        .border_b_1()
                        .border_color(pal.hairline)
                        .child(exec_ui),
                );
            }

            // avatar picker
            let mut avatar_grid = div().flex().flex_wrap().gap(px(8.));
            for species in crate::animal_sprites::ANIMAL_SPECIES {
                let sid = species.id.to_string();
                let active = selected_avatar == sid;
                let label = species.label.to_string();
                let bot_id_av = bot_id.clone();
                avatar_grid = avatar_grid.child(
                    div()
                        .id(SharedString::from(format!("avatar-{}", sid)))
                        .w(px(58.))
                        .py(px(7.))
                        .rounded(px(9.))
                        .border_1()
                        .border_color(if active {
                            pal.ink
                        } else {
                            pal.hairline
                        })
                        .bg(if active {
                            pal.active_bg
                        } else {
                            pal.canvas_bg
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(pal.hover_bg))
                        .child(ui::avatar(Some(species.id), 36.))
                        .on_click(cx.listener(move |this, _ev, _window, cx| {
                            if let Some(d) = this.edit_draft.as_mut() {
                                if d.bot_id == bot_id_av {
                                    d.avatar = sid.clone();
                                }
                            }
                            let _ = &label;
                            cx.notify();
                        })),
                );
            }
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .pb(px(14.))
                    .mb(px(14.))
                    .border_b_1()
                    .border_color(pal.hairline)
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.ink_muted)
                            .mb(px(8.))
                            .child(t(lang, "头像")),
                    )
                    .child(avatar_grid),
            );

            // judge predicates
            if !legacy && !has_agent_source {
                body = body.child(self.render_predicates_section(&bot_id, &spec, &pal, window, cx));
            }

            // delivery section
            let delivery_ui = self.render_bot_delivery_fields(&bot_id, &pal, window, cx);
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .pb(px(14.))
                    .child(delivery_ui),
            );
        }

        let footer = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .px(px(16.))
            .py(px(10.))
            .border_t_1()
            .border_color(pal.hairline)
            .when(!self.inspector_error.is_empty(), |this| {
                this.child(
                    div()
                        .text_size(px(12.))
                        .text_color(pal.crit)
                        .child(self.inspector_error.clone()),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        ui::button(
                            "discard-draft",
                            t_en(lang, "放弃草稿", "Discard draft"),
                            &pal,
                            ui::BtnKind::Ghost,
                            false,
                        )
                        .flex_1()
                        .h(px(38.))
                        .on_click(cx.listener(|this, _ev, _window, cx| {
                            this.discard_inspector_draft(cx);
                        })),
                    )
                    .child(
                        ui::button(
                            "btn-save-bot",
                            t(lang, "保存配置"),
                            &pal,
                            ui::BtnKind::Primary,
                            false,
                        )
                        .flex_1()
                        .min_h(px(38.))
                        .rounded(px(13.))
                        .on_click(cx.listener({
                            let bot_id = bot_id.clone();
                            move |this, _ev, window, cx| {
                                this.save_inspector(&bot_id, window, cx);
                            }
                        })),
                    ),
            );

        let dragging_inspector =
            matches!(self.active_drag, Some(ActiveDrag::InspectorWidth { .. }));
        let resize_handle = div()
            .id("inspector-resize-handle")
            .absolute()
            .left(px(-3.))
            .top_0()
            .bottom_0()
            .w(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::ResizeColumn)
            .group("insp-resize")
            .child(
                div()
                    .h_full()
                    .w(px(if dragging_inspector { 2.0 } else { 1.0 }))
                    .bg(if dragging_inspector {
                        pal.sky
                    } else {
                        crate::theme::clear()
                    })
                    .group_hover("insp-resize", move |s| s.w(px(2.0)).bg(pal.sky)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &gpui::MouseDownEvent, _window, cx| {
                    if ev.click_count >= 2 {
                        this.inspector_width = 344.0;
                        this.prefs.inspector_width = 344.0;
                        this.save_prefs();
                        this.active_drag = None;
                    } else {
                        this.active_drag = Some(ActiveDrag::InspectorWidth {
                            start_x: ev.position.x.into(),
                            start_width: this.inspector_width,
                        });
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            );

        Some(
            div()
                .id("inspector")
                .relative()
                .w(px(width))
                .flex_shrink_0()
                .h_full()
                .min_h(px(0.))
                .bg(pal.inspector_bg)
                .border_l_1()
                .border_color(pal.hairline)
                .flex()
                .flex_col()
                .child(header)
                .child(body.overflow_y_scrollbar().id("insp-body"))
                .child(footer)
                .child(resize_handle)
                .into_any_element(),
        )
    }

    fn render_predicates_section(
        &mut self,
        bot_id: &str,
        spec: &BotSpec,
        pal: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.language;
        let prefix = format!("insp:{bot_id}:");
        // metrics list
        let mut metric_map: Vec<(String, String)> = Vec::new();
        for s in &spec.sources {
            for (key, label) in adapter_metrics(&s.adapter) {
                if !metric_map.iter().any(|(k, _)| k == key) {
                    metric_map.push(((*key).to_string(), (*label).to_string()));
                }
            }
        }
        let latest_obs = self
            .latest_runs
            .get(bot_id)
            .and_then(|r| r.output.payload.get("observations"))
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        for obs in latest_obs {
            if let Some(custom) = obs
                .get("payload")
                .and_then(|p| p.get("custom_metrics"))
                .and_then(|v| v.as_array())
            {
                for k in custom {
                    if let Some(k) = k.as_str() {
                        if !k.is_empty() && !metric_map.iter().any(|(key, _)| key == k) {
                            metric_map.push((k.to_string(), format!("自定义 · {k}")));
                        }
                    }
                }
            }
        }
        let op_labels: [(&str, &str, &str); 8] = [
            ("gt", ">", ">"),
            ("gte", "≥", "≥"),
            ("lt", "<", "<"),
            ("lte", "≤", "≤"),
            ("eq", "=", "="),
            ("ne", "≠", "≠"),
            ("is_new", "新出现", "New"),
            ("changed", "有变化", "Changed"),
        ];
        let sev_labels: [(&str, &str, &str); 5] = [
            ("info", "提示", "Info"),
            ("low", "低", "Low"),
            ("medium", "中", "Med"),
            ("high", "高", "High"),
            ("critical", "严重", "Crit"),
        ];
        let mut section = div()
            .flex()
            .flex_col()
            .pb(px(14.))
            .mb(px(14.))
            .border_b_1()
            .border_color(pal.hairline)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .mb(px(8.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.ink_muted)
                            .child(t_en(lang, "告警条件", "Alert rules")),
                    )
                    .child({
                        let bot_id_add = bot_id.to_string();
                        let spec_cb = spec.clone();
                        ui::button(
                            "btn-add-pred",
                            t_en(lang, "规则", "Rule"),
                            pal,
                            ui::BtnKind::Ghost,
                            false,
                        )
                        .h(px(24.))
                        .px(px(8.))
                        .child(icons::icon("plus", 12., pal.ink_secondary))
                        .on_click(cx.listener(move |this, _ev, _window, cx| {
                            this.sync_edit_draft_from_inputs(&bot_id_add, cx);
                            let first_metric = spec_cb
                                .sources
                                .iter()
                                .flat_map(|s| adapter_metrics(&s.adapter).iter().map(|(k, _)| *k))
                                .next()
                                .unwrap_or("failed")
                                .to_string();
                            if let Some(d) = this.edit_draft.as_mut() {
                                if d.bot_id == bot_id_add {
                                    if let Some(s) = d.spec.as_mut() {
                                        s.judge.predicates.push(Predicate {
                                            metric: first_metric,
                                            op: CompareOp::Gt,
                                            value: 0.0,
                                            severity: Severity::High,
                                            require_windows: 1,
                                            title_template: String::new(),
                                        });
                                    }
                                }
                            }
                            cx.notify();
                        }))
                    }),
            );
        if spec.judge.predicates.is_empty() {
            section = section.child(ui::hint_text(
                t_en(
                    lang,
                    "未配置自定义规则，默认规则：失败即判为「高」。",
                    "No custom rules. Default: failures alert as High.",
                ),
                pal,
            ));
        }
        for (i, p) in spec.judge.predicates.iter().enumerate() {
            let pred_prefix = format!("{prefix}pred:{i}:");
            let known = metric_map.iter().any(|(k, _)| k == &p.metric);
            let use_custom = !known;
            let current_metric_label = if p.metric == "__custom__" {
                t_en(lang, "自定义指标…", "Custom metric…").to_string()
            } else {
                metric_map
                    .iter()
                    .find(|(k, _)| k == &p.metric)
                    .map(|(_, l)| l.clone())
                    .unwrap_or_else(|| p.metric.clone())
            };
            let bot_id_m = bot_id.to_string();
            let mm = metric_map.clone();
            let metric_select = self.select_control(
                SharedString::from(format!("{pred_prefix}metric")),
                current_metric_label,
                move || {
                    let mut opts: Vec<crate::state::DropdownOption> = mm
                        .iter()
                        .map(|(k, l)| {
                            let key = k.clone();
                            let bot_id_cb = bot_id_m.clone();
                            crate::state::DropdownOption {
                                value: key.clone(),
                                label: l.clone(),
                                on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                    if let Some(d) = this.edit_draft.as_mut() {
                                        if d.bot_id == bot_id_cb {
                                            if let Some(s) = d.spec.as_mut() {
                                                if let Some(p) = s.judge.predicates.get_mut(i) {
                                                    p.metric = key.clone();
                                                }
                                            }
                                        }
                                    }
                                    cx.notify();
                                }),
                            }
                        })
                        .collect();
                    let bot_id_custom = bot_id_m.clone();
                    opts.push(crate::state::DropdownOption {
                        value: "__custom__".into(),
                        label: t_en(lang, "自定义指标…", "Custom metric…").to_string(),
                        on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                            if let Some(d) = this.edit_draft.as_mut() {
                                if d.bot_id == bot_id_custom {
                                    if let Some(s) = d.spec.as_mut() {
                                        if let Some(p) = s.judge.predicates.get_mut(i) {
                                            p.metric = "__custom__".into();
                                        }
                                    }
                                }
                            }
                            cx.notify();
                        }),
                    });
                    opts
                },
                cx,
            );
            let op_label = op_labels
                .iter()
                .find(|(k, _, _)| p.op.op_matches(k))
                .map(|(_, zh, en)| if lang == UiLanguage::En { *en } else { *zh })
                .unwrap_or(">");
            let bot_id_op = bot_id.to_string();
            let op_select = self.select_control(
                SharedString::from(format!("{pred_prefix}op")),
                op_label,
                move || {
                    op_labels
                        .iter()
                        .map(|(value, zh, en)| {
                            let op = match *value {
                                "gte" => CompareOp::Gte,
                                "lt" => CompareOp::Lt,
                                "lte" => CompareOp::Lte,
                                "eq" => CompareOp::Eq,
                                "ne" => CompareOp::Ne,
                                "is_new" => CompareOp::IsNew,
                                "changed" => CompareOp::Changed,
                                _ => CompareOp::Gt,
                            };
                            let bot_id_cb = bot_id_op.clone();
                            crate::state::DropdownOption {
                                value: (*value).to_string(),
                                label: if lang == UiLanguage::En { *en } else { *zh }.to_string(),
                                on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                    if let Some(d) = this.edit_draft.as_mut() {
                                        if d.bot_id == bot_id_cb {
                                            if let Some(s) = d.spec.as_mut() {
                                                if let Some(p) = s.judge.predicates.get_mut(i) {
                                                    p.op = op;
                                                }
                                            }
                                        }
                                    }
                                    cx.notify();
                                }),
                            }
                        })
                        .collect()
                },
                cx,
            );
            let sev_label = sev_labels
                .iter()
                .find(|(k, _, _)| *k == p.severity.as_str())
                .map(|(_, zh, en)| if lang == UiLanguage::En { *en } else { *zh })
                .unwrap_or("Medium");
            let bot_id_sev = bot_id.to_string();
            let sev_select = self.select_control(
                SharedString::from(format!("{pred_prefix}sev")),
                sev_label,
                move || {
                    sev_labels
                        .iter()
                        .map(|(value, zh, en)| {
                            let severity = Severity::parse(value);
                            let bot_id_cb = bot_id_sev.clone();
                            crate::state::DropdownOption {
                                value: (*value).to_string(),
                                label: if lang == UiLanguage::En { *en } else { *zh }.to_string(),
                                on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                    if let Some(d) = this.edit_draft.as_mut() {
                                        if d.bot_id == bot_id_cb {
                                            if let Some(s) = d.spec.as_mut() {
                                                if let Some(p) = s.judge.predicates.get_mut(i) {
                                                    p.severity = severity;
                                                }
                                            }
                                        }
                                    }
                                    cx.notify();
                                }),
                            }
                        })
                        .collect()
                },
                cx,
            );
            let no_threshold = matches!(p.op, CompareOp::IsNew | CompareOp::Changed);
            let value_input = self.input_widget(
                &format!("{pred_prefix}value"),
                &p.value.to_string(),
                "0",
                false,
                28.,
                window,
                cx,
            );
            let windows_input = self.input_widget(
                &format!("{pred_prefix}windows"),
                &p.require_windows.to_string(),
                "1",
                false,
                28.,
                window,
                cx,
            );
            let custom_val = if p.metric == "__custom__" {
                ""
            } else {
                p.metric.as_str()
            };
            let bot_id_del = bot_id.to_string();
            let mut card = div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(8.))
                .mb(px(8.))
                .rounded(px(8.))
                .border_1()
                .border_color(pal.hairline)
                .bg(pal.well_bg)
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(pal.ink_muted)
                                        .child(t(lang, "指标")),
                                )
                                .child(metric_select),
                        )
                        .child(
                            div()
                                .w(px(76.))
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(pal.ink_muted)
                                        .child(t_en(lang, "条件", "Condition")),
                                )
                                .child(op_select),
                        )
                        .child(
                            ui::icon_button(
                                SharedString::from(format!("{pred_prefix}del")),
                                "trash",
                                13.,
                                pal,
                                Some(pal.ink_muted),
                            )
                            .on_click(cx.listener(move |this, _ev, _window, cx| {
                                this.sync_edit_draft_from_inputs(&bot_id_del, cx);
                                if let Some(d) = this.edit_draft.as_mut() {
                                    if d.bot_id == bot_id_del {
                                        if let Some(s) = d.spec.as_mut() {
                                            if i < s.judge.predicates.len() {
                                                s.judge.predicates.remove(i);
                                            }
                                        }
                                    }
                                }
                                cx.notify();
                            })),
                        ),
                );
            if use_custom {
                card = card.child(
                    div().w_full().child(
                        self.input_widget(
                            &format!("{pred_prefix}metric_custom"),
                            custom_val,
                            &t_en(
                                lang,
                                "输入自定义指标名（如 disk_pct）",
                                "Custom metric name (e.g. disk_pct)",
                            ),
                            false,
                            28.,
                            window,
                            cx,
                        ),
                    ),
                );
            }
            let secondary = div()
                .flex()
                .gap(px(6.))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(pal.ink_muted)
                                .child(t(lang, "阈值")),
                        )
                        .child(if no_threshold {
                            div().h(px(28.)).child(value_input).opacity(0.45)
                        } else {
                            div().h(px(28.)).child(value_input)
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(pal.ink_muted)
                                .child(t(lang, "级别")),
                        )
                        .child(sev_select),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(pal.ink_muted)
                                .child(t_en(lang, "连续次数", "Consecutive")),
                        )
                        .child(windows_input),
                );
            card = card.child(secondary);
            section = section.child(card);
        }
        section.into_any_element()
    }
}

fn bot_uses_agent(bot: &BotRecord, spec: &BotSpec) -> bool {
    normalize_bot_type(&bot.bot_type) == "agent_task"
        || spec.sources.iter().any(|s| s.adapter == "agent")
}

trait CompareOpExt {
    fn op_matches(&self, raw: &str) -> bool;
}
impl CompareOpExt for CompareOp {
    fn op_matches(&self, raw: &str) -> bool {
        matches!(
            (self, raw),
            (CompareOp::Gt, "gt")
                | (CompareOp::Gte, "gte")
                | (CompareOp::Lt, "lt")
                | (CompareOp::Lte, "lte")
                | (CompareOp::Eq, "eq")
                | (CompareOp::Ne, "ne")
                | (CompareOp::IsNew, "is_new")
                | (CompareOp::Changed, "changed")
        )
    }
}

fn set_source_params_from_inputs(
    app: &AppState,
    cx: &gpui::App,
    src_prefix: &str,
    kind: &str,
    params: &mut serde_json::Value,
    previous_params: Option<&serde_json::Value>,
    _judge: &JudgeSpec,
) {
    let _ = previous_params;
    if let Some(fields) = fields_by_source(kind) {
        for field in fields {
            let key = format!("{src_prefix}param:{}", field.key);
            if !app.inputs.contains_key(&key) {
                continue;
            }
            let raw = app.input_value(&key, cx);
            match field.kind {
                FieldKind::Checkbox => {}
                FieldKind::Number => {
                    if let Some(obj) = params.as_object_mut() {
                        if raw.trim().is_empty() {
                            obj.remove(field.key);
                        } else if let Ok(n) = raw.trim().parse::<f64>() {
                            let clamped = crate::bot_fields::clamp_number(field, n);
                            obj.insert(field.key.to_string(), serde_json::json!(clamped));
                        } else {
                            obj.remove(field.key);
                        }
                    }
                }
                FieldKind::Lines => {
                    let lines: Vec<String> = raw
                        .split('\n')
                        .map(|v| v.trim().to_string())
                        .filter(|v| !v.is_empty())
                        .collect();
                    if let Some(obj) = params.as_object_mut() {
                        obj.insert(field.key.to_string(), serde_json::json!(lines));
                    }
                }
                FieldKind::Arguments => {
                    let prev = params
                        .get(field.key)
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_str().map(str::to_string))
                                .collect::<Vec<_>>()
                        });
                    let prev_text = prev.as_ref().map(|a| a.join("\n"));
                    let cmd = if field.key == "script_args" {
                        params
                            .get("script_command")
                            .and_then(|v| v.as_str())
                            .map(str::to_string)
                    } else {
                        None
                    };
                    let parsed = parse_arguments_text(
                        &raw,
                        prev.as_deref(),
                        prev_text.as_deref(),
                        cmd.as_deref(),
                    );
                    if let Some(obj) = params.as_object_mut() {
                        obj.insert(
                            field.key.to_string(),
                            serde_json::to_value(parsed).unwrap_or(serde_json::Value::Null),
                        );
                    }
                }
                FieldKind::Text | FieldKind::Textarea | FieldKind::Password => {
                    if let Some(obj) = params.as_object_mut() {
                        obj.insert(
                            field.key.to_string(),
                            serde_json::Value::String(raw.trim().to_string()),
                        );
                    }
                }
            }
        }
    }
    // CLI steps
    let step_re = format!("{src_prefix}step:");
    let step_keys: Vec<String> = app
        .inputs
        .keys()
        .filter(|k| k.starts_with(&step_re))
        .cloned()
        .collect();
    if !step_keys.is_empty() {
        let mut max_idx = 0usize;
        for k in &step_keys {
            if let Some(rest) = k.strip_prefix(&step_re) {
                if let Some(n) = rest.split(':').next().and_then(|n| n.parse::<usize>().ok()) {
                    max_idx = max_idx.max(n + 1);
                }
            }
        }
        let prev_steps = params
            .get("steps")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let mut steps = Vec::new();
        for n in 0..max_idx {
            let args_key = format!("{step_re}{n}:args");
            let timeout_key = format!("{step_re}{n}:timeout");
            if !app.inputs.contains_key(&args_key) && !app.inputs.contains_key(&timeout_key) {
                if let Some(prev) = prev_steps.get(n) {
                    steps.push(prev.clone());
                }
                continue;
            }
            let prev = prev_steps.get(n).cloned().unwrap_or(serde_json::json!({}));
            let prev_steps_arr = prev_steps.get(n).and_then(|v| v.get("args")).and_then(|v| v.as_array()).map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect::<Vec<_>>()
            });
            let prev_text = prev_steps_arr.as_ref().map(|a| a.join("\n"));
            let args = if app.inputs.contains_key(&args_key) {
                let raw = app.input_value(&args_key, cx);
                parse_arguments_text(&raw, prev_steps_arr.as_deref(), prev_text.as_deref(), None)
            } else {
                prev.get("args")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let timeout = if app.inputs.contains_key(&timeout_key) {
                let raw = app.input_value(&timeout_key, cx);
                raw.trim()
                    .parse::<i64>()
                    .ok()
                    .map(|v| v.clamp(1, 1800))
            } else {
                prev.get("timeout_seconds").and_then(|v| v.as_i64())
            };
            steps.push(serde_json::json!({
                "tool_id": prev.get("tool_id").and_then(|v| v.as_str()).unwrap_or(""),
                "args": args,
                "timeout_seconds": timeout,
                "accept_nonzero": prev.get("accept_nonzero").and_then(|v| v.as_bool()).unwrap_or(false),
            }));
        }
        if let Some(obj) = params.as_object_mut() {
            obj.insert("steps".to_string(), serde_json::Value::Array(steps));
        }
    }
}
