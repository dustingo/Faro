import {
  buildOrderedBotGroups,
  type ActiveRelayLike,
  type SortableBot,
} from "../rail-sort.ts";

export const MAX_BOTS_PER_FLOOR = 8;

export interface FloorBucket<T> {
  floorIndex: number;
  label: string;
  bots: T[];
  hasRunning: boolean;
}

export interface StudioFloorPartition<T> {
  floors: FloorBucket<T>[];
  activeCount: number;
  pausedCount: number;
}

/**
 * Partition visible (enabled or currently running) bots into fixed-capacity studio floors (8 per floor).
 * Running bots and active orchestration chains float to 1F, and chain members stay on the same floor.
 */
export function partitionStudioFloors<T extends SortableBot & { enabled: boolean }>(
  bots: readonly T[],
  runningBots: ReadonlySet<string>,
  runningStartedAt: Readonly<Record<string, number>>,
  activeRelays: Readonly<Record<string, ActiveRelayLike>>,
  groupStartedAt?: Record<string, number>,
  maxPerFloor = MAX_BOTS_PER_FLOOR,
): StudioFloorPartition<T> {
  const cap = Math.max(1, maxPerFloor);
  const visible = bots.filter((b) => b.enabled || runningBots.has(b.id));
  const pausedCount = bots.length - visible.length;
  const activeCount = visible.length;

  if (visible.length === 0) {
    return { floors: [], activeCount: 0, pausedCount };
  }

  const ordered = buildOrderedBotGroups(
    visible,
    runningBots,
    runningStartedAt,
    activeRelays,
    groupStartedAt,
  );

  // Collect each root + its chain descendants into an indivisible group in priority order
  const groups: T[][] = [];
  const visited = new Set<string>();
  const collectDfs = (node: T, bucket: T[]) => {
    if (visited.has(node.id)) return;
    visited.add(node.id);
    bucket.push(node);
    for (const child of ordered.childrenByParent.get(node.id) ?? []) {
      collectDfs(child, bucket);
    }
  };

  for (const root of [...ordered.runningRoots, ...ordered.idleRoots]) {
    const group: T[] = [];
    collectDfs(root, group);
    if (group.length > 0) groups.push(group);
  }
  for (const b of visible) {
    if (!visited.has(b.id)) {
      const group: T[] = [];
      collectDfs(b, group);
      if (group.length > 0) groups.push(group);
    }
  }

  // Pack chain groups cleanly onto floors without splitting chains across floor boundaries
  const buckets: T[][] = [];
  let current: T[] = [];

  for (const group of groups) {
    if (group.length <= cap) {
      if (current.length > 0 && current.length + group.length > cap) {
        buckets.push(current);
        current = [];
      }
      current.push(...group);
      if (current.length === cap) {
        buckets.push(current);
        current = [];
      }
    } else {
      // Single giant chain exceeding floor capacity: start fresh and slice across consecutive floors
      if (current.length > 0) {
        buckets.push(current);
        current = [];
      }
      for (let i = 0; i < group.length; i += cap) {
        buckets.push(group.slice(i, i + cap));
      }
    }
  }
  if (current.length > 0) {
    buckets.push(current);
  }

  const floors: FloorBucket<T>[] = buckets.map((floorBots, idx) => ({
    floorIndex: idx,
    label: `${idx + 1}F`,
    bots: floorBots,
    hasRunning: floorBots.some((b) => runningBots.has(b.id)),
  }));

  return { floors, activeCount, pausedCount };
}
