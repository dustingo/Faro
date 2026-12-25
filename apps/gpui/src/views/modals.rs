use gpui::prelude::*;
use gpui::{
    div, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::ScrollableElement;

use crate::bot_fields::parse_env_text;
use crate::bridge::CreateBotRequest;
use crate::i18n::{t, t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::state::{AppState, BotUpdateContext};
use crate::theme::{self};
use crate::ui;
use crate::views::inbox::{render_run_rows, RunRowsSection};

impl AppState {
    pub fn open_create_bot_modal_request(&mut self, cx: &mut Context<Self>) {
        self.ensure_agent_clis_loaded();
        self.inspector_collapsed = true;
        self.exec_edits.remove("create:exec");
        self.remove_inputs_with_prefix("create:");
        self.create_draft = Some(CreateDraft::new_empty());
        cx.notify();
    }

    pub fn open_create_script_bot_from_path(
        &mut self,
        path: &std::path::Path,
        cx: &mut Context<Self>,
    ) {
        let (name, command, args) = script_command_for_dropped_file(path);
        self.ensure_agent_clis_loaded();
        self.inspector_collapsed = true;
        self.exec_edits.remove("create:exec");
        self.remove_inputs_with_prefix("create:");
        let mut draft = CreateDraft::new_empty();
        draft.mode = CreateMode::Script;
        draft.name = name;
        draft.command = command;
        draft.args = args;
        self.create_draft = Some(draft);
        cx.notify();
    }

    pub fn edit_task_or_inspector(&mut self, bot: &BotRecord, cx: &mut Context<Self>) {
        let spec = spec_of(bot);
        let source = spec.sources.first();
        let ai = source
            .map(|s| s.adapter == "agent" && s.params.get("bridge_script").and_then(|v| v.as_str()).map(|v| v.is_empty()).unwrap_or(true))
            .unwrap_or(false);
        let script = source
            .map(|s| {
                s.adapter == "cli"
                    && s.params
                        .get("script_command")
                        .and_then(|v| v.as_str())
                        .is_some()
            })
            .unwrap_or(false);
        let simple = spec.sources.len() == 1
            && (ai || script)
            && !(ai && bot.config.agent_runtime.is_none() && bot.config.inherit_agent_runtime);
        if !simple {
            self.open_bot_inspector(&bot.id, cx);
            return;
        }
        self.ensure_agent_clis_loaded();
        self.inspector_collapsed = true;
        let source = spec.sources[0].clone();
        let params = &source.params;
        let draft = self.task_drafts.get(&bot.id).cloned().unwrap_or_else(|| {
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
            CreateDraft {
                editing: Some(bot.id.clone()),
                execution: bot.config.execution.clone(),
                advanced: false,
                original_params: Some(params.clone()),
                name: bot.name.clone(),
                mode: if ai { CreateMode::Ai } else { CreateMode::Script },
                instruction: params
                    .get("instruction")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                command: params
                    .get("script_command")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                args,
                runtime: bot
                    .config
                    .agent_runtime
                    .as_ref()
                    .map(LocalModel::from_config),
                daily: false,
                custom_schedule: false,
                time: "09:00".to_string(),
                pending: false,
                error: String::new(),
            }
        });
        self.exec_edits.remove("create:exec");
        self.remove_inputs_with_prefix("create:");
        self.create_draft = Some(draft);
        cx.notify();
    }

    pub fn sync_create_draft_fields(&mut self, cx: &mut Context<Self>) {
        let read = |this: &Self, key: &str| -> Option<String> {
            if this.inputs.contains_key(key) {
                Some(this.input_value(key, cx))
            } else {
                None
            }
        };
        let name = read(self, "create:name");
        let instruction = read(self, "create:instruction");
        let command = read(self, "create:command");
        let args = read(self, "create:args");
        let time = read(self, "create:time");
        if let Some(draft) = self.create_draft.as_mut() {
            if let Some(v) = name { draft.name = v; }
            if let Some(v) = instruction { draft.instruction = v; }
            if let Some(v) = command { draft.command = v; }
            if let Some(v) = args { draft.args = v; }
            if let Some(v) = time { draft.time = v; }
        }
    }

    pub fn collect_execution(
        &self,
        prefix: &str,
        base: &Execution,
        validate: bool,
        cx: &gpui::App,
    ) -> Result<Execution, String> {
        let cwd_key = format!("{prefix}:cwd");
        if !self.inputs.contains_key(&cwd_key) {
            return Ok(base.clone());
        }
        let env_raw = self.input_value(&format!("{prefix}:env"), cx);
        let env = parse_env_text(&env_raw, validate)?;
        let no_timeout = self
            .exec_edits
            .get(prefix)
            .and_then(|e| e.no_timeout)
            .unwrap_or(base.no_timeout);
        let timeout_key = format!("{prefix}:timeout");
        let timeout = if self.inputs.contains_key(&timeout_key) {
            self.input_value(&timeout_key, cx)
                .trim()
                .parse::<u64>()
                .unwrap_or(0)
        } else {
            base.timeout
        };
        let retries = self
            .exec_edits
            .get(prefix)
            .and_then(|e| e.retries)
            .unwrap_or(base.retries);
        let execution = Execution {
            cwd: self.input_value(&format!("{prefix}:cwd"), cx).trim().to_string(),
            output_dir: self
                .input_value(&format!("{prefix}:output"), cx)
                .trim()
                .to_string(),
            env,
            timeout,
            no_timeout,
            retries,
        };
        if validate {
            execution.validate().map_err(|e| format!("{e:#}"))?;
        }
        Ok(execution)
    }

    pub fn close_create_bot(&mut self, cx: &mut Context<Self>) {
        self.close_create_bot_inner(true, cx);
    }

    fn close_create_bot_inner(&mut self, save_draft: bool, cx: &mut Context<Self>) {
        let Some(draft) = self.create_draft.clone() else {
            return;
        };
        if draft.pending {
            return;
        }
        if save_draft {
            self.sync_create_draft_fields(cx);
            let Some(draft) = self.create_draft.clone() else {
                return;
            };
            if let Some(editing) = draft.editing.clone() {
                let existing = self.bots.iter().find(|b| b.id == editing).cloned();
                let params = existing
                    .as_ref()
                    .and_then(|b| spec_of(b).sources.first().cloned())
                    .map(|s| s.params);
                let dirty = existing.is_none()
                    || draft.name != existing.as_ref().map(|b| b.name.clone()).unwrap_or_default()
                    || draft.instruction
                        != params
                            .as_ref()
                            .and_then(|p| p.get("instruction"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                    || draft.command
                        != params
                            .as_ref()
                            .and_then(|p| p.get("script_command"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                    || draft.args
                        != params
                            .as_ref()
                            .and_then(|p| p.get("script_args"))
                            .and_then(|v| v.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|v| v.as_str().map(str::to_string))
                                    .collect::<Vec<_>>()
                                    .join("\n")
                            })
                            .unwrap_or_default()
                    || serde_json::to_string(&draft.execution).ok()
                        != existing
                            .as_ref()
                            .and_then(|b| serde_json::to_string(&b.config.execution).ok())
                    || draft.runtime.as_ref().map(|r| &r.cli_id)
                        != existing
                            .as_ref()
                            .and_then(|b| b.config.agent_runtime.as_ref().map(|r| &r.cli_id))
                    || draft.runtime.as_ref().map(|r| &r.model)
                        != existing
                            .as_ref()
                            .and_then(|b| b.config.agent_runtime.as_ref().map(|r| &r.model));
                if dirty {
                    let mut stored = draft.clone();
                    stored.error.clear();
                    self.task_drafts.insert(editing, stored);
                } else {
                    self.task_drafts.remove(&editing);
                }
            }
        }
        self.create_draft = None;
        self.exec_edits.remove("create:exec");
        self.remove_inputs_with_prefix("create:");
        self.pending_focus_root = true;
        cx.notify();
    }

    pub fn try_echo_fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_create_draft_fields(cx);
        let Some(draft) = self.create_draft.clone() else {
            return;
        };
        if draft.mode != CreateMode::Script || draft.editing.is_some() {
            return;
        }
        if !draft.command.trim().is_empty() || !draft.args.trim().is_empty() {
            self.toast(t_en(
                self.language,
                "请先清空命令与参数，再填入示例",
                "Clear command and arguments before filling the example",
            ));
            return;
        }
        let name = if draft.name.trim().is_empty() {
            "第一次运行".to_string()
        } else {
            draft.name.clone()
        };
        let values = [
            ("create:name", name),
            ("create:command", "/usr/bin/printf".to_string()),
            ("create:args", "Hello from Faro".to_string()),
        ];
        for (key, value) in values {
            if let Some(input) = self.input_ref(key) {
                input.set_value(&value, window, cx);
            }
        }
        self.sync_create_draft_fields(cx);
        cx.notify();
    }

    pub fn create_bot_from_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut draft) = self.create_draft.clone() else {
            return;
        };
        if draft.pending {
            return;
        }
        self.sync_create_draft_fields(cx);
        if let Some(d) = self.create_draft.as_ref() {
            draft = d.clone();
        }
        let lang = self.language;
        let name = draft.name.trim().to_string();
        let (hour, minute) = draft
            .time
            .split_once(':')
            .and_then(|(h, m)| Some((h.parse::<u32>().ok()?, m.parse::<u32>().ok()?)))
            .unwrap_or((9, 0));
        let time_valid = {
            let mut it = draft.time.split(':');
            match (it.next(), it.next(), it.next()) {
                (Some(h), Some(m), None) => {
                    h.len() == 2
                        && m.len() == 2
                        && h.chars().all(|c| c.is_ascii_digit())
                        && m.chars().all(|c| c.is_ascii_digit())
                        && h.parse::<u32>().map(|v| v <= 23).unwrap_or(false)
                        && m.parse::<u32>().map(|v| v <= 59).unwrap_or(false)
                }
                _ => false,
            }
        };
        let error = if name.is_empty() {
            t(lang, "请填写 Bot 名称")
        } else if draft.mode == CreateMode::Ai && draft.instruction.trim().is_empty() {
            t(lang, "请填写任务指令")
        } else if draft.mode == CreateMode::Ai && draft.runtime.is_none() {
            t_en(lang, "请选择本机 CLI 和模型", "Select a local CLI and model")
        } else if draft.mode == CreateMode::Script && draft.command.trim().is_empty() {
            t_en(lang, "请填写命令或脚本路径", "Enter a command or script path")
        } else if draft.daily && !time_valid {
            t_en(lang, "请填写有效的运行时间", "Enter a valid run time")
        } else {
            String::new()
        };
        if !error.is_empty() {
            if let Some(d) = self.create_draft.as_mut() {
                d.error = error;
            }
            cx.notify();
            return;
        }
        let execution = match self.collect_execution("create:exec", &draft.execution, true, cx) {
            Ok(exec) => exec,
            Err(err) => {
                if let Some(d) = self.create_draft.as_mut() {
                    d.error = err;
                }
                cx.notify();
                return;
            }
        };
        draft.execution = execution.clone();
        if let Some(editing) = draft.editing.clone() {
            let Some(old) = self.bots.iter().find(|b| b.id == editing).cloned() else {
                self.toast(t_en(lang, "Bot 已不存在", "Bot no longer exists"));
                return;
            };
            let mut spec = spec_of(&old);
            let Some(source) = spec.sources.get_mut(0) else {
                if let Some(d) = self.create_draft.as_mut() {
                    d.error = t_en(
                        lang,
                        "任务配置已变化，请放弃旧草稿并重新编辑",
                        "Task configuration changed; discard the draft and edit again",
                    );
                }
                cx.notify();
                return;
            };
            if draft.original_params.as_ref() != Some(&source.params) {
                if let Some(d) = self.create_draft.as_mut() {
                    d.error = t_en(
                        lang,
                        "任务配置已变化，请放弃旧草稿并重新编辑",
                        "Task configuration changed; discard the draft and edit again",
                    );
                }
                cx.notify();
                return;
            }
            let mut config = old.config.clone();
            config.execution = execution;
            if draft.mode == CreateMode::Ai {
                if let Some(obj) = source.params.as_object_mut() {
                    obj.insert(
                        "instruction".to_string(),
                        serde_json::Value::String(draft.instruction.trim().to_string()),
                    );
                }
                if let Some(runtime) = draft.runtime.as_ref() {
                    config.agent_runtime = Some(runtime.to_resolved());
                }
                config.inherit_agent_runtime = false;
                config.agent_runtime_id.clear();
            } else {
                if let Some(obj) = source.params.as_object_mut() {
                    let orig_args = draft
                        .original_params
                        .as_ref()
                        .and_then(|p| p.get("script_args"))
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_str().map(str::to_string))
                                .collect::<Vec<_>>()
                        });
                    let orig_text = orig_args
                        .as_ref()
                        .map(|a| a.join("\n"))
                        .unwrap_or_default();
                    let parsed_args = crate::bot_fields::parse_arguments_text(
                        &draft.args,
                        orig_args.as_deref(),
                        Some(&orig_text),
                        Some(draft.command.trim()),
                    );
                    obj.insert(
                        "script_command".to_string(),
                        serde_json::Value::String(draft.command.trim().to_string()),
                    );
                    obj.insert(
                        "script_args".to_string(),
                        serde_json::to_value(parsed_args).unwrap_or(serde_json::Value::Null),
                    );
                }
            }
            if let Some(d) = self.create_draft.as_mut() {
                d.pending = true;
                d.error.clear();
            }
            self.pending_bot_update = Some(BotUpdateContext::CreateEditSave);
            self.bridge.update_bot(CreateBotRequest {
                id: old.id.clone(),
                name,
                description: old.description.clone(),
                bot_type: old.bot_type.clone(),
                enabled: old.enabled,
                config,
                spec: Some(spec),
            });
            cx.notify();
            return;
        }

        let ai = draft.mode == CreateMode::Ai;
        let avatar = crate::avatars::CREW_AVATARS
            .first()
            .map(|a| a.id.to_string())
            .unwrap_or_default();
        let config = BotConfig {
            execution,
            params: if ai {
                serde_json::json!({ "instruction": "" })
            } else {
                serde_json::json!({
                    "script_command": "",
                    "script_args": [],
                    "max_output_chars": 20000
                })
            },
            avatar,
            inherit_agent_runtime: false,
            notify_enabled: false,
            notify_channels: vec!["file".to_string()],
            ..Default::default()
        };
        let mut spec = empty_spec();
        let adapter = if ai { "agent" } else { "cli" };
        let interval = if ai { 86400 } else { 3600 };
        spec.sources = vec![SourceSpec {
            id: adapter.to_string(),
            adapter: adapter.to_string(),
            target: String::new(),
            enabled: true,
            every_seconds: interval,
            window_seconds: interval,
            auth_ref: String::new(),
            params: serde_json::Value::Object(Default::default()),
        }];
        let mut config = config;
        if ai {
            config.agent_runtime = draft.runtime.as_ref().map(|r| r.to_resolved());
            spec.sources[0].params =
                serde_json::json!({ "instruction": draft.instruction.trim() });
            if let Some(route) = spec.routes.first_mut() {
                route.mode = "always".to_string();
                route.dedupe = "none".to_string();
            }
        } else {
            let args = crate::bot_fields::parse_arguments_text(
                &draft.args,
                None,
                None,
                Some(draft.command.trim()),
            );
            spec.sources[0].params = serde_json::json!({
                "script_command": draft.command.trim(),
                "script_args": args,
            });
        }
        if let Some(d) = self.create_draft.as_mut() {
            d.pending = true;
            d.error.clear();
            d.execution = config.execution.clone();
        }
        self.bridge.create_bot(CreateBotRequest {
            id: String::new(),
            name,
            description: String::new(),
            bot_type: if ai { "agent_task" } else { "cli_task" }.to_string(),
            enabled: true,
            config,
            spec: Some(spec),
        });
        let _ = (window, hour, minute);
        cx.notify();
    }

    pub fn render_create_bot_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let draft = self.create_draft.clone()?;
        let pal = *theme::palette(self.theme);
        let lang = self.language;
        let vw = window.viewport_size().width.as_f32();
        let vh = window.viewport_size().height.as_f32();
        let sheet_w = 560.0_f32.min(vw * 0.92);
        let max_body_h = (vh - 32.0 - 140.0).max(220.0);

        let _ = draft.advanced;
        // Header
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(22.))
            .pt(px(18.))
            .pb(px(12.))
            .border_b_1()
            .border_color(pal.hairline)
            .child(
                div()
                    .text_size(px(19.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.ink)
                    .child(if draft.editing.is_some() {
                        t_en(lang, "编辑 Bot", "Edit Bot")
                    } else {
                        t(lang, "新建 Bot")
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .when(draft.editing.is_none(), |this| {
                        this.child(
                            ui::button(
                                "create-with-ai",
                                t_en(lang, "用 AI 创建", "Build with AI"),
                                &pal,
                                ui::BtnKind::Ghost,
                                false,
                            )
                            .h(px(30.))
                            .px(px(10.))
                            .child(icons::icon("spark", 14., pal.sky))
                            .on_click(cx.listener(|this, _ev, _window, cx| {
                                this.close_create_bot_inner(false, cx);
                                this.open_bot_builder(cx);
                            })),
                        )
                    })
                    .child(
                        ui::with_tooltip(
                            ui::icon_button("create-close", "x", 16., &pal, Some(pal.ink_secondary))
                                .on_click(cx.listener(|this, _ev, _window, cx| {
                                    this.close_create_bot(cx);
                                })),
                            t_en(lang, "关闭 (Esc)", "Close (Esc)"),
                        ),
                    ),
            );

        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .max_h(px(max_body_h))
            .px(px(22.))
            .py(px(16.));

        // Mode strip (new bots only)
        if draft.editing.is_none() {
            let mut strip = div()
                .flex()
                .gap(px(2.))
                .p(px(3.))
                .rounded(px(12.))
                .bg(pal.pill_bg)
                .mb(px(14.));
            for (mode, label, icon_name) in [
                (CreateMode::Ai, t(lang, "AI 任务"), "spark"),
                (CreateMode::Script, t(lang, "脚本任务"), "activity"),
            ] {
                let active = draft.mode == mode;
                strip = strip.child(
                    div()
                        .id(if mode == CreateMode::Ai {
                            "mode-ai"
                        } else {
                            "mode-script"
                        })
                        .flex_1()
                        .h(px(34.))
                        .rounded(px(9.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(6.))
                        .cursor_pointer()
                        .bg(if active { pal.panel_bg } else { crate::theme::clear() })
                        .text_size(px(13.))
                        .font_weight(if active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if active { pal.ink } else { pal.ink_secondary })
                        .child(icons::icon(icon_name, 16., if active { pal.ink } else { pal.ink_secondary }))
                        .child(label)
                        .on_click(cx.listener(move |this, _ev, _window, cx| {
                            this.sync_create_draft_fields(cx);
                            if let Some(d) = this.create_draft.as_mut() {
                                if d.mode != mode {
                                    d.mode = mode;
                                    d.error.clear();
                                }
                            }
                            cx.notify();
                        })),
                );
            }
            body = body.child(strip);
        }

        // Name
        let name_ph = if draft.mode == CreateMode::Script {
            t_en(lang, "例如 备份检查", "e.g. Backup check")
        } else {
            t_en(lang, "例如 每日早报", "e.g. Daily briefing")
        };
        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .mb(px(12.))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(pal.ink_secondary)
                        .child(t(lang, "名称")),
                )
                .child(self.input_widget("create:name", &draft.name, &name_ph, false, 38., window, cx)),
        );

        match draft.mode {
            CreateMode::Ai => {
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .mb(px(12.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(pal.ink_secondary)
                                .child(t(lang, "任务指令")),
                        )
                        .child(self.textarea_widget(
                            "create:instruction",
                            &draft.instruction,
                            &t_en(
                                lang,
                                "希望 AI 每次运行时做什么？",
                                "What should the AI do on each run?",
                            ),
                            4,
                            window,
                            cx,
                        )),
                );
                let runtime = draft.runtime.clone();
                body = body.child(crate::views::model_picker::model_selector_field(
                    self,
                    "create-agent",
                    crate::state::ModelPickerTarget::CreateAgent,
                    runtime.as_ref(),
                    window,
                    cx,
                ));
            }
            CreateMode::Script => {
                let mut cmd_field = div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .mb(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(pal.ink_secondary)
                                    .child(t_en(
                                        lang,
                                        "命令或可执行脚本",
                                        "Command or executable script",
                                    )),
                            ),
                    )
                    .child(self.input_widget(
                        "create:command",
                        &draft.command,
                        "/path/to/check-backup.sh",
                        false,
                        38.,
                        window,
                        cx,
                    ));
                if draft.editing.is_none() && cfg!(target_os = "macos") {
                    cmd_field = cmd_field.child(
                        div().child(
                            ui::button(
                                "try-echo",
                                t_en(
                                    lang,
                                    "填入本机示例 · 仅输出文字",
                                    "Fill local example · text only",
                                ),
                                &pal,
                                ui::BtnKind::Ghost,
                                false,
                            )
                            .h(px(28.))
                            .px(px(8.))
                            .on_click(cx.listener(|this, _ev, window, cx| {
                                this.try_echo_fill(window, cx);
                            })),
                        ),
                    );
                }
                body = body.child(cmd_field);
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .mb(px(12.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(pal.ink_secondary)
                                .child(t_en(
                                    lang,
                                    "参数（可选，每行一个）",
                                    "Arguments (optional, one per line)",
                                )),
                        )
                        .child(self.textarea_widget(
                            "create:args",
                            &draft.args,
                            "",
                            2,
                            window,
                            cx,
                        )),
                );
            }
        }

        if let Some(editing) = draft.editing.clone() {
            let label = bot_schedule_label(lang, &self.schedules, &editing);
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .mb(px(12.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(pal.ink_secondary)
                            .child(t(lang, "运行时间")),
                    )
                    .child(
                        div()
                            .id("edit-task-schedule")
                            .w_full()
                            .px(px(10.))
                            .py(px(9.))
                            .rounded(px(7.))
                            .border_1()
                            .border_color(pal.hairline_strong)
                            .bg(pal.canvas_bg)
                            .flex()
                            .items_center()
                            .justify_between()
                            .cursor_pointer()
                            .text_size(px(13.))
                            .text_color(pal.ink)
                            .child(label)
                            .child(icons::icon("chevronRight", 16., pal.ink_muted))
                            .on_click(cx.listener(move |this, _ev, _window, cx| {
                                this.close_create_bot(cx);
                                let stored = this.task_drafts.contains_key(&editing);
                                this.open_bot_schedule(&editing, cx);
                                if stored {
                                    this.toast(t_en(
                                        this.language,
                                        "已暂存修改，返回编辑 Bot 后可继续保存",
                                        "Draft saved; return to Edit Bot to continue",
                                    ));
                                }
                            })),
                    ),
            );
        } else {
            let schedule_mode = if draft.daily {
                "daily"
            } else if draft.custom_schedule {
                "custom"
            } else {
                "manual"
            };
            let current_label = match schedule_mode {
                "daily" => t(lang, "每天定时"),
                "custom" => t_en(
                    lang,
                    "创建后设置其他计划…",
                    "Configure other schedule after creating…",
                ),
                _ => t(lang, "手动运行"),
            };
            let lang_c = lang;
            let schedule_select = self.select_control(
                "create:schedule",
                current_label,
                move || {
                    vec![
                        self_opt(
                            "manual",
                            t(lang_c, "手动运行").to_string(),
                            |this, cx| {
                                if let Some(d) = this.create_draft.as_mut() {
                                    d.daily = false;
                                    d.custom_schedule = false;
                                }
                                cx.notify();
                            },
                        ),
                        self_opt(
                            "daily",
                            t(lang_c, "每天定时").to_string(),
                            |this, cx| {
                                if let Some(d) = this.create_draft.as_mut() {
                                    d.daily = true;
                                    d.custom_schedule = false;
                                }
                                cx.notify();
                            },
                        ),
                        self_opt(
                            "custom",
                            t_en(
                                lang_c,
                                "创建后设置其他计划…",
                                "Configure other schedule after creating…",
                            )
                            .to_string(),
                            |this, cx| {
                                if let Some(d) = this.create_draft.as_mut() {
                                    d.daily = false;
                                    d.custom_schedule = true;
                                }
                                cx.notify();
                            },
                        ),
                    ]
                },
                cx,
            );
            let mut sched = div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .mb(px(12.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(pal.ink_secondary)
                                .child(t(lang, "运行方式")),
                        )
                        .child(schedule_select),
                );
            if draft.daily {
                sched = sched.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(pal.ink_secondary)
                                .child({
                                    let tz_label = faro_core::config::local_tz_label();
                                    if lang == UiLanguage::En {
                                        format!("Time (Local, {tz_label})")
                                    } else {
                                        format!("时间（本地时间 {tz_label}）")
                                    }
                                }),
                        )
                        .child(self.input_widget(
                            "create:time",
                            &draft.time,
                            "09:00",
                            false,
                            38.,
                            window,
                            cx,
                        )),
                );
            }
            body = body.child(sched);
        }

        // Advanced details
        let advanced_toggle = div()
            .id("create-advanced-toggle")
            .flex()
            .items_center()
            .gap(px(6.))
            .py(px(6.))
            .cursor_pointer()
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(pal.ink_muted)
            .child(icons::icon(
                if draft.advanced {
                    "chevronDown"
                } else {
                    "chevronRight"
                },
                13.,
                pal.ink_muted,
            ))
            .child(t(lang, "高级设置"))
            .on_click(cx.listener(|this, _ev, _window, cx| {
                this.sync_create_draft_fields(cx);
                if let Some(d) = this.create_draft.as_mut() {
                    d.advanced = !d.advanced;
                }
                cx.notify();
            }));
        body = body.child(advanced_toggle);
        if draft.advanced {
            body = body.child(execution_fields_ui(
                self,
                "create:exec",
                &draft.execution,
                window,
                cx,
            ));
        }

        let error_bar = if !draft.error.is_empty() {
            div()
                .px(px(22.))
                .pb(px(4.))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(pal.crit)
                        .child(draft.error.clone()),
                )
        } else {
            div()
        };

        let mut footer_btns = div().flex().items_center().gap(px(8.));
        if draft.editing.is_some() {
            footer_btns = footer_btns.child(
                ui::button(
                    "discard-task",
                    t_en(lang, "放弃草稿", "Discard draft"),
                    &pal,
                    ui::BtnKind::Ghost,
                    draft.pending,
                )
                .on_click(cx.listener(|this, _ev, _window, cx| {
                    if let Some(editing) = this.create_draft.as_ref().and_then(|d| d.editing.clone()) {
                        this.task_drafts.remove(&editing);
                        this.close_create_bot_inner(false, cx);
                    }
                })),
            );
        }
        footer_btns = footer_btns.child(
            ui::button(
                "cancel-create",
                t(lang, "取消"),
                &pal,
                ui::BtnKind::Ghost,
                draft.pending,
            )
            .min_h(px(38.))
            .px(px(18.))
            .rounded(px(13.))
            .on_click(cx.listener(|this, _ev, _window, cx| {
                this.close_create_bot(cx);
            })),
        );
        footer_btns = footer_btns.child(
            ui::button(
                "confirm-create",
                if draft.pending {
                    t_en(lang, "保存中…", "Saving…")
                } else if draft.editing.is_some() {
                    t(lang, "保存")
                } else {
                    t(lang, "创建 Bot")
                },
                &pal,
                ui::BtnKind::Primary,
                draft.pending,
            )
            .min_h(px(38.))
            .px(px(18.))
            .rounded(px(13.))
            .on_click(cx.listener(|this, _ev, window, cx| {
                this.create_bot_from_draft(window, cx);
            })),
        );
        let footer = div()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(8.))
            .px(px(22.))
            .pt(px(12.))
            .pb(px(16.))
            .border_t_1()
            .border_color(pal.hairline)
            .child(footer_btns);

        let sheet = div()
            .id("create-sheet")
            .w(px(sheet_w))
            .max_h(px(vh - 32.0))
            .rounded(px(20.))
            .border_1()
            .border_color(pal.sheet_border)
            .bg(pal.sheet_bg)
            .shadow_lg()
            .flex()
            .flex_col()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _window, cx| {
                cx.stop_propagation();
            })
            .child(header)
            .child(body.overflow_y_scrollbar().id("create-modal-body"))
            .child(error_bar)
            .child(footer);

        Some(
            div()
                .absolute()
                .inset_0()
                .bg(pal.backdrop_bg)
                .flex()
                .items_center()
                .justify_center()
                // The overlay occluder blocks hit-testing of the root drag listeners; handle drags here.
                .occlude()
                .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _window, cx| {
                    this.handle_drag_mouse_move(ev, cx);
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _ev: &gpui::MouseUpEvent, _window, cx| {
                        this.finish_active_drag(cx);
                    }),
                )
                .child(ui::animate_modal_card("modal-anim-create", sheet.into_any_element()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _window, cx| {
                        if this
                            .create_draft
                            .as_ref()
                            .map(|d| !d.pending)
                            .unwrap_or(true)
                        {
                            this.close_create_bot(cx);
                        }
                    }),
                )
                .into_any_element(),
        )
    }

    pub fn render_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.context_menu.clone()?;
        let pal = *theme::palette(self.theme);
        let vw = window.viewport_size().width.as_f32();
        let vh = window.viewport_size().height.as_f32();
        let x = menu.x.clamp(8.0, (vw - 292.0).max(8.0));
        let items_h = menu.items.len() as f32 * 34.0 + 70.0;
        let y = menu.y.clamp(8.0, (vh - items_h - 8.0).max(8.0));
        let mut panel = div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .min_w(px(216.))
            .max_w(px(280.))
            .p(px(6.))
            .rounded(px(13.))
            .border_1()
            .border_color(pal.sheet_border)
            .bg(pal.sheet_elevated)
            .shadow_lg()
            .flex()
            .flex_col()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _window, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .px(px(8.))
                    .pt(px(6.))
                    .pb(px(8.))
                    .mb(px(4.))
                    .border_b_1()
                    .border_color(pal.hairline)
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
                            .child(menu.header_title.clone()),
                    )
                    .when(!menu.header_sub.is_empty(), |this| {
                        this.child(
                            div()
                                .mt(px(2.))
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_size(px(13.))
                                .text_color(pal.ink_muted)
                                .child(menu.header_sub.clone()),
                        )
                    }),
            );
        for (idx, item) in menu.items.iter().enumerate() {
            if item.divider {
                panel = panel.child(
                    div()
                        .h(px(1.))
                        .mx(px(6.))
                        .my(px(4.))
                        .bg(pal.hairline),
                );
                continue;
            }
            let action = item.action.clone();
            let fg = if item.danger { pal.crit } else { pal.ink };
            let hover_bg = if item.danger {
                pal.crit_tint
            } else {
                pal.hover_bg
            };
            let item_el = div()
                .id(SharedString::from(format!("ctx-item-{idx}")))
                .w_full()
                .px(px(9.))
                .py(px(7.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(13.))
                .text_color(fg)
                .when(item.disabled, |this| this.opacity(0.38))
                .when(!item.disabled, |this| this.cursor_pointer().hover(move |s| s.bg(hover_bg)))
                .child(icons::icon(item.icon, 14., fg))
                .child(item.label.clone());
            panel = panel.child(if item.disabled {
                item_el
            } else {
                item_el.on_click(cx.listener(move |this, _ev, window, cx| {
                    this.context_menu = None;
                    this.handle_context_action(action.clone(), window, cx);
                }))
            });
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _window, cx| {
                        this.context_menu = None;
                        cx.notify();
                    }),
                )
                .child(panel)
                .into_any_element(),
        )
    }

    pub fn render_confirm_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.confirm_dialog.clone()?;
        let pal = *theme::palette(self.theme);
        let lang = self.language;
        let vw = window.viewport_size().width.as_f32();
        let w = 400.0_f32.min(vw * 0.90);
        let sheet = div()
            .id("confirm-sheet")
            .w(px(w))
            .rounded(px(20.))
            .border_1()
            .border_color(pal.sheet_border)
            .bg(pal.sheet_bg)
            .shadow_lg()
            .flex()
            .flex_col()
            .overflow_hidden()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _window, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(22.))
                    .pt(px(18.))
                    .pb(px(14.))
                    .border_b_1()
                    .border_color(pal.hairline)
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.ink)
                            .child(dialog.title.clone()),
                    )
                    .child(
                        ui::icon_button("confirm-x", "x", 16., &pal, Some(pal.ink_secondary))
                            .on_click(cx.listener(|this, _ev, _window, cx| {
                                this.confirm_dialog = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .px(px(22.))
                    .pt(px(16.))
                    .pb(px(18.))
                    .text_size(px(13.))
                    .line_height(px(21.))
                    .text_color(pal.ink_secondary)
                    .child(dialog.message.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.))
                    .px(px(22.))
                    .pt(px(14.))
                    .pb(px(18.))
                    .border_t_1()
                    .border_color(pal.hairline)
                    .child(
                        ui::button(
                            "confirm-cancel",
                            t(lang, "取消"),
                            &pal,
                            ui::BtnKind::Ghost,
                            false,
                        )
                        .min_h(px(38.))
                        .px(px(18.))
                        .rounded(px(13.))
                        .on_click(cx.listener(|this, _ev, _window, cx| {
                            this.confirm_dialog = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        ui::button(
                            "confirm-ok",
                            dialog.confirm_label.clone(),
                            &pal,
                            if dialog.danger {
                                ui::BtnKind::Danger
                            } else {
                                ui::BtnKind::Primary
                            },
                            false,
                        )
                        .min_h(px(38.))
                        .px(px(18.))
                        .rounded(px(13.))
                        .on_click(cx.listener(|this, _ev, window, cx| {
                            this.confirm_ok(window, cx);
                        })),
                    ),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .bg(pal.backdrop_bg)
                .flex()
                .items_center()
                .justify_center()
                .child(ui::animate_modal_card("modal-anim-confirm", sheet.into_any_element()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _window, cx| {
                        this.confirm_dialog = None;
                        cx.notify();
                    }),
                )
                .into_any_element(),
        )
    }

    pub fn open_import_bots_modal(&mut self, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.dropdown = None;
        self.remove_inputs_with_prefix("import:");
        self.import_modal = Some(ImportModalState::default());
        cx.notify();
    }

    pub fn close_import_bots_modal(&mut self, cx: &mut Context<Self>) {
        self.import_modal = None;
        self.remove_inputs_with_prefix("import:");
        cx.notify();
    }

    pub fn submit_import_bots(&mut self, cx: &mut Context<Self>) {
        let Some((pending, overwrite)) = self
            .import_modal
            .as_ref()
            .map(|s| (s.pending, s.overwrite))
        else {
            return;
        };
        if pending {
            return;
        }
        let raw = self.input_value("import:json", cx);
        if raw.trim().is_empty() {
            if let Some(state) = self.import_modal.as_mut() {
                state.error = t_en(
                    self.language,
                    "请先粘贴导出的 Bot 配置 JSON",
                    "Paste exported Bot configuration JSON first",
                )
                .to_string();
            }
            cx.notify();
            return;
        }
        if let Some(state) = self.import_modal.as_mut() {
            state.error.clear();
            state.pending = true;
        }
        self.bridge.import_bots_json(raw, overwrite);
        cx.notify();
    }

    pub fn render_import_bots_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let state = self.import_modal.clone()?;
        let pal = *theme::palette(self.theme);
        let lang = self.language;
        let vw = window.viewport_size().width.as_f32();
        let vh = window.viewport_size().height.as_f32();
        let sheet_w = 560.0_f32.min(vw * 0.92);
        let max_body_h = (vh - 32.0 - 140.0).max(220.0);

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(22.))
            .pt(px(18.))
            .pb(px(12.))
            .border_b_1()
            .border_color(pal.hairline)
            .child(
                div()
                    .text_size(px(19.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.ink)
                    .child(t_en(lang, "导入 Bot 配置", "Import Bot Config")),
            )
            .child(
                ui::icon_button("import-close", "x", 16., &pal, Some(pal.ink_secondary)).on_click(
                    cx.listener(|this, _ev, _window, cx| {
                        this.close_import_bots_modal(cx);
                    }),
                ),
            );

        let overwrite = state.overwrite;
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .px(px(22.))
            .py(px(16.))
            .max_h(px(max_body_h))
            .child(ui::hint_text(
                t_en(
                    lang,
                    "粘贴由 Faro 导出的 JSON（faro-bots-v1）。若存在同名 ID，默认自动重命名并保持联动链完整；明文敏感环境变量需在导入后按本机环境补配。",
                    "Paste JSON exported by Faro (faro-bots-v1). Conflicting IDs are renamed automatically while keeping chains intact.",
                ),
                &pal,
            ))
            .child(ui::field_wrap(
                t_en(lang, "配置 JSON", "Configuration JSON"),
                &pal,
                self.textarea_widget(
                    "import:json",
                    "",
                    "{\n  \"schema\": \"faro-bots-v1\",\n  \"bots\": [...]\n}",
                    10,
                    window,
                    cx,
                ),
            ))
            .child(
                ui::checkbox_control(
                    "import-overwrite",
                    overwrite,
                    &pal,
                    t_en(
                        lang,
                        "同名 ID 时覆盖已有 Bot（不勾选则自动重命名）",
                        "Overwrite existing Bots with the same ID",
                    ),
                )
                .on_click(cx.listener(move |this, _ev, _window, cx| {
                    if let Some(m) = this.import_modal.as_mut() {
                        m.overwrite = !overwrite;
                    }
                    cx.notify();
                })),
            );

        if !state.error.is_empty() {
            body = body.child(
                div()
                    .p(px(10.))
                    .rounded(px(8.))
                    .bg(pal.crit_tint)
                    .text_size(px(12.5))
                    .text_color(pal.crit)
                    .child(state.error.clone()),
            );
        }

        let footer = div()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(8.))
            .px(px(22.))
            .py(px(14.))
            .border_t_1()
            .border_color(pal.hairline)
            .child(
                ui::button(
                    "import-cancel",
                    t(lang, "取消"),
                    &pal,
                    ui::BtnKind::Normal,
                    state.pending,
                )
                .on_click(cx.listener(|this, _ev, _window, cx| {
                    this.close_import_bots_modal(cx);
                })),
            )
            .child(
                ui::button(
                    "import-submit",
                    if state.pending {
                        t_en(lang, "导入中…", "Importing…")
                    } else {
                        t_en(lang, "导入配置", "Import")
                    },
                    &pal,
                    ui::BtnKind::Primary,
                    state.pending,
                )
                .on_click(cx.listener(|this, _ev, _window, cx| {
                    this.submit_import_bots(cx);
                })),
            );

        let sheet = div()
            .id("import-bots-sheet")
            .w(px(sheet_w))
            .rounded(px(20.))
            .border_1()
            .border_color(pal.sheet_border)
            .bg(pal.sheet_bg)
            .shadow_lg()
            .flex()
            .flex_col()
            .overflow_hidden()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _window, cx| {
                cx.stop_propagation();
            })
            .child(header)
            .child(body.overflow_y_scrollbar().id("import-bots-body"))
            .child(footer);

        Some(
            div()
                .absolute()
                .inset_0()
                .bg(pal.backdrop_bg)
                .flex()
                .items_center()
                .justify_center()
                .child(ui::animate_modal_card("modal-anim-import", sheet.into_any_element()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _window, cx| {
                        this.close_import_bots_modal(cx);
                    }),
                )
                .into_any_element(),
        )
    }

    pub fn render_history_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.history_modal_open {
            return None;
        }
        let bot_id = self.history_selected_bot.clone()?;
        let bot = self.bots.iter().find(|b| b.id == bot_id)?.clone();
        let pal = *theme::palette(self.theme);
        let lang = self.language;
        let records: Vec<RunEntry> = self
            .entries
            .iter()
            .filter(|e| e.bot_id == bot_id)
            .cloned()
            .collect();
        let current = self.current_run_for(&bot).map(|r| r.id);
        let vw = window.viewport_size().width.as_f32();
        let vh = window.viewport_size().height.as_f32();
        let w = 850.0_f32.min(vw * 0.94);
        let max_sheet_h = (vh * 0.88).max(320.0);
        let sheet_h = history_sheet_height(records.len(), vh);
        let rows = render_run_rows(
            self,
            &records,
            RunRowsSection::History,
            current,
            &pal,
            cx,
        );
        let bid = bot.id.clone();
        let sheet = div()
            .id("history-sheet")
            .w(px(w))
            .h(px(sheet_h))
            .max_h(px(max_sheet_h))
            .rounded(px(20.))
            .border_1()
            .border_color(pal.sheet_border)
            .bg(pal.sheet_bg)
            .shadow_lg()
            .flex()
            .flex_col()
            .overflow_hidden()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _window, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .px(px(22.))
                    .pt(px(16.))
                    .pb(px(12.))
                    .border_b_1()
                    .border_color(pal.hairline)
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.ink)
                            .child(format!("{} · {}", t(lang, "运行历史"), records.len())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                ui::button(
                                    "history-latest",
                                    t_en(lang, "返回最新", "Latest"),
                                    &pal,
                                    ui::BtnKind::Ghost,
                                    false,
                                )
                                .on_click(cx.listener(move |this, _ev, _window, cx| {
                                    this.history_modal_open = false;
                                    this.show_bot(&bid, None, cx);
                                })),
                            )
                            .child(
                                ui::icon_button(
                                    "history-close",
                                    "x",
                                    16.,
                                    &pal,
                                    Some(pal.ink_secondary),
                                )
                                .on_click(cx.listener(|this, _ev, _window, cx| {
                                    this.history_modal_open = false;
                                    cx.notify();
                                })),
                            ),
                    ),
            )
            .child(
                div()
                    .id("history-body")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .overflow_hidden()
                    .px(px(12.))
                    .pt(px(10.))
                    .pb(px(12.))
                    .child(rows),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .bg(pal.backdrop_bg)
                .flex()
                .items_center()
                .justify_center()
                .child(ui::animate_modal_card("modal-anim-history", sheet.into_any_element()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _window, cx| {
                        this.history_modal_open = false;
                        cx.notify();
                    }),
                )
                .into_any_element(),
        )
    }
}

fn history_sheet_height(record_count: usize, viewport_height: f32) -> f32 {
    let max_h = (viewport_height * 0.88).max(320.0);
    let desired = if record_count == 0 {
        260.0
    } else {
        (record_count as f32 * 104.0) + 96.0
    };
    desired.clamp(260.0, max_h)
}

fn self_opt(
    value: &str,
    label: String,
    cb: impl Fn(&mut AppState, &mut Context<AppState>) + 'static,
) -> crate::state::DropdownOption {
    crate::state::DropdownOption {
        value: value.to_string(),
        label,
        on_select: std::rc::Rc::new(cb),
    }
}

pub fn execution_fields_ui(
    app: &mut AppState,
    prefix: &str,
    execution: &Execution,
    window: &mut Window,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let pal = *theme::palette(app.theme);
    let lang = app.language;
    let env_text = execution
        .env
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("\n");
    let retries = app
        .exec_edits
        .get(prefix)
        .and_then(|e| e.retries)
        .unwrap_or(execution.retries);
    let no_timeout = app
        .exec_edits
        .get(prefix)
        .and_then(|e| e.no_timeout)
        .unwrap_or(execution.no_timeout);
    let lang_c = lang;
    let prefix_owned = prefix.to_string();
    let prefix_for_timeout = prefix.to_string();
    let retries_label = if retries == 0 {
        t_en(lang, "关闭", "Off")
    } else if lang == UiLanguage::En {
        format!("Retry {retries} time{}", if retries > 1 { "s" } else { "" })
    } else {
        format!("重试 {retries} 次")
    };
    let retries_control = app.select_control(
        SharedString::from(format!("{prefix}:retries_ctl")),
        retries_label,
        move || {
            let prefix_cb = prefix_owned.clone();
            (0..=3u8)
                .map(|n| {
                    let label = if n == 0 {
                        t_en(lang_c, "关闭", "Off")
                    } else if lang_c == UiLanguage::En {
                        format!("Retry {n} time{}", if n > 1 { "s" } else { "" })
                    } else {
                        format!("重试 {n} 次")
                    };
                    let key = prefix_cb.clone();
                    crate::state::DropdownOption {
                        value: n.to_string(),
                        label,
                        on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                            this.exec_edits.entry(key.clone()).or_default().retries = Some(n);
                            cx.notify();
                        }),
                    }
                })
                .collect()
        },
        cx,
    );

    let cwd = app.input_widget(
        &format!("{prefix}:cwd"),
        &execution.cwd,
        &t_en(lang, "默认使用 Bot 运行目录", "Defaults to Bot run directory"),
        false,
        36.,
        window,
        cx,
    );
    let output_dir = app.input_widget(
        &format!("{prefix}:output"),
        &execution.output_dir,
        &t_en(lang, "绝对路径", "Absolute path"),
        false,
        36.,
        window,
        cx,
    );
    let env = app.textarea_widget(
        &format!("{prefix}:env"),
        &env_text,
        &t_en(
            lang,
            "每行一个 KEY=value（支持 ${VAR} 与 op:// 引用）",
            "One KEY=value per line (${VAR} and op:// supported)",
        ),
        3,
        window,
        cx,
    );
    let timeout = app.input_widget(
        &format!("{prefix}:timeout"),
        &execution.timeout.to_string(),
        "0",
        false,
        36.,
        window,
        cx,
    );

    div()
        .flex()
        .flex_col()
        .gap(px(0.))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(pal.ink_muted)
                .mb(px(8.))
                .child(t_en(lang, "运行环境", "Execution environment")),
        )
        .child(ui::field_wrap(
            t_en(lang, "工作目录", "Working directory"),
            &pal,
            cwd,
        ))
        .child(ui::field_wrap(
            t_en(lang, "输出目录（可选）", "Output directory (optional)"),
            &pal,
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(output_dir)
                .child(ui::hint_text(
                    t_en(
                        lang,
                        "每次另存一份 JSON，脚本可读取 FARO_OUTPUT_DIR。导出文件不随历史清理。",
                        "Saves a JSON copy per run; scripts can read FARO_OUTPUT_DIR. Exported files are not pruned.",
                    ),
                    &pal,
                )),
        ))
        .child(ui::field_wrap(
            t_en(lang, "环境变量", "Environment variables"),
            &pal,
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(env)
                .child(ui::hint_text(
                    t_en(
                        lang,
                        "仅在启动子进程时内存注入，不写入 .env 文件。可用 ${VAR} 读取宿主机变量或 op:// 调用 1Password CLI 动态注入密钥；输出自动脱敏。",
                        "Injected into child processes in memory only (no .env on disk). Use ${VAR} or op:// for dynamic secrets; outputs are redacted.",
                    ),
                    &pal,
                )),
        ))
        .child(ui::field_wrap(
            t_en(lang, "执行超时", "Execution timeout"),
            &pal,
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(pal.ink)
                                        .child(t_en(lang, "不限制超时", "No timeout limit")),
                                )
                                .child(ui::hint_text(
                                    t_en(
                                        lang,
                                        "适合耗时较长的 AI 编译、开发与打包任务（运行中仍可随时手动停止）。",
                                        "For long-running AI builds, coding, or packaging tasks (you can still stop manually anytime).",
                                    ),
                                    &pal,
                                )),
                        )
                        .child(
                            ui::switch_control(
                                SharedString::from(format!("{prefix}:no-timeout")),
                                no_timeout,
                                &pal,
                            )
                            .on_click(cx.listener(move |this, _ev, _window, cx| {
                                this.exec_edits
                                    .entry(prefix_for_timeout.clone())
                                    .or_default()
                                    .no_timeout = Some(!no_timeout);
                                cx.notify();
                            })),
                        ),
                )
                .when(!no_timeout, |this| {
                    this.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(timeout)
                            .child(ui::hint_text(
                                t_en(
                                    lang,
                                    "超时秒数：0 表示使用默认值（AI 300 秒 / 脚本 120 秒），上限 86400 秒（24 小时）。",
                                    "Timeout in seconds: 0 = default (AI 300s / script 120s), up to 86400s (24h).",
                                ),
                                &pal,
                            )),
                    )
                }),
        ))
        .child(ui::field_wrap(
            t_en(lang, "失败自动重试", "Auto-retry on failure"),
            &pal,
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(retries_control)
                .child(ui::hint_text(
                    t_en(
                        lang,
                        "重试可能重复写入或计费。仅为可安全重复执行的任务开启。",
                        "Retries may repeat side effects or incur charges. Enable only for idempotent tasks.",
                    ),
                    &pal,
                )),
        ))
        .into_any_element()
}

pub fn script_command_for_dropped_file(path: &std::path::Path) -> (String, String, String) {
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("script-bot")
        .to_string();
    let path_str = path.to_string_lossy().into_owned();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let (command, args) = match ext.as_str() {
        "sh" | "bash" => ("bash".to_string(), path_str),
        "zsh" => ("zsh".to_string(), path_str),
        "py" => ("python3".to_string(), path_str),
        "js" | "mjs" | "cjs" => ("node".to_string(), path_str),
        "ts" | "mts" => ("npx".to_string(), format!("tsx\n{path_str}")),
        _ => (path_str, String::new()),
    };
    (name, command, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_command_for_dropped_file_maps_common_extensions() {
        assert_eq!(
            script_command_for_dropped_file(std::path::Path::new("/tmp/check_disk.sh")),
            (
                "check_disk".to_string(),
                "bash".to_string(),
                "/tmp/check_disk.sh".to_string()
            )
        );
        assert_eq!(
            script_command_for_dropped_file(std::path::Path::new("/tmp/audit.py")),
            (
                "audit".to_string(),
                "python3".to_string(),
                "/tmp/audit.py".to_string()
            )
        );
        assert_eq!(
            script_command_for_dropped_file(std::path::Path::new("/usr/local/bin/mytool")),
            (
                "mytool".to_string(),
                "/usr/local/bin/mytool".to_string(),
                String::new()
            )
        );
    }

    #[test]
    fn history_sheet_height_provides_concrete_bounds_for_virtual_list() {
        assert_eq!(history_sheet_height(0, 900.0), 260.0);
        assert_eq!(history_sheet_height(3, 900.0), 408.0);
        assert_eq!(history_sheet_height(50, 900.0), 792.0);
    }
}

