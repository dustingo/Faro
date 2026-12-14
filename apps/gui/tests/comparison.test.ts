import { test } from "node:test";
import assert from "node:assert/strict";
import { lineDiff, contentOf } from "../src/comparison.ts";
test("compare preserves unchanged lines, additions and removals", () => {
  assert.deepEqual(lineDiff("a\nx\nb", "a\ny\nb"), [
    [" ", "a"],
    ["-", "x"],
    ["+", "y"],
    [" ", "b"],
  ]);
  for (const [x, y] of [
    ["", "x"],
    ["t", "t"],
    ["a\nb", "b"],
    ["x\n".repeat(2000), "y\n".repeat(2000)],
  ]) {
    const d = lineDiff(x, y);
    assert.equal(
      d
        .filter((r) => r[0] !== "+")
        .map((r) => r[1])
        .join("\n"),
      x,
    );
    assert.equal(
      d
        .filter((r) => r[0] !== "-")
        .map((r) => r[1])
        .join("\n"),
      y,
    );
  }
});
test("metrics distinguish zero and missing, include stderr", () => {
  const result = contentOf({
    output: {
      payload: {
        observations: [
          { payload: { exit_code: 0, custom_metrics: ["disk", "cpu"], disk: 17, stderr: "oops" } },
        ],
      },
    },
  } as any);
  assert.equal(result.metrics.get("exit_code"), 0);
  assert.equal(result.metrics.get("disk"), 17);
  assert.equal(result.metrics.get("cpu"), undefined);
  assert.match(result.text, /oops/);
});

import { newNoticeFilter } from "../src/notice-policy.ts";
test("desktop reminders only cover new runs and ignore deletions, marks and restart", () => {
  const pick = newNoticeFilter();
  const prior = { id: 2, status: "failed" };
  const next = { id: 3, status: "ok" };
  const partial = { id: 4, status: "partial" };
  assert.deepEqual(pick([prior], "all"), []);
  assert.deepEqual(pick([next, prior], "errors"), []);
  assert.deepEqual(pick([partial, next, prior], "errors"), [partial]);
  assert.deepEqual(pick([partial, next, prior], "all"), []);
  assert.deepEqual(pick([prior], "all"), []);
  assert.deepEqual(pick([partial], "all"), []);
  assert.deepEqual(pick([{ id: 5, status: "failed" }], "off"), []);
  assert.deepEqual(pick([{ id: 5, status: "failed" }], "all"), []);
});
