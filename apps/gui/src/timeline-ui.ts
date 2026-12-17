import { resultButtons } from "./results-ui";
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

export function extractRunErrorText(run: BotRunRecord): {
  summary: string;
  full: string;
  exitCode: number | null;
  durationMs: number | null;
  attempts: number;
} {
  const obs = (run.output.payload?.observations ?? []) as Array<{ payload?: Record<string, unknown> }>;
  const firstPayload = obs[0]?.payload ?? {};
  const exitCode = typeof firstPayload.exit_code === "number" ? firstPayload.exit_code : null;
  const durationMs = typeof firstPayload.duration_ms === "number" ? firstPayload.duration_ms : null;
  const attempts = Number(firstPayload.attempts ?? 0);

  const errorParts: string[] = [];
  if (typeof run.error === "string" && run.error.trim()) errorParts.push(run.error.trim());
  for (const item of obs) {
    const p = item.payload ?? {};
    if (typeof p.stderr === "string" && p.stderr.trim()) errorParts.push(p.stderr.trim());
    if (typeof p.error === "string" && p.error.trim() && !errorParts.includes(p.error.trim())) {
      errorParts.push(p.error.trim());
    }
  }
  const steps = (run.output.payload?.steps ?? []) as ToolInvocation[];
  for (const s of steps) {
    if (s.status !== "ok") {
      const msg = [s.tool_name, s.error, s.stderr?.trim()].filter(Boolean).join(": ");
      if (msg) errorParts.push(msg);
    }
  }
  const full = errorParts.join("\n\n") || run.output.summary || t("运行失败");
  const firstLines = full
    .split(/\r?\n/)
    .map((l) => l.trimEnd())
    .filter((l) => l.trim())
    .slice(0, 4)
    .join("\n");
  const summary = firstLines.length > 320 ? `${firstLines.slice(0, 320)}…` : firstLines;
  return { summary, full, exitCode, durationMs, attempts };
}

function renderFailureSummaryCard(bot: BotRecord, run: BotRunRecord): string {
  if (run.status !== "failed" && run.status !== "partial") return "";
  const info = extractRunErrorText(run);
  const lastOk = state.entries.find((e) => e.bot_id === bot.id && e.status === "ok" && e.id !== run.id);
  const metaPills = [
    info.exitCode !== null ? `<span class="mono-pill sev-crit">${t("退出码", "Exit")} ${info.exitCode}</span>` : "",
    info.durationMs !== null ? `<span class="mono-pill">${info.durationMs} ms</span>` : "",
    info.attempts > 1 ? `<span class="mono-pill">${state.language === "en-US" ? `${info.attempts} attempts` : `共尝试 ${info.attempts} 次`}</span>` : "",
  ]
    .filter(Boolean)
    .join("");
  return `<div class="failure-summary-card" role="region" aria-label="${esc(t("失败摘要", "Failure summary"))}">
    <div class="failure-summary-head">
      <div class="failure-summary-title">
        <span class="sev-crit">${esc(runStatusLabel(run.status))}</span>
        ${metaPills}
      </div>
      <div class="failure-summary-actions">
        <button type="button" id="btn-copy-run-error" class="btn btn-ghost">${icon("copy", 13)}<span>${t("复制错误", "Copy error")}</span></button>
        ${
          lastOk
            ? `<button type="button" id="btn-compare-last-ok" class="btn btn-ghost" data-compare-run="${run.id}" data-compare-base="${lastOk.id}">${icon("history", 13)}<span>${t("对比最近成功", "Compare last OK")}</span></button>`
            : ""
        }
      </div>
    </div>
    <pre class="failure-summary-excerpt">${esc(info.summary)}</pre>
  </div>`;
}

export function renderScriptOutput(payload: Record<string, unknown>, prioritizeStderr = false): string {
  const stdoutBlock =
    typeof payload.stdout === "string" && payload.stdout.trim()
      ? `<div class="task-log"><h3>${t("标准输出")}</h3><pre>${esc(payload.stdout)}</pre></div>`
      : "";
  const stderrIsError =
    prioritizeStderr ||
    (typeof payload.exit_code === "number" && payload.exit_code !== 0) ||
    (typeof payload.error === "string" && payload.error.trim().length > 0);
  const stderrBlock =
    typeof payload.stderr === "string" && payload.stderr.trim()
      ? `<div class="task-log ${stderrIsError ? "task-log-err" : "task-log-diag"}"><h3>${
          stderrIsError ? t("错误输出") : t("诊断输出 (stderr)", "Diagnostic output (stderr)")
        }</h3><pre>${esc(payload.stderr)}</pre></div>`
      : "";
  const parts = prioritizeStderr ? stderrBlock + stdoutBlock : stdoutBlock + stderrBlock;
  return `<div class="task-result">
    ${!prioritizeStderr ? `<div class="task-result-meta">${typeof payload.exit_code === "number"
      ? `<span>${t("退出码", "Exit code")} ${payload.exit_code}</span>` : ""}
      ${typeof payload.duration_ms === "number" ? `<span>${payload.duration_ms} ms</span>` : ""}
      ${Number(payload.attempts) > 1 ? `<span>${state.language === "en-US" ? `${Number(payload.attempts)} attempts` : `共尝试 ${Number(payload.attempts)} 次`}</span>` : ""}
      ${payload.truncated ? `<span>${t("输出已截断")}</span>` : ""}
    </div>` : (payload.truncated ? `<div class="task-result-meta"><span>${t("输出已截断")}</span></div>` : "")}
    ${typeof payload.error === "string" && typeof payload.exit_code !== "number" && !prioritizeStderr
      ? `<p class="sev-crit">${esc(payload.error)}</p>` : ""}
    ${parts || `<p class="pref-hint">${t("这次运行没有输出。")}</p>`}
  </div>`;
}

export function renderBotEmptyState(
  bot: BotRecord,
  title: string,
  message: string,
  status: string,
  opts?: { canTryRun?: boolean },
): string {
  return `
    <div class="timeline-wrap">
      <div class="bot-empty-stage" aria-live="polite">
        <div class="bot-empty-emblem" aria-hidden="true">
          ${renderBotAvatar(bot.config.avatar, 44)}
        </div>
        <h2>${esc(title)}</h2>
        <p>${esc(message)}</p>
        <div class="bot-empty-status num">${esc(status)}</div>
        <div class="bot-empty-actions">
          ${
            opts?.canTryRun
              ? `<button id="btn-run-bot-empty" class="btn btn-primary">${icon("play", 15)}<span>${t("试跑一次", "Run once")}</span></button>`
              : ""
          }
          <button id="btn-open-inspector-empty" class="btn btn-ghost">${icon("sliders", 15)}<span>${t("编辑配置", "Edit Bot")}</span></button>
        </div>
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

export function progressPhaseLabel(stepIdx: number): string {
  if (stepIdx >= 2) return t("生成结果");
  if (stepIdx === 1) return t("处理任务", "Process");
  return t("开始执行", "Start");
}

export function formatElapsedSeconds(startedAt?: number): string {
  if (!startedAt) return "0s";
  const secs = Math.max(0, Math.floor((Date.now() - startedAt) / 1000));
  if (secs < 60) return `${secs}s`;
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return `${m}m ${String(s).padStart(2, "0")}s`;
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
  const stageHtml = renderChainStage(bot, chainUiContext());

  if (state.runningBots.has(bot.id) && !state.selectedSnapshot) {
    const logs = state.runLogs[bot.id] ?? [];
    const latestMsg = logs[logs.length - 1]?.message ?? t("等待执行输出…");
    const stepIdx = progressStepIndex(logs);
    const phaseLabel = progressPhaseLabel(stepIdx);
    const elapsed = formatElapsedSeconds(state.runningStartedAt[bot.id]);
    return `
      <div class="timeline-wrap">
        <div class="bot-run-progress" aria-live="polite">
          <div class="bot-run-progress-head">
            <span class="bot-run-spinner"></span>
            <strong id="bot-run-phase">${esc(phaseLabel)}</strong>
            <span id="bot-run-elapsed" class="mono-pill num" data-started-at="${state.runningStartedAt[bot.id] ?? Date.now()}">${esc(elapsed)}</span>
            <span id="bot-run-caption" class="bot-run-progress-caption">${esc(latestMsg)}</span>
          </div>
          <div class="bot-run-progress-track"><span></span></div>
          <div class="bot-run-progress-steps" data-step-idx="${stepIdx}">
            <span class="${stepIdx >= 0 ? "active" : ""}">${t("开始执行", "Start")}</span>
            <span class="${stepIdx >= 1 ? "active" : ""}">${t("处理任务", "Process")}</span>
            <span class="${stepIdx >= 2 ? "active" : ""}">${t("生成结果")}</span>
          </div>
          <details class="bot-run-log-details" open>
            <summary>${t("执行日志", "Execution log")} (<span id="bot-run-log-count" class="num">${logs.length}</span>)</summary>
            <div id="bot-run-log" class="bot-run-log">${renderRunLogRows(logs)}</div>
          </details>
        </div>
      </div>`;
  }

  if (!run && kind === "custom" && !specOf(bot).sources.some((source) => source.enabled)) {
    return `${renderBotEmptyState(
      bot,
      t("还没有配置任务", "No task configured yet"),
      t("编辑 Bot 并启用任务后，就可以开始运行。", "Edit this Bot and enable a source to start running."),
      t("等待数据源接入"),
      { canTryRun: false },
    )}`;
  }

  if (!run) {
    const canTryRun = bot.enabled && specOf(bot).sources.some((source) => source.enabled);
    return `${renderBotEmptyState(
      bot,
      t("工作台已就绪"),
      canTryRun
        ? t("试跑一次以验证任务，结果和运行历史会保存在这里。", "Run once to verify this Bot. Results and history will appear here.")
        : t("启用此 Bot 后即可开始运行。", "Enable this Bot to start running."),
      bot.enabled ? t("待命") : t("Bot 当前已暂停"),
      { canTryRun },
    )}`;
  }

  const triggerText = `${run.trigger_type === "schedule" ? t("定时触发") : run.trigger_type === "chain" ? t("协同") : t("手动运行")} · ${run.finished_at.slice(5, 19).replace("T", " ")}`;
  const attention = run.output.kind === "observation" ? run.focus_count : 0;
  const runDelta = (run.output.payload as { delta?: string } | undefined)?.delta;
  const deltaBadge =
    runDelta === "unchanged"
      ? `<span class="delta-badge is-unchanged">${t("无变化静默")}</span>`
      : runDelta === "changed"
        ? `<span class="delta-badge is-changed">${t("有新增变化")}</span>`
        : "";
  const parentBotObj = run.parent_bot_id ? state.bots.find((b) => b.id === run.parent_bot_id) : undefined;
  const provenanceChip =
    run.parent_bot_id && run.parent_run_id
      ? `<button type="button" class="chain-provenance-chip" data-select-run="${run.parent_run_id}" data-bot-id="${esc(run.parent_bot_id)}">
           ↳ ${esc(state.language === "en-US" ? `Triggered by ${parentBotObj?.name ?? run.parent_bot_id} #${run.parent_run_id}` : `由「${parentBotObj?.name ?? run.parent_bot_id}」#${run.parent_run_id} 协同触发`)}
         </button>`
      : "";
  const statusTag = `<span class="${run.status !== "ok" ? "sev-crit" : attention ? "sev-warn" : "sev-ok"}">${runStatusLabel(run.status)}</span>`;

  let workToggleLabel = "查看执行详情";
  let workStepsHtml = "";
  let findingsHtml = "";
  let proseHtml = "";

  let showWorkDetails = true;
  if ((run.output.payload as { _slim?: boolean } | undefined)?._slim) {
    showWorkDetails = false;
    proseHtml = `<p class="pref-hint">${esc(run.output.summary || t("正在加载详细内容…", "Loading details…"))}</p>`;
  } else if (run.output.kind === "observation") {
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
      proseHtml = renderScriptOutput(observations[0].payload, run.status === "failed" || run.status === "partial");
    }
    if (showWorkDetails) {
      proseHtml = `${run.error && run.status !== "failed" && run.status !== "partial" ? `<p class="timeline-prose sev-crit">${esc(run.error)}</p>` : ""}${proseHtml ||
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
  } else {
    showWorkDetails = false;
    proseHtml = run.output.markdown.trim()
      ? `<div class="timeline-prose md-body">${renderMarkdown(run.output.markdown)}</div>`
      : `<p class="timeline-prose">${esc(run.output.summary || run.error || "")}</p>`;
  }

  const failureCardHtml = renderFailureSummaryCard(bot, run);
  const isHistoricalSnapshot = Boolean(state.selectedSnapshot && state.latestRuns[bot.id]?.id !== run.id);

  return `
    <div class="timeline-wrap">
      <div class="task-result-heading">
          <button id="btn-history" class="btn btn-ghost" title="${esc(t("切换运行记录", "Switch run history"))}" aria-haspopup="dialog">
            ${icon("history", 13)}
            <span class="history-btn-label">${t("历史", "History")}</span>
            <span class="num">${esc(run.finished_at.slice(0, 19).replace("T", " "))}</span>
            ${icon("chevronDown", 14)}
          </button>
          ${statusTag}
          ${isHistoricalSnapshot ? `<span class="mono-pill">${t("历史快照", "Snapshot")}</span>` : ""}
          ${resultButtons(run)}
        </div>
      ${provenanceChip ? `<div class="chain-provenance-row">${provenanceChip}</div>` : ""}
      ${failureCardHtml}
      ${proseHtml}
      ${findingsHtml ? `<div class="finding-stream">${findingsHtml}</div>` : ""}
      <section id="execution-details" hidden tabindex="-1">
        <div class="task-result-heading"><h2>${t("执行详情")}</h2><button class="btn btn-ghost" id="hide-details">${t("收起", "Collapse")}</button></div>
        <p class="pref-hint">${esc(triggerText)} · #${run.id}</p>
        ${typeof run.output.payload?.exported === "string" ? `<p class="pref-hint">${t("已导出", "Exported")} · ${esc(run.output.payload.exported)}</p>` : ""}
        ${deltaBadge}${stageHtml}
        ${showWorkDetails ? `<p>${esc(workToggleLabel)}</p><div class="work-steps">${workStepsHtml}</div>` : ""}
      </section>
    </div>
  `;
}
