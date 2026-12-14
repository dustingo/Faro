import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { partitionStudioFloors } from "../src/studio/floors.ts";

interface TestBot {
  id: string;
  created_at: string;
  enabled: boolean;
  config: {
    chain_trigger?: {
      enabled?: boolean;
      upstream_bot_id?: string | null;
    } | null;
  };
}

function makeBot(id: string, createdAt: string, enabled = true, upstreamId?: string): TestBot {
  return {
    id,
    created_at: createdAt,
    enabled,
    config: upstreamId
      ? { chain_trigger: { enabled: true, upstream_bot_id: upstreamId } }
      : {},
  };
}

describe("partitionStudioFloors", () => {
  it("hides paused bots from floors while keeping manually running paused bots", () => {
    const bots = [
      makeBot("a", "2026-12-01T01:00:00Z", true),
      makeBot("b", "2026-12-01T02:00:00Z", false),
      makeBot("c", "2026-12-01T03:00:00Z", false),
    ];

    const res = partitionStudioFloors(bots, new Set(["c"]), { c: 100 }, {});
    assert.equal(res.activeCount, 2);
    assert.equal(res.pausedCount, 1);
    assert.equal(res.floors.length, 1);
    assert.deepEqual(res.floors[0].bots.map((b) => b.id), ["c", "a"]);
    assert.equal(res.floors[0].hasRunning, true);
  });

  it("floats running bots and active chains to 1F and splits past 8 per floor", () => {
    const bots = Array.from({ length: 10 }, (_, i) =>
      makeBot(`b${i}`, `2026-12-01T0${i}:00:00Z`, true),
    );

    const res = partitionStudioFloors(bots, new Set(["b9"]), { b9: 500 }, {});
    assert.equal(res.floors.length, 2);
    assert.equal(res.floors[0].label, "1F");
    assert.equal(res.floors[1].label, "2F");
    assert.equal(res.floors[0].bots.length, 8);
    assert.equal(res.floors[1].bots.length, 2);
    assert.equal(res.floors[0].bots[0].id, "b9");
    assert.equal(res.floors[0].hasRunning, true);
    assert.equal(res.floors[1].hasRunning, false);
  });

  it("keeps orchestration chains together on the same floor without splitting across floors", () => {
    const bots: TestBot[] = [];
    for (let i = 0; i < 6; i++) {
      bots.push(makeBot(`s${i}`, `2026-12-01T0${i}:00:00Z`, true));
    }
    // 3-bot chain starts at t=06 -> cannot fit in remaining 2 slots on 1F, so moves intact to 2F
    bots.push(makeBot("chain_root", "2026-12-01T06:00:00Z", true));
    bots.push(makeBot("chain_mid", "2026-12-01T07:00:00Z", true, "chain_root"));
    bots.push(makeBot("chain_leaf", "2026-12-01T08:00:00Z", true, "chain_mid"));

    const res = partitionStudioFloors(bots, new Set(), {}, {});
    assert.equal(res.floors.length, 2);
    assert.deepEqual(
      res.floors[0].bots.map((b) => b.id),
      ["s0", "s1", "s2", "s3", "s4", "s5"],
    );
    assert.deepEqual(
      res.floors[1].bots.map((b) => b.id),
      ["chain_root", "chain_mid", "chain_leaf"],
    );
  });
});
