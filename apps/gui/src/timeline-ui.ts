import { specOf, type BotRecord, type BotRunProgressEvent, type BotRunRecord, type ToolInvocation } from "./api";
import { esc } from "./bot-fields";
import { renderChainStage } from "./chain-ui";
import { t } from "./i18n";
import { botTypeLabel, icon, renderBotAvatar } from "./icons";
import { renderMarkdown } from "./markdown";
import {
  chainUiContext,
  currentRunFor,
  normalizeBotType,
  runStatusLabel,
  state,
  unifiedFindings,
} from "./state";

export function renderBotHistory(bot: BotRecord, current: BotRunRecord | null): string {
  const runs = state.botRunsCache[bot.id] ?? (current ? [current] : []);
  if (!runs.length) return "";
  return `<details class="task-details bot-run-history" data-bot-id="${esc(bot.id)}">
    <summary>运行历史</summary>
    <div class="bot-run-list">
      ${runs.map((item) => `<button class="bot-run-entry" type="button" data-select-run="${item.id}"
        data-bot-id="${esc(bot.id)}" aria-pressed="${item.id === current?.id}">
        <span>${esc(item.finished_at.slice(5, 16).replace("T", " "))}</span>
        <span>${item.trigger_type === "schedule" ? "定时" : item.trigger_type === "chain" ? "协同" : "手动"}</span>
        <span class="${item.status === "ok" ? "sev-ok" : "sev-crit"}">${runStatusLabel(item.status)}</span>
      </button>`).join("")}
    </div>
  </details>`;
}

export function renderScriptOutput(payload: Record<string, unknown>): string {
  const parts = [
    typeof payload.stdout === "string" && payload.stdout.trim()
      ? `<div class="task-log"><h3>标准输出</h3><pre>${esc(payload.stdout)}</pre></div>` : "",
    typeof payload.stderr === "string" && payload.stderr.trim()
      ? `<div class="task-log"><h3>错误输出</h3><pre>${esc(payload.stderr)}</pre></div>` : "",
  ].join("");
  return `<div class="task-result">
    <div class="task-result-meta">${typeof payload.exit_code === "number"
      ? `<span>退出码 ${payload.exit_code}</span>` : ""}
      ${typeof payload.duration_ms === "number" ? `<span>${payload.duration_ms} ms</span>` : ""}
      ${payload.truncated ? "<span>输出已截断</span>" : ""}
    </div>
    ${typeof payload.error === "string" && typeof payload.exit_code !== "number"
      ? `<p class="sev-crit">${esc(payload.error)}</p>` : ""}
    ${parts || '<p class="pref-hint">这次运行没有输出。</p>'}
  </div>`;
}

export function renderBotEmptyState(bot: BotRecord, title: string, message: string, status: string): string {
  return `
    <div class="timeline-wrap">
      <div class="trigger-bar">
        <span class="trigger-left">${icon("spark", 14)}<span>${esc(bot.description || botTypeLabel(bot.bot_type))}</span></span>
        <span class="num">${esc(status)}</span>
      </div>
      <div class="bot-empty-stage" aria-live="polite">
        <div class="bot-empty-orbit" aria-hidden="true">
          <span class="orbit-ring orbit-ring-one"></span>
          <span class="orbit-ring orbit-ring-two"></span>
          <span class="orbit-core">${renderBotAvatar(bot.config.avatar, 30)}</span>
          <span class="orbit-pulse orbit-pulse-one"></span>
          <span class="orbit-pulse orbit-pulse-two"></span>
        </div>
        <h2>${esc(title)}</h2>
        <p>${esc(message)}</p>
        <div class="bot-empty-signal"><span></span><span></span><span></span><span></span><span></span></div>
        <span class="bot-empty-caption">Faro 正在等待可验证的信号</span>
      </div>
    </div>
  `;
}

export function progressStepIndex(logs: BotRunProgressEvent[]): number {
  const last = logs[logs.length - 1];
  if (!last) return 0;
  if (last.phase === "notify" || last.phase === "complete") return 2;
  if (last.phase === "judge" || last.phase === "output") return 1;
  return 0;
}

export function renderRunLogRows(logs: BotRunProgressEvent[]): string {
  if (!logs.length) {
    return `<div class="bot-run-log-empty">${esc(t("等待执行输出…"))}</div>`;
  }
  return logs
    .map(
      (ev) => `<div class="bot-run-log-row">
        <span class="bot-run-log-ts num">${esc(ev.ts)}</span>
        <span class="bot-run-log-msg">${esc(ev.message)}</span>
        ${ev.detail ? `<span class="bot-run-log-detail">${esc(ev.detail)}</span>` : ""}
      </div>`
    )
    .join("");
}

export function renderBotTimeline(bot: BotRecord): string {
  const kind = normalizeBotType(bot.bot_type);
  const run = currentRunFor(bot);
  const digest = state.previewDigest ?? run?.digest ?? null;
  const stageHtml = renderChainStage(bot, chainUiContext());

  if (state.runningBots.has(bot.id)) {
    const logs = state.runLogs[bot.id] ?? [];
    const latestMsg = logs[logs.length - 1]?.message ?? "数据源 → 判断 → 结果";
    const stepIdx = progressStepIndex(logs);
    const stopping = state.stoppingBots.has(bot.id);
    return `
      <div class="timeline-wrap">
        ${stageHtml}
        <div class="trigger-bar"><span class="trigger-left">${icon("clock", 14)}<span class="num">${t("正在执行")}</span></span><span class="num">${t("运行中")}</span></div>
        <div class="bot-run-progress" aria-live="polite">
          <div class="bot-run-progress-head">
            <span class="bot-run-spinner"></span>
            <strong>${t("正在执行")}</strong>
            <span id="bot-run-caption" class="bot-run-progress-caption">${esc(latestMsg)}</span>
            <button id="btn-stop-progress-bot" class="btn btn-danger-ghost" type="button" ${stopping ? "disabled" : ""}>${stopping ? t("正在停止…") : t("停止运行")}</button>
          </div>
          <div class="bot-run-progress-track"><span></span></div>
          <div class="bot-run-progress-steps">
            <span class="${stepIdx >= 0 ? "active" : ""}">${t("采集数据")}</span>
            <span class="${stepIdx >= 1 ? "active" : ""}">${t("分析变化")}</span>
            <span class="${stepIdx >= 2 ? "active" : ""}">${t("生成结果")}</span>
          </div>
          <div id="bot-run-log" class="bot-run-log">${renderRunLogRows(logs)}</div>
        </div>
      </div>`;
  }

  if (!run && kind === "custom" && !specOf(bot).sources.some((source) => source.enabled)) {
    return `${stageHtml ? `<div class="timeline-wrap">${stageHtml}</div>` : ""}${renderBotEmptyState(
      bot,
      "这个 Bot 正在等待第一条信号",
      "还没有启用的数据源。准备好后，Faro 会在这里呈现它观察到的变化。",
      "等待数据源接入"
    )}`;
  }

  if (!run && !digest) {
    return `${stageHtml ? `<div class="timeline-wrap">${stageHtml}</div>` : ""}${renderBotEmptyState(
      bot,
      "工作台已就绪",
      "第一次运行完成后，结果、证据和需要关注的变化会在这里形成时间线。",
      bot.enabled ? "等待第一次运行" : "Bot 当前已暂停"
    )}`;
  }

  const triggerText = run
    ? `${run.trigger_type === "schedule" ? t("定时触发") : run.trigger_type === "chain" ? t("协同") : t("手动运行")} · ${run.finished_at.slice(5, 19).replace("T", " ")}`
    : "本地窗口预览";
  const attention = run?.output.kind === "observation" ? run.focus_count : 0;
  const runDelta = (run?.output.payload as { delta?: string } | undefined)?.delta;
  const deltaBadge =
    runDelta === "unchanged"
      ? `<span class="delta-badge is-unchanged">${t("无变化静默")}</span>`
      : runDelta === "changed"
        ? `<span class="delta-badge is-changed">${t("有新增变化")}</span>`
        : "";
  const parentBotObj = run?.parent_bot_id ? state.bots.find((b) => b.id === run.parent_bot_id) : undefined;
  const provenanceChip =
    run?.parent_bot_id && run?.parent_run_id
      ? `<button type="button" class="chain-provenance-chip" data-select-run="${run.parent_run_id}" data-bot-id="${esc(run.parent_bot_id)}">
           ↳ ${esc(state.language === "en-US" ? `Triggered by ${parentBotObj?.name ?? run.parent_bot_id} #${run.parent_run_id}` : `由「${parentBotObj?.name ?? run.parent_bot_id}」#${run.parent_run_id} 协同触发`)}
         </button>`
      : "";
  const statusTag = run
    ? `<span class="${run.status !== "ok" ? "sev-crit" : attention ? "sev-warn" : "sev-ok"}">${runStatusLabel(run.status)}</span>`
    : "";

  let workToggleLabel = "查看执行详情";
  let workStepsHtml = "";
  let findingsHtml = "";
  let proseHtml = "";

  let showWorkDetails = true;
  if (run?.output.kind === "observation" && !digest) {
    const observations = (run.output.payload?.observations ?? []) as Array<{
      subject: string; source_id: string; kind: string; payload: Record<string, unknown>;
    }>;
    const lines = observations.map(({ subject, source_id, kind: sampleKind, payload }) => {
      const name = String(payload.name ?? payload.tool_name ?? subject);
      const detail = sampleKind === "http_probe"
        ? [payload.status_code, payload.latency_ms == null ? null : `${payload.latency_ms} ms`, payload.error].filter((value) => value != null).join(" · ")
        : [payload.status, payload.exit_code, payload.error].filter((value) => value != null).join(" · ");
      const body = [payload.text, payload.stdout, payload.stderr]
        .filter((value) => typeof value === "string" && value.trim())
        .join("\n");
      return `<details class="finding-item">
        <summary class="finding-row">
          <span class="finding-main"><strong>${esc(name)}</strong><br />${esc(detail || source_id)}</span>
        </summary>
        <pre class="finding-detail" style="white-space:pre-wrap">${esc(body || JSON.stringify(payload, null, 2))}</pre>
      </details>`;
    });
    workToggleLabel = `查看 ${observations.length} 条观察详情`;
    workStepsHtml = lines.join("");
    for (const { kind: sampleKind, payload } of observations) {
      if (sampleKind === "agent_text" && typeof payload.text === "string" && payload.text.trim()) {
        proseHtml += `<div class="timeline-prose md-body">${renderMarkdown(payload.text)}</div>`;
      }
    }
    if (kind === "cli_task" && observations.length === 1 && observations[0].kind === "cli") {
      showWorkDetails = false;
      proseHtml = renderScriptOutput(observations[0].payload);
    }
    if (showWorkDetails) {
      proseHtml = `${run.error ? `<p class="timeline-prose sev-crit">${esc(run.error)}</p>` : ""}${proseHtml ||
        `<p class="timeline-prose">${esc(run.output.summary)}</p>`}`;
    }
    findingsHtml = (showWorkDetails ? unifiedFindings(run) : []).map((finding) => {
      const id = `observation:${finding.id}`;
      const expanded = state.expandedFindingId === id;
      return `<div class="finding-item ${expanded ? "selected" : ""}">
        <div class="finding-row" data-toggle-finding="${esc(id)}">
          <div class="finding-main">
            <span class="mono-pill">${esc(finding.severity)}</span>
            <div class="finding-title">${esc(finding.title)}</div>
            <div class="finding-sub">${esc(finding.subject)}</div>
          </div>
          <span>${icon(expanded ? "chevronDown" : "chevronRight", 15)}</span>
        </div>
        ${expanded ? `<div class="finding-detail md-body">${renderMarkdown(finding.summary)}</div>` : ""}
      </div>`;
    }).join("");
  } else if (kind === "vuln_radar" && digest) {
    const stats = digest.source_stats;
    const totalMs = stats.reduce((acc, s) => acc + s.latency_ms, 0);
    workToggleLabel = `Worked across ${stats.length} 个情报源 · 累计耗时 ${(totalMs / 1000).toFixed(1)}s`;
    workStepsHtml = stats
      .map(
        (s) => `
      <div class="work-step-row">
        <span>${esc(s.source_name)}</span>
        <span class="num">${
          s.status === "ok"
            ? `<span class="sev-ok">抓取 ${s.found_count} · 高危 ${s.high_risk_count} · 命中 ${s.window_count}</span> (${s.latency_ms}ms)`
            : s.status === "failed"
              ? `<span class="sev-crit">失败: ${esc(s.error ?? "network")}</span>`
              : "跳过"
        }</span>
      </div>`
      )
      .join("");

    proseHtml = digest.all_sources_failed
      ? `<p class="timeline-prose sev-crit">告警：本次所有已启用信源均抓取失败，无法确认窗口内新增高危漏洞。</p>`
      : `<p class="timeline-prose">时间窗口 <span class="mono-pill">${esc(digest.window_start.slice(5, 16).replace("T", " "))} ~ ${esc(digest.window_end.slice(5, 16).replace("T", " "))}</span> 共识别重点高危 <strong class="num">${digest.items.length}</strong> 条，次要高危 <strong class="num">${digest.secondary_items.length}</strong> 条。</p>`;

    findingsHtml =
      digest.items.length === 0
        ? `<div class="empty-state" style="padding:24px 0">当前窗口内暂无重点高危漏洞。</div>`
        : digest.items
            .map((e) => {
              const v = e.vuln;
              const s = e.summary;
              const fid = `vuln:${v.canonical_key}`;
              const expanded = state.expandedFindingId === fid;
              const id = v.cve_id ?? v.canonical_key;
              const sightingsHtml = v.sightings
                .map(
                  (sg) => `<a class="ext-link code-id" href="${esc(sg.url)}" target="_blank" rel="noreferrer">${esc(sg.source_name)} (${esc(sg.source_item_id)})${icon("external", 11)}</a>`
                )
                .join("");
              return `
                <div class="finding-item ${expanded ? "selected" : ""}">
                  <div class="finding-row" data-toggle-finding="${esc(fid)}">
                    <div class="finding-main">
                      <div class="finding-head">
                        <span class="mono-pill">${esc(id)}</span>
                        <span class="${v.severity === "CRITICAL" || v.is_kev ? "sev-crit" : "sev-warn"}" style="font-size:var(--fs-sm);font-weight:600">
                          ${v.severity === "CRITICAL" ? "严重" : "高危"}${v.is_kev ? " · KEV" : ""}
                        </span>
                        ${v.cvss_score !== null ? `<span class="mono-pill">CVSS ${v.cvss_score.toFixed(1)}</span>` : ""}
                      </div>
                      <div class="finding-title">${esc(v.title)}</div>
                      <div class="finding-sub">${esc(s.summary_zh)}</div>
                    </div>
                    <span style="color:var(--ink-muted)">${icon(expanded ? "chevronDown" : "chevronRight", 15)}</span>
                  </div>
                  ${
                    expanded
                      ? `<div class="finding-detail">
                          <div class="finding-detail-row"><span class="finding-detail-key">影响范围</span><span>${esc(s.impact)}</span></div>
                          <div class="finding-detail-row"><span class="finding-detail-key">处置建议</span><span>${esc(s.action_advice)}</span></div>
                          <div class="finding-detail-row"><span class="finding-detail-key">披露时间</span><span class="num">${esc((v.disclosed_at ?? v.discovered_at).slice(0, 16).replace("T", " "))}</span></div>
                          <div class="finding-detail-row"><span class="finding-detail-key">来源印证</span><span class="finding-detail-links">${sightingsHtml || `<a class="ext-link" href="${esc(v.primary_url)}" target="_blank" rel="noreferrer">查看原文${icon("external", 11)}</a>`}</span></div>
                        </div>`
                      : ""
                  }
                </div>
              `;
            })
            .join("");
  } else if (kind === "rss_digest" && run) {
    const feedStats = (run.output.payload?.feed_stats ?? []) as Array<{ url: string; status: string; count: number; error?: string }>;
    const articles = (run.output.payload?.articles ?? []) as Array<{ title: string; link: string; published_at: string; summary: string }>;
    workToggleLabel = `抓取 ${feedStats.length} 个 RSS 订阅源`;
    workStepsHtml = feedStats
      .map(
        (f) => `
      <div class="work-step-row">
        <span class="code-id">${esc(f.url)}</span>
        <span>${f.status === "ok" ? `<span class="sev-ok">命中 ${f.count} 条</span>` : `<span class="sev-crit">失败</span>`}</span>
      </div>`
      )
      .join("");
    proseHtml = `<p class="timeline-prose">${esc(run.output.summary)}</p>`;
    findingsHtml =
      articles.length === 0
        ? `<div class="empty-state" style="padding:24px 0">窗口内暂无命中文章。</div>`
        : articles
            .map((a, idx) => {
              const fid = `rss:${idx}`;
              const expanded = state.expandedFindingId === fid;
              return `
                <div class="finding-item ${expanded ? "selected" : ""}">
                  <div class="finding-row" data-toggle-finding="${fid}">
                    <div class="finding-main">
                      <div class="finding-title">${esc(a.title)}</div>
                      <div class="finding-sub num">${esc(a.published_at || "未标注时间")}</div>
                    </div>
                    <span style="color:var(--ink-muted)">${icon(expanded ? "chevronDown" : "chevronRight", 15)}</span>
                  </div>
                  ${
                    expanded
                      ? `<div class="finding-detail">
                          <div class="finding-detail-row"><span class="finding-detail-key">摘要</span><span>${esc(a.summary || "暂无正文摘要")}</span></div>
                          ${a.link ? `<div class="finding-detail-row"><span class="finding-detail-key">链接</span><a class="ext-link" href="${esc(a.link)}" target="_blank" rel="noreferrer">阅读原文${icon("external", 11)}</a></div>` : ""}
                        </div>`
                      : ""
                  }
                </div>
              `;
            })
            .join("");
  } else if (kind === "http_monitor" && run) {
    const checks = (run.output.payload?.checks ?? []) as Array<{ name: string; url: string; ok: boolean; status_code: number | null; latency_ms: number; detail: string }>;
    workToggleLabel = `并发拨测 ${checks.length} 个监控目标`;
    workStepsHtml = checks
      .map(
        (c) => `
      <div class="work-step-row">
        <span>${esc(c.name)}</span>
        <span class="num">${c.ok ? `<span class="sev-ok">200</span> · ${c.latency_ms}ms` : `<span class="sev-crit">${esc(c.detail)}</span>`}</span>
      </div>`
      )
      .join("");
    proseHtml = `<p class="timeline-prose">${esc(run.output.summary)}</p>`;
    findingsHtml =
      checks.length === 0
        ? `<div class="empty-state" style="padding:24px 0">点击右上角「编辑 → 连接器」添加要巡检的目标 URL。</div>`
        : checks
            .map((c, idx) => {
              const fid = `http:${idx}`;
              const expanded = state.expandedFindingId === fid;
              return `
                <div class="finding-item ${expanded ? "selected" : ""}">
                  <div class="finding-row" data-toggle-finding="${fid}">
                    <div class="finding-main">
                      <div class="finding-head">
                        <span class="${c.ok ? "sev-ok" : "sev-crit"}" style="font-size:var(--fs-sm);font-weight:600">${c.ok ? "正常" : "异常"}</span>
                        <span class="mono-pill">${c.latency_ms}ms</span>
                        <span class="code-id" style="color:var(--ink-muted)">${esc(c.url)}</span>
                      </div>
                      <div class="finding-title">${esc(c.name)}</div>
                      <div class="finding-sub">${esc(c.detail)}</div>
                    </div>
                    <span style="color:var(--ink-muted)">${icon(expanded ? "chevronDown" : "chevronRight", 15)}</span>
                  </div>
                  ${
                    expanded
                      ? `<div class="finding-detail">
                          <div class="finding-detail-row"><span class="finding-detail-key">状态码</span><span class="num">${c.status_code ?? "-"}</span></div>
                          <div class="finding-detail-row"><span class="finding-detail-key">延迟</span><span class="num">${c.latency_ms} ms</span></div>
                          <div class="finding-detail-row"><span class="finding-detail-key">详情</span><span>${esc(c.detail)}</span></div>
                        </div>`
                      : ""
                  }
                </div>
              `;
            })
            .join("");
  } else if (kind === "cli_task" && run) {
    const steps = (run.output.payload?.steps ?? []) as ToolInvocation[];
    workToggleLabel = `执行 ${steps.length} 个工具步骤 · 成功 ${steps.filter((s) => s.status === "ok").length}`;
    workStepsHtml = steps
      .map(
        (s) => `
      <div class="work-step-row">
        <span>${esc(s.tool_name)} <span class="mono-pill">${esc(s.kind)}</span></span>
        <span class="num">${
          s.status === "ok"
            ? `<span class="sev-ok">成功</span> · ${s.duration_ms}ms`
            : `<span class="sev-crit">${esc(s.error ?? s.status)}</span>`
        }</span>
      </div>`
      )
      .join("");
    proseHtml = `<p class="timeline-prose">${esc(run.output.summary)}</p>`;
    findingsHtml =
      steps.length === 0
        ? `<div class="empty-state" style="padding:24px 0">还没有配置执行步骤，请在编辑面板的「执行步骤」中添加。</div>`
        : steps
            .map((s, idx) => {
              const fid = `cli:${idx}`;
              const expanded = state.expandedFindingId === fid;
              const body = s.stdout.trim() || s.stderr.trim() || "（无输出）";
              return `
                <div class="finding-item ${expanded ? "selected" : ""}">
                  <div class="finding-row" data-toggle-finding="${fid}">
                    <div class="finding-main">
                      <div class="finding-head">
                        <span class="${s.status === "ok" ? "sev-ok" : "sev-crit"}" style="font-size:var(--fs-sm);font-weight:600">${s.status === "ok" ? "成功" : esc(s.status)}</span>
                        <span class="mono-pill">${s.exit_code ?? "-"}</span>
                        <span class="mono-pill">${s.duration_ms}ms</span>
                      </div>
                      <div class="finding-title">${esc(s.tool_name)}</div>
                      <div class="finding-sub">${esc(body.slice(0, 160))}${body.length > 160 ? "…" : ""}</div>
                    </div>
                    <span style="color:var(--ink-muted)">${icon(expanded ? "chevronDown" : "chevronRight", 15)}</span>
                  </div>
                  ${
                    expanded
                      ? `<div class="finding-detail">
                          ${s.error ? `<div class="finding-detail-row"><span class="finding-detail-key">错误</span><span class="sev-crit">${esc(s.error)}</span></div>` : ""}
                          <div class="finding-detail-row"><span class="finding-detail-key">stdout</span><pre style="margin:0;white-space:pre-wrap;font-size:12px;max-height:320px;overflow:auto;flex:1">${esc(s.stdout.trim() || "（空）")}</pre></div>
                          ${s.stderr.trim() ? `<div class="finding-detail-row"><span class="finding-detail-key">stderr</span><pre style="margin:0;white-space:pre-wrap;font-size:12px;max-height:200px;overflow:auto;flex:1">${esc(s.stderr.trim())}</pre></div>` : ""}
                          ${s.truncated ? `<div class="finding-detail-row"><span class="finding-detail-key">提示</span><span class="sev-warn">输出已截断</span></div>` : ""}
                        </div>`
                      : ""
                  }
                </div>
              `;
            })
            .join("");
  } else if (kind === "agent_task" && run) {
    const toolsUsed = (run.output.payload?.tools ?? []) as Array<{ name: string; kind: string }>;
    workToggleLabel = `Agent 可用工具 ${toolsUsed.length} 个`;
    workStepsHtml = toolsUsed
      .map(
        (tItem) => `
      <div class="work-step-row">
        <span>${esc(tItem.name)}</span>
        <span class="mono-pill">${esc(tItem.kind)}</span>
      </div>`
      )
      .join("");
    proseHtml = `<p class="timeline-prose">${esc(run.output.summary)}</p>`;
    findingsHtml = `<div class="md-body md-report">${renderMarkdown(run.output.markdown)}</div>`;
  } else if (run) {
    const refs = (run.output.payload?.references ?? []) as Array<{ url: string; ok: boolean; error?: string }>;
    workToggleLabel = `读取 ${refs.length} 份参考资料`;
    workStepsHtml = refs
      .map(
        (r) => `
      <div class="work-step-row">
        <span class="code-id">${esc(r.url)}</span>
        <span>${r.ok ? `<span class="sev-ok">已抓取</span>` : `<span class="sev-crit">失败</span>`}</span>
      </div>`
      )
      .join("");
    proseHtml = `<div class="timeline-prose md-body">${renderMarkdown(run.output.markdown)}</div>`;
  }

  return `
    <div class="timeline-wrap">
      ${stageHtml}
      <div class="trigger-bar">
        <span class="trigger-left">${icon("clock", 14)}<span class="num">${esc(triggerText)}</span>${deltaBadge}</span>
        <span>${statusTag}</span>
      </div>
      ${provenanceChip ? `<div class="chain-provenance-row">${provenanceChip}</div>` : ""}
      ${run && !state.previewDigest ? `<div class="task-result-heading">
        <div>
          <h2>${state.selectedSnapshot ? t("历史结果") : t("最近一次结果")}</h2>
          <div class="result-live-line"><span class="result-live-dot"></span><span>${run.status === "ok" ? t("已完成") : run.status === "partial" ? t("部分完成") : t("运行失败")}</span></div>
        </div>
        <button id="btn-explore-run" class="btn" type="button">${icon("spark", 14)}<span>${t("用 AI 探索")}</span></button>
      </div>` : ""}
      ${proseHtml}
      ${findingsHtml ? `<div class="finding-stream">${findingsHtml}</div>` : ""}
      ${showWorkDetails ? `<button id="btn-toggle-work" class="work-toggle">
        ${icon(state.workExpanded ? "chevronDown" : "chevronRight", 14)}
        <span>${esc(workToggleLabel)}</span>
      </button>
      ${state.workExpanded ? `<div class="work-steps">${workStepsHtml || '<div class="work-step-row">无更多执行详情</div>'}</div>` : ""}` : ""}
      ${renderBotHistory(bot, run)}
    </div>
  `;
}
