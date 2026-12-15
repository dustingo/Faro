import { type BotRecord, specOf } from "./api";
import {
  askDeleteBotAction,
  deleteBotRunAction,
  openContextMenu,
  toggleBotEnabledAction,
} from "./actions";
import { openCompare } from "./compare-ui";
import { contentOf } from "./comparison";
import { editTask } from "./modals-ui";

import { openBotInspector } from "./rail-ui";
import {
  currentRunFor,
  notify,
  requestRender,
  state,
  type ContextMenuItem,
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
