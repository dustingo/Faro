<div align="center">

# Faro

**让本地脚本和 AI 组队值守**

一句话用本机 AI 搭好巡检链，或一键套用联动模板；平时跑轻量脚本巡检，发现异常再自动拉起 AI 排查，运行中随时切入终端接管，纯原生 Rust 桌面端静默值守。

[下载 macOS Beta](https://github.com/dustingo/Faro/releases) · [在线互动演示](https://dustingo.github.io/Faro/) · [English](README.md) · [设计文档](docs/product-direction.md)

<br/>

![Faro 数据概览](docs/images/overview.png)

</div>

---

## 它能帮你做什么

### 1. 30 秒搭好联动链：脚本探路，AI 断后

不用从零手填复杂配置，也不用一开始就让大模型盯着每一分钟：
- **一句话搭建或一键套模板**：首次打开或点侧栏 `+` 号，可以直接打开内置的 **AI 创建工作台**，用自然语言让本机 AI CLI 帮你写好脚本并生成联动配置（全程不接触你的任何密钥）；也可以一键导入内置的只读「脚本 / 接口探活 → AI 诊断」模板，30 秒就能跑通第一条链路。
- **顶部常驻联动条，按条件自动交棒**：把不花钱的本地脚本或接口探活设成上游巡检，只在指标越线、发现异常、仅成功完成（无报错）或每次跑完时才交棒给下游；比如「构建打包」失败时自动跳过「推送」。属于联动链的 Bot 顶部常驻紧凑联动条，谁在跑、交棒到哪一步一眼看清；下游无论是 AI 还是脚本（自动注入 `FARO_UPSTREAM_*` 环境变量与脱敏上下文文件）都能直接拿到上游结论与指标，整条链路支持一键导出/导入分享。

### 2. 清爽的收件箱与一目了然的数据概览

每条运行记录都是一张好扫读的报告卡：左侧是 Bot 的守塔员头像与右下角状态角标（点进 Bot 顶栏头像还能直接切换形象），中间是未读蓝点、标题与两行摘要，右侧对齐时间、状态胶囊、触发方式和一键收藏。列表全程虚拟滚动，历史再长也只画屏幕内的几张卡。

**数据概览**（`⌘4`）把历史记录汇总成仪表盘，待机完全静态、零空转动画：运行总数、成功率、待关注数、在岗 Bot，14 天堆叠运行趋势、状态分布，以及每个 Bot 最近 12 次运行的状态脉搏卡。所有图表直接用原生 GPUI 基础图元绘制。

![Faro 收件箱报告卡片](docs/images/inbox.png)

### 3. 运行中随时接管，跑完左右对照追问与比对

- **实时动作聚焦与中途接管**：AI 任务在后台跑的时候，界面会实时提炼它当前正在调用的工具或命令；发现方向不对或想亲自插手，点一下 **「转入终端接管」** 就能平稳停掉后台任务，在右侧交互终端里无缝续上刚才的会话。长耗时构建或巡检还支持开启「无超时限制」（或最长 24 小时超时）。
- **事后分屏追问与历史差异对比**：收到异常报告想顺藤摸瓜，在底部输入框提问就能拉开左右分屏——左边钉住原始结论与指标，右边拉起本机 AI CLI 终端接着聊；随时拖拽分割线、切专注全屏，或先收起去看别的 Bot 再切回来继续。任意两次运行还能一键打开单栏 / 并排差异对比与指标趋势线。

![Faro 历史运行差异对比](docs/images/compare.png)

![Faro 运行报告与追问界面](docs/images/brief.png)

### 4. 纯原生 Rust（GPUI）桌面端，轻快顺手

基于 GPUI 原生渲染，不依赖 WebView 或 Electron 进程，也没有后台动画循环；收件箱与数据概览采用缓存化的静态原生绘制，内嵌终端支持行级排版缓存与 PTY 批量节流刷新。7 个 Bot 的工作区在 1800×1040 下实测：收件箱稳态约 **87 MB**、数据概览约 **114 MB**，待机 CPU 接近 **0%**。集成 macOS 原生标题栏与系统菜单，SQLite WAL 复用连接并内置 FTS5 trigram 全文检索，支持 Unified / Split 差异对比与历史指标趋势图、收件箱与运行历史虚拟滚动、拖放本地路径或脚本直接进入终端或创建 Bot，并配备全键盘导航（`⌘K`、`⌘2`/`⌘3`/`⌘4`、`⌥↑`/`⌥↓`、`j`/`k`）。

---

## 直接用你本机的 AI CLI

Faro 不需要你再申请一套中转 API Key。它直接调用你终端里已经登录好的本地 AI CLI，你原本配好的账号、本地工具、MCP 服务和 Skills 全都能接着用。

常见可以直接配合的本机工具包括：**Claude Code**、**Codex**、**Gemini CLI**、**Antigravity**、**Pi**、**OpenCode**、**Cursor Agent** 等。

每个 Bot 可以独立指定自己的执行方式或模型。比如上游巡检跑本地脚本，根因排查交给 Claude Code，日报汇总交给 Codex；需要统一代理或环境变量时，在全局设置里配一次就能一起用。对着历史报告追问时，也可以随时换另一个本地 CLI 继续聊。

> [!NOTE]
> 后台定时或无头 AI 任务会传入本机 CLI 的原生自动执行参数（如 `--dangerously-skip-permissions`、`--approval-mode yolo`），以免任务卡在交互审批提示上。请仅对可信的提示词和工作目录开启自动调度。

---

## 安静值守，隐私完全留在本地

- **数据不出本机，零遥测**：没有云端中转，不收集使用数据。所有巡检结果、任务配置和对话历史都只保存在你自己的设备里（启动时默认检查一次 GitHub Releases 并在侧栏轻提示，可在「设置 → 通用」随时关闭；支持在设置页一键校验签名并原地更新重启）。
- **静默值守，只在真有事时打扰**：按本机系统时区在后台定时运行，关掉主窗口后留在菜单栏继续值班，支持在设置中开启「登录 macOS 时自动启动」，服务器或无桌面环境可直接常驻运行 `faro daemon`。
- **卡片与排版消息，按需静默不刷屏**：支持飞书交互卡片、钉钉 ActionCard、企业微信彩色 Markdown、Slack Block Kit、Discord Embeds、Telegram、Bark（iOS 推送）、推推交互卡片、通用 Webhook 与本地报告；每个 Bot 可选「仅异常告警」（支持 AI 自主判定告警级别、最低级别门槛与按规则冷却防刷屏）或「每次运行投递（日报/巡检模式）」，并支持按日去重与 Agent 无变化静默。
- **密钥不留明文，存储体积可控**：运行时才把需要的凭证注入临时环境，支持 `${VAR}` 宿主机变量与 `op://` 1Password 动态引用，日志与导出记录自动打码；默认按 30 天保留期、单 Bot 条数上限与 256 MB 数据库预算自动清理压缩（星标记录永久保留），长期常驻不占满磁盘。

如果想了解底层调度、存储结构与安全边界，可以继续阅读 [架构概览](docs/10-architecture-overview.md) 与 [指标与规则](docs/metrics-and-rules.md)。

---

## 快速开始

桌面端基于 Rust（GPUI）原生构建，专为 Apple Silicon Mac 打造。

### 下载 macOS Beta 安装包（Apple Silicon）

前往 [GitHub Releases](https://github.com/dustingo/Faro/releases) 下载最新的 `.dmg` 与 `.dmg.sha256`，校验后（`shasum -a 256 -c *.dmg.sha256`）将 **Faro.app** 拖入「应用程序」即可使用。

### 从源码启动桌面端

从源码构建需要 Xcode 命令行工具与 Rust 1.85+：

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
- [实战技巧与编排方案](docs/recipes.md)
- [日常运维指南](docs/operations.md)
