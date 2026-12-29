use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::prelude::*;
use gpui::{
    div, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::ScrollableElement;

use crate::i18n::{language_label, t, t_en, UiLanguage};
use crate::icons;
use crate::models::*;
use crate::state::{AppState, DropdownOption, UpdateInstallState};
use crate::theme::{self, Palette};
use crate::ui;

fn random_runtime_id() -> String {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    format!("runtime_{:08x}", (n ^ (n >> 16)) as u32)
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 { format!("{bytes} B") }
    else if bytes < 1024 * 1024 { format!("{:.1} KB", bytes as f64 / 1024.0) }
    else if bytes < 1024 * 1024 * 1024 { format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0)) }
    else { format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0)) }
}

pub(crate) fn normalize_settings_section(raw: &str) -> &'static str {
    match raw { "runtime" | "network" | "delivery" | "data" => match raw {
        "runtime" => "runtime", "network" => "network", "delivery" => "delivery", _ => "data"
    }, _ => "general" }
}

fn kv_row(title: impl Into<SharedString>, sub: Option<AnyElement>, right: impl IntoElement) -> gpui::Div {
    let mut left = ui::vstack(2.).flex_1().min_w(px(0.)).child(div().text_size(px(13.)).child(title.into()));
    if let Some(s) = sub { left = left.child(s); }
    ui::row_between(12.).py(px(7.)).child(left).child(right)
}
fn mono_sub(text: impl Into<SharedString>, pal: &Palette) -> AnyElement {
    div().font_family(theme::mono_font()).text_size(px(12.)).text_color(pal.ink_muted).child(text.into()).into_any_element()
}
fn push_new_rt(this: &mut AppState, name: String, cli_id: String, command: String, cx: &mut Context<AppState>) {
    if let Some(d) = this.ensure_settings_draft() {
        d.agent_runtimes.push(AgentRuntime { id: random_runtime_id(), name, cli_id, command, model: String::new(), env: BTreeMap::new() });
    }
    this.settings_dirty = true; cx.notify();
}
fn stash_if_dirty(this: &mut AppState, cx: &mut Context<AppState>) {
    if this.settings_dirty { if let Ok(c) = this.collect_settings_from_inputs(cx) { this.settings_draft = Some(c); } }
}

impl AppState {
    pub fn collect_settings_from_inputs(&self, cx: &gpui::App) -> Result<AppSettings, String> {
        let base = self.settings_draft.clone().or_else(|| self.settings.clone()).unwrap_or_default();
        let read = |k: &str, fb: &str| if self.inputs.contains_key(k) { self.input_value(k, cx).trim().into() } else { fb.into() };
        let mut next = base.clone();
        next.egress_proxy_url = read("settings:proxy", &base.egress_proxy_url);
        next.http_timeout_seconds = read("settings:timeout", &base.http_timeout_seconds.to_string()).parse::<u64>().map(|v| v.max(3)).unwrap_or(base.http_timeout_seconds);
        next.max_runs_per_bot = read("settings:max-runs", &base.max_runs_per_bot.to_string()).parse::<i64>().ok().filter(|&v| v >= 0).map_or(base.max_runs_per_bot, |v| v as usize);
        next.retention_days = read("settings:retention-days", &base.retention_days.to_string()).parse::<i64>().ok().filter(|&v| v >= 0).map_or(base.retention_days, |v| v.min(3650) as u32);
        next.max_db_size_mb = read("settings:max-db-mb", &base.max_db_size_mb.to_string()).parse::<i64>().ok().filter(|&v| v >= 0).map_or(base.max_db_size_mb, |v| v.min(102_400) as u32);
        next.schedule_catch_up_hours = read("settings:catch-up", &base.schedule_catch_up_hours.to_string()).parse::<i64>().map(|v| v.clamp(0, 48) as u32).unwrap_or(base.schedule_catch_up_hours);
        next.agent_runtimes = base.agent_runtimes.iter().filter_map(|rt| {
            let p = format!("settings:rt:{}:", rt.id);
            let env_fb = rt.env.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("\n");
            let env = read(&format!("{p}env"), &env_fb).lines().filter_map(|l| {
                let (k, v) = l.split_once('=')?; let k = k.trim(); (!k.is_empty()).then(|| (k.into(), v.into()))
            }).collect();
            let r = AgentRuntime { id: rt.id.clone(), name: read(&format!("{p}name"), &rt.name), cli_id: read(&format!("{p}cli"), &rt.cli_id), command: read(&format!("{p}command"), &rt.command), model: read(&format!("{p}model"), &rt.model), env };
            (!r.cli_id.is_empty() || !r.command.is_empty() || !r.name.is_empty()).then_some(r)
        }).collect();
        next.delivery_targets = self.collect_global_delivery_targets(cx);
        Ok(next)
    }

    pub fn save_settings(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let next = match self.collect_settings_from_inputs(cx) {
            Ok(n) => n, Err(e) => { self.toast(format!("{}：{e}", t_en(self.language, "保存失败", "Save failed"))); return; }
        };
        self.save_prefs(); self.bridge.save_settings(next); cx.notify();
    }

    pub fn discard_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_draft = None; self.settings_dirty = false;
        self.remove_inputs_with_prefix("settings:");
        self.toast(t_en(self.language, "已放弃未保存的设置修改", "Discarded unsaved settings")); cx.notify();
    }

    pub fn render_settings_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !matches!(self.center, CenterMode::Settings) { return None; }
        let saved = self.settings.clone()?;
        let (pal, lang, vp) = (*theme::palette(self.theme), self.language, window.viewport_size());
        let draft = self.settings_draft.clone().unwrap_or(saved);
        let active = normalize_settings_section(&self.settings_section);
        let sections = [
            ("general", "sliders", t(lang, "通用"), t_en(lang, "管理界面语言、定时计划入口、本地存储、开机自启与版本更新。", "Manage language, schedules, local storage, launch at login, and updates.")),
            ("runtime", "plug", t_en(lang, "Agent CLI 与环境", "Agent CLI & environments"), t_en(lang, "探测本机 CLI 并配置共享代理或环境变量，各 Bot 可单独覆盖。", "Detect local CLIs and configure shared proxy or environment profiles.")),
            ("network", "globe", t_en(lang, "网络与安全", "Network & security"), t_en(lang, "配置全局出口代理、请求超时与内网访问策略。", "Configure egress proxy, HTTP timeout, and private-network access.")),
            ("delivery", "bell", t_en(lang, "通知与投递", "Notifications & delivery"), t_en(lang, "管理此设备的桌面系统通知与飞书、钉钉、企业微信、推推和 Webhook 投递目标。", "Manage desktop notifications and reusable Feishu, DingTalk, WeCom, Tuitui, and Webhook targets.")),
            ("data", "history", t_en(lang, "运行与历史", "Execution & history"), t_en(lang, "管理历史记录保留策略、电源防休眠与唤醒后漏跑补执行窗口。", "Manage run history retention, sleep prevention, and wake catch-up window.")),
        ];
        let mut sidebar = ui::vstack(2.).w(px(190.)).flex_shrink_0()
            .child(div().px(px(10.)).pb(px(10.)).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(t_en(lang, "设置", "Settings")));
        for (key, ic, label, _) in &sections {
            let is_act = active == *key;
            let k = *key;
            sidebar = sidebar.child(ui::hstack(8.).id(SharedString::from(format!("settings-nav-{key}"))).h(px(34.)).px(px(10.)).rounded(px(8.)).cursor_pointer()
                .bg(if is_act { pal.active_bg } else { theme::clear() }).hover(move |s| s.bg(pal.active_bg))
                .text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(if is_act { pal.ink } else { pal.ink_secondary })
                .child(icons::icon(ic, 14., if is_act { pal.ink } else { pal.ink_secondary })).child(label.clone())
                .on_click(cx.listener(move |this, _, _, cx| {
                    stash_if_dirty(this, cx); this.dropdown = None; this.settings_section = k.into();
                    if k == "runtime" { this.ensure_agent_clis_loaded(); } cx.notify();
                })));
        }
        let (_, _, title, subtitle) = sections.iter().find(|(k, ..)| *k == active).cloned().unwrap();

        let body = match active {
            "runtime" => self.render_settings_runtime(&draft, &pal, window, cx),
            "network" => self.render_settings_network(&draft, &pal, window, cx),
            "delivery" => self.render_settings_delivery(&pal, window, cx),
            "data" => self.render_settings_data(&draft, &pal, window, cx),
            _ => self.render_settings_general(&pal, cx),
        };
        let dirty = self.settings_dirty;
        let save_bar = ui::row_between(12.).px(px(14.)).py(px(10.)).mt(px(8.)).rounded(px(12.))
            .border_1().border_color(if dirty { pal.amber } else { pal.hairline }).bg(pal.sheet_bg)
            .child(div().text_size(px(13.)).font_weight(if dirty { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                .text_color(if dirty { pal.amber } else { pal.ink_muted })
                .child(if dirty { t_en(lang, "未保存（保存后生效）", "Unsaved changes (save to apply)") } else { t_en(lang, "当前配置已保存", "All settings saved") }))
            .child(ui::hstack(8.)
                .when(dirty, |el| el.child(ui::button("discard-global-settings", t_en(lang, "放弃", "Discard"), &pal, ui::BtnKind::Ghost, false)
                    .on_click(cx.listener(|this, _, _, cx| this.discard_settings(cx)))))
                .child(ui::button("save-global-settings", t_en(lang, "保存设置", "Save settings"), &pal, ui::BtnKind::Primary, false)
                    .on_click(cx.listener(|this, _, w, cx| this.save_settings(w, cx)))));

        let main = ui::vstack(0.).flex_1().min_w(px(0.)).min_h(px(0.))
            .child(ui::row_between(8.).pb(px(14.)).border_b_1().border_color(pal.hairline)
                .child(ui::vstack(3.).child(div().text_size(px(19.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(title)).child(ui::hint_text(subtitle, &pal)))
                .child(ui::icon_button("close-settings", "x", 16., &pal, Some(pal.ink_secondary))
                    .on_click(cx.listener(|this, _, _, cx| { stash_if_dirty(this, cx); this.close_settings(); cx.notify(); }))))
            .child(ui::vstack(0.).flex_1().min_h(px(0.)).pt(px(12.)).pr(px(6.)).child(body)
                .overflow_y_scrollbar().id(SharedString::from(format!("settings-scroll-{active}"))))
            .child(save_bar);

        let max_h = 860.0_f32.min(vp.height.as_f32() - 32.0);
        let panel = div().id("settings-panel").w(px(1040.0_f32.min(vp.width.as_f32() * 0.94))).h(px(max_h)).max_h(px(max_h))
            .p(px(20.)).rounded(px(20.)).border_1().border_color(pal.sheet_border).bg(pal.sheet_bg)
            .shadow_lg().flex().gap(px(18.)).overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(sidebar).child(main);

        Some(div().absolute().inset_0().bg(pal.backdrop_bg).flex().items_center().justify_center().occlude()
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| this.handle_drag_mouse_move(ev, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.finish_active_drag(cx)))
            .child(ui::animate_modal_card("modal-anim-settings", panel.into_any_element(), self.reduced_motion))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| { stash_if_dirty(this, cx); this.close_settings(); cx.notify(); }))
            .into_any_element())
    }

    fn render_settings_runtime(&mut self, draft: &AppSettings, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.language;
        let mut bar = div().flex().flex_wrap().items_center().gap(px(8.)).p(px(10.)).rounded(px(11.)).border_1().border_color(pal.hairline).bg(pal.well_bg);
        if self.agent_clis.is_none() || self.probing_agent_clis {
            bar = bar.child(ui::status_dot(10., pal.sky))
                .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(pal.ink_muted).child(t_en(lang, "正在探测本机 Agent CLI…", "Scanning local Agent CLIs…")));
        } else {
            let clis = self.agent_clis.clone().unwrap_or_default();
            bar = bar.child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(pal.ink_muted).child(t_en(lang, "已探测", "Detected")));
            if clis.is_empty() { bar = bar.child(div().text_size(px(12.)).text_color(pal.ink_muted).child(t_en(lang, "未探测到本机 CLI", "No local CLIs detected"))); }
            for cli in clis {
                let (id, name, cmd) = (cli.id.clone(), cli.name.clone(), cli.command.clone());
                bar = bar.child(ui::hstack(6.).id(SharedString::from(format!("add-cli-{}", cli.id))).px(px(10.)).py(px(4.)).rounded(px(12.))
                    .border_1().border_color(pal.hairline_strong).bg(pal.sheet_elevated).cursor_pointer().hover(move |s| s.bg(pal.active_bg))
                    .text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(pal.ink)
                    .child(ui::status_dot(6., pal.ok)).child(name.clone())
                    .when(!cli.version.is_empty(), |el| el.child(div().font_family(theme::mono_font()).text_size(px(11.)).text_color(pal.ink_muted).child(cli.version)))
                    .on_click(cx.listener(move |this, _, _, cx| push_new_rt(this, name.clone(), id.clone(), cmd.clone(), cx))));
            }
            bar = bar.child(ui::button("rescan-clis", t_en(lang, "重新探测", "Detect again"), pal, ui::BtnKind::Ghost, false).h(px(26.)).px(px(8.)).ml_auto()
                .child(icons::icon("refresh", 12., pal.ink_secondary)).on_click(cx.listener(|this, _, _, cx| { this.refresh_agent_clis(); cx.notify(); })));
        }
        let mut group = ui::vstack(10.).pb(px(12.)).child(bar)
            .child(ui::hint_text(t_en(lang, "这里的环境变量会同时传给后台 Agent 和 AI 追问终端，Bot 自己的环境变量优先。每行一个 KEY=VALUE。", "These variables are shared by background Agents and follow-up terminals. Bot-level values take precedence. One KEY=VALUE per line."), pal))
            .child(ui::button("add-agent-runtime", t_en(lang, "新增共享环境", "Add shared environment"), pal, ui::BtnKind::Ghost, false).self_start().h(px(30.)).px(px(10.))
                .child(icons::icon("plus", 13., pal.ink_secondary)).on_click(cx.listener(|this, _, _, cx| push_new_rt(this, String::new(), String::new(), String::new(), cx))));
        if draft.agent_runtimes.is_empty() {
            group = group.child(ui::hint_text(t_en(lang, "还没有共享运行环境，点击上方已探测 CLI 或「新增共享环境」快速添加。", "No shared runtime yet. Click a detected CLI above or add one manually."), pal));
        }
        for rt in &draft.agent_runtimes {
            let (p, id_rm) = (format!("settings:rt:{}:", rt.id), rt.id.clone());
            let env_def = rt.env.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("\n");
            let hdr = if !rt.name.is_empty() { rt.name.clone() } else if !rt.cli_id.is_empty() { rt.cli_id.clone() } else { t_en(lang, "共享环境", "Shared environment") };
            group = group.child(ui::vstack(8.).p(px(12.)).rounded(px(11.)).border_1().border_color(pal.hairline).bg(pal.well_bg)
                .child(ui::row_between(8.)
                    .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink_secondary).child(hdr))
                    .child(ui::button(SharedString::from(format!("rt-remove-{}", rt.id)), t_en(lang, "移除", "Remove"), pal, ui::BtnKind::Ghost, false).h(px(24.)).px(px(8.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(d) = this.ensure_settings_draft() { d.agent_runtimes.retain(|r| r.id != id_rm); }
                            this.remove_inputs_with_prefix(&format!("settings:rt:{id_rm}:")); this.settings_dirty = true; cx.notify();
                        }))))
                .child(div().flex().flex_wrap().gap(px(8.))
                    .child(div().w(px(220.)).child(self.settings_input(&format!("{p}name"), &rt.name, &t_en(lang, "例如 公司代理", "e.g. Work proxy"), 32., window, cx, t_en(lang, "环境名称", "Environment name"), pal)))
                    .child(div().w(px(160.)).child(self.settings_input(&format!("{p}cli"), &rt.cli_id, "claude / codex / agy", 32., window, cx, "CLI ID".into(), pal)))
                    .child(div().w(px(220.)).child(self.settings_input(&format!("{p}command"), &rt.command, "/usr/local/bin/...", 32., window, cx, t_en(lang, "可执行文件路径（可选）", "Executable path (optional)"), pal)))
                    .child(div().w(px(180.)).child(self.settings_input(&format!("{p}model"), &rt.model, &t_en(lang, "留空使用 CLI 默认", "Leave blank for default"), 32., window, cx, t_en(lang, "默认模型（可选）", "Default model (optional)"), pal))))
                .child(self.textarea_widget(&format!("{p}env"), &env_def, "HTTP_PROXY=http://127.0.0.1:7890\nHTTPS_PROXY=http://127.0.0.1:7890", 2, window, cx)));
        }
        group.into_any_element()
    }

    fn render_settings_general(&mut self, pal: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.language;
        let auto_check = self.prefs.auto_check_updates;
        let launch_on = self.launch_at_login;
        let ver = env!("CARGO_PKG_VERSION");
        let tz = faro_core::config::local_tz_label();
        let elig = matches!(self.update_eligibility, faro_core::updater::UpdateEligibility::Eligible { .. });
        let inst = self.update_install.clone();
        let is_inst = matches!(inst, UpdateInstallState::Downloading { .. } | UpdateInstallState::Verifying | UpdateInstallState::Extracting | UpdateInstallState::Applying);
        let mut actions = ui::hstack(8.);
        match &inst {
            UpdateInstallState::Downloading { .. } => {
                actions = actions.child(ui::button("btn-cancel-update", t_en(lang, "取消下载", "Cancel"), pal, ui::BtnKind::Normal, false)
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_self_update(cx))));
            }
            UpdateInstallState::Idle | UpdateInstallState::Failed(_) => {
                if let Some(Ok(ref r)) = self.update_result {
                    if r.update_available {
                        let url = r.release_url.clone();
                        if elig && r.asset.is_some() {
                            actions = actions.child(ui::button("btn-install-update", t_en(lang, "立即更新并重启", "Update & Restart"), pal, ui::BtnKind::Primary, false)
                                .on_click(cx.listener(|this, _, _, cx| this.start_self_update(cx))))
                                .child(ui::button("btn-open-release-url", t_en(lang, "Release 页", "Release notes"), pal, ui::BtnKind::Normal, false)
                                    .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url))));
                        } else {
                            actions = actions.child(ui::button("btn-open-release-url", t_en(lang, "前往下载", "Download"), pal, ui::BtnKind::Primary, false)
                                .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url))));
                        }
                    }
                }
                actions = actions.child(ui::button("btn-check-updates", if self.update_checking { t_en(lang, "检查中…", "Checking…") } else { t_en(lang, "检查更新", "Check for updates") }, pal, ui::BtnKind::Normal, self.update_checking || is_inst)
                    .on_click(cx.listener(|this, _, _, cx| { this.trigger_update_check(false); cx.notify(); })));
            }
            _ => {}
        }
        let status_line: Option<(String, gpui::Rgba)> = match &inst {
            UpdateInstallState::Downloading { received, total } => {
                let rec = *received as f64 / 1_048_576.0;
                let msg = if *total > 0 {
                    let tot = *total as f64 / 1_048_576.0;
                    let pct = ((*received as f64 / *total as f64) * 100.0).min(100.0);
                    if lang == UiLanguage::En { format!("Downloading update… {pct:.0}% ({rec:.1} / {tot:.1} MB)") } else { format!("正在下载更新… {pct:.0}%（{rec:.1} / {tot:.1} MB）") }
                } else { format!("Downloading update… {rec:.1} MB") };
                Some((msg, pal.sky))
            }
            UpdateInstallState::Verifying => Some((t_en(lang, "正在校验 SHA-256、代码签名与公证票据…", "Verifying SHA-256, code signature, and notarization…"), pal.sky)),
            UpdateInstallState::Extracting => Some((t_en(lang, "正在解压更新包…", "Extracting update bundle…"), pal.sky)),
            UpdateInstallState::Applying => Some((t_en(lang, "校验通过，正在原地替换应用并重启…", "Verified. Applying update and relaunching…"), pal.ok)),
            UpdateInstallState::Failed(e) => Some((if lang == UiLanguage::En { format!("Update failed: {e}") } else { format!("更新失败：{e}") }, pal.crit)),
            UpdateInstallState::Idle => match &self.update_result {
                Some(Ok(r)) if r.update_available => Some((if lang == UiLanguage::En { format!("New version available: v{}", r.latest) } else { format!("发现新版本：v{}", r.latest) }, pal.amber)),
                Some(Ok(_)) => Some((t_en(lang, "当前已是最新版本", "You are on the latest version"), pal.ok)),
                Some(Err(e)) => Some((if lang == UiLanguage::En { format!("Update check failed: {e}") } else { format!("检查更新失败：{e}") }, pal.crit)),
                None => None,
            },
        };
        let ratio = match &inst { UpdateInstallState::Downloading { received, total } if *total > 0 => Some((*received as f32 / *total as f32).clamp(0.0, 1.0)), _ => None };
        let fallback = if matches!(inst, UpdateInstallState::Idle) {
            if let Some(Ok(ref r)) = self.update_result {
                if r.update_available && r.asset.is_none() {
                    Some(t_en(lang, "该版本未附带 .app.zip 在线更新包，请点击「前往下载」手动安装。", "This release has no .app.zip archive for in-app updates; download manually."))
                } else if r.update_available {
                    match &self.update_eligibility {
                        faro_core::updater::UpdateEligibility::Ineligible { reason_zh, reason_en } => Some(if lang == UiLanguage::En { reason_en.clone() } else { reason_zh.clone() }),
                        _ => None,
                    }
                } else { None }
            } else { None }
        } else { None };
        let upd_sub = ui::vstack(3.).child(mono_sub(if lang == UiLanguage::En { format!("Faro v{ver} · Local timezone {tz} · GitHub Releases") } else { format!("Faro v{ver} · 本地时区 {tz} · GitHub Releases") }, pal))
            .when_some(status_line, |el, (m, c)| el.child(div().text_size(px(12.)).text_color(c).child(m)))
            .when_some(ratio, |el, r| el.child(div().w(px(240.)).h(px(5.)).mt(px(2.)).rounded(px(99.)).bg(pal.well_bg).overflow_hidden()
                .child(div().h_full().w(px((r * 240.0).max(4.0))).rounded(px(99.)).bg(pal.sky))))
            .when_some(fallback, |el, n| el.child(ui::hint_text(n, pal))).into_any_element();

        let active_custom = self.prefs.custom_theme.clone();
        let mut theme_chips = div().flex().flex_wrap().items_center().justify_end().gap(px(6.));
        let is_dark = active_custom.is_none() && self.theme == theme::ThemeKind::Dark;
        let is_light = active_custom.is_none() && self.theme == theme::ThemeKind::Light;
        theme_chips = theme_chips
            .child(ui::button("theme-builtin-dark", t_en(lang, "深色", "Dark"), pal, if is_dark { ui::BtnKind::Primary } else { ui::BtnKind::Normal }, false)
                .h(px(28.)).px(px(10.))
                .on_click(cx.listener(|this, _, _, cx| this.select_builtin_theme(theme::ThemeKind::Dark, cx))))
            .child(ui::button("theme-builtin-light", t_en(lang, "浅色", "Light"), pal, if is_light { ui::BtnKind::Primary } else { ui::BtnKind::Normal }, false)
                .h(px(28.)).px(px(10.))
                .on_click(cx.listener(|this, _, _, cx| this.select_builtin_theme(theme::ThemeKind::Light, cx))));
        for (ti, ct) in self.custom_themes.iter().enumerate() {
            let is_ct = active_custom.as_deref() == Some(ct.id.as_str());
            let cid = ct.id.clone();
            theme_chips = theme_chips.child(ui::button(SharedString::from(format!("theme-custom-{ti}")), ct.name.clone(), pal,
                if is_ct { ui::BtnKind::Primary } else { ui::BtnKind::Normal }, false).h(px(28.)).px(px(10.))
                .on_click(cx.listener(move |this, _, _, cx| this.select_custom_theme(&cid, cx))));
        }
        theme_chips = theme_chips
            .child(ui::button("theme-open-dir", t_en(lang, "主题目录", "Themes folder"), pal, ui::BtnKind::Ghost, false).h(px(28.)).px(px(8.))
                .on_click(cx.listener(|this, _, _, cx| { this.bridge.open_themes_folder(); this.reload_custom_themes(false, cx); })))
            .child(ui::button("theme-reload", t_en(lang, "重载", "Reload"), pal, ui::BtnKind::Ghost, false).h(px(28.)).px(px(8.))
                .on_click(cx.listener(|this, _, _, cx| this.reload_custom_themes(true, cx))));
        let themes_path = crate::theme::themes_dir(&self.paths.data_dir).display().to_string();

        ui::vstack(6.).pb(px(12.))
            .child(kv_row(t_en(lang, "界面语言", "Language"), None, ui::button("btn-language", language_label(lang), pal, ui::BtnKind::Normal, false)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_language(cx)))))
            .child(kv_row(t_en(lang, "外观主题", "Appearance & Theme"),
                Some(mono_sub(if lang == UiLanguage::En { format!("Hot-reload JSON palettes from {themes_path}") } else { format!("支持 {themes_path}/*.json 实时热重载") }, pal)),
                theme_chips))
            .child(kv_row(t(lang, "定时计划"), Some(ui::hint_text(t_en(lang, "管理各 Bot 的定时计划与运行时间", "Manage Bot schedules and run times"), pal).into_any_element()),
                ui::button("btn-plans", t_en(lang, "管理计划", "Manage schedules"), pal, ui::BtnKind::Normal, false)
                    .on_click(cx.listener(|this, _, _, cx| this.navigate(CenterMode::Automations, cx)))))
            .child(kv_row(t_en(lang, "SQLite 本地存储", "SQLite local storage"), Some(mono_sub(self.status.as_ref().map(|s| s.db_path.clone()).unwrap_or_default(), pal)),
                ui::button("btn-open-reports-settings", t(lang, "报告目录"), pal, ui::BtnKind::Normal, false)
                    .on_click(cx.listener(|this, _, _, _| this.bridge.open_reports_folder()))))
            .when(crate::launch_agent::is_supported(), |el| el.child(
                ui::switch_row("glob-launch-at-login", t_en(lang, "登录 macOS 时自动启动", "Launch at login"),
                    Some(t_en(lang, "通过用户级 LaunchAgent 在登录时自动启动 Faro，便于定时任务静默值守。", "Starts Faro automatically via a user LaunchAgent so scheduled Bots stay active.").into()), launch_on, pal).py(px(7.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        match crate::launch_agent::set_enabled(!launch_on) {
                            Ok(st) => { this.launch_at_login = st; this.toast(if st { t_en(this.language, "已开启登录时自动启动", "Launch at login enabled") } else { t_en(this.language, "已关闭登录时自动启动", "Launch at login disabled") }); }
                            Err(e) => this.toast(e),
                        }
                        cx.notify();
                    }))))
            .child(ui::switch_row("glob-auto-check-updates", t_en(lang, "启动时检查更新", "Check for updates on startup"),
                Some(t_en(lang, "启动时检查一次 GitHub Releases，检测到新版本后仅在侧栏轻提示，不会自动重启。", "Checks GitHub Releases once on launch and shows a quiet sidebar badge when a new version is available.").into()), auto_check, pal).py(px(7.))
                .on_click(cx.listener(move |this, _, _, cx| { this.prefs.auto_check_updates = !auto_check; this.prefs.save_async(&this.paths.data_dir); cx.notify(); })))
            .child(kv_row(t_en(lang, "版本与更新", "Version & Updates"), Some(upd_sub), actions))
            .into_any_element()
    }

    fn render_settings_data(&mut self, draft: &AppSettings, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.language;
        let (keep_run, keep_watch) = (draft.keep_awake_while_running, draft.keep_awake_on_ac_watch);
        let st = &self.storage_stats;
        let sub = if st.freelist_bytes >= 64 * 1024 {
            if lang == UiLanguage::En { format!("{} · {} reclaimable", format_bytes(st.db_bytes), format_bytes(st.freelist_bytes)) }
            else { format!("{} · 可回收 {}", format_bytes(st.db_bytes), format_bytes(st.freelist_bytes)) }
        } else if lang == UiLanguage::En { format!("{} · {} runs · {} obs", format_bytes(st.db_bytes), st.runs_total, st.observations_total) }
        else { format!("{} · {} 条运行 · {} 条采集", format_bytes(st.db_bytes), st.runs_total, st.observations_total) };
        let busy = self.compacting_storage;
        ui::vstack(8.).pb(px(12.))
            .child(ui::field_wrap(t_en(lang, "历史数据保留天数（默认 30，0 不限制）", "Data retention days (default 30, 0 = unlimited)"), pal, self.settings_input("settings:retention-days", &draft.retention_days.to_string(), "30", 38., window, cx, String::new(), pal)))
            .child(ui::field_wrap(t_en(lang, "每个 Bot 自动保留历史条数（0 不限制）", "History runs kept per Bot (0 = unlimited)"), pal, self.settings_input("settings:max-runs", &draft.max_runs_per_bot.to_string(), "30", 38., window, cx, String::new(), pal)))
            .child(ui::field_wrap(t_en(lang, "数据库体积上限（MB，默认 256，0 不限制）", "Database size limit (MB, default 256, 0 = unlimited)"), pal, self.settings_input("settings:max-db-mb", &draft.max_db_size_mb.to_string(), "256", 38., window, cx, String::new(), pal)))
            .child(ui::switch_row("glob-keep-awake-run", t(lang, "任务运行期间阻止系统休眠"), Some(t(lang, "开启后仍允许锁屏和关闭显示器，仅防止长任务因系统空闲休眠中断。").into()), keep_run, pal).py(px(7.))
                .on_click(cx.listener(move |this, _, _, cx| { if let Some(d) = this.ensure_settings_draft() { d.keep_awake_while_running = !keep_run; } this.settings_dirty = true; cx.notify(); })))
            .child(ui::switch_row("glob-keep-awake-watch", t(lang, "锁屏值守模式（仅接通电源时）"), Some(t(lang, "只要存在启用的定时计划且正在充电，锁屏后也保持调度活跃。合盖拔电深度休眠仍受硬件限制。").into()), keep_watch, pal).py(px(7.))
                .on_click(cx.listener(move |this, _, _, cx| { if let Some(d) = this.ensure_settings_draft() { d.keep_awake_on_ac_watch = !keep_watch; } this.settings_dirty = true; cx.notify(); })))
            .child(ui::field_wrap(t(lang, "唤醒后漏跑补执行窗口（小时，0=不补跑）"), pal, self.settings_input("settings:catch-up", &draft.schedule_catch_up_hours.to_string(), "6", 38., window, cx, String::new(), pal)))
            .child(kv_row(t_en(lang, "本地数据库", "Local database"), Some(ui::hint_text(sub, pal).into_any_element()),
                ui::button("settings-compact-db", if busy { t_en(lang, "清理压缩中…", "Compacting…") } else { t_en(lang, "立即清理并压缩", "Clean & Compact") }, pal, ui::BtnKind::Normal, busy)
                    .on_click(cx.listener(|this, _, _, cx| { if !this.compacting_storage { this.compacting_storage = true; this.bridge.compact_storage(); cx.notify(); } })))
                .pt(px(8.)).mt(px(4.)).border_t_1().border_color(pal.hairline))
            .into_any_element()
    }

    fn render_settings_network(&mut self, draft: &AppSettings, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (lang, pf, ap) = (self.language, draft.proxy_filters_destinations, draft.allow_private_network);
        ui::vstack(8.).pb(px(12.))
            .child(ui::field_wrap(t_en(lang, "HTTPS 出口代理（例如 http://127.0.0.1:7890）", "HTTPS egress proxy (e.g. http://127.0.0.1:7890)"), pal, self.settings_input("settings:proxy", &draft.egress_proxy_url, "", 38., window, cx, String::new(), pal)))
            .child(ui::vstack(4.).child(ui::checkbox_control("glob-proxy-filters", pf, pal, t_en(lang, "代理限制私网目标", "Proxy blocks private-network targets"))
                .on_click(cx.listener(move |this, _, _, cx| { if let Some(d) = this.ensure_settings_draft() { d.proxy_filters_destinations = !pf; } this.settings_dirty = true; cx.notify(); })))
                .child(ui::hint_text(t_en(lang, "代理解析域名时，仅在代理已配置为阻止访问私网和环回地址的情况下启用。", "Enable only when your proxy resolves DNS and blocks private/loopback destinations."), pal)))
            .child(ui::field_wrap(t_en(lang, "默认 HTTP 超时（秒）", "Default HTTP timeout (seconds)"), pal, self.settings_input("settings:timeout", &draft.http_timeout_seconds.to_string(), "20", 38., window, cx, String::new(), pal)))
            .child(ui::switch_row("glob-private", t_en(lang, "允许访问内网或环回地址", "Allow private or loopback addresses"),
                Some(t_en(lang, "默认关闭防 SSRF。仅当 Bot 需要监控内网自建服务时开启。", "Private-network access is blocked by default to prevent SSRF. Enable only if Bots monitor internal services.").into()), ap, pal).py(px(7.))
                .on_click(cx.listener(move |this, _, _, cx| { if let Some(d) = this.ensure_settings_draft() { d.allow_private_network = !ap; } this.settings_dirty = true; cx.notify(); })))
            .into_any_element()
    }

    fn render_settings_delivery(&mut self, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.language;
        let lbl = move |v: &str| match v { "errors" => t_en(lang, "仅失败或部分完成", "Failures and partial runs only"), "all" => t_en(lang, "所有新结果", "All new results"), _ => t_en(lang, "关闭", "Off") };
        let sel = self.select_control("desktop-notice", lbl(&self.prefs.notices), move || ["off", "errors", "all"].into_iter().map(|v| DropdownOption {
            value: v.into(), label: lbl(v), on_select: Rc::new(move |this, cx| { this.prefs.notices = v.into(); this.settings_dirty = true; cx.notify(); }),
        }).collect(), cx);
        let delivery = self.render_global_delivery_section(window, cx);
        ui::vstack(12.).pb(px(12.))
            .child(div().pb(px(14.)).border_b_1().border_color(pal.hairline).child(ui::field_wrap(t_en(lang, "系统通知 · 此设备", "System notifications · this device"), pal,
                ui::vstack(4.).child(sel).child(ui::hint_text(t_en(lang, "只显示 Bot 名称和状态。收件箱中的旧记录不会触发提醒。", "Shows only Bot name and status. Older inbox entries will not alert."), pal)))))
            .child(delivery).into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn settings_input(&mut self, key: &str, value: &str, ph: &str, height: f32, window: &mut Window, cx: &mut Context<Self>, label: String, pal: &Palette) -> AnyElement {
        let input = self.input_widget(key, value, ph, false, height, window, cx);
        if label.is_empty() { input } else { ui::vstack(4.).child(div().text_size(px(11.)).text_color(pal.ink_muted).child(label)).child(input).into_any_element() }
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
