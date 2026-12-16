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
import { collectExecution } from "./execution-ui";
import { collectSourceFields, esc } from "./bot-fields";
import { collectBotDeliveryChannels } from "./delivery-ui";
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

export function agentModelLabel(id: string, label: string, models: DetectedAgentCli["models"]): string {
  if (id === "default") return "CLI 默认模型";
  return models.some((model) => model.id !== id && model.label === label) ? `${label}（${id}）` : label;
}

export function botUsesAgent(bot: BotRecord, spec: BotSpec): boolean {
  return normalizeBotType(bot.bot_type) === "agent_task" || spec.sources.some((source) => source.adapter === "agent");
}

export { localModelFields } from "./model-picker";

export function collectSpec(bot: BotRecord, opts?: { dropBlankCustom?: boolean }): BotSpec {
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

  const isLegacy = sources.some((source) => source.adapter === "legacy");
  if (isLegacy) {
    return { ...base, sources };
  }

  const isAgent = botUsesAgent(bot, base);
  const predicates: Predicate[] = [];
  if (!isAgent) {
    const pIdx = new Set<number>();
    document
      .querySelectorAll<HTMLElement>(".pred-metric, .pred-metric-select")
      .forEach((el) => pIdx.add(Number(el.dataset.predIdx)));
    for (const i of Array.from(pIdx).sort((a, b) => a - b)) {
      const selEl = document.querySelector<HTMLSelectElement>(`.pred-metric-select[data-pred-idx="${i}"]`);
      const customEl = document.querySelector<HTMLInputElement>(`.pred-metric-custom[data-pred-idx="${i}"]`);
      const legacyEl = document.querySelector<HTMLInputElement>(`.pred-metric[data-pred-idx="${i}"]`);
      let metric = "";
      if (selEl) {
        if (selEl.value === "__custom__") {
          const typed = (customEl?.value ?? "").trim();
          metric = typed || (opts?.dropBlankCustom ? "" : "__custom__");
        } else {
          metric = selEl.value.trim();
        }
      } else {
        metric = (legacyEl?.value ?? "").trim();
      }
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
  }

  const defaultRoute = emptySpec().routes[0];
  const prevRoute = base.routes[0] ?? defaultRoute;
  const channels = collectBotDeliveryChannels() ?? prevRoute.channels;
  const modeEl = document.querySelector<HTMLSelectElement>("#route-mode");
  const mode: "alerts" | "always" =
    modeEl?.value === "always" ? "always" : modeEl?.value === "alerts" ? "alerts" : (prevRoute.mode === "always" ? "always" : "alerts");
  const dedupeEl = document.querySelector<HTMLSelectElement>("#route-dedupe");
  const dedupe = dedupeEl
    ? dedupeEl.value
    : mode === "always"
      ? (prevRoute.dedupe === "day" ? "day" : "none")
      : (prevRoute.dedupe === "none" ? "fingerprint" : prevRoute.dedupe);
  return {
    sources,
    judge: {
      predicates: isAgent ? base.judge.predicates : predicates,
      on_source_error: base.judge.on_source_error,
    },
    routes: [{ ...defaultRoute, ...prevRoute, mode, dedupe, min_severity: (document.querySelector<HTMLSelectElement>("#route-minsv")?.value ?? prevRoute.min_severity) as Severity, channels }, ...base.routes.slice(1)],
  };
}

export function readLocalModel(prefix: string): LocalModel | null | undefined {
  const cli = document.querySelector<HTMLInputElement>(`#${prefix}-cli`);
  const model = document.querySelector<HTMLInputElement>(`#${prefix}-model`);
  if(!cli || !model) return undefined;
  return cli.value ? {cli_id:cli.value,command:cli.dataset.command ?? "",model:model.value} : null;
}

export function collectBotAgentRuntime(existing: BotConfig): Pick<BotConfig, "agent_runtime" | "agent_runtime_id" | "inherit_agent_runtime"> {
  const runtime = readLocalModel("bot-agent");
  if (runtime === undefined) return { agent_runtime: existing.agent_runtime, agent_runtime_id: existing.agent_runtime_id, inherit_agent_runtime: existing.inherit_agent_runtime };
  return { agent_runtime_id: "", inherit_agent_runtime: false, agent_runtime: runtime };
}

export function collectConnectorsConfig(bot: BotRecord): BotConfig {
  const existing = state.editDraft?.botId === bot.id ? state.editDraft.config ?? bot.config : bot.config;
  const pickedChannels = collectBotDeliveryChannels();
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
    execution: collectExecution(existing),
    avatar: chosenAvatar,
    ...collectBotAgentRuntime(existing),
    notify_channels: pickedChannels ?? existing.notify_channels,
    memory_enabled: memEnabledEl ? memEnabledEl.checked : (existing.memory_enabled ?? true),
    quiet_when_unchanged: quietEl ? quietEl.checked : (existing.quiet_when_unchanged ?? true),
    chain_trigger: chainEnabled
      ? { enabled: true, upstream_bot_id: chainUpstreamEl ? chainUpstreamEl.value : prevChain.upstream_bot_id, when: chainWhenEl ? chainWhenEl.value : (prevChain.when || "on_attention") }
      : { enabled: false, upstream_bot_id: prevChain.upstream_bot_id ?? "", when: prevChain.when || "on_attention" },
  };
}

// Session-only drafts. Do not persist unsaved credentials in Web Storage.
export const edits = new Map<string, EditBotDraft>();
export function rememberEdits(bot: BotRecord): void {
  if (document.querySelector<HTMLElement>(".inspector")?.dataset.inspectorBot !== bot.id) return;
  syncEditDraftFromDom(bot);
  const draft = state.editDraft!;
  draft.config = collectConnectorsConfig(bot);
  draft.spec = collectSpec(bot);
  edits.set(bot.id, structuredClone(draft));
}
