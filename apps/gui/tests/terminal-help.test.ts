import test from "node:test";
import assert from "node:assert/strict";
import { terminalHintDetector } from "../src/terminal-help.ts";

test("model rejection split over PTY writes produces a single recovery hint", () => {
  const detect = terminalHintDetector();
  assert.equal(detect("The 'example' model is not supp"), "");
  assert.match(detect("orted when using Codex"), /选择可用模型/);
  assert.equal(detect("not logged in"), "");
});

test("fresh sessions do not retain auth errors or leak details in hints", () => {
  assert.match(terminalHintDetector()("Please set an Auth method"), /登录/);
  assert.match(terminalHintDetector()("no credits remaining"), /额度/);
  assert.doesNotMatch(terminalHintDetector()("Your IP address is not allowed test-private"), /test-private/);
  assert.equal(terminalHintDetector()("Hello from Faro"), "");
});
