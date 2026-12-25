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
    ("agy", "AG"),
    ("claude", "CL"),
    ("codex", "CX"),
    ("gemini", "GM"),
    ("pi", "PI"),
    ("opencode", "OC"),
    ("qwen", "QW"),
    ("cursor", "CR"),
    ("copilot", "CP"),
    ("grok", "GK"),
    ("kimi", "KM"),
    ("amp", "AM"),
    ("droid", "DR"),
    ("crush", "CS"),
    ("goose", "GS"),
];

pub fn cli_badge_code(id: &str) -> String {
    CLI_MONOGRAMS
        .iter()
        .find(|(k, _)| *k == id)
        .map(|(_, v)| (*v).to_string())
        .unwrap_or_else(|| {
            let up = id.chars().take(2).collect::<String>().to_uppercase();
            if up.is_empty() { "AI".to_string() } else { up }
        })
}

fn binary_name(command: &str) -> String {
    command
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(command)
        .to_string()
}

pub fn model_name(app: &AppState, cli_id: &str, model: &str) -> String {
    let cli = app
        .agent_clis
        .as_ref()
        .and_then(|list| list.iter().find(|c| c.id == cli_id));
    let name = cli
        .and_then(|c| c.models.iter().find(|m| m.id == model))
        .map(|m| m.label.clone())
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| model.to_string());
    let cli_name = cli.map(|c| c.name.clone()).unwrap_or_else(|| cli_id.to_string());
    let model_part = if model.is_empty() || model == "default" {
        t_en(app.language, "默认模型", "Default")
    } else {
        name
    };
    format!("{cli_name} / {model_part}")
}

fn same_model(a: &str, b: &str) -> bool {
    let a = if a == "default" { "" } else { a };
    let b = if b == "default" { "" } else { b };
    a == b
}

fn cli_badge_colors(cli_id: &str, pal: &Palette) -> (Rgba, Rgba, Rgba) {
    match cli_id {
        "agy" => (
            ui::rgba_of(98, 173, 255, 0.14),
            pal.sky,
            ui::rgba_of(98, 173, 255, 0.25),
        ),
        "claude" => (
            ui::rgba_of(251, 191, 36, 0.14),
            pal.amber,
            ui::rgba_of(251, 191, 36, 0.25),
        ),
        "codex" => (
            ui::rgba_of(52, 211, 153, 0.14),
            pal.ok,
            ui::rgba_of(52, 211, 153, 0.25),
        ),
        "gemini" => (
            ui::rgba_of(167, 139, 250, 0.15),
            rgb(0xa78bfa),
            ui::rgba_of(167, 139, 250, 0.28),
        ),
        "pi" => (
            ui::rgba_of(244, 114, 182, 0.14),
            rgb(0xf472b6),
            ui::rgba_of(244, 114, 182, 0.26),
        ),
        _ => (pal.pill_bg, pal.ink_secondary, pal.hairline),
    }
}

impl AppState {
    pub fn open_model_picker(
        &mut self,
        target: ModelPickerTarget,
        anchored: bool,
        anchor_bounds: Option<Bounds<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        self.ensure_agent_clis_loaded();
        self.dropdown = None;
        self.remove_inputs_with_prefix("mp:");
        let (cli_id, model_id, runtime_id, runtime_label, has_initial) = match &target {
            ModelPickerTarget::BotAgent { bot_id } => {
                let runtime = self
                    .edit_draft
                    .as_ref()
                    .filter(|d| &d.bot_id == bot_id)
                    .and_then(|d| d.config.as_ref())
                    .and_then(|c| c.agent_runtime.clone())
                    .or_else(|| {
                        self.bots
                            .iter()
                            .find(|b| &b.id == bot_id)
                            .and_then(|b| b.config.agent_runtime.clone())
                    });
                (
                    runtime.as_ref().map(|r| r.cli_id.clone()),
                    runtime.as_ref().map(|r| r.model.clone()).unwrap_or_default(),
                    String::new(),
                    String::new(),
                    runtime.is_some(),
                )
            }
            ModelPickerTarget::CreateAgent => {
                let runtime = self
                    .create_draft
                    .as_ref()
                    .and_then(|d| d.runtime.clone());
                (
                    runtime.as_ref().map(|r| r.cli_id.clone()),
                    runtime.as_ref().map(|r| r.model.clone()).unwrap_or_default(),
                    String::new(),
                    String::new(),
                    runtime.is_some(),
                )
            }
            ModelPickerTarget::BotBuilder => {
                let selected = self.resolved_builder_model();
                let cli = selected.as_ref().map(|m| m.cli_id.clone());
                let model = selected.as_ref().map(|m| m.model.clone()).unwrap_or_default();
                let rid = selected
                    .as_ref()
                    .and_then(|m| m.runtime_id.clone())
                    .unwrap_or_default();
                let label = selected
                    .as_ref()
                    .and_then(|m| {
                        self.settings.as_ref().and_then(|s| {
                            s.agent_runtimes
                                .iter()
                                .find(|r| r.id == m.runtime_id.clone().unwrap_or_default())
                                .map(|r| r.name.clone())
                        })
                    })
                    .unwrap_or_default();
                (cli, model, rid, label, selected.is_some())
            }
            ModelPickerTarget::FollowUp { run_id, .. }
            | ModelPickerTarget::TerminalModel { run_id } => {
                let selected = self
                    .active_bot()
                    .and_then(|b| self.current_run_for(&b).map(|r| (b, r)))
                    .filter(|(_, r)| r.id == *run_id)
                    .and_then(|(b, r)| self.selected_follow_up_model(&b, &r));
                let cli = selected.as_ref().map(|m| m.cli_id.clone());
                let model = selected.as_ref().map(|m| m.model.clone()).unwrap_or_default();
                let rid = selected
                    .as_ref()
                    .and_then(|m| m.runtime_id.clone())
                    .unwrap_or_default();
                let label = selected
                    .as_ref()
                    .and_then(|m| {
                        self.settings
                            .as_ref()
                            .and_then(|s| s.agent_runtimes.iter().find(|r| r.id == m.runtime_id.clone().unwrap_or_default()))
                            .map(|r| r.name.clone())
                    })
                    .unwrap_or_default();
                (cli, model, rid, label, selected.is_some())
            }
        };
        let initial_cli_id = cli_id.clone().unwrap_or_default();
        let initial_model_id = model_id;
        let initial_runtime_id = runtime_id.clone();
        self.model_picker = Some(ModelPickerState {
            target,
            anchored,
            anchor_bounds,
            level: 1,
            cli_id,
            runtime_id,
            runtime_label,
            filter: String::new(),
            selected_index: 0,
            has_initial,
            initial_cli_id,
            initial_model_id,
            initial_runtime_id,
        });
        self.pending_focus_model_picker = true;
        cx.notify();
    }

    pub fn close_model_picker(&mut self, cx: &mut Context<Self>) {
        self.model_picker = None;
        self.remove_inputs_with_prefix("mp:");
        self.pending_focus_root = true;
        cx.notify();
    }

    pub fn model_picker_enter_cli(
        &mut self,
        cli_id: String,
        runtime_id: String,
        label: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(picker) = self.model_picker.as_mut() {
            picker.level = 2;
            picker.cli_id = Some(cli_id);
            picker.runtime_id = runtime_id;
            picker.runtime_label = label;
            picker.filter.clear();
            picker.selected_index = 0;
        }
        self.remove_inputs_with_prefix("mp:search");
        self.pending_focus_model_picker = true;
        cx.notify();
    }

    pub fn model_picker_back(&mut self, cx: &mut Context<Self>) {
        if let Some(picker) = self.model_picker.as_mut() {
            picker.level = 1;
            picker.cli_id = None;
            picker.runtime_id.clear();
            picker.runtime_label.clear();
            picker.filter.clear();
            picker.selected_index = 0;
        }
        self.remove_inputs_with_prefix("mp:search");
        self.pending_focus_model_picker = true;
        cx.notify();
    }

    pub fn model_picker_select(
        &mut self,
        cli: &DetectedAgentCli,
        model_id: String,
        runtime_id: String,
        cx: &mut Context<Self>,
    ) {
        let Some(picker) = self.model_picker.take() else {
            return;
        };
        self.remove_inputs_with_prefix("mp:");
        let local = LocalModel {
            cli_id: cli.id.clone(),
            command: cli.command.clone(),
            model: model_id.clone(),
        };
        match picker.target {
            ModelPickerTarget::BotAgent { bot_id } => {
                if let Some(draft) = self.edit_draft.as_mut() {
                    if draft.bot_id == bot_id {
                        let config = draft.config.get_or_insert_with(|| {
                            self.bots
                                .iter()
                                .find(|b| b.id == bot_id)
                                .map(|b| b.config.clone())
                                .unwrap_or_default()
                        });
                        config.agent_runtime = Some(local.to_resolved());
                        config.inherit_agent_runtime = false;
                        config.agent_runtime_id.clear();
                    }
                }
                self.remember_model(&local);
            }
            ModelPickerTarget::CreateAgent => {
                if let Some(draft) = self.create_draft.as_mut() {
                    draft.runtime = Some(local.clone());
                    if draft.error == t_en(self.language, "请选择本机 CLI 和模型", "Select a local CLI and model") {
                        draft.error.clear();
                    }
                }
                self.remember_model(&local);
            }
            ModelPickerTarget::BotBuilder => {
                let fu = FollowUpModel {
                    cli_id: cli.id.clone(),
                    model: model_id,
                    command: cli.command.clone(),
                    runtime_id: if runtime_id.is_empty() {
                        None
                    } else {
                        Some(runtime_id)
                    },
                };
                self.bot_builder.selected_model = Some(fu.clone());
                self.prefs.set_last_follow_up(&fu);
                self.save_prefs();
                let builder_active = self
                    .terminal_dock
                    .as_ref()
                    .is_some_and(|d| d.run_id == BUILDER_RUN_ID);
                if builder_active {
                    self.terminal_confirm_action(
                        t_en(self.language, "切换模型", "Switch model"),
                        ConfirmAction::TerminalSwitchModel {
                            run_id: BUILDER_RUN_ID,
                            model: fu,
                            anchor: None,
                        },
                        cx,
                    );
                } else {
                    let other_running = self.terminal_dock.as_ref().is_some_and(|d| {
                        d.run_id != BUILDER_RUN_ID
                            && matches!(d.status, TerminalStatus::Starting | TerminalStatus::Running)
                    });
                    if other_running {
                        let lang = self.language;
                        self.confirm_dialog = Some(ConfirmDialogState {
                            title: t_en(lang, "切换至 AI 创建", "Switch to AI Builder"),
                            message: t_en(
                                lang,
                                "当前追问终端将停止。",
                                "The active follow-up terminal will stop.",
                            ),
                            confirm_label: t_en(lang, "切换", "Switch"),
                            danger: false,
                            action: ConfirmAction::TerminalRestart {
                                run_id: BUILDER_RUN_ID,
                            },
                        });
                    } else {
                        self.start_builder_session(None, cx);
                    }
                }
            }
            ModelPickerTarget::FollowUp {
                run_id,
                submit_question,
            } => {
                let fu = FollowUpModel {
                    cli_id: cli.id.clone(),
                    model: model_id,
                    command: cli.command.clone(),
                    runtime_id: if runtime_id.is_empty() {
                        None
                    } else {
                        Some(runtime_id)
                    },
                };
                self.follow_up_choices.insert(run_id, fu.clone());
                self.prefs.set_last_follow_up(&fu);
                self.save_prefs();
                if let Some(question) = submit_question {
                    self.start_follow_up_with_model(run_id, fu, question, cx);
                }
            }
            ModelPickerTarget::TerminalModel { run_id } => {
                let fu = FollowUpModel {
                    cli_id: cli.id.clone(),
                    model: model_id,
                    command: cli.command.clone(),
                    runtime_id: if runtime_id.is_empty() {
                        None
                    } else {
                        Some(runtime_id)
                    },
                };
                self.follow_up_choices.insert(run_id, fu.clone());
                self.prefs.set_last_follow_up(&fu);
                self.save_prefs();
                self.terminal_confirm_action(
                    t_en(self.language, "切换模型", "Switch model"),
                    ConfirmAction::TerminalSwitchModel {
                        run_id,
                        model: fu,
                        anchor: None,
                    },
                    cx,
                );
            }
        }
        cx.notify();
    }

    pub fn render_model_picker(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let picker = self.model_picker.clone()?;
        let pal = *theme::palette(self.theme);
        let lang = self.language;
        let probing = self.agent_clis.is_none() || self.probing_agent_clis;
        let clis = self.agent_clis.clone().unwrap_or_default();
        let vw = window.viewport_size().width.as_f32();
        let vh = window.viewport_size().height.as_f32();
        let w = if picker.anchored {
            356.0_f32.min((vw - 16.0).max(200.0))
        } else {
            420.0_f32.min(vw * 0.92)
        };
        let max_body_h = if picker.anchored {
            (vh * 0.46).min(340.0)
        } else {
            (vh * 0.56).min(420.0)
        };

        // Filter input
        let search_value = self.input_value("mp:search", cx);
        let filter_text = if picker.filter.is_empty() {
            search_value.trim().to_string()
        } else {
            picker.filter.trim().to_string()
        };
        let q = filter_text.to_lowercase();

        let mut header_left = div().flex().items_center().gap(px(8.)).flex_1().min_w(px(0.));
        let mut header_actions = div().flex().items_center().gap(px(4.)).flex_shrink_0();
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .flex_1()
            .min_h(px(0.))
            .max_h(px(max_body_h))
            .px(px(8.))
            .pb(px(10.))
            .pt(px(6.));

        let mut footer_left = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(11.5))
            .text_color(pal.ink_muted)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(Kbd::label("↑↓"))
                    .child(t_en(lang, "选择", "Navigate")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(Kbd::label("↵"))
                    .child(t_en(lang, "确认", "Select")),
            );
        if picker.level == 2 {
            footer_left = footer_left.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(Kbd::label("←"))
                    .child(t_en(lang, "返回", "Back")),
            );
        }

        let mut row_actions: Vec<ModelRowAction> = Vec::new();
        let mut show_search = !filter_text.is_empty();

        if picker.level == 1 {
            let title = match &picker.target {
                ModelPickerTarget::FollowUp {
                    submit_question: Some(_),
                    ..
                } => t_en(lang, "选择模型并发送", "Select a model and send"),
                ModelPickerTarget::BotBuilder => t_en(lang, "选择 Agent", "Select Agent"),
                _ => t_en(lang, "选择模型", "Select a model"),
            };
            let is_followup = matches!(
                picker.target,
                ModelPickerTarget::FollowUp { .. }
                    | ModelPickerTarget::TerminalModel { .. }
                    | ModelPickerTarget::BotBuilder
            );
            let visible_clis: Vec<DetectedAgentCli> = if is_followup {
                clis.iter()
                    .filter(|c| ["agy", "pi", "codex", "gemini", "claude"].contains(&c.id.as_str()))
                    .cloned()
                    .collect()
            } else {
                clis.clone()
            };
            if !probing && !visible_clis.is_empty() && (picker.anchored || visible_clis.len() > 4) {
                show_search = true;
            }
            header_left = header_left
                .child(icons::icon("spark", 15., pal.ink))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.ink)
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(title),
                )
                .child(
                    div()
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(10.))
                        .bg(if probing { pal.sky_tint } else { pal.pill_bg })
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if probing { pal.sky } else { pal.ink_muted })
                        .child(if probing {
                            t_en(lang, "扫描中…", "Scanning…")
                        } else {
                            format!("{} CLI", visible_clis.len())
                        }),
                );
            header_actions = header_actions
                .child(
                    ui::icon_button("mp-refresh", "refresh", 14., &pal, Some(pal.ink_secondary))
                        .on_click(cx.listener(|this, _ev, _window, cx| {
                            this.refresh_agent_clis();
                            cx.notify();
                        })),
                )
                .child(
                    ui::icon_button("mp-close", "x", 14., &pal, Some(pal.ink_secondary))
                        .on_click(cx.listener(|this, _ev, _window, cx| {
                            this.close_model_picker(cx);
                        })),
                );

            if probing {
                show_search = false;
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .px(px(10.))
                        .pt(px(12.))
                        .pb(px(8.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(ui::spinner(
                                    SharedString::from("mp-probing-spin"),
                                    16.,
                                    pal.hairline_strong,
                                    pal.sky,
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_size(px(13.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(pal.ink)
                                                .child(t_en(
                                                    lang,
                                                    "正在探测本机 Agent CLI…",
                                                    "Scanning local Agent CLIs…",
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(pal.ink_muted)
                                                .child(t_en(
                                                    lang,
                                                    "读取已安装工具与可用模型目录",
                                                    "Checking installed CLIs and model catalogs",
                                                )),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(Skeleton::new().h(px(44.)).rounded(px(10.)))
                                .child(Skeleton::new().secondary().h(px(44.)).rounded(px(10.)))
                                .child(Skeleton::new().secondary().h(px(44.)).rounded(px(10.))),
                        ),
                );
            } else if visible_clis.is_empty() {
                show_search = false;
                let mut empty = div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.))
                    .py(px(24.))
                    .child(
                        div()
                            .size(px(40.))
                            .rounded(px(12.))
                            .bg(pal.well_bg)
                            .border_1()
                            .border_color(pal.hairline)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon("plug", 18., pal.ink_muted)),
                    )
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.ink)
                            .child(if self.agent_cli_probe_error {
                                t_en(lang, "探测本机 CLI 失败", "CLI detection failed")
                            } else {
                                t_en(lang, "未发现可用的本机 CLI", "No local CLIs detected")
                            }),
                    )
                    .child(
                        div()
                            .max_w(px(280.))
                            .text_center()
                            .text_size(px(12.5))
                            .text_color(pal.ink_muted)
                            .child(t_en(
                                lang,
                                "请先在系统终端安装并登录 CLI（如 Claude Code、Codex、Gemini、Antigravity），然后重新探测。",
                                "Install and sign in to a CLI in your terminal first, then detect again.",
                            )),
                    );
                empty = empty.child(
                    ui::button(
                        "mp-rescan-empty",
                        t_en(lang, "重新探测", "Detect again"),
                        &pal,
                        ui::BtnKind::Primary,
                        false,
                    )
                    .on_click(cx.listener(|this, _ev, _window, cx| {
                        this.refresh_agent_clis();
                        cx.notify();
                    })),
                );
                body = body.child(empty);
            } else {
                // Collect rows first so keyboard highlight index is exact
                type PickerRow = (
                    bool,
                    &'static str,
                    String,
                    String,
                    String,
                    String,
                    bool,
                    bool,
                    bool,
                    ModelRowAction,
                );
                let mut rows_to_render: Vec<PickerRow> = Vec::new();
                enum Level1Item {
                    Head(String, Option<String>),
                    Row(usize),
                }
                let mut items: Vec<Level1Item> = Vec::new();

                if is_followup && q.is_empty() {
                    let profiles: Vec<AgentRuntime> = self
                        .settings
                        .as_ref()
                        .map(|s| {
                            s.agent_runtimes
                                .iter()
                                .filter(|r| visible_clis.iter().any(|c| c.id == r.cli_id))
                                .cloned()
                                .collect()
                        })
                        .unwrap_or_default();
                    if !profiles.is_empty() {
                        items.push(Level1Item::Head(
                            t_en(lang, "共享环境", "Shared environments"),
                            Some(profiles.len().to_string()),
                        ));
                        for profile in profiles {
                            if let Some(cli) = visible_clis.iter().find(|c| c.id == profile.cli_id) {
                                let label = format!(
                                    "{} · {}",
                                    cli.name,
                                    if profile.name.is_empty() {
                                        profile.id.clone()
                                    } else {
                                        profile.name.clone()
                                    }
                                );
                                let sub = if cli.models.is_empty() {
                                    t_en(lang, "CLI 默认模型", "CLI default model")
                                } else if lang == UiLanguage::En {
                                    format!("{} models", cli.models.len())
                                } else {
                                    format!("{} 个模型", cli.models.len())
                                };
                                let selected = picker.has_initial
                                    && picker.initial_runtime_id == profile.id;
                                let action = ModelRowAction::EnterCli {
                                    cli_id: cli.id.clone(),
                                    runtime_id: profile.id.clone(),
                                    label: label.clone(),
                                };
                                let ridx = rows_to_render.len();
                                rows_to_render.push((
                                    false,
                                    "plug",
                                    cli.id.clone(),
                                    label,
                                    String::new(),
                                    sub,
                                    selected,
                                    false,
                                    true,
                                    action.clone(),
                                ));
                                row_actions.push(action);
                                items.push(Level1Item::Row(ridx));
                            }
                        }
                    }
                }

                let recent: Vec<LocalModel> = self
                    .prefs
                    .recent_models
                    .iter()
                    .filter(|m| visible_clis.iter().any(|c| c.id == m.cli_id))
                    .filter(|m| {
                        q.is_empty()
                            || model_name(self, &m.cli_id, &m.model)
                                .to_lowercase()
                                .contains(&q)
                    })
                    .cloned()
                    .collect();
                if !recent.is_empty() {
                    items.push(Level1Item::Head(t_en(lang, "最近使用", "Recent"), None));
                    for m in recent {
                        if let Some(cli) = visible_clis.iter().find(|c| c.id == m.cli_id) {
                            let selected = picker.has_initial
                                && picker.initial_runtime_id.is_empty()
                                && picker.initial_cli_id == m.cli_id
                                && same_model(&picker.initial_model_id, &m.model);
                            let title = model_name(self, &m.cli_id, &m.model);
                            let action = ModelRowAction::SelectModel {
                                cli: cli.clone(),
                                model_id: m.model.clone(),
                                runtime_id: String::new(),
                            };
                            let ridx = rows_to_render.len();
                            rows_to_render.push((
                                false,
                                "spark",
                                cli.id.clone(),
                                title,
                                String::new(),
                                binary_name(&m.command),
                                selected,
                                false,
                                false,
                                action.clone(),
                            ));
                            row_actions.push(action);
                            items.push(Level1Item::Row(ridx));
                        }
                    }
                }

                let filtered_clis: Vec<DetectedAgentCli> = if q.is_empty() {
                    visible_clis.clone()
                } else {
                    visible_clis
                        .iter()
                        .filter(|c| {
                            c.name.to_lowercase().contains(&q) || c.id.to_lowercase().contains(&q)
                        })
                        .cloned()
                        .collect()
                };
                items.push(Level1Item::Head(
                    t_en(lang, "本机 CLI", "Local CLI"),
                    Some(filtered_clis.len().to_string()),
                ));
                if filtered_clis.is_empty() {
                    items.push(Level1Item::Head(
                        t_en(lang, "没有匹配的 CLI", "No matching CLIs"),
                        None,
                    ));
                }
                for cli in filtered_clis {
                    let count_text = if cli.models.is_empty() {
                        t_en(lang, "CLI 默认模型", "CLI default model")
                    } else if lang == UiLanguage::En {
                        format!("{} models", cli.models.len())
                    } else {
                        format!("{} 个可用模型", cli.models.len())
                    };
                    let sub = format!("{count_text} · {}", binary_name(&cli.command));
                    let selected = picker.has_initial
                        && picker.initial_runtime_id.is_empty()
                        && picker.initial_cli_id == cli.id;
                    let action = ModelRowAction::EnterCli {
                        cli_id: cli.id.clone(),
                        runtime_id: String::new(),
                        label: cli.name.clone(),
                    };
                    let ridx = rows_to_render.len();
                    rows_to_render.push((
                        false,
                        "spark",
                        cli.id.clone(),
                        cli.name.clone(),
                        cli.version.clone(),
                        sub,
                        selected,
                        false,
                        true,
                        action.clone(),
                    ));
                    row_actions.push(action);
                    items.push(Level1Item::Row(ridx));
                }

                let clamped_idx = if row_actions.is_empty() {
                    0
                } else {
                    picker.selected_index.min(row_actions.len() - 1)
                };
                for item in items {
                    match item {
                        Level1Item::Head(lbl, cnt) => {
                            body = body.child(section_head(lbl, cnt, &pal));
                        }
                        Level1Item::Row(ridx) => {
                            let (small_badge, icon_name, cli_id, title, pill, sub, selected, _act, chevron, action) =
                                rows_to_render[ridx].clone();
                            let active = ridx == clamped_idx;
                            body = body.child(self.model_row(
                                &pal,
                                small_badge,
                                icon_name,
                                &cli_id,
                                title,
                                pill,
                                sub,
                                selected,
                                active,
                                chevron,
                                action,
                                cx,
                            ));
                        }
                    }
                }
            }
        } else {
            let cli_id = picker.cli_id.clone().unwrap_or_default();
            let cli = clis.iter().find(|c| c.id == cli_id).cloned();
            let display_name = if picker.runtime_label.is_empty() {
                cli.as_ref().map(|c| c.name.clone()).unwrap_or(cli_id.clone())
            } else {
                picker.runtime_label.clone()
            };
            let (badge_bg, badge_fg, badge_border) = cli_badge_colors(&cli_id, &pal);
            header_left = header_left
                .child(
                    ui::icon_button("mp-back", "chevronLeft", 15., &pal, Some(pal.ink_secondary))
                        .on_click(cx.listener(|this, _ev, _window, cx| {
                            this.model_picker_back(cx);
                        })),
                )
                .child(
                    div()
                        .size(px(22.))
                        .rounded(px(6.))
                        .bg(badge_bg)
                        .border_1()
                        .border_color(badge_border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .font_family(theme::mono_font())
                        .text_size(px(9.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(badge_fg)
                        .child(cli_badge_code(&cli_id)),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.ink)
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(display_name),
                );
            if let Some(cli) = &cli {
                if !cli.version.is_empty() {
                    header_left = header_left.child(
                        div()
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(5.))
                            .bg(pal.pill_bg)
                            .font_family(theme::mono_font())
                            .text_size(px(10.5))
                            .text_color(pal.ink_muted)
                            .child(cli.version.clone()),
                    );
                }
            }
            header_actions = header_actions.child(
                ui::icon_button("mp-close2", "x", 14., &pal, Some(pal.ink_secondary))
                    .on_click(cx.listener(|this, _ev, _window, cx| {
                        this.close_model_picker(cx);
                    })),
            );
            if let Some(cli) = cli {
                if !cli.note.is_empty() {
                    body = body.child(
                        div()
                            .mx(px(6.))
                            .my(px(4.))
                            .px(px(10.))
                            .py(px(8.))
                            .rounded(px(9.))
                            .border_1()
                            .border_color(pal.hairline)
                            .bg(pal.well_bg)
                            .text_size(px(12.))
                            .text_color(pal.ink_secondary)
                            .child(cli.note.clone()),
                    );
                }
                let mut options: Vec<AgentModel> = vec![AgentModel {
                    id: String::new(),
                    label: t_en(lang, "CLI 默认模型", "CLI default model"),
                    description: t_en(
                        lang,
                        "使用该 CLI 当前默认配置",
                        "Use the CLI default model",
                    ),
                }];
                options.extend(cli.models.iter().filter(|m| !m.id.is_empty() && m.id != "default").cloned());
                if options.len() > 6 || !filter_text.is_empty() {
                    show_search = true;
                }
                let filtered: Vec<AgentModel> = if q.is_empty() {
                    options.clone()
                } else {
                    options
                        .iter()
                        .filter(|m| {
                            m.label.to_lowercase().contains(&q)
                                || m.id.to_lowercase().contains(&q)
                                || m.description.to_lowercase().contains(&q)
                        })
                        .cloned()
                        .collect()
                };
                if filtered.is_empty() {
                    body = body.child(section_head(
                        t_en(lang, "没有匹配的模型", "No matching models"),
                        None,
                        &pal,
                    ));
                }
                let total_filtered = filtered.len();
                let clamped_idx = if total_filtered == 0 {
                    0
                } else {
                    picker.selected_index.min(total_filtered - 1)
                };
                for (ridx, m) in filtered.into_iter().enumerate() {
                    let selected = picker.has_initial
                        && picker.initial_cli_id == cli.id
                        && picker.initial_runtime_id == picker.runtime_id
                        && same_model(&picker.initial_model_id, &m.id);
                    let label = if !m.label.is_empty()
                        && options.iter().filter(|v| v.label == m.label).count() == 1
                    {
                        m.label.clone()
                    } else {
                        m.id.clone()
                    };
                    let pill = if !m.id.is_empty() && m.id != label && !m.description.is_empty() {
                        m.id.clone()
                    } else {
                        String::new()
                    };
                    let sub = if !m.description.is_empty() {
                        m.description.clone()
                    } else if !m.id.is_empty() && m.id != label {
                        m.id.clone()
                    } else {
                        String::new()
                    };
                    let action = ModelRowAction::SelectModel {
                        cli: cli.clone(),
                        model_id: m.id.clone(),
                        runtime_id: picker.runtime_id.clone(),
                    };
                    row_actions.push(action.clone());
                    body = body.child(self.model_row(
                        &pal,
                        true,
                        "spark",
                        &cli.id,
                        label,
                        pill,
                        sub,
                        selected,
                        ridx == clamped_idx,
                        false,
                        action,
                        cx,
                    ));
                }
            }
        }

        let mut panel = div()
            .id("model-picker-panel")
            .w(px(w))
            .rounded(px(if picker.anchored { 15. } else { 18. }))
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
                    .gap(px(8.))
                    .px(px(if picker.anchored { 12. } else { 14. }))
                    .py(px(if picker.anchored { 10. } else { 12. }))
                    .border_b_1()
                    .border_color(pal.hairline)
                    .child(header_left)
                    .child(header_actions),
            );
        if show_search {
            let placeholder = if picker.level == 2 {
                t_en(lang, "筛选模型名称或 ID…", "Filter model name or ID…")
            } else {
                t_en(lang, "筛选本机 CLI…", "Filter local CLIs…")
            };
            let search = self.input_widget(
                "mp:search",
                &picker.filter,
                &placeholder,
                false,
                34.,
                window,
                cx,
            );
            panel = panel.child(div().px(px(12.)).pt(px(8.)).pb(px(4.)).child(search));
        }
        panel = panel
            .child(body.overflow_y_scrollbar().id("mp-body"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(14.))
                    .py(px(8.))
                    .border_t_1()
                    .border_color(pal.hairline)
                    .bg(pal.well_bg)
                    .child(footer_left)
                    .when(!probing, |this| {
                        this.child(
                            ui::button(
                                "mp-rescan",
                                t_en(lang, "重新探测", "Detect again"),
                                &pal,
                                ui::BtnKind::Ghost,
                                false,
                            )
                            .h(px(24.))
                            .px(px(8.))
                            .on_click(cx.listener(|this, _ev, _window, cx| {
                                this.refresh_agent_clis();
                                cx.notify();
                            })),
                        )
                    }),
            );

        let overlay_actions = row_actions.clone();
        let picker_level = picker.level;
        let filter_empty = filter_text.is_empty();

        let overlay_base = div()
            .id("model-picker-overlay")
            .absolute()
            .inset_0()
            .track_focus(&self.model_picker_focus)
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _window, cx| {
                let key = ev.keystroke.key.as_str();
                match key {
                    "down" => {
                        if !overlay_actions.is_empty() {
                            if let Some(p) = this.model_picker.as_mut() {
                                p.selected_index = (p.selected_index + 1) % overlay_actions.len();
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }
                    "up" => {
                        if !overlay_actions.is_empty() {
                            if let Some(p) = this.model_picker.as_mut() {
                                p.selected_index = if p.selected_index == 0 {
                                    overlay_actions.len() - 1
                                } else {
                                    p.selected_index.saturating_sub(1)
                                };
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }
                    "enter" => {
                        if let Some(p) = this.model_picker.as_ref() {
                            let idx = p.selected_index.min(overlay_actions.len().saturating_sub(1));
                            if let Some(action) = overlay_actions.get(idx).cloned() {
                                match action {
                                    ModelRowAction::EnterCli {
                                        cli_id,
                                        runtime_id,
                                        label,
                                    } => {
                                        this.model_picker_enter_cli(cli_id, runtime_id, label, cx);
                                    }
                                    ModelRowAction::SelectModel {
                                        cli,
                                        model_id,
                                        runtime_id,
                                    } => {
                                        this.model_picker_select(&cli, model_id, runtime_id, cx);
                                    }
                                }
                                cx.stop_propagation();
                            }
                        }
                    }
                    "right" if picker_level == 1 => {
                        if let Some(p) = this.model_picker.as_ref() {
                            let idx = p.selected_index.min(overlay_actions.len().saturating_sub(1));
                            if let Some(ModelRowAction::EnterCli {
                                cli_id,
                                runtime_id,
                                label,
                            }) = overlay_actions.get(idx).cloned()
                            {
                                this.model_picker_enter_cli(cli_id, runtime_id, label, cx);
                                cx.stop_propagation();
                            }
                        }
                    }
                    "left" => {
                        if picker_level == 2 {
                            this.model_picker_back(cx);
                            cx.stop_propagation();
                        }
                    }
                    "backspace" if picker_level == 2 && filter_empty => {
                        this.model_picker_back(cx);
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, _window, cx| {
                    this.close_model_picker(cx);
                }),
            );

        let overlay = if picker.anchored {
            let (box_left, box_top, box_bottom) = if let Some(b) = picker.anchor_bounds {
                (
                    b.origin.x.as_f32(),
                    b.origin.y.as_f32(),
                    b.origin.y.as_f32() + b.size.height.as_f32(),
                )
            } else {
                ((vw - w) * 0.5, vh - 116.0, vh - 32.0)
            };
            let above = box_top > (vh - box_bottom);
            let left = box_left.min(vw - w - 8.0).max(8.0);
            let avail_h = (if above { box_top } else { vh - box_bottom } - 16.0).max(160.0);
            let animated_panel = div()
                .absolute()
                .left(px(left))
                .when(above, |this| this.bottom(px((vh - box_top + 6.0).max(8.0))))
                .when(!above, |this| this.top(px((box_bottom + 6.0).max(8.0))))
                .child(panel.max_h(px(avail_h)))
                .with_animation(
                    SharedString::from("mp-popover-in"),
                    Animation::new(Duration::from_millis(150)).with_easing(ease_out_quint()),
                    move |el, t| {
                        let offset = (1.0 - t) * if above { 6.0 } else { -6.0 };
                        el.opacity(t).mt(px(offset))
                    },
                );
            overlay_base
                .bg(crate::theme::clear())
                .child(animated_panel)
        } else {
            overlay_base
                .flex()
                .items_center()
                .justify_center()
                .bg(pal.backdrop_bg)
                .child(panel)
        };
        Some(overlay.into_any_element())
    }

    #[allow(clippy::too_many_arguments)]
    fn model_row(
        &mut self,
        pal: &Palette,
        small_badge: bool,
        icon_name: &'static str,
        cli_id: &str,
        title: String,
        pill: String,
        sub: String,
        selected: bool,
        active: bool,
        chevron: bool,
        action: ModelRowAction,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hover_bg = pal.hover_bg;
        let (badge_bg, badge_fg, badge_border) = cli_badge_colors(cli_id, pal);
        let badge_size = if small_badge { 22. } else { 28. };
        let badge_radius = if small_badge { 6. } else { 8. };
        let badge_fs = if small_badge { 9.5 } else { 10.5 };
        let mut row = div()
            .id(SharedString::from(format!(
                "mp-row-{}-{}-{}",
                cli_id, title, sub
            )))
            .w_full()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .py(px(8.))
            .rounded(px(10.))
            .cursor_pointer()
            .border_1()
            .border_color(if active {
                pal.hairline_strong
            } else if selected {
                pal.hairline
            } else {
                crate::theme::clear()
            })
            .when(active, |this| this.bg(pal.hover_bg))
            .when(!active && selected, |this| this.bg(pal.active_bg))
            .hover(move |s| s.bg(hover_bg))
            .child(
                div()
                    .size(px(badge_size))
                    .rounded(px(badge_radius))
                    .bg(badge_bg)
                    .border_1()
                    .border_color(badge_border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .font_family(theme::mono_font())
                    .text_size(px(badge_fs))
                    .font_weight(FontWeight::BOLD)
                    .text_color(badge_fg)
                    .child(if cli_id.is_empty() || icon_name == "plug" {
                        icons::icon(icon_name, if small_badge { 12. } else { 13. }, badge_fg)
                            .into_any_element()
                    } else {
                        cli_badge_code(cli_id).into_any_element()
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(pal.ink)
                                    .child(title),
                            )
                            .when(!pill.is_empty(), |this| {
                                this.child(
                                    div()
                                        .px(px(6.))
                                        .py(px(1.))
                                        .rounded(px(5.))
                                        .bg(pal.pill_bg)
                                        .font_family(theme::mono_font())
                                        .text_size(px(10.5))
                                        .text_color(pal.ink_muted)
                                        .child(pill),
                                )
                            }),
                    )
                    .when(!sub.is_empty(), |this| {
                        this.child(
                            div()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_size(px(11.5))
                                .text_color(pal.ink_muted)
                                .child(sub),
                        )
                    }),
            )
            .when(selected, |this| {
                this.child(icons::icon("check", 15., pal.ok))
            })
            .when(chevron, |this| {
                this.child(icons::icon("chevronRight", 14., pal.ink_muted))
            });
        match action {
            ModelRowAction::EnterCli {
                cli_id,
                runtime_id,
                label,
            } => {
                row = row.on_click(cx.listener(move |this, _ev, _window, cx| {
                    this.model_picker_enter_cli(cli_id.clone(), runtime_id.clone(), label.clone(), cx);
                }));
            }
            ModelRowAction::SelectModel {
                cli,
                model_id,
                runtime_id,
            } => {
                row = row.on_click(cx.listener(move |this, _ev, _window, cx| {
                    this.model_picker_select(&cli, model_id.clone(), runtime_id.clone(), cx);
                }));
            }
        }
        row.into_any_element()
    }
}

#[derive(Clone)]
enum ModelRowAction {
    EnterCli {
        cli_id: String,
        runtime_id: String,
        label: String,
    },
    SelectModel {
        cli: DetectedAgentCli,
        model_id: String,
        runtime_id: String,
    },
}

fn section_head(label: impl Into<String>, count: Option<String>, pal: &Palette) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(10.))
        .pt(px(10.))
        .pb(px(4.))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(pal.ink_muted)
        .child(label.into())
        .when_some(count, |this, c| this.child(c))
        .into_any_element()
}

/// Model picker field used by create modal and inspector.
pub fn model_selector_field(
    app: &mut AppState,
    prefix: &'static str,
    target: ModelPickerTarget,
    runtime: Option<&LocalModel>,
    _window: &mut Window,
    cx: &mut Context<AppState>,
) -> AnyElement {
    let pal = *theme::palette(app.theme);
    let lang = app.language;
    let current_label = match runtime {
        Some(rt) if !rt.cli_id.is_empty() => model_name(app, &rt.cli_id, &rt.model),
        _ => t_en(
            lang,
            "选择本机 CLI 和模型",
            "Select CLI and model",
        ),
    };
    let target_cb = target.clone();
    let trigger = div()
        .id(SharedString::from(format!("{prefix}-choose")))
        .w_full()
        .px(px(10.))
        .py(px(8.))
        .rounded(px(7.))
        .border_1()
        .border_color(pal.hairline_strong)
        .bg(pal.canvas_bg)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .cursor_pointer()
        .hover(move |s| s.border_color(pal.ink_muted))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(13.))
                .text_color(if runtime.is_some() { pal.ink } else { pal.ink_muted })
                .child(current_label),
        )
        .child(icons::icon("chevronDown", 14., pal.ink_muted))
        .on_click(cx.listener(move |this, _ev, _window, cx| {
            this.open_model_picker(target_cb.clone(), false, None, cx);
        }));
    let mut field = div()
        .flex()
        .flex_col()
        .gap(px(5.))
        .mb(px(12.))
        .child(
            div()
                .text_size(px(13.))
                .text_color(pal.ink_secondary)
                .child(t(lang, "模型")),
        )
        .child(trigger);
    if let Some(rt) = runtime {
        if !rt.cli_id.is_empty() {
            let key = format!("{prefix}:test");
            let status = app
                .connection_test_result
                .clone()
                .filter(|(k, _, _)| k == &key)
                .map(|(_, ok, msg)| (ok, msg));
            let cli_id = rt.cli_id.clone();
            let model = rt.model.clone();
            let key_cb = key.clone();
            let busy = app
                .connection_test_pending
                .as_ref()
                .map(|(k, _)| k == &key)
                .unwrap_or(false);
            let mut test_row = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    ui::button(
                        SharedString::from(format!("{prefix}-test-btn")),
                        if busy {
                            t_en(lang, "正在调用模型…", "Calling model…")
                        } else {
                            t_en(lang, "测试连接", "Test connection")
                        },
                        &pal,
                        ui::BtnKind::Ghost,
                        busy,
                    )
                    .h(px(26.))
                    .px(px(8.))
                    .on_click(cx.listener(move |this, _ev, _window, cx| {
                        let request_id = this.next_request_id;
                        this.next_request_id += 1;
                        this.connection_test_pending = Some((key_cb.clone(), request_id));
                        this.bridge.consult_model(
                            request_id,
                            cli_id.clone(),
                            model.clone(),
                            None,
                        );
                        cx.notify();
                    })),
                );
            if let Some((ok, msg)) = status {
                test_row = test_row.child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_size(px(12.))
                        .text_color(if ok { pal.ok } else { pal.crit })
                        .child(msg),
                );
            }
            field = field.child(test_row);
        }
    }
    field.into_any_element()
}
