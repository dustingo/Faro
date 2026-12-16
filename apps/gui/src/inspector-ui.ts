import {
  ADAPTER_CATALOG,
  ADAPTER_METRICS,
  api,
  emptySpec,
  specOf,
  type BotConfig,
  type BotRecord,
  type BotSpec,
  type ChainTrigger,
  type CliTaskStep,
} from "./api";
import { executionFields, collectExecution } from "./execution-ui";
import { refreshAgentClis, registerAgentPickerRefresher } from "./actions";
import { esc, renderSourceFields } from "./bot-fields";
import { wouldFormChainCycle } from "./chain-ui";
import { renderBotDeliverySection, renderBotDeliveryTargetRow } from "./delivery-ui";
import { t } from "./i18n";
import { BOT_AVATARS, icon, renderBotAvatar, resolveAvatarDef } from "./icons";
import {
  edits, rememberEdits,
  botUsesAgent,
  collectBotAgentRuntime,
  collectConnectorsConfig,
  collectSpec,
  initEditDraft,
  localModelFields,
  syncEditDraftFromDom,
} from "./inspector-collect";
import { closeAnySelect, enhanceSelectsIn } from "./select";
import {
  activeBot,
  helpTip,
  normalizeBotType,
  notify,
  requestRender,
  state,
} from "./state";

export { initEditDraft };

export function renderAvatarPicker(selectedId: string, attrName: string): string {
  return `
    <div class="avatar-picker">
      ${BOT_AVATARS.map(
        (av) => `
        <button type="button" class="avatar-choice" ${attrName}="${av.id}" aria-label="${esc(av.label)}" title="${esc(av.label)}" aria-pressed="${selectedId === av.id}">
          ${renderBotAvatar(av.id, 36)}
        </button>`
      ).join("")}
    </div>
  `;
}

export function botAgentPicker(config: BotConfig, usesAgent: boolean): string {
  const legacyRuntimes = state.settings?.agent_runtimes ?? [];
  const legacyId = config.agent_runtime_id || state.settings?.default_agent_runtime_id;
  const inherited = usesAgent && config.inherit_agent_runtime !== false
    ? legacyRuntimes.find((runtime) => runtime.id === legacyId) ?? legacyRuntimes[0]
    : undefined;
  const runtime = config.agent_runtime ?? inherited;
  return `<section id="bot-agent-picker" class="insp-section">
    <div class="source-card-head bot-section-heading">
      <h4 class="insp-section-title">本机模型</h4>
      <button class="btn btn-ghost" type="button" data-refresh-agent-clis
        ${state.agentClis === null ? "disabled" : ""}>重新探测</button>
    </div>
    ${localModelFields("bot-agent", runtime)}
  </section>`;
}

export function renderRightInspector(): string {
  const bot = activeBot();
  if (state.center.kind !== "bot" || !bot || state.inspectorCollapsed) return "";

  const draft = state.editDraft && state.editDraft.botId === bot.id ? state.editDraft : null;
  const c = draft?.config ?? bot.config;
  const spec = draft?.spec ?? specOf(bot);
  const legacy = spec.sources.some((source) => source.adapter === "legacy");
  const selectedAvatar = draft?.avatar || resolveAvatarDef(c.avatar).id;
  const nameVal = draft?.name ?? bot.name;
  const descVal = draft?.description ?? bot.description;

  const hasAgentSource = botUsesAgent(bot, spec);

  const sourcesHtml = `
    <div class="insp-section">
      <div class="source-card-head" style="justify-content:space-between;margin-bottom:8px">
        <h4 class="insp-section-title" style="margin:0">${spec.sources.length === 1 && (hasAgentSource || typeof spec.sources[0].params.script_command === "string") ? "任务" : `数据源 (${spec.sources.length})`}</h4>
        ${legacy ? "" : `<button id="btn-add-source" class="btn btn-ghost">${icon("plus", 12)}<span>添加数据源</span></button>`}
      </div>
      ${spec.sources.length === 0 ? `<div class="pref-hint">添加数据源后可配置并执行 Bot。</div>` : ""}
      ${spec.sources.map((source, index) => {
        const builtIn = source.adapter === "legacy";
        const kind = builtIn ? normalizeBotType(bot.bot_type) : source.adapter;
        const params = builtIn && !draft?.spec ? bot.config.params : source.params;
        const fields = renderSourceFields(kind, index, params, []);
        const title = ADAPTER_CATALOG.find((adapter) => adapter.id === source.adapter)?.label;
        const upstreamBots = state.bots.filter((b) => b.id !== bot.id);
        const targetField =
          source.adapter === "http-probe"
            ? `<div class="field">
                 <label for="source-target-${index}">目标 URL</label>
                 <input id="source-target-${index}" class="source-target" type="text" value="${esc(source.target)}" placeholder="https://example.com/health" />
               </div>`
            : source.adapter === "bot-findings"
              ? `<div class="field">
                   <label for="source-target-${index}">上游 Bot</label>
                   <select id="source-target-${index}" class="source-target">
                     <option value="">选择要读取的 Bot</option>
                     ${upstreamBots
                       .map((b) => `<option value="${esc(b.id)}" ${b.id === source.target ? "selected" : ""}>${esc(b.name)}</option>`)
                       .join("")}
                     ${source.target && !upstreamBots.some((b) => b.id === source.target)
                       ? `<option value="${esc(source.target)}" selected>${esc(source.target)}（已删除）</option>`
                       : ""}
                   </select>
                 </div>`
              : "";
        return `<div class="source-card" data-source-card="${index}">
          <div class="source-card-head">
            ${builtIn ? "" : `<select class="source-adapter" aria-label="数据源类型">
              ${title ? "" : `<option value="${esc(source.adapter)}" selected>${esc(source.adapter)}</option>`}
              ${ADAPTER_CATALOG.filter((adapter) => adapter.id !== "test").map((adapter) =>
                `<option value="${adapter.id}" ${adapter.id === source.adapter ? "selected" : ""}>${adapter.label}</option>`
              ).join("")}
            </select>`}
            <label class="check-inline"><input type="checkbox" class="source-enabled" ${source.enabled ? "checked" : ""}><span>启用</span></label>
            ${builtIn ? "" : `<button class="icon-btn" data-del-source="${index}" title="删除数据源">${icon("trash", 13)}</button>`}
          </div>
          ${targetField}
          ${builtIn ? "" : `<div class="field">
            <label for="source-every-${index}">检查间隔（秒）</label>
            <input id="source-every-${index}" class="source-every" type="number" min="60" value="${source.every_seconds}">
          </div>`}
          ${source.adapter === "bot-findings" ? `<div class="field">
            <label for="source-window-${index}">只读取最近多少秒内的结论</label>
            <input id="source-window-${index}" class="source-window" type="number" min="60" value="${source.window_seconds}">
          </div>` : ""}
          ${fields ?? `<div class="field">
            <label for="source-params-${index}">参数 JSON</label>
            <textarea id="source-params-${index}" class="source-params" rows="4">${esc(JSON.stringify(params ?? {}, null, 2))}</textarea>
          </div>`}
        </div>`;
      }).join("")}
    </div>
  `;

  const OP_LABELS: Record<string, string> = state.language === "en-US"
    ? { gt: ">", gte: "≥", lt: "<", lte: "≤", eq: "=", ne: "≠", is_new: "New", changed: "Changed" }
    : { gt: ">", gte: "≥", lt: "<", lte: "≤", eq: "=", ne: "≠", is_new: "新出现", changed: "有变化" };
  const SEV_LABELS: Record<string, string> = state.language === "en-US"
    ? { info: "Info", low: "Low", medium: "Med", high: "High", critical: "Crit" }
    : { info: "提示", low: "低", medium: "中", high: "高", critical: "严重" };

  const metricMap = new Map<string, string>();
  for (const s of spec.sources) {
    for (const def of ADAPTER_METRICS[s.adapter] ?? []) {
      if (!metricMap.has(def.key)) metricMap.set(def.key, def.label);
    }
  }
  const latestObs = (state.latestRuns[bot.id]?.output.payload?.observations ?? []) as Array<{ payload?: Record<string, unknown> }>;
  for (const obs of latestObs) {
    const customList = obs.payload?.custom_metrics;
    if (Array.isArray(customList)) {
      for (const k of customList) {
        if (typeof k === "string" && k && !metricMap.has(k)) {
          metricMap.set(k, `自定义 · ${k}`);
        }
      }
    }
  }
  const metricOptions = Array.from(metricMap.entries()).map(([key, label]) => ({ key, label }));

  const predsHtml = spec.judge.predicates
    .map((p, i) => {
      const isKnown = metricMap.has(p.metric);
      const useCustom = !isKnown;
      const customVal = p.metric === "__custom__" ? "" : p.metric;
      const noThreshold = p.op === "is_new" || p.op === "changed";
      return `
      <div class="pred-card">
        <div class="pred-row pred-row-primary">
          <label class="pred-cell pred-cell-metric">
            <span>${t("指标")}</span>
            <select class="pred-metric-select" data-pred-idx="${i}" aria-label="${esc(t("指标"))}">
              ${metricOptions
                .map((m) => `<option value="${esc(m.key)}" ${m.key === p.metric ? "selected" : ""}>${esc(m.label)}</option>`)
                .join("")}
              <option value="__custom__" ${useCustom ? "selected" : ""}>${t("自定义指标…", "Custom metric…")}</option>
            </select>
          </label>
          <label class="pred-cell pred-cell-op">
            <span>${t("条件", "Condition")}</span>
            <select class="pred-op" data-pred-idx="${i}" aria-label="${esc(t("条件", "Condition"))}">
              ${["gt", "gte", "lt", "lte", "eq", "ne", "is_new", "changed"]
                .map((op) => `<option value="${op}" ${op === p.op ? "selected" : ""}>${OP_LABELS[op] ?? op}</option>`)
                .join("")}
            </select>
          </label>
          <button type="button" class="icon-btn pred-del-btn" data-del-pred="${i}" title="${esc(t("删除规则", "Delete rule"))}" aria-label="${esc(t("删除规则", "Delete rule"))}">${icon("trash", 13)}</button>
        </div>
        ${useCustom ? `<div class="pred-custom-row"><input class="pred-metric-custom" data-pred-idx="${i}" type="text" value="${esc(customVal)}" placeholder="${esc(t("输入自定义指标名（如 disk_pct）", "Custom metric name (e.g. disk_pct)"))}" aria-label="${esc(t("自定义指标名", "Custom metric name"))}" /></div>` : ""}
        <div class="pred-row pred-row-secondary">
          <label class="pred-cell">
            <span>${t("阈值")}</span>
            <input class="pred-value" data-pred-idx="${i}" type="number" step="any" value="${p.value}" ${noThreshold ? "disabled" : ""} aria-label="${esc(t("阈值"))}" />
          </label>
          <label class="pred-cell">
            <span>${t("级别")}</span>
            <select class="pred-sev" data-pred-idx="${i}" aria-label="${esc(t("级别"))}">
              ${["info", "low", "medium", "high", "critical"]
                .map((v) => `<option value="${v}" ${v === p.severity ? "selected" : ""}>${SEV_LABELS[v] ?? v}</option>`)
                .join("")}
            </select>
          </label>
          <label class="pred-cell pred-cell-windows">
            <span>${t("连续次数", "Consecutive")}</span>
            <input class="pred-windows num" data-pred-idx="${i}" type="number" min="1" max="10" value="${p.require_windows}" title="${esc(t("连续满足几个检查窗口才报", "Consecutive runs required before alerting"))}" aria-label="${esc(t("连续窗口数"))}" />
          </label>
        </div>
      </div>`;
    })
    .join("");

  const judgeHtml = `
    <div class="insp-section">
      <div style="display:flex;align-items:center;justify-content:space-between;margin-bottom:8px">
        <h4 class="insp-section-title" style="margin:0">${t("告警条件", "Alert rules")} ${helpTip(t("默认内置规则：执行或请求失败（<code>failed &gt; 0</code>）即判为「高」。<br />CLI 脚本若在 stdout 输出 <code>FARO_METRIC disk_pct=86</code>，运行一次后即可在下拉中自动识别，或手动选「自定义指标…」。<br />「连续次数」表示连续几次检查都满足条件才告警。", "Default rule: failures (<code>failed &gt; 0</code>) alert as High.<br />CLI scripts printing <code>FARO_METRIC disk_pct=86</code> auto-register metrics.<br />Consecutive sets how many runs must match before alerting."))}</h4>
        <button id="btn-add-pred" class="btn btn-ghost" style="height:24px;padding:0 8px">${icon("plus", 12)}<span>${t("规则")}</span></button>
      </div>
      ${predsHtml || `<div class="pref-hint">${t("未配置自定义规则，默认规则：失败即判为「高」。", "No custom rules. Default: failures alert as High.")}</div>`}
    </div>
  `;

  const route = spec.routes[0] ?? emptySpec().routes[0];

  const ct: ChainTrigger = c.chain_trigger ?? { enabled: false, upstream_bot_id: "", when: "on_attention" };
  const eligibleUpstreams = state.bots.filter((candidate) => !wouldFormChainCycle(state.bots, bot.id, candidate.id));
  const chainHtml = `
    <div class="insp-section">
      <h4 class="insp-section-title">${t("协作联动（上游触发）")}</h4>
      <div class="pref-row" style="margin-bottom:8px">
        <span class="pref-label">${t("由上游 Bot 完成后自动触发")}</span>
        <label class="switch"><input id="edit-chain-enabled" type="checkbox" ${ct.enabled ? "checked" : ""} /><span class="slider"></span></label>
      </div>
      ${ct.enabled ? `<div class="field" style="margin-bottom:8px">
           <label>${t("上游 Bot")}</label>
           <select id="edit-chain-upstream">
             <option value="">${state.language === "en-US" ? "Select upstream Bot" : "选择上游 Bot"}</option>
             ${eligibleUpstreams.map((b) => `<option value="${esc(b.id)}" ${b.id === ct.upstream_bot_id ? "selected" : ""}>${esc(b.name)}</option>`).join("")}
           </select>
         </div>
         <div class="field" style="margin:0">
           <label>${t("触发条件")}</label>
           <select id="edit-chain-when">
             <option value="on_attention" ${ct.when === "on_attention" || !ct.when ? "selected" : ""}>${t("有异常或需关注时（推荐）")}</option>
             <option value="on_findings" ${ct.when === "on_findings" ? "selected" : ""}>${t("有新发现或状态变动时")}</option>
             <option value="on_failure" ${ct.when === "on_failure" ? "selected" : ""}>${t("仅上游失败或部分异常时")}</option>
             <option value="always" ${ct.when === "always" ? "selected" : ""}>${t("上游每次完成后")}</option>
           </select>
         </div>` : ""}
    </div>
  `;

  const mem = state.botMemoryCache[bot.id];
  const memoryHtml = hasAgentSource ? `
    <div class="insp-section">
      <h4 class="insp-section-title">${t("跨次记忆与增量对比")}</h4>
      <div class="pref-row" style="margin-bottom:6px">
        <span class="pref-label">${t("启用跨次记忆与增量对比")}</span>
        <label class="switch"><input id="edit-memory-enabled" type="checkbox" ${c.memory_enabled !== false ? "checked" : ""} /><span class="slider"></span></label>
      </div>
      <div class="pref-row" style="margin-bottom:8px">
        <span class="pref-label">${t("无新增变化时静默通知")}</span>
        <label class="switch"><input id="edit-quiet-unchanged" type="checkbox" ${c.quiet_when_unchanged !== false ? "checked" : ""} /><span class="slider"></span></label>
      </div>
      ${mem && mem.summary_md.trim()
        ? `<details class="task-details" style="margin-top:6px">
             <summary style="font-size:12px">当前记忆摘要 (${esc(mem.updated_at.slice(5, 16).replace("T", " "))})</summary>
             <pre class="memory-preview-box">${esc(mem.summary_md)}</pre>
             <button id="btn-clear-bot-memory" type="button" class="btn btn-ghost" style="margin-top:6px;height:26px">${t("清空记忆")}</button>
           </details>`
        : `<div class="pref-hint">${state.language === "en-US" ? "No baseline memory yet; saved automatically after the next Agent run." : "暂无历史记忆基线，下次运行成功后自动生成。"}</div>`}
    </div>
  ` : "";

  return `
    <div id="inspector-resize-handle" class="inspector-resize-handle" role="separator" aria-orientation="vertical" aria-label="拖拽调整编辑面板宽度" title="拖拽调整宽度，双击恢复默认"></div>
    <aside class="inspector" data-inspector-bot="${esc(bot.id)}" style="width:${state.inspectorWidth}px">
      <div class="insp-head" style="padding:10px 14px;border-bottom:1px solid var(--hairline);margin-bottom:0">
        <div style="font-weight:600;font-size:var(--fs-sm);white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${t("编辑")} · ${esc(bot.name)}</div>
        <button id="btn-close-inspector" class="icon-btn" title="${esc(t("收起编辑面板", "Close panel"))}">${icon("x", 15)}</button>
      </div>
      <div class="insp-body">
        <div class="insp-section">
          <div class="field"><label for="edit-bot-name">${t("名称")}</label><input id="edit-bot-name" type="text" value="${esc(nameVal)}" /></div>
          <div class="field"><label for="edit-bot-desc">${t("职责说明")}</label><input id="edit-bot-desc" type="text" value="${esc(descVal)}" /></div>
        </div>
        ${sourcesHtml}
        ${hasAgentSource ? botAgentPicker(c, true) : ""}
        <details class="bot-advanced task-details">
          <summary>${t("高级设置")}</summary>
          ${chainHtml}
          ${memoryHtml}
          ${spec.sources.some(s => s.adapter==="agent" || (s.adapter==="cli" && typeof s.params.script_command==="string")) ? executionFields(c) : ""}
          <div class="insp-section">
            <h4 class="insp-section-title">${t("头像")}</h4>
            ${renderAvatarPicker(selectedAvatar, "data-edit-avatar")}
          </div>
          ${hasAgentSource ? "" : botAgentPicker(c, false)}
          ${legacy || hasAgentSource ? "" : judgeHtml}
          ${renderBotDeliverySection({ legacy, route, config: c, targets: state.settings?.delivery_targets ?? [] })}
        </details>
      </div>
      <div class="insp-footer">
        <button type="button" class="btn btn-ghost" id="discard-draft" ${edits.has(bot.id) ? "" : "hidden"}>${t("放弃草稿", "Discard draft")}</button>
        <div id="bot-edit-error" class="sev-crit" role="status"></div>
        <button id="btn-save-bot" class="btn btn-primary">${t("保存配置")}</button>
      </div>
    </aside>
  `;
}

export function renderBotAgentPicker(): void {
  const section = document.getElementById("bot-agent-picker");
  const bot = activeBot();
  if (!section || !bot) return;
  closeAnySelect();
  const draft = state.editDraft?.botId === bot.id ? state.editDraft : null;
  section.outerHTML = botAgentPicker(draft?.config ?? bot.config, botUsesAgent(bot, draft?.spec ?? specOf(bot)));
  const updated = document.getElementById("bot-agent-picker");
  if (updated) enhanceSelectsIn(updated);
  bindBotAgentPicker();
}

export function bindBotAgentPicker(): void {
  const storeSelection = () => {
    const bot = activeBot();
    if (!bot) return;
    const draft = state.editDraft ?? initEditDraft(bot);
    const config = draft.config ?? bot.config;
    draft.config = { ...config, ...collectBotAgentRuntime(config) };
    state.editDraft = draft;
  };
  document.getElementById("bot-agent-cli")?.addEventListener("change", () => {
    storeSelection();
    renderBotAgentPicker();
    document.querySelector<HTMLButtonElement>("#bot-agent-picker .dd-trigger")?.focus();
  });
  document.getElementById("bot-agent-model")?.addEventListener("change", storeSelection);
  document.querySelectorAll("#bot-agent-picker [data-refresh-agent-clis]").forEach((button) => button.addEventListener("click", refreshAgentClis));
}

registerAgentPickerRefresher(renderBotAgentPicker);

export function bindInspectorEvents(bot: BotRecord): void {
  bindBotAgentPicker();
  const discard = document.getElementById("discard-draft")!;
  const remember = () => {
    try {
      rememberEdits(bot);
      discard.hidden = false;
    } catch (err) { showEditError(String(err)); }
  };
  const panel = document.querySelector(".inspector")!;
  panel.addEventListener("input", remember);
  panel.addEventListener("change", remember);
  discard.onclick = () => {
    edits.delete(bot.id);
    state.editDraft = initEditDraft(bot);
    state.inspectorCollapsed = true;
    requestRender();
    state.inspectorCollapsed = false;
    requestRender();
  };
  document.getElementById("btn-close-inspector")?.addEventListener("click", () => {
    state.inspectorCollapsed = true;
    state.editDraft = null;
    requestRender();
  });

  const showEditError = (message: string) => {
    const error = document.getElementById("bot-edit-error");
    if (error) error.textContent = message;
  };
  const clearEditError = () => {
    const error = document.getElementById("bot-edit-error");
    if (error && error.textContent) error.textContent = "";
  };
  const editDraftSpec = (update: (spec: BotSpec) => void, expand?: () => void) => {
    syncEditDraftFromDom(bot);
    try {
      const spec = collectSpec(bot);
      update(spec);
      state.editDraft!.spec = spec;
      state.editDraft!.config = collectConnectorsConfig(bot);
      expand?.();
      edits.set(bot.id, structuredClone(state.editDraft!));
      clearEditError();
      requestRender();
    } catch (err) {
      showEditError(String(err));
    }
  };
  document.querySelectorAll(".source-adapter").forEach((select) => select.addEventListener("change", () => editDraftSpec(() => {})));
  document.querySelectorAll<HTMLButtonElement>("[data-add-step]").forEach((button) => {
    button.addEventListener("click", () => editDraftSpec((spec) => {
      const steps = spec.sources[Number(button.dataset.addStep)].params.steps as CliTaskStep[];
      steps.push({ tool_id: "", args: [], timeout_seconds: null, accept_nonzero: false });
    }));
  });
  document.querySelectorAll<HTMLButtonElement>("[data-delete-step]").forEach((button) => {
    button.addEventListener("click", () => editDraftSpec((spec) => {
      const [source, step] = button.dataset.deleteStep!.split(":").map(Number);
      (spec.sources[source].params.steps as CliTaskStep[]).splice(step, 1);
    }));
  });
  document.querySelectorAll<HTMLButtonElement>("[data-edit-avatar]").forEach((button) => {
    button.addEventListener("click", () => editDraftSpec(() => {}, () => { state.editDraft!.avatar = button.dataset.editAvatar!; }));
  });
  document.getElementById("edit-chain-enabled")?.addEventListener("change", () => editDraftSpec(() => {}));
  document.getElementById("route-mode")?.addEventListener("change", () => editDraftSpec(() => {}));
  document.getElementById("btn-clear-bot-memory")?.addEventListener("click", async () => {
    await api.clearBotMemory(bot.id);
    state.botMemoryCache[bot.id] = null;
    notify("已清空该 Bot 的历史记忆");
    requestRender();
  });
  document.getElementById("btn-add-bot-target")?.addEventListener("click", () => {
    const list = document.getElementById("bot-delivery-targets");
    if (!list) return;
    list.insertAdjacentHTML("beforeend", renderBotDeliveryTargetRow("", state.settings?.delivery_targets ?? [], true));
    const added = list.lastElementChild as HTMLElement | null;
    if (added) enhanceSelectsIn(added);
  });
  document.getElementById("bot-delivery-targets")?.addEventListener("click", (ev) => {
    const delBtn = (ev.target as HTMLElement).closest<HTMLElement>("[data-del-bot-target]");
    if (!delBtn) return;
    const list = document.getElementById("bot-delivery-targets");
    delBtn.closest(".bot-delivery-target-row")?.remove();
    if (list && list.querySelectorAll(".bot-delivery-target-row").length === 0) {
      list.innerHTML = renderBotDeliveryTargetRow("", state.settings?.delivery_targets ?? [], false);
      enhanceSelectsIn(list);
    }
  });
  document.getElementById("btn-goto-delivery-settings")?.addEventListener("click", () => {
    state.center = { kind: "settings" };
    requestRender();
    requestAnimationFrame(() => {
      document.getElementById("delivery-channels-root")?.scrollIntoView({ behavior: "smooth", block: "start" });
    });
  });

  const resizeHandle = document.getElementById("inspector-resize-handle");
  resizeHandle?.addEventListener("mousedown", (ev) => {
    ev.preventDefault();
    const inspectorEl = document.querySelector<HTMLElement>(".inspector");
    if (!inspectorEl) return;
    const startX = ev.clientX;
    const startW = inspectorEl.getBoundingClientRect().width;
    const railW = document.querySelector<HTMLElement>(".rail")?.getBoundingClientRect().width ?? 256;
    const minW = 280;
    const maxW = Math.max(320, Math.min(680, window.innerWidth - railW - 360));
    document.body.classList.add("is-col-resizing");
    resizeHandle.classList.add("dragging");
    const onMove = (moveEv: MouseEvent) => {
      const nextW = Math.round(Math.min(maxW, Math.max(minW, startW + (startX - moveEv.clientX))));
      state.inspectorWidth = nextW;
      inspectorEl.style.width = `${nextW}px`;
    };
    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      document.body.classList.remove("is-col-resizing");
      resizeHandle.classList.remove("dragging");
      localStorage.setItem("faro_inspector_width", String(state.inspectorWidth));
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  });
  resizeHandle?.addEventListener("dblclick", () => {
    state.inspectorWidth = 344;
    const inspectorEl = document.querySelector<HTMLElement>(".inspector");
    if (inspectorEl) inspectorEl.style.width = "344px";
    localStorage.setItem("faro_inspector_width", "344");
  });
  document.getElementById("btn-save-bot")?.addEventListener("click", async () => {
    syncEditDraftFromDom(bot);
    const name = (document.getElementById("edit-bot-name") as HTMLInputElement)?.value.trim();
    const desc = (document.getElementById("edit-bot-desc") as HTMLInputElement)?.value.trim() ?? "";
    if (!name) {
      showEditError("Bot 名称不能为空");
      return;
    }
    clearEditError();
    try {
      const nextCfg = collectConnectorsConfig(bot);
      nextCfg.execution = collectExecution(nextCfg,true);
      const nextSpec = collectSpec(bot, { dropBlankCustom: true });
      const legacySource = nextSpec.sources.find((source) => source.adapter === "legacy");
      if (legacySource) nextCfg.params = legacySource.params;
      const res = await api.updateBot({
        id: bot.id,
        name,
        description: desc,
        botType: normalizeBotType(bot.bot_type),
        enabled: bot.enabled,
        config: nextCfg,
        spec: nextSpec,
      });
      state.bots = res.bots;
      edits.delete(bot.id);
      discard.hidden = true;
      state.editDraft = null;
      state.cfgNotifyExpanded = null;
      notify("已保存 Bot 配置");
      requestRender();
    } catch (err) {
      showEditError(`保存失败：${err}`);
    }
  });
  document.getElementById("btn-add-source")?.addEventListener("click", () => {
    editDraftSpec((spec) => spec.sources.push({
      id: `src_${crypto.randomUUID()}`, adapter: "http-probe", target: "", enabled: true, every_seconds: 300, window_seconds: 3600, auth_ref: "", params: {},
    }));
  });
  document.querySelectorAll<HTMLButtonElement>("[data-del-source]").forEach((btn) => {
    btn.addEventListener("click", () => editDraftSpec((spec) => spec.sources.splice(Number(btn.dataset.delSource), 1)));
  });
  document.getElementById("btn-add-pred")?.addEventListener("click", () => {
    editDraftSpec((spec) => {
      const firstKey = spec.sources.flatMap((s) => ADAPTER_METRICS[s.adapter] ?? [])[0]?.key ?? "failed";
      spec.judge.predicates.push({ metric: firstKey, op: "gt", value: 0, severity: "high", require_windows: 1, title_template: "" });
    });
  });
  document.querySelectorAll(".pred-metric-select, .pred-op").forEach((el) => {
    el.addEventListener("change", () => editDraftSpec(() => {}));
  });
  document.querySelectorAll<HTMLButtonElement>("[data-del-pred]").forEach((btn) => {
    btn.addEventListener("click", () => editDraftSpec((spec) => spec.judge.predicates.splice(Number(btn.dataset.delPred), 1)));
  });
}
