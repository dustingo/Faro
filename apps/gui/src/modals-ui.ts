import { collectExecution, executionFields } from "./execution-ui";
import { modelName, pickModel, rememberModel } from "./model-picker";
import { edits } from "./inspector-collect";
import { api, specOf, emptySpec, type BotConfig, type BotRecord } from "./api";
import {
  launchDockedPty,
  openBotSchedule,
  ensureAgentClisLoaded,
  refreshAgentClis,
  registerAgentPickerRefresher,
} from "./actions";
import { esc, parseArgumentsText, renderArgumentsTextarea } from "./bot-fields";
import { t } from "./i18n";
import { BOT_AVATARS, icon } from "./icons";
import { localModelFields, readLocalModel } from "./inspector-collect";
import { closeAnySelect, enhanceSelectsIn } from "./select";
import {
  DAILY_WEEKDAYS,
  botScheduleLabel,
  notify,
  requestRender,
  state,
  type CreateDraft,
} from "./state";
import { disposeTerminal } from "./terminal";

const taskDrafts=new Map<string, CreateDraft>();

export function editTask(bot:BotRecord,advanced:()=>void) {
  const spec=specOf(bot);
  const source=spec.sources[0];
  const ai=source?.adapter==="agent" && !source.params.bridge_script;
  const script=source?.adapter==="cli" && typeof source.params.script_command==="string";
  if(spec.sources.length!==1 || (!ai && !script) || edits.has(bot.id) ||
    (ai && !bot.config.agent_runtime && bot.config.inherit_agent_runtime!==false)) return advanced();
  ensureAgentClisLoaded();
  state.inspectorCollapsed=true;
  const params=source.params;
  state.createDraft=structuredClone(taskDrafts.get(bot.id) ?? {
    editing:bot.id, mode:ai?"ai":"script", name:bot.name,
    command:String(params.script_command??""), args:Array.isArray(params.script_args)?params.script_args.join("\n"):"",
    instruction:String(params.instruction??""),runtime:bot.config.agent_runtime??null,
    daily:false,time:"09:00",pending:false,error:"",execution:bot.config.execution,
    originalParams:params,
  });
  requestRender();
}

function closeTask(){
  const d=state.createDraft;
  if(!d || d.pending)return;
  syncCreateDraftFromDom();
  if(d.editing){
    const existing=state.bots.find(b=>b.id===d.editing);
    const params=existing && specOf(existing).sources[0]?.params;
    const dirty=!existing || d.name!==existing.name || d.instruction!==(params?.instruction??"")
      || d.command!==(params?.script_command??"") || d.args!==(Array.isArray(params?.script_args)?params.script_args.join("\n"):"")
      || JSON.stringify(d.execution)!==JSON.stringify(existing.config.execution) || d.runtime?.cli_id!==existing.config.agent_runtime?.cli_id
      || d.runtime?.model!==existing.config.agent_runtime?.model;
    if(dirty)taskDrafts.set(d.editing,{...d,error:""});
    else taskDrafts.delete(d.editing);
  }
  state.createDraft=null;
  requestRender();
}

export function renderCreateBotModal(): string {
  const d = state.createDraft;
  if (!d) return "";
  return `<div class="sheet-backdrop">
    <div class="sheet task-sheet" role="dialog" aria-labelledby="create-bot-title" aria-modal="true">
      <div class="sheet-header">
        <h2 class="sheet-title" id="create-bot-title">${d.editing ? t("编辑 Bot") : t("新建 Bot")}</h2>
        <button id="btn-cancel-create-bot" class="icon-btn" aria-label="${esc(t("关闭"))}" ${d.pending ? "disabled" : ""}>${icon("x", 16)}</button>
      </div>
      <div class="sheet-body task-sheet-body">
        <fieldset class="task-fields" ${d.pending ? "disabled" : ""}>
          <div class="mode-strip" role="group" aria-label="${esc(t("任务类型"))}" ${d.editing ? "hidden" : ""}>
            ${(["ai", "script"] as const).map((mode, i) => `
              <button type="button" data-task-mode="${mode}" aria-pressed="${d.mode === mode}">
                ${d.mode === mode ? '<span class="mode-thumb"></span>' : ""}
                ${icon((["spark", "activity"] as const)[i], 16)}${i === 0 ? t("AI 任务") : t("脚本任务")}
              </button>`).join("")}
          </div>
          <div class="field"><label for="new-bot-name">${t("名称")}</label>
            <input id="new-bot-name" type="text" value="${esc(d.name)}" placeholder="${esc(d.mode === "script" ? t("例如 备份检查", "e.g. Backup check") : t("例如 每日早报", "e.g. Daily briefing"))}" /></div>
          ${d.mode === "ai" ? `<div class="field">
            <label for="new-bot-instruction">${t("任务指令")}</label>
            <textarea id="new-bot-instruction" rows="4" placeholder="${esc(t("希望 AI 每次运行时做什么？", "What should the AI do on each run?"))}">\n${esc(d.instruction)}</textarea>
          </div><div id="create-agent-picker">${localModelFields("create-agent", d.runtime)}</div>`
            : `<div class="field">
            <label for="new-bot-command">${t("命令或可执行脚本")}</label>
            ${!d.editing && navigator.userAgent.includes("Mac") ? `<button type="button" class="btn btn-ghost" id="try-echo">${t("填入本机示例 · 仅输出文字", "Fill local example · text only")}</button>` : ""}
            <input id="new-bot-command" type="text" value="${esc(d.command)}" placeholder="/path/to/check-backup.sh" />
          </div>
          <div class="field">
            <label for="new-bot-args">${t("参数（可选，每行一个）")}</label>
            ${renderArgumentsTextarea("new-bot-args", d.args, "", 2)}
          </div>`}
          ${d.editing ? `<div class="field"><label>${t("运行时间")}</label>
            <button class="dd-trigger" type="button" id="edit-task-schedule">${esc(botScheduleLabel(d.editing))} ${icon("chevronRight", 16)}</button></div>` :
           `<div class="task-schedule">
            <div class="field"><label for="new-bot-schedule">${t("运行方式")}</label>
              <select id="new-bot-schedule">
                <option value="manual" ${d.daily || d.customSchedule ? "" : "selected"}>${t("手动运行")}</option>
                <option value="daily" ${d.daily ? "selected" : ""}>${t("每天定时")}</option>
                <option value="custom" ${d.customSchedule ? "selected" : ""}>${t("创建后设置其他计划…", "Configure other schedule after creating…")}</option>
              </select>
            </div>
            ${d.daily ? `<div class="field"><label for="new-bot-time">${t("时间（北京时间）")}</label>
              <input id="new-bot-time" type="time" value="${esc(d.time)}" /></div>` : ""}
          </div>`}
          <details class="task-details create-advanced" ${d.advanced ? "open" : ""}>
            <summary>${t("高级设置")}</summary>${executionFields({ execution: d.execution } as BotConfig)}</details>
        </fieldset>
      </div>
      ${d.error ? `<div class="task-error-bar"><p class="task-error" role="alert">${esc(d.error)}</p></div>` : `<p class="task-error" role="alert" hidden></p>`}
      <div class="sheet-footer">
        ${d.editing ? `<button type="button" id="discard-task" class="btn btn-ghost task-alt">${t("放弃草稿", "Discard draft")}</button>` : ""}
        <button id="btn-cancel-create-bot-2" class="btn btn-ghost" ${d.pending ? "disabled" : ""}>${t("取消")}</button>
        <button id="btn-confirm-create-bot" class="btn btn-primary" ${d.pending ? "disabled" : ""}>${d.pending ? t("保存中…", "Saving…") : d.editing ? t("保存") : t("创建 Bot")}</button>
      </div>
    </div>
  </div>`;
}

export function renderTerminalDock(): string {
  const d = state.terminalDock;
  if (!d || state.center.kind !== "bot" || state.center.botId !== d.botId ||
    (state.selectedSnapshot ?? state.latestRuns[d.botId])?.id !== d.runId) return "";
  return `
    <div class="terminal-dock-layer" data-terminal-key="${esc(`${d.botId}:${d.runId}`)}">
      <button type="button" class="terminal-dock-backdrop" id="terminal-dock-backdrop" aria-label="${esc(t("关闭 AI 探索终端", "Close AI follow-up terminal"))}"></button>
      <section class="terminal-dock" aria-label="${esc(t("AI 探索终端"))}">
      <div id="terminal-resize-handle" class="terminal-resize-handle" role="separator" aria-orientation="horizontal" title="${esc(t("拖动调整终端高度", "Drag to resize terminal"))}"></div>
      <div class="terminal-dock-head">
        <div class="terminal-dock-left">
          <span id="terminal-status-dot" class="status-dot-sm" aria-hidden="true"></span>
          <button type="button" id="terminal-model-picker" class="btn btn-ghost terminal-model-btn" title="">
            <span id="terminal-runtime-label"></span>${icon("chevronDown", 12)}
          </button>
          <span class="terminal-dock-meta num">${esc(d.runTime)}</span>
          <span id="terminal-status-badge" class="terminal-dock-badge"></span>
        </div>
        <div class="terminal-dock-actions">
          <div class="terminal-layout-toggle" role="group" aria-label="${esc(t("终端布局", "Terminal layout"))}">
            <button id="btn-terminal-compare" class="terminal-layout-btn" type="button">${t("对照", "Compare")}</button>
            <button id="btn-terminal-focus" class="terminal-layout-btn" type="button">${t("专注", "Focus")}</button>
          </div>
          <button id="btn-terminal-restart" class="icon-btn" type="button" title="${esc(t("重新启动"))}" aria-label="${esc(t("重新启动"))}">${icon("refresh", 14)}</button>
          <button id="btn-terminal-close" class="icon-btn" type="button" aria-label="${esc(t("关闭"))}" title="${esc(t("关闭"))}">${icon("x", 15)}</button>
        </div>
      </div>
      <div id="terminal-dock-error" class="terminal-dock-error" hidden></div>
      <div class="terminal-dock-body">
        <div id="terminal-mount" class="terminal-mount"></div>
      </div>
      </section>
    </div>
  `;
}

export function syncTerminalDockUi(): void {
  const dock = state.terminalDock;
  const layer = document.querySelector<HTMLElement>(".terminal-dock-layer");
  const root = document.querySelector<HTMLElement>(".terminal-dock");
  if (!dock || !layer || !root) return;
  root.classList.toggle("is-focus", dock.expanded);
  root.classList.toggle("is-compare", !dock.expanded);
  root.style.setProperty("--terminal-height", `${Math.max(560, dock.height)}px`);
  const statusDot = document.getElementById("terminal-status-dot");
  statusDot?.classList.toggle("ok", dock.status === "running");
  statusDot?.classList.toggle("failed", dock.status === "error");
  statusDot?.classList.toggle("running", dock.status === "starting");
  const badge = document.getElementById("terminal-status-badge");
  if (badge) {
    badge.className = `terminal-dock-badge ${dock.status === "running" && dock.resumed ? "resumed" : dock.status === "error" ? "is-error" : ""}`;
    badge.textContent = dock.status === "starting" ? t("正在启动…") : dock.status === "exited" ? t("已退出") : dock.status === "error" ? t("失败") : dock.resumed === true ? t("已衔接原会话") : dock.resumed === false ? t("已载入上下文") : t("运行中");
  }
  const runtimeLabel = modelName({ cli_id: dock.cliId, model: dock.model });
  const runtimeButton = document.getElementById("terminal-model-picker");
  runtimeButton?.setAttribute("title", runtimeLabel);
  const runtimeText = document.getElementById("terminal-runtime-label");
  if (runtimeText) runtimeText.textContent = runtimeLabel;
  const error = document.getElementById("terminal-dock-error");
  if (error) {
    error.hidden = !dock.error;
    error.textContent = dock.error;
  }
  for (const [id, active] of [["btn-terminal-compare", !dock.expanded], ["btn-terminal-focus", dock.expanded]] as const) {
    const button = document.getElementById(id);
    button?.classList.toggle("active", active);
    button?.setAttribute("aria-pressed", String(active));
  }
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
          <button id="btn-confirm-cancel" class="btn btn-ghost">${t("取消")}</button>
          <button id="btn-confirm-ok" class="btn ${d.danger === false ? "btn-primary" : "btn-danger"}">${esc(d.confirmLabel)}</button>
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
    if (document.querySelector("dialog[open]") || ev.key !== "Escape" || ev.isComposing || ev.defaultPrevented) return;
    if (state.contextMenu) state.contextMenu = null;
    else if (state.confirmDialog) state.confirmDialog = null;
    else if (state.scheduleModal) state.scheduleModal = null;
    else if (state.createDraft) return closeTask();
    else if (state.center.kind === "settings") state.center = { kind: "inbox" };
    else if (state.terminalDock) {
      disposeTerminal();
      state.terminalDock = null;
    }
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
  d.time = value("time") ?? d.time;
  d.advanced=document.querySelector<HTMLDetailsElement>(".create-advanced")?.open ?? false;
  d.execution=collectExecution({execution:d.execution} as BotConfig);
  const runtime = readLocalModel("create-agent");
  if (runtime !== undefined) d.runtime = runtime;
}

async function createBotFromDraft(): Promise<void> {
  const d = state.createDraft;
  if (!d || d.pending) return;
  syncCreateDraftFromDom();
  const name = d.name.trim();
  const [hour, minute] = d.time.split(":").map(Number);
  d.error = !name ? t("请填写 Bot 名称")
    : d.mode === "ai" && !d.instruction.trim() ? t("请填写任务指令")
    : d.mode === "ai" && !d.runtime ? t("请选择本机 CLI 和模型")
    : d.mode === "script" && !d.command.trim() ? t("请填写命令或脚本路径")
    : d.daily && !/^([01]\d|2[0-3]):[0-5]\d$/.test(d.time) ? t("请填写有效的运行时间") : "";
  if (d.error) {
    requestRender();
    return;
  }

  try { d.execution=collectExecution({execution:d.execution} as BotConfig,true); }
  catch(err){ d.error=String(err); requestRender(); return; }
  if(d.editing) {
    const old=state.bots.find(b=>b.id===d.editing);
    if(!old) {notify("Bot 已不存在");return;}
    const spec=structuredClone(specOf(old));
    const source=spec.sources[0];
    if(!source || JSON.stringify(source.params)!==JSON.stringify(d.originalParams)){
      d.error="任务配置已变化，请放弃旧草稿并重新编辑";requestRender();return;
    }
    const config={...old.config,execution:d.execution};
    if(d.mode==="ai"){
      source.params.instruction=d.instruction.trim();
      config.agent_runtime=d.runtime;
      config.inherit_agent_runtime=false;
      config.agent_runtime_id="";
    } else {
      source.params.script_command = d.command.trim();
      const origText = Array.isArray(d.originalParams?.script_args)
        ? (d.originalParams.script_args as string[]).join("\n")
        : "";
      source.params.script_args = parseArgumentsText(d.args, d.originalParams?.script_args, origText);
    }
    d.pending=true;
    requestRender();
    try{
      const res=await api.updateBot({id:old.id,name,description:old.description,botType:old.bot_type,enabled:old.enabled,config,spec});
      state.bots=res.bots;
      if (state.center.kind!=="bot" || state.center.botId!==old.id){
        state.center={kind:"bot",botId:old.id};
        state.selectedSnapshot=null;
      }
      taskDrafts.delete(old.id);
      state.createDraft=null;
      if(d.mode==="ai" && d.runtime)rememberModel(d.runtime);
      notify("已保存 Bot");requestRender();
    } catch(err){d.pending=false;d.error=String(err);requestRender();}
    return;
  }

  const ai = d.mode === "ai";
  const config: BotConfig = {
    execution:d.execution,
    params: ai ? {instruction:""} : {script_command:"", script_args:[], max_output_chars:20000, stop_on_failure:true},
    avatar: BOT_AVATARS[0].id,
    llm_enabled: ai,
    llm_base_url: state.settings?.llm_base_url ?? "",
    llm_api_key: "",
    llm_model: state.settings?.llm_model ?? "",
    llm_timeout_seconds: 45,
    model_connection_id: "",
    inherit_agent_runtime: false,
    notify_enabled: false,
    notify_channels: ["file"],
    webhook_feishu: "",
    webhook_dingtalk: "",
    webhook_wecom: "",
    webhook_generic: "",
  };
  const spec = emptySpec();
  const adapter = ai ? "agent" : "cli";
  const interval = ai ? 86400 : 3600;
  spec.sources = [{id:adapter,adapter,target:"",enabled:true,every_seconds:interval,window_seconds:interval,auth_ref:"",params:{}}];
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
      id: "", name, description: "", botType: ai ? "agent_task" : "cli_task", enabled: true, config, spec,
    });
    state.bots = result.bots;
    if(d.mode==="ai" && d.runtime)rememberModel(d.runtime);
    state.center = { kind: "bot", botId: result.bot.id };
    state.createDraft = null;
    state.selectedSnapshot = null;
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
        requestRender();
        return;
      }
    }
    if (d.customSchedule) { openBotSchedule(result.bot); return; }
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
    if(runtime && draft.error==="请选择本机 CLI 和模型"){
      draft.error="";
      const error=document.querySelector(".task-error");
      if(error)error.textContent="";
    }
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

export function bindModalEvents(): void {
  bindAuxiliaryModelPicker("create-agent");
  document.querySelector(".task-fields")?.addEventListener("input", syncCreateDraftFromDom);

  for(const id of ["btn-cancel-create-bot","btn-cancel-create-bot-2"])document.getElementById(id)?.addEventListener("click",closeTask);
  document.getElementById("discard-task")?.addEventListener("click",()=>{
    const d=state.createDraft;
    if(!d?.editing || d.pending)return;
    taskDrafts.delete(d.editing);state.createDraft=null;requestRender();
  });
  document.getElementById("edit-task-schedule")?.addEventListener("click",()=>{
    const target=state.bots.find(b=>b.id===state.createDraft?.editing);
    if(!target)return;
    closeTask();openBotSchedule(target);
    if(taskDrafts.has(target.id))notify("已暂存修改，返回编辑 Bot 后可继续保存");
  });
  document.querySelectorAll<HTMLButtonElement>("[data-task-mode]").forEach(button => {
    button.addEventListener("click", () => {
      const draft = state.createDraft;
      const mode = button.dataset.taskMode as CreateDraft["mode"];
      if (!draft || draft.mode === mode) return;
      syncCreateDraftFromDom();
      draft.mode = mode;
      draft.error = "";
      requestRender();
      document.querySelector<HTMLButtonElement>('[data-task-mode][aria-pressed="true"]')?.focus({preventScroll: true});
    });
  });
  document.getElementById("try-echo")?.addEventListener("click",()=>{
    const d=state.createDraft;
    if(!d || d.mode!=="script" || d.editing)return;
    syncCreateDraftFromDom();
    if(d.command || d.args){notify("请先清空命令与参数，再填入示例");return;}
    const fill=(id:string,value:string)=>{
      const input=document.querySelector<HTMLInputElement>("#new-bot-"+id)!;
      input.value=value;
    };
    fill("name",d.name || "第一次运行");
    fill("command","/usr/bin/printf");
    fill("args","Hello from Faro");
    syncCreateDraftFromDom();
  });
  document.getElementById("new-bot-schedule")?.addEventListener("change", (event) => {
    syncCreateDraftFromDom();
    if (!state.createDraft) return;
    state.createDraft.customSchedule = (event.target as HTMLSelectElement).value === "custom";
    state.createDraft.daily = (event.target as HTMLSelectElement).value === "daily";
    requestRender();
    if (state.createDraft.daily) document.getElementById("new-bot-time")?.focus();
  });
  document.getElementById("btn-confirm-create-bot")?.addEventListener("click", createBotFromDraft);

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
}

export function bindMenuEvents(): void {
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
}

export function bindTerminalEvents(): void {
  if (state.terminalDock) {
    const dock = state.terminalDock;
    document.getElementById("terminal-model-picker")?.addEventListener("click", () => {
      pickModel(
        { cli_id: dock.cliId, command: "", model: dock.model },
        (picked) => {
          if (state.terminalDock !== dock) return;
          dock.cliId = picked.cli_id;
          dock.model = picked.model === "default" ? "" : picked.model;
          void launchDockedPty();
        },
        true,
      );
    });
    document.getElementById("btn-terminal-restart")?.addEventListener("click", () => void launchDockedPty());
    document.getElementById("btn-terminal-compare")?.addEventListener("click", () => {
      if (!dock.expanded) return;
      dock.expanded = false;
      requestRender();
    });
    document.getElementById("btn-terminal-focus")?.addEventListener("click", () => {
      if (dock.expanded) return;
      dock.expanded = true;
      requestRender();
    });
    document.getElementById("btn-terminal-close")?.addEventListener("click", () => {
      disposeTerminal();
      state.terminalDock = null;
      requestRender();
      document.getElementById("ask-text")?.focus();
    });
    document.getElementById("terminal-dock-backdrop")?.addEventListener("click", () => {
      disposeTerminal();
      state.terminalDock = null;
      requestRender();
    });
    document.getElementById("terminal-resize-handle")?.addEventListener("mousedown", (ev) => {
      ev.preventDefault();
      const dockEl = document.querySelector<HTMLElement>(".terminal-dock");
      const canvasEl = document.querySelector<HTMLElement>(".canvas");
      if (!dockEl || !canvasEl) return;
      const startY = ev.clientY;
      const startH = dockEl.getBoundingClientRect().height;
      const maxH = Math.max(240, Math.round(canvasEl.getBoundingClientRect().height * 0.78));
      const onMove = (moveEv: MouseEvent) => {
        const nextH = Math.min(maxH, Math.max(160, Math.round(startH + (startY - moveEv.clientY))));
        dock.expanded = nextH > canvasEl.getBoundingClientRect().height * 0.56;
        dock.height = nextH;
        dockEl.style.height = `${nextH}px`;
      };
      const onUp = () => {
        window.removeEventListener("mousemove", onMove);
        window.removeEventListener("mouseup", onUp);
        requestRender();
      };
      window.addEventListener("mousemove", onMove);
      window.addEventListener("mouseup", onUp);
    });
  }
}
