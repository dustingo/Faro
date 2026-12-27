use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    div, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::ScrollableElement;
use serde_json::{json, Value};

use crate::bot_fields::{parse_arguments_text, parse_env_text};
use crate::bridge::CreateBotRequest;
use crate::i18n::{t, t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::state::{AppState, BotUpdateContext, DropdownOption, ModelPickerTarget};
use crate::theme::{self, Palette};
use crate::ui;
use crate::views::inbox::{render_run_rows, RunRowsSection};

fn dd_opt(v: &str, label: String, cb: impl Fn(&mut AppState, &mut Context<AppState>) + 'static) -> DropdownOption {
    DropdownOption { value: v.into(), label, on_select: Rc::new(cb) }
}
fn json_str_arr(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}
fn modal_backdrop(id: &'static str, sheet: gpui::Stateful<gpui::Div>, pal: &Palette, reduced_motion: bool, on_close: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut gpui::App) + 'static) -> AnyElement {
    div().absolute().inset_0().bg(pal.backdrop_bg).flex().items_center().justify_center()
        .child(ui::animate_modal_card(id, sheet.into_any_element(), reduced_motion))
        .on_mouse_down(MouseButton::Left, on_close)
        .into_any_element()
}
fn modal_header(title: impl Into<SharedString>, close_id: &'static str, pal: &Palette, extra: Option<AnyElement>, on_close: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static) -> gpui::Div {
    ui::row_between(8.).px(px(22.)).pt(px(18.)).pb(px(12.)).border_b_1().border_color(pal.hairline)
        .child(div().text_size(px(19.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(title.into()))
        .child(ui::hstack(8.).when_some(extra, |el, x| el.child(x))
            .child(ui::icon_button(close_id, "x", 16., pal, Some(pal.ink_secondary)).on_click(on_close)))
}

impl AppState {
    pub fn open_create_bot_modal_request(&mut self, cx: &mut Context<Self>) {
        self.ensure_agent_clis_loaded();
        self.inspector_collapsed = true;
        self.exec_edits.remove("create:exec");
        self.remove_inputs_with_prefix("create:");
        self.create_draft = Some(CreateDraft::new_empty());
        cx.notify();
    }

    pub fn open_create_script_bot_from_path(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        let (name, command, args) = script_command_for_dropped_file(path);
        self.ensure_agent_clis_loaded();
        self.inspector_collapsed = true;
        self.exec_edits.remove("create:exec");
        self.remove_inputs_with_prefix("create:");
        let mut draft = CreateDraft::new_empty();
        draft.mode = CreateMode::Script; draft.name = name; draft.command = command; draft.args = args;
        self.create_draft = Some(draft);
        cx.notify();
    }

    pub fn edit_task_or_inspector(&mut self, bot: &BotRecord, cx: &mut Context<Self>) {
        let spec = spec_of(bot);
        let src = spec.sources.first();
        let ai = src.is_some_and(|s| s.adapter == "agent" && s.params.get("bridge_script").and_then(Value::as_str).is_none_or(str::is_empty));
        let script = src.is_some_and(|s| s.adapter == "cli" && s.params.get("script_command").and_then(Value::as_str).is_some());
        if spec.sources.len() != 1 || !(ai || script) || (ai && bot.config.agent_runtime.is_none() && bot.config.inherit_agent_runtime) {
            self.open_bot_inspector(&bot.id, cx); return;
        }
        self.ensure_agent_clis_loaded();
        self.inspector_collapsed = true;
        let params = &spec.sources[0].params;
        let draft = self.task_drafts.get(&bot.id).cloned().unwrap_or_else(|| CreateDraft {
            editing: Some(bot.id.clone()), execution: bot.config.execution.clone(), advanced: false,
            original_params: Some(params.clone()), name: bot.name.clone(),
            mode: if ai { CreateMode::Ai } else { CreateMode::Script },
            instruction: params.get("instruction").and_then(Value::as_str).unwrap_or("").into(),
            command: params.get("script_command").and_then(Value::as_str).unwrap_or("").into(),
            args: json_str_arr(params.get("script_args")).join("\n"),
            runtime: bot.config.agent_runtime.as_ref().map(LocalModel::from_config),
            daily: false, custom_schedule: false, time: "09:00".into(), pending: false, error: String::new(),
        });
        self.exec_edits.remove("create:exec");
        self.remove_inputs_with_prefix("create:");
        self.create_draft = Some(draft);
        cx.notify();
    }

    pub fn sync_create_draft_fields(&mut self, cx: &mut Context<Self>) {
        let get = |s: &Self, k: &str| s.inputs.contains_key(k).then(|| s.input_value(k, cx));
        let (n, i, c, a, tm) = (get(self, "create:name"), get(self, "create:instruction"), get(self, "create:command"), get(self, "create:args"), get(self, "create:time"));
        if let Some(d) = self.create_draft.as_mut() {
            if let Some(v) = n { d.name = v; }
            if let Some(v) = i { d.instruction = v; }
            if let Some(v) = c { d.command = v; }
            if let Some(v) = a { d.args = v; }
            if let Some(v) = tm { d.time = v; }
        }
    }

    pub fn collect_execution(&self, prefix: &str, base: &Execution, validate: bool, cx: &gpui::App) -> Result<Execution, String> {
        let cwd_key = format!("{prefix}:cwd");
        if !self.inputs.contains_key(&cwd_key) { return Ok(base.clone()); }
        let env = parse_env_text(&self.input_value(&format!("{prefix}:env"), cx), validate)?;
        let ed = self.exec_edits.get(prefix);
        let tk = format!("{prefix}:timeout");
        let execution = Execution {
            cwd: self.input_value(&cwd_key, cx).trim().into(),
            output_dir: self.input_value(&format!("{prefix}:output"), cx).trim().into(),
            env,
            timeout: if self.inputs.contains_key(&tk) { self.input_value(&tk, cx).trim().parse().unwrap_or(0) } else { base.timeout },
            no_timeout: ed.and_then(|e| e.no_timeout).unwrap_or(base.no_timeout),
            retries: ed.and_then(|e| e.retries).unwrap_or(base.retries),
        };
        if validate { execution.validate().map_err(|e| format!("{e:#}"))?; }
        Ok(execution)
    }

    pub fn close_create_bot(&mut self, cx: &mut Context<Self>) { self.close_create_bot_inner(true, cx); }

    fn close_create_bot_inner(&mut self, save_draft: bool, cx: &mut Context<Self>) {
        if self.create_draft.as_ref().is_none_or(|d| d.pending) { return; }
        if save_draft {
            self.sync_create_draft_fields(cx);
            if let Some(draft) = self.create_draft.clone() {
                if let Some(editing) = draft.editing.clone() {
                    let existing = self.bots.iter().find(|b| b.id == editing);
                    let params = existing.and_then(|b| spec_of(b).sources.into_iter().next()).map(|s| s.params);
                    let dirty = existing.is_none_or(|b| {
                        let p = params.as_ref();
                        draft.name != b.name
                            || draft.instruction != p.and_then(|v| v.get("instruction")).and_then(Value::as_str).unwrap_or("")
                            || draft.command != p.and_then(|v| v.get("script_command")).and_then(Value::as_str).unwrap_or("")
                            || draft.args != json_str_arr(p.and_then(|v| v.get("script_args"))).join("\n")
                            || serde_json::to_string(&draft.execution).ok() != serde_json::to_string(&b.config.execution).ok()
                            || draft.runtime.as_ref().map(|r| &r.cli_id) != b.config.agent_runtime.as_ref().map(|r| &r.cli_id)
                            || draft.runtime.as_ref().map(|r| &r.model) != b.config.agent_runtime.as_ref().map(|r| &r.model)
                    });
                    if dirty { let mut s = draft; s.error.clear(); self.task_drafts.insert(editing, s); }
                    else { self.task_drafts.remove(&editing); }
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
        let Some(draft) = self.create_draft.clone().filter(|d| d.mode == CreateMode::Script && d.editing.is_none()) else { return };
        if !draft.command.trim().is_empty() || !draft.args.trim().is_empty() {
            self.toast(t_en(self.language, "请先清空命令与参数，再填入示例", "Clear command and arguments before filling the example")); return;
        }
        for (k, v) in [("create:name", if draft.name.trim().is_empty() { "第一次运行" } else { &draft.name }), ("create:command", "/usr/bin/printf"), ("create:args", "Hello from Faro")] {
            if let Some(input) = self.input_ref(k) { input.set_value(v, window, cx); }
        }
        self.sync_create_draft_fields(cx); cx.notify();
    }

    pub fn create_bot_from_draft(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.create_draft.as_ref().is_none_or(|d| d.pending) { return; }
        self.sync_create_draft_fields(cx);
        let Some(mut draft) = self.create_draft.clone() else { return };
        let (lang, name) = (self.language, draft.name.trim().to_string());
        let time_valid = draft.time.split_once(':').is_some_and(|(h, m)| {
            h.len() == 2 && m.len() == 2 && h.parse::<u32>().is_ok_and(|v| v <= 23) && m.parse::<u32>().is_ok_and(|v| v <= 59)
        });
        let error = if name.is_empty() { t(lang, "请填写 Bot 名称") }
            else if draft.mode == CreateMode::Ai && draft.instruction.trim().is_empty() { t(lang, "请填写任务指令") }
            else if draft.mode == CreateMode::Ai && draft.runtime.is_none() { t_en(lang, "请选择本机 CLI 和模型", "Select a local CLI and model") }
            else if draft.mode == CreateMode::Script && draft.command.trim().is_empty() { t_en(lang, "请填写命令或脚本路径", "Enter a command or script path") }
            else if draft.daily && !time_valid { t_en(lang, "请填写有效的运行时间", "Enter a valid run time") }
            else { String::new() };
        if !error.is_empty() { if let Some(d) = self.create_draft.as_mut() { d.error = error; } cx.notify(); return; }
        let execution = match self.collect_execution("create:exec", &draft.execution, true, cx) {
            Ok(e) => e, Err(err) => { if let Some(d) = self.create_draft.as_mut() { d.error = err; } cx.notify(); return; }
        };
        draft.execution = execution.clone();

        if let Some(editing) = draft.editing.clone() {
            let Some(old) = self.bots.iter().find(|b| b.id == editing).cloned() else { self.toast(t_en(lang, "Bot 已不存在", "Bot no longer exists")); return; };
            let mut spec = spec_of(&old);
            let stale = spec.sources.first().is_none_or(|s| draft.original_params.as_ref() != Some(&s.params));
            if stale {
                if let Some(d) = self.create_draft.as_mut() { d.error = t_en(lang, "任务配置已变化，请放弃旧草稿并重新编辑", "Task configuration changed; discard the draft and edit again"); }
                cx.notify(); return;
            }
            let src = &mut spec.sources[0];
            let mut config = old.config.clone(); config.execution = execution;
            if draft.mode == CreateMode::Ai {
                if let Some(obj) = src.params.as_object_mut() { obj.insert("instruction".into(), Value::String(draft.instruction.trim().into())); }
                if let Some(rt) = draft.runtime.as_ref() { config.agent_runtime = Some(rt.to_resolved()); }
                config.inherit_agent_runtime = false; config.agent_runtime_id.clear();
            } else if let Some(obj) = src.params.as_object_mut() {
                let oa = json_str_arr(draft.original_params.as_ref().and_then(|p| p.get("script_args")));
                let parsed = parse_arguments_text(&draft.args, Some(&oa), Some(&oa.join("\n")), Some(draft.command.trim()));
                obj.insert("script_command".into(), Value::String(draft.command.trim().into()));
                obj.insert("script_args".into(), json!(parsed));
            }
            if let Some(d) = self.create_draft.as_mut() { d.pending = true; d.error.clear(); }
            self.pending_bot_update = Some(BotUpdateContext::CreateEditSave);
            self.bridge.update_bot(CreateBotRequest { id: old.id, name, description: old.description, bot_type: old.bot_type, enabled: old.enabled, config, spec: Some(spec) });
            cx.notify(); return;
        }

        let ai = draft.mode == CreateMode::Ai;
        let adapter = if ai { "agent" } else { "cli" };
        let interval = if ai { 86400 } else { 3600 };
        let existing_avatars: Vec<&str> = self.bots.iter().map(|b| b.config.avatar.as_str()).collect();
        let default_avatar = crate::avatars::next_default_avatar_id(&existing_avatars).to_string();
        let mut config = BotConfig {
            execution,
            params: if ai { json!({ "instruction": "" }) } else { json!({ "script_command": "", "script_args": [], "max_output_chars": 20000 }) },
            avatar: default_avatar,
            inherit_agent_runtime: false, notify_enabled: false, notify_channels: vec!["file".into()], ..Default::default()
        };
        let mut spec = empty_spec();
        let params = if ai {
            config.agent_runtime = draft.runtime.as_ref().map(|r| r.to_resolved());
            if let Some(r) = spec.routes.first_mut() { r.mode = "always".into(); r.dedupe = "none".into(); }
            json!({ "instruction": draft.instruction.trim() })
        } else {
            json!({ "script_command": draft.command.trim(), "script_args": parse_arguments_text(&draft.args, None, None, Some(draft.command.trim())) })
        };
        spec.sources = vec![SourceSpec { id: adapter.into(), adapter: adapter.into(), target: String::new(), enabled: true, every_seconds: interval, window_seconds: interval, auth_ref: String::new(), params }];
        if let Some(d) = self.create_draft.as_mut() { d.pending = true; d.error.clear(); d.execution = config.execution.clone(); }
        self.bridge.create_bot(CreateBotRequest { id: String::new(), name, description: String::new(), bot_type: if ai { "agent_task" } else { "cli_task" }.into(), enabled: true, config, spec: Some(spec) });
        cx.notify();
    }

    pub fn render_create_bot_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let draft = self.create_draft.clone()?;
        let (pal, lang, vp) = (*theme::palette(self.theme), self.language, window.viewport_size());
        let (sheet_w, max_body_h) = (560.0_f32.min(vp.width.as_f32() * 0.92), (vp.height.as_f32() - 172.0).max(220.0));
        let ai_btn = draft.editing.is_none().then(|| ui::button("create-with-ai", t_en(lang, "用 AI 创建", "Build with AI"), &pal, ui::BtnKind::Ghost, false)
            .h(px(30.)).px(px(10.)).child(icons::icon("spark", 14., pal.sky))
            .on_click(cx.listener(|this, _, _, cx| { this.close_create_bot_inner(false, cx); this.open_bot_builder(cx); })).into_any_element());
        let header = modal_header(if draft.editing.is_some() { t_en(lang, "编辑 Bot", "Edit Bot") } else { t(lang, "新建 Bot") },
            "create-close", &pal, ai_btn, cx.listener(|this, _, _, cx| this.close_create_bot(cx)));

        let mut body = ui::vstack(0.).flex_1().min_h(px(0.)).max_h(px(max_body_h)).px(px(22.)).py(px(16.));
        if draft.editing.is_none() {
            let mut strip = ui::hstack(2.).p(px(3.)).rounded(px(12.)).bg(pal.pill_bg).mb(px(14.));
            for (mode, label, ic) in [(CreateMode::Ai, t(lang, "AI 任务"), "spark"), (CreateMode::Script, t(lang, "脚本任务"), "activity")] {
                let active = draft.mode == mode;
                strip = strip.child(div().id(if mode == CreateMode::Ai { "mode-ai" } else { "mode-script" }).flex_1().h(px(34.))
                    .rounded(px(9.)).flex().items_center().justify_center().gap(px(6.)).cursor_pointer()
                    .bg(if active { pal.panel_bg } else { theme::clear() }).text_size(px(13.))
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(if active { pal.ink } else { pal.ink_secondary })
                    .child(icons::icon(ic, 16., if active { pal.ink } else { pal.ink_secondary })).child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sync_create_draft_fields(cx);
                        if let Some(d) = this.create_draft.as_mut() { if d.mode != mode { d.mode = mode; d.error.clear(); } }
                        cx.notify();
                    })));
            }
            body = body.child(strip);
        }

        let name_ph = if draft.mode == CreateMode::Script { t_en(lang, "例如 备份检查", "e.g. Backup check") } else { t_en(lang, "例如 每日早报", "e.g. Daily briefing") };
        body = body.child(ui::field_wrap(t(lang, "名称"), &pal, self.input_widget("create:name", &draft.name, &name_ph, false, 38., window, cx)));
        match draft.mode {
            CreateMode::Ai => {
                body = body.child(ui::field_wrap(t(lang, "任务指令"), &pal, self.textarea_widget("create:instruction", &draft.instruction, &t_en(lang, "希望 AI 每次运行时做什么？", "What should the AI do on each run?"), 4, window, cx)))
                    .child(crate::views::model_picker::model_selector_field(self, "create-agent", ModelPickerTarget::CreateAgent, draft.runtime.as_ref(), window, cx));
            }
            CreateMode::Script => {
                let mut cmd = ui::field_wrap(t_en(lang, "命令或可执行脚本", "Command or executable script"), &pal, self.input_widget("create:command", &draft.command, "/path/to/check-backup.sh", false, 38., window, cx));
                if draft.editing.is_none() && cfg!(target_os = "macos") {
                    cmd = cmd.child(ui::button("try-echo", t_en(lang, "填入本机示例 · 仅输出文字", "Fill local example · text only"), &pal, ui::BtnKind::Ghost, false).h(px(28.)).px(px(8.))
                        .on_click(cx.listener(|this, _, w, cx| this.try_echo_fill(w, cx))));
                }
                body = body.child(cmd).child(ui::field_wrap(t_en(lang, "参数（可选，每行一个）", "Arguments (optional, one per line)"), &pal, self.textarea_widget("create:args", &draft.args, "", 2, window, cx)));
            }
        }

        if let Some(editing) = draft.editing.clone() {
            let lbl = bot_schedule_label(lang, &self.schedules, &editing);
            body = body.child(ui::field_wrap(t(lang, "运行时间"), &pal,
                div().id("edit-task-schedule").w_full().px(px(10.)).py(px(9.)).rounded(px(7.)).border_1().border_color(pal.hairline_strong)
                    .bg(pal.canvas_bg).flex().items_center().justify_between().cursor_pointer().text_size(px(13.)).text_color(pal.ink)
                    .child(lbl).child(icons::icon("chevronRight", 16., pal.ink_muted))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.close_create_bot(cx);
                        let stored = this.task_drafts.contains_key(&editing);
                        this.open_bot_schedule(&editing, cx);
                        if stored { this.toast(t_en(this.language, "已暂存修改，返回编辑 Bot 后可继续保存", "Draft saved; return to Edit Bot to continue")); }
                    }))));
        } else {
            let cur = if draft.daily { t(lang, "每天定时") } else if draft.custom_schedule { t_en(lang, "创建后设置其他计划…", "Configure other schedule after creating…") } else { t(lang, "手动运行") };
            let sel = self.select_control("create:schedule", cur, move || vec![
                dd_opt("manual", t(lang, "手动运行"), |this, cx| { if let Some(d) = this.create_draft.as_mut() { d.daily = false; d.custom_schedule = false; } cx.notify(); }),
                dd_opt("daily", t(lang, "每天定时"), |this, cx| { if let Some(d) = this.create_draft.as_mut() { d.daily = true; d.custom_schedule = false; } cx.notify(); }),
                dd_opt("custom", t_en(lang, "创建后设置其他计划…", "Configure other schedule after creating…"), |this, cx| { if let Some(d) = this.create_draft.as_mut() { d.daily = false; d.custom_schedule = true; } cx.notify(); }),
            ], cx);
            body = body.child(ui::field_wrap(t(lang, "运行方式"), &pal, sel));
            if draft.daily {
                let tz = faro_core::config::local_tz_label();
                body = body.child(ui::field_wrap(if lang == UiLanguage::En { format!("Time (Local, {tz})") } else { format!("时间（本地时间 {tz}）") }, &pal,
                    self.input_widget("create:time", &draft.time, "09:00", false, 38., window, cx)));
            }
        }

        body = body.child(ui::hstack(6.).id("create-advanced-toggle").py(px(6.)).cursor_pointer().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(pal.ink_muted)
            .child(icons::icon(if draft.advanced { "chevronDown" } else { "chevronRight" }, 13., pal.ink_muted)).child(t(lang, "高级设置"))
            .on_click(cx.listener(|this, _, _, cx| { this.sync_create_draft_fields(cx); if let Some(d) = this.create_draft.as_mut() { d.advanced = !d.advanced; } cx.notify(); })));
        if draft.advanced { body = body.child(execution_fields_ui(self, "create:exec", &draft.execution, window, cx)); }

        let mut btns = ui::hstack(8.);
        if draft.editing.is_some() {
            btns = btns.child(ui::button("discard-task", t_en(lang, "放弃草稿", "Discard draft"), &pal, ui::BtnKind::Ghost, draft.pending)
                .on_click(cx.listener(|this, _, _, cx| { if let Some(ed) = this.create_draft.as_ref().and_then(|d| d.editing.clone()) { this.task_drafts.remove(&ed); this.close_create_bot_inner(false, cx); } })));
        }
        btns = btns.child(ui::button("cancel-create", t(lang, "取消"), &pal, ui::BtnKind::Ghost, draft.pending).min_h(px(38.)).px(px(18.)).rounded(px(13.))
            .on_click(cx.listener(|this, _, _, cx| this.close_create_bot(cx))))
            .child(ui::button("confirm-create", if draft.pending { t_en(lang, "保存中…", "Saving…") } else if draft.editing.is_some() { t(lang, "保存") } else { t(lang, "创建 Bot") }, &pal, ui::BtnKind::Primary, draft.pending)
                .min_h(px(38.)).px(px(18.)).rounded(px(13.)).on_click(cx.listener(|this, _, w, cx| this.create_bot_from_draft(w, cx))));

        let sheet = div().id("create-sheet").w(px(sheet_w)).max_h(px(vp.height.as_f32() - 32.0)).rounded(px(20.))
            .border_1().border_color(pal.sheet_border).bg(pal.sheet_bg).shadow_lg().flex().flex_col().overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(header).child(body.overflow_y_scrollbar().id("create-modal-body"))
            .when(!draft.error.is_empty(), |el| el.child(div().px(px(22.)).pb(px(4.)).text_size(px(13.)).text_color(pal.crit).child(draft.error.clone())))
            .child(ui::hstack(8.).justify_end().px(px(22.)).pt(px(12.)).pb(px(16.)).border_t_1().border_color(pal.hairline).child(btns));

        Some(div().absolute().inset_0().bg(pal.backdrop_bg).flex().items_center().justify_center().occlude()
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| this.handle_drag_mouse_move(ev, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.finish_active_drag(cx)))
            .child(ui::animate_modal_card("modal-anim-create", sheet.into_any_element(), self.reduced_motion))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| if this.create_draft.as_ref().is_none_or(|d| !d.pending) { this.close_create_bot(cx); }))
            .into_any_element())
    }

    pub fn render_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.context_menu.clone()?;
        let (pal, vp) = (*theme::palette(self.theme), window.viewport_size());
        let x = menu.x.clamp(8.0, (vp.width.as_f32() - 292.0).max(8.0));
        let y = menu.y.clamp(8.0, (vp.height.as_f32() - (menu.items.len() as f32 * 34.0 + 78.0)).max(8.0));
        let mut panel = ui::vstack(0.).absolute().left(px(x)).top(px(y)).min_w(px(216.)).max_w(px(280.)).p(px(6.))
            .rounded(px(13.)).border_1().border_color(pal.sheet_border).bg(pal.sheet_elevated).shadow_lg().occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(ui::vstack(0.).px(px(8.)).pt(px(6.)).pb(px(8.)).mb(px(4.)).border_b_1().border_color(pal.hairline)
                .child(div().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(menu.header_title))
                .when(!menu.header_sub.is_empty(), |el| el.child(div().mt(px(2.)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(13.)).text_color(pal.ink_muted).child(menu.header_sub))));
        for (idx, item) in menu.items.into_iter().enumerate() {
            if item.divider { panel = panel.child(div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(pal.hairline)); continue; }
            let (fg, hbg) = if item.danger { (pal.crit, pal.crit_tint) } else { (pal.ink, pal.hover_bg) };
            let el = div().id(SharedString::from(format!("ctx-item-{idx}"))).w_full().px(px(9.)).py(px(7.)).rounded(px(6.))
                .flex().items_center().gap(px(8.)).text_size(px(13.)).text_color(fg)
                .child(icons::icon(item.icon, 14., fg)).child(item.label);
            panel = panel.child(if item.disabled { el.opacity(0.38) } else {
                let action = item.action;
                el.cursor_pointer().hover(move |s| s.bg(hbg)).on_click(cx.listener(move |this, _, w, cx| {
                    this.context_menu = None; this.handle_context_action(action.clone(), w, cx);
                }))
            });
        }
        Some(div().absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| { this.context_menu = None; cx.notify(); })).child(panel).into_any_element())
    }

    pub fn render_confirm_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.confirm_dialog.clone()?;
        let (pal, lang) = (*theme::palette(self.theme), self.language);
        let sheet = div().id("confirm-sheet").w(px(400.0_f32.min(window.viewport_size().width.as_f32() * 0.90)))
            .rounded(px(20.)).border_1().border_color(pal.sheet_border).bg(pal.sheet_bg).shadow_lg()
            .flex().flex_col().overflow_hidden().occlude().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(modal_header(dialog.title, "confirm-x", &pal, None, cx.listener(|this, _, _, cx| { this.confirm_dialog = None; cx.notify(); })))
            .child(div().px(px(22.)).pt(px(16.)).pb(px(18.)).text_size(px(13.)).line_height(px(21.)).text_color(pal.ink_secondary).child(dialog.message))
            .child(ui::hstack(8.).justify_end().px(px(22.)).pt(px(14.)).pb(px(18.)).border_t_1().border_color(pal.hairline)
                .child(ui::button("confirm-cancel", t(lang, "取消"), &pal, ui::BtnKind::Ghost, false).min_h(px(38.)).px(px(18.)).rounded(px(13.))
                    .on_click(cx.listener(|this, _, _, cx| { this.confirm_dialog = None; cx.notify(); })))
                .child(ui::button("confirm-ok", dialog.confirm_label, &pal, if dialog.danger { ui::BtnKind::Danger } else { ui::BtnKind::Primary }, false).min_h(px(38.)).px(px(18.)).rounded(px(13.))
                    .on_click(cx.listener(|this, _, w, cx| this.confirm_ok(w, cx)))));
        Some(modal_backdrop("modal-anim-confirm", sheet, &pal, self.reduced_motion, cx.listener(|this, _, _, cx| { this.confirm_dialog = None; cx.notify(); })))
    }

    pub fn open_import_bots_modal(&mut self, cx: &mut Context<Self>) {
        self.context_menu = None; self.dropdown = None;
        self.remove_inputs_with_prefix("import:");
        self.import_modal = Some(ImportModalState::default()); cx.notify();
    }
    pub fn close_import_bots_modal(&mut self, cx: &mut Context<Self>) {
        self.import_modal = None; self.remove_inputs_with_prefix("import:"); cx.notify();
    }
    pub fn submit_import_bots(&mut self, cx: &mut Context<Self>) {
        let Some((false, overwrite)) = self.import_modal.as_ref().map(|s| (s.pending, s.overwrite)) else { return };
        let raw = self.input_value("import:json", cx);
        if raw.trim().is_empty() {
            if let Some(m) = self.import_modal.as_mut() { m.error = t_en(self.language, "请先粘贴导出的 Bot 配置 JSON", "Paste exported Bot configuration JSON first"); }
            cx.notify(); return;
        }
        if let Some(m) = self.import_modal.as_mut() { m.error.clear(); m.pending = true; }
        self.bridge.import_bots_json(raw, overwrite); cx.notify();
    }

    pub fn render_import_bots_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let state = self.import_modal.clone()?;
        let (pal, lang, vp) = (*theme::palette(self.theme), self.language, window.viewport_size());
        let body = ui::vstack(12.).px(px(22.)).py(px(16.)).max_h(px((vp.height.as_f32() - 172.0).max(220.0)))
            .child(ui::hint_text(t_en(lang, "粘贴由 Faro 导出的 JSON（faro-bots-v1）。若存在同名 ID，默认自动重命名并保持联动链完整；明文敏感环境变量需在导入后按本机环境补配。", "Paste JSON exported by Faro (faro-bots-v1). Conflicting IDs are renamed automatically while keeping chains intact."), &pal))
            .child(ui::field_wrap(t_en(lang, "配置 JSON", "Configuration JSON"), &pal, self.textarea_widget("import:json", "", "{\n  \"schema\": \"faro-bots-v1\",\n  \"bots\": [...]\n}", 10, window, cx)))
            .child(ui::checkbox_control("import-overwrite", state.overwrite, &pal, t_en(lang, "同名 ID 时覆盖已有 Bot（不勾选则自动重命名）", "Overwrite existing Bots with the same ID"))
                .on_click(cx.listener(move |this, _, _, cx| { if let Some(m) = this.import_modal.as_mut() { m.overwrite = !state.overwrite; } cx.notify(); })))
            .when(!state.error.is_empty(), |el| el.child(ui::banner(state.error.clone(), pal.crit_tint, pal.crit, pal.crit)));
        let sheet = div().id("import-bots-sheet").w(px(560.0_f32.min(vp.width.as_f32() * 0.92))).rounded(px(20.))
            .border_1().border_color(pal.sheet_border).bg(pal.sheet_bg).shadow_lg().flex().flex_col().overflow_hidden().occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(modal_header(t_en(lang, "导入 Bot 配置", "Import Bot Config"), "import-close", &pal, None, cx.listener(|this, _, _, cx| this.close_import_bots_modal(cx))))
            .child(body.overflow_y_scrollbar().id("import-bots-body"))
            .child(ui::hstack(8.).justify_end().px(px(22.)).py(px(14.)).border_t_1().border_color(pal.hairline)
                .child(ui::button("import-cancel", t(lang, "取消"), &pal, ui::BtnKind::Normal, state.pending).on_click(cx.listener(|this, _, _, cx| this.close_import_bots_modal(cx))))
                .child(ui::button("import-submit", if state.pending { t_en(lang, "导入中…", "Importing…") } else { t_en(lang, "导入配置", "Import") }, &pal, ui::BtnKind::Primary, state.pending)
                    .on_click(cx.listener(|this, _, _, cx| this.submit_import_bots(cx)))));
        Some(modal_backdrop("modal-anim-import", sheet, &pal, self.reduced_motion, cx.listener(|this, _, _, cx| this.close_import_bots_modal(cx))))
    }

    pub fn render_history_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.history_modal_open { return None; }
        let bot_id = self.history_selected_bot.clone()?;
        let bot = self.bots.iter().find(|b| b.id == bot_id)?.clone();
        let (pal, lang, vp) = (*theme::palette(self.theme), self.language, window.viewport_size());
        let records: Vec<RunEntry> = self.entries.iter().filter(|e| e.bot_id == bot_id).cloned().collect();
        let current = self.current_run_for(&bot).map(|r| r.id);
        let rows = render_run_rows(self, &records, RunRowsSection::History, current, &pal, cx);
        let bid = bot.id.clone();
        let latest_btn = ui::button("history-latest", t_en(lang, "返回最新", "Latest"), &pal, ui::BtnKind::Ghost, false)
            .on_click(cx.listener(move |this, _, _, cx| { this.history_modal_open = false; this.show_bot(&bid, None, cx); })).into_any_element();
        let sheet = div().id("history-sheet").w(px(850.0_f32.min(vp.width.as_f32() * 0.94)))
            .h(px(history_sheet_height(records.len(), vp.height.as_f32()))).max_h(px((vp.height.as_f32() * 0.88).max(320.0)))
            .rounded(px(20.)).border_1().border_color(pal.sheet_border).bg(pal.sheet_bg).shadow_lg().flex().flex_col().overflow_hidden().occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(modal_header(format!("{} · {}", t(lang, "运行历史"), records.len()), "history-close", &pal, Some(latest_btn), cx.listener(|this, _, _, cx| { this.history_modal_open = false; cx.notify(); })).flex_shrink_0())
            .child(ui::vstack(0.).id("history-body").flex_1().min_h(px(0.)).w_full().overflow_hidden().px(px(12.)).pt(px(10.)).pb(px(12.)).child(rows));
        Some(modal_backdrop("modal-anim-history", sheet, &pal, self.reduced_motion, cx.listener(|this, _, _, cx| { this.history_modal_open = false; cx.notify(); })))
    }
}

fn history_sheet_height(record_count: usize, vh: f32) -> f32 {
    let max_h = (vh * 0.88).max(320.0);
    if record_count == 0 { 260.0 } else { (record_count as f32 * 104.0 + 96.0).clamp(260.0, max_h) }
}

pub fn execution_fields_ui(app: &mut AppState, prefix: &str, execution: &Execution, window: &mut Window, cx: &mut Context<AppState>) -> AnyElement {
    let (pal, lang) = (*theme::palette(app.theme), app.language);
    let env_text = execution.env.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("\n");
    let ed = app.exec_edits.get(prefix);
    let (retries, no_timeout) = (ed.and_then(|e| e.retries).unwrap_or(execution.retries), ed.and_then(|e| e.no_timeout).unwrap_or(execution.no_timeout));
    let retry_lbl = move |n: u8| if n == 0 { t_en(lang, "关闭", "Off") } else if lang == UiLanguage::En { format!("Retry {n} time{}", if n > 1 { "s" } else { "" }) } else { format!("重试 {n} 次") };
    let (p_ret, p_to) = (prefix.to_string(), prefix.to_string());
    let retries_ctl = app.select_control(SharedString::from(format!("{prefix}:retries_ctl")), retry_lbl(retries), move || {
        (0..=3u8).map(|n| { let k = p_ret.clone(); dd_opt(&n.to_string(), retry_lbl(n), move |this, cx| { this.exec_edits.entry(k.clone()).or_default().retries = Some(n); cx.notify(); }) }).collect()
    }, cx);
    let cwd = app.input_widget(&format!("{prefix}:cwd"), &execution.cwd, &t_en(lang, "默认使用 Bot 运行目录", "Defaults to Bot run directory"), false, 36., window, cx);
    let out = app.input_widget(&format!("{prefix}:output"), &execution.output_dir, &t_en(lang, "绝对路径", "Absolute path"), false, 36., window, cx);
    let env = app.textarea_widget(&format!("{prefix}:env"), &env_text, &t_en(lang, "每行一个 KEY=value（支持 ${VAR} 与 op:// 引用）", "One KEY=value per line (${VAR} and op:// supported)"), 3, window, cx);
    let to = app.input_widget(&format!("{prefix}:timeout"), &execution.timeout.to_string(), "0", false, 36., window, cx);

    ui::vstack(0.)
        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink_muted).mb(px(8.)).child(t_en(lang, "运行环境", "Execution environment")))
        .child(ui::field_wrap(t_en(lang, "工作目录", "Working directory"), &pal, cwd))
        .child(ui::field_wrap(t_en(lang, "输出目录（可选）", "Output directory (optional)"), &pal, ui::vstack(4.).child(out)
            .child(ui::hint_text(t_en(lang, "每次另存一份 JSON，脚本可读取 FARO_OUTPUT_DIR。导出文件不随历史清理。", "Saves a JSON copy per run; scripts can read FARO_OUTPUT_DIR. Exported files are not pruned."), &pal))))
        .child(ui::field_wrap(t_en(lang, "环境变量", "Environment variables"), &pal, ui::vstack(4.).child(env)
            .child(ui::hint_text(t_en(lang, "仅在启动子进程时内存注入，不写入 .env 文件。可用 ${VAR} 读取宿主机变量或 op:// 调用 1Password CLI 动态注入密钥；输出自动脱敏。", "Injected into child processes in memory only (no .env on disk). Use ${VAR} or op:// for dynamic secrets; outputs are redacted."), &pal))))
        .child(ui::field_wrap(t_en(lang, "执行超时", "Execution timeout"), &pal, ui::vstack(8.)
            .child(ui::switch_row(SharedString::from(format!("{prefix}:no-timeout")), t_en(lang, "不限制超时", "No timeout limit"),
                Some(t_en(lang, "适合耗时较长的 AI 编译、开发与打包任务（运行中仍可随时手动停止）。", "For long-running AI builds, coding, or packaging tasks (you can still stop manually anytime).").into()), no_timeout, &pal)
                .on_click(cx.listener(move |this, _, _, cx| { this.exec_edits.entry(p_to.clone()).or_default().no_timeout = Some(!no_timeout); cx.notify(); })))
            .when(!no_timeout, |el| el.child(ui::vstack(4.).child(to)
                .child(ui::hint_text(t_en(lang, "超时秒数：0 表示使用默认值（AI 300 秒 / 脚本 120 秒），上限 86400 秒（24 小时）。", "Timeout in seconds: 0 = default (AI 300s / script 120s), up to 86400s (24h)."), &pal))))))
        .child(ui::field_wrap(t_en(lang, "失败自动重试", "Auto-retry on failure"), &pal, ui::vstack(4.).child(retries_ctl)
            .child(ui::hint_text(t_en(lang, "重试可能重复写入或计费。仅为可安全重复执行的任务开启。", "Retries may repeat side effects or incur charges. Enable only for idempotent tasks."), &pal))))
        .into_any_element()
}

pub fn script_command_for_dropped_file(path: &std::path::Path) -> (String, String, String) {
    let name = path.file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty()).unwrap_or("script-bot").to_string();
    let ps = path.to_string_lossy().into_owned();
    let (cmd, args) = match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "sh" | "bash" => ("bash".into(), ps), "zsh" => ("zsh".into(), ps), "py" => ("python3".into(), ps),
        "js" | "mjs" | "cjs" => ("node".into(), ps), "ts" | "mts" => ("npx".into(), format!("tsx\n{ps}")),
        _ => (ps, String::new()),
    };
    (name, cmd, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_command_for_dropped_file_maps_common_extensions() {
        assert_eq!(script_command_for_dropped_file(std::path::Path::new("/tmp/check_disk.sh")), ("check_disk".into(), "bash".into(), "/tmp/check_disk.sh".into()));
        assert_eq!(script_command_for_dropped_file(std::path::Path::new("/tmp/audit.py")), ("audit".into(), "python3".into(), "/tmp/audit.py".into()));
        assert_eq!(script_command_for_dropped_file(std::path::Path::new("/usr/local/bin/mytool")), ("mytool".into(), "/usr/local/bin/mytool".into(), String::new()));
    }

    #[test]
    fn history_sheet_height_provides_concrete_bounds_for_virtual_list() {
        assert_eq!(history_sheet_height(0, 900.0), 260.0);
        assert_eq!(history_sheet_height(3, 900.0), 408.0);
        assert_eq!(history_sheet_height(50, 900.0), 792.0);
    }
}
