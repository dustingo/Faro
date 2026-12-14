export interface SortableBot {
  id: string;
  created_at: string;
  config: {
    chain_trigger?: {
      enabled?: boolean;
      upstream_bot_id?: string | null;
    } | null;
  };
}

export interface ActiveRelayLike {
  fromBotId: string;
  toBotId: string;
  phase: string;
  ts: number;
}

export interface OrderedBotGroups<T extends SortableBot> {
  runningRoots: T[];
  idleRoots: T[];
  childrenByParent: Map<string, T[]>;
}

/** Stable default ordering by creation timestamp ascending, breaking ties by id. */
export function compareByCreatedAt(a: SortableBot, b: SortableBot): number {
  return a.created_at.localeCompare(b.created_at) || a.id.localeCompare(b.id);
}

/** Resolve valid upstream bot ID when chaining is enabled and points to an existing different bot. */
export function resolveUpstreamId(bot: SortableBot, botMap: Map<string, SortableBot>): string | null {
  const ct = bot.config?.chain_trigger;
  if (!ct?.enabled) return null;
  const up = ct.upstream_bot_id?.trim() ?? "";
  if (!up || up === bot.id || !botMap.has(up)) return null;
  return up;
}

/**
 * Partition bots/chains into running-first groups sorted by earliest start time,
 * followed by idle groups strictly in creation order.
 */
export function buildOrderedBotGroups<T extends SortableBot>(
  bots: readonly T[],
  runningBots: ReadonlySet<string>,
  runningStartedAt: Readonly<Record<string, number>>,
  activeRelays: Readonly<Record<string, ActiveRelayLike>>,
  groupStartedAt?: Record<string, number>,
): OrderedBotGroups<T> {
  const ordered = bots.slice().sort(compareByCreatedAt);
  const botMap = new Map<string, T>(ordered.map((b) => [b.id, b]));
  const childrenByParent = new Map<string, T[]>();
  const rootBots: T[] = [];

  for (const b of ordered) {
    const up = resolveUpstreamId(b, botMap);
    if (up) {
      const list = childrenByParent.get(up) ?? [];
      list.push(b);
      childrenByParent.set(up, list);
    } else {
      rootBots.push(b);
    }
  }

  const visited = new Set<string>();
  const collectMembers = (rootId: string, out = new Set<string>()): Set<string> => {
    if (out.has(rootId) || visited.has(rootId)) return out;
    visited.add(rootId);
    out.add(rootId);
    for (const child of childrenByParent.get(rootId) ?? []) {
      collectMembers(child.id, out);
    }
    return out;
  };

  const components = new Map<string, Set<string>>();
  for (const r of rootBots) {
    components.set(r.id, collectMembers(r.id));
  }
  for (const b of ordered) {
    if (!visited.has(b.id)) {
      rootBots.push(b);
      components.set(b.id, collectMembers(b.id));
    }
  }

  const relayList = Object.values(activeRelays).filter(
    (r) => r.phase === "relaying" || r.phase === "streaming",
  );

  const runningRoots: T[] = [];
  const idleRoots: T[] = [];
  const groupStartMap = new Map<string, number>();

  for (const r of rootBots) {
    const members = components.get(r.id)!;
    let active = false;
    let candidateTs = Number.MAX_SAFE_INTEGER;

    for (const id of members) {
      if (runningBots.has(id)) {
        active = true;
        const started = runningStartedAt[id];
        if (started !== undefined && started < candidateTs) {
          candidateTs = started;
        }
      }
    }
    for (const relay of relayList) {
      if (members.has(relay.fromBotId) || members.has(relay.toBotId)) {
        active = true;
        if (relay.ts < candidateTs) candidateTs = relay.ts;
      }
    }

    if (active) {
      const persisted = groupStartedAt?.[r.id];
      const effective =
        persisted !== undefined ? Math.min(persisted, candidateTs) : candidateTs;
      if (groupStartedAt) groupStartedAt[r.id] = effective;
      groupStartMap.set(r.id, effective);
      runningRoots.push(r);
    } else {
      if (groupStartedAt) delete groupStartedAt[r.id];
      idleRoots.push(r);
    }
  }

  runningRoots.sort((a, b) => {
    const ta = groupStartMap.get(a.id) ?? Number.MAX_SAFE_INTEGER;
    const tb = groupStartMap.get(b.id) ?? Number.MAX_SAFE_INTEGER;
    return ta - tb || compareByCreatedAt(a, b);
  });

  return { runningRoots, idleRoots, childrenByParent };
}
