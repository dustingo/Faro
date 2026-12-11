import type { CliTaskStep, SourceRecord, ToolRecord } from "./api";
import { t } from "./i18n";

export function esc(raw: string | null | undefined): string {
  return (raw ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

type Field = {
  key: string;
  label: string;
  type?: "lines" | "arguments" | "text" | "textarea" | "password" | "checkbox" | "number";
  fallback?: string | number | boolean;
  min?: number;
  max?: number;
};

const fieldsBySource: Record<string, Field[]> = {
  vuln_radar: [
    { key: "lookback_hours", label: "回溯小时数", type: "number", min: 1, max: 720, fallback: 24 },
    { key: "all_high", label: "包含未交叉印证的高危漏洞", type: "checkbox" },
    { key: "include_backfill", label: "包含首次回填", type: "checkbox" },
    { key: "github_token", label: "GitHub Token", type: "password" },
    { key: "nvd_api_key", label: "NVD API Key", type: "password" },
  ],
  rss_digest: [
    { key: "feed_urls", label: "订阅地址（每行一个）", type: "lines" },
    { key: "lookback_hours", label: "回溯小时数", type: "number", min: 1, max: 720, fallback: 24 },
    { key: "keywords", label: "过滤关键词（每行一个）", type: "lines" },
    { key: "max_items", label: "最多条目", type: "number", min: 1, max: 200, fallback: 25 },
  ],
  ai_brief: [
    { key: "instruction", label: "简报任务指令", type: "textarea" },
    { key: "reference_urls", label: "参考网页（每行一个）", type: "lines" },
    { key: "max_context_chars", label: "单页最大字符数", type: "number", min: 1, fallback: 4000 },
  ],
  "http-probe": [
    { key: "name", label: "目标名称" },
    { key: "expect_status", label: "预期 HTTP 状态码", type: "number", min: 100, max: 599, fallback: 200 },
    { key: "keyword", label: "响应正文需要包含的关键词" },
    { key: "timeout_seconds", label: "请求超时秒数（留空用全局设置）", type: "number", min: 1, max: 120 },
  ],
  cli: [
    { key: "stop_on_failure", label: "某一步失败后停止", type: "checkbox", fallback: true },
    { key: "max_output_chars", label: "每步最大输出字符数", type: "number", min: 1, max: 200000, fallback: 20000 },
  ],
  agent: [
    { key: "instruction", label: "Agent 任务指令", type: "textarea" },
    { key: "allowed_tool_ids", label: "允许使用的已绑定工具 ID（每行一个）", type: "lines" },
  ],
};

/**
 * 切换数据源类型时，`previous.params` 会原样沿用。若旧类型的取值超出新类型的
 * 允许范围（如 Agent 的 timeout_seconds=300 切到 HTTP 探测后上限只有 120），
 * 输入框会带着一个非法值渲染出来 —— 此后每次 collectSourceFields 都会抛错，
 * 而所有交互都先经过它，于是界面卡死。这里在渲染前把越界值夹回范围。
 */
function coerceParams(kind: string, params: Record<string, unknown>): Record<string, unknown> {
  const fields = fieldsBySource[kind];
  if (!fields) return params;
  const out = { ...params };
  for (const field of fields) {
    if (field.type !== "number") continue;
    const raw = out[field.key];
    if (raw === undefined || raw === null || raw === "") continue;
    const n = Number(raw);
    if (!Number.isFinite(n)) {
      delete out[field.key];
      continue;
    }
    if (field.min !== undefined && n < field.min) out[field.key] = field.min;
    else if (field.max !== undefined && n > field.max) out[field.key] = field.max;
  }
  return out;
}

function clampNumber(field: Field, value: number): number {
  let n = value;
  if (field.min !== undefined) n = Math.max(field.min, n);
  if (field.max !== undefined) n = Math.min(field.max, n);
  return n;
}

function fieldMarkup(field: Field, id: string, params: Record<string, unknown>): string {
  const raw = params[field.key] ?? field.fallback;
  const name = esc(t(field.label));
  const attributes = `id="${id}" data-param="${field.key}" data-format="${field.type ?? "text"}"`;
  if (field.type === "checkbox") {
    return `<label class="check-inline"><input type="checkbox" ${attributes} ${raw ? "checked" : ""}><span>${name}</span></label>`;
  }
  const value = esc(Array.isArray(raw) ? raw.join("\n") : String(raw ?? ""));
  const control = field.type === "lines" || field.type === "textarea"
    ? `<textarea ${attributes} rows="3">${value}</textarea>`
    : `<input ${attributes} type="${field.type ?? "text"}" value="${value}"
        ${field.min === undefined ? "" : `min="${field.min}"`}
        ${field.max === undefined ? "" : `max="${field.max}"`}>`;
  return `<div class="field"><label for="${id}">${name}</label>${control}</div>`;
}

export function renderSourceFields(
  kind: string,
  index: number,
  params: Record<string, unknown>,
  sources: SourceRecord[],
  tools: ToolRecord[],
): string | null {
  if (kind === "cli" && typeof params.script_command === "string") {
    const scriptFields: Field[] = [
      { key: "script_command", label: "命令或可执行脚本" },
      { key: "script_args", label: "参数（可选，每行一个）", type: "arguments" },
    ];
    return scriptFields.map((field) => fieldMarkup(field, `param-${index}-${field.key}`, params)).join("");
  }
  const fields = fieldsBySource[kind];
  if (!fields || (kind === "http-probe" && Array.isArray(params.targets))) return null;
  const controls = fields
    .map((field) => fieldMarkup(field, `param-${index}-${field.key}`, coerceParams(kind, params)))
    .join("");
  if (kind === "vuln_radar") {
    const selected = Array.isArray(params.source_ids) ? params.source_ids : [];
    const choices = sources.map((source) => {
      const checked = selected.length ? selected.includes(source.id) : source.enabled;
      return `<div class="radar-source-option">
        <label class="check-inline">
          <input type="checkbox" data-radar-source value="${esc(source.id)}" ${checked ? "checked" : ""} ${source.enabled ? "" : "disabled"}>
          <span>${esc(source.name)}</span>
        </label>
        ${source.enabled ? "" : `<button class="btn btn-ghost" data-enable-radar-source="${esc(source.id)}">全局启用此来源</button>`}
      </div>`;
    }).join("");
    return `<div class="check-list">${choices}</div>${controls}`;
  }
  if (kind === "agent") {
    const [instruction, ...advanced] = fields;
    return fieldMarkup(instruction, `param-${index}-instruction`, params) +
      `<details class="task-details"><summary>${t("执行选项")}</summary>${advanced.map((field) =>
        fieldMarkup(field, `param-${index}-${field.key}`, coerceParams(kind, params))
      ).join("")}</details>`;
  }
  if (kind !== "cli") return controls;

  // 只有 CLI 类工具能作为执行步骤；MCP/Skill 是给 Agent 用的协议，不是可直接 fork 的命令。
  const cliTools = tools.filter((tool) => tool.kind.trim().toLowerCase() === "cli");
  const steps = Array.isArray(params.steps) ? params.steps as CliTaskStep[] : [];
  return `${controls}
    ${cliTools.length === 0
      ? `<div class="source-note warn">没有已注册的 CLI 工具。先到「工具 · MCP · Skill」页注册，再回来添加步骤。</div>`
      : `<button class="btn btn-ghost" data-add-step="${index}">添加执行步骤</button>`}
    ${steps.map((step, n) => `
      <div class="source-card" data-cli-step>
        <div class="field">
          <label for="step-${index}-${n}">第 ${n + 1} 步的工具</label>
          <select id="step-${index}-${n}" data-step-tool>
            <option value="">选择已注册的工具</option>
            ${step.tool_id && !cliTools.some((tool) => tool.id === step.tool_id) ? `<option selected value="${esc(step.tool_id)}">${esc(step.tool_id)}（已删除或不是 CLI）</option>` : ""}
            ${cliTools.map((tool) => `<option value="${esc(tool.id)}" ${tool.id === step.tool_id ? "selected" : ""}>${esc(tool.name)}</option>`).join("")}
          </select>
        </div>
        <div class="field">
          <label for="step-args-${index}-${n}">追加参数（每行一个）</label>
          <textarea id="step-args-${index}-${n}" data-step-args rows="2">${esc((step.args ?? []).join("\n"))}</textarea>
        </div>
        <div class="field">
          <label for="step-timeout-${index}-${n}">超时秒数（留空用工具设置）</label>
          <input id="step-timeout-${index}-${n}" data-step-timeout type="number" min="1" max="1800" value="${step.timeout_seconds ?? ""}">
        </div>
        <label class="check-inline"><input data-step-nonzero type="checkbox" ${step.accept_nonzero ? "checked" : ""}>允许非零退出码</label>
        <button class="btn btn-ghost" data-delete-step="${index}:${n}">删除第 ${n + 1} 步</button>
      </div>`).join("")}`;
}

/**
 * 把卡片上的字段读回成参数对象。
 *
 * `kind` 必须由调用方传入：渲染出来的只是一段字段 HTML，卡片上没有可靠的
 * 类型标记（内置 legacy 数据源根本没有类型下拉）。
 */
export function collectSourceFields(
  card: HTMLElement,
  previous: Record<string, unknown>,
  kind: string,
): Record<string, unknown> {
  const params = { ...previous };
  const custom = card.querySelector<HTMLTextAreaElement>(".source-params");
  if (custom) {
    const parsed: unknown = JSON.parse(custom.value || "{}");
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) throw new Error("参数需要是 JSON 对象");
    return parsed as Record<string, unknown>;
  }
  const byKey = new Map((fieldsBySource[kind] ?? []).map((f) => [f.key, f]));
  for (const field of card.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>("[data-param]")) {
    const key = field.dataset.param!;
    switch (field.dataset.format) {
      case "checkbox":
        params[key] = (field as HTMLInputElement).checked;
        break;
      case "number": {
        if (field.value === "") {
          delete params[key];
          break;
        }
        const n = Number(field.value);
        if (!Number.isFinite(n)) {
          delete params[key];
          break;
        }
        // 夹到允许范围而不是抛错：一个越界值不该让整个编辑面板无法操作。
        const spec = byKey.get(key);
        params[key] = spec ? clampNumber(spec, n) : n;
        break;
      }
      case "arguments":
        params[key] = field.value ? field.value.split(/\r?\n/) : [];
        break;
      case "lines":
        params[key] = field.value.split(/\r?\n/).map((value) => value.trim()).filter(Boolean);
        break;
      default:
        params[key] = field.value.trim();
    }
  }
  const sources = [...card.querySelectorAll<HTMLInputElement>("[data-radar-source]")];
  if (sources.length) {
    const selected = sources.filter((source) => source.checked).map((source) => source.value);
    params.source_ids = selected.length ? selected : ["__none__"];
  }
  if (card.querySelector("[data-add-step]")) {
    params.steps = [...card.querySelectorAll<HTMLElement>("[data-cli-step]")].map((step, index) => {
      const timeout = step.querySelector<HTMLInputElement>("[data-step-timeout]")!;
      const rawArgs = step.querySelector<HTMLTextAreaElement>("[data-step-args]")!.value;
      const parsedTimeout = timeout.value === "" ? null : Number(timeout.value);
      return {
        tool_id: step.querySelector<HTMLSelectElement>("[data-step-tool]")!.value,
        args: rawArgs === "" ? [] : rawArgs.split(/\r?\n/),
        // 同样夹取：越界只修正数值，不打断保存。
        timeout_seconds:
          parsedTimeout === null || !Number.isFinite(parsedTimeout)
            ? null
            : Math.min(1800, Math.max(1, Math.trunc(parsedTimeout))),
        accept_nonzero: step.querySelector<HTMLInputElement>("[data-step-nonzero]")!.checked,
      } satisfies CliTaskStep;
    });
  }
  return params;
}
