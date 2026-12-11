import {
  ADAPTER_CATALOG,
  api,
  emptySpec,
  specOf,
  type BotConfig,
  type BotRecord,
  type BotSpec,
  type ChainTrigger,
  type CliTaskStep,
} from "./api";
import { refreshAgentClis, registerAgentPickerRefresher } from "./actions";
import { esc, renderSourceFields } from "./bot-fields";
import { wouldFormChainCycle } from "./chain-ui";
import { t } from "./i18n";
import { BOT_AVATARS, icon, renderBotAvatar, resolveAvatarDef } from "./icons";
import {
  botUsesAgent,
  collectBotAgentRuntime,
  collectConnectorsConfig,
  collectSpec,
  initEditDraft,
  localModelFields,
  promptPurposeForBotType,
  syncEditDraftFromDom,
} from "./inspector-collect";
import { closeAnySelect, enhanceSelectsIn } from "./select";
import {
  activeBot,
  helpPanel,
  helpToggle,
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

  const selectedChannels = new Set(c.notify_channels);
  const notifyOn = state.cfgNotifyExpanded ?? c.notify_enabled;
  const hasAgentSource = botUsesAgent(bot, spec);
  const promptPurpose = hasAgentSource ? "agent" : promptPurposeForBotType(normalizeBotType(bot.bot_type));
  const promptProfiles = (state.settings?.prompt_profiles ?? []).filter((p) => p.purpose === promptPurpose);
  const activePromptId = c.prompt_profile_id ?? "";

  const sourcesHtml = `
    <div class="insp-section">
      <div class="source-card-head" style="justify-content:space-between;margin-bottom:8px">
        <h4 class="insp-section-title" style="margin:0">${spec.sources.length === 1 && (hasAgentSource || typeof spec.sources[0].params.script_command === "string") ? "任务" : `数据源 (${spec.sources.length})`}</h4>
        ${legacy && bot.bot_type === "vuln_radar"
          ? `<button id="btn-open-ingest" class="btn btn-ghost">导入 AVD</button>
             <button id="btn-toggle-add-vuln-source" class="btn btn-ghost">${state.showAddVulnSourceForm ? "取消新增" : "新增 RSS 源"}</button>`
          : ""}
        ${legacy ? "" : `<button id="btn-add-source" class="btn btn-ghost">${icon("plus", 12)}<span>添加数据源</span></button>`}
      </div>
      ${legacy && bot.bot_type === "vuln_radar" && state.showAddVulnSourceForm ? `
        <div class="source-card">
          <div class="field"><label for="new-src-id">来源 ID</label><input id="new-src-id" type="text"></div>
          <div class="field"><label for="new-src-name">来源名称</label><input id="new-src-name" type="text"></div>
          <div class="field"><label for="new-src-url">RSS 订阅地址</label><input id="new-src-url" type="url"></div>
          <button id="btn-submit-add-source" class="btn">保存 RSS 来源</button>
        </div>` : ""}
      ${spec.sources.length === 0 ? `<div class="pref-hint">添加数据源后可配置并执行 Bot。</div>` : ""}
      ${spec.sources.map((source, index) => {
        const builtIn = source.adapter === "legacy";
        const kind = builtIn ? normalizeBotType(bot.bot_type) : source.adapter;
        const params = builtIn && !draft?.spec ? bot.config.params : source.params;
        const fields = renderSourceFields(kind, index, params, state.sources, state.tools);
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
            <label class="check-inline"><input type="checkbox" class="source-enabled" ${source.enabled ? "checked" : ""}>启用</label>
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

  const OP_LABELS: Record<string, string> = {
    gt: ">", gte: "≥", lt: "<", lte: "≤", eq: "=", ne: "≠", is_new: "新出现", changed: "有变化", missing: "缺失",
  };
  const SEV_LABELS: Record<string, string> = {
    info: "提示", low: "低", medium: "中", high: "高", critical: "严重",
  };
  const AGG_LABELS: Record<string, string> = {
    last: "最近一次", avg: "平均", max: "最大", p95: "P95", sum: "求和",
  };
  const predsHtml = spec.judge.predicates
    .map(
      (p, i) => `
      <div class="pred-row">
        <input class="pred-metric" data-pred-idx="${i}" type="text" value="${esc(p.metric)}" placeholder="指标" aria-label="指标" />
        <select class="pred-op" data-pred-idx="${i}" aria-label="运算">
          ${["gt", "gte", "lt", "lte", "eq", "ne", "is_new", "changed"]
            .map((op) => `<option value="${op}" ${op === p.op ? "selected" : ""}>${OP_LABELS[op] ?? op}</option>`)
            .join("")}
        </select>
        <input class="pred-value" data-pred-idx="${i}" type="number" step="any" value="${p.value}" aria-label="阈值" />
        <select class="pred-sev" data-pred-idx="${i}" aria-label="级别">
          ${["info", "low", "medium", "high", "critical"]
            .map((v) => `<option value="${v}" ${v === p.severity ? "selected" : ""}>${SEV_LABELS[v] ?? v}</option>`)
            .join("")}
        </select>
        <input class="pred-windows" data-pred-idx="${i}" type="number" min="1" max="10" value="${p.require_windows}" title="连续满足几个检查窗口才报" aria-label="连续窗口数" />
        <button class="icon-btn" data-del-pred="${i}" title="删除">${icon("x", 12)}</button>
      </div>`
    )
    .join("");

  const judgeHtml = `
    <div class="insp-section">
      <div style="display:flex;align-items:center;justify-content:space-between;margin-bottom:8px">
        <h4 class="insp-section-title" style="margin:0">判定规则 ${helpToggle("judge-help")}</h4>
        <button id="btn-add-pred" class="btn btn-ghost" style="height:24px;padding:0 8px">${icon("plus", 12)}<span>规则</span></button>
      </div>
      ${helpPanel("judge-help", "观测到的每个数值都会过一遍这些规则。没有规则时用内置默认：出现 <code>failed</code> 大于 0 就判为「高」。<br />「连续」表示要连续几个检查窗口都满足才上报，用来压掉抖动。")}
      <div class="pred-head">
        <span>指标</span><span>运算</span><span>阈值</span><span>级别</span><span>连续</span><span></span>
      </div>
      ${predsHtml || `<div class="pref-hint">尚未配置规则，使用内置默认：失败即判为「高」。</div>`}
      <div style="display:grid;grid-template-columns:1fr 1fr;gap:8px;margin-top:10px">
        <div class="field" style="margin:0"><label style="font-size:11px">聚合方式</label>
          <select id="judge-agg">
            ${["last", "avg", "max", "p95", "sum"].map((v) => `<option value="${v}" ${v === spec.judge.aggregation ? "selected" : ""}>${AGG_LABELS[v] ?? v}</option>`).join("")}
          </select></div>
        <div class="field" style="margin:0"><label style="font-size:11px">基线对比</label>
          <select id="judge-baseline">
            <option value="none" ${spec.judge.baseline === "none" ? "selected" : ""}>绝对阈值</option>
            <option value="previous_run" ${spec.judge.baseline === "previous_run" ? "selected" : ""}>对比上次运行</option>
            <option value="same_time_last_week" ${spec.judge.baseline === "same_time_last_week" ? "selected" : ""}>对比上周同期</option>
          </select></div>
      </div>
      <div class="field" style="margin-top:8px"><label style="font-size:11px">低置信升级阈值</label>
        ${helpToggle("escalate-help")}
        <input id="judge-escalate" type="number" min="0" max="1" step="0.05" value="${spec.judge.escalate_below}" /></div>
      ${helpPanel("escalate-help", "规则判不出、置信度低于此值的条目交给模型裁决，裁决结果会缓存复用。填 0 表示不升级。")}
    </div>
  `;

  const route = spec.routes[0] ?? emptySpec().routes[0];
  const routesHtml = `
    <div class="insp-section">
      <h4 class="insp-section-title">投递规则 ${helpToggle("route-help")}</h4>
      <div class="field" style="margin:0 0 8px"><label style="font-size:11px">最低级别</label>
        <select id="route-minsv">
          ${["info", "low", "medium", "high", "critical"].map((v) => `<option value="${v}" ${v === route.min_severity ? "selected" : ""}>${SEV_LABELS[v] ?? v}</option>`).join("")}
        </select></div>
      <div class="check-inline-row" style="margin-bottom:8px">
        ${["file", "feishu", "dingtalk", "wecom", "generic"].map(
          (ch) => `<label class="check-inline"><input type="checkbox" class="route-channel" value="${ch}" ${route.channels.includes(ch) ? "checked" : ""} /><span>${ch}</span></label>`
        ).join("")}
      </div>
      ${helpPanel("route-help", "只有达到「最低级别」的结论才会投递。同一问题按指纹去重：内容没变不重发，变了就发。")}
    </div>
  `;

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
    <aside class="inspector" data-inspector-bot="${esc(bot.id)}">
      <div class="insp-head" style="padding:10px 14px;border-bottom:1px solid var(--hairline);margin-bottom:0">
        <div style="font-weight:600;font-size:var(--fs-sm);white-space:nowrap;overflow:hidden;text-overflow:ellipsis">编辑 · ${esc(bot.name)}</div>
        <button id="btn-close-inspector" class="icon-btn" title="收起编辑面板">${icon("x", 15)}</button>
      </div>
      <div class="insp-body">
        <div class="insp-section">
          <div class="field"><label>名称</label><input id="edit-bot-name" type="text" value="${esc(nameVal)}" /></div>
          <div class="field"><label>职责说明</label><input id="edit-bot-desc" type="text" value="${esc(descVal)}" /></div>
        </div>
        ${sourcesHtml}
        ${hasAgentSource ? botAgentPicker(c, true) : ""}
        ${chainHtml}
        ${memoryHtml}
        <details class="bot-advanced task-details">
          <summary>高级设置</summary>
          <div class="insp-section">
            <h4 class="insp-section-title">头像</h4>
            ${renderAvatarPicker(selectedAvatar, "data-edit-avatar")}
          </div>
          ${hasAgentSource ? "" : botAgentPicker(c, false)}
          ${legacy ? "" : judgeHtml}
          ${legacy ? "" : routesHtml}
          <div class="insp-section">
            <h4 class="insp-section-title">健康</h4>
            <div class="field" style="margin:0"><label style="font-size:11px">期望运行周期(秒，0=不检查)</label>
              <input id="health-every" type="number" min="0" value="${spec.health.expected_every_seconds}" /></div>
          </div>
          <div class="insp-section">
            <h4 class="insp-section-title">${hasAgentSource ? "提示词" : "模型"}</h4>
            ${hasAgentSource ? "" : `<div class="pref-hint">此 Bot 使用本机原生 CLI。请在上方「本机模型」中选择 CLI 和模型。</div>`}
            ${promptPurpose ? `<div class="field" style="margin-top:10px">
                 <label>提示词</label>
                 <select id="bot-cfg-prompt">
                   <option value="">跟随类型默认（内置）</option>
                   ${promptProfiles.map((p) => `<option value="${esc(p.id)}" ${p.id === activePromptId ? "selected" : ""}>${esc(p.name || p.id)}</option>`).join("")}
                 </select>
               </div>
               <div class="pref-hint" style="margin-top:6px">${promptProfiles.length === 0 ? "还没有这类提示词。到「全局设置 · 提示词」里加一套，这里才有可选项。" : "提示词正文统一在「全局设置 · 提示词」维护，这里只选用哪一套。"}</div>` : ""}
          </div>
          <div class="insp-section">
            <h4 class="insp-section-title">${legacy ? "通知投递渠道" : "Webhook 设置"}</h4>
            ${legacy ? `<div class="check-inline-row" style="margin-bottom:8px">
              ${["file", "feishu", "dingtalk", "wecom", "generic"].map((ch) => `<label class="check-inline"><input type="checkbox" class="bot-cfg-channel" value="${ch}" ${selectedChannels.has(ch) ? "checked" : ""} /><span>${ch}</span></label>`).join("")}
            </div>` : ""}
            <div class="pref-row">
              <span class="pref-label">开启 Webhook 发送</span>
              <label class="switch"><input id="bot-cfg-notify-enabled" type="checkbox" ${notifyOn ? "checked" : ""} /><span class="slider"></span></label>
            </div>
            ${notifyOn ? `<div class="field"><label>飞书</label><input id="bot-cfg-wh-feishu" type="text" value="${esc(c.webhook_feishu)}" /></div>
               <div class="field"><label>钉钉</label><input id="bot-cfg-wh-dingtalk" type="text" value="${esc(c.webhook_dingtalk)}" /></div>
               <div class="field"><label>企业微信</label><input id="bot-cfg-wh-wecom" type="text" value="${esc(c.webhook_wecom)}" /></div>
               <div class="field"><label>通用</label><input id="bot-cfg-wh-generic" type="text" value="${esc(c.webhook_generic)}" /></div>` : ""}
          </div>
        </details>
      </div>
      <div class="insp-footer">
        <div id="bot-edit-error" class="sev-crit" role="status"></div>
        <button id="btn-save-bot" class="btn btn-primary">保存配置</button>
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
      clearEditError();
      requestRender();
    } catch (err) {
      showEditError(String(err));
    }
  };
  document.getElementById("btn-open-ingest")?.addEventListener("click", () => editDraftSpec(() => {}, () => { state.showIngestModal = true; }));
  document.getElementById("btn-toggle-add-vuln-source")?.addEventListener("click", () => editDraftSpec(() => {}, () => { state.showAddVulnSourceForm = !state.showAddVulnSourceForm; }));
  document.querySelectorAll<HTMLButtonElement>("[data-enable-radar-source]").forEach((button) => {
    button.addEventListener("click", async () => {
      const id = button.dataset.enableRadarSource!;
      try {
        syncEditDraftFromDom(bot);
        const spec = collectSpec(bot);
        const source = spec.sources.find((item) => item.adapter === "legacy")!;
        const existing = Array.isArray(source.params.source_ids) ? source.params.source_ids : [];
        source.params.source_ids = [...new Set([...existing.filter((item) => item !== "__none__"), id])];
        state.editDraft!.spec = spec;
        state.editDraft!.config = collectConnectorsConfig(bot);
        state.sources = await api.toggleSource(id, true);
        requestRender();
      } catch (err) {
        showEditError(`启用失败：${err}`);
      }
    });
  });
  document.getElementById("btn-submit-add-source")?.addEventListener("click", async () => {
    const id = document.querySelector<HTMLInputElement>("#new-src-id")?.value.trim();
    const name = document.querySelector<HTMLInputElement>("#new-src-name")?.value.trim();
    const url = document.querySelector<HTMLInputElement>("#new-src-url");
    if (!id || !name || !url?.value || !url.checkValidity() || !/^https?:\/\//i.test(url.value)) {
      showEditError("请填写来源 ID、名称和有效的 HTTP(S) 订阅地址");
      return;
    }
    if (state.sources.some((source) => source.id === id)) {
      showEditError("已有来源使用此 ID");
      return;
    }
    try {
      syncEditDraftFromDom(bot);
      const spec = collectSpec(bot);
      const params = spec.sources.find((source) => source.adapter === "legacy")!.params;
      const selected = Array.isArray(params.source_ids) ? params.source_ids : [];
      params.source_ids = [...selected.filter((sourceId) => sourceId !== "__none__"), id];
      state.editDraft!.spec = spec;
      state.editDraft!.config = collectConnectorsConfig(bot);
      state.sources = await api.addCustomSource({ id, name, kind: "rss", tier: "T1_5", configJson: JSON.stringify({ url: url.value.trim() }) });
      state.showAddVulnSourceForm = false;
      requestRender();
    } catch (err) {
      showEditError(`添加失败：${err}`);
    }
  });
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
  document.getElementById("btn-clear-bot-memory")?.addEventListener("click", async () => {
    await api.clearBotMemory(bot.id);
    state.botMemoryCache[bot.id] = null;
    notify("已清空该 Bot 的历史记忆");
    requestRender();
  });
  document.getElementById("bot-cfg-notify-enabled")?.addEventListener("change", (ev) => {
    editDraftSpec(() => {}, () => { state.cfgNotifyExpanded = (ev.target as HTMLInputElement).checked; });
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
      const nextSpec = collectSpec(bot);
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
    editDraftSpec((spec) => spec.judge.predicates.push({ metric: "failed", op: "gt", value: 0, severity: "high", require_windows: 1, title_template: "" }));
  });
  document.querySelectorAll<HTMLButtonElement>("[data-del-pred]").forEach((btn) => {
    btn.addEventListener("click", () => editDraftSpec((spec) => spec.judge.predicates.splice(Number(btn.dataset.delPred), 1)));
  });
}
