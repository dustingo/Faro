import { type BotRecord, type BotRunRecord, api, specOf } from "./api";
import {
  askDeleteBotAction,
  deleteBotRunAction,
  openContextMenu,
  openExploreTerminal,
  savedRunSession,
  toggleBotEnabledAction,
} from "./actions";
import { openCompare } from "./compare-ui";
import { contentOf } from "./comparison";
import { esc } from "./bot-fields";
import { icon } from "./icons";
import { editTask } from "./modals-ui";
import { modelName, pickModel } from "./model-picker";
import { openBotInspector } from "./rail-ui";
import {
  activeBot,
  currentRunFor,
  notify,
  requestRender,
  state,
  type ContextMenuItem,
  type LocalModel,
} from "./state";
import { t } from "./i18n";

export function editCurrent(bot: BotRecord) {
  editTask(bot, () => openBotInspector(bot));
}

export function showMore(bot: BotRecord, button: HTMLElement) {
  const bounds = button.getBoundingClientRect();
  const run = currentRunFor(bot);
  const simple =
    specOf(bot).sources.length === 1 &&
    specOf(bot).sources.some((s) => s.adapter === "agent" || typeof s.params.script_command === "string");
  const items: ContextMenuItem[] = [
    {
      kind: "action",
      label: t("编辑 Bot", "Edit Bot"),
      iconName: "sliders",
      onSelect: () => editCurrent(bot),
    },
  ];
  if (simple)
    items.push({
      kind: "action",
      label: t("高级配置与形象", "Advanced settings & avatar"),
      iconName: "panelRight",
      onSelect: () => {
        openBotInspector(bot);
        const section = document.querySelector<HTMLDetailsElement>(".bot-advanced");
        if (section) section.open = true;
      },
    });
  items.push({
    kind: "action",
    label: t("管理全部计划", "Manage all schedules"),
    iconName: "clock",
    onSelect: () => {
      state.center = { kind: "automations" };
      state.inspectorCollapsed = true;
      requestRender();
    },
  });
  if (run) {
    items.push(
      { kind: "divider" },
      {
        kind: "action",
        label: t("对比运行结果", "Compare runs"),
        iconName: "history",
        disabled: state.entries.filter((e) => e.bot_id === bot.id).length < 2,
        onSelect: () => openCompare(run.id),
      },
      {
        kind: "action",
        label: t("复制结果", "Copy result"),
        iconName: "copy",
        onSelect: async () => {
          try {
            await navigator.clipboard.writeText(contentOf(run).text);
            notify(t("结果已复制", "Result copied"));
          } catch (e) {
            notify(`${t("无法复制结果", "Could not copy result")} · ${String(e)}`);
          }
        },
      },
      {
        kind: "action",
        label: t("执行详情"),
        iconName: "fileText",
        onSelect: () => {
          const details = document.querySelector<HTMLElement>("#execution-details");
          if (!details) return;
          details.hidden = false;
          details.scrollIntoView({ block: "start" });
          details.focus({ preventScroll: true });
        },
      },
      {
        kind: "action",
        label: t("删除本次记录", "Delete this run"),
        iconName: "trash",
        danger: true,
        onSelect: () => {
          state.confirmDialog = {
            title: t("删除运行记录", "Delete run"),
            message:
              state.language === "en-US"
                ? `Delete result from ${run.finished_at.slice(0, 19).replace("T", " ")}? This cannot be undone.`
                : `删除 ${run.finished_at.slice(0, 19).replace("T", " ")} 的结果？此操作无法撤销。`,
            confirmLabel: t("删除"),
            danger: true,
            onConfirm: () => deleteBotRunAction(bot.id, run.id),
          };
          requestRender();
        },
      },
    );
  }
  items.push(
    { kind: "divider" },
    {
      kind: "action",
      label: bot.enabled ? t("暂停 Bot", "Pause Bot") : t("启用 Bot"),
      iconName: bot.enabled ? "square" : "play",
      onSelect: () => toggleBotEnabledAction(bot, !bot.enabled),
    },
    {
      kind: "action",
      label: t("删除 Bot", "Delete Bot"),
      iconName: "trash",
      danger: true,
      onSelect: () => askDeleteBotAction(bot),
    },
  );
  openContextMenu({
    x: bounds.right - 222,
    y: bounds.bottom + 5,
    headerTitle: bot.name,
    headerSub: run ? run.finished_at.slice(0, 19).replace("T", " ") : "",
    items,
  });
}

const questions = new Map<number, string>();
let choice: { id: number; runtime: LocalModel } | undefined;
function target(bot: BotRecord, run: BotRunRecord): LocalModel | null {
  if (choice?.id === run.id) return choice.runtime;
  const session = savedRunSession(run);
  return session ? { ...session, command: "" } : (bot.config.agent_runtime ?? null);
}

export function composer() {
  const bot = activeBot();
  const run = bot && currentRunFor(bot);
  if (
    !bot ||
    !run ||
    state.terminalDock?.runId === run.id ||
    (!state.selectedSnapshot && state.runningBots.has(bot.id))
  )
    return "";
  const runtime = target(bot, run);
  const name = runtime ? modelName(runtime) : t("选择模型", "Choose model");
  return `<form class="ask" data-run="${run.id}">
    <button type="button" class="btn btn-ghost" id="ask-model" title="${esc(name)}"><span>${esc(name)}</span> ${icon("chevronDown", 13)}</button>
    <textarea id="ask-text" title="${esc(t("问题将作为命令行参数传给本机 CLI，请勿输入密钥", "Question is passed to the local CLI as an argument; do not enter secrets"))}" aria-label="${esc(t("对本次结果提问", "Ask about this result"))}" placeholder="${esc(t("对这次结果继续提问…", "Ask about this result…"))}" rows="1" maxlength="4000">${esc(questions.get(run.id) ?? "")}</textarea>
    <button class="icon-btn ask-send" title="${esc(t("发送到所选 CLI 并展开终端", "Send to selected CLI and open terminal"))}" aria-label="${esc(t("发送问题", "Send question"))}">↑</button>
  </form>`;
}

export function bindComposer() {
  const form = document.querySelector<HTMLFormElement>("form.ask");
  const box = document.querySelector<HTMLTextAreaElement>("#ask-text");
  const bot = activeBot();
  const run = bot && currentRunFor(bot);
  if (!form || !box || !bot || !run) return;
  function resize() {
    if (!box) return;
    box.style.height = "auto";
    box.style.height = Math.min(128, box.scrollHeight) + "px";
  }
  resize();
  box.oninput = () => {
    questions.set(run.id, box.value);
    resize();
  };
  const choose = () =>
    pickModel(
      target(bot, run),
      (m) => {
        if (!form.isConnected) return;
        choice = { id: run.id, runtime: m };
        requestRender();
        document.getElementById("ask-text")?.focus();
      },
      true,
    );
  document.getElementById("ask-model")!.onclick = choose;
  box.onkeydown = (ev) => {
    if (ev.key === "Enter" && !ev.shiftKey && !ev.isComposing) {
      ev.preventDefault();
      form.requestSubmit();
    }
  };
  form.onsubmit = async (ev) => {
    ev.preventDefault();
    const question = box.value.trim();
    if (!question) {
      box.focus();
      return;
    }
    const runtime = target(bot, run);
    if (!runtime) {
      choose();
      return;
    }
    if (box.disabled) return;
    box.disabled = true;
    try {
      await api.readRun(bot.id, run.id);
      if (!form.isConnected || activeBot()?.id !== bot.id || currentRunFor(bot)?.id !== run.id) return;
      await openExploreTerminal(bot, run, runtime.cli_id, runtime.model, question);
      if (state.terminalDock?.runId === run.id && state.terminalDock.status !== "error")
        questions.delete(run.id);
    } catch (e) {
      notify(String(e));
    } finally {
      box.disabled = false;
    }
  };
}
