# 实战技巧与常见编排方案

本文整理 Faro 多 Bot 联动、条件静默通知与脚本流水线的实用配法，所有行为均以当前版本核心实现为准。

## 先弄清：下游 Bot 能不能拿到上游输出？

| 下游 Bot 类型 | 能否拿到上游输出 | 实际机制 |
| --- | --- | --- |
| **AI Bot（`agent_task`）** | **可以** | Faro 在触发时自动提取上游异常信息、前 25 条 `findings`，或在没有 `findings` 时提取上游 AI 文本 / 脚本 `stdout`+`stderr` / Markdown 报告（最多 3000 字符），注入下游提示词的 `## 1. 本次上游触发事件` 小节（见 [chain.rs](../crates/core/src/chain.rs) 与 [agent.rs](../crates/core/src/adapters/agent.rs)）。 |
| **脚本 Bot（`cli_task`）** | **可以** | Faro 在触发下游脚本时自动注入脱敏后的环境变量（`FARO_UPSTREAM_BOT_ID`、`FARO_UPSTREAM_BOT_NAME`、`FARO_UPSTREAM_RUN_ID`、`FARO_UPSTREAM_ROOT_RUN_ID`、`FARO_UPSTREAM_STATUS`、`FARO_UPSTREAM_REASON`、`FARO_UPSTREAM_SUMMARY`）以及两个 `0600` 临时文件（`FARO_UPSTREAM_FILE` 为完整 JSON，含 `upstream_metrics`、`upstream_findings`、`upstream_stdout`/`stderr`/`text`；`FARO_UPSTREAM_MD_FILE` 为 Markdown 摘要），脚本退出后自动清理。 |

---

## 方案一：告警二次校验（有原因就静默，没原因就合并发群）

**典型场景**：上游脚本每 5 分钟检查在线 CCU，跌幅超过 1000 时唤起下游 AI 去查是否有「计划内维护公告」；**有公告就静默**，**没公告（或查询失败）就把「上游 CCU 结论 + 下游公告校验结果」一起发到告警群**。

### 1. 上游脚本 Bot（例如 `ccu_check`）

- 在 `stdout` 中同时打印指标和一句话结论，方便下游 AI 直接引用：
  ```text
  当前在线 4200，较 5 分钟前下降 1350（跌幅超过阈值 1000）
  FARO_METRIC ccu_now=4200 ccu_drop=1350
  ```
- 在「告警条件」中添加：`ccu_drop > 1000`（级别选 `high` 或 `critical`）。

### 2. 下游 AI Bot（例如 `ccu_verify`）

推荐直接开启 **AI 自主判定告警级别**（最简单、天然复用「仅异常告警」模式与冷却去重）：

| 配置项 | 推荐值 | 原因 |
| --- | --- | --- |
| 协作联动 | 上游 `ccu_check`，触发条件 **`on_attention`**（或 `on_findings`） | 平时脚本正常不唤起 AI，省 Token。 |
| AI 告警判定 | 开启 **「允许 AI 自主判定告警级别」**（`alert_enabled = true`） | Faro 会自动向提示词追加 `<!-- faro:alert=none\|info\|low\|medium\|high\|critical -->` 说明；输出 `none` 时不产生告警，输出 `high` / `critical` 时自动生成结构化告警。 |
| 投递模式 | **`alerts`（默认：仅异常告警）** + 最低级别 `high` | 无需切到 `always`，还能直接复用「重复告警冷却」避免刷屏。 |

> [!TIP]
> 推送前 Faro 会自动剥离所有 `<!-- faro:* -->` 隐藏注释。如果你希望用「每次运行投递（`always`）+ `memory_enabled` + `<!-- faro:delta=unchanged -->`」做日报静默，旧方案也完全保留。

### 3. 下游 AI 提示词模板（可直接改用）

```markdown
上游刚检测到异常指标，请你立即校验是否存在合法原因（如计划内停机 / 维护公告）：
- 检查来源：（填写公告 URL / 查询接口 / 只读命令）

判定与输出规则：
1. **如果查到覆盖当前时间的维护公告**：
   - 写明公告标题、维护时间窗口与来源链接，标记本次为「计划内维护，已静默」。
   - 回答最末尾输出：`<!-- faro:alert=none -->`
2. **如果未查到维护公告，或查询失败/超时无法确认**：
   - 按以下结构直接输出正文（这段内容会直接推送到告警群）：
     - 第一行一句话结论：`【异常告警】当前无维护公告，疑似非计划波动`
     - `## 上游检测结论`：原样汇总上游传入的指标、数值、跌幅与触发时间。
     - `## 下游公告校验`：说明检查了哪些来源、返回了什么结果（若失败也写清错误原因）。
     - `## 建议动作`：1~2 条排查建议。
   - 回答最末尾输出：`<!-- faro:alert=high -->` 与 `<!-- faro:alert_title=非计划指标异常（无维护公告） -->`
```

---

## 方案二：脚本流水线联动（仅上游成功时交棒）

**典型场景**：本地发布流水线 `构建与测试 → 推送与 Tag → 发布 GitHub Release`。

1. 每一步建成独立的 `cli_task` Bot，共享同一个工作目录 `cwd`。
2. 下游 Bot 的协作联动选择 **`when = "on_success"`**——只要上游非零退出、超时或部分失败，下游自动跳过，避免坏包被推送或发布。
3. 下游脚本可直接通过 `$FARO_UPSTREAM_STATUS`、`$FARO_UPSTREAM_FILE` 与 `$FARO_UPSTREAM_MD_FILE` 读取上游输出和指标；构建产物仍可直接从共享工作目录读取（例如 `Cargo.toml` 版本号、`git status`、`dist/*.sha256`）。
4. 若桌面端或后台守护进程缺少命令行工具路径，在脚本开头显式补全 `PATH`（例如 `export PATH="/opt/homebrew/bin:$HOME/.cargo/bin:/usr/local/bin:$PATH"`）。
5. 涉及私钥、Token 或 `GIT_SSH_COMMAND` 等环境变量时，统一放在 Bot「执行环境」里，敏感凭据推荐使用 `${HOST_VAR}` 或 `op://` 动态引用，不要写进脚本正文或提示词。

---

## 常见踩坑与速查

| 现象 | 排查与解决 |
| --- | --- |
| 同一条异常规则每次巡检都反复告警刷屏 | 在「仅异常 / 命中规则时投递」模式下把「重复告警冷却」设为 15 / 30 / 60 / 360 分钟或「每天最多推送一次」。按「规则 + 对象 + 级别」冷却，持续超标不再刷屏，但级别升级或新规则命中仍立即推送。 |
| 下游 AI 跑成功了，但群里没收到消息 | 检查三件事：① 投递模式是否为 `always`；② 本次投递状态是不是 `skipped_unchanged`（AI 输出了 `delta=unchanged`）；③ 去重是不是设成了 `day`（同日已发过一次）。 |
| AI 明明查到了问题，却因为「和上次一样」没告警 | `memory_enabled = true` 时，系统默认会提醒 AI 对比历史记忆并标 `unchanged`。在提示词里显式写明「只要当前异常未恢复 / 无公告，必须输出 `<!-- faro:delta=changed -->`」。 |
| 联动上游明明有结果，下游 AI 却没看到完整输出 | `build_chain_context` 会截取上游关键信息且上限为 **3000 字符**。尽量让上游脚本把关键结论和 `FARO_METRIC` 精简打印，不要倾倒大段无关构建日志。 |
| 每次发版前都要重新调试下游通知格式 | 先手动单独运行上游看一次保存的 `stdout`，再单独跑下游；也可以在运行报告底部直接用分屏终端追问本机 AI，快速迭代提示词。 |
| 担心外部渠道被测试消息刷屏 | 调试阶段只保留 `file` 本地归档渠道（或关闭外部通知），确认 `delta` 判定和排版符合预期后再打开飞书 / 钉钉 / 推推 / 企微渠道。 |

相关文档：[指标规范与告警条件](metrics-and-rules.md) · [架构与实现边界](10-architecture-overview.md) · [日常运维指南](operations.md)
