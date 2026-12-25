use gpui::prelude::*;
use gpui::{
    div, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::ScrollableElement;

use crate::i18n::{language_label, t, t_en};
use crate::icons;
use crate::models::*;
use crate::state::AppState;
use crate::theme::{self, Palette};
use crate::ui;

fn random_runtime_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    format!("runtime_{:08x}", (nanos ^ (nanos >> 16)) as u32)
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

pub(crate) fn normalize_settings_section(raw: &str) -> &'static str {
    match raw {
        "runtime" => "runtime",
        "network" => "network",
        "delivery" => "delivery",
        "data" => "data",
        _ => "general",
    }
}

impl AppState {
    pub fn collect_settings_from_inputs(&self, cx: &gpui::App) -> Result<AppSettings, String> {
        let base = self
            .settings_draft
            .clone()
            .or_else(|| self.settings.clone())
            .unwrap_or_default();
        let read = |key: &str, fallback: &str| -> String {
            if self.inputs.contains_key(key) {
                self.inputs
                    .get(key)
                    .map(|i| i.value(cx).trim().to_string())
                    .unwrap_or_else(|| fallback.to_string())
            } else {
                fallback.to_string()
            }
        };
        let proxy = read("settings:proxy", &base.egress_proxy_url);
        let timeout = read("settings:timeout", &base.http_timeout_seconds.to_string())
            .parse::<u64>()
            .map(|v| v.max(3))
            .unwrap_or(base.http_timeout_seconds);
        let max_runs = read("settings:max-runs", &base.max_runs_per_bot.to_string())
            .parse::<i64>()
            .map(|v| if v >= 0 { v as usize } else { base.max_runs_per_bot })
            .unwrap_or(base.max_runs_per_bot);
        let retention_days = read("settings:retention-days", &base.retention_days.to_string())
            .parse::<i64>()
            .map(|v| if v >= 0 { v.min(3650) as u32 } else { base.retention_days })
            .unwrap_or(base.retention_days);
        let max_db_size_mb = read("settings:max-db-mb", &base.max_db_size_mb.to_string())
            .parse::<i64>()
            .map(|v| if v >= 0 { v.min(102_400) as u32 } else { base.max_db_size_mb })
            .unwrap_or(base.max_db_size_mb);
        let catch_up = read(
            "settings:catch-up",
            &base.schedule_catch_up_hours.to_string(),
        )
        .parse::<i64>()
        .map(|v| v.clamp(0, 48) as u32)
        .unwrap_or(base.schedule_catch_up_hours);

        let mut agent_runtimes = Vec::new();
        for rt in &base.agent_runtimes {
            let prefix = format!("settings:rt:{}:", rt.id);
            let env_raw = read(&format!("{prefix}env"), &{
                rt.env
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            let mut env = std::collections::BTreeMap::new();
            for line in env_raw.lines() {
                if let Some(pos) = line.find('=') {
                    if pos > 0 {
                        let k = line[..pos].trim();
                        if !k.is_empty() {
                            env.insert(k.to_string(), line[pos + 1..].to_string());
                        }
                    }
                }
            }
            let runtime = AgentRuntime {
                id: rt.id.clone(),
                name: read(&format!("{prefix}name"), &rt.name),
                cli_id: read(&format!("{prefix}cli"), &rt.cli_id),
                command: read(&format!("{prefix}command"), &rt.command),
                model: read(&format!("{prefix}model"), &rt.model),
                env,
            };
            if !runtime.cli_id.is_empty() || !runtime.command.is_empty() || !runtime.name.is_empty() {
                agent_runtimes.push(runtime);
            }
        }
        let delivery_targets = self.collect_global_delivery_targets(cx);
        let mut next = base.clone();
        next.egress_proxy_url = proxy;
        next.http_timeout_seconds = timeout;
        next.max_runs_per_bot = max_runs;
        next.retention_days = retention_days;
        next.max_db_size_mb = max_db_size_mb;
        next.schedule_catch_up_hours = catch_up;
        next.agent_runtimes = agent_runtimes;
        next.delivery_targets = delivery_targets;
        Ok(next)
    }

    pub fn save_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = match self.collect_settings_from_inputs(cx) {
            Ok(next) => next,
            Err(err) => {
                self.toast(format!(
                    "{}：{err}",
                    t_en(self.language, "保存失败", "Save failed")
                ));
                return;
            }
        };
        self.save_prefs();
        self.bridge.save_settings(next);
        let _ = window;
        cx.notify();
    }

    pub fn discard_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_draft = None;
        self.settings_dirty = false;
        self.remove_inputs_with_prefix("settings:");
        self.toast(t_en(
            self.language,
            "已放弃未保存的设置修改",
            "Discarded unsaved settings",
        ));
        cx.notify();
    }

    pub fn render_settings_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !matches!(self.center, CenterMode::Settings) {
            return None;
        }
        let saved = self.settings.clone()?;
        let pal = *theme::palette(self.theme);
        let lang = self.language;
        let draft = self
            .settings_draft
            .clone()
            .unwrap_or_else(|| saved.clone());
        let vw = window.viewport_size().width.as_f32();
        let vh = window.viewport_size().height.as_f32();
        let w = 1040.0_f32.min(vw * 0.94);
        let max_h = 860.0_f32.min(vh - 32.0);

        // ---- sidebar ----
        let active_section = normalize_settings_section(&self.settings_section);
        let sections = [
            ("general", "sliders", t(lang, "通用")),
            ("runtime", "plug", t_en(lang, "Agent CLI 与环境", "Agent CLI & environments")),
            ("network", "globe", t_en(lang, "网络与安全", "Network & security")),
            ("delivery", "bell", t_en(lang, "通知与投递", "Notifications & delivery")),
            ("data", "history", t_en(lang, "运行与历史", "Execution & history")),
        ];
        let mut sidebar = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .w(px(190.))
            .flex_shrink_0()
            .child(
                div()
                    .px(px(10.))
                    .pb(px(10.))
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.ink)
                    .child(t_en(lang, "设置", "Settings")),
            );
        for (key, icon_name, label) in sections {
            let active = active_section == key;
            sidebar = sidebar.child(
                div()
                    .id(SharedString::from(format!("settings-nav-{key}")))
                    .h(px(34.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .bg(if active { pal.active_bg } else { crate::theme::clear() })
                    .hover(move |s| s.bg(pal.active_bg))
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if active { pal.ink } else { pal.ink_secondary })
                    .child(icons::icon(icon_name, 14., if active { pal.ink } else { pal.ink_secondary }))
                    .child(label)
                    .on_click(cx.listener(move |this, _ev, _window, cx| {
                        if this.settings_dirty {
                            if let Ok(collected) = this.collect_settings_from_inputs(cx) {
                                this.settings_draft = Some(collected);
                            }
                        }
                        this.dropdown = None;
                        this.settings_section = key.to_string();
                        if key == "runtime" {
                            this.ensure_agent_clis_loaded();
                        }
                        cx.notify();
                    })),
            );
        }

        let (section_title, section_subtitle) = match active_section {
            "runtime" => (
                t_en(lang, "Agent CLI 与共享环境", "Agent CLI & shared environments"),
                t_en(
                    lang,
                    "探测本机 CLI 并配置共享代理或环境变量，各 Bot 可单独覆盖。",
                    "Detect local CLIs and configure shared proxy or environment profiles.",
                ),
            ),
            "network" => (
                t_en(lang, "网络与安全", "Network & security"),
                t_en(
                    lang,
                    "配置全局出口代理、请求超时与内网访问策略。",
                    "Configure egress proxy, HTTP timeout, and private-network access.",
                ),
            ),
            "delivery" => (
                t_en(lang, "通知与投递", "Notifications & delivery"),
                t_en(
                    lang,
                    "管理此设备的桌面系统通知与飞书、钉钉、企业微信、推推和 Webhook 投递目标。",
                    "Manage desktop notifications and reusable Feishu, DingTalk, WeCom, Tuitui, and Webhook targets.",
                ),
            ),
            "data" => (
                t_en(lang, "运行与历史", "Execution & history"),
                t_en(
                    lang,
                    "管理历史记录保留策略、电源防休眠与唤醒后漏跑补执行窗口。",
                    "Manage run history retention, sleep prevention, and wake catch-up window.",
                ),
            ),
            _ => (
                t(lang, "通用"),
                t_en(
                    lang,
                    "管理界面语言、定时计划入口、本地存储、开机自启与版本更新。",
                    "Manage language, schedules, local storage, launch at login, and updates.",
                ),
            ),
        };

        // ---- main column ----
        let main = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pb(px(14.))
                    .border_b_1()
                    .border_color(pal.hairline)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_size(px(19.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(pal.ink)
                                    .child(section_title),
                            )
                            .child(ui::hint_text(section_subtitle, &pal)),
                    )
                    .child(
                        ui::icon_button("close-settings", "x", 16., &pal, Some(pal.ink_secondary))
                            .on_click(cx.listener(|this, _ev, _window, cx| {
                                if let Ok(collected) = this.collect_settings_from_inputs(cx) {
                                    if this.settings_dirty {
                                        this.settings_draft = Some(collected);
                                    }
                                }
                                this.close_settings();
                                cx.notify();
                            })),
                    ),
            );

        let mut scroll_content = div().flex().flex_col();

        match active_section {
            "runtime" => {
        // ===== runtime group =====
        let mut runtime_group = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .pb(px(12.));
        // detected CLIs
        let mut clis_bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .p(px(10.))
            .rounded(px(11.))
            .border_1()
            .border_color(pal.hairline)
            .bg(pal.well_bg);
        let probing = self.agent_clis.is_none() || self.probing_agent_clis;
        if probing {
            clis_bar = clis_bar
                .child(div().size(px(10.)).rounded(px(5.)).bg(pal.sky))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(pal.ink_muted)
                        .child(t_en(
                            lang,
                            "正在探测本机 Agent CLI…",
                            "Scanning local Agent CLIs…",
                        )),
                );
        } else {
            let clis = self.agent_clis.clone().unwrap_or_default();
            clis_bar = clis_bar.child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(pal.ink_muted)
                    .child(t_en(lang, "已探测", "Detected")),
            );
            if clis.is_empty() {
                clis_bar = clis_bar.child(
                    div()
                        .text_size(px(12.))
                        .text_color(pal.ink_muted)
                        .child(t_en(lang, "未探测到本机 CLI", "No local CLIs detected")),
                );
            }
            for cli in clis {
                let cli_id = cli.id.clone();
                let name = cli.name.clone();
                let command = cli.command.clone();
                clis_bar = clis_bar.child(
                    div()
                        .id(SharedString::from(format!("add-cli-{}", cli.id)))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(12.))
                        .border_1()
                        .border_color(pal.hairline_strong)
                        .bg(pal.sheet_elevated)
                        .cursor_pointer()
                        .hover(move |s| s.bg(pal.active_bg))
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(pal.ink)
                        .child(div().size(px(6.)).rounded(px(3.)).bg(pal.ok))
                        .child(name.clone())
                        .when(!cli.version.is_empty(), |this| {
                            this.child(
                                div()
                                    .font_family(theme::mono_font())
                                    .text_size(px(11.))
                                    .text_color(pal.ink_muted)
                                    .child(cli.version.clone()),
                            )
                        })
                        .on_click(cx.listener(move |this, _ev, _window, cx| {
                            let id = random_runtime_id();
                            if let Some(draft) = this.ensure_settings_draft() {
                                draft.agent_runtimes.push(AgentRuntime {
                                    id,
                                    name: name.clone(),
                                    cli_id: cli_id.clone(),
                                    command: command.clone(),
                                    model: String::new(),
                                    env: Default::default(),
                                });
                            }
                            this.settings_dirty = true;
                            cx.notify();
                        })),
                );
            }
            clis_bar = clis_bar.child(
                ui::button(
                    "rescan-clis",
                    t_en(lang, "重新探测", "Detect again"),
                    &pal,
                    ui::BtnKind::Ghost,
                    false,
                )
                .h(px(26.))
                .px(px(8.))
                .ml_auto()
                .child(icons::icon("refresh", 12., pal.ink_secondary))
                .on_click(cx.listener(|this, _ev, _window, cx| {
                    this.refresh_agent_clis();
                    cx.notify();
                })),
            );
        }
        runtime_group = runtime_group
            .child(clis_bar)
            .child(ui::hint_text(
                t_en(
                    lang,
                    "这里的环境变量会同时传给后台 Agent 和 AI 追问终端，Bot 自己的环境变量优先。每行一个 KEY=VALUE。",
                    "These variables are shared by background Agents and follow-up terminals. Bot-level values take precedence. One KEY=VALUE per line.",
                ),
                &pal,
            ))
            .child(
                ui::button(
                    "add-agent-runtime",
                    t_en(lang, "新增共享环境", "Add shared environment"),
                    &pal,
                    ui::BtnKind::Ghost,
                    false,
                )
                .self_start()
                .h(px(30.))
                .px(px(10.))
                .child(icons::icon("plus", 13., pal.ink_secondary))
                .on_click(cx.listener(|this, _ev, _window, cx| {
                    let id = random_runtime_id();
                    if let Some(draft) = this.ensure_settings_draft() {
                        draft.agent_runtimes.push(AgentRuntime {
                            id,
                            name: String::new(),
                            cli_id: String::new(),
                            command: String::new(),
                            model: String::new(),
                            env: Default::default(),
                        });
                    }
                    this.settings_dirty = true;
                    cx.notify();
                })),
            );

        if draft.agent_runtimes.is_empty() {
            runtime_group = runtime_group.child(ui::hint_text(
                t_en(
                    lang,
                    "还没有共享运行环境，点击上方已探测 CLI 或「新增共享环境」快速添加。",
                    "No shared runtime yet. Click a detected CLI above or add one manually.",
                ),
                &pal,
            ));
        }
        let runtimes = draft.agent_runtimes.clone();
        for rt in runtimes {
            let prefix = format!("settings:rt:{}:", rt.id);
            let env_default = rt
                .env
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("\n");
            let id_remove = rt.id.clone();
            let card = div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(12.))
                .rounded(px(11.))
                .border_1()
                .border_color(pal.hairline)
                .bg(pal.well_bg)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(pal.ink_secondary)
                                .child(if rt.name.is_empty() && rt.cli_id.is_empty() {
                                    t_en(lang, "共享环境", "Shared environment")
                                } else if rt.name.is_empty() {
                                    rt.cli_id.clone()
                                } else {
                                    rt.name.clone()
                                }),
                        )
                        .child(
                            ui::button(
                                SharedString::from(format!("rt-remove-{}", rt.id)),
                                t_en(lang, "移除", "Remove"),
                                &pal,
                                ui::BtnKind::Ghost,
                                false,
                            )
                            .h(px(24.))
                            .px(px(8.))
                            .on_click(cx.listener(move |this, _ev, _window, cx| {
                                if let Some(draft) = this.ensure_settings_draft() {
                                    draft.agent_runtimes.retain(|r| r.id != id_remove);
                                }
                                this.remove_inputs_with_prefix(&format!("settings:rt:{}:", id_remove));
                                this.settings_dirty = true;
                                cx.notify();
                            })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .child(div().w(px(220.)).child(self.settings_input(
                            &format!("{prefix}name"),
                            &rt.name,
                            &t_en(lang, "例如 公司代理", "e.g. Work proxy"),
                            false,
                            32.,
                            window,
                            cx,
                            t_en(lang, "环境名称", "Environment name"),
                            &pal,
                        )))
                        .child(div().w(px(160.)).child(self.settings_input(
                            &format!("{prefix}cli"),
                            &rt.cli_id,
                            "claude / codex / agy",
                            false,
                            32.,
                            window,
                            cx,
                            "CLI ID".to_string(),
                            &pal,
                        )))
                        .child(div().w(px(220.)).child(self.settings_input(
                            &format!("{prefix}command"),
                            &rt.command,
                            "/usr/local/bin/...",
                            false,
                            32.,
                            window,
                            cx,
                            t_en(lang, "可执行文件路径（可选）", "Executable path (optional)"),
                            &pal,
                        )))
                        .child(div().w(px(180.)).child(self.settings_input(
                            &format!("{prefix}model"),
                            &rt.model,
                            &t_en(lang, "留空使用 CLI 默认", "Leave blank for default"),
                            false,
                            32.,
                            window,
                            cx,
                            t_en(lang, "默认模型（可选）", "Default model (optional)"),
                            &pal,
                        ))),
                )
                .child(
                    div().w_full().child(
                        self.textarea_widget(
                            &format!("{prefix}env"),
                            &env_default,
                            "HTTP_PROXY=http://127.0.0.1:7890\nHTTPS_PROXY=http://127.0.0.1:7890",
                            2,
                            window,
                            cx,
                        ),
                    ),
                );
            runtime_group = runtime_group.child(card);
        }
        scroll_content = scroll_content.child(runtime_group);
            }
            "general" => {
        // ===== general group =====
        let general_group = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .pb(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .py(px(7.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(pal.ink)
                            .child(t_en(lang, "界面语言", "Language")),
                    )
                    .child(
                        ui::button(
                            "btn-language",
                            language_label(lang),
                            &pal,
                            ui::BtnKind::Normal,
                            false,
                        )
                        .on_click(cx.listener(|this, _ev, _window, cx| {
                            this.toggle_language(cx);
                        })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .py(px(7.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(pal.ink)
                                    .child(t(lang, "定时计划")),
                            )
                            .child(ui::hint_text(
                                t_en(
                                    lang,
                                    "管理各 Bot 的定时计划与运行时间",
                                    "Manage Bot schedules and run times",
                                ),
                                &pal,
                            )),
                    )
                    .child(
                        ui::button(
                            "btn-plans",
                            t_en(lang, "管理计划", "Manage schedules"),
                            &pal,
                            ui::BtnKind::Normal,
                            false,
                        )
                        .on_click(cx.listener(|this, _ev, _window, cx| {
                            this.navigate(CenterMode::Automations, cx);
                        })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .py(px(7.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w(px(0.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(pal.ink)
                                    .child(t_en(lang, "SQLite 本地存储", "SQLite local storage")),
                            )
                            .child(
                                div()
                                    .font_family(theme::mono_font())
                                    .text_size(px(12.))
                                    .text_color(pal.ink_muted)
                                    .child(
                                        self.status
                                            .as_ref()
                                            .map(|s| s.db_path.clone())
                                            .unwrap_or_default(),
                                    ),
                            ),
                    )
                    .child(
                        ui::button(
                            "btn-open-reports-settings",
                            t(lang, "报告目录"),
                            &pal,
                            ui::BtnKind::Normal,
                            false,
                        )
                        .on_click(cx.listener(|this, _ev, _window, _cx| {
                            this.bridge.open_reports_folder();
                        })),
                    ),
            )
            .when(crate::launch_agent::is_supported(), |this| {
                let launch_on = self.launch_at_login;
                this.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .py(px(7.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(pal.ink)
                                        .child(t_en(lang, "登录 macOS 时自动启动", "Launch at login")),
                                )
                                .child(ui::hint_text(
                                    t_en(
                                        lang,
                                        "通过用户级 LaunchAgent 在登录时自动启动 Faro，便于定时任务静默值守。",
                                        "Starts Faro automatically via a user LaunchAgent so scheduled Bots stay active.",
                                    ),
                                    &pal,
                                )),
                        )
                        .child(
                            ui::switch_control("glob-launch-at-login", launch_on, &pal).on_click(
                                cx.listener(move |this, _ev, _window, cx| {
                                    let target = !launch_on;
                                    match crate::launch_agent::set_enabled(target) {
                                        Ok(state) => {
                                            this.launch_at_login = state;
                                            let msg = if state {
                                                t_en(this.language, "已开启登录时自动启动", "Launch at login enabled")
                                            } else {
                                                t_en(this.language, "已关闭登录时自动启动", "Launch at login disabled")
                                            };
                                            this.toast(msg);
                                        }
                                        Err(err) => {
                                            this.toast(err);
                                        }
                                    }
                                    cx.notify();
                                }),
                            ),
                        ),
                )
            })
            .child({
                let auto_check = self.prefs.auto_check_updates;
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .py(px(7.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(pal.ink)
                                    .child(t_en(lang, "启动时检查更新", "Check for updates on startup")),
                            )
                            .child(ui::hint_text(
                                t_en(
                                    lang,
                                    "启动时检查一次 GitHub Releases，检测到新版本后仅在侧栏轻提示，不会自动重启。",
                                    "Checks GitHub Releases once on launch and shows a quiet sidebar badge when a new version is available.",
                                ),
                                &pal,
                            )),
                    )
                    .child(
                        ui::switch_control("glob-auto-check-updates", auto_check, &pal).on_click(
                            cx.listener(move |this, _ev, _window, cx| {
                                this.prefs.auto_check_updates = !auto_check;
                                this.prefs.save_async(&this.paths.data_dir);
                                cx.notify();
                            }),
                        ),
                    )
            })
            .child({
                let current_ver = env!("CARGO_PKG_VERSION");
                let tz_label = faro_core::config::local_tz_label();
                let checking = self.update_checking;
                let update_res = self.update_result.clone();
                let install_state = self.update_install.clone();
                let eligibility = self.update_eligibility.clone();
                let is_installing = matches!(
                    install_state,
                    crate::state::UpdateInstallState::Downloading { .. }
                        | crate::state::UpdateInstallState::Verifying
                        | crate::state::UpdateInstallState::Extracting
                        | crate::state::UpdateInstallState::Applying
                );
                let is_eligible = matches!(
                    eligibility,
                    faro_core::updater::UpdateEligibility::Eligible { .. }
                );

                let mut actions = div().flex().items_center().gap(px(8.));
                match &install_state {
                    crate::state::UpdateInstallState::Downloading { .. } => {
                        actions = actions.child(
                            ui::button(
                                "btn-cancel-update",
                                t_en(lang, "取消下载", "Cancel"),
                                &pal,
                                ui::BtnKind::Normal,
                                false,
                            )
                            .on_click(cx.listener(|this, _ev, _window, cx| {
                                this.cancel_self_update(cx);
                            })),
                        );
                    }
                    crate::state::UpdateInstallState::Verifying
                    | crate::state::UpdateInstallState::Extracting
                    | crate::state::UpdateInstallState::Applying => {}
                    crate::state::UpdateInstallState::Idle
                    | crate::state::UpdateInstallState::Failed(_) => {
                        if let Some(Ok(ref r)) = update_res {
                            if r.update_available {
                                let url = r.release_url.clone();
                                if is_eligible && r.asset.is_some() {
                                    actions = actions
                                        .child(
                                            ui::button(
                                                "btn-install-update",
                                                t_en(lang, "立即更新并重启", "Update & Restart"),
                                                &pal,
                                                ui::BtnKind::Primary,
                                                false,
                                            )
                                            .on_click(cx.listener(|this, _ev, _window, cx| {
                                                this.start_self_update(cx);
                                            })),
                                        )
                                        .child(
                                            ui::button(
                                                "btn-open-release-url",
                                                t_en(lang, "Release 页", "Release notes"),
                                                &pal,
                                                ui::BtnKind::Normal,
                                                false,
                                            )
                                            .on_click(cx.listener(move |_this, _ev, _window, cx| {
                                                cx.open_url(&url);
                                            })),
                                        );
                                } else {
                                    actions = actions.child(
                                        ui::button(
                                            "btn-open-release-url",
                                            t_en(lang, "前往下载", "Download"),
                                            &pal,
                                            ui::BtnKind::Primary,
                                            false,
                                        )
                                        .on_click(cx.listener(move |_this, _ev, _window, cx| {
                                            cx.open_url(&url);
                                        })),
                                    );
                                }
                            }
                        }
                        actions = actions.child(
                            ui::button(
                                "btn-check-updates",
                                if checking {
                                    t_en(lang, "检查中…", "Checking…")
                                } else {
                                    t_en(lang, "检查更新", "Check for updates")
                                },
                                &pal,
                                ui::BtnKind::Normal,
                                checking || is_installing,
                            )
                            .on_click(cx.listener(|this, _ev, _window, cx| {
                                this.trigger_update_check(false);
                                cx.notify();
                            })),
                        );
                    }
                }

                let progress_ratio: Option<f32> = match &install_state {
                    crate::state::UpdateInstallState::Downloading { received, total }
                        if *total > 0 =>
                    {
                        Some((*received as f32 / *total as f32).clamp(0.0, 1.0))
                    }
                    _ => None,
                };

                let status_line: Option<(String, gpui::Rgba)> = match &install_state {
                    crate::state::UpdateInstallState::Downloading { received, total } => {
                        let rec_mb = *received as f64 / (1024.0 * 1024.0);
                        let msg = if *total > 0 {
                            let tot_mb = *total as f64 / (1024.0 * 1024.0);
                            let pct = ((*received as f64 / *total as f64) * 100.0).min(100.0);
                            if lang == crate::i18n::UiLanguage::En {
                                format!("Downloading update… {pct:.0}% ({rec_mb:.1} / {tot_mb:.1} MB)")
                            } else {
                                format!("正在下载更新… {pct:.0}%（{rec_mb:.1} / {tot_mb:.1} MB）")
                            }
                        } else if lang == crate::i18n::UiLanguage::En {
                            format!("Downloading update… {rec_mb:.1} MB")
                        } else {
                            format!("正在下载更新… {rec_mb:.1} MB")
                        };
                        Some((msg, pal.sky))
                    }
                    crate::state::UpdateInstallState::Verifying => Some((
                        t_en(
                            lang,
                            "正在校验 SHA-256、代码签名与公证票据…",
                            "Verifying SHA-256, code signature, and notarization…",
                        )
                        .to_string(),
                        pal.sky,
                    )),
                    crate::state::UpdateInstallState::Extracting => Some((
                        t_en(lang, "正在解压更新包…", "Extracting update bundle…").to_string(),
                        pal.sky,
                    )),
                    crate::state::UpdateInstallState::Applying => Some((
                        t_en(
                            lang,
                            "校验通过，正在原地替换应用并重启…",
                            "Verified. Applying update and relaunching…",
                        )
                        .to_string(),
                        pal.ok,
                    )),
                    crate::state::UpdateInstallState::Failed(err) => Some((
                        if lang == crate::i18n::UiLanguage::En {
                            format!("Update failed: {err}")
                        } else {
                            format!("更新失败：{err}")
                        },
                        pal.crit,
                    )),
                    crate::state::UpdateInstallState::Idle => match &update_res {
                        Some(Ok(r)) if r.update_available => Some((
                            if lang == crate::i18n::UiLanguage::En {
                                format!("New version available: v{}", r.latest)
                            } else {
                                format!("发现新版本：v{}", r.latest)
                            },
                            pal.amber,
                        )),
                        Some(Ok(_)) => Some((
                            t_en(lang, "当前已是最新版本", "You are on the latest version")
                                .to_string(),
                            pal.ok,
                        )),
                        Some(Err(err)) => Some((
                            if lang == crate::i18n::UiLanguage::En {
                                format!("Update check failed: {err}")
                            } else {
                                format!("检查更新失败：{err}")
                            },
                            pal.crit,
                        )),
                        None => None,
                    },
                };

                let fallback_reason: Option<String> = match (&install_state, &update_res) {
                    (
                        crate::state::UpdateInstallState::Idle,
                        Some(Ok(r)),
                    ) if r.update_available => {
                        if r.asset.is_none() {
                            Some(
                                t_en(
                                    lang,
                                    "该版本未附带 .app.zip 在线更新包，请点击「前往下载」手动安装。",
                                    "This release has no .app.zip archive for in-app updates; download manually.",
                                )
                                .to_string(),
                            )
                        } else if let faro_core::updater::UpdateEligibility::Ineligible {
                            reason_zh,
                            reason_en,
                        } = &eligibility
                        {
                            Some(if lang == crate::i18n::UiLanguage::En {
                                reason_en.clone()
                            } else {
                                reason_zh.clone()
                            })
                        } else {
                            None
                        }
                    }
                    _ => None,
                };

                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .py(px(7.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .flex_1()
                            .min_w(px(0.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(pal.ink)
                                    .child(t_en(lang, "版本与更新", "Version & Updates")),
                            )
                            .child(
                                div()
                                    .font_family(theme::mono_font())
                                    .text_size(px(12.))
                                    .text_color(pal.ink_muted)
                                    .child(if lang == crate::i18n::UiLanguage::En {
                                        format!("Faro v{current_ver} · Local timezone {tz_label} · GitHub Releases")
                                    } else {
                                        format!("Faro v{current_ver} · 本地时区 {tz_label} · GitHub Releases")
                                    }),
                            )
                            .when_some(status_line, |this, (msg, color)| {
                                this.child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(color)
                                        .child(msg),
                                )
                            })
                            .when_some(progress_ratio, |this, ratio| {
                                let fill_w = (ratio * 240.0).max(4.0);
                                this.child(
                                    div()
                                        .w(px(240.))
                                        .h(px(5.))
                                        .mt(px(2.))
                                        .rounded(px(99.))
                                        .bg(pal.well_bg)
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .h_full()
                                                .w(px(fill_w))
                                                .rounded(px(99.))
                                                .bg(pal.sky),
                                        ),
                                )
                            })
                            .when_some(fallback_reason, |this, note| {
                                this.child(ui::hint_text(note, &pal))
                            }),
                    )
                    .child(actions)
            });
        scroll_content = scroll_content.child(general_group);
            }
            "data" => {
        // ===== data & execution group =====
        let keep_run = draft.keep_awake_while_running;
        let keep_watch = draft.keep_awake_on_ac_watch;
        let data_group = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .pb(px(12.))
            .child(ui::field_wrap(
                t_en(
                    lang,
                    "历史数据保留天数（默认 30，0 不限制）",
                    "Data retention days (default 30, 0 = unlimited)",
                ),
                &pal,
                self.settings_input(
                    "settings:retention-days",
                    &draft.retention_days.to_string(),
                    "30",
                    false,
                    38.,
                    window,
                    cx,
                    String::new(),
                    &pal,
                ),
            ))
            .child(ui::field_wrap(
                t_en(
                    lang,
                    "每个 Bot 自动保留历史条数（0 不限制）",
                    "History runs kept per Bot (0 = unlimited)",
                ),
                &pal,
                self.settings_input(
                    "settings:max-runs",
                    &draft.max_runs_per_bot.to_string(),
                    "30",
                    false,
                    38.,
                    window,
                    cx,
                    String::new(),
                    &pal,
                ),
            ))
            .child(ui::field_wrap(
                t_en(
                    lang,
                    "数据库体积上限（MB，默认 256，0 不限制）",
                    "Database size limit (MB, default 256, 0 = unlimited)",
                ),
                &pal,
                self.settings_input(
                    "settings:max-db-mb",
                    &draft.max_db_size_mb.to_string(),
                    "256",
                    false,
                    38.,
                    window,
                    cx,
                    String::new(),
                    &pal,
                ),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .py(px(7.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(pal.ink)
                                    .child(t(lang, "任务运行期间阻止系统休眠")),
                            )
                            .child(ui::hint_text(
                                t(lang, "开启后仍允许锁屏和关闭显示器，仅防止长任务因系统空闲休眠中断。"),
                                &pal,
                            )),
                    )
                    .child(
                        ui::switch_control("glob-keep-awake-run", keep_run, &pal).on_click(
                            cx.listener(move |this, _ev, _window, cx| {
                                if let Some(d) = this.ensure_settings_draft() {
                                    d.keep_awake_while_running = !keep_run;
                                }
                                this.settings_dirty = true;
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .py(px(7.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(pal.ink)
                                    .child(t(lang, "锁屏值守模式（仅接通电源时）")),
                            )
                            .child(ui::hint_text(
                                t(lang, "只要存在启用的定时计划且正在充电，锁屏后也保持调度活跃。合盖拔电深度休眠仍受硬件限制。"),
                                &pal,
                            )),
                    )
                    .child(
                        ui::switch_control("glob-keep-awake-watch", keep_watch, &pal).on_click(
                            cx.listener(move |this, _ev, _window, cx| {
                                if let Some(d) = this.ensure_settings_draft() {
                                    d.keep_awake_on_ac_watch = !keep_watch;
                                }
                                this.settings_dirty = true;
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .child(ui::field_wrap(
                t(lang, "唤醒后漏跑补执行窗口（小时，0=不补跑）"),
                &pal,
                self.settings_input(
                    "settings:catch-up",
                    &draft.schedule_catch_up_hours.to_string(),
                    "6",
                    false,
                    38.,
                    window,
                    cx,
                    String::new(),
                    &pal,
                ),
            ))
            .child({
                let stats = &self.storage_stats;
                let size_str = format_bytes(stats.db_bytes);
                let sub = if stats.freelist_bytes >= 64 * 1024 {
                    if lang == crate::i18n::UiLanguage::En {
                        format!(
                            "{size_str} · {} reclaimable",
                            format_bytes(stats.freelist_bytes)
                        )
                    } else {
                        format!(
                            "{size_str} · 可回收 {}",
                            format_bytes(stats.freelist_bytes)
                        )
                    }
                } else if lang == crate::i18n::UiLanguage::En {
                    format!(
                        "{size_str} · {} runs · {} obs",
                        stats.runs_total, stats.observations_total
                    )
                } else {
                    format!(
                        "{size_str} · {} 条运行 · {} 条采集",
                        stats.runs_total, stats.observations_total
                    )
                };
                let busy = self.compacting_storage;
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .pt(px(8.))
                    .mt(px(4.))
                    .border_t_1()
                    .border_color(pal.hairline)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(pal.ink)
                                    .child(t_en(lang, "本地数据库", "Local database")),
                            )
                            .child(ui::hint_text(sub, &pal)),
                    )
                    .child(
                        ui::button(
                            "settings-compact-db",
                            if busy {
                                t_en(lang, "清理压缩中…", "Compacting…")
                            } else {
                                t_en(lang, "立即清理并压缩", "Clean & Compact")
                            },
                            &pal,
                            ui::BtnKind::Normal,
                            busy,
                        )
                        .on_click(cx.listener(|this, _ev, _window, cx| {
                            if !this.compacting_storage {
                                this.compacting_storage = true;
                                this.bridge.compact_storage();
                                cx.notify();
                            }
                        })),
                    )
            });
        scroll_content = scroll_content.child(data_group);
            }
            "network" => {
        // ===== network group =====
        let proxy_filters = draft.proxy_filters_destinations;
        let allow_private = draft.allow_private_network;
        let network_group = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .pb(px(12.))
            .child(ui::field_wrap(
                t_en(
                    lang,
                    "HTTPS 出口代理（例如 http://127.0.0.1:7890）",
                    "HTTPS egress proxy (e.g. http://127.0.0.1:7890)",
                ),
                &pal,
                self.settings_input(
                    "settings:proxy",
                    &draft.egress_proxy_url,
                    "",
                    false,
                    38.,
                    window,
                    cx,
                    String::new(),
                    &pal,
                ),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        ui::checkbox_control(
                            "glob-proxy-filters",
                            proxy_filters,
                            &pal,
                            t_en(lang, "代理限制私网目标", "Proxy blocks private-network targets"),
                        )
                        .on_click(cx.listener(move |this, _ev, _window, cx| {
                            if let Some(d) = this.ensure_settings_draft() {
                                d.proxy_filters_destinations = !proxy_filters;
                            }
                            this.settings_dirty = true;
                            cx.notify();
                        })),
                    )
                    .child(ui::hint_text(
                        t_en(
                            lang,
                            "代理解析域名时，仅在代理已配置为阻止访问私网和环回地址的情况下启用。",
                            "Enable only when your proxy resolves DNS and blocks private/loopback destinations.",
                        ),
                        &pal,
                    )),
            )
            .child(ui::field_wrap(
                t_en(lang, "默认 HTTP 超时（秒）", "Default HTTP timeout (seconds)"),
                &pal,
                self.settings_input(
                    "settings:timeout",
                    &draft.http_timeout_seconds.to_string(),
                    "20",
                    false,
                    38.,
                    window,
                    cx,
                    String::new(),
                    &pal,
                ),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .py(px(7.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(pal.ink)
                                    .child(t_en(lang, "允许访问内网或环回地址", "Allow private or loopback addresses")),
                            )
                            .child(ui::hint_text(
                                t_en(
                                    lang,
                                    "默认关闭防 SSRF。仅当 Bot 需要监控内网自建服务时开启。",
                                    "Private-network access is blocked by default to prevent SSRF. Enable only if Bots monitor internal services.",
                                ),
                                &pal,
                            )),
                    )
                    .child(
                        ui::switch_control("glob-private", allow_private, &pal).on_click(
                            cx.listener(move |this, _ev, _window, cx| {
                                if let Some(d) = this.ensure_settings_draft() {
                                    d.allow_private_network = !allow_private;
                                }
                                this.settings_dirty = true;
                                cx.notify();
                            }),
                        ),
                    ),
            );
        scroll_content = scroll_content.child(network_group);
            }
            "delivery" => {
        // ===== notifications & delivery group =====
        let notice_val = self.prefs.notices.clone();
        let notice_label = match notice_val.as_str() {
            "errors" => t_en(lang, "仅失败或部分完成", "Failures and partial runs only"),
            "all" => t_en(lang, "所有新结果", "All new results"),
            _ => t_en(lang, "关闭", "Off"),
        };
        let lang_notice = lang;
        let notice_select = self.select_control(
            "desktop-notice",
            notice_label,
            move || {
                [
                    ("off", t_en(lang_notice, "关闭", "Off")),
                    ("errors", t_en(lang_notice, "仅失败或部分完成", "Failures and partial runs only")),
                    ("all", t_en(lang_notice, "所有新结果", "All new results")),
                ]
                .into_iter()
                .map(|(value, label)| crate::state::DropdownOption {
                    value: value.to_string(),
                    label: label.to_string(),
                    on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                        this.prefs.notices = value.to_string();
                        this.settings_dirty = true;
                        cx.notify();
                    }),
                })
                .collect()
            },
            cx,
        );
        let delivery_section = self.render_global_delivery_section(window, cx);
        let delivery_group = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .pb(px(12.))
            .child(
                div()
                    .pb(px(14.))
                    .border_b_1()
                    .border_color(pal.hairline)
                    .child(ui::field_wrap(
                        t_en(lang, "系统通知 · 此设备", "System notifications · this device"),
                        &pal,
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(notice_select)
                            .child(ui::hint_text(
                                t_en(
                                    lang,
                                    "只显示 Bot 名称和状态。收件箱中的旧记录不会触发提醒。",
                                    "Shows only Bot name and status. Older inbox entries will not alert.",
                                ),
                                &pal,
                            )),
                    )),
            )
            .child(delivery_section);
        scroll_content = scroll_content.child(delivery_group);
            }
            _ => {}
        }

        // Save bar
        let dirty = self.settings_dirty;
        let save_bar = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .p(px(10.))
            .px(px(14.))
            .mt(px(8.))
            .rounded(px(12.))
            .border_1()
            .border_color(if dirty { pal.amber } else { pal.hairline })
            .bg(pal.sheet_bg)
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(if dirty {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if dirty { pal.amber } else { pal.ink_muted })
                    .child(if dirty {
                        t_en(lang, "未保存（保存后生效）", "Unsaved changes (save to apply)")
                    } else {
                        t_en(lang, "当前配置已保存", "All settings saved")
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .when(dirty, |this| {
                        this.child(
                            ui::button(
                                "discard-global-settings",
                                t_en(lang, "放弃", "Discard"),
                                &pal,
                                ui::BtnKind::Ghost,
                                false,
                            )
                            .on_click(cx.listener(|this, _ev, _window, cx| {
                                this.discard_settings(cx);
                            })),
                        )
                    })
                    .child(
                        ui::button(
                            "save-global-settings",
                            t_en(lang, "保存设置", "Save settings"),
                            &pal,
                            ui::BtnKind::Primary,
                            false,
                        )
                        .on_click(cx.listener(|this, _ev, window, cx| {
                            this.save_settings(window, cx);
                        })),
                    ),
            );

        // The scroll content is appended to main after rebuilding main with children.
        let main = main
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .pt(px(12.))
                    .pr(px(6.))
                    .child(scroll_content)
                    .overflow_y_scrollbar()
                    .id(SharedString::from(format!("settings-scroll-{active_section}"))),
            )
            .child(save_bar);

        let panel = div()
            .id("settings-panel")
            .w(px(w))
            .max_h(px(max_h))
            .h(px(max_h))
            .p(px(20.))
            .rounded(px(20.))
            .border_1()
            .border_color(pal.sheet_border)
            .bg(pal.sheet_bg)
            .shadow_lg()
            .flex()
            .gap(px(18.))
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _window, cx| {
                cx.stop_propagation();
            })
            .child(sidebar)
            .child(main);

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
                .child(ui::animate_modal_card("modal-anim-settings", panel.into_any_element()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _window, cx| {
                        if this.settings_dirty {
                            if let Ok(collected) = this.collect_settings_from_inputs(cx) {
                                this.settings_draft = Some(collected);
                            }
                        }
                        this.close_settings();
                        cx.notify();
                    }),
                )
                .into_any_element(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn settings_input(
        &mut self,
        key: &str,
        value: &str,
        placeholder: &str,
        masked: bool,
        height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
        label: String,
        pal: &Palette,
    ) -> AnyElement {
        let input = self.input_widget(key, value, placeholder, masked, height, window, cx);
        if label.is_empty() {
            input
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(pal.ink_muted)
                        .child(label),
                )
                .child(input)
                .into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::normalize_settings_section;

    #[test]
    fn normalize_settings_section_maps_known_and_unknown_keys() {
        assert_eq!(normalize_settings_section("general"), "general");
        assert_eq!(normalize_settings_section("runtime"), "runtime");
        assert_eq!(normalize_settings_section("network"), "network");
        assert_eq!(normalize_settings_section("delivery"), "delivery");
        assert_eq!(normalize_settings_section("data"), "data");
        assert_eq!(normalize_settings_section(""), "general");
        assert_eq!(normalize_settings_section("unknown"), "general");
    }
}
