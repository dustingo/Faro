import type { BotRecord, BotRunRecord } from "./api";
import { esc } from "./bot-fields";
import { icon, renderBotAvatar } from "./icons";
import { t, type UiLanguage } from "./i18n";

export interface ChainRelayState {
  fromBotId: string;
  toBotId: string;
  phase: "relaying" | "streaming" | "done" | "skipped";
  reason: string;
  itemCount: number;
  ts: number;
}

export interface NodePulseState {
  phase: "sending" | "receiving" | "done" | "skipped";
  ts: number;
}

export interface ChainUiContext {
  language: UiLanguage;
  bots: BotRecord[];
  runningBots: Set<string>;
  replayingBots: Set<string>;
  latestRuns: Record<string, BotRunRecord>;
  activeRelays: Record<string, ChainRelayState>;
  nodePulse: Record<string, NodePulseState>;
  render: () => void;
  runStatusLabel: (status: string) => string;
}

let replayTimers: number[] = [];

export function clearReplayTimers(): void {
  for (const id of replayTimers) window.clearTimeout(id);
  replayTimers = [];
}

export function chainWhenLabel(when: string | undefined, language: UiLanguage): string {
  switch (when) {
    case "on_findings":
      return language === "en-US" ? "On findings" : "有新发现";
    case "on_failure":
      return language === "en-US" ? "On failure" : "失败时";
    case "always":
      return language === "en-US" ? "Always" : "完成后";
    default:
      return language === "en-US" ? "On alert" : "异常时";
  }
}

export function validChainUpstream(bot: BotRecord, botMap: Map<string, BotRecord>): string | null {
  const tr = bot.config.chain_trigger;
  if (!tr || !tr.enabled) return null;
  const up = tr.upstream_bot_id.trim();
  if (!up || up === bot.id || !botMap.has(up)) return null;
  return up;
}

export function wouldFormChainCycle(bots: BotRecord[], candidateId: string, upstreamId: string): boolean {
  if (!upstreamId || upstreamId === candidateId) return true;
  const botMap = new Map(bots.map((b) => [b.id, b]));
  const seen = new Set<string>([candidateId]);
  let cur: string | null = upstreamId;
  while (cur) {
    if (seen.has(cur)) return true;
    seen.add(cur);
    const b = botMap.get(cur);
    cur = b ? validChainUpstream(b, botMap) : null;
  }
  return false;
}

export function collectChainGraph(
  bots: BotRecord[],
  anchor: BotRecord
): { levels: BotRecord[][]; root: BotRecord; nodeCount: number } | null {
  const botMap = new Map(bots.map((b) => [b.id, b]));
  const childrenMap = new Map<string, BotRecord[]>();
  for (const b of bots) {
    const up = validChainUpstream(b, botMap);
    if (up) {
      const arr = childrenMap.get(up) ?? [];
      arr.push(b);
      childrenMap.set(up, arr);
    }
  }

  let root = anchor;
  const guard = new Set<string>([root.id]);
  while (true) {
    const up = validChainUpstream(root, botMap);
    if (!up || guard.has(up)) break;
    guard.add(up);
    const parent = botMap.get(up);
    if (!parent) break;
    root = parent;
  }

  const hasUpstream = root.id !== anchor.id;
  const hasChildren = (childrenMap.get(root.id) ?? []).length > 0;
  if (!hasUpstream && !hasChildren) return null;

  const levels: BotRecord[][] = [];
  const visited = new Set<string>();
  let frontier: BotRecord[] = [root];
  while (frontier.length > 0 && levels.length < 5) {
    levels.push(frontier);
    frontier.forEach((b) => visited.add(b.id));
    const next: BotRecord[] = [];
    for (const parent of frontier) {
      for (const child of childrenMap.get(parent.id) ?? []) {
        if (!visited.has(child.id)) {
          visited.add(child.id);
          next.push(child);
        }
      }
    }
    frontier = next;
  }

  const nodeCount = levels.reduce((acc, col) => acc + col.length, 0);
  return nodeCount > 1 ? { levels, root, nodeCount } : null;
}

function isBotSpinning(ctx: ChainUiContext, botId: string): boolean {
  return ctx.runningBots.has(botId) || ctx.replayingBots.has(botId);
}

export function renderChainStage(bot: BotRecord, ctx: ChainUiContext): string {
  const graph = collectChainGraph(ctx.bots, bot);
  if (!graph) return "";

  const allNodes = graph.levels.flat();
  const botMap = new Map(ctx.bots.map((b) => [b.id, b]));
  const activeRelaysInChain = Object.values(ctx.activeRelays).filter(
    (r) => allNodes.some((n) => n.id === r.fromBotId) && allNodes.some((n) => n.id === r.toBotId)
  );
  const anyNodeRunning = allNodes.some((n) => ctx.runningBots.has(n.id));
  const anyNodeReplaying = allNodes.some((n) => ctx.replayingBots.has(n.id));
  const liveRelay = activeRelaysInChain.find((r) => r.phase === "relaying" || r.phase === "streaming");
  const doneRelay = activeRelaysInChain.find((r) => r.phase === "done");
  const isLive = Boolean(liveRelay || anyNodeRunning || anyNodeReplaying);

  const headStatus = liveRelay
    ? `<span class="chain-live-badge"><span class="chain-live-dot"></span><span>${esc(liveRelay.reason || t("传递信号"))}</span></span>`
    : anyNodeReplaying
      ? `<span class="chain-live-badge"><span class="chain-live-dot"></span><span>${t("正在回放…")}</span></span>`
      : anyNodeRunning
        ? `<span class="chain-live-badge"><span class="chain-live-dot"></span><span>${t("协同流转中…")}</span></span>`
        : doneRelay
          ? `<span class="chain-done-badge">✓ ${t("已协同完成")}</span>`
          : `<span class="chain-idle-badge">${t("待命")} · ${graph.nodeCount} Bot</span>`;

  const renderNodeCard = (n: BotRecord): string => {
    const isCurrent = n.id === bot.id;
    const isSpinning = isBotSpinning(ctx, n.id);
    const pulse = ctx.nodePulse[n.id];
    const latest = ctx.latestRuns[n.id];
    const delta = (latest?.output.payload as { delta?: string } | undefined)?.delta;
    const isUnchanged = delta === "unchanged";

    let statusText = n.enabled ? t("待命") : t("已暂停");
    if (ctx.runningBots.has(n.id)) statusText = t("正在执行");
    else if (ctx.replayingBots.has(n.id)) statusText = t("正在回放…");
    else if (pulse?.phase === "sending") statusText = t("传递信号");
    else if (pulse?.phase === "receiving") statusText = t("接收协同");
    else if (pulse?.phase === "done") statusText = t("已协同完成");
    else if (isUnchanged) statusText = t("无变化静默");
    else if (latest?.finished_at) statusText = ctx.runStatusLabel(latest.status);

    const classes = [
      "chain-node",
      isCurrent ? "is-current" : "",
      isSpinning ? "is-running" : "",
      pulse ? `is-${pulse.phase}` : "",
      !n.enabled ? "is-paused" : "",
    ]
      .filter(Boolean)
      .join(" ");

    return `
      <button type="button" class="${classes}" data-select-bot="${esc(n.id)}" title="${esc(n.name)}">
        <span class="chain-node-avatar-wrap">
          <span class="chain-node-ring" aria-hidden="true"></span>
          <span class="chain-node-shockwave" aria-hidden="true"></span>
          <span class="chain-node-shockwave delay" aria-hidden="true"></span>
          ${renderBotAvatar(n.config.avatar, 26)}
        </span>
        <span class="chain-node-meta">
          <span class="chain-node-name">${esc(n.name)}</span>
          <span class="chain-node-status">${esc(statusText)}</span>
        </span>
      </button>
    `;
  };

  const renderConduitTo = (target: BotRecord): string => {
    const parentId = validChainUpstream(target, botMap) ?? "";
    const relay = parentId ? ctx.activeRelays[`${parentId}->${target.id}`] : undefined;
    const parentRunning = parentId ? isBotSpinning(ctx, parentId) : false;
    const childRunning = isBotSpinning(ctx, target.id);
    const phase = relay?.phase ?? (parentRunning || childRunning ? "streaming" : "idle");

    let pillText = chainWhenLabel(target.config.chain_trigger?.when, ctx.language);
    if (relay?.phase === "relaying") {
      pillText = `⚡ ${relay.itemCount > 0 ? `${relay.itemCount} 条信号` : t("传递信号")}`;
    } else if (relay?.phase === "streaming") {
      pillText = `▶ ${t("接收协同")}`;
    } else if (relay?.phase === "done") {
      pillText = `✓ ${t("已协同完成")}`;
    } else if (relay?.phase === "skipped") {
      pillText = `${t("跳过")}`;
    }

    return `
      <div class="chain-conduit is-${phase}">
        <span class="chain-conduit-pill">${esc(pillText)}</span>
        <svg class="chain-conduit-svg" viewBox="0 0 112 32" preserveAspectRatio="none" aria-hidden="true">
          <path class="conduit-track" d="M 4 16 L 102 16" />
          <path class="conduit-stream" d="M 4 16 L 102 16" />
          <polygon class="conduit-arrow" points="100,11 110,16 100,21" />
          <g class="conduit-comet comet-a">
            <circle class="comet-halo" cx="0" cy="16" r="7" />
            <circle class="comet-core" cx="0" cy="16" r="3" />
          </g>
          <g class="conduit-comet comet-b">
            <circle class="comet-halo" cx="0" cy="16" r="5" />
            <circle class="comet-core" cx="0" cy="16" r="2.2" />
          </g>
        </svg>
      </div>
    `;
  };

  const flowHtml = graph.levels
    .map((col, idx) => {
      if (idx === 0) {
        return `<div class="chain-col">${col.map((n) => renderNodeCard(n)).join("")}</div>`;
      }
      return `
        <div class="chain-stage-step">
          <div class="chain-conduit-stack">
            ${col.map((target) => renderConduitTo(target)).join("")}
          </div>
          <div class="chain-col">
            ${col.map((n) => renderNodeCard(n)).join("")}
          </div>
        </div>
      `;
    })
    .join("");

  const replayDisabled = anyNodeRunning || anyNodeReplaying;
  return `
    <section class="chain-stage ${isLive ? "chain-stage--live" : ""}" aria-label="${esc(t("协作链路"))}">
      <div class="chain-stage-head">
        <span class="chain-stage-title">${icon("spark", 13)}<span>${t("协作链路")}</span></span>
        <div style="display:flex;align-items:center;gap:8px">
          ${headStatus}
          <button id="btn-replay-chain" type="button" class="btn btn-ghost chain-replay-btn" ${replayDisabled ? "disabled" : ""}>
            ${anyNodeReplaying ? t("正在回放…") : `▶ ${t("回放协作")}`}
          </button>
        </div>
      </div>
      <div class="chain-flow">${flowHtml}</div>
    </section>
  `;
}

function shouldReplayEdgeTrigger(
  parent: BotRecord,
  child: BotRecord,
  latestRuns: Record<string, BotRunRecord>
): boolean {
  const run = latestRuns[parent.id];
  if (!run) return true;
  const when = child.config.chain_trigger?.when ?? "on_attention";
  const delta = (run.output.payload as { delta?: string } | undefined)?.delta;
  const isFailure = run.status === "failed" || run.status === "partial" || run.all_sources_failed;
  const hasFindings = run.focus_count + run.secondary_count > 0;
  const agentChanged = run.status === "ok" && delta === "changed";
  if (when === "always") return true;
  if (when === "on_failure") return isFailure;
  if (when === "on_findings") return hasFindings || agentChanged;
  return run.focus_count > 0 || isFailure || agentChanged;
}

/** Replay the chain animation using actual node topology and latest-run deltas without running Bots. */
export function startChainReplay(bot: BotRecord, ctx: ChainUiContext): void {
  const graph = collectChainGraph(ctx.bots, bot);
  if (!graph) return;
  clearReplayTimers();
  ctx.replayingBots.clear();

  const allNodes = graph.levels.flat();
  const botMap = new Map(ctx.bots.map((b) => [b.id, b]));
  for (const n of allNodes) {
    delete ctx.nodePulse[n.id];
    const up = validChainUpstream(n, botMap);
    if (up) delete ctx.activeRelays[`${up}->${n.id}`];
  }

  const ts = Date.now();
  let tOffset = 0;
  let activeParents = new Set<string>([graph.root.id]);

  // Step 0: spin root node
  ctx.replayingBots.add(graph.root.id);
  ctx.render();

  for (let levelIdx = 1; levelIdx < graph.levels.length; levelIdx++) {
    const parentsSnapshot = new Set(activeParents);
    const col = graph.levels[levelIdx];
    const nextActive = new Set<string>();
    const hops = col
      .map((child) => {
        const upId = validChainUpstream(child, botMap);
        const parent = upId ? botMap.get(upId) : undefined;
        if (!parent || !parentsSnapshot.has(parent.id)) return null;
        const fires = shouldReplayEdgeTrigger(parent, child, ctx.latestRuns);
        if (fires) nextActive.add(child.id);
        return { parent, child, fires };
      })
      .filter((x): x is { parent: BotRecord; child: BotRecord; fires: boolean } => x !== null);

    if (!hops.length) break;

    tOffset += 550;
    replayTimers.push(
      window.setTimeout(() => {
        for (const { parent, child, fires } of hops) {
          ctx.replayingBots.delete(parent.id);
          const edgeKey = `${parent.id}->${child.id}`;
          if (fires) {
            ctx.nodePulse[parent.id] = { phase: "sending", ts };
            ctx.nodePulse[child.id] = { phase: "receiving", ts };
            ctx.activeRelays[edgeKey] = {
              fromBotId: parent.id,
              toBotId: child.id,
              phase: "relaying",
              reason: t("正在回放…"),
              itemCount: Math.max(1, ctx.latestRuns[parent.id]?.focus_count ?? 1),
              ts,
            };
          } else {
            ctx.nodePulse[parent.id] = { phase: "done", ts };
            ctx.activeRelays[edgeKey] = {
              fromBotId: parent.id,
              toBotId: child.id,
              phase: "skipped",
              reason: t("无变化静默"),
              itemCount: 0,
              ts,
            };
          }
        }
        ctx.render();
      }, tOffset)
    );

    const activeHops = hops.filter((h) => h.fires);
    if (activeHops.length) {
      tOffset += 780;
      replayTimers.push(
        window.setTimeout(() => {
          for (const { parent, child } of activeHops) {
            delete ctx.nodePulse[parent.id];
            const cur = ctx.activeRelays[`${parent.id}->${child.id}`];
            if (cur) cur.phase = "streaming";
            ctx.replayingBots.add(child.id);
          }
          ctx.render();
        }, tOffset)
      );
    }

    activeParents = nextActive;
  }

  tOffset += 750;
  replayTimers.push(
    window.setTimeout(() => {
      for (const n of allNodes) {
        ctx.replayingBots.delete(n.id);
        const up = validChainUpstream(n, botMap);
        if (up) {
          const edge = ctx.activeRelays[`${up}->${n.id}`];
          if (edge && edge.phase !== "skipped") edge.phase = "done";
        }
        if (ctx.nodePulse[n.id]) ctx.nodePulse[n.id] = { phase: "done", ts };
      }
      ctx.render();
    }, tOffset)
  );

  tOffset += 1600;
  replayTimers.push(
    window.setTimeout(() => {
      for (const n of allNodes) {
        if (ctx.nodePulse[n.id]?.ts === ts) delete ctx.nodePulse[n.id];
        const up = validChainUpstream(n, botMap);
        if (up && ctx.activeRelays[`${up}->${n.id}`]?.ts === ts) {
          delete ctx.activeRelays[`${up}->${n.id}`];
        }
      }
      ctx.render();
    }, tOffset)
  );
}
