//! Read-only Starter Workflow Templates for 30-second Empty-State Onboarding.
//!
//! Each template imports a safe two-step Script/Probe -> AI watch chain via the
//! standard `faro-bots-v1` portability bundle. When no runnable local AI CLI is
//! detected, the upstream read-only Bot is enabled immediately while the
//! downstream AI Bot degrades gracefully to paused (`enabled: false`).

use faro_core::portability::{BotExportBundle, ExportedBot, EXPORT_SCHEMA_V1};
use gpui::prelude::*;
use gpui::{
    div, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled,
};
use serde_json::json;

use crate::i18n::{t_en, UiLanguage};
use crate::icons;
use crate::models::{
    BotConfig, BotSpec, ChainTrigger, CompareOp, DetectedAgentCli, JudgeSpec, Predicate,
    ResolvedAgentRuntime, RouteSpec, Severity, SourceSpec,
};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui;

#[derive(Clone, Copy, Debug)]
pub struct StarterTemplateDef {
    pub id: &'static str,
    pub icon: &'static str,
    pub title_zh: &'static str,
    pub title_en: &'static str,
    pub menu_zh: &'static str,
    pub menu_en: &'static str,
    pub desc_zh: &'static str,
    pub desc_en: &'static str,
    pub up_avatar: &'static str,
    pub down_avatar: &'static str,
    pub when_zh: &'static str,
    pub when_en: &'static str,
}

pub const STARTER_TEMPLATES: &[StarterTemplateDef] = &[
    StarterTemplateDef {
        id: "mac-health-chain",
        icon: "activity",
        title_zh: "本机健康巡检 → AI 诊断",
        title_en: "Mac Health Check → AI Triage",
        menu_zh: "模板：本机健康巡检 → AI 诊断",
        menu_en: "Template: Mac Health → AI Triage",
        desc_zh: "只读采集磁盘与系统负载；仅当磁盘 > 85% 或异常时交棒 AI 排查。",
        desc_en: "Read-only disk & load check; hands off to AI only when disk > 85% or on error.",
        up_avatar: "teal-night",
        down_avatar: "silver-lilac",
        when_zh: "异常时",
        when_en: "On alert",
    },
    StarterTemplateDef {
        id: "git-repo-chain",
        icon: "fileText",
        title_zh: "Git 变更巡检 → AI 简报",
        title_en: "Git Status Watch → AI Brief",
        menu_zh: "模板：Git 变更巡检 → AI 简报",
        menu_en: "Template: Git Status → AI Brief",
        desc_zh: "只读查看分支、未提交改动与近期提交，再由 AI 整理简洁日报。",
        desc_en: "Read-only branch, working tree & recent commits summary, formatted by AI.",
        up_avatar: "warm-terracotta",
        down_avatar: "rose-noon",
        when_zh: "完成后",
        when_en: "Always",
    },
    StarterTemplateDef {
        id: "http-probe-chain",
        icon: "globe",
        title_zh: "接口健康探测 → AI 研判",
        title_en: "Endpoint Probe → AI Analyst",
        menu_zh: "模板：接口健康探测 → AI 研判",
        menu_en: "Template: Endpoint Probe → AI Analyst",
        desc_zh: "只读 GET 探活并记录耗时；仅失败时拉起 AI 分析可能根因。",
        desc_en: "Read-only GET probe with latency tracking; triggers AI triage only on failure.",
        up_avatar: "ink-blue",
        down_avatar: "plum-dusk",
        when_zh: "异常时",
        when_en: "On alert",
    },
];

pub fn find_template(id: &str) -> Option<&'static StarterTemplateDef> {
    STARTER_TEMPLATES.iter().find(|t| t.id == id)
}

pub fn preferred_runnable_cli(app: &AppState) -> Option<DetectedAgentCli> {
    let clis = app.agent_clis.as_ref()?;
    if let Some(last) = app.prefs.last_follow_up_model() {
        if let Some(found) = clis.iter().find(|c| c.id == last.cli_id && c.runnable) {
            return Some(found.clone());
        }
    }
    clis.iter().find(|c| c.runnable).cloned()
}

fn cli_script_source(cmd: &str, every_seconds: u64) -> SourceSpec {
    SourceSpec {
        id: "cli".into(),
        adapter: "cli".into(),
        target: String::new(),
        enabled: true,
        every_seconds,
        window_seconds: every_seconds,
        auth_ref: String::new(),
        params: json!({
            "script_command": "/bin/sh",
            "script_args": ["-c", cmd],
        }),
    }
}

fn agent_source(instruction: &str) -> SourceSpec {
    SourceSpec {
        id: "agent".into(),
        adapter: "agent".into(),
        target: String::new(),
        enabled: true,
        every_seconds: 86400,
        window_seconds: 86400,
        auth_ref: String::new(),
        params: json!({ "instruction": instruction }),
    }
}

fn base_upstream_config(avatar: &str) -> BotConfig {
    BotConfig {
        avatar: avatar.into(),
        inherit_agent_runtime: false,
        notify_enabled: false,
        notify_channels: vec!["file".into()],
        params: json!({ "script_command": "", "script_args": [], "max_output_chars": 20000 }),
        ..Default::default()
    }
}

fn base_downstream_config(
    avatar: &str,
    upstream_id: &str,
    when: &str,
    cli: Option<&DetectedAgentCli>,
) -> BotConfig {
    BotConfig {
        avatar: avatar.into(),
        inherit_agent_runtime: false,
        alert_enabled: when != "always",
        agent_runtime: cli.map(|c| ResolvedAgentRuntime {
            cli_id: c.id.clone(),
            command: c.command.clone(),
            model: String::new(),
            env: Default::default(),
        }),
        chain_trigger: Some(ChainTrigger {
            enabled: true,
            upstream_bot_id: upstream_id.into(),
            when: when.into(),
            ..Default::default()
        }),
        notify_enabled: false,
        notify_channels: vec!["file".into()],
        params: json!({ "instruction": "" }),
        ..Default::default()
    }
}

/// Builds a `faro-bots-v1` export bundle for the given starter template.
/// Returns `(bundle, ai_enabled)`.
pub fn build_template_bundle(
    template_id: &str,
    lang: UiLanguage,
    cli: Option<&DetectedAgentCli>,
) -> Option<(BotExportBundle, bool)> {
    let tpl = find_template(template_id)?;
    let ai_enabled = cli.is_some();
    let en = lang == UiLanguage::En;

    let bots = match tpl.id {
        "mac-health-chain" => {
            let up_id = "tpl_mac_health_check";
            let cmd = "echo '=== Disk & Load (read-only) ==='; df -h /; echo; uptime; echo; vm_stat | head -n 6; DISK_PCT=$(df -Pk / | awk 'NR==2{gsub(/%/,\"\",$5); print $5+0}'); LOAD_1M=$(uptime | sed -E 's/.*load averages?: ([0-9.]+).*/\\1/' | awk '{print $1+0}'); echo \"FARO_METRIC disk_pct=${DISK_PCT:-0} load_1m=${LOAD_1M:-0}\"";
            let up = ExportedBot {
                id: up_id.into(),
                name: if en { "Mac Health Check" } else { "Mac 磁盘与负载体检" }.into(),
                description: if en { "Read-only disk usage and load average probe" } else { "只读采集根卷磁盘占用与系统负载" }.into(),
                bot_type: "cli_task".into(),
                enabled: true,
                config: base_upstream_config(tpl.up_avatar),
                spec: BotSpec {
                    sources: vec![cli_script_source(cmd, 1800)],
                    judge: JudgeSpec {
                        predicates: vec![Predicate {
                            metric: "disk_pct".into(),
                            op: CompareOp::Gt,
                            value: 85.0,
                            severity: Severity::High,
                            require_windows: 1,
                            title_template: String::new(),
                        }],
                        ..Default::default()
                    },
                    routes: vec![RouteSpec::default()],
                },
            };
            let instruction = if en {
                "Review the upstream read-only Mac health snapshot. Summarize disk usage, load average, and give 2-3 safe read-only next checks. Do not modify system files. End with <!-- faro:alert=none --> if healthy, otherwise <!-- faro:alert=high -->."
            } else {
                "根据上游只读的 Mac 磁盘与负载快照，给出简明健康评级（正常/关注/告警）、关键指标说明与 2-3 条安全的只读排查建议。不要修改系统文件。若状态健康，在末尾输出 <!-- faro:alert=none -->；否则输出 <!-- faro:alert=high -->。"
            };
            let down = ExportedBot {
                id: "tpl_mac_health_ai".into(),
                name: if en { "AI Health Triage" } else { "AI 运维诊断师" }.into(),
                description: if en { "Explains abnormal disk or load alerts from upstream" } else { "仅在磁盘越线或异常时分析根因" }.into(),
                bot_type: "agent_task".into(),
                enabled: ai_enabled,
                config: base_downstream_config(tpl.down_avatar, up_id, "on_attention", cli),
                spec: BotSpec {
                    sources: vec![agent_source(instruction)],
                    judge: JudgeSpec::default(),
                    routes: vec![RouteSpec::default()],
                },
            };
            vec![up, down]
        }
        "git-repo-chain" => {
            let up_id = "tpl_git_status_watch";
            let cmd = "echo '=== Git Read-Only Snapshot ==='; if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then echo \"branch: $(git branch --show-current)\"; git status --short; echo '--- recent commits ---'; git log -n 5 --oneline; else echo 'Not inside a Git repository. Set Working directory in Bot settings to inspect a repo.'; fi";
            let up = ExportedBot {
                id: up_id.into(),
                name: if en { "Git Status Watch" } else { "Git 变更巡检" }.into(),
                description: if en { "Read-only branch, status and recent commits snapshot" } else { "只读查看分支、未提交改动与最近 5 条提交" }.into(),
                bot_type: "cli_task".into(),
                enabled: true,
                config: base_upstream_config(tpl.up_avatar),
                spec: BotSpec {
                    sources: vec![cli_script_source(cmd, 3600)],
                    judge: JudgeSpec::default(),
                    routes: vec![RouteSpec::default()],
                },
            };
            let instruction = if en {
                "Turn the upstream read-only Git snapshot into a concise 3-bullet standup brief: branch & pending edits, recent progress, and suggested next step."
            } else {
                "把上游只读的 Git 快照整理成 3 条要点简报：当前分支与未提交改动、近期提交进展、下一步建议。"
            };
            let down = ExportedBot {
                id: "tpl_git_brief_ai".into(),
                name: if en { "AI Repo Brief" } else { "AI 代码日报官" }.into(),
                description: if en { "Summarizes repository changes into a concise brief" } else { "将仓库变更汇总为可读简报" }.into(),
                bot_type: "agent_task".into(),
                enabled: ai_enabled,
                config: base_downstream_config(tpl.down_avatar, up_id, "always", cli),
                spec: BotSpec {
                    sources: vec![agent_source(instruction)],
                    judge: JudgeSpec::default(),
                    routes: vec![RouteSpec { mode: "always".into(), dedupe: "none".into(), ..Default::default() }],
                },
            };
            vec![up, down]
        }
        "http-probe-chain" => {
            let up_id = "tpl_http_probe_check";
            let up = ExportedBot {
                id: up_id.into(),
                name: if en { "Endpoint Probe" } else { "接口健康探测" }.into(),
                description: if en { "Read-only HTTP GET latency and status check" } else { "只读 GET 探活接口状态码与响应耗时" }.into(),
                bot_type: "custom".into(),
                enabled: true,
                config: BotConfig {
                    avatar: tpl.up_avatar.into(),
                    inherit_agent_runtime: false,
                    notify_enabled: false,
                    notify_channels: vec!["file".into()],
                    ..Default::default()
                },
                spec: BotSpec {
                    sources: vec![SourceSpec {
                        id: "http".into(),
                        adapter: "http-probe".into(),
                        target: "https://example.com".into(),
                        enabled: true,
                        every_seconds: 300,
                        window_seconds: 3600,
                        auth_ref: String::new(),
                        params: json!({ "timeout_seconds": 10 }),
                    }],
                    judge: JudgeSpec {
                        predicates: vec![Predicate {
                            metric: "failed".into(),
                            op: CompareOp::Gt,
                            value: 0.0,
                            severity: Severity::High,
                            require_windows: 1,
                            title_template: String::new(),
                        }],
                        ..Default::default()
                    },
                    routes: vec![RouteSpec::default()],
                },
            };
            let instruction = if en {
                "Analyze the upstream HTTP probe failure (status code, latency, error). Suggest 2-3 likely causes and safe read-only verification steps. End with <!-- faro:alert=high --> if action is needed, else <!-- faro:alert=none -->."
            } else {
                "分析上游 HTTP 探活失败信息（状态码、耗时、报错），给出 2-3 个可能原因与安全的只读排查步骤。若需人工介入，末尾输出 <!-- faro:alert=high -->；否则输出 <!-- faro:alert=none -->。"
            };
            let down = ExportedBot {
                id: "tpl_http_analyst_ai".into(),
                name: if en { "AI Probe Analyst" } else { "AI 探活研判师" }.into(),
                description: if en { "Triages endpoint failures triggered by upstream probe" } else { "仅在探活失败时自动分析可能根因" }.into(),
                bot_type: "agent_task".into(),
                enabled: ai_enabled,
                config: base_downstream_config(tpl.down_avatar, up_id, "on_attention", cli),
                spec: BotSpec {
                    sources: vec![agent_source(instruction)],
                    judge: JudgeSpec::default(),
                    routes: vec![RouteSpec::default()],
                },
            };
            vec![up, down]
        }
        _ => return None,
    };

    Some((
        BotExportBundle {
            schema: EXPORT_SCHEMA_V1.into(),
            exported_at: faro_core::config::format_local_sec(faro_core::config::local_now()),
            bots,
            schedules: Vec::new(),
        },
        ai_enabled,
    ))
}

impl AppState {
    pub fn import_starter_template(&mut self, template_id: &str, cx: &mut Context<Self>) {
        self.ensure_agent_clis_loaded();
        let cli = preferred_runnable_cli(self);
        let Some(tpl) = find_template(template_id) else { return };
        let Some((bundle, ai_enabled)) = build_template_bundle(template_id, self.language, cli.as_ref()) else { return };
        let raw = match serde_json::to_string(&bundle) {
            Ok(s) => s,
            Err(e) => {
                self.toast(format!("{}: {e}", t_en(self.language, "模板序列化失败", "Failed to build template")));
                cx.notify();
                return;
            }
        };
        let title = if self.language == UiLanguage::En { tpl.title_en } else { tpl.title_zh }.to_string();
        self.pending_template_import = Some((title, ai_enabled));
        self.bridge.import_bots_json(raw, false);
        cx.notify();
    }
}

fn onboarding_action_btn(id: &'static str, icon_name: &'static str, label: String, pal: &Palette, kind: ui::BtnKind) -> gpui::Stateful<gpui::Div> {
    let fg = match kind {
        ui::BtnKind::Primary => pal.primary_fg,
        ui::BtnKind::Ghost => pal.ink_secondary,
        _ => pal.ink,
    };
    ui::button(id, "", pal, kind, false).h(px(36.)).px(px(14.))
        .child(icons::icon(icon_name, 14., fg))
        .child(label)
}

pub fn render_empty_onboarding(app: &mut AppState, pal: &Palette, cx: &mut Context<AppState>) -> AnyElement {
    let lang = app.language;
    let pal = *pal;
    let no_cli = app.agent_clis.as_ref().is_some_and(|c| !c.iter().any(|x| x.runnable));

    let hero = ui::vstack(8.).items_center().text_center()
        .child(div().size(px(46.)).rounded(px(14.)).bg(pal.sky_tint).flex().items_center().justify_center()
            .child(icons::icon("spark", 22., pal.sky)))
        .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink)
            .child(t_en(lang, "30 秒跑通第一条脚本 + AI 值守链", "Launch your first Script + AI watch chain in 30s")))
        .child(div().max_w(px(520.)).text_size(px(13.)).line_height(px(20.)).text_color(pal.ink_muted)
            .child(t_en(lang, "先用轻量脚本静默探路，有异常再自动交棒本机 AI 排查。选一种方式立刻开始：", "Start with a lightweight read-only check and hand off to your local AI CLI only when needed.")))
        .child(div().flex().flex_wrap().justify_center().gap(px(8.)).mt(px(6.))
            .child(onboarding_action_btn("onboard-ai-builder", "spark", t_en(lang, "用 AI 一句话搭建", "Build with AI"), &pal, ui::BtnKind::Primary)
                .on_click(cx.listener(|this, _, _, cx| this.open_bot_builder(cx))))
            .child(onboarding_action_btn("onboard-manual-create", "plus", t_en(lang, "手动新建 Bot", "Create manually"), &pal, ui::BtnKind::Normal)
                .on_click(cx.listener(|this, _, _, cx| this.open_create_bot_modal_request(cx))))
            .child(onboarding_action_btn("onboard-import-json", "import", t_en(lang, "导入 JSON", "Import JSON"), &pal, ui::BtnKind::Ghost)
                .on_click(cx.listener(|this, _, _, cx| this.open_import_bots_modal(cx)))));

    let mut grid = div().flex().flex_wrap().justify_center().gap(px(12.)).w_full();
    for tpl in STARTER_TEMPLATES {
        let tid = tpl.id.to_string();
        let title = if lang == UiLanguage::En { tpl.title_en } else { tpl.title_zh };
        let desc = if lang == UiLanguage::En { tpl.desc_en } else { tpl.desc_zh };
        let when = if lang == UiLanguage::En { tpl.when_en } else { tpl.when_zh };
        grid = grid.child(
            ui::vstack(10.).id(SharedString::from(format!("onboard-tpl-{tid}"))).flex_1().min_w(px(236.)).max_w(px(310.))
                .p(px(15.)).rounded(px(14.)).border_1().border_color(pal.hairline).bg(pal.well_bg)
                .hover(move |s| s.border_color(pal.hairline_strong))
                .child(ui::row_between(8.)
                    .child(ui::hstack(6.)
                        .child(ui::avatar(Some(tpl.up_avatar), 26.))
                        .child(div().text_size(px(11.)).text_color(pal.ink_muted).child(format!("→ {when} →")))
                        .child(ui::avatar(Some(tpl.down_avatar), 26.)))
                    .child(ui::badge_pill(t_en(lang, "只读安全", "Read-only"), pal.ok_tint, pal.ok).text_size(px(10.5))))
                .child(ui::vstack(4.).flex_1()
                    .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(title))
                    .child(div().text_size(px(12.)).line_height(px(18.)).text_color(pal.ink_muted).child(desc)))
                .child(ui::button(SharedString::from(format!("onboard-tpl-btn-{tid}")), t_en(lang, "一键导入模板", "Import template"), &pal, ui::BtnKind::Normal, false)
                    .w_full().h(px(32.))
                    .on_click(cx.listener(move |this, _, _, cx| this.import_starter_template(&tid, cx)))),
        );
    }

    ui::vstack(18.).w_full().max_w(px(940.)).mx_auto().py(px(18.)).items_center()
        .child(hero)
        .when(no_cli, |el| {
            el.child(ui::banner(
                t_en(lang, "当前未检测到可用本机 AI CLI：导入模板后上游只读巡检立即可跑，下游 AI Bot 会先保持暂停，装好 CLI 后随时启用。", "No runnable local AI CLI detected yet: upstream read-only checks run right away, and downstream AI Bots start paused until a CLI is installed."),
                pal.amber_tint, pal.hairline_strong, pal.amber,
            ))
        })
        .child(ui::vstack(10.).w_full()
            .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink_secondary)
                .child(t_en(lang, "一键导入起始模板（脚本 → AI 联动）", "Starter workflow templates (Script → AI chains)")))
            .child(grid))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use faro_core::db::Database;
    use faro_core::portability::import_bots;

    fn sample_cli() -> DetectedAgentCli {
        DetectedAgentCli {
            id: "claude".into(),
            name: "Claude Code".into(),
            command: "/usr/local/bin/claude".into(),
            version: "1.0.0".into(),
            models: Vec::new(),
            note: String::new(),
            runnable: true,
        }
    }

    #[test]
    fn all_starter_templates_import_cleanly_with_and_without_cli() {
        for tpl in STARTER_TEMPLATES {
            // With CLI detected -> both upstream and downstream enabled and linked.
            let dir_with = tempfile::tempdir().unwrap();
            let db_with = Database::open(dir_with.path().join("faro.db")).unwrap();
            let (bundle_with, ai_on) = build_template_bundle(tpl.id, UiLanguage::Zh, Some(&sample_cli())).unwrap();
            assert!(ai_on, "{}", tpl.id);
            let out_with = import_bots(&db_with, &bundle_with, false).unwrap();
            assert_eq!(out_with.imported_bot_ids.len(), 2, "{}", tpl.id);
            let bots = db_with.list_bots().unwrap();
            let up = bots.iter().find(|b| b.id == out_with.imported_bot_ids[0]).unwrap();
            let down = bots.iter().find(|b| b.id == out_with.imported_bot_ids[1]).unwrap();
            assert!(up.enabled, "upstream should be enabled for {}", tpl.id);
            assert!(down.enabled, "downstream should be enabled with CLI for {}", tpl.id);
            let trig = down.config.chain_trigger.as_ref().expect("chain_trigger");
            assert!(trig.enabled);
            assert_eq!(trig.upstream_bot_id, up.id);

            // Without CLI detected -> upstream enabled, downstream gracefully paused.
            let dir_no = tempfile::tempdir().unwrap();
            let db_no = Database::open(dir_no.path().join("faro.db")).unwrap();
            let (bundle_no, ai_off) = build_template_bundle(tpl.id, UiLanguage::En, None).unwrap();
            assert!(!ai_off, "{}", tpl.id);
            let out_no = import_bots(&db_no, &bundle_no, false).unwrap();
            assert_eq!(out_no.imported_bot_ids.len(), 2, "{}", tpl.id);
            let bots_no = db_no.list_bots().unwrap();
            let up_no = bots_no.iter().find(|b| b.id == out_no.imported_bot_ids[0]).unwrap();
            let down_no = bots_no.iter().find(|b| b.id == out_no.imported_bot_ids[1]).unwrap();
            assert!(up_no.enabled, "upstream must still run without CLI for {}", tpl.id);
            assert!(!down_no.enabled, "downstream AI must degrade to paused without CLI for {}", tpl.id);
            assert_eq!(down_no.config.chain_trigger.as_ref().unwrap().upstream_bot_id, up_no.id);
        }
    }
}
