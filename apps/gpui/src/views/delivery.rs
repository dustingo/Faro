use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{
    div, px, AnyElement, Context, FontWeight, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window,
};

use crate::i18n::{t, t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::state::{AppState, DropdownOption};
use crate::theme::{self, Palette};
use crate::ui;

#[derive(Clone, Copy)]
pub struct DeliveryChannelMeta {
    pub id: &'static str, pub label: &'static str, pub label_en: &'static str, pub placeholder: &'static str,
}

pub const DELIVERY_CHANNELS: &[DeliveryChannelMeta] = &[
    DeliveryChannelMeta { id: "feishu", label: "飞书", label_en: "Feishu / Lark", placeholder: "https://open.feishu.cn/open-apis/bot/v2/hook/..." },
    DeliveryChannelMeta { id: "dingtalk", label: "钉钉", label_en: "DingTalk", placeholder: "https://oapi.dingtalk.com/robot/send?access_token=..." },
    DeliveryChannelMeta { id: "wecom", label: "企业微信", label_en: "WeCom", placeholder: "https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=..." },
    DeliveryChannelMeta { id: "slack", label: "Slack", label_en: "Slack", placeholder: "https://hooks.slack.com/services/T.../B.../..." },
    DeliveryChannelMeta { id: "discord", label: "Discord", label_en: "Discord", placeholder: "https://discord.com/api/webhooks/..." },
    DeliveryChannelMeta { id: "telegram", label: "Telegram", label_en: "Telegram", placeholder: "Chat ID（例如 -1001234567890）" },
    DeliveryChannelMeta { id: "bark", label: "Bark（iOS 推送）", label_en: "Bark (iOS Push)", placeholder: "https://api.day.app/<device_key>" },
    DeliveryChannelMeta { id: "tuitui", label: "推推机器人", label_en: "Tuitui Bot", placeholder: "账号、UID 或群组 ID" },
    DeliveryChannelMeta { id: "generic", label: "通用 Webhook", label_en: "Generic Webhook", placeholder: "https://your-service.example.com/webhook" },
];

fn channel_meta(id: &str) -> &'static DeliveryChannelMeta {
    DELIVERY_CHANNELS.iter().find(|c| c.id == id).unwrap_or_else(|| DELIVERY_CHANNELS.last().expect("channels"))
}
fn channel_label(lang: UiLanguage, ch: &DeliveryChannelMeta) -> String {
    if lang == UiLanguage::En { ch.label_en.into() } else { ch.label.into() }
}
fn random_suffix() -> String {
    format!("{:x}", (SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0) as u64) & 0xffffff)
}
fn target_display(lang: UiLanguage, t: &DeliveryTarget) -> String {
    format!("{} · {}{}", channel_label(lang, channel_meta(&t.channel)),
        if t.name.is_empty() { &t.id } else { &t.name },
        if t.enabled { "" } else { "（已暂停）" })
}
fn dd_opt(value: impl Into<String>, label: impl Into<String>, on_select: impl Fn(&mut AppState, &mut Context<AppState>) + 'static) -> DropdownOption {
    DropdownOption { value: value.into(), label: label.into(), on_select: Rc::new(on_select) }
}
fn mutate_route(this: &mut AppState, bot_id: &str, spec_fb: &BotSpec, f: impl FnOnce(&mut RouteSpec)) {
    if let Some(d) = this.edit_draft.as_mut().filter(|d| d.bot_id == bot_id) {
        let s = d.spec.get_or_insert_with(|| spec_fb.clone());
        if s.routes.is_empty() { s.routes.push(RouteSpec::default()); }
        f(&mut s.routes[0]);
    }
}

impl AppState {
    pub fn ensure_settings_draft(&mut self) -> Option<&mut AppSettings> {
        if self.settings_draft.is_none() { self.settings_draft = self.settings.clone(); }
        self.settings_draft.as_mut()
    }

    pub fn render_global_delivery_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (pal, lang) = (*theme::palette(self.theme), self.language);
        let targets = self.settings_draft.clone().or_else(|| self.settings.clone()).map(|s| s.delivery_targets).unwrap_or_default();
        let mut grid = ui::vstack(10.).child(
            div().text_size(px(13.)).text_color(pal.ink_muted).child(t_en(lang,
                "统一维护 Webhook 投递目标，一个渠道可添加多个群或接收端，Bot 侧直接下拉选用。",
                "Manage webhook targets centrally. Add multiple endpoints per channel and pick them per Bot.")),
        );
        for ch in DELIVERY_CHANNELS {
            let ch_targets: Vec<DeliveryTarget> = targets.iter().filter(|t| t.channel == ch.id).cloned().collect();
            let count_label = if lang == UiLanguage::En {
                format!("{} target{}", ch_targets.len(), if ch_targets.len() == 1 { "" } else { "s" })
            } else { format!("{} 个目标", ch_targets.len()) };
            let mut card = ui::vstack(8.).p(px(12.)).rounded(px(9.)).border_1().border_color(pal.hairline).bg(pal.well_bg)
                .child(ui::row_between(8.)
                    .child(ui::hstack(8.)
                        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(channel_label(lang, ch)))
                        .child(ui::mono_pill(count_label, &pal, None)))
                    .child(ui::button(SharedString::from(format!("add-dt-{}", ch.id)), t_en(lang, "添加目标", "Add target"), &pal, ui::BtnKind::Ghost, false)
                        .h(px(26.)).px(px(10.)).child(icons::icon("plus", 12., pal.ink_secondary))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(d) = this.ensure_settings_draft() {
                                d.delivery_targets.push(DeliveryTarget {
                                    id: format!("dt_{}_{}", ch.id, random_suffix()), name: String::new(),
                                    channel: ch.id.into(), url: String::new(), app_id: String::new(),
                                    app_secret: String::new(), target_kind: "account".into(), target: String::new(), enabled: true,
                                });
                            }
                            this.settings_dirty = true; cx.notify();
                        }))));
            for target in ch_targets { card = card.child(self.render_delivery_target_row(&target, &pal, window, cx)); }
            grid = grid.child(card);
        }
        grid.into_any_element()
    }

    fn render_delivery_target_row(&mut self, target: &DeliveryTarget, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (lang, meta) = (self.language, channel_meta(&target.channel));
        let key = |f: &str| format!("settings:dt:{}:{f}", target.id);
        let name_in = self.input_widget(&key("name"), &target.name, &t_en(lang, "目标名称", "Target name"), false, 34., window, cx);
        let mut row = div().flex().flex_wrap().items_center().gap(px(6.)).child(div().flex_1().min_w(px(110.)).child(name_in));
        match target.channel.as_str() {
            "tuitui" => {
                let app_id = self.input_widget(&key("app_id"), &target.app_id, "App ID", false, 34., window, cx);
                let secret = self.input_widget(&key("app_secret"), &target.app_secret, "App Secret", true, 34., window, cx);
                let kind_lbl = move |k: &str| match k { "uid" => t_en(lang, "UID", "UID"), "group" => t_en(lang, "群组", "Group"), _ => t_en(lang, "账号", "Account") };
                let tid = target.id.clone();
                let kind_sel = self.select_control(SharedString::from(format!("dt-kind-{}", target.id)), kind_lbl(&target.target_kind), move || {
                    ["account", "uid", "group"].into_iter().map(|v| {
                        let tid = tid.clone();
                        dd_opt(v, kind_lbl(v), move |this, cx| {
                            if let Some(d) = this.ensure_settings_draft() {
                                if let Some(t) = d.delivery_targets.iter_mut().find(|t| t.id == tid) { t.target_kind = v.into(); }
                            }
                            this.settings_dirty = true; cx.notify();
                        })
                    }).collect()
                }, cx);
                let tgt = self.input_widget(&key("target"), &target.target, meta.placeholder, false, 34., window, cx);
                row = row.child(div().flex_1().min_w(px(110.)).child(app_id))
                    .child(div().flex_1().min_w(px(110.)).child(secret))
                    .child(div().w(px(92.)).child(kind_sel))
                    .child(div().flex_1().min_w(px(130.)).child(tgt));
            }
            "telegram" => {
                let token = self.input_widget(&key("app_secret"), &target.app_secret, "Bot Token (123456:ABC...)", true, 34., window, cx);
                let chat = self.input_widget(&key("target"), &target.target, meta.placeholder, false, 34., window, cx);
                let base = self.input_widget(&key("url"), &target.url, &t_en(lang, "可选 API 域名（默认 api.telegram.org）", "Optional API base URL (default api.telegram.org)"), false, 34., window, cx);
                row = row.child(div().flex_1().min_w(px(150.)).child(token))
                    .child(div().flex_1().min_w(px(120.)).child(chat))
                    .child(div().flex_1().min_w(px(150.)).child(base));
            }
            _ => {
                let url = self.input_widget(&key("url"), &target.url, meta.placeholder, true, 34., window, cx);
                row = row.child(div().flex_1().min_w(px(200.)).child(url));
            }
        }
        let (tid_tog, tid_del) = (target.id.clone(), target.id.clone());
        row.child(ui::switch_control(SharedString::from(format!("dt-enabled-{}", target.id)), target.enabled, pal)
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(d) = this.ensure_settings_draft() {
                    if let Some(t) = d.delivery_targets.iter_mut().find(|t| t.id == tid_tog) { t.enabled = !t.enabled; }
                }
                this.settings_dirty = true; cx.notify();
            })))
        .child(ui::icon_button(SharedString::from(format!("dt-del-{}", target.id)), "trash", 13., pal, Some(pal.ink_muted))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(d) = this.ensure_settings_draft() { d.delivery_targets.retain(|t| t.id != tid_del); }
                this.remove_inputs_with_prefix(&format!("settings:dt:{tid_del}:"));
                this.settings_dirty = true; cx.notify();
            })))
        .into_any_element()
    }

    pub fn collect_global_delivery_targets(&self, cx: &gpui::App) -> Vec<DeliveryTarget> {
        let Some(draft) = self.settings_draft.as_ref().or(self.settings.as_ref()) else { return Vec::new() };
        let mut counts: HashMap<String, usize> = HashMap::new();
        let mut out = Vec::new();
        for t in &draft.delivery_targets {
            let read = |f: &str, fb: &str| {
                let k = format!("settings:dt:{}:{f}", t.id);
                if self.inputs.contains_key(&k) { self.input_value(&k, cx).trim().to_string() } else { fb.to_string() }
            };
            let (name, url, app_id, app_secret, target) = (read("name", &t.name), read("url", &t.url), read("app_id", &t.app_id), read("app_secret", &t.app_secret), read("target", &t.target));
            if [&name, &url, &app_id, &app_secret, &target].iter().all(|s| s.is_empty()) { continue; }
            let n = counts.entry(t.channel.clone()).or_default(); *n += 1;
            let meta = channel_meta(&t.channel);
            let fb = if self.language == UiLanguage::En { format!("{} target {n}", meta.label_en) } else { format!("{} 目标 {n}", meta.label) };
            out.push(DeliveryTarget {
                id: t.id.clone(), name: if name.is_empty() { fb } else { name }, channel: t.channel.clone(),
                url, app_id, app_secret, target_kind: t.target_kind.clone(), target, enabled: t.enabled,
            });
        }
        out
    }

    pub fn render_bot_delivery_fields(&mut self, bot_id: &str, pal: &Palette, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.language;
        let Some(draft) = self.edit_draft.clone().filter(|d| d.bot_id == bot_id) else { return div().into_any_element() };
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id).cloned() else { return div().into_any_element() };
        let spec = draft.spec.clone().unwrap_or_else(|| spec_of(&bot));
        let config = draft.config.clone().unwrap_or_else(|| bot.config.clone());
        let legacy = spec.sources.iter().any(|s| s.adapter == "legacy");
        let route = spec.routes.first().cloned().unwrap_or_default();
        let targets = self.settings.as_ref().map(|s| s.delivery_targets.clone()).unwrap_or_default();
        let channels = if legacy { config.notify_channels.clone() } else { route.channels.clone() };
        let keep_file = channels.is_empty() || channels.iter().any(|c| c == "file");
        let external_ids: Vec<String> = channels.iter().filter(|c| *c != "file").cloned().collect();

        let mut section = ui::vstack(8.).child(
            div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink_muted).child(t(lang, "投递规则")),
        );

        if !legacy {
            let mode = if route.mode == "always" { "always" } else { "alerts" };
            let (bid, sfb) = (bot_id.to_string(), spec.clone());
            let mode_lbl = move |m: &str| if m == "always" { t_en(lang, "每次运行都投递结果（日报 / 巡检模式）", "Deliver every run result (Daily digest)") }
                else { t_en(lang, "仅异常 / 命中规则时投递（监控告警）", "Only on alerts / matched rules (Monitoring)") };
            let mode_sel = self.select_control("route-mode", mode_lbl(mode), move || {
                let (b1, s1, b2, s2) = (bid.clone(), sfb.clone(), bid.clone(), sfb.clone());
                vec![
                    dd_opt("alerts", mode_lbl("alerts"), move |this, cx| { mutate_route(this, &b1, &s1, |r| { r.mode = "alerts".into(); if r.dedupe == "none" { r.dedupe = "fingerprint".into(); } }); cx.notify(); }),
                    dd_opt("always", mode_lbl("always"), move |this, cx| { mutate_route(this, &b2, &s2, |r| { r.mode = "always".into(); r.dedupe = "none".into(); }); cx.notify(); }),
                ]
            }, cx);
            section = section.child(ui::field_wrap(t_en(lang, "投递模式", "Delivery mode"), pal, mode_sel));

            if mode == "always" {
                let cur = if route.dedupe == "day" { "day" } else { "none" };
                let (bid, sfb) = (bot_id.to_string(), spec.clone());
                let lbl = move |d: &str| if d == "day" { t_en(lang, "每天最多推送一次", "At most once per day") } else { t_en(lang, "每次运行都推送", "Every run") };
                let sel = self.select_control("route-dedupe", lbl(cur), move || {
                    let (b1, s1, b2, s2) = (bid.clone(), sfb.clone(), bid.clone(), sfb.clone());
                    vec![
                        dd_opt("none", lbl("none"), move |this, cx| { mutate_route(this, &b1, &s1, |r| r.dedupe = "none".into()); cx.notify(); }),
                        dd_opt("day", lbl("day"), move |this, cx| { mutate_route(this, &b2, &s2, |r| r.dedupe = "day".into()); cx.notify(); }),
                    ]
                }, cx);
                section = section.child(ui::field_wrap(t_en(lang, "推送频率", "Delivery frequency"), pal,
                    ui::vstack(4.).child(sel).child(ui::hint_text(t_en(lang, "正常结果、脚本输出与 AI 分析报告也会推送（若 Agent 开启无变化静默，无新变化时自动跳过）。", "Normal results, script output, and AI reports are also delivered (skipped if Agent reports unchanged)."), pal))));
            } else {
                let sev_lbl = move |s: Severity| match s {
                    Severity::Info => t_en(lang, "全部结论（提示及以上 · 5 级全投递）", "All findings (Info and above)"),
                    Severity::Low => t_en(lang, "低及以上（低 / 中 / 高 / 严重）", "Low and above"),
                    Severity::Medium => t_en(lang, "中及以上（中 / 高 / 严重）", "Medium and above"),
                    Severity::High => t_en(lang, "高及以上（高 / 严重 · 含默认执行失败）", "High and above (incl. default failures)"),
                    Severity::Critical => t_en(lang, "仅严重（只投递「严重」级别）", "Critical only"),
                };
                let (bid, sfb) = (bot_id.to_string(), spec.clone());
                let sev_sel = self.select_control("route-minsv", sev_lbl(route.min_severity), move || {
                    [Severity::Info, Severity::Low, Severity::Medium, Severity::High, Severity::Critical].into_iter().map(|sev| {
                        let (b, s) = (bid.clone(), sfb.clone());
                        dd_opt(sev.as_str(), sev_lbl(sev), move |this, cx| { mutate_route(this, &b, &s, |r| r.min_severity = sev); cx.notify(); })
                    }).collect()
                }, cx);
                let (bid, sfb) = (bot_id.to_string(), spec.clone());
                let cd_sel = self.select_control("route-cooldown", alert_cooldown_label(lang, &route), move || {
                    [("fingerprint", 0u32, "fingerprint", "不限冷却（仅按内容指纹去重）", "No cooldown (content fingerprint only)"),
                     ("15m", 15, "fingerprint", "15 分钟内不重复", "At most once per 15 minutes"),
                     ("30m", 30, "fingerprint", "30 分钟内不重复", "At most once per 30 minutes"),
                     ("60m", 60, "fingerprint", "1 小时内不重复", "At most once per hour"),
                     ("360m", 360, "fingerprint", "6 小时内不重复", "At most once per 6 hours"),
                     ("day", 0, "day", "每天最多推送一次", "At most once per day")]
                    .into_iter().map(|(val, mins, dedupe, zh, en)| {
                        let (b, s) = (bid.clone(), sfb.clone());
                        dd_opt(val, t_en(lang, zh, en), move |this, cx| {
                            mutate_route(this, &b, &s, |r| { r.cooldown_minutes = mins; r.dedupe = dedupe.into(); }); cx.notify();
                        })
                    }).collect()
                }, cx);
                section = section.child(ui::field_wrap(t_en(lang, "触发投递边界", "Delivery threshold"), pal, sev_sel))
                    .child(ui::field_wrap(t_en(lang, "重复告警冷却", "Repeat alert cooldown"), pal,
                        ui::vstack(4.).child(cd_sel).child(ui::hint_text(t_en(lang, "按「规则 + 对象 + 级别」冷却，避免持续异常刷屏；级别升级或新异常仍会立即推送。", "Cools down per rule, subject, and severity to prevent alert storms; escalations and new issues still fire immediately."), pal))));
            }
        }

        let (bid, sfb, bfb) = (bot_id.to_string(), spec.clone(), bot.clone());
        section = section.child(ui::checkbox_control("bot-delivery-keep-file", keep_file, pal, t_en(lang, "同时保存本地 Markdown 报告", "Also save local Markdown report"))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(d) = this.edit_draft.as_mut().filter(|d| d.bot_id == bid) {
                    let chans = if legacy { &mut d.config.get_or_insert_with(|| bfb.config.clone()).notify_channels }
                    else { let s = d.spec.get_or_insert_with(|| sfb.clone()); if s.routes.is_empty() { s.routes.push(RouteSpec::default()); } &mut s.routes[0].channels };
                    if keep_file { chans.retain(|c| c != "file"); } else if !chans.iter().any(|c| c == "file") { chans.insert(0, "file".into()); }
                }
                cx.notify();
            })));

        let rows_ids = if external_ids.is_empty() { vec![String::new()] } else { external_ids.clone() };
        let mut rows_wrap = ui::vstack(6.);
        for (idx, sel) in rows_ids.iter().enumerate() {
            let lbl = if sel.is_empty() { t_en(lang, "不推送外部渠道", "No external channel") }
                else if sel == "__pick__" { t_en(lang, "选择投递目标…", "Select target…") }
                else if let Some(t) = targets.iter().find(|t| &t.id == sel) { target_display(lang, t) }
                else { format!("{sel}（已删除）") };
            let (opts_src, bid, sfb, bfb) = (targets.clone(), bot_id.to_string(), spec.clone(), bot.clone());
            let row_sel = self.select_control(SharedString::from(format!("bot-delivery-select-{idx}")), lbl, move || {
                let (b0, s0, f0) = (bid.clone(), sfb.clone(), bfb.clone());
                let mut opts = vec![dd_opt("", t_en(lang, "不推送外部渠道", "No external channel"), move |this, cx| {
                    set_bot_delivery_channels(this, &b0, legacy, &s0, &f0, idx, String::new()); cx.notify();
                })];
                for t in &opts_src {
                    let (tid, b, s, f) = (t.id.clone(), bid.clone(), sfb.clone(), bfb.clone());
                    opts.push(dd_opt(tid.clone(), target_display(lang, t), move |this, cx| {
                        set_bot_delivery_channels(this, &b, legacy, &s, &f, idx, tid.clone()); cx.notify();
                    }));
                }
                opts
            }, cx);
            let mut row = ui::hstack(6.).child(div().flex_1().child(row_sel));
            if rows_ids.len() > 1 || idx > 0 {
                let (bid, sfb, bfb) = (bot_id.to_string(), spec.clone(), bot.clone());
                row = row.child(ui::icon_button(SharedString::from(format!("bot-delivery-del-{idx}")), "x", 12., pal, Some(pal.ink_muted))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        set_bot_delivery_channels(this, &bid, legacy, &sfb, &bfb, idx, "__remove__".into()); cx.notify();
                    })));
            }
            rows_wrap = rows_wrap.child(row);
        }
        if !targets.is_empty() {
            let (bid, sfb, bfb) = (bot_id.to_string(), spec.clone(), bot.clone());
            section = section.child(ui::row_between(8.)
                .child(div().text_size(px(12.)).text_color(pal.ink_muted).child(t_en(lang, "外部投递目标", "External targets")))
                .child(ui::button("btn-add-bot-target", t_en(lang, "追加目标", "Add target"), pal, ui::BtnKind::Ghost, false)
                    .h(px(22.)).px(px(8.)).child(icons::icon("plus", 11., pal.ink_secondary))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let all = this.settings.as_ref().map(|s| s.delivery_targets.clone()).unwrap_or_default();
                        if let Some(d) = this.edit_draft.as_mut().filter(|d| d.bot_id == bid) {
                            let chans = if legacy { &mut d.config.get_or_insert_with(|| bfb.config.clone()).notify_channels }
                            else { let s = d.spec.get_or_insert_with(|| sfb.clone()); if s.routes.is_empty() { s.routes.push(RouteSpec::default()); } &mut s.routes[0].channels };
                            let next = all.iter().find(|t| t.enabled && !chans.contains(&t.id)).or_else(|| all.iter().find(|t| !chans.contains(&t.id)))
                                .map(|t| t.id.clone()).unwrap_or_else(|| "__pick__".into());
                            chans.push(next);
                        }
                        cx.notify();
                    }))));
        }
        section = section.child(rows_wrap);
        if targets.is_empty() {
            section = section.child(div().flex().items_center().flex_wrap().gap(px(4.))
                .child(ui::hint_text(t_en(lang, "尚未配置外部投递渠道。", "No external delivery channels configured yet."), pal))
                .child(ui::button("btn-goto-delivery-settings", t_en(lang, "前往全局设置配置", "Configure in settings"), pal, ui::BtnKind::Ghost, false)
                    .h(px(22.)).px(px(8.)).on_click(cx.listener(|this, _, _, cx| this.navigate(CenterMode::Settings, cx)))));
        }
        section.into_any_element()
    }
}

fn set_bot_delivery_channels(this: &mut AppState, bot_id: &str, legacy: bool, spec_fb: &BotSpec, bot: &BotRecord, idx: usize, chosen: String) {
    let Some(d) = this.edit_draft.as_mut().filter(|d| d.bot_id == bot_id) else { return };
    let old = if legacy { d.config.get_or_insert_with(|| bot.config.clone()).notify_channels.clone() }
    else { let s = d.spec.get_or_insert_with(|| spec_fb.clone()); if s.routes.is_empty() { s.routes.push(RouteSpec::default()); } s.routes[0].channels.clone() };
    let mut kept: Vec<String> = if old.is_empty() || old.iter().any(|c| c == "file") { vec!["file".into()] } else { Vec::new() };
    let mut ext: Vec<String> = old.into_iter().filter(|c| c != "file").collect();
    if chosen == "__remove__" { if idx < ext.len() { ext.remove(idx); } }
    else if idx < ext.len() { ext[idx] = chosen; } else { ext.push(chosen); }
    let mut seen = HashSet::new();
    ext.retain(|c| !c.is_empty() && c != "__pick__" && seen.insert(c.clone()));
    kept.extend(ext);
    if kept.is_empty() { kept.push("file".into()); }
    if legacy { if let Some(c) = d.config.as_mut() { c.notify_channels = kept; } }
    else if let Some(r) = d.spec.as_mut().and_then(|s| s.routes.first_mut()) { r.channels = kept; }
}

fn alert_cooldown_label(lang: UiLanguage, route: &RouteSpec) -> String {
    if route.dedupe == "day" { return t_en(lang, "每天最多推送一次", "At most once per day"); }
    match route.cooldown_minutes {
        0 => t_en(lang, "不限冷却（仅按内容指纹去重）", "No cooldown (content fingerprint only)"),
        15 => t_en(lang, "15 分钟内不重复", "At most once per 15 minutes"),
        30 => t_en(lang, "30 分钟内不重复", "At most once per 30 minutes"),
        60 => t_en(lang, "1 小时内不重复", "At most once per hour"),
        360 => t_en(lang, "6 小时内不重复", "At most once per 6 hours"),
        m => if lang == UiLanguage::En { format!("At most once per {m} minutes") } else { format!("{m} 分钟内不重复") },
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
