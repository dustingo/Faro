import { type BotRecord, type BotRunRecord } from "./api";
import { ensureAgentClisLoaded, savedRunSession } from "./actions";
import { esc } from "./bot-fields";
import { t } from "./i18n";
import { icon, type IconName } from "./icons";
import { modelName, pickModel, type FollowUpModel } from "./model-picker";
import { activeBot, currentRunFor, requestRender, state, type TerminalDockState } from "./state";
import { disposeTerminal, focusTerminal, startTerminalSession } from "./terminal";
import { updateRegion } from "./workspace";
import "./follow-up.css";

type Dock = TerminalDockState;
const questions = new Map<number, string>();
const choices = new Map<number, FollowUpModel>();
const recentKey = "faro.lastFollowUp";
const byId = (id: string) => document.getElementById(id)!;
const pane = () => byId("dock");
const workspace = () => pane().parentElement!;
let mounted: Dock | null = null;

function current() {
  const bot = activeBot();
  return bot && currentRunFor(bot);
}

function selected(bot: BotRecord, run: BotRunRecord): FollowUpModel | null {
  const picked = choices.get(run.id);
  if (picked) return picked;
  const prior = savedRunSession(run) ?? bot.config.agent_runtime;
  const profiles = state.settings?.agent_runtimes ?? [];
  if (prior) {
    const matches = profiles.filter(r => r.cli_id === prior.cli_id);
    // 和检查器一致：先认 Bot 自己的共享环境，再退回设置里的默认环境。
    // 两个都匹配不上就留空，交给后端按 CLI 取第一个同名环境。
    const wanted = bot.config.agent_runtime_id || state.settings?.default_agent_runtime_id;
    const profile = (wanted ? matches.find(r => r.id === wanted) : undefined)
      ?? (matches.length === 1 ? matches[0] : undefined);
    return {cli_id: prior.cli_id, model: prior.model, command: "", runtimeId: profile?.id};
  }
  try {
    const last = JSON.parse(localStorage.getItem(recentKey) ?? "null");
    if (typeof last?.cli_id === "string" && typeof last.model === "string" &&
        (!last.runtimeId || profiles.some(r => r.id === last.runtimeId && r.cli_id === last.cli_id))) return last;
  } catch { /* Ignore invalid preferences. */ }
  return null;
}

function label(m: FollowUpModel) {
  const env = state.settings?.agent_runtimes?.find(r=>r.id===m.runtimeId);
  return modelName(m) + (env ? " · " + (env.name || env.id) : "");
}

function confirmChange(title: string, message: string, action: string, apply: () => void) {
  const previous = state.terminalDock;
  state.confirmDialog = {title, message, confirmLabel: action, onConfirm: async () => {
    if (state.terminalDock === previous) apply();
  }};
  requestRender();
}

function send(bot: BotRecord, run: BotRunRecord, model: FollowUpModel, question: string) {
  const begin = () => {
    if (current()?.id !== run.id) return;
    disposeTerminal();
    const dock: Dock = {
      botId: bot.id, botName: bot.name, runId: run.id, runTime: run.finished_at.slice(5,16).replace("T"," "),
      cliId: model.cli_id, model: model.model, runtimeId: model.runtimeId,
      question, layout: "split", hasOutput: false, error: "", sessionId: null, resumed: null, status: "starting",
    };
    state.terminalDock = dock;
    syncFollowUp();
    void launch(dock, question);
  };
  const other = state.terminalDock;
  if (other && (other.status === "starting" || other.status === "running")) {
    confirmChange(t("切换追问会话","Switch sessions"),
      t(`将结束「${other.botName}」${other.runTime} 的追问，并发送新问题。`,
        `End the session for ${other.botName} at ${other.runTime} and send the new question?`),
      t("结束并发送","End and send"), begin);
  } else begin();
}

function composer(bot: BotRecord, run: BotRunRecord) {
  const model = selected(bot, run);
  const name = model ? label(model) : t("选择模型","Choose model");
  const prompt = t("对这次结果继续提问…","Ask about this result…");
  const html = `<form class="ask" data-run="${run.id}">
    <textarea id="ask-text" aria-label="${t("对本次结果提问","Ask about this result")}" placeholder="${prompt}"
      title="${t("问题将作为命令行参数传给本机 CLI，请勿输入密钥","Question is passed as a CLI argument. Avoid secrets.")}" rows="1" maxlength="4000"></textarea>
    <div class="ask-tools">
      <button type="button" class="btn btn-ghost" id="ask-model" aria-haspopup="dialog" title="${esc(name)}">${icon("spark",15)}<span>${esc(name)}</span>${icon("chevronDown",13)}</button>
      <button class="icon-btn ask-send" title="${t("发送问题","Send question")}" aria-label="${t("发送问题","Send question")}">${icon("arrowUp",19)}</button>
    </div>
  </form>`;
  if (!updateRegion("composer",html)) return;
  const box = byId("ask-text") as HTMLTextAreaElement;
  const form = box.form!;
  const picker = byId("ask-model");
  const submit = form.querySelector<HTMLButtonElement>(".ask-send")!;
  box.value = questions.get(run.id) ?? "";
  function size() {
    box.style.height = "auto";
    box.style.height = Math.min(128, box.scrollHeight) + "px";
    submit.disabled = !box.value.trim();
  }
  size();
  box.onfocus = ensureAgentClisLoaded;
  box.oninput = () => { questions.set(run.id, box.value); size(); };
  function choose(question?: string) {
    pickModel(model, m => {
      if (!form.isConnected || current()?.id !== run.id) return;
      choices.set(run.id, m);
      if (question) send(bot, run, m, question);
      else {
        composer(bot, run);
        byId("ask-text").focus();
      }
    }, picker, !!question);
  }
  picker.onclick = () => choose();
  box.onkeydown = ev => {
    if (ev.key === "Enter" && !ev.shiftKey && !ev.isComposing && ev.keyCode !== 229) {
      ev.preventDefault();
      form.requestSubmit();
    }
  };
  form.onsubmit = ev => {
    ev.preventDefault();
    const question = box.value.trim();
    if (!question) return box.focus();
    if (!model) return choose(question);
    send(bot,run,model,question);
  };
}

function runtime(d: Dock): FollowUpModel {
  return {cli_id: d.cliId, model: d.model, runtimeId: d.runtimeId, command: ""};
}

async function launch(d: Dock, question?: string) {
  d.status = "starting";
  d.sessionId = null;
  d.hasOutput = false;
  d.resumed = null;
  d.error = "";
  const refresh = () => { if (state.terminalDock === d) updateStatus(d); };
  refresh();
  try {
    const payload = await startTerminalSession({
      mountEl: byId("terminal-mount"), theme: state.theme, botId: d.botId, runId: d.runId,
      cliId: d.cliId, model: d.model, runtimeId: d.runtimeId, question,
      onFirstOutput: () => { d.hasOutput = true; refresh(); },
      onHint: message => { d.error = message; refresh(); },
      onExit: () => {
        d.status = "exited";
        d.sessionId = null;
        refresh();
        window.setTimeout(() => {
          if (state.terminalDock === d && d.status === "exited" && (d.layout === "fold" || current()?.id !== d.runId)) {
            disposeTerminal();
            state.terminalDock = null;
            syncFollowUp();
          }
        }, 60_000);
      },
    });
    if (!payload || state.terminalDock !== d) return;
    if (d.status === "starting") {
      d.status = "running";
      d.sessionId = payload.session_id;
      d.resumed = payload.resumed;
    }
    questions.delete(d.runId);
    choices.set(d.runId, runtime(d));
    try { localStorage.setItem(recentKey,JSON.stringify(runtime(d))); } catch { /* Session remains usable. */ }
  } catch (e) {
    d.status = "error";
    d.error = String(e);
  }
  refresh();
}

function status(d: Dock) {
  if (d.status==="error") return t("启动失败","Launch failed");
  if (d.status==="exited") return t("已退出","Exited");
  if (d.status==="starting") return t("正在启动终端…","Starting terminal…");
  if (!d.hasOutput) return t("等待 CLI 输出…","Waiting for CLI output…");
  return d.resumed ? t("已衔接原会话","Resumed") : t("运行中","Running");
}

function updateStatus(d: Dock) {
  if (mounted !== d) return;
  const name = label(runtime(d));
  const root = pane();
  root.dataset.status = d.status;
  byId("terminal-model-picker").title = name;
  byId("terminal-runtime-label").textContent = name;
  byId("terminal-status").textContent = status(d);
  byId("terminal-error").hidden = !d.error;
  byId("terminal-error").textContent = d.error;
  byId("terminal-edit").hidden = d.status !== "error" && d.status !== "exited" && !d.error;
  byId("terminal-restart").toggleAttribute("disabled",d.status === "starting" || d.status === "error");
  byId("terminal-model-picker").toggleAttribute("disabled",d.status==="starting");
  byId("terminal-wait").hidden = d.hasOutput || d.status === "exited" || d.status === "error";
  byId("terminal-wait").textContent = status(d);
  byId("terminal-mount").style.opacity = d.hasOutput || d.status==="exited" ? "1" : "0";
  const folded = document.getElementById("folded-status");
  if (folded) folded.textContent = status(d);
}

function tool(id: string, symbol: IconName, title: string) {
  return `<button type="button" class="icon-btn" id="terminal-${id}" aria-label="${esc(title)}" title="${esc(title)}">${icon(symbol,16)}</button>`;
}

function bindSplitter(handle: HTMLElement) {
  const host = workspace();
  const horizontal = () => getComputedStyle(host).flexDirection === "column";
  const clamp = (pct:number, rows:boolean) => rows ? Math.min(48,Math.max(20,pct)) : Math.min(57,Math.max(30,pct));
  const apply = (pct:number, rows:boolean) => {
    host.style.setProperty(rows ? "--report-h" : "--report-w", clamp(pct, rows)+"%");
    handle.setAttribute("aria-valuenow",String(Math.round(clamp(pct, rows))));
  };
  const measure = () => {
    const rows = horizontal();
    const rect = host.getBoundingClientRect();
    const start = rows ? rect.top : rect.left;
    const size = rows ? rect.height : rect.width;
    const report = byId("content");
    return {rows, start, size, pct: 100 * (rows ? report.offsetHeight : report.offsetWidth) / size};
  };
  handle.onfocus = () => {
    const {rows,pct} = measure();
    handle.setAttribute("aria-orientation",rows?"horizontal":"vertical");
    handle.setAttribute("aria-valuenow",String(Math.round(pct)));
  };
  handle.onkeydown = ev => {
    const {rows,pct} = measure();
    const keys = rows ? ["ArrowUp","ArrowDown"] : ["ArrowLeft","ArrowRight"];
    if (!keys.includes(ev.key)) return;
    ev.preventDefault();
    apply(pct + (ev.key===keys[0]?-2:2), rows);
  };
  handle.ondblclick = () => apply(horizontal()?34:40,horizontal());
  handle.onpointerdown = ev => {
    if (!ev.isPrimary || ev.button!==0) return;
    ev.preventDefault();
    const {rows, start, size, pct} = measure();
    const next = (move:PointerEvent) => clamp(((rows?move.clientY:move.clientX)-start)*100/size,rows);
    handle.setPointerCapture(ev.pointerId);
    handle.classList.add("dragging");
    handle.onpointermove = move => {
      handle.style.transform = `translate${rows?"Y":"X"}(${(next(move)-pct)*size/100}px)`;
    };
    handle.onpointerup = end => apply(next(end),rows);
    handle.onlostpointercapture = () => {
      handle.classList.remove("dragging");
      handle.style.transform = "";
      handle.onpointermove = handle.onpointerup = handle.onlostpointercapture = null;
    };
  };
}

function mount(d: Dock) {
  mounted = d;
  pane().innerHTML = `<div class="splitter" role="separator" tabindex="0" aria-label="${t("调整追问区域","Resize follow-up")}"></div>
    <header class="follow-head">
      <div class="follow-title">${icon("spark",16)}${t("AI 追问","Follow-up")}</div>
      <span id="terminal-status" role="status"></span>
      <div class="follow-meta"><button id="terminal-model-picker" aria-haspopup="dialog"><span id="terminal-runtime-label"></span>${icon("chevronDown",13)}</button>
        <time>${esc(d.runTime)}</time></div>
      <div class="follow-tools">
        ${tool("focus","maximize",t("专注","Focus"))}
        ${tool("compare","panelRight",t("对照","Compare"))}
        ${tool("fold","minus",t("收起，保留会话","Collapse and keep session"))}
        ${tool("restart","refresh",t("重新启动，不重发问题","Restart without resending"))}
        ${tool("end","square",t("结束会话","End session"))}
      </div>
    </header>
    <div class="follow-question">${esc(d.question)}</div>
    <div id="terminal-error" role="alert" hidden></div>
    <button class="btn" id="terminal-edit" hidden>${t("返回编辑问题","Edit question")}</button>
    <div class="follow-body"><div id="terminal-wait"></div><div id="terminal-mount"></div></div>`;
  bindSplitter(pane().querySelector<HTMLElement>(".splitter")!);
  function change(layout: Dock["layout"]) {
    if (layout === "fold" && (d.status === "exited" || d.status === "error")) {
      end(d.status === "error");
      return;
    }
    d.layout = layout;
    syncFollowUp();
    if (layout==="fold") byId("resume-terminal").focus({preventScroll:true});
    else focusTerminal();
  }
  function end(edit = false) {
    disposeTerminal();
    if (edit) questions.set(d.runId,d.question);
    else questions.delete(d.runId);
    state.terminalDock = null;
    syncFollowUp();
    document.getElementById("ask-text")?.focus({preventScroll:true});
  }
  const withConfirmation = (action: string, fn:()=>void) => {
    if (d.status==="exited" || d.status==="error") return fn();
    confirmChange(action,t("当前 CLI 进程会停止，终端内容将清空。","This stops the current CLI and clears its output."),action,fn);
  };
  byId("terminal-fold").onclick = () => change("fold");
  byId("terminal-focus").onclick = () => change("focus");
  byId("terminal-compare").onclick = () => change("split");
  byId("terminal-edit").onclick = () => withConfirmation(t("返回编辑问题","Edit question"),()=>end(true));
  byId("terminal-end").onclick = () => withConfirmation(t("结束会话","End session"),()=>end(d.status==="error"));
  byId("terminal-restart").onclick = () => withConfirmation(t("重新启动","Restart"),()=>void launch(d));
  const picker = byId("terminal-model-picker");
  picker.onclick = () => pickModel(runtime(d), m => {
    if (state.terminalDock !== d) return;
    withConfirmation(t("切换模型","Switch model"),()=>{
      d.cliId=m.cli_id; d.model=m.model; d.runtimeId=m.runtimeId;
      choices.set(d.runId,m);
      if (d.status==="error") end(true);
      else void launch(d);
    });
  },picker);
}

/** 收起追问面板但保留会话，供 Esc 等全局快捷键使用；返回是否消费了这次按键。 */
export function collapseFollowUp(): boolean {
  const d = state.terminalDock;
  if (!d || d.layout === "fold") return false;
  d.layout = "fold";
  syncFollowUp();
  document.getElementById("resume-terminal")?.focus({preventScroll:true});
  return true;
}

export function syncFollowUp() {
  const d = state.terminalDock;
  const bot = activeBot();
  const run = bot && currentRunFor(bot);
  const here = d && run?.id === d.runId && bot?.id === d.botId;
  const visible = here && d.layout!=="fold";
  const workspaceEl = workspace();
  const layout = visible ? d.layout : "";
  if (workspaceEl.dataset.layout !== layout) workspaceEl.dataset.layout = layout;
  const revealing = pane().hidden && visible;
  if (pane().hidden === !!visible) pane().hidden = !visible;
  if (d && mounted !== d) mount(d);
  if (!d && mounted) { pane().replaceChildren(); mounted=null; }
  if (here) {
    if (visible) updateRegion("composer","");
    else if (updateRegion("composer", `<button id="resume-terminal" data-run="${d.runId}">${icon("spark",16)} <strong>${t("AI 追问","Follow-up")}</strong><span id="folded-status"></span><span class="resume-question">${esc(d.question)}</span><span>${t("继续追问","Resume")} ${icon("chevronDown",14)}</span></button>`)) {
      byId("resume-terminal").onclick = () => { d.layout="split"; syncFollowUp(); focusTerminal(); };
    }
    updateStatus(d);
    if (revealing) focusTerminal();
  } else if (bot && run && (state.selectedSnapshot || !state.runningBots.has(bot.id))) composer(bot,run);
  else updateRegion("composer","");
}
