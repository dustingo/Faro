# Faro

跨平台观察系统（Rust Core + CLI + Tauri v2 Desktop GUI）。

**核心设计原则：确定性优先，推理兜底。** 规则处理全量数据，只有规则判不了的那一条才交给模型，裁决结果沉淀成规则缓存 —— 系统随时间越来越便宜、越来越可确定。

> 这不是"给 agent 加个定时器"。两者的区别见 [`docs/09`](docs/09-what-belongs-in-faro.md)：什么任务该进 Faro，以及为什么。

Bot 是**同一种形状**，与垂直领域无关：

```
sources[]  →  judge  →  routes[]
   ↑ observe    ↑ judge    ↑ notify
```

垂直差异只体现在 **Adapter**（怎么取数），不体现在 Bot 上。代码里没有 `match bot.bot_type`。

## 架构概览

```text
faro/
├── Cargo.toml                  # Rust Workspace (crates/core, crates/cli, apps/gui/src-tauri)
├── config/
│   ├── sources.json            # vuln_radar Bot 使用的默认漏洞情报源清单
│   └── prompts/vuln_summary.md # vuln_radar Bot 默认中文摘要 System Prompt
├── crates/
│   ├── core/
│   │   ├── bots/               # 多态 Bot 执行引擎: vuln_radar / rss_digest / http_monitor / ai_brief
│   │   ├── scheduler.rs        # 多任务内置 Cron (支持多选任意类型 Bot、星期与漏跑补偿)
│   │   ├── notifiers.rs        # 本地 Markdown 归档 + 飞书/钉钉/企业微信/通用 Webhook 按日幂等推送
│   │   └── db.rs               # SQLite WAL (bots, bot_runs, schedules, vulnerabilities...)
│   └── cli/                    # Linux / 无头服务器单二进制 CLI (`faro`)
└── apps/
    └── gui/                    # macOS / Windows 桌面端 (左侧 Bot 列表，右侧专属展示与配置)
```

## 内置与可扩展 Bot 类型

1. **高危漏洞雷达（`vuln_radar`，预置默认 Bot `vuln_daily_radar`）**：
   - 漏洞信源多选（CISA KEV / GHSA / Red Hat / NVD / 自定义 RSS / AVD 外部导入）、过去 24H 严格过滤、交叉印证、CVE/CVSS 事实验证与 AVD JSON 导入全部内聚在该 Bot 自身配置中。
2. **RSS 资讯订阅（`rss_digest`）**：
   - 配置多个 RSS / Atom 地址、回溯窗口与关键字，自动抓取并生成结构化文章摘要列表。
3. **接口站点巡检（`http_monitor`）**：
   - 并发拨测多个 HTTP/HTTPS URL、延迟与关键字，支持「仅异常时发送 Webhook 告警」。
4. **AI 定时简报（`ai_brief`）**：
   - 按自定义任务指令抓取参考网页并调用 OpenAI 兼容模型生成每日简报。

## Linux / 服务器端 CLI 使用

```bash
cargo build --release -p faro-cli

# 查看全部 Bot（含类型、状态与描述）
./target/release/faro bots list

# 创建不同类型的 Bot 并加入定时计划
./target/release/faro bots create --id api_probe --name "核心站点巡检" --bot-type http_monitor --params '{"targets":[{"name":"Example","url":"https://example.com","expect_status":200,"keyword":""}],"timeout_seconds":10,"notify_on_failure_only":true}'
./target/release/faro schedules create --id morning --name "早九点联合巡检" --time 09:00 --bots vuln_daily_radar,api_probe

# 启动内置多任务守护进程（无需 crontab）
./target/release/faro daemon --run-now
```

## macOS / Windows 桌面 GUI 使用

```bash
cd apps/gui && npm install && npm run build && cd ../..
cargo run -p faro-gui
```

- 左侧栏：点击 `+` 从 4 类能力模板新建 Bot；底部仅保留 **定时计划**、**全局设置**（代理/超时/SSRF 边界）与 **报告目录**。
- 右侧工作区：根据选中 Bot 类型动态渲染专属的 **结果展示**（漏洞主从视图 / 文章阅读视图 / 巡检表 / 简报全文）与 **参数配置**；关闭主窗口自动退居系统托盘继续执行定时调度。
