import { api, type RunEntry } from "./api";
import { ensureAgentClisLoaded } from "./actions";
import { esc } from "./bot-fields";
import { contentOf, lineDiff } from "./comparison";
import { t } from "./i18n";
import { markDialogReady, prepareSmoothDialog } from "./modal-motion";
import { runStatusLabel, state } from "./state";
import { renderMarkdown } from "./markdown";

const METRIC_META: Record<string, { zh: string; en: string; unit?: string }> = {
  exit_code: { zh: "退出码", en: "Exit code" },
  duration_ms: { zh: "执行耗时", en: "Duration", unit: "ms" },
  latency_ms: { zh: "响应延迟", en: "Latency", unit: "ms" },
  status_code: { zh: "HTTP 状态码", en: "HTTP status" },
  failed: { zh: "失败数", en: "Failures" },
  disk_pct: { zh: "磁盘使用率", en: "Disk usage", unit: "%" },
  cpu_pct: { zh: "CPU 使用率", en: "CPU usage", unit: "%" },
  mem_pct: { zh: "内存使用率", en: "Memory usage", unit: "%" },
};

function formatMetricDisplay(rawKey: string): { label: string; unit: string; title: string } {
  const sep = " · ";
  const splitIdx = rawKey.lastIndexOf(sep);
  const subject = splitIdx >= 0 ? rawKey.slice(0, splitIdx) : "";
  const baseKey = splitIdx >= 0 ? rawKey.slice(splitIdx + sep.length) : rawKey;
  const meta = METRIC_META[baseKey];
  const baseLabel = meta ? (state.language === "en-US" ? meta.en : meta.zh) : baseKey;
  const unit = meta?.unit ?? "";
  const withUnit = unit ? `${baseLabel} (${unit})` : baseLabel;
  return {
    label: subject ? `${subject} · ${withUnit}` : withUnit,
    unit,
    title: rawKey,
  };
}

function formatMetricValue(val: number | undefined, unit: string): string {
  if (val === undefined) return "—";
  return unit ? `${val} ${unit}` : String(val);
}

function statusPillClass(status: string): string {
  if (status === "ok") return "compare-status-pill is-ok";
  if (status === "failed" || status === "partial") return "compare-status-pill is-crit";
  return "compare-status-pill";
}

function statusTransitionBadge(before: string, after: string): string {
  const beforeOk = before === "ok";
  const afterOk = after === "ok";
  const afterBad = after === "failed" || after === "partial";
  const beforeBad = before === "failed" || before === "partial";
  if (beforeOk && afterBad) {
    return `<span class="compare-change-tag is-regressed">${t("状态退化", "Regressed")}</span>`;
  }
  if (beforeBad && afterOk) {
    return `<span class="compare-change-tag is-recovered">${t("已恢复", "Recovered")}</span>`;
  }
  if (before !== after) {
    return `<span class="compare-change-tag">${t("状态变化", "Status changed")}</span>`;
  }
  return "";
}

export function openCompare(id: number, baselineId?: number): void {
  const current = state.entries.find((r) => r.id === id);
  if (!current) return;
  const runs = state.entries.filter((r) => r.bot_id === current.bot_id);
  const i = runs.indexOf(current);
  const explicitBase = baselineId !== undefined ? runs.find((r) => r.id === baselineId) : undefined;
  const defaultLeft = explicitBase ?? runs[i + 1] ?? current;
  const defaultRight = explicitBase ? current : (runs[i + 1] ? current : (runs[i - 1] ?? current));

  const select = (choice: RunEntry, label: string) =>
    `<label>${esc(label)}<select>${runs
      .map(
        (r) =>
          `<option value="${r.id}" ${choice === r ? "selected" : ""}>#${r.id} · ${esc(r.finished_at.slice(0, 19).replace("T", " "))} · ${esc(runStatusLabel(r.status))}</option>`,
      )
      .join("")}</select></label>`;

  const dlg = document.createElement("dialog");
  dlg.className = "compare";
  const close = prepareSmoothDialog(dlg);
  dlg.innerHTML = `<div class="sheet-header"><h2 class="sheet-title">${t("对比", "Compare")} · ${esc(state.bots.find((b) => b.id === current.bot_id)?.name ?? "")}</h2>
    <button class="btn btn-ghost">${t("关闭")}</button></div><div class="sheet-body">
    <div class="range">${select(defaultLeft, t("基准记录", "Baseline run"))}${select(defaultRight, t("对比记录", "Compared run"))}</div>
    <section></section></div>`;
  document.body.append(dlg);
  dlg.querySelector("button")!.onclick = close;
  dlg.onclose = () => dlg.remove();
  const [left, right] = dlg.querySelectorAll("select");
  const area = dlg.querySelector("section")!;
  let epoch = 0;

  async function draw() {
    const version = ++epoch;
    const ids = [Number(left.value), Number(right.value)];
    if (ids[0] === ids[1]) {
      area.textContent = t("请选择两次不同的运行", "Select two different runs");
      return;
    }
    area.textContent = t("正在读取记录…", "Loading runs…");
    try {
      const records = await Promise.all(ids.map((rid) => api.readRun(current!.bot_id, rid)));
      if (version !== epoch || !dlg.open) return;
      const [a, b] = records.map(contentOf);
      const keys = new Set([...a.metrics.keys(), ...b.metrics.keys()]);
      const table = [...keys]
        .map((k) => {
          const x = a.metrics.get(k);
          const y = b.metrics.get(k);
          const meta = formatMetricDisplay(k);
          const delta = x === undefined || y === undefined ? "—" : Number((y - x).toPrecision(8));
          const deltaText =
            typeof delta === "number"
              ? `${delta > 0 ? "+" : ""}${delta}${meta.unit ? " " + meta.unit : ""}`
              : delta;
          return `<tr><td title="${esc(meta.title)}">${esc(meta.label)}</td><td>${esc(formatMetricValue(x, meta.unit))}</td><td>${esc(formatMetricValue(y, meta.unit))}</td><td>${esc(deltaText)}</td></tr>`;
        })
        .join("");

      const diff = lineDiff(a.text, b.text);
      const addedCount = diff.filter(([sign]) => sign === "+").length;
      const removedCount = diff.filter(([sign]) => sign === "-").length;
      const statusHtml = `<div class="compare-status-row">
        <span class="${statusPillClass(records[0].status)}">${esc(runStatusLabel(records[0].status))}</span>
        <span class="compare-arrow" aria-hidden="true">→</span>
        <span class="${statusPillClass(records[1].status)}">${esc(runStatusLabel(records[1].status))}</span>
        ${statusTransitionBadge(records[0].status, records[1].status)}
        <span class="compare-diff-counts num">${state.language === "en-US" ? `+${addedCount} added / -${removedCount} removed` : `新增 ${addedCount} 行 · 移除 ${removedCount} 行`}</span>
      </div>`;

      area.innerHTML = `<div class="result-tools">${statusHtml}
        <button class="btn" id="ai-compare">${t("用 AI 分析差异", "Analyze diff with AI")}</button></div>
        <div class="md-body" role="status"></div>
        ${
          table
            ? `<table><thead><tr><th>${t("指标")}</th><th>${t("基准", "Baseline")}</th><th>${t("对比", "Compared")}</th><th>${t("差值", "Delta")}</th></tr></thead><tbody>${table}</tbody></table>
        <details><summary>${t("指标趋势 · 截至对比记录的最近 10 次", "Metric trends · last 10 runs up to compared run")}</summary><div class="trends"></div></details>`
            : ""
        }
        <div class="compare-diff-legend" aria-label="${esc(t("文本差异图例", "Text diff legend"))}">
          <span class="diff-legend-item plus">+ ${t("本次新增文本（非健康度）", "Added text (not health)")}</span>
          <span class="diff-legend-item minus">- ${t("基准移除文本", "Removed from baseline")}</span>
        </div>
        <pre></pre><button class="btn more-lines" hidden>${t("继续显示", "Show more")}</button>`;

      const more = area.querySelector<HTMLButtonElement>(".more-lines")!;
      const pre = area.querySelector("pre")!;
      let offset = 0;
      const appendLines = () => {
        const batch = diff.slice(offset, offset + 600);
        pre.insertAdjacentHTML(
          "beforeend",
          batch
            .map(
              ([sign, line]) =>
                `<span class="${sign === "+" ? "plus" : sign === "-" ? "minus" : ""}">${sign} ${esc(line)}</span>`,
            )
            .join(""),
        );
        offset += batch.length;
        more.hidden = offset >= diff.length;
        more.textContent = `${t("继续显示", "Show more")}（${offset} / ${diff.length}）`;
      };
      more.onclick = appendLines;
      appendLines();

      const trends = area.querySelector("details");
      if (trends)
        trends.ontoggle = async () => {
          if (!trends.open) return;
          const out = trends.querySelector(".trends")!;
          const samples = runs
            .filter((r) => r.id <= ids[1])
            .slice(0, 10)
            .reverse();
          try {
            const history = await Promise.all(
              samples.map(async (r) => contentOf(await api.readRun(r.bot_id, r.id)).metrics),
            );
            out.innerHTML = [...keys]
              .map((k) => {
                const meta = formatMetricDisplay(k);
                const values = history.map((m) => m.get(k));
                const present = values.filter((v): v is number => v !== undefined);
                const min = Math.min(...present);
                const max = Math.max(...present);
                return `<div title="${esc(meta.title)}">${esc(meta.label)} <span class="sparkline">${values.map((v, n) => `<span title="${esc(samples[n].finished_at)} · ${v ?? t("无数据", "No data")}">${v === undefined ? "·" : "▁▂▃▄▅▆▇█"[max === min ? 3 : Math.round((7 * (v - min)) / (max - min))]}</span>`).join("")}</span> ${values.map((v) => v ?? "—").join(" → ")}</div>`;
              })
              .join("");
          } catch (e) {
            out.textContent = String(e);
          }
        };

      const ai = area.querySelector<HTMLButtonElement>("#ai-compare")!;
      ai.onclick = async () => {
        const answer = area.querySelector<HTMLElement>(".md-body")!;
        const bot = state.bots.find((b) => b.id === current!.bot_id);
        const runtime = bot?.config.agent_runtime;
        const clis = state.agentClis ?? [];
        const cli = clis.find((c) => c.id === runtime?.cli_id) ?? clis[0];
        if (!cli) {
          ensureAgentClisLoaded();
          answer.textContent = t("正在探测或未发现可运行的本机 CLI，请稍后重试。", "Detecting local CLIs or none available; please try again shortly.");
          return;
        }
        const selected = answer.querySelector<HTMLSelectElement>("#compare-cli");
        if (!selected) {
          answer.innerHTML = `<div class="range">
            <label>${t("本机 CLI")}<select id="compare-cli">${clis.map((c) => `<option value="${esc(c.id)}" ${cli.id === c.id ? "selected" : ""}>${esc(c.name)}</option>`).join("")}</select></label>
            <label>${t("模型")}<select id="compare-model"></select></label></div>
            <p>${state.language === "en-US" ? `Will send the first 6,000 chars and metrics of #${ids[0]} and #${ids[1]}; may incur model charges.` : `将发送 #${ids[0]} 和 #${ids[1]} 的结果各前 6000 字及指标，可能产生费用。`}</p>`;
          const choose = answer.querySelector<HTMLSelectElement>("#compare-cli")!;
          const models = answer.querySelector<HTMLSelectElement>("#compare-model")!;
          const load = () => {
            const list = clis.find((c) => c.id === choose.value)?.models ?? [];
            const preferred = runtime?.cli_id === choose.value ? runtime.model : "";
            models.replaceChildren(new Option(t("CLI 默认模型"), ""));
            for (const m of list)
              if (m.id !== "default" && m.id)
                models.add(new Option(m.label || m.id, m.id, false, m.id === preferred));
            if (preferred && preferred !== "default" && !list.some((m) => m.id === preferred))
              models.add(new Option(preferred, preferred, false, true));
          };
          choose.onchange = load;
          load();
          ai.textContent = t("确认发送", "Confirm & send");
          return;
        }
        const cliId = selected.value;
        const model = answer.querySelector<HTMLSelectElement>("#compare-model")!.value;
        ai.textContent = t("用 AI 分析差异", "Analyze diff with AI");
        ai.disabled = true;
        answer.textContent = t("正在分析两次记录…", "Analyzing both runs…");
        try {
          const excerpts = records.map((r) => ({
            id: r.id,
            time: r.finished_at,
            status: r.status,
            metrics: [...contentOf(r).metrics].slice(0, 50),
            text: contentOf(r).text.slice(0, 6000),
          }));
          const prompt = state.language === "en-US"
            ? "Compare these two run excerpts in English, summarizing changes, evidence, and uncertainty.\n"
            : "请用中文比较以下两条运行记录的节选，说明变化、证据与不确定性。\n";
          const reply = await api.consult(cliId, model, prompt + JSON.stringify(excerpts));
          answer.innerHTML = renderMarkdown(reply);
        } catch (e) {
          answer.textContent = String(e);
        } finally {
          ai.disabled = false;
        }
      };
    } catch (e) {
      if (version === epoch) area.textContent = String(e);
    }
  }
  ensureAgentClisLoaded();
  left.onchange = right.onchange = draw;
  dlg.showModal();
  markDialogReady(dlg);
  void draw();
}
