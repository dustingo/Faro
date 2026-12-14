import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { buildOrderedBotGroups, type SortableBot } from "../src/rail-sort.ts";

function makeBot(id: string, createdAt: string, upstreamId?: string): SortableBot {
  return {
    id,
    created_at: createdAt,
    config: upstreamId
      ? { chain_trigger: { enabled: true, upstream_bot_id: upstreamId } }
      : {},
  };
}

describe("buildOrderedBotGroups", () => {
  it("orders idle bots and chain children strictly by creation order", () => {
    const bots = [
      makeBot("d", "2026-12-01T04:00:00Z"),
      makeBot("b", "2026-12-01T02:00:00Z"),
      makeBot("c2", "2026-12-01T03:02:00Z", "c"),
      makeBot("a", "2026-12-01T01:00:00Z"),
      makeBot("c1", "2026-12-01T03:01:00Z", "c"),
      makeBot("c", "2026-12-01T03:00:00Z"),
    ];

    const res = buildOrderedBotGroups(bots, new Set(), {}, {});
    assert.deepEqual(res.runningRoots.map((b) => b.id), []);
    assert.deepEqual(res.idleRoots.map((b) => b.id), ["a", "b", "c", "d"]);
    assert.deepEqual(
      res.childrenByParent.get("c")?.map((b) => b.id),
      ["c1", "c2"],
    );
  });

  it("floats a running bot to top and restores its original creation slot after finishing", () => {
    const bots = [
      makeBot("a", "2026-12-01T01:00:00Z"),
      makeBot("b", "2026-12-01T02:00:00Z"),
      makeBot("c", "2026-12-01T03:00:00Z"),
      makeBot("d", "2026-12-01T04:00:00Z"),
    ];

    const running = buildOrderedBotGroups(bots, new Set(["c"]), { c: 1000 }, {});
    assert.deepEqual(running.runningRoots.map((b) => b.id), ["c"]);
    assert.deepEqual(running.idleRoots.map((b) => b.id), ["a", "b", "d"]);

    // After C completes while D runs, C returns between B and D rather than dropping to the end.
    const nextRun = buildOrderedBotGroups(bots, new Set(["d"]), { d: 2000 }, {});
    assert.deepEqual(nextRun.runningRoots.map((b) => b.id), ["d"]);
    assert.deepEqual(nextRun.idleRoots.map((b) => b.id), ["a", "b", "c"]);
  });

  it("orders multiple concurrent running bots by earliest execution start time", () => {
    const bots = [
      makeBot("a", "2026-12-01T01:00:00Z"),
      makeBot("b", "2026-12-01T02:00:00Z"),
      makeBot("c", "2026-12-01T03:00:00Z"),
      makeBot("d", "2026-12-01T04:00:00Z"),
    ];

    const res = buildOrderedBotGroups(
      bots,
      new Set(["b", "d", "a"]),
      { d: 1000, b: 2000, a: 3000 },
      {},
    );
    assert.deepEqual(res.runningRoots.map((b) => b.id), ["d", "b", "a"]);
    assert.deepEqual(res.idleRoots.map((b) => b.id), ["c"]);
  });

  it("floats an entire orchestration chain when a downstream node or active relay runs", () => {
    const bots = [
      makeBot("solo1", "2026-12-01T01:00:00Z"),
      makeBot("chain_root", "2026-12-01T02:00:00Z"),
      makeBot("chain_leaf", "2026-12-01T02:01:00Z", "chain_root"),
      makeBot("solo2", "2026-12-01T03:00:00Z"),
    ];

    const leafRunning = buildOrderedBotGroups(bots, new Set(["chain_leaf"]), { chain_leaf: 500 }, {});
    assert.deepEqual(leafRunning.runningRoots.map((b) => b.id), ["chain_root"]);
    assert.deepEqual(leafRunning.idleRoots.map((b) => b.id), ["solo1", "solo2"]);

    const relaying = buildOrderedBotGroups(
      bots,
      new Set(),
      {},
      { "chain_root->chain_leaf": { fromBotId: "chain_root", toBotId: "chain_leaf", phase: "relaying", ts: 600 } },
    );
    assert.deepEqual(relaying.runningRoots.map((b) => b.id), ["chain_root"]);
  });

  it("keeps chain start time stable across upstream-to-downstream handoffs and clears it when done", () => {
    const bots = [
      makeBot("chain_root", "2026-12-01T01:00:00Z"),
      makeBot("chain_child", "2026-12-01T01:01:00Z", "chain_root"),
      makeBot("concurrent_solo", "2026-12-01T02:00:00Z"),
    ];
    const groupStartedAt: Record<string, number> = {};

    // t=100: chain_root starts first.
    const step1 = buildOrderedBotGroups(bots, new Set(["chain_root"]), { chain_root: 100 }, {}, groupStartedAt);
    assert.deepEqual(step1.runningRoots.map((b) => b.id), ["chain_root"]);
    assert.equal(groupStartedAt["chain_root"], 100);

    // t=200: concurrent_solo starts later.
    // t=300: chain_root hands off to chain_child; chain still started at t=100 so stays above concurrent_solo.
    const step2 = buildOrderedBotGroups(
      bots,
      new Set(["concurrent_solo", "chain_child"]),
      { concurrent_solo: 200, chain_child: 300 },
      {},
      groupStartedAt,
    );
    assert.deepEqual(step2.runningRoots.map((b) => b.id), ["chain_root", "concurrent_solo"]);
    assert.equal(groupStartedAt["chain_root"], 100);

    // Chain completes; concurrent_solo still runs and groupStartedAt["chain_root"] clears.
    const step3 = buildOrderedBotGroups(
      bots,
      new Set(["concurrent_solo"]),
      { concurrent_solo: 200 },
      {},
      groupStartedAt,
    );
    assert.deepEqual(step3.runningRoots.map((b) => b.id), ["concurrent_solo"]);
    assert.deepEqual(step3.idleRoots.map((b) => b.id), ["chain_root"]);
    assert.equal(groupStartedAt["chain_root"], undefined);
  });
});
