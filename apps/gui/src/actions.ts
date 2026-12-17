import {
  api,
  specOf,
  type BotRecord,
  type BotRunRecord,
  type ScheduleRecord,
} from "./api";
import { getLanguage, t } from "./i18n";
import { botTypeLabel } from "./icons";
import {
  activeBot,
  botScheduleLabel,
  DAILY_WEEKDAYS,
  scheduleLabel,
  markBotRunning,
  markBotStopped,
  normalizeBotType,
  notify,
  requestRender,
  state,
  syncRunningBots,
  type ContextMenuItem,
  type ContextMenuState,
} from "./state";

let probingAgentClis = false;
let agentPickerRefreshers: Array<() => void> = [];

export function registerAgentPickerRefresher(fn: () => void): void {
  agentPickerRefreshers.push(fn);
}

export function isProbingAgentClis(): boolean {
  return probingAgentClis;
}

export function ensureAgentClisLoaded(): void {
  if (state.agentClis === null && !probingAgentClis) {
    void refreshAgentClis();
  }
}

export async function refreshAgentClis(): Promise<void> {
  if (probingAgentClis) return;
  probingAgentClis = true;
  state.agentClis = null;
  state.agentCliProbeError = false;
  for (const fn of agentPickerRefreshers) fn();
  try {
    state.agentClis = await api.detectAgentClis();
  } catch {
    state.agentClis = [];
    state.agentCliProbeError = true;
  }
  probingAgentClis = false;
  for (const fn of agentPickerRefreshers) fn();
}

export function openContextMenu(menu: ContextMenuState): void {
  state.contextMenu = menu;
  requestRender();
}

const hydratedRunBots: string[] = [];
const hydratingRunIds = new Set<string>();
const MAX_HYDRATED_BOTS = 4;

function isSlimRun(run: BotRunRecord | undefined): boolean {
  return Boolean((run?.output?.payload as Record<string, unknown> | undefined)?._slim);
}

function dehydrateRun(run: BotRunRecord): BotRunRecord {
  const payload: Record<string, unknown> = { ...(run.output.payload ?? {}), _slim: true };
  if (Array.isArray(payload.observations)) {
    payload.observations = payload.observations.map((obs) => {
      if (!obs || typeof obs !== "object") return obs;
      const o = obs as Record<string, unknown>;
      if (!o.payload || typeof o.payload !== "object") return o;
      const p = { ...(o.payload as Record<string, unknown>) };
      for (const k of ["stdout", "stderr", "text", "raw"]) delete p[k];
      return { ...o, payload: p };
    });
  }
  return { ...run, output: { ...run.output, markdown: "", payload } };
}

function pruneInactiveMemory(keepBotId?: string): void {
  const currentId = keepBotId ?? activeBot()?.id;
  for (const id of Object.keys(state.runLogs)) {
    if (id !== currentId && !state.runningBots.has(id)) delete state.runLogs[id];
  }
  while (hydratedRunBots.length > MAX_HYDRATED_BOTS) {
    const idx = hydratedRunBots.findIndex((id) => id !== currentId && !state.runningBots.has(id));
    if (idx < 0) break;
    const [evictId] = hydratedRunBots.splice(idx, 1);
    const old = state.latestRuns[evictId];
    if (old && !isSlimRun(old)) state.latestRuns[evictId] = dehydrateRun(old);
  }
}

function recordHydratedBot(botId: string): void {
  const idx = hydratedRunBots.indexOf(botId);
  if (idx >= 0) hydratedRunBots.splice(idx, 1);
  hydratedRunBots.push(botId);
  pruneInactiveMemory(botId);
}

export async function ensureRunHydrated(botId: string): Promise<void> {
  const latest = state.latestRuns[botId];
  if (!latest || !isSlimRun(latest) || hydratingRunIds.has(botId)) {
    if (latest && !isSlimRun(latest)) recordHydratedBot(botId);
    return;
  }
  hydratingRunIds.add(botId);
  const expectedId = latest.id;
  try {
    const full = await api.readRun(botId, expectedId);
    if (state.latestRuns[botId]?.id === expectedId) {
      state.latestRuns[botId] = full;
      recordHydratedBot(botId);
      if (state.center.kind === "bot" && state.center.botId === botId) requestRender();
    }
  } catch {
    // Run may have been deleted/pruned between bootstrap and hydration.
  } finally {
    hydratingRunIds.delete(botId);
  }
}

// Present the cached result immediately. Never let a late history read change navigation.
export async function showBot(id: string, finding: string | null = null): Promise<void> {
  state.center = { kind: "bot", botId: id };
  state.selectedSnapshot = null;
  state.expandedFindingId = finding;
  state.inspectorCollapsed = true;
  state.editDraft = null;
  state.contextMenu = null;
  state.cfgNotifyExpanded = null;
  pruneInactiveMemory(id);
  requestRender();
  void ensureRunHydrated(id);
  const latest = state.latestRuns[id];
  if (latest && !state.runningBots.has(id) && state.entries.some(e => e.id === latest.id && !e.read)) {
    try {
      await api.markRun(id, latest.id, {read:true});
      await refreshEntries();
      requestRender();
    } catch (err) { notify(String(err)); }
  }
}

let indexVersion = 0;
export async function refreshEntries(): Promise<void> {
  const version = ++indexVersion;
  const rows = await api.runIndex();
  if (version === indexVersion) state.entries = rows;
}

export function openCreateBotModal(): void {
  state.inspectorCollapsed=true;
  ensureAgentClisLoaded();
  state.createDraft = {
    name: "",
    mode: "ai",
    instruction: "",
    command: "",
    args: "",
    runtime: null,
    daily: false,
    time: "09:00",
    pending: false,
    error: "",
  };
  requestRender();
  document.getElementById("new-bot-name")?.focus();
}

export function openBotSchedule(bot: BotRecord): void {
  const linked = state.schedules.filter((schedule) => schedule.bot_ids.includes(bot.id));
  if (linked.length > 1 || linked.some((schedule) => schedule.bot_ids.length !== 1)) {
    state.center = { kind: "automations" };
    state.inspectorCollapsed = true;
    requestRender();
    return;
  }
  const schedule = linked[0];
  state.scheduleModal = {
    id: schedule?.id ?? `bot_daily_${bot.id}`,
    name: schedule?.name ?? bot.name,
    recurrence: schedule?.recurrence,
    enabled: schedule?.enabled ?? true,
    hour: schedule?.hour ?? 9,
    minute: schedule?.minute ?? 0,
    weekdays: schedule ? [...schedule.weekdays] : [...DAILY_WEEKDAYS],
    botIds: [bot.id],
    forBot: true,
  };
  requestRender();
}

export function openScheduleModalFor(s: ScheduleRecord): void {
  state.scheduleModal = {
    id: s.id,
    recurrence: s.recurrence,
    name: s.name,
    enabled: s.enabled,
    hour: s.hour,
    minute: s.minute,
    weekdays: [...s.weekdays],
    botIds: [...s.bot_ids],
  };
  requestRender();
}

export async function runBot(botId: string): Promise<void> {
  if (state.runningBots.has(botId)) return;
  const target = state.bots.find((b) => b.id === botId);
  if (!target) return;
  if (!specOf(target).sources.some((source) => source.enabled)) {
    notify("该 Bot 尚未配置启用的数据源");
    return;
  }
  if (!target.enabled) {
    notify("该 Bot 已暂停，请先在右键菜单中启用后再运行");
    return;
  }
  if(activeBot()?.id===botId) state.selectedSnapshot = null;
  markBotRunning(botId);
  state.stoppingBots.delete(botId);
  state.runLogs[botId] = [];
  requestRender();
  try {
    const res = await api.runBotNow({ botId });
    state.bots = res.bots;
    state.status = res.status;
    state.scheduler = res.scheduler;
    state.latestRuns[botId] = res.run;
    recordHydratedBot(botId);
    if (activeBot()?.id===botId && !state.selectedSnapshot && document.hasFocus() && res.run.id>0) {
      await api.markRun(botId,res.run.id,{read:true}).catch(err=>notify(String(err)));
    }
    await refreshEntries();
    if (activeBot()?.id === botId && !state.selectedSnapshot) {
      state.expandedFindingId = null;
    }
    const statusLabel = res.run.status === "failed" ? "运行失败" : res.run.status === "partial" ? "部分完成" : "运行完成";
    notify(`${statusLabel}：${res.run.error ?? res.run.output.summary}`);
  } catch (err) {
    const msg = String(err);
    notify(msg.includes("手动停止") ? t("任务已停止") : `运行失败: ${msg}`);
  } finally {
    markBotStopped(botId);
    requestRender();
  }
}

export async function stopBot(botId: string): Promise<void> {
  if (!state.runningBots.has(botId) || state.stoppingBots.has(botId)) return;
  state.stoppingBots.add(botId);
  requestRender();
  try {
    await api.stopBotRun(botId);
  } catch (err) {
    state.stoppingBots.delete(botId);
    notify(`停止失败: ${err}`);
    requestRender();
  }
}

export async function deleteBotRunAction(botId: string, runId: number): Promise<void> {
  try {
    const res = await api.deleteBotRun(botId, runId);
    await refreshEntries();
    state.bots = res.bots;
    if (res.latest_run) {
      state.latestRuns[botId] = res.latest_run;
    } else {
      delete state.latestRuns[botId];
    }
    if (state.selectedSnapshot?.id === runId) {
      state.selectedSnapshot = null;
      state.expandedFindingId = null;
    }
    notify("已删除该执行记录");
    requestRender();
  } catch (err) {
    notify(`删除失败: ${err}`);
  }
}

export async function clearBotRunsAction(botId: string): Promise<void> {
  try {
    const res = await api.clearBotRuns(botId);
    await refreshEntries();
    delete state.latestRuns[botId];
    state.bots = res.bots;
    if (state.selectedSnapshot?.bot_id === botId) {
      state.selectedSnapshot = null;
      state.expandedFindingId = null;
    }
    notify("已清空全部执行历史");
    requestRender();
  } catch (err) {
    notify(`清空失败: ${err}`);
  }
}

export async function toggleBotEnabledAction(bot: BotRecord, nextEnabled: boolean): Promise<void> {
  if (nextEnabled && !specOf(bot).sources.some((source) => source.enabled)) {
    notify("请先添加并保存至少一个启用的数据源");
    return;
  }
  try {
    const res = await api.updateBot({
      id: bot.id,
      name: bot.name,
      description: bot.description,
      botType: normalizeBotType(bot.bot_type),
      enabled: nextEnabled,
      config: bot.config,
    });
    state.bots = res.bots;
    notify(nextEnabled ? `已启用「${bot.name}」` : `已暂停「${bot.name}」`);
    requestRender();
  } catch (err) {
    notify(`更新失败: ${err}`);
  }
}

export function askDeleteBotAction(bot: BotRecord): void {
  state.confirmDialog = {
    title: "删除 Bot",
    message: `确定删除「${bot.name}」？此操作将清除该 Bot 的配置与运行历史，并从关联的定时计划中移除。`,
    confirmLabel: "删除 Bot",
    onConfirm: async () => {
      const res = await api.deleteBot(bot.id);
      state.bots = res.bots;
      state.schedules = res.schedules;
      delete state.latestRuns[bot.id];
      await refreshEntries();
      if (state.selectedSnapshot?.bot_id === bot.id) {
        state.selectedSnapshot = null;
        state.expandedFindingId = null;
      }
      if (state.center.kind === "bot" && state.center.botId === bot.id) {
        const first = res.bots[0]?.id;
        state.center = first ? { kind: "bot", botId: first } : { kind: "automations" };
        state.inspectorCollapsed = true;
      }
      notify(`已删除「${bot.name}」`);
    },
  };
  requestRender();
}

export function askRunSchedule(scheduleId: string): void {
  const s = state.schedules.find((item) => item.id === scheduleId);
  if (!s) return;
  const targets = s.bot_ids
    .map((bid) => state.bots.find((b) => b.id === bid))
    .filter((b): b is BotRecord => Boolean(b));
  if (targets.length === 0) {
    notify(t("该计划尚未绑定有效 Bot", "No valid Bot assigned to this schedule"));
    return;
  }
  const enabledTargets = targets.filter((b) => b.enabled);
  if (enabledTargets.length === 0) {
    notify(
      targets.length === 1
        ? state.language === "en-US"
          ? `Bot "${targets[0].name}" is paused. Enable it before running.`
          : `所属 Bot「${targets[0].name}」已暂停，请先启用后再运行`
        : t("该计划关联的 Bot 均已暂停，请先启用后再运行", "All assigned Bots are paused. Enable one before running."),
    );
    return;
  }
  let message: string;
  if (targets.length === 1) {
    const bot = targets[0];
    message = state.language === "en-US"
      ? `Run Bot "${bot.name}" now for schedule "${s.name}"?`
      : `将立即按计划「${s.name}」运行 Bot「${bot.name}」。`;
  } else {
    const pausedCount = targets.length - enabledTargets.length;
    const previewNames = enabledTargets
      .slice(0, 5)
      .map((b) => b.name)
      .join(state.language === "en-US" ? ", " : "、");
    const extraCount = enabledTargets.length - Math.min(5, enabledTargets.length);
    const moreSuffix = extraCount > 0
      ? (state.language === "en-US" ? ` and ${extraCount} more` : ` 等共 ${enabledTargets.length} 个`)
      : "";
    const pausedHint = pausedCount > 0
      ? (state.language === "en-US" ? ` (${pausedCount} paused will be skipped)` : `（另有 ${pausedCount} 个已暂停将跳过）`)
      : "";
    message = state.language === "en-US"
      ? `Run "${s.name}" now for ${enabledTargets.length} enabled Bot(s): ${previewNames}${moreSuffix}${pausedHint}.`
      : `将立即运行计划「${s.name}」包含的 ${enabledTargets.length} 个启用 Bot：${previewNames}${moreSuffix}${pausedHint}。`;
  }

  state.confirmDialog = {
    title: t("立即运行计划", "Run schedule"),
    message,
    confirmLabel: t("立即运行", "Run now"),
    danger: false,
    onConfirm: () => runSchedule(scheduleId),
  };
  requestRender();
}

export async function runSchedule(scheduleId: string): Promise<void> {
  notify(t("正在执行定时计划...", "Running schedule..."));
  try {
    const res = await api.executeScheduleNow(scheduleId);
    state.bots = res.bots;
    state.schedules = res.schedules;
    state.status = res.status;
    state.scheduler = res.scheduler;
    for (const run of res.runs) {
      state.latestRuns[run.bot_id] = run;
    }
    await refreshEntries();
    const status = res.schedules.find((schedule) => schedule.id === scheduleId)?.last_status;
    const label = status === "failed" ? "调度失败" : status === "partial" ? "调度部分完成" : "调度完成";
    requestRender();
    if (res.runs.length === 1) {
      const botName = state.bots.find((b) => b.id === res.runs[0].bot_id)?.name ?? res.runs[0].bot_id;
      notify(`${label}：「${botName}」`);
    } else {
      notify(`${label}，共运行 ${res.runs.length} 个 Bot`);
    }
  } catch (err) {
    notify(`执行失败: ${err}`);
  }
}

export function savedRunSession(run: BotRunRecord): { cli_id: string; model: string } | null {
  const obs = run.output.payload?.observations as Array<{ payload?: Record<string, unknown> }> | undefined;
  const fromObs = obs?.find((o) => {
    const s = o.payload?.session as { cli_id?: string; session_id?: string } | undefined;
    return Boolean(s?.cli_id && s?.session_id);
  })?.payload?.session as { cli_id?: string; model?: string } | undefined;
  const raw = fromObs ?? (run.output.payload?.session as { cli_id?: string; session_id?: string; model?: string } | undefined);
  if (!raw?.cli_id) return null;
  return { cli_id: raw.cli_id, model: raw.model ?? "" };
}

export function openBotContextMenu(bot: BotRecord, x: number, y: number, onEdit: () => void): void {
  const isRunning = state.runningBots.has(bot.id);
  const isStopping = state.stoppingBots.has(bot.id);
  const hasEnabledSource = specOf(bot).sources.some((s) => s.enabled);
  openContextMenu({
    x,
    y,
    headerTitle: bot.name,
    headerSub: `${botTypeLabel(bot.bot_type)} · ${bot.enabled ? "已启用" : "已暂停"}`,
    items: [
      isRunning
        ? {
            kind: "action",
            label: isStopping ? "正在停止…" : "停止运行",
            iconName: "square",
            danger: true,
            disabled: isStopping,
            onSelect: () => stopBot(bot.id),
          }
        : {
            kind: "action",
            label: "立即运行",
            iconName: "play",
            disabled: !bot.enabled || !hasEnabledSource,
            onSelect: () => runBot(bot.id),
          },
      { kind: "action", label: "编辑配置", iconName: "sliders", onSelect: onEdit },
      {
        kind: "action",
        label: `定时计划（${botScheduleLabel(bot.id)}）`,
        iconName: "clock",
        onSelect: () => openBotSchedule(bot),
      },
      {
        kind: "action",
        label: bot.enabled ? "暂停此 Bot" : "启用此 Bot",
        iconName: bot.enabled ? "x" : "check",
        onSelect: () => toggleBotEnabledAction(bot, !bot.enabled),
      },
      { kind: "divider" },
      { kind: "action", label: "删除 Bot", iconName: "trash", danger: true, onSelect: () => askDeleteBotAction(bot) },
    ],
  });
}

export function openScheduleContextMenu(s: ScheduleRecord, x: number, y: number): void {
  const items: ContextMenuItem[] = [
    { kind: "action", label: t("立即运行", "Run now"), iconName: "play", onSelect: () => askRunSchedule(s.id) },
    {
      kind: "action",
      label: t("编辑计划"),
      iconName: "sliders",
      onSelect: () => {
        state.center = { kind: "automations" };
        openScheduleModalFor(s);
      },
    },
    {
      kind: "action",
      label: s.enabled ? t("暂停此计划", "Pause schedule") : t("启用此计划", "Enable schedule"),
      iconName: "clock",
      onSelect: async () => {
        if (!s.enabled && !s.bot_ids.some((bid) => state.bots.some((b) => b.id === bid))) {
          notify(t("请先为该计划绑定一个 Bot 后再启用", "Assign a Bot before enabling this schedule"));
          openScheduleModalFor(s);
          return;
        }
        if (!s.enabled && !s.recurrence && s.weekdays.length === 0) {
          notify(t("请先选择至少一个重复星期后再启用", "Select at least one weekday before enabling"));
          openScheduleModalFor(s);
          return;
        }
        try {
          state.schedules = await api.toggleSchedule(s.id, !s.enabled);
          notify(!s.enabled ? t("定时计划已启用", "Schedule enabled") : t("定时计划已暂停", "Schedule paused"));
          requestRender();
        } catch (err) {
          notify(`${t("切换失败", "Toggle failed")}: ${err}`);
        }
      },
    },
    { kind: "divider" },
    {
      kind: "action",
      label: t("删除计划", "Delete schedule"),
      iconName: "trash",
      danger: true,
      onSelect: () => {
        state.confirmDialog = {
          title: t("删除定时计划", "Delete schedule"),
          message: state.language === "en-US" ? `Delete schedule "${s.name}"?` : `确定删除定时计划「${s.name}」？`,
          confirmLabel: t("删除计划", "Delete schedule"),
          danger: true,
          onConfirm: async () => {
            state.schedules = await api.deleteSchedule(s.id);
            if (state.scheduleModal?.id === s.id) state.scheduleModal = null;
            notify(state.language === "en-US" ? `Deleted schedule "${s.name}"` : `已删除定时计划「${s.name}」`);
          },
        };
        requestRender();
      },
    },
  ];
  openContextMenu({
    x,
    y,
    headerTitle: s.name,
    headerSub: `${scheduleLabel(s)} · ${s.enabled ? t("已启用") : t("已暂停")}`,
    items,
  });
}

export function openRunContextMenu(run: BotRunRecord, botId: string, x: number, y: number): void {
  openContextMenu({
    x,
    y,
    headerTitle: `${run.trigger_type === "schedule" ? "定时执行" : run.trigger_type === "chain" ? "协同执行" : "手动执行"} · ${run.finished_at.slice(5, 16).replace("T", " ")}`,
    headerSub: `状态 ${run.status} · 重点 ${run.focus_count} 项`,
    items: [
      {
        kind: "action",
        label: "查看此快照",
        iconName: "history",
        onSelect: () => {
          state.center = { kind: "bot", botId };
          state.selectedSnapshot = run;
          state.expandedFindingId = null;
          requestRender();
        },
      },
      {
        kind: "action",
        label: "复制 Markdown 报告",
        iconName: "copy",
        onSelect: async () => {
          if (!run.output.markdown) {
            notify("该记录没有 Markdown 报告");
            return;
          }
          await navigator.clipboard.writeText(run.output.markdown);
          notify("已复制 Markdown 报告");
        },
      },
      { kind: "divider" },
      { kind:"action",label:state.entries.find(r=>r.id===run.id)?.read?"标为未读":"标为已读",iconName:"inbox",
        onSelect:async()=>{
          const row=state.entries.find(r=>r.id===run.id);
          if(!row)return;
          try{await api.markRun(botId,run.id,{read:!row.read});await refreshEntries();requestRender();}
          catch(e){notify(String(e));}
        }},
      { kind: "action", label: "删除此记录", iconName: "trash", danger: true, onSelect: () => deleteBotRunAction(botId, run.id) },
      {
        kind: "action",
        label: "清空全部执行历史",
        iconName: "trash",
        danger: true,
        onSelect: () => {
          state.confirmDialog = {
            title: "清空执行历史",
            message: "确定清空该 Bot 的全部执行历史记录？",
            confirmLabel: "清空全部",
            onConfirm: () => clearBotRunsAction(botId),
          };
          requestRender();
        },
      },
    ],
  });
}

export async function refreshWorkspace(): Promise<void> {
  const [boot] = await Promise.all([api.bootstrap(), refreshEntries()]);
  state.bots = boot.bots;
  state.schedules = boot.schedules;
  state.settings = boot.settings;
  if (state.language !== getLanguage()) state.language = getLanguage();
  const prevRuns = state.latestRuns;
  const nextRuns = boot.latest_runs;
  for (const [id, run] of Object.entries(nextRuns)) {
    const prev = prevRuns[id];
    if (prev && prev.id === run.id && !isSlimRun(prev) && isSlimRun(run)) {
      nextRuns[id] = prev;
    }
  }
  state.latestRuns = nextRuns;
  state.status = boot.status;
  state.scheduler = boot.scheduler;
  state.reportsDir = boot.reports_dir;
  syncRunningBots(boot.running_bot_ids);
  if (state.center.kind === "bot" && !state.bots.some((b) => b.id === (state.center as { botId: string }).botId)) {
    if (state.bots[0]) {
      state.center = { kind: "bot", botId: state.bots[0].id };
    }
  }
  if (state.center.kind === "bot") {
    const curId = (state.center as { botId: string }).botId;
    pruneInactiveMemory(curId);
    void ensureRunHydrated(curId);
  }
}
