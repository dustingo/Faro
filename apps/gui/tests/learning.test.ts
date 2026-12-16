import test from "node:test";
import assert from "node:assert/strict";
import {
  recommendation,
  buildSkillPrompt,
  buildCliPrompt,
  extractScriptBody,
  slugifyLearningName,
  summarizeEvidence,
} from "../src/learning.ts";

const row={bot_id:"a",bot_type:"agent_task",version:"v",runs:100,matched:5,matched_ok:4,matched_days:3};
test("recommend only repeated work on the current version",()=>{
  assert.equal(recommendation(row,[]).candidate,true);
  for(const patch of [{matched:4},{matched_days:2},{matched_ok:3},{bot_type:"cli_task"}]){
    assert.equal(recommendation({...row,...patch},[]).candidate,false);
  }
});
test("suppress repeat suggestions only for the same Bot and version",()=>{
  const saved=[{draft:{bot_id:"a",task_version:"v"}}];
  assert.equal(recommendation(row,saved).candidate,false);
  assert.equal(recommendation({...row,version:"v2"},saved).label,"建议更新");
  assert.equal(recommendation({...row,bot_id:"b"},saved).label,"建议学习");
});

test("buildSkillPrompt and buildCliPrompt embed evidence and interpreter guidance", () => {
  const skill = buildSkillPrompt('{"task_definition":{"bot_name":"demo"}}');
  assert.ok(skill.includes("task_definition"));
  assert.ok(skill.includes("FARO") || skill.includes("events"));
  assert.ok(skill.endsWith('{"task_definition":{"bot_name":"demo"}}'));

  const bash = buildCliPrompt('{"samples":[]}', "bash");
  assert.ok(bash.includes("#!/usr/bin/env bash"));
  assert.ok(bash.includes("FARO_METRIC"));

  const py = buildCliPrompt('{"samples":[]}', "python3");
  assert.ok(py.includes("#!/usr/bin/env python3"));
  assert.ok(py.endsWith('{"samples":[]}'));
});

test("extractScriptBody strips outer markdown code fences safely", () => {
  const fenced = "```bash\n#!/usr/bin/env bash\necho ok\n```";
  assert.equal(extractScriptBody(fenced), "#!/usr/bin/env bash\necho ok");
  const plain = "#!/bin/sh\necho hi";
  assert.equal(extractScriptBody(plain), plain);
});

test("slugifyLearningName normalizes into valid lowercase hyphenated slug", () => {
  assert.equal(slugifyLearningName("faro_push_bot"), "faro-push-bot");
  assert.equal(slugifyLearningName("___My Bot!! v2___"), "my-bot-v2");
  assert.equal(slugifyLearningName("---", "fallback-cli"), "fallback-cli");
});

test("summarizeEvidence parses task_definition metrics and handles invalid JSON", () => {
  const s = summarizeEvidence(JSON.stringify({
    task_definition: {
      working_dir: "/repo",
      env_keys: ["API_KEY", "SSH_CMD"],
      sources: [{ adapter: "cli" }, { adapter: "http-probe" }],
      judge_rules: [{ metric: "failed" }],
    },
    samples: [
      { events: ["requested:Bash: df -h", "completed:command"] },
      { events: ["requested:Read: /etc/hosts"] },
    ],
  }));
  assert.equal(s.hasTaskDefinition, true);
  assert.equal(s.sourceCount, 2);
  assert.equal(s.ruleCount, 1);
  assert.equal(s.sampleCount, 2);
  assert.equal(s.eventCount, 3);
  assert.deepEqual(s.envKeys, ["API_KEY", "SSH_CMD"]);
  assert.equal(s.workingDir, "/repo");

  const empty = summarizeEvidence("not-json");
  assert.equal(empty.hasTaskDefinition, false);
  assert.equal(empty.sampleCount, 0);
});
