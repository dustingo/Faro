use gpui::{
    div, px, AnyElement, Context, FontWeight, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window,
};

use crate::i18n::{t, t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::state::AppState;
use crate::theme::{self, Palette};
use crate::ui;

#[derive(Clone, Copy)]
pub struct DeliveryChannelMeta {
    pub id: &'static str,
    pub label: &'static str,
    pub label_en: &'static str,
    pub placeholder: &'static str,
}

pub const DELIVERY_CHANNELS: &[DeliveryChannelMeta] = &[
    DeliveryChannelMeta {
        id: "feishu",
        label: "飞书",
        label_en: "Feishu / Lark",
        placeholder: "https://open.feishu.cn/open-apis/bot/v2/hook/...",
    },
    DeliveryChannelMeta {
        id: "dingtalk",
        label: "钉钉",
        label_en: "DingTalk",
        placeholder: "https://oapi.dingtalk.com/robot/send?access_token=...",
    },
    DeliveryChannelMeta {
        id: "wecom",
        label: "企业微信",
        label_en: "WeCom",
        placeholder: "https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=...",
    },
    DeliveryChannelMeta {
        id: "slack",
        label: "Slack",
        label_en: "Slack",
        placeholder: "https://hooks.slack.com/services/T.../B.../...",
    },
    DeliveryChannelMeta {
        id: "discord",
        label: "Discord",
        label_en: "Discord",
        placeholder: "https://discord.com/api/webhooks/...",
    },
    DeliveryChannelMeta {
        id: "telegram",
        label: "Telegram",
        label_en: "Telegram",
        placeholder: "Chat ID（例如 -1001234567890）",
    },
    DeliveryChannelMeta {
        id: "bark",
        label: "Bark（iOS 推送）",
        label_en: "Bark (iOS Push)",
        placeholder: "https://api.day.app/<device_key>",
    },
    DeliveryChannelMeta {
        id: "tuitui",
        label: "推推机器人",
        label_en: "Tuitui Bot",
        placeholder: "账号、UID 或群组 ID",
    },
    DeliveryChannelMeta {
        id: "generic",
        label: "通用 Webhook",
        label_en: "Generic Webhook",
        placeholder: "https://your-service.example.com/webhook",
    },
];

fn channel_meta(channel: &str) -> &'static DeliveryChannelMeta {
    DELIVERY_CHANNELS
        .iter()
        .find(|c| c.id == channel)
        .unwrap_or_else(|| DELIVERY_CHANNELS.last().expect("non-empty channels"))
}

fn channel_label(lang: UiLanguage, ch: &DeliveryChannelMeta) -> String {
    if lang == UiLanguage::En {
        ch.label_en.to_string()
    } else {
        ch.label.to_string()
    }
}

fn random_suffix() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{:x}", (nanos as u64) & 0xffffff)
}

impl AppState {
    pub fn ensure_settings_draft(&mut self) -> Option<&mut AppSettings> {
        if self.settings_draft.is_none() {
            self.settings_draft = self.settings.clone();
        }
        self.settings_draft.as_mut()
    }

    pub fn render_global_delivery_section(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = *theme::palette(self.theme);
        let lang = self.language;
        let targets = self
            .settings_draft
            .clone()
            .or_else(|| self.settings.clone())
            .map(|s| s.delivery_targets)
            .unwrap_or_default();

        let mut grid = div().flex().flex_col().gap(px(10.)).child(
            div()
                .text_size(px(13.))
                .text_color(pal.ink_muted)
                .child(t_en(
                    lang,
                    "统一维护 Webhook 投递目标，一个渠道可添加多个群或接收端，Bot 侧直接下拉选用。",
                    "Manage webhook targets centrally. Add multiple endpoints per channel and pick them per Bot.",
                )),
        );

        for ch in DELIVERY_CHANNELS {
            let ch_targets: Vec<DeliveryTarget> = targets
                .iter()
                .filter(|t| t.channel == ch.id)
                .cloned()
                .collect();
            let count_label = if lang == UiLanguage::En {
                format!(
                    "{} target{}",
                    ch_targets.len(),
                    if ch_targets.len() == 1 { "" } else { "s" }
                )
            } else {
                format!("{} 个目标", ch_targets.len())
            };
            let mut card = div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(12.))
                .px(px(12.))
                .rounded(px(9.))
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
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(pal.ink)
                                        .child(channel_label(lang, ch)),
                                )
                                .child(ui::mono_pill(count_label, &pal, None)),
                        )
                        .child(
                            ui::button(
                                SharedString::from(format!("add-dt-{}", ch.id)),
                                t_en(lang, "添加目标", "Add target"),
                                &pal,
                                ui::BtnKind::Ghost,
                                false,
                            )
                            .h(px(26.))
                            .px(px(10.))
                            .child(icons::icon("plus", 12., pal.ink_secondary))
                            .on_click(cx.listener(move |this, _ev, _window, cx| {
                                let id = format!("dt_{}_{}", ch.id, random_suffix());
                                if let Some(draft) = this.ensure_settings_draft() {
                                    draft.delivery_targets.push(DeliveryTarget {
                                        id,
                                        name: String::new(),
                                        channel: ch.id.to_string(),
                                        url: String::new(),
                                        app_id: String::new(),
                                        app_secret: String::new(),
                                        target_kind: "account".to_string(),
                                        target: String::new(),
                                        enabled: true,
                                    });
                                }
                                this.settings_dirty = true;
                                cx.notify();
                            })),
                        ),
                );
            for target in ch_targets {
                card = card.child(self.render_delivery_target_row(&target, &pal, window, cx));
            }
            grid = grid.child(card);
        }
        grid.into_any_element()
    }

    fn render_delivery_target_row(
        &mut self,
        target: &DeliveryTarget,
        pal: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.language;
        let meta = channel_meta(&target.channel);
        let id = target.id.clone();
        let key = |field: &str| format!("settings:dt:{}:{field}", target.id);
        let name_input = self.input_widget(
            &key("name"),
            &target.name,
            &t_en(lang, "目标名称", "Target name"),
            false,
            34.,
            window,
            cx,
        );
        let mut row = div().flex().flex_wrap().items_center().gap(px(6.));
        if target.channel == "tuitui" {
            let app_id = self.input_widget(&key("app_id"), &target.app_id, "App ID", false, 34., window, cx);
            let app_secret = self.input_widget(
                &key("app_secret"),
                &target.app_secret,
                "App Secret",
                true,
                34.,
                window,
                cx,
            );
            let kind = target.target_kind.clone();
            let kind_label = match kind.as_str() {
                "uid" => t_en(lang, "UID", "UID"),
                "group" => t_en(lang, "群组", "Group"),
                _ => t_en(lang, "账号", "Account"),
            };
            let tid = target.id.clone();
            let lang_c = lang;
            let kind_select = self.select_control(
                SharedString::from(format!("dt-kind-{}", target.id)),
                kind_label,
                move || {
                    let tid = tid.clone();
                    ["account", "uid", "group"]
                        .into_iter()
                        .map(|value| {
                            let label = match value {
                                "uid" => t_en(lang_c, "UID", "UID"),
                                "group" => t_en(lang_c, "群组", "Group"),
                                _ => t_en(lang_c, "账号", "Account"),
                            };
                            let tid = tid.clone();
                            crate::state::DropdownOption {
                                value: value.to_string(),
                                label: label.to_string(),
                                on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                    if let Some(draft) = this.ensure_settings_draft() {
                                        if let Some(t) = draft.delivery_targets.iter_mut().find(|t| t.id == tid) {
                                            t.target_kind = value.to_string();
                                        }
                                    }
                                    this.settings_dirty = true;
                                    cx.notify();
                                }),
                            }
                        })
                        .collect()
                },
                cx,
            );
            let target_input = self.input_widget(
                &key("target"),
                &target.target,
                meta.placeholder,
                false,
                34.,
                window,
                cx,
            );
            row = row
                .child(div().flex_1().min_w(px(110.)).child(name_input))
                .child(div().flex_1().min_w(px(110.)).child(app_id))
                .child(div().flex_1().min_w(px(110.)).child(app_secret))
                .child(div().w(px(92.)).child(kind_select))
                .child(div().flex_1().min_w(px(130.)).child(target_input));
        } else if target.channel == "telegram" {
            let bot_token = self.input_widget(
                &key("app_secret"),
                &target.app_secret,
                "Bot Token (123456:ABC...)",
                true,
                34.,
                window,
                cx,
            );
            let chat_id = self.input_widget(
                &key("target"),
                &target.target,
                meta.placeholder,
                false,
                34.,
                window,
                cx,
            );
            let api_base = self.input_widget(
                &key("url"),
                &target.url,
                &t_en(
                    lang,
                    "可选 API 域名（默认 api.telegram.org）",
                    "Optional API base URL (default api.telegram.org)",
                ),
                false,
                34.,
                window,
                cx,
            );
            row = row
                .child(div().flex_1().min_w(px(110.)).child(name_input))
                .child(div().flex_1().min_w(px(150.)).child(bot_token))
                .child(div().flex_1().min_w(px(120.)).child(chat_id))
                .child(div().flex_1().min_w(px(150.)).child(api_base));
        } else {
            let url_input = self.input_widget(
                &key("url"),
                &target.url,
                meta.placeholder,
                true,
                34.,
                window,
                cx,
            );
            row = row
                .child(div().flex_1().min_w(px(140.)).child(name_input))
                .child(div().flex_1().min_w(px(200.)).child(url_input));
        }
        let enabled = target.enabled;
        let tid_toggle = target.id.clone();
        row = row.child(
            ui::switch_control(
                SharedString::from(format!("dt-enabled-{}", target.id)),
                enabled,
                pal,
            )
            .on_click(cx.listener(move |this, _ev, _window, cx| {
                if let Some(draft) = this.ensure_settings_draft() {
                    if let Some(t) = draft.delivery_targets.iter_mut().find(|t| t.id == tid_toggle) {
                        t.enabled = !t.enabled;
                    }
                }
                this.settings_dirty = true;
                cx.notify();
            })),
        );
        let id_del = target.id.clone();
        row = row.child(
            ui::icon_button(
                SharedString::from(format!("dt-del-{}", target.id)),
                "trash",
                13.,
                pal,
                Some(pal.ink_muted),
            )
            .on_click(cx.listener(move |this, _ev, _window, cx| {
                if let Some(draft) = this.ensure_settings_draft() {
                    draft.delivery_targets.retain(|t| t.id != id_del);
                }
                this.remove_inputs_with_prefix(&format!("settings:dt:{}:", id_del));
                this.settings_dirty = true;
                cx.notify();
            })),
        );
        let _ = id;
        row.into_any_element()
    }

    pub fn collect_global_delivery_targets(&self, cx: &gpui::App) -> Vec<DeliveryTarget> {
        let Some(draft) = self.settings_draft.as_ref().or(self.settings.as_ref()) else {
            return Vec::new();
        };
        let mut counters: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let mut out = Vec::new();
        for t in &draft.delivery_targets {
            let read = |field: &str, fallback: &str| -> String {
                let key = format!("settings:dt:{}:{}", t.id, field);
                if self.inputs.contains_key(&key) {
                    self.inputs
                        .get(&key)
                        .map(|i| i.value(cx).trim().to_string())
                        .unwrap_or_else(|| fallback.to_string())
                } else {
                    fallback.to_string()
                }
            };
            let name = read("name", &t.name);
            let url = read("url", &t.url);
            let app_id = read("app_id", &t.app_id);
            let app_secret = read("app_secret", &t.app_secret);
            let target = read("target", &t.target);
            if name.is_empty()
                && url.is_empty()
                && app_id.is_empty()
                && app_secret.is_empty()
                && target.is_empty()
            {
                continue;
            }
            let count = counters.entry(t.channel.clone()).or_insert(0);
            *count += 1;
            let meta = channel_meta(&t.channel);
            let fallback_name = if self.language == UiLanguage::En {
                format!("{} target {}", meta.label_en, *count)
            } else {
                format!("{} 目标 {}", meta.label, *count)
            };
            out.push(DeliveryTarget {
                id: t.id.clone(),
                name: if name.is_empty() { fallback_name } else { name },
                channel: t.channel.clone(),
                url,
                app_id,
                app_secret,
                target_kind: t.target_kind.clone(),
                target,
                enabled: t.enabled,
            });
        }
        out
    }

    // ---------- Bot inspector delivery section ----------

    pub fn render_bot_delivery_fields(
        &mut self,
        bot_id: &str,
        pal: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.language;
        let Some(draft) = self.edit_draft.clone().filter(|d| d.bot_id == bot_id) else {
            return div().into_any_element();
        };
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id).cloned() else {
            return div().into_any_element();
        };
        let spec = draft.spec.clone().unwrap_or_else(|| spec_of(&bot));
        let config = draft.config.clone().unwrap_or_else(|| bot.config.clone());
        let legacy = spec.sources.iter().any(|s| s.adapter == "legacy");
        let route = spec.routes.first().cloned().unwrap_or_default();
        let targets = self
            .settings
            .as_ref()
            .map(|s| s.delivery_targets.clone())
            .unwrap_or_default();
        let channels: Vec<String> = if legacy {
            config.notify_channels.clone()
        } else {
            route.channels.clone()
        };
        let keep_file = channels.iter().any(|c| c == "file") || channels.is_empty();
        let external_ids: Vec<String> = channels
            .iter()
            .filter(|c| *c != "file")
            .cloned()
            .collect();


        let mut section = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.ink_muted)
                    .child(t(lang, "投递规则")),
            );

        if !legacy {
            let mode = if route.mode == "always" { "always" } else { "alerts" };
            let mode_label = if mode == "always" {
                t_en(lang, "每次运行都投递结果（日报 / 巡检模式）", "Deliver every run result (Daily digest)")
            } else {
                t_en(lang, "仅异常 / 命中规则时投递（监控告警）", "Only on alerts / matched rules (Monitoring)")
            };
            let bot_id_mode = bot_id.to_string();
            let spec_for_cb = spec.clone();
            let mode_select = self.select_control(
                "route-mode",
                mode_label,
                move || {
                    let bot_id_a = bot_id_mode.clone();
                    let bot_id_b = bot_id_mode.clone();
                    let spec_cb = spec_for_cb.clone();
                    let spec_cb2 = spec_for_cb.clone();
                    vec![
                        crate::state::DropdownOption {
                            value: "alerts".into(),
                            label: t_en(lang, "仅异常 / 命中规则时投递（监控告警）", "Only on alerts / matched rules (Monitoring)").to_string(),
                            on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                if let Some(d) = this.edit_draft.as_mut().filter(|d| d.bot_id == bot_id_a) {
                                    let s = d.spec.get_or_insert_with(|| spec_cb.clone());
                                    if s.routes.is_empty() { s.routes.push(RouteSpec::default()); }
                                    s.routes[0].mode = "alerts".into();
                                    if s.routes[0].dedupe == "none" { s.routes[0].dedupe = "fingerprint".into(); }
                                }
                                cx.notify();
                            }),
                        },
                        crate::state::DropdownOption {
                            value: "always".into(),
                            label: t_en(lang, "每次运行都投递结果（日报 / 巡检模式）", "Deliver every run result (Daily digest)").to_string(),
                            on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                if let Some(d) = this.edit_draft.as_mut().filter(|d| d.bot_id == bot_id_b) {
                                    let s = d.spec.get_or_insert_with(|| spec_cb2.clone());
                                    if s.routes.is_empty() { s.routes.push(RouteSpec::default()); }
                                    s.routes[0].mode = "always".into();
                                    s.routes[0].dedupe = "none".into();
                                }
                                cx.notify();
                            }),
                        },
                    ]
                },
                cx,
            );
            section = section.child(ui::field_wrap(
                t_en(lang, "投递模式", "Delivery mode"),
                pal,
                mode_select,
            ));
            if mode == "always" {
                let always_dedupe = if route.dedupe == "day" { "day" } else { "none" };
                let label = if always_dedupe == "day" {
                    t_en(lang, "每天最多推送一次", "At most once per day")
                } else {
                    t_en(lang, "每次运行都推送", "Every run")
                };
                let bot_id_a = bot_id.to_string();
                let bot_id_b = bot_id.to_string();
                let spec_cb = spec.clone();
                let spec_cb2 = spec.clone();
                let dedupe_select = self.select_control(
                    "route-dedupe",
                    label,
                    move || {
                        let bot_id_a = bot_id_a.clone();
                        let bot_id_b = bot_id_b.clone();
                        let spec_a = spec_cb.clone();
                        let spec_b = spec_cb2.clone();
                        vec![
                            crate::state::DropdownOption {
                                value: "none".into(),
                                label: t_en(lang, "每次运行都推送", "Every run").to_string(),
                                on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                    if let Some(d) = this.edit_draft.as_mut().filter(|d| d.bot_id == bot_id_a) {
                                        let s = d.spec.get_or_insert_with(|| spec_a.clone());
                                        if s.routes.is_empty() { s.routes.push(RouteSpec::default()); }
                                        s.routes[0].dedupe = "none".into();
                                    }
                                    cx.notify();
                                }),
                            },
                            crate::state::DropdownOption {
                                value: "day".into(),
                                label: t_en(lang, "每天最多推送一次", "At most once per day").to_string(),
                                on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                    if let Some(d) = this.edit_draft.as_mut().filter(|d| d.bot_id == bot_id_b) {
                                        let s = d.spec.get_or_insert_with(|| spec_b.clone());
                                        if s.routes.is_empty() { s.routes.push(RouteSpec::default()); }
                                        s.routes[0].dedupe = "day".into();
                                    }
                                    cx.notify();
                                }),
                            },
                        ]
                    },
                    cx,
                );
                section = section.child(ui::field_wrap(
                    t_en(lang, "推送频率", "Delivery frequency"),
                    pal,
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(dedupe_select)
                        .child(ui::hint_text(
                            t_en(
                                lang,
                                "正常结果、脚本输出与 AI 分析报告也会推送（若 Agent 开启无变化静默，无新变化时自动跳过）。",
                                "Normal results, script output, and AI reports are also delivered (skipped if Agent reports unchanged).",
                            ),
                            pal,
                        )),
                ));
            } else {
                let min_label = match route.min_severity {
                    Severity::Info => t_en(lang, "全部结论（提示及以上 · 5 级全投递）", "All findings (Info and above)"),
                    Severity::Low => t_en(lang, "低及以上（低 / 中 / 高 / 严重）", "Low and above"),
                    Severity::Medium => t_en(lang, "中及以上（中 / 高 / 严重）", "Medium and above"),
                    Severity::High => t_en(lang, "高及以上（高 / 严重 · 含默认执行失败）", "High and above (incl. default failures)"),
                    Severity::Critical => t_en(lang, "仅严重（只投递「严重」级别）", "Critical only"),
                };
                let bot_id_min = bot_id.to_string();
                let spec_cb = spec.clone();
                let sev_select = self.select_control(
                    "route-minsv",
                    min_label,
                    move || {
                        let variants = [
                            (Severity::Info, t_en(lang, "全部结论（提示及以上 · 5 级全投递）", "All findings (Info and above)").to_string()),
                            (Severity::Low, t_en(lang, "低及以上（低 / 中 / 高 / 严重）", "Low and above").to_string()),
                            (Severity::Medium, t_en(lang, "中及以上（中 / 高 / 严重）", "Medium and above").to_string()),
                            (Severity::High, t_en(lang, "高及以上（高 / 严重 · 含默认执行失败）", "High and above (incl. default failures)").to_string()),
                            (Severity::Critical, t_en(lang, "仅严重（只投递「严重」级别）", "Critical only").to_string()),
                        ];
                        variants
                            .into_iter()
                            .map(|(severity, label)| {
                                let bot_id_cb = bot_id_min.clone();
                                let spec_local = spec_cb.clone();
                                crate::state::DropdownOption {
                                    value: severity.as_str().to_string(),
                                    label,
                                    on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                        if let Some(d) = this.edit_draft.as_mut().filter(|d| d.bot_id == bot_id_cb) {
                                            let s = d.spec.get_or_insert_with(|| spec_local.clone());
                                            if s.routes.is_empty() { s.routes.push(RouteSpec::default()); }
                                            s.routes[0].min_severity = severity;
                                        }
                                        cx.notify();
                                    }),
                                }
                            })
                            .collect()
                    },
                    cx,
                );
                section = section.child(ui::field_wrap(
                    t_en(lang, "触发投递边界", "Delivery threshold"),
                    pal,
                    sev_select,
                ));

                let cooldown_label = alert_cooldown_label(lang, &route);
                let bot_id_cd = bot_id.to_string();
                let spec_cd = spec.clone();
                let cooldown_select = self.select_control(
                    "route-cooldown",
                    cooldown_label,
                    move || {
                        let presets: [(&str, u32, &str, String); 6] = [
                            (
                                "fingerprint",
                                0,
                                "fingerprint",
                                t_en(lang, "不限冷却（仅按内容指纹去重）", "No cooldown (content fingerprint only)").to_string(),
                            ),
                            (
                                "15m",
                                15,
                                "fingerprint",
                                t_en(lang, "15 分钟内不重复", "At most once per 15 minutes").to_string(),
                            ),
                            (
                                "30m",
                                30,
                                "fingerprint",
                                t_en(lang, "30 分钟内不重复", "At most once per 30 minutes").to_string(),
                            ),
                            (
                                "60m",
                                60,
                                "fingerprint",
                                t_en(lang, "1 小时内不重复", "At most once per hour").to_string(),
                            ),
                            (
                                "360m",
                                360,
                                "fingerprint",
                                t_en(lang, "6 小时内不重复", "At most once per 6 hours").to_string(),
                            ),
                            (
                                "day",
                                0,
                                "day",
                                t_en(lang, "每天最多推送一次", "At most once per day").to_string(),
                            ),
                        ];
                        presets
                            .into_iter()
                            .map(|(val, mins, dedupe, label)| {
                                let bot_id_cb = bot_id_cd.clone();
                                let spec_local = spec_cd.clone();
                                let dedupe_str = dedupe.to_string();
                                crate::state::DropdownOption {
                                    value: val.to_string(),
                                    label,
                                    on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                        if let Some(d) = this.edit_draft.as_mut().filter(|d| d.bot_id == bot_id_cb) {
                                            let s = d.spec.get_or_insert_with(|| spec_local.clone());
                                            if s.routes.is_empty() { s.routes.push(RouteSpec::default()); }
                                            s.routes[0].cooldown_minutes = mins;
                                            s.routes[0].dedupe = dedupe_str.clone();
                                        }
                                        cx.notify();
                                    }),
                                }
                            })
                            .collect()
                    },
                    cx,
                );
                section = section.child(ui::field_wrap(
                    t_en(lang, "重复告警冷却", "Repeat alert cooldown"),
                    pal,
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(cooldown_select)
                        .child(ui::hint_text(
                            t_en(
                                lang,
                                "按「规则 + 对象 + 级别」冷却，避免持续异常刷屏；级别升级或新异常仍会立即推送。",
                                "Cools down per rule, subject, and severity to prevent alert storms; escalations and new issues still fire immediately.",
                            ),
                            pal,
                        )),
                ));
            }
        }

        // Channels / targets
        let keep_file_bool = keep_file;
        let external_ids_for_cb = external_ids.clone();
        let legacy_cb = legacy;
        let bot_id_cb = bot_id.to_string();
        let spec_cb = spec.clone();
        let bot_cb = bot.clone();
        let keep_file_control = ui::checkbox_control(
            "bot-delivery-keep-file",
            keep_file_bool,
            pal,
            t_en(lang, "同时保存本地 Markdown 报告", "Also save local Markdown report"),
        )
        .on_click(cx.listener(move |this, _ev, _window, cx| {
            if let Some(d) = this.edit_draft.as_mut().filter(|d| d.bot_id == bot_id_cb) {
                if legacy_cb {
                    let c = d.config.get_or_insert_with(|| bot_cb.config.clone());
                    if keep_file_bool {
                        c.notify_channels.retain(|c| c != "file");
                    } else if !c.notify_channels.iter().any(|c| c == "file") {
                        c.notify_channels.insert(0, "file".into());
                    }
                } else {
                    let s = d.spec.get_or_insert_with(|| spec_cb.clone());
                    if s.routes.is_empty() { s.routes.push(RouteSpec::default()); }
                    if keep_file_bool {
                        s.routes[0].channels.retain(|c| c != "file");
                    } else if !s.routes[0].channels.iter().any(|c| c == "file") {
                        s.routes[0].channels.insert(0, "file".into());
                    }
                }
            }
            cx.notify();
        }));
        let _ = external_ids_for_cb;
        let _ = channels;
        section = section.child(keep_file_control);

        // External target rows
        let rows_ids = if external_ids.is_empty() {
            vec![String::new()]
        } else {
            external_ids.clone()
        };
        let mut rows_wrap = div().flex().flex_col().gap(px(6.));
        let target_options = targets.clone();
        for (idx, selected) in rows_ids.iter().enumerate() {
            let options = target_options.clone();
            let current_label = if selected.is_empty() {
                t_en(lang, "不推送外部渠道", "No external channel").to_string()
            } else if selected == "__pick__" {
                t_en(lang, "选择投递目标…", "Select target…").to_string()
            } else if let Some(t) = targets.iter().find(|t| &t.id == selected) {
                format!(
                    "{} · {}{}",
                    channel_label(lang, channel_meta(&t.channel)),
                    if t.name.is_empty() { t.id.clone() } else { t.name.clone() },
                    if t.enabled { "" } else { "（已暂停）" }
                )
            } else {
                format!("{selected}（已删除）")
            };
            let external_ids_for_sel = external_ids.clone();
            let legacy_sel = legacy;
            let bot_id_sel = bot_id.to_string();
            let spec_sel = spec.clone();
            let bot_sel = bot.clone();
            let selected_cb = selected.clone();
            let row_select = self.select_control(
                SharedString::from(format!("bot-delivery-select-{idx}")),
                current_label,
                move || {
                    let mut opts: Vec<crate::state::DropdownOption> = Vec::new();
                    let ext_base = if external_ids_for_sel.is_empty() {
                        vec![String::new()]
                    } else {
                        external_ids_for_sel.clone()
                    };
                    {
                        let legacy_cb = legacy_sel;
                        let bot_id_cb = bot_id_sel.clone();
                        let spec_cb = spec_sel.clone();
                        let bot_cb = bot_sel.clone();
                        let ext_base = ext_base.clone();
                        opts.push(crate::state::DropdownOption {
                            value: String::new(),
                            label: t_en(lang, "不推送外部渠道", "No external channel").to_string(),
                            on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                set_bot_delivery_channels(
                                    this,
                                    &bot_id_cb,
                                    legacy_cb,
                                    &spec_cb,
                                    &bot_cb,
                                    &ext_base,
                                    idx,
                                    String::new(),
                                );
                                cx.notify();
                            }),
                        });
                    }
                    for t in &options {
                        let tid = t.id.clone();
                        let ch_meta = *channel_meta(&t.channel);
                        let lang_c = lang;
                        let legacy_cb = legacy_sel;
                        let bot_id_cb = bot_id_sel.clone();
                        let spec_cb = spec_sel.clone();
                        let bot_cb = bot_sel.clone();
                        let ext_base = ext_base.clone();
                        opts.push(crate::state::DropdownOption {
                            value: tid.clone(),
                            label: format!(
                                "{} · {}{}",
                                channel_label(lang_c, &ch_meta),
                                if t.name.is_empty() { t.id.clone() } else { t.name.clone() },
                                if t.enabled { "" } else { "（已暂停）" }
                            ),
                            on_select: std::rc::Rc::new(move |this: &mut AppState, cx| {
                                set_bot_delivery_channels(
                                    this,
                                    &bot_id_cb,
                                    legacy_cb,
                                    &spec_cb,
                                    &bot_cb,
                                    &ext_base,
                                    idx,
                                    tid.clone(),
                                );
                                cx.notify();
                            }),
                        });
                    }
                    opts
                },
                cx,
            );
            let mut row = div().flex().items_center().gap(px(6.)).child(div().flex_1().child(row_select));
            if rows_ids.len() > 1 || idx > 0 {
                let legacy_rm = legacy;
                let bot_id_rm = bot_id.to_string();
                let spec_rm = spec.clone();
                let bot_rm = bot.clone();
                let ext_rm = external_ids.clone();
                let _selected_rm = selected_cb.clone();
                row = row.child(
                    ui::icon_button(
                        SharedString::from(format!("bot-delivery-del-{idx}")),
                        "x",
                        12.,
                        pal,
                        Some(pal.ink_muted),
                    )
                    .on_click(cx.listener(move |this, _ev, _window, cx| {
                        set_bot_delivery_channels(
                            this,
                            &bot_id_rm,
                            legacy_rm,
                            &spec_rm,
                            &bot_rm,
                            &ext_rm,
                            idx,
                            "__remove__".to_string(),
                        );
                        cx.notify();
                    })),
                );
            }
            rows_wrap = rows_wrap.child(row);
        }
        if !targets.is_empty() {
            let bot_id_add = bot_id.to_string();
            let legacy_add = legacy;
            let spec_add = spec.clone();
            let bot_add = bot.clone();
            section = section.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(pal.ink_muted)
                            .child(t_en(lang, "外部投递目标", "External targets")),
                    )
                    .child(
                        ui::button(
                            "btn-add-bot-target",
                            t_en(lang, "追加目标", "Add target"),
                            pal,
                            ui::BtnKind::Ghost,
                            false,
                        )
                        .h(px(22.))
                        .px(px(8.))
                        .child(icons::icon("plus", 11., pal.ink_secondary))
                        .on_click(cx.listener(move |this, _ev, _window, cx| {
                            let all_targets = this
                                .settings
                                .as_ref()
                                .map(|s| s.delivery_targets.clone())
                                .unwrap_or_default();
                            if let Some(d) = this.edit_draft.as_mut().filter(|d| d.bot_id == bot_id_add) {
                                let mut chans: Vec<String> = if legacy_add {
                                    d.config.get_or_insert_with(|| bot_add.config.clone()).notify_channels.clone()
                                } else {
                                    d.spec.get_or_insert_with(|| spec_add.clone()).routes.first().map(|r| r.channels.clone()).unwrap_or_default()
                                };
                                let next_target = all_targets
                                    .iter()
                                    .find(|t| t.enabled && !chans.iter().any(|c| c == &t.id))
                                    .or_else(|| all_targets.iter().find(|t| !chans.iter().any(|c| c == &t.id)))
                                    .map(|t| t.id.clone())
                                    .unwrap_or_else(|| "__pick__".into());
                                chans.push(next_target);
                                if legacy_add {
                                    d.config.as_mut().unwrap().notify_channels = chans;
                                } else {
                                    let s = d.spec.as_mut().unwrap();
                                    if s.routes.is_empty() { s.routes.push(RouteSpec::default()); }
                                    s.routes[0].channels = chans;
                                }
                            }
                            cx.notify();
                        })),
                    ),
            );
        }
        section = section.child(rows_wrap);
        if targets.is_empty() {
            section = section.child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(4.))
                    .child(ui::hint_text(
                        t_en(
                            lang,
                            "尚未配置外部投递渠道。",
                            "No external delivery channels configured yet.",
                        ),
                        pal,
                    ))
                    .child(
                        ui::button(
                            "btn-goto-delivery-settings",
                            t_en(lang, "前往全局设置配置", "Configure in settings"),
                            pal,
                            ui::BtnKind::Ghost,
                            false,
                        )
                        .h(px(22.))
                        .px(px(8.))
                        .on_click(cx.listener(|this, _ev, _window, cx| {
                            this.navigate(CenterMode::Settings, cx);
                        })),
                    ),
            );
        }
        let _ = window;
        section.into_any_element()
    }
}

#[allow(clippy::too_many_arguments)]
fn set_bot_delivery_channels(
    this: &mut AppState,
    bot_id: &str,
    legacy: bool,
    spec_fallback: &BotSpec,
    bot: &BotRecord,
    external_base: &[String],
    idx: usize,
    chosen: String,
) {
    let Some(d) = this.edit_draft.as_mut().filter(|d| d.bot_id == bot_id) else {
        return;
    };
    let old_channels: Vec<String> = if legacy {
        d.config
            .get_or_insert_with(|| bot.config.clone())
            .notify_channels
            .clone()
    } else {
        let s = d.spec.get_or_insert_with(|| spec_fallback.clone());
        if s.routes.is_empty() {
            s.routes.push(RouteSpec::default());
        }
        s.routes[0].channels.clone()
    };
    let mut kept: Vec<String> = Vec::new();
    if old_channels.iter().any(|c| c == "file") || old_channels.is_empty() {
        kept.push("file".to_string());
    }
    let mut external: Vec<String> = old_channels
        .iter()
        .filter(|c| *c != "file")
        .cloned()
        .collect();
    if chosen == "__remove__" {
        if idx < external.len() {
            external.remove(idx);
        }
    } else if idx < external.len() {
        external[idx] = chosen;
    } else {
        external.push(chosen);
    }
    external.retain(|c| !c.is_empty() && c != "__pick__");
    let mut seen = std::collections::HashSet::new();
    external.retain(|c| seen.insert(c.clone()));
    let _ = external_base;
    kept.extend(external);
    if kept.is_empty() {
        kept.push("file".to_string());
    }
    if legacy {
        if let Some(c) = d.config.as_mut() {
            c.notify_channels = kept;
        }
    } else if let Some(s) = d.spec.as_mut() {
        if let Some(route) = s.routes.first_mut() {
            route.channels = kept;
        }
    }
}

fn alert_cooldown_label(lang: UiLanguage, route: &RouteSpec) -> String {
    if route.dedupe == "day" {
        t_en(lang, "每天最多推送一次", "At most once per day").to_string()
    } else {
        match route.cooldown_minutes {
            0 => t_en(lang, "不限冷却（仅按内容指纹去重）", "No cooldown (content fingerprint only)").to_string(),
            15 => t_en(lang, "15 分钟内不重复", "At most once per 15 minutes").to_string(),
            30 => t_en(lang, "30 分钟内不重复", "At most once per 30 minutes").to_string(),
            60 => t_en(lang, "1 小时内不重复", "At most once per hour").to_string(),
            360 => t_en(lang, "6 小时内不重复", "At most once per 6 hours").to_string(),
            mins => {
                if lang == UiLanguage::En {
                    format!("At most once per {mins} minutes")
                } else {
                    format!("{mins} 分钟内不重复")
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alert_cooldown_label_formats_presets_and_custom_minutes() {
        let mut r = RouteSpec::default();
        assert!(alert_cooldown_label(UiLanguage::Zh, &r).contains("不限冷却"));
        r.cooldown_minutes = 30;
        assert_eq!(alert_cooldown_label(UiLanguage::Zh, &r), "30 分钟内不重复");
        assert_eq!(alert_cooldown_label(UiLanguage::En, &r), "At most once per 30 minutes");
        r.cooldown_minutes = 90;
        assert_eq!(alert_cooldown_label(UiLanguage::Zh, &r), "90 分钟内不重复");
        r.dedupe = "day".into();
        assert_eq!(alert_cooldown_label(UiLanguage::Zh, &r), "每天最多推送一次");
    }
}
