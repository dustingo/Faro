# Faro 架构与实现边界

[产品设计](product-direction.md)定义用户流程。本文说明当前桌面端、Rust Core、本机 CLI 和历史记录如何支撑该流程。

## 从 Bot 到运行记录

```text
桌面手动运行 / faro bots run / 下游 Bot       定时调度
               │                               │
            run_bot                        execute_schedule
               │ 获取 Bot 锁                   │ 获取计划锁和 Bot 锁
               └─────────────┬─────────────────┘
                       run_locked_bot
                             │
                      dispatch_bot_run
                             │
                读取 Bot 配置和生效的 BotSpec
                             │
                   执行任务，保存 BotRunRecord
                             │
                  收件箱 / Bot 详情 / 历史记录
```

| 对象 | 责任 |
| --- | --- |
| `BotRecord` / `BotConfig` | 保存身份、启停状态、任务配置和 Bot 自己的模型选择 |
| `BotSpec` | 定义数据源、告警规则和投递规则。普通 AI 或脚本任务只需一条任务来源 |
| `ScheduleRecord` | 保存时间、重复规则、目标 Bot 和最近触发状态。一个计划可以关联多个 Bot |
| `BotRunRecord` | 保存实际运行的起止时间、触发方式、执行状态、错误、结果和投递情况。历史页和 AI 探索以此为依据 |

[手动执行](../crates/core/src/pipeline.rs)与[定时执行](../crates/core/src/scheduler.rs)获取锁后，都会进入 `run_locked_bot`。所有 Bot 均经 [runtime.rs](../crates/core/src/runtime.rs) 调用适配器，保存观察数据、判定规则、按配置投递并写入运行记录。展示面向统一的运行记录。

## 脚本任务

单脚本任务使用 `cli` adapter，命令和逐项参数保存为 `SourceSpec.params` 中的 `script_command` 和 `script_args`。它复用 [tools.rs](../crates/core/src/tools.rs) 的子进程执行入口，使用参数数组、受限的子进程环境、执行超时和输出上限。标准输出与错误输出并发读取，超时后保留已收到的内容。没有另设工作目录时，脚本运行在该 Bot 的运行目录。

命令的退出码、耗时、stdout 和 stderr 随结果保存，stdout 中的 `FARO_METRIC key=value` 行会自动写入观察指标用于阈值告警（详见[指标规范与告警条件](metrics-and-rules.md)）。当作为协作联动下游执行时，自动注入脱敏后的 `FARO_UPSTREAM_*` 环境变量及 `0600` 临时文件（`FARO_UPSTREAM_FILE`、`FARO_UPSTREAM_MD_FILE`），进程结束后自动清理。实现见 [cli.rs](../crates/core/src/adapters/cli.rs)。

## AI 任务和本机模型

桌面端从 PATH 和常见安装位置探测已知 CLI，再用各 CLI 的原生接口读取模型。任务选择随 Bot 持久化，配置包含 CLI 标识、可执行路径和模型 ID。可选择 CLI 默认模型；此时由 CLI 解析实际模型。使用各 CLI 当前的登录状态和配置。

| CLI | 模型目录来源 | 执行与流式能力 |
| --- | --- | --- |
| Claude Code | `list_models` 控制请求 | 后台任务、实时 JSON 流、中途接管与交互追问 |
| Codex | app-server 的 `model/list` | 后台任务、实时 JSON 流、中途接管与交互追问 |
| Gemini CLI | `models --output-format json` | 后台任务、实时 JSON 流、中途接管与交互追问 |
| Antigravity | `agy models` | 后台任务、实时 JSON 流、中途接管与交互追问 |
| Pi | `pi --list-models` | 后台任务、实时 JSON 流、中途接管与交互追问 |
| OpenCode / Cursor Agent / Qwen Code / GitHub Copilot / Kimi Code / Grok CLI / Amp / Droid / Crush / Goose | 原生模型列表或 CLI 默认模型 | 后台自主任务、交互追问 |

Faro 不在应用层对本机 AI CLI 叠加额外沙箱限制，而是直接透传你终端里已登录的账号、工具、MCP 与 Skills；为避免后台定时任务卡在交互审批提示上，无头执行会传入对应 CLI 的原生自动执行参数（如 Claude/Antigravity 的 `--dangerously-skip-permissions`、Codex 的 `--dangerously-bypass-approvals-and-sandbox`、Gemini CLI 的 `--approval-mode yolo`）。因此请仅对可信的任务指令和工作目录配置自动调度。具体参数见 [agent_cli.rs](../crates/core/src/agent_cli.rs)。

[系统提示词](../config/prompts/agent_system.md)约定工作边界与安全、交付格式、可视化块和跨次记忆标记。[AI 适配器](../crates/core/src/adapters/agent.rs)默认超时 5 分钟；Bot 执行环境支持自定义超时（上限 24 小时 / `86400s`），也可显式开启「无超时限制」（`no_timeout = true`，AI 任务与脚本任务均适用，手动停止信号依然即时生效）。

## 实时流、中途接管、结果追问与 AI 搭建工作台

- **运行中实时动作流与终端接管**：后台运行期间，[agent_cli.rs](../crates/core/src/agent_cli.rs) 解析流式事件并通过有界内存环形缓冲（单 Bot 最多 400 条事件 / `128 KiB`，不写入 SQLite）向桌面端推送工具调用与输出增量；[timeline.rs](../apps/gpui/src/views/timeline.rs) 在进度条上方提炼当前动作聚焦条。若会话支持续接，点击「转入终端接管」会先安全取消后台任务（保留 Pi / Claude / Codex / Gemini 等原会话状态），再直接在右侧交互终端中恢复该会话。
- **已完成结果探索**：后端按 Bot ID 和运行 ID 共同读取选中的记录。CLI 和原会话匹配时尝试恢复会话；新会话在临时目录启动，目录包含 `run.md`、完整的 `run.json` 和说明文件。关闭会话时自动清理临时文件，运行记录被删除或裁剪后关闭对应会话。结果底部输入框由 [follow_up.rs](../apps/gpui/src/views/follow_up.rs) 绑定当前快照，探索使用原生 PTY 交互终端（[terminal.rs](../apps/gpui/src/terminal.rs)）。首个问题作为独立参数传给交互 CLI（可能出现在本机进程列表中，请勿在问题中输入密钥）。
- **内置 AI 创建工作台（AI Bot Builder）**：[bot_builder.rs](../crates/core/src/bot_builder.rs) 在独立临时目录写入内置 [搭建 Skill](../config/prompts/bot_builder_skill.md) 与严格脱敏的 `workspace_context.json`（仅含可用 CLI/模型、通知渠道名称和现有 Bot 摘要，不含任何环境变量、密钥或 Webhook URL），并将 `<data_dir>/scripts`（`0700`）作为托管脚本目录交给右侧 PTY 中的本机 AI CLI；桌面端只读监听并校验生成的 `bundle.json`（复用 `faro-bots-v1` 导入校验），用户在左侧预览确认后一键落库。

## 调度、存储和兼容

首次启动只初始化存储，不往数据库预塞示例任务；空工作区由前端展示零污染的快速引导（AI 创建工作台与 3 套基于 `faro-bots-v1` 的只读联动模板，见 [templates.rs](../apps/gpui/src/templates.rs)）。旧配置的全局运行时只用于兼容读取，普通 AI 任务的模型使用 [model_picker.rs](../apps/gpui/src/views/model_picker.rs) 选择并随 Bot 保存。最近使用的组合仅在本机记录 CLI 与模型 ID。

- [scheduler.rs](../crates/core/src/scheduler.rs) 按本机系统时区计算触发时间（时间戳附带 RFC 3339 偏移量）。桌面端和守护进程使用数据库旁的系统文件锁协调运行。SQLite 按触发时段记录每个目标 Bot 的执行尝试，繁忙目标在有效触发窗口内重试。进程中断后，未开始的目标可以继续，可能已产生副作用的任务标为中断。桌面端关闭窗口后继续后台调度，可在设置中开启「登录 macOS 时自动启动」，命令行部署可运行 `faro daemon`。
- [db.rs](../crates/core/src/db.rs) 使用 SQLite（WAL + `incremental` 自动清理模式，并发冷启动经连接打开锁串行化防锁库）保存 Bot、定时计划、观察、判定结果、跨次记忆、概览累计统计与运行记录（含上游触发溯源字段）。默认按 **30 天保留期**（`retention_days = 30`）、**单 Bot 最多 30 条**（`max_runs_per_bot = 30`）与 **256 MB 数据库体积预算**（`max_db_size_mb = 256`）自动裁剪旧记录并执行增量页回收（收藏记录豁免清理，且概览累计计数不受历史裁剪影响）。
- 高级用法可通过「协作联动（上游触发）」组合多 Bot 链路，并配合[指标规范与告警条件](metrics-and-rules.md)配置告警阈值、AI 自主告警判定、按规则冷却与去重投递（支持飞书、钉钉、企业微信、Slack、Discord、Telegram、Bark、推推、通用 Webhook 与本地归档）。
- 配置迁移与分享由 [portability.rs](../crates/core/src/portability.rs) 实现（`faro-bots-v1` 格式），自动脱敏明文敏感环境变量为 `${KEY}`、保留 `${VAR}` 与 `op://` 引用并按拓扑序导出/导入整条联动链。命令行可通过 `faro runs list/show` 与 `faro bots export/import` 排查和迁移。
- HTTP 请求按全局配置限制内网访问。使用出口代理解析域名时，只有代理已配置为阻止私网目标，才应启用「代理限制私网目标」，命令行部署可用 `FARO_PROXY_FILTERS_DESTINATIONS=true`。
- 内置系统提示词在 [config](../config) 中维护。工作目录、数据库和报告的路径可通过 `FARO_DATA_DIR` 等运行配置指定。

## 结果索引和扩展调度

- `bot_runs` 的已读、收藏与摘要通过增量迁移加入。桌面端获取轻量记录索引后在本地筛选分页，打开时按 Bot ID 和运行 ID 读取正文。搜索使用 SQLite 外部内容 FTS5 trigram 索引，并在删除/清理记录时同步维护索引；连接按数据库文件身份缓存复用。自动清理豁免收藏。
- [对比](../apps/gpui/src/views/compare.rs)与 [comparison.rs](../apps/gpui/src/comparison.rs) 在桌面端执行，超长文本保留公共首尾并按块展示中间差异。向模型发送的每条记录最多包含前 6000 个文本单元和 50 个指标。[连接测试和差异分析](../apps/gpui/src/bridge.rs)复用无头文本 CLI，工作目录独立，不继承自定义脚本环境。
- [扩展调度](../crates/core/src/recurrence.rs)把间隔、月度、一次性与数字五段 Cron 转成分钟级触发时段。空规则保持旧的星期计划和日期去重。Cron 支持通配符、列表、范围与步长，日与星期同时指定时取并集。
- [执行环境](../crates/core/src/execution.rs)只重试原生 AI 或单脚本来源。运行锁覆盖等待时间，判断、通知及下游触发在最终结果上执行一次。中断和停止信号会终止重试。
- [桌面交互](../apps/gpui/src/tray.rs)、[开机自启动](../apps/gpui/src/launch_agent.rs)、[应用内更新](../crates/core/src/updater.rs)与[偏好设置](../apps/gpui/src/prefs.rs)负责命令、托盘、系统提醒、自更新与 LaunchAgent 管理。已读和收藏保存在 SQLite，通知偏好、主题、语言、启动更新检查开关与分栏比例保存在本地 `gui_prefs.json` 中，未保存编辑只驻留内存。应用启动时默认异步检查一次 GitHub Releases 并在侧栏轻提示（可在「设置 → 通用」关闭，无任何遥测上报），公证版支持校验 SHA-256 与代码签名后一键原地更新重启。

## 配置保护与版本

[隐私模块](../crates/core/src/privacy.rs)将本地数据库文件与导出文件权限收紧为 `0600`（数据目录 `0700`），避免无正式签名或 CLI/GUI 双入口访问钥匙串带来的重复密码弹窗。Bot 环境变量仅在启动子进程时于内存注入，绝不落盘 `.env`；支持 `${VAR}` 读取宿主机变量或 `op://` 通过 1Password CLI 动态解析密钥，所有敏感值及常见令牌在运行输出、日志、CLI 展示与导出 JSON 中自动脱敏。旧版 `faro-sealed-v1:` 钥匙串封装配置会在首次启动时自动解封迁移一次以保留历史配置。备份和恢复见[维护手册](operations.md)。

## 构建与检查

```bash
bash scripts/guardrails.sh
cargo test --locked --workspace
bash scripts/package-dmg.sh --build --app dist/beta/Faro.app
```

`Cargo.toml` 是版本来源。修改 `[workspace.package]` 版本后执行 `cargo check --workspace` 同步 `Cargo.lock`。公开发布模式需要 `PUBLIC_RELEASE=1`、`CODESIGN_IDENTITY` 和 `NOTARY_PROFILE`，构建将向 Apple 提交公证。仅在具备发布授权及账户时启用。普通构建不会提交。

常规检查见[持续集成工作流](../.github/workflows/acceptance.yml)。[真实模型检查](../scripts/accept-models.py)与[定时调用检查](../scripts/accept-schedules.py)需要显式传入 `--live`，会发出模型请求并可能产生费用。可通过 `FARO_EXCLUDE_CLIS` 设置目录探测时跳过的 CLI ID，多个 ID 用逗号分隔。
