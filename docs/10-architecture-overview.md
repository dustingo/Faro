# Faro 架构总述

> 本文描述**当前代码的真实状态**，不是设想。凡未落地的部分单独标注。
> 回答四件事：Bot 是什么、Adapter 是什么、Agent 在哪里、以及 **Bot 之间怎么通信**。

---

## 一、一张图

```
                        ┌──────────────────────────────┐
                        │            Bot               │
                        │  （唯一形态，与垂直领域无关）    │
                        └──────────────────────────────┘
                                    │
        ┌───────────────────────────┼───────────────────────────┐
        │                           │                           │
   ┌────▼─────┐              ┌──────▼──────┐            ┌───────▼──────┐
   │ OBSERVE  │              │    JUDGE    │            │   NOTIFY     │
   │          │              │             │            │              │
   │ 网络 I/O  │  ────────▶   │  纯函数      │  ────────▶ │  路由 + 去重  │
   │ 写 obs    │  observations │ 写 findings │  findings  │  写 deliveries│
   └────┬─────┘              └─────────────┘            └──────────────┘
        │
        │ 由 adapter 决定怎么拿
        │
   ┌────▼────────────────────────────────────────┐
   │  adapters:  http-probe | cli | agent | test  │
   │              （+ legacy 迁移桥）              │
   └──────────────────────────────────────────────┘
```

三段之间**只通过数据库通信**，不通过函数调用传递中间状态。这是整个设计的支点。

---

## 二、Bot 是什么

**Bot 不是一种类型，是一个形状。** 全部字段：

```rust
pub struct BotSpec {
    pub sources: Vec<SourceSpec>,   // 观察什么
    pub judge:   JudgeSpec,         // 什么算跨线
    pub routes:  Vec<RouteSpec>,    // 跨线后告诉谁
    pub health:  HealthSpec,        // 自己不跑也是故障
}
```

**代码里已经没有 `match bot.bot_type` 了。** `dispatch_bot_run` 现在只做一件事：取 `effective_spec()`，然后交给 runtime。旧代码里那个按类型分叉的 `match` 已删除。

`bot_type` 字段还留在表里，但**只用于两件事**：一是旧行迁移时推导 spec，二是 `legacy` 桥接时决定调哪个老实现。它不再是分发轴。

### 四种参数与它们的来历

| 参数 | 来自哪条能力 | 不设会怎样 |
|---|---|---|
| `sources[].every_seconds` | 高频低成本 | 退化成每日一次，失去意义 |
| `judge.predicates[].require_windows` | 抗抖动 | 一次瞬时尖峰就告警，用户立刻不信 |
| `judge.baseline` | 基线对比 | 只会比绝对值，看不出"比昨天这个时候差" |
| `judge.on_source_error = unknown` | 失败即 unknown | 源挂了被读成"没超阈值所以没事" |
| `routes[].dedupe = fingerprint` | 只报变化 | 同一个问题每天重复轰炸 |
| `health.expected_every` | 心跳 | Bot 死了没人知道 |

**没有 `prompt` 字段。** 需要 prompt 的任务应该走 `agent` adapter，而不是成为一个新的 Bot 参数。

---

## 三、Adapter 是什么

Adapter 只回答一个问题：**外面的世界现在长什么样。**

```rust
pub trait Adapter: Send + Sync {
    fn id(&self) -> &'static str;
    fn describe(&self) -> &'static str;
    fn fetch<'a>(&'a self, ctx: &'a AdapterCtx<'a>, source: &'a SourceSpec)
        -> BoxFuture<'a, Result<Vec<RawObservation>>>;
}
```

**它不许做的事**：判定、通知、写 findings。违反这条，回放就失效了。

现有四个：

| adapter | 干什么 | 状态 |
|---|---|---|
| `http-probe` | 探测 URL 状态码与延迟 | ✅ 已实现 |
| `cli` | 执行 Tool 注册表里的 CLI | ✅ 已实现 |
| `agent` | 交给 Agent 运行时 | ✅ 已实现 |
| `test` | 内置自检源 | ✅ 已实现 |
| `legacy` | 桥接旧 pipeline | ⚠️ 临时，待删除 |

### 跨 adapter 的一条约定

任何"被观察的东西失败了"的观察，payload 里必须有一个数值 `failed` 字段（0 或 1）。

这不是随手定的：`judge` 在 Bot 未配置任何谓词时会自动套用一条默认规则 `failed > 0 → High`。没有它，一个什么都没配的 Bot 会在工具报错时返回"ok"——正是这套系统存在要消灭的那种静默成功。

---

## 四、Agent 在哪里

Agent **不是**一个平行物种，是四个 adapter 里的一个。但有三种完全不同的用法，必须区分：

### 用法 1：Agent 当数据源（`agent` adapter）
Bot 要"调研某件事"，agent 去搜、去读、去总结，结果作为一条 observation 落库。
**它的输出仍然要被 judge 判定**——agent 不能绕过流水线。

### 用法 2：Agent 当升级器（`judge.escalate_below`）
规则判不了的条目（置信度低于阈值）交给 agent 裁决。
**这是核心机制，但尚未落地**（`escalate_below` 字段已存在，逻辑在 P5）。
落地后，agent 的裁决要写回缓存，第二次同签名直接命中规则——见 `09` 文档的规则沉淀。

### 用法 3：整个 Bot 就是一次 agent 任务
`agent_task` 类型的旧 Bot，迁移后就是 `sources = [{ adapter: "agent" }]`。它和用法 1 在结构上完全一样，区别只在判定规则是否为空。

**一句话**：Agent 在 Faro 里的地位是**一个可被调用的能力**，不是决策者。它的输出永远只是 observation，必须过 judge。

---

## 五、Tool / MCP / Skill 的调用路径

这三个东西经常被混为一谈，架构上它们的归宿完全不同：

```
┌──────────────┬─────────────────────────────────────────────┐
│              │  谁在调用                                    │
├──────────────┼─────────────────────────────────────────────┤
│ 内置 Adapter  │  不用 Tool。直接编译进二进制，自己实现协议       │
│              │  （阿里云 CDN、NVD、RSS 探针…）                │
├──────────────┼─────────────────────────────────────────────┤
│ CLI Tool     │  deterministic 路径：cli adapter 直接 exec    │
│              │  reasoning 路径：传给 agent，由它自主决定调不调  │
├──────────────┼─────────────────────────────────────────────┤
│ MCP Server   │  只走 reasoning 路径。MCP 是给 LLM 用的协议，  │
│              │  确定性路径不需要它                            │
├──────────────┼─────────────────────────────────────────────┤
│ Skill 目录    │  只走 reasoning 路径。SKILL.md 是给 agent 的   │
│              │  说明书，确定性代码读不懂                      │
└──────────────┴─────────────────────────────────────────────┘
```

### 完整调用链

**确定性路径（CLI）**
```
Bot.sources[{adapter:"cli", params:{steps:[{tool_id:"gh"}]}}]
  → CliAdapter.fetch()
    → db.resolve_bot_tools(bot.config.tool_ids)   取工具定义
    → tools::invoke_tool()                        统一执行入口
        ├─ 检查 allow_exec（未授权 → blocked，不是跳过）
        ├─ env_clear() + 白名单注入（LLM_API_KEY 不会泄漏）
        ├─ tokio::process::Command + 超时强杀
        └─ 截断输出、解析 JSON
    → RawObservation { payload: {status, stdout, failed} }
  → 落库 observations
```

**推理路径（MCP / Skill）**
```
Bot.sources[{adapter:"agent", params:{instruction, tool_ids}}]
  → AgentAdapter.fetch()
    → db.resolve_bot_tools()  → 过滤 enabled && allow_exec
    → 组装 manifest（名称/类型/描述，不含密钥）
    → 写 JSON 到子进程 stdin：
       { instruction, tools: manifest, allowed_tool_ids, max_turns, cwd }
    → python3 config/agent_bridge.py
        ├─ 优先 claude_agent_sdk（进程内，无 CLI 冷启动）
        └─ 降级 claude -p（CLI fork）
    → 逐行读 JSON：{"type":"text"|"error"}
    → RawObservation { payload: {text, error, failed} }
  → 落库 observations
```

**关键安全点**：adapter 只把**它被授权的那部分**工具传给 agent。agent 无法调出 Bot 没绑定的能力，也无法绕过 `allow_exec`。

---

## 六、Bot 之间怎么通信（黑板模型）

这是之前没讲清楚的部分，也是最容易做错的地方。

### 核心决策：**通过库通信，不通过调用通信**

错误做法是让 Bot A 直接调用 Bot B 的函数/RPC。一旦这么做，会立刻得到三个问题：隐式依赖图、环形死锁、以及**无法回放**（A 的结果变了，B 的历史结论就不可复现）。

正确做法是**黑板（blackboard）**：

```
         ┌─────────────────────────────────────┐
         │         observations / findings      │   ← 共享黑板
         └─────────────────────────────────────┘
            ▲        ▲         ▲        │
            │写      │写        │写       │读
         ┌──┴──┐  ┌──┴──┐   ┌──┴──┐  ┌──▼──┐
         │Bot A│  │Bot B│   │Bot C│  │Bot D│
         └─────┘  └─────┘   └─────┘  └─────┘
```

**Bot 之间零直接调用。** 一个 Bot 的产出写进 findings 表，另一个 Bot 读它。

### 四种通信模式

| 模式 | 机制 | 适合 | 状态 |
|---|---|---|---|
| **共享主题** | 两个 Bot 的 adapter 探同一个 target，findings 按 `subject` 合并 | 多角度观察同一对象 | ⚠️ 部分（findings 有 subject，但没有跨 bot 合并视图） |
| **事件触发** | A 产出符合条件的新 finding → 触发 B | 流水线 | ❌ 未实现 |
| **数据引用** | B 运行时读 A 的近期 findings 当输入 | B 需要 A 的结论 | ❌ 未实现 |
| **心跳聚合** | 所有 Bot 的健康状态汇总成"系统是否正常" | 运维总览 | ❌ 未实现 |

**目前只实现了"共享主题"的底层**（`findings.subject` + `fingerprint`），其余三种是 P2/P3 的事。

### 为什么通过库通信能解决那三个问题

- **隐式依赖 → 显式依赖**：B 的 source 里声明 `from_bot: "A"`，依赖写在配置里，画得出图。
- **死锁 → 无死锁**：没有循环等待，只有 DAG + 事件队列。即使 A↔B 互相依赖，也是各自读对方的历史快照，不会卡住。
- **不可回放 → 可回放**：B 的输入是**当时的** findings 快照。要重跑 B 的判定，读那时的 findings 即可，不需要 A 重新跑一遍。

### 与 subagent 的本质区别

| | subagent（agent 产品） | Faro 黑板 |
|---|---|---|
| 调用方式 | 同步调用，等结果 | 异步，各写各的 |
| 中间状态 | 在上下文里 | 在数据库里 |
| 可回放 | 否 | 是 |
| 失败传播 | 编排器要处理 | 各自独立，互不影响 |

**这是 Faro 和 agent 框架在架构上的分水岭。** 不是"我们也有多 agent"，而是"我们的 agent 之间不互相调用"。

---

## 七、数据落库

| 表 | 何时写 | 谁读 | 保留 |
|---|---|---|---|
| `observations` | observe 阶段，**判定之前** | judge（含回放） | 7 天，自动清理 |
| `findings` | judge 阶段 | notify、收件箱 | 永久 |
| `finding_deliveries` | notify 阶段 | 去重判断 | 永久 |
| `bot_runs` | 运行结束 | 历史视图 | 可配上限 |

`observations` 是**回放能力的物理载体**。judge 是只读它的纯函数，所以同一份数据可以拿不同规则反复重算。

---

## 八、运行语义

```
tick
 └─ 对每个到期的 Bot：
     1. observe   —— 逐 source 独立执行，失败只记不改判
                     （一个源挂了不拖累其他源）
     2. judge     —— 纯函数，读 observations，写 findings
     3. notify    —— 按 fingerprint 去重后发送，写 deliveries
     4. 清理      —— observations 超过 7 天的删掉
```

- **状态语义**：`failed` 表示"Bot 没能观察到"，**不是**"观察到了坏消息"。探到一个 500 应该是 `ok` + 一条 High finding。
- **幂等**：同一时间窗重跑，observations 会多写一份，但 findings 按 id upsert，通知按 fingerprint 去重。
- **退避**：❌ 未实现。某源连续失败目前仍会每次重试。
- **补跑**：❌ 未实现。进程停止期间的空档不会自动补齐。

---

## 九、当前实现的边界（诚实清单）

**已落地并测试通过**（33 项测试全绿）：

- 统一 Bot 模型，`bot_type` 分发已删除
- observe / judge / notify 三段分离，observations 先落库
- `judge` 是纯函数（有测试验证"同输入必同输出"）
- **`require_windows`**：连续 N 窗口全部满足才报，单点尖峰被抑制
- **`baseline`**：`previous_run` / `same_time_last_week`，谓词变成相对变化
- **条目级升级**：规则判不了的条目交给模型，攒批 ≤20
- **裁决缓存**：同签名第二次不再调模型（实测：调用次数 1 → 1）
- **推翻降级**：人工推翻 2 次后该裁决不再被信任
- **自动固化**：times_seen ≥3、零推翻、≥7 天 → 提升为硬规则
- **心跳**：超过期望周期 + 宽限未跑，产出 Health finding
- **退避**：源连续失败按 `周期 × 2^n` 退避，上限 1 小时
- **黑板通信**：`bot-findings` adapter 读上游 Bot 的 findings
- **事件触发**：上游产出达标 finding 时触发下游
- **按内容去重**：fingerprint 相同不重发，变化必发
- **通知记账修正**：未真正发送的渠道不再标为已送达
- 5 个 adapter：`http-probe` / `cli` / `agent` / `bot-findings` / `test`
- GUI 三段式配置（数据源 / 判定规则 / 投递）+ 收件箱视图

**需要真实凭证才能验证**：
- `agent` adapter（本机需 claude-agent-sdk 或 claude CLI）
- `LlmEscalator`（需 OpenAI 兼容端点与 key）

**已知缺口**：
- `vuln_radar` / `rss_digest` / `ai_brief` 仍走 `legacy` 桥，collector 未 port 成 adapter
- `corroboration`（跨源印证）字段存在但未参与判定
- `throttle_per_hour` 只存储未执行
- 补跑：进程停机期间的空档不会自动补齐（`is_overdue` 已提供判断，调度器未接）
- 观测使用真实时钟，回放需要注入可控时钟才能精确重演

**未实现**：
- 阿里云 / 腾讯云 / Cloudflare 连接器（CDN 场景的 P5）
- 回放试算界面
- Action（权重调整）

---

## 十、这轮改动的代价

新增：`runtime.rs`（~780 行）、`adapters/`（~560 行）、`escalation.rs`（~330 行）。
删除：`bots/mod.rs` 里按 `bot_type` 分发的 `match`。
GUI：`renderRightInspector` 整体重写为四段式，`collectConnectorsConfig` 拆成 `collectSpec` + 通知配置。

**旧 bot 现在怎么跑**：`vuln_radar` / `rss_digest` / `ai_brief` 通过 `legacy` adapter 走原 pipeline，行为不变。`http_monitor` / `cli_task` / `agent_task` 已真正走新路径。

**验证方式**：33 项单元/集成测试 + CLI 端到端实跑（含两次运行验证去重、通知禁用验证不误记账）+ `dist` 产物逐项比对。

---

## 十一、下一步优先级

1. **collector → adapter 移植**（数天）：删掉 `legacy` 桥，`vuln_radar` 才会真正享受到升级与回放。
2. **`corroboration` 实现**（半天）：字段已在，接上就能用"两源印证"提高置信度。
3. **CDN 连接器**（数天）：`08` 文档 P5，需真实凭证。
4. **回放试算界面**（数天）：`observations` 已支持，缺的是交互。
