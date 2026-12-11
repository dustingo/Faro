import { api, emptySpec, type BotConfig, type BotRecord } from "./api";
import {
  launchDockedPty,
  refreshAgentClis,
  registerAgentPickerRefresher,
  reloadPreview,
} from "./actions";
import { esc } from "./bot-fields";
import { t } from "./i18n";
import { BOT_AVATARS, icon } from "./icons";
import { agentModelLabel, localModelFields, readLocalModel } from "./inspector-collect";
import { closeAnySelect, enhanceSelectsIn } from "./select";
import {
  DAILY_WEEKDAYS,
  normalizeBotType,
  notify,
  requestRender,
  state,
  type CreateDraft,
} from "./state";
import { applyTemplateToConfig, BOT_TEMPLATES, findTemplate } from "./templates";
import { disposeTerminal } from "./terminal";

export function renderCreateBotModal(): string {
  const d = state.createDraft;
  if (!d) return "";
  return `<div class="sheet-backdrop">
    <div class="sheet task-sheet" role="dialog" aria-labelledby="create-bot-title" aria-modal="true">
      <div class="sheet-header">
        <h2 class="sheet-title" id="create-bot-title">新建 Bot</h2>
        <button id="btn-cancel-create-bot" class="icon-btn" aria-label="关闭" ${d.pending ? "disabled" : ""}>${icon("x", 16)}</button>
      </div>
      <fieldset class="sheet-body task-fields" ${d.pending ? "disabled" : ""}>
        <div class="field">
          <label for="new-bot-mode">任务类型</label>
          <select id="new-bot-mode">
            <option value="ai" ${d.mode === "ai" ? "selected" : ""}>AI 任务</option>
            <option value="script" ${d.mode === "script" ? "selected" : ""}>脚本任务</option>
            <option value="template" ${d.mode === "template" ? "selected" : ""}>其他模板</option>
          </select>
        </div>
        <div class="field"><label for="new-bot-name">名称</label>
          <input id="new-bot-name" type="text" value="${esc(d.name)}" placeholder="${d.mode === "script" ? "例如 备份检查" : "例如 每日早报"}" /></div>
        ${d.mode === "ai" ? `<div class="field">
          <label for="new-bot-instruction">任务指令</label>
          <textarea id="new-bot-instruction" rows="4" placeholder="希望 AI 每次运行时做什么？">${esc(d.instruction)}</textarea>
        </div><div id="create-agent-picker">${localModelFields("create-agent", d.runtime)}</div>`
          : d.mode === "script" ? `<div class="field">
          <label for="new-bot-command">命令或可执行脚本</label>
          <input id="new-bot-command" type="text" value="${esc(d.command)}" placeholder="/path/to/check-backup.sh" />
        </div>
        <div class="field">
          <label for="new-bot-args">参数（可选，每行一个）</label>
          <textarea id="new-bot-args" rows="2" spellcheck="false">${esc(d.args)}</textarea>
        </div>` : `<div class="field">
          <label for="new-bot-template">模板</label>
          <select id="new-bot-template">
            <option value="">空白 Bot</option>
            ${BOT_TEMPLATES.map((tpl) => `<option value="${tpl.id}" ${tpl.id === d.templateId ? "selected" : ""}>${esc(tpl.title)}</option>`).join("")}
          </select>
        </div>`}
        <div class="task-schedule">
          <div class="field"><label for="new-bot-schedule">运行方式</label>
            <select id="new-bot-schedule">
              <option value="manual" ${d.daily ? "" : "selected"}>手动运行</option>
              <option value="daily" ${d.daily ? "selected" : ""}>每天定时</option>
            </select>
          </div>
          ${d.daily ? `<div class="field"><label for="new-bot-time">时间（北京时间）</label>
            <input id="new-bot-time" type="time" value="${esc(d.time)}" /></div>` : ""}
        </div>
        <p class="task-error" role="alert">${esc(d.error)}</p>
      </fieldset>
      <div class="sheet-footer">
        <button id="btn-cancel-create-bot-2" class="btn btn-ghost" ${d.pending ? "disabled" : ""}>取消</button>
        <button id="btn-confirm-create-bot" class="btn btn-primary" ${d.pending ? "disabled" : ""}>${d.pending ? "正在创建…" : "创建 Bot"}</button>
      </div>
    </div>
  </div>`;
}

export function renderTerminalDock(): string {
  const d = state.terminalDock;
  if (!d) return "";
  const clis = state.agentClis ?? [];
  const selectedCli = clis.find((c) => c.id === d.cliId);
  const models = selectedCli?.models.filter((m) => m.id !== "default") ?? [];
  const heightPx = d.expanded ? Math.max(420, Math.round(window.innerHeight * 0.62)) : d.height;
  const statusCls = d.status === "running" ? "ok" : d.status === "error" ? "failed" : d.status === "starting" ? "running" : "";
  const statusText =
    d.status === "starting" ? t("正在启动…") : d.status === "exited" ? t("已退出") : d.status === "error" ? t("失败") : d.cliId;

  return `
    <div class="terminal-dock" style="height:${heightPx}px" aria-label="${esc(t("AI 探索终端"))}">
      <div id="terminal-resize-handle" class="terminal-resize-handle" role="separator" aria-orientation="horizontal"></div>
      <div class="terminal-dock-head">
        <div class="terminal-dock-left">
          <span class="status-dot-sm ${statusCls}"></span>
          <span class="terminal-dock-title">${esc(d.botName)}</span>
          <span class="terminal-dock-meta num">${esc(d.runTime)}</span>
          <select id="terminal-cli-select" aria-label="${esc(t("本机 CLI"))}">
            ${!selectedCli ? `<option value="${esc(d.cliId)}" selected>${esc(d.cliId)}</option>` : ""}
            ${clis.map((cli) => `<option value="${esc(cli.id)}" ${cli.id === d.cliId ? "selected" : ""}>${esc(cli.name)}</option>`).join("")}
          </select>
          ${models.length ? `<select id="terminal-model-select" aria-label="${esc(t("模型"))}">
            <option value="">${t("CLI 默认模型")}</option>
            ${d.model && !models.some((m) => m.id === d.model) ? `<option value="${esc(d.model)}" selected>${esc(d.model)}</option>` : ""}
            ${models.map((m) => `<option value="${esc(m.id)}" ${m.id === d.model ? "selected" : ""}>${esc(agentModelLabel(m.id, m.label, models))}</option>`).join("")}
          </select>` : ""}
          <span class="terminal-dock-status num">${esc(statusText)}</span>
          ${d.status === "running" && d.resumed !== null
            ? `<span class="terminal-dock-badge ${d.resumed ? "resumed" : ""}">${esc(d.resumed ? t("已衔接原会话") : t("已载入上下文"))}</span>`
            : ""}
        </div>
        <div class="terminal-dock-actions">
          <button id="btn-terminal-restart" class="btn btn-ghost" type="button" title="${esc(t("重新启动"))}">${t("重新启动")}</button>
          <button id="btn-terminal-expand" class="btn btn-ghost" type="button">${d.expanded ? t("收起终端") : t("展开终端")}</button>
          <button id="btn-terminal-close" class="icon-btn" type="button" aria-label="${esc(t("关闭"))}">${icon("x", 15)}</button>
        </div>
      </div>
      ${d.error ? `<div class="terminal-dock-error">${esc(d.error)}</div>` : ""}
      <div class="terminal-dock-body">
        <div id="terminal-mount" class="terminal-mount"></div>
      </div>
    </div>
  `;
}

export function renderIngestModal(): string {
  if (!state.showIngestModal) return "";
  return `
    <div class="sheet-backdrop">
      <div class="sheet">
        <div class="sheet-header">
          <h2 class="sheet-title">导入外部 / 阿里云 AVD JSON</h2>
          <button id="btn-close-ingest" class="icon-btn">${icon("x", 16)}</button>
        </div>
        <div class="sheet-body">
          <div class="field"><label>目标信源 ID</label><input id="ingest-source-id" type="text" value="avd_external" /></div>
          <div class="field">
            <label>粘贴 JSON 数组或对象</label>
            <textarea id="ingest-json-text" rows="7" placeholder='[{"id":"AVD-2026-0001","cve":"CVE-2026-1234","title":"示例高危漏洞","severity":"HIGH","cvss_score":8.8,"disclosed_at":"2026-12-08T08:00:00+08:00","url":"https://avd.aliyun.com/detail?id=AVD-2026-0001","summary":"远程代码执行漏洞"}]'></textarea>
          </div>
        </div>
        <div class="sheet-footer">
          <button id="btn-close-ingest-2" class="btn btn-ghost">取消</button>
          <button id="btn-confirm-ingest" class="btn btn-primary">导入入库</button>
        </div>
      </div>
    </div>
  `;
}

export function renderContextMenu(): string {
  const m = state.contextMenu;
  if (!m) return "";
  return `
    <div id="ctx-menu" class="ctx-menu" style="left:${m.x}px;top:${m.y}px" role="menu">
      <div class="ctx-menu-head">
        <div class="ctx-menu-title">${esc(m.headerTitle)}</div>
        ${m.headerSub ? `<div class="ctx-menu-sub num">${esc(m.headerSub)}</div>` : ""}
      </div>
      ${m.items
        .map((it, idx) =>
          it.kind === "divider"
            ? `<div class="ctx-menu-divider"></div>`
            : `<button type="button" class="ctx-menu-item ${it.danger ? "danger" : ""} ${it.disabled ? "disabled" : ""}" ${it.disabled ? "disabled" : ""} data-ctx-idx="${idx}" role="menuitem">
                ${icon(it.iconName, 14)}
                <span>${esc(it.label)}</span>
              </button>`
        )
        .join("")}
    </div>
  `;
}

export function renderConfirmDialog(): string {
  const d = state.confirmDialog;
  if (!d) return "";
  return `
    <div class="sheet-backdrop" id="confirm-backdrop">
      <div class="sheet confirm-sheet">
        <div class="sheet-header">
          <h2 class="sheet-title">${esc(d.title)}</h2>
          <button id="btn-confirm-cancel-x" class="icon-btn">${icon("x", 16)}</button>
        </div>
        <div class="sheet-body">
          <p style="margin:0;font-size:var(--fs-sm);color:var(--ink-secondary);line-height:1.6">${esc(d.message)}</p>
        </div>
        <div class="sheet-footer">
          <button id="btn-confirm-cancel" class="btn btn-ghost">取消</button>
          <button id="btn-confirm-ok" class="btn btn-danger">${esc(d.confirmLabel)}</button>
        </div>
      </div>
    </div>
  `;
}

export function clampContextMenu(): void {
  const el = document.getElementById("ctx-menu");
  if (!el || !state.contextMenu) return;
  const rect = el.getBoundingClientRect();
  const maxX = Math.max(8, window.innerWidth - rect.width - 8);
  const maxY = Math.max(8, window.innerHeight - rect.height - 8);
  el.style.left = `${Math.min(Math.max(8, state.contextMenu.x), maxX)}px`;
  el.style.top = `${Math.min(Math.max(8, state.contextMenu.y), maxY)}px`;
}

let globalMenuListenersInstalled = false;
export function ensureGlobalMenuListeners(): void {
  if (globalMenuListenersInstalled) return;
  globalMenuListenersInstalled = true;
  window.addEventListener("mousedown", (ev) => {
    if (!state.contextMenu) return;
    const target = ev.target as HTMLElement | null;
    if (target && target.closest("#ctx-menu")) return;
    state.contextMenu = null;
    requestRender();
  });
  window.addEventListener("keydown", (ev) => {
    if (ev.key !== "Escape") return;
    if (state.contextMenu) state.contextMenu = null;
    else if (state.confirmDialog) state.confirmDialog = null;
    else if (state.scheduleModal) state.scheduleModal = null;
    else if (state.createDraft && !state.createDraft.pending) state.createDraft = null;
    else if (state.showIngestModal) state.showIngestModal = false;
    else if (!state.inspectorCollapsed) state.inspectorCollapsed = true;
    else return;
    requestRender();
  });
  window.addEventListener("resize", () => {
    if (state.contextMenu) {
      state.contextMenu = null;
      requestRender();
    }
  });
}

function syncCreateDraftFromDom(): void {
  const d = state.createDraft;
  if (!d) return;
  const value = (id: string) =>
    document.querySelector<HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement>(`#new-bot-${id}`)?.value;
  d.name = value("name") ?? d.name;
  d.instruction = value("instruction") ?? d.instruction;
  d.command = value("command") ?? d.command;
  d.args = value("args") ?? d.args;
  d.templateId = value("template") ?? d.templateId;
  d.time = value("time") ?? d.time;
  const runtime = readLocalModel("create-agent");
  if (runtime !== undefined) d.runtime = runtime;
}

async function createBotFromDraft(): Promise<void> {
  const d = state.createDraft;
  if (!d || d.pending) return;
  syncCreateDraftFromDom();
  const taskId = d.mode === "ai" ? "agent_task" : d.mode === "script" ? "cli_task" : d.templateId;
  const tpl = findTemplate(taskId);
  const name = d.name.trim();
  const [hour, minute] = d.time.split(":").map(Number);
  d.error = !name ? "请填写 Bot 名称"
    : d.mode === "ai" && !d.instruction.trim() ? "请填写任务指令"
    : d.mode === "ai" && !d.runtime ? "请选择本机 CLI 和模型"
    : d.mode === "script" && !d.command.trim() ? "请填写命令或脚本路径"
    : d.daily && !tpl ? "请先选择一个可运行的模板，或使用手动运行"
    : d.daily && !/^([01]\d|2[0-3]):[0-5]\d$/.test(d.time) ? "请填写有效的运行时间" : "";
  if (d.error) {
    requestRender();
    return;
  }

  let config: BotConfig = {
    params: {},
    avatar: BOT_AVATARS[0].id,
    llm_enabled: false,
    llm_base_url: state.settings?.llm_base_url ?? "",
    llm_api_key: "",
    llm_model: state.settings?.llm_model ?? "",
    llm_timeout_seconds: 45,
    model_connection_id: "",
    inherit_agent_runtime: false,
    prompt_override: "",
    notify_enabled: false,
    notify_channels: ["file"],
    webhook_feishu: "",
    webhook_dingtalk: "",
    webhook_wecom: "",
    webhook_generic: "",
  };
  if (tpl) config = applyTemplateToConfig(config, tpl);
  const spec = tpl ? structuredClone(tpl.spec) : emptySpec();
  if (d.mode === "ai") {
    config.agent_runtime = d.runtime;
    spec.sources[0].params = { instruction: d.instruction.trim() };
  } else if (d.mode === "script") {
    spec.sources[0].params = {
      script_command: d.command.trim(),
      script_args: d.args ? d.args.split(/\r?\n/) : [],
    };
  }

  d.pending = true;
  requestRender();
  try {
    const result = await api.createBot({
      id: "", name, description: "", botType: tpl?.botType ?? "custom", enabled: tpl !== null, config, spec,
    });
    state.bots = result.bots;
    state.center = { kind: "bot", botId: result.bot.id };
    state.createDraft = null;
    state.selectedSnapshot = null;
    state.previewDigest = null;
    state.editDraft = null;
    state.cfgNotifyExpanded = null;
    state.inspectorCollapsed = true;
    if (d.daily) {
      try {
        state.schedules = await api.upsertSchedule({
          id: `bot_daily_${result.bot.id}`, name, enabled: true, hour, minute, weekdays: DAILY_WEEKDAYS, botIds: [result.bot.id],
        });
      } catch (err) {
        notify(`Bot 已创建，定时保存失败。可在 Bot 页面重试。${err}`);
        return;
      }
    }
    notify(`已创建「${result.bot.name}」`);
    requestRender();
  } catch (err) {
    d.pending = false;
    d.error = `创建失败。${err}`;
    requestRender();
  }
}

export function refreshAuxiliaryModelPicker(prefix: "create-agent"): void {
  const holder = document.getElementById(`${prefix}-picker`);
  const draft = state.createDraft;
  if (!holder || !draft) return;
  closeAnySelect();
  holder.innerHTML = localModelFields(prefix, draft.runtime);
  enhanceSelectsIn(holder);
  bindAuxiliaryModelPicker(prefix);
}

export function bindAuxiliaryModelPicker(prefix: "create-agent"): void {
  const draft = state.createDraft;
  if (!draft) return;
  const update = () => {
    const runtime = readLocalModel(prefix);
    if (runtime !== undefined) draft.runtime = runtime;
  };
  document.getElementById(`${prefix}-cli`)?.addEventListener("change", () => {
    update();
    refreshAuxiliaryModelPicker(prefix);
    document.querySelector<HTMLButtonElement>(`#${prefix}-picker .dd-trigger`)?.focus();
  });
  document.getElementById(`${prefix}-model`)?.addEventListener("change", update);
  document.querySelector(`#${prefix}-picker [data-refresh-agent-clis]`)?.addEventListener("click", refreshAgentClis);
}

registerAgentPickerRefresher(() => refreshAuxiliaryModelPicker("create-agent"));

export function bindModalEvents(bot: BotRecord | null): void {
  bindAuxiliaryModelPicker("create-agent");
  document.querySelector(".task-fields")?.addEventListener("input", syncCreateDraftFromDom);

  if (state.terminalDock) {
    const dock = state.terminalDock;
    document.getElementById("terminal-cli-select")?.addEventListener("change", (ev) => {
      dock.cliId = (ev.target as HTMLSelectElement).value;
      dock.model = "";
      void launchDockedPty();
    });
    document.getElementById("terminal-model-select")?.addEventListener("change", (ev) => {
      dock.model = (ev.target as HTMLSelectElement).value;
      void launchDockedPty();
    });
    document.getElementById("btn-terminal-restart")?.addEventListener("click", () => void launchDockedPty());
    document.getElementById("btn-terminal-expand")?.addEventListener("click", () => {
      dock.expanded = !dock.expanded;
      requestRender();
    });
    document.getElementById("btn-terminal-close")?.addEventListener("click", () => {
      disposeTerminal();
      state.terminalDock = null;
      requestRender();
      document.getElementById("btn-explore-run")?.focus();
    });
    document.getElementById("terminal-resize-handle")?.addEventListener("mousedown", (ev) => {
      ev.preventDefault();
      const dockEl = document.querySelector<HTMLElement>(".terminal-dock");
      const canvasEl = document.querySelector<HTMLElement>(".canvas");
      if (!dockEl || !canvasEl) return;
      const startY = ev.clientY;
      const startH = dockEl.getBoundingClientRect().height;
      const maxH = Math.max(240, Math.round(canvasEl.getBoundingClientRect().height * 0.75));
      const onMove = (moveEv: MouseEvent) => {
        const nextH = Math.min(maxH, Math.max(180, Math.round(startH + (startY - moveEv.clientY))));
        dock.expanded = false;
        dock.height = nextH;
        dockEl.style.height = `${nextH}px`;
      };
      const onUp = () => {
        window.removeEventListener("mousemove", onMove);
        window.removeEventListener("mouseup", onUp);
      };
      window.addEventListener("mousemove", onMove);
      window.addEventListener("mouseup", onUp);
    });
  }

  for (const id of ["btn-cancel-create-bot", "btn-cancel-create-bot-2"]) {
    document.getElementById(id)?.addEventListener("click", () => {
      if (state.createDraft?.pending) return;
      state.createDraft = null;
      requestRender();
    });
  }
  document.getElementById("new-bot-mode")?.addEventListener("change", (event) => {
    syncCreateDraftFromDom();
    if (!state.createDraft) return;
    state.createDraft.mode = (event.target as HTMLSelectElement).value as CreateDraft["mode"];
    state.createDraft.error = "";
    requestRender();
    document.querySelector<HTMLButtonElement>("#new-bot-mode + .dd-trigger")?.focus();
  });
  document.getElementById("new-bot-schedule")?.addEventListener("change", (event) => {
    syncCreateDraftFromDom();
    if (!state.createDraft) return;
    state.createDraft.daily = (event.target as HTMLSelectElement).value === "daily";
    requestRender();
    if (state.createDraft.daily) document.getElementById("new-bot-time")?.focus();
  });
  document.getElementById("btn-confirm-create-bot")?.addEventListener("click", createBotFromDraft);

  document.querySelectorAll<HTMLButtonElement>("[data-ctx-idx]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const idx = Number(btn.dataset.ctxIdx);
      const item = state.contextMenu?.items[idx];
      if (!item || item.kind !== "action" || item.disabled) return;
      state.contextMenu = null;
      requestRender();
      await item.onSelect();
    });
  });
  const closeConfirm = () => {
    state.confirmDialog = null;
    requestRender();
  };
  document.getElementById("btn-confirm-cancel")?.addEventListener("click", closeConfirm);
  document.getElementById("btn-confirm-cancel-x")?.addEventListener("click", closeConfirm);
  document.getElementById("btn-confirm-ok")?.addEventListener("click", async () => {
    const dlg = state.confirmDialog;
    state.confirmDialog = null;
    requestRender();
    if (dlg) {
      try {
        await dlg.onConfirm();
        requestRender();
      } catch (err) {
        notify(`操作失败: ${err}`);
      }
    }
  });

  document.getElementById("btn-close-ingest")?.addEventListener("click", () => {
    state.showIngestModal = false;
    requestRender();
  });
  document.getElementById("btn-close-ingest-2")?.addEventListener("click", () => {
    state.showIngestModal = false;
    requestRender();
  });
  document.getElementById("btn-confirm-ingest")?.addEventListener("click", async () => {
    const srcId = (document.getElementById("ingest-source-id") as HTMLInputElement)?.value.trim() || "avd_external";
    const rawJson = (document.getElementById("ingest-json-text") as HTMLTextAreaElement)?.value.trim() || "";
    if (!rawJson) {
      notify("请先粘贴 JSON");
      return;
    }
    try {
      const res = await api.ingestExternalJson(srcId, rawJson);
      state.status = res.status;
      state.sources = res.status.sources;
      state.showIngestModal = false;
      notify(`导入成功：处理 ${res.high_count} 条高危，新增 ${res.new_count} 条`);
      if (bot && normalizeBotType(bot.bot_type) === "vuln_radar") await reloadPreview(bot);
    } catch (err) {
      notify(`导入失败: ${err}`);
    }
  });
}
