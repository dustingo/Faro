import {
  emptySpec,
  specOf,
  type BotConfig,
  type BotRecord,
  type BotSpec,
  type DetectedAgentCli,
  type Predicate,
  type Severity,
} from "./api";
import { collectSourceFields, esc } from "./bot-fields";
import { t } from "./i18n";
import { resolveAvatarDef } from "./icons";
import { normalizeBotType, state, type EditBotDraft, type LocalModel } from "./state";

export function initEditDraft(bot: BotRecord): EditBotDraft {
  return {
    botId: bot.id,
    avatar: resolveAvatarDef(bot.config.avatar).id,
    name: bot.name,
    description: bot.description,
  };
}

export function syncEditDraftFromDom(bot: BotRecord): void {
  const d = state.editDraft && state.editDraft.botId === bot.id ? state.editDraft : initEditDraft(bot);
  const nameEl = document.getElementById("edit-bot-name") as HTMLInputElement | null;
  const descEl = document.getElementById("edit-bot-desc") as HTMLInputElement | null;
  if (nameEl) d.name = nameEl.value;
  if (descEl) d.description = descEl.value;
  state.editDraft = d;
}

export function promptPurposeForBotType(botType: string): string {
  if (botType === "vuln_radar" || botType === "radar" || botType === "sentinel") return "summary";
  if (botType === "ai_brief") return "brief";
  return "";
}

export function agentModelLabel(id: string, label: string, models: DetectedAgentCli["models"]): string {
  if (id === "default") return "CLI 默认模型";
  return models.some((model) => model.id !== id && model.label === label) ? `${label}（${id}）` : label;
}

export function botUsesAgent(bot: BotRecord, spec: BotSpec): boolean {
  return normalizeBotType(bot.bot_type) === "agent_task" || spec.sources.some((source) => source.adapter === "agent");
}

export function localModelFields(
  prefix: string,
  runtime: LocalModel | null | undefined,
  includeAllClis = false,
): string {
  const available = (includeAllClis ? state.agentClis : state.agentClis?.filter((cli) => cli.runnable)) ?? [];
  const selected = available.find((cli) => cli.id === runtime?.cli_id);
  const models = selected?.models ?? [];
  const model = runtime?.model === "default" ? "" : runtime?.model ?? "";
  return `<div class="local-model-fields">
    <div class="field">
      <label for="${prefix}-cli">${t("本机 CLI")}</label>
      <select id="${prefix}-cli">
        <option value="">${state.agentClis === null ? t("正在检测本机 CLI…") : t("选择本机 CLI")}</option>
        ${runtime && !selected
          ? `<option value="${esc(runtime.cli_id)}" data-command="${esc(runtime.command)}" selected>${esc(runtime.cli_id)}（已保存）</option>`
          : ""}
        ${available.map((cli) =>
          `<option value="${esc(cli.id)}" data-command="${esc(cli.command)}" ${cli.id === runtime?.cli_id ? "selected" : ""}>${esc(cli.name)}</option>`
        ).join("")}
      </select>
    </div>
    <div class="field">
      <label for="${prefix}-model">${t("模型")}</label>
      <select id="${prefix}-model" data-cli="${esc(runtime?.cli_id ?? "")}" ${runtime ? "" : "disabled"}>
        <option value="">${runtime ? t("CLI 默认模型") : t("先选择 CLI")}</option>
        ${model && !models.some((entry) => entry.id === model)
          ? `<option value="${esc(model)}" selected>${esc(model)}（已保存）</option>`
          : ""}
        ${models.filter((entry) => entry.id !== "default").map((entry) =>
          `<option value="${esc(entry.id)}" ${entry.id === model ? "selected" : ""}>${esc(agentModelLabel(entry.id, entry.label, models))}</option>`
        ).join("")}
      </select>
    </div>
    ${state.agentCliProbeError || (state.agentClis && !available.length)
      ? `<div class="pref-hint">${t("未发现可用 CLI。")} <button class="btn btn-ghost" type="button" data-refresh-agent-clis>${t("重新探测")}</button></div>`
      : selected?.note ? `<div class="pref-hint" role="status">${esc(selected.note)}</div>` : ""}
  </div>`;
}

export function collectSpec(bot: BotRecord): BotSpec {
  const base = state.editDraft?.botId === bot.id && state.editDraft.spec ? state.editDraft.spec : specOf(bot);
  const sources = [...document.querySelectorAll<HTMLElement>("[data-source-card]")].map((card) => {
    const index = Number(card.dataset.sourceCard);
    const previous = base.sources[index];
    const adapter = card.querySelector<HTMLSelectElement>(".source-adapter")?.value ?? previous.adapter;
    const every = card.querySelector<HTMLInputElement>(".source-every");
    const winEl = card.querySelector<HTMLInputElement>(".source-window");
    const params = collectSourceFields(card, adapter === "legacy" && !state.editDraft?.spec ? bot.config.params : previous.params, adapter === "legacy" ? normalizeBotType(bot.bot_type) : adapter);
    return {
      ...previous,
      adapter,
      target: (card.querySelector<HTMLInputElement | HTMLSelectElement>(".source-target")?.value ?? "").trim() || previous.target,
      enabled: card.querySelector<HTMLInputElement>(".source-enabled")?.checked ?? previous.enabled,
      every_seconds: every ? Math.max(60, Math.trunc(Number(every.value || previous.every_seconds))) : previous.every_seconds,
      window_seconds: winEl ? Math.max(60, Math.trunc(Number(winEl.value || previous.window_seconds))) : previous.window_seconds,
      params,
    };
  });

  const predicates: Predicate[] = [];
  const pIdx = new Set<number>();
  document.querySelectorAll<HTMLElement>(".pred-metric").forEach((el) => pIdx.add(Number(el.dataset.predIdx)));
  for (const i of Array.from(pIdx).sort((a, b) => a - b)) {
    const metric = (document.querySelector<HTMLInputElement>(`.pred-metric[data-pred-idx="${i}"]`)?.value ?? "").trim();
    if (!metric) continue;
    predicates.push({
      metric,
      op: document.querySelector<HTMLSelectElement>(`.pred-op[data-pred-idx="${i}"]`)?.value ?? "gt",
      value: Number(document.querySelector<HTMLInputElement>(`.pred-value[data-pred-idx="${i}"]`)?.value || 0),
      severity: (document.querySelector<HTMLSelectElement>(`.pred-sev[data-pred-idx="${i}"]`)?.value ?? "medium") as Severity,
      require_windows: Math.max(1, Number(document.querySelector<HTMLInputElement>(`.pred-windows[data-pred-idx="${i}"]`)?.value || 1)),
      title_template: base.judge.predicates[i]?.title_template ?? "",
    });
  }

  const channels = Array.from(document.querySelectorAll<HTMLInputElement>(".route-channel")).filter((c) => c.checked).map((c) => c.value);
  if (sources.some((source) => source.adapter === "legacy")) {
    return { ...base, sources, health: { ...base.health, expected_every_seconds: Math.max(0, Number(document.querySelector<HTMLInputElement>("#health-every")?.value || 0)) } };
  }
  const defaultRoute = emptySpec().routes[0];
  return {
    sources,
    judge: {
      aggregation: document.querySelector<HTMLSelectElement>("#judge-agg")?.value ?? "last",
      baseline: document.querySelector<HTMLSelectElement>("#judge-baseline")?.value ?? "none",
      predicates,
      corroboration: base.judge.corroboration,
      on_source_error: base.judge.on_source_error,
      escalate_below: Math.min(1, Math.max(0, Number(document.querySelector<HTMLInputElement>("#judge-escalate")?.value || 0))),
    },
    routes: [{ ...defaultRoute, ...base.routes[0], min_severity: (document.querySelector<HTMLSelectElement>("#route-minsv")?.value ?? "high") as Severity, channels }, ...base.routes.slice(1)],
    health: { expected_every_seconds: Math.max(0, Number(document.querySelector<HTMLInputElement>("#health-every")?.value || 0)), grace_seconds: base.health.grace_seconds || 900 },
  };
}

export function readLocalModel(prefix: string): LocalModel | null | undefined {
  const cli = document.querySelector<HTMLSelectElement>(`#${prefix}-cli`);
  const model = document.querySelector<HTMLSelectElement>(`#${prefix}-model`);
  if (!cli || !model) return undefined;
  return cli.value ? { cli_id: cli.value, command: cli.selectedOptions[0]?.dataset.command ?? "", model: model.dataset.cli === cli.value ? model.value : "" } : null;
}

export function collectBotAgentRuntime(existing: BotConfig): Pick<BotConfig, "agent_runtime" | "agent_runtime_id" | "inherit_agent_runtime"> {
  const runtime = readLocalModel("bot-agent");
  if (runtime === undefined) return { agent_runtime: existing.agent_runtime, agent_runtime_id: existing.agent_runtime_id, inherit_agent_runtime: existing.inherit_agent_runtime };
  return { agent_runtime_id: "", inherit_agent_runtime: false, agent_runtime: runtime };
}

export function collectConnectorsConfig(bot: BotRecord): BotConfig {
  const existing = state.editDraft?.botId === bot.id ? state.editDraft.config ?? bot.config : bot.config;
  const channelInputs = Array.from(document.querySelectorAll<HTMLInputElement>(".bot-cfg-channel"));
  const notifyChannels = channelInputs.length ? channelInputs.filter((input) => input.checked).map((input) => input.value) : existing.notify_channels;
  const notifyEl = document.getElementById("bot-cfg-notify-enabled") as HTMLInputElement | null;
  const promptEl = document.getElementById("bot-cfg-prompt") as HTMLSelectElement | null;
  const chosenAvatar = state.editDraft && state.editDraft.botId === bot.id ? state.editDraft.avatar : resolveAvatarDef(existing.avatar).id;
  const chainEnabledEl = document.getElementById("edit-chain-enabled") as HTMLInputElement | null;
  const chainUpstreamEl = document.getElementById("edit-chain-upstream") as HTMLSelectElement | null;
  const chainWhenEl = document.getElementById("edit-chain-when") as HTMLSelectElement | null;
  const memEnabledEl = document.getElementById("edit-memory-enabled") as HTMLInputElement | null;
  const quietEl = document.getElementById("edit-quiet-unchanged") as HTMLInputElement | null;
  const prevChain = existing.chain_trigger ?? { enabled: false, upstream_bot_id: "", when: "on_attention" };
  const chainEnabled = chainEnabledEl ? chainEnabledEl.checked : prevChain.enabled;

  return {
    ...existing,
    avatar: chosenAvatar,
    prompt_profile_id: promptEl ? promptEl.value : existing.prompt_profile_id ?? "",
    ...collectBotAgentRuntime(existing),
    notify_enabled: notifyEl?.checked ?? existing.notify_enabled,
    notify_channels: notifyChannels.length ? notifyChannels : ["file"],
    webhook_feishu: (document.getElementById("bot-cfg-wh-feishu") as HTMLInputElement)?.value.trim() ?? existing.webhook_feishu,
    webhook_dingtalk: (document.getElementById("bot-cfg-wh-dingtalk") as HTMLInputElement)?.value.trim() ?? existing.webhook_dingtalk,
    webhook_wecom: (document.getElementById("bot-cfg-wh-wecom") as HTMLInputElement)?.value.trim() ?? existing.webhook_wecom,
    webhook_generic: (document.getElementById("bot-cfg-wh-generic") as HTMLInputElement)?.value.trim() ?? existing.webhook_generic,
    memory_enabled: memEnabledEl ? memEnabledEl.checked : (existing.memory_enabled ?? true),
    quiet_when_unchanged: quietEl ? quietEl.checked : (existing.quiet_when_unchanged ?? true),
    chain_trigger: chainEnabled
      ? { enabled: true, upstream_bot_id: chainUpstreamEl ? chainUpstreamEl.value : prevChain.upstream_bot_id, when: chainWhenEl ? chainWhenEl.value : (prevChain.when || "on_attention") }
      : { enabled: false, upstream_bot_id: prevChain.upstream_bot_id ?? "", when: prevChain.when || "on_attention" },
  };
}
