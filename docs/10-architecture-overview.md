# Faro 架构与实现边界

[产品方向](product-direction.md)定义用户流程。本文说明当前桌面端、Rust Core、本机 CLI 和历史记录如何支撑该流程。

## 从 Bot 到运行记录

```text
桌面「立即运行」 / 定时调度 / faro bots run
                         │
                         ▼
                     run_bot
                         │
                         ▼
           读取 Bot 配置和生效的 BotSpec
                         │
                         ▼
            执行任务、保存单次 BotRunRecord
                         │
                         ▼
                  最近结果 / 运行历史
                         │
                  用户主动发送问题
                         ▼
            读取选中的记录，以文本模式调用模型
```

| 对象 | 责任 |
| --- | --- |
| `BotRecord` / `BotConfig` | 保存身份、启停状态、任务配置和 Bot 自己的模型选择 |
| `BotSpec` | 定义数据源、判定规则、投递规则和健康检查。普通 AI 或脚本任务只需一条任务来源 |
| `ScheduleRecord` | 保存触发时间、重复星期和目标 Bot。新建时的每日计划使用单 Bot 目标，多 Bot 共享计划也可管理 |
| `BotRunRecord` | 保存实际运行的起止时间、触发方式、执行状态、错误、结果和投递情况。历史页和 AI 探索以此为依据 |

手动与定时入口进入 [pipeline.rs](../crates/core/src/pipeline.rs) 的 `run_bot`。常规 Bot 由 [runtime.rs](../crates/core/src/runtime.rs) 运行：执行 adapter、保留原始观察、判定、按配置投递，最终写入运行记录。漏洞雷达、RSS 和 AI 简报的兼容模板仍可经 [bots/mod.rs](../crates/core/src/bots/mod.rs) 的 `legacy` 路径执行。展示面向统一的运行记录，同时保留各模板专用视图。

## 脚本任务

新建的单脚本任务使用 `cli` adapter，命令和逐项参数保存为 `SourceSpec.params` 中的 `script_command` 和 `script_args`。它复用 [tools.rs](../crates/core/src/tools.rs) 的进程执行入口，使用参数数组、受限的子进程环境、执行超时和输出上限。没有另设工作目录时，脚本运行在该 Bot 的运行目录。

命令的退出码、耗时、stdout 和 stderr 随结果保存。单脚本非零退出标为失败，并保留进程已产生的输出。已有的 `steps` 仍可调用注册工具，其工具绑定与执行许可由原有流程检查。实现见 [cli.rs](../crates/core/src/adapters/cli.rs)。

## AI 任务和本机模型

桌面端从 PATH 和常见安装位置探测已知 CLI，再用各 CLI 的原生接口读取模型。任务选择随 Bot 持久化，配置包含 CLI 标识、可执行路径和模型 ID。可选择 CLI 默认模型；此时由 CLI 解析实际模型。使用各 CLI 当前的登录状态和配置。

| CLI | 模型目录来源 | 执行能力 |
| --- | --- | --- |
| Claude Code | `list_models` 控制请求 | 受限文本任务、交互探索 |
| Codex | app-server 的 `model/list` | 受限文本任务、交互探索 |
| Gemini CLI | `models --output-format json` | 受限文本任务、交互探索 |
| Antigravity | `agy models` | 交互探索 |
| Pi | `pi --list-models` | 受限文本任务、交互探索 |
| OpenCode | `opencode models` | 目录探测 |

后台 AI 任务由 Rust 直接启动本机 CLI。Faro 使用各 CLI 的权限控制限制命令执行、文件操作和工具加载，默认 5 分钟超时，可通过任务参数 `timeout_seconds` 调整。需要更广权限时，用户可打开交互探索，由所选 CLI 处理权限。已有显式配置的自定义桥接脚本仍由该脚本负责权限。目录探测与启动参数见 [agent_cli.rs](../crates/core/src/agent_cli.rs)。

## 结果探索

后端按 Bot ID 和运行 ID 共同读取选中的记录。CLI 和原会话匹配时尝试恢复会话。新会话在临时目录启动，目录包含 `run.md`、完整的 `run.json` 和提供上下文的说明文件。关闭会话时 Faro 清理其临时文件。运行记录被删除或裁剪后，桌面端关闭对应的会话。

探索使用所选 CLI 的交互终端。CLI 可访问会话工作目录，按其账号配置发送内容，并遵循自身的交互权限设置。当前实现见 [Tauri 命令注册与处理](../apps/gui/src-tauri/src/lib.rs)。

## 调度、存储和兼容

- [scheduler.rs](../crates/core/src/scheduler.rs) 按北京时间计算触发时间。定时计划支持按星期选择，桌面端和守护进程使用数据库旁的系统文件锁协调运行。SQLite 按日期记录每个目标 Bot 的执行尝试，繁忙目标在有效触发窗口内重试。进程中断后，未开始的目标可以继续，可能已产生副作用的任务标为中断。桌面端关闭窗口后继续后台调度，命令行部署可运行 `faro daemon`。
- 配置了期望运行周期的 Bot 逾期后会出现在「待关注」，守护进程也会记录状态变化。
- [db.rs](../crates/core/src/db.rs) 使用 SQLite 保存 Bot、定时计划、观察、判定结果与运行记录。运行记录按每个 Bot 的保留设置清理，相关输出随运行记录保存。
- 高级用法可通过 `bot-findings` adapter 读取其他 Bot 已保存的结论，或使用判定、投递和模型裁决。普通脚本和 AI 任务沿用简化的创建与结果查看流程。
- HTTP 请求按全局配置限制内网访问。使用出口代理解析域名时，只有代理已配置为阻止私网目标，才应启用「代理限制私网目标」，命令行部署可用 `FARO_PROXY_FILTERS_DESTINATIONS=true`。
- 预置数据源和内置提示词在 [config](../config) 中维护。工作目录、数据库和报告的路径可通过 `FARO_DATA_DIR` 等运行配置指定。

## 验证方式

- `cargo test --workspace` 覆盖运行、调度、记录读取和模型选择。脚本回归用例校验定时执行产生的失败状态、退出码和保存日志。
- `npm --prefix apps/gui run build` 校验桌面前端。
- 桌面验收按[产品方向中的两个场景](product-direction.md#验收场景)从创建走到查看。核对历史追问上下文时，可使用隔离数据库和测试 CLI，确认发出的请求对应选中的记录。
