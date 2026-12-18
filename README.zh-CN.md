<div align="center">

# Faro

**让本地脚本和 AI 组队值守**

平时跑轻量脚本巡检，发现异常再自动拉起 AI 排查；数据概览看清最近 14 天运行脉搏，收件箱报告清晰易读，可选像素值班室按需开启，纯原生 Rust 桌面端静默值守。

[在线互动演示](https://dustingo.github.io/Faro/) · [English](README.md) · [设计文档](docs/product-direction.md)

<br/>

![Faro 数据概览](docs/images/overview.png)

</div>

---

## 它能帮你做什么

### 1. 多 Bot 联动编排，用脚本探路、让 AI 断后

不用一开始就让大模型盯着每一分钟。你可以把不花钱的本地脚本或接口探活设成上游巡检，只在指标越线、发现异常或任务失败时，才自动交棒给下游 AI Bot 继续查根因、写汇总。需要多步协作时，还能把分析结果继续交给下一个 Bot 整理发群。每条联动都可选择触发条件：异常时、仅上游成功完成时（无报错）、有新发现、失败时或每次完成后——例如「构建打包」失败时不会触发「推送」。

### 2. 精致的收件箱与一目了然的数据概览

每条运行记录变成一张清晰、克制的报告卡：状态徽章、成功/部分完成/失败胶囊、触发方式与关注标签、两行摘要，以及一键收藏。列表保持虚拟滚动，历史再长也只渲染屏幕内的卡片。

新增的**数据概览**（`⌘4`）把历史记录汇总成仪表盘，全部静态展示、没有待机动画：运行总数、成功率、待关注数、在岗 Bot，14 天堆叠运行趋势、状态分布，以及每个 Bot 最近 12 次运行的状态脉搏卡。所有图表都用原生 GPUI 基础图元和现有配色系绘制，风格与收件箱一致。

![Faro 收件箱报告卡片](docs/images/inbox.png)

### 3. 像素值班室改为可选开关（默认关闭）

喜欢的用户依然可以打开像素值班室，但它不再默认运行。在**设置 → 通用 → 值班室动画**中开启后，像素办公室与持续动画会恢复；关闭时入口隐藏并释放相关缓存，让待机内存与 CPU 保持低位。

![Faro 值班室](docs/images/watchroom.png)

### 4. 左右对照分屏追问，查完顺手比对历史

收到一条异常报告想顺藤摸瓜，直接在底部输入框提问就能拉开左右分屏：左边保留原始结论与指标，右边拉起本机 AI CLI 终端接着聊。对话时可以随时拖拽分割线、切到专注全屏，或先收起去处理别的任务再切回来继续。

![Faro 历史运行差异对比](docs/images/compare.png)

![Faro 运行报告与追问界面](docs/images/brief.png)

### 5. 纯原生 Rust（GPUI）桌面端，轻快顺手

基于 GPUI 原生渲染，不依赖 WebView 或 Electron 进程；收件箱与数据概览均为静态原生绘制。7 个 Bot 的工作区在 1800×1040 下实测：关闭值班室时收件箱稳态约 **87 MB**、数据概览约 **114 MB**，待机 CPU 接近 **0%**。集成 macOS 原生标题栏与系统菜单，支持 Unified / Split 差异对比与历史指标趋势图、收件箱与运行历史虚拟滚动、拖放本地路径或脚本直接进入终端或创建 Bot，并配备全键盘导航（`⌘K`、`⌘1`/`⌘2`/`⌘3`/`⌘4`、`⌥↑`/`⌥↓`、`j`/`k`）。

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

桌面端基于 Rust（GPUI）原生构建，专为 Apple Silicon Mac 打造，从源码运行需要 Xcode 命令行工具与 Rust 1.85+。

### 启动桌面端

```bash
cargo run --locked -p faro_gpui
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
