import test from "node:test";
import assert from "node:assert/strict";
import { recommendation } from "../src/learning.ts";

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
