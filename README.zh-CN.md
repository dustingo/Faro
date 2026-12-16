<div align="center">

# Faro

**让本地脚本和 AI 组队值守**

平时跑轻量脚本巡检，发现异常再自动拉起 AI 排查，随时分屏追问，还能把常用套路存成 Skill。

[在线互动演示](https://dustingo.github.io/Faro/) · [English](README.md) · [设计文档](docs/product-direction.md)

<br/>

![Faro 收件箱与Bot联动编排](docs/images/inbox.png)

</div>

---

## 它能帮你做什么

### 1. 多 Bot 联动编排，用脚本探路、让 AI 断后

不用一开始就让大模型盯着每一分钟。你可以把不花钱的本地脚本或接口探活设成上游巡检，只在指标越线、发现异常或任务失败时，才自动交棒给下游 AI Bot 继续查根因、写汇总。需要多步协作时，还能把分析结果继续交给下一个 Bot 整理发群。

### 2. 值班室一眼看清谁在干活

切到值班室视图，每个 Bot 的巡检频率、最近一次有没有告警、上下游之间怎么联动、消息发往哪条通知渠道，都能在一张图里看明白。不用在一堆配置页之间来回翻找。

![Faro 值班室联动视图](docs/images/watchroom.png)

### 3. 左右对照分屏追问，查完顺手比对历史

收到一条异常报告想顺藤摸瓜，直接在底部输入框提问就能拉开左右分屏：左边保留原始结论与指标，右边拉起本机 AI CLI 终端接着聊。对话时可以随时拖拽分割线、切到专注全屏，或先收起去处理别的任务再切回来继续。

![Faro 历史运行差异对比](docs/images/compare.png)

![Faro 运行报告与追问界面](docs/images/brief.png)

### 4. 把跑顺了的流程直接存成 Skill

同一件事跑多了、也跑稳了，不必一直写死在某一个任务里。学习中心会帮你挑出近 30 天表现稳定的 Bot，选中几条满意的历史记录（内容提前脱敏），交给本机模型提炼成标准 `SKILL.md`，带版本归档，还能一键同步给你本机的 Claude Code 等工具复用。

![Faro 学习中心 Skill 提炼](docs/images/learning.png)

---

## 直接用你本机的 AI CLI

Faro 不需要你再申请一套中转 API Key。它直接调用你终端里已经登录好的本地 AI CLI，你原本配好的账号、本地工具、MCP 服务和 Skills 全都能接着用。

常见可以直接配合的本机工具包括：**Claude Code**、**Codex**、**Gemini CLI**、**Cursor Agent**、**Pi** 等。

每个 Bot 可以独立指定自己的执行方式或模型。比如上游巡检跑本地脚本，根因排查交给 Claude Code，日报汇总交给 Codex；需要统一代理或环境变量时，在全局设置里配一次就能一起用。对着历史报告追问时，也可以随时换另一个本地 CLI 继续聊。

---

## 安静值守，隐私完全留在本地

- **数据不出本机，零遥测**：没有云端中转，不收集使用数据。所有巡检结果、任务配置和对话历史都只保存在你自己的设备里。
- **静默值守，只在真有事时打扰**：按计划在后台运行，关掉主窗口后也会留在菜单栏继续值班，服务器或无桌面环境可以直接常驻运行 `faro daemon`。
- **卡片与排版消息，按需静默不刷屏**：支持飞书交互卡片、钉钉 ActionCard、推推交互卡片、企业微信彩色 Markdown、通用 Webhook 与本地报告；每个 Bot 可选「仅异常告警」（按级别门槛 + 指纹去重）或「每次运行投递（日报/巡检模式）」，正常巡检结果与 AI 分析报告也能完整送达，并支持按日去重与 Agent 无变化静默。
- **密钥不留明文**：运行时才把需要的凭证注入临时环境，日志与导出记录自动打码，不把敏感信息明文写回配置里。

如果想了解底层调度、存储结构与安全边界，可以继续阅读 [架构概览](docs/10-architecture-overview.md) 与 [指标与规则](docs/metrics-and-rules.md)。

---

## 快速开始

桌面端专为 Apple Silicon Mac 打造，从源码运行需要 Xcode 命令行工具、Rust 1.85+ 与 Node.js 24。

### 启动桌面端

```bash
npm --prefix apps/gui ci
npm --prefix apps/gui run build
cargo run --locked -p faro-gui
```

### 仅使用 CLI 与后台常驻

```bash
cargo build --release --locked -p faro-cli
FARO_DATA_DIR="$(mktemp -d)"
./target/release/faro --data-dir "$FARO_DATA_DIR" bots create \
  --id hello --name Hello --bot-type cli_task \
  --params '{"script_command":"/usr/bin/printf","script_args":["Hello from Faro"]}'
./target/release/faro --data-dir "$FARO_DATA_DIR" bots run hello --json
```

---

## 文档

- [产品设计说明](docs/product-direction.md)
- [架构概览](docs/10-architecture-overview.md)
- [指标与判定规则](docs/metrics-and-rules.md)
- [日常运维指南](docs/operations.md)
