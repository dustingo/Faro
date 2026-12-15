<div align="center">
  <img src="artwork/app-icon.svg" width="76" height="76" alt="Faro" />
  <h1>Faro</h1>
  <p>
    <img src="https://img.shields.io/badge/license-MIT-4FB286?style=flat" alt="MIT 许可证" />
    <img src="https://img.shields.io/badge/macOS-Apple%20Silicon-1F2937?style=flat" alt="macOS Apple Silicon" />
    <img src="https://img.shields.io/badge/version-0.3.0--beta.1-D9A441?style=flat" alt="v0.3.0-beta.1" />
    <a href="https://dustingo.github.io/Faro/"><img src="https://img.shields.io/badge/demo-在线互动体验-4FB286?style=flat" alt="在线互动体验" /></a>
  </p>
  <p><a href="README.md">English</a> · <strong>简体中文</strong></p>
  <p><strong>在 Mac 上定时跑脚本和 AI 任务，出问题再叫 AI。</strong></p>
  <p>平时巡检、备份、HTTP 探测交给本地脚本和规则，正常时不花 Token。<br/>触发告警或你想深挖某次记录时，再拉起本机已登录的 Claude Code、Codex 或 Gemini 接着查。</p>
  <p><a href="https://dustingo.github.io/Faro/"><strong>在线互动演示 →</strong></a> &nbsp;·&nbsp; <a href="#快速开始">快速开始</a> &nbsp;·&nbsp; <a href="docs/product-direction.md">产品设计</a></p>
</div>

<p align="center">
  <img src="docs/images/brief.png" alt="Faro 研发晨报界面，顶部可切换历史日期，底部可选择本机模型继续追问" width="880" />
</p>

## 主要功能

<table>
<tr>
<td width="50%" valign="middle">

### 平时跑脚本，出事再叫 AI

把脚本、HTTP 探测或指标输出保存为固定记录，再配几条阈值规则（比如 `disk_pct > 85` 连续命中两次）。一切正常时零模型调用；真出异常时，规则自动触发下游 AI Bot，把故障摘要和变化带过去继续排查。

</td>
<td width="50%">
  <img src="docs/images/compare.png" alt="两次构建对比视图，展示指标变化与 stdout 差异" width="100%" />
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 不漏掉半夜的失败

每次运行都会保留退出码、完整 stdout/stderr、自定义指标和通知结果。凌晨两点的备份失败不会因为三点重试成功就被抹掉，按 `⌘K` 可以随时翻出旧记录，点星号就能避开自动清理。

</td>
<td width="50%">
  <img src="docs/images/inbox.png" alt="按日期汇集全部 Bot 运行记录的收件箱" width="100%" />
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 对着任意一条旧记录追问

打开几周前的一条结果，在底部选一个本机模型输入问题。Faro 会尽量续接当次会话，或者在包含现场 `run.md` 与 `run.json` 的临时目录里打开交互终端，直接针对那一次运行排查原因。

</td>
<td width="50%">
  <img src="docs/images/brief.png" alt="在结果页底部直接拉起本机 CLI 继续追问" width="100%" />
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 像素值班室

所有 Bot 化作值班室里的小动物，谁在跑任务、谁在休眠、谁刚刚告警一目了然。单击动物直接进对应 Bot，右键可以改名字、换形象或调整工位。

</td>
<td width="50%">
  <img src="docs/images/watchroom.png" alt="Faro 像素值班室展示六个 Bot 的实时工位状态" width="100%" />
</td>
</tr>
</table>

## 直接复用你本机的 15 种 AI CLI

每个 Bot 独立保存自己的 CLI 和模型，直接沿用你终端里已登录的账号、工具、MCP 和 Skill，不用额外配置 API Key。

<p>
  <kbd>Claude Code</kbd>
  <kbd>Codex</kbd>
  <kbd>Gemini CLI</kbd>
  <kbd>Antigravity</kbd>
  <kbd>Pi</kbd>
  <kbd>OpenCode</kbd>
  <kbd>Qwen Code</kbd>
  <kbd>Cursor Agent</kbd>
  <kbd>GitHub Copilot</kbd>
  <kbd>Grok CLI</kbd>
  <kbd>Kimi Code</kbd>
  <kbd>Amp</kbd>
  <kbd>Droid</kbd>
  <kbd>Crush</kbd>
  <kbd>Goose</kbd>
</p>

## 定时、投递与本地隐私

定时任务按**北京时间（UTC+8）**调度，支持指定星期、固定间隔、每月日期、单次运行和五段 Cron。关掉主窗口后 Faro 会留在菜单栏继续值守，无头环境也可以运行 `faro daemon`。

通知支持飞书、钉钉、企业微信、通用 Webhook、工作区 Markdown 报告和系统提醒，按渠道最低告警级别和内容指纹去重投递。跑顺手的 Bot 还能在「学习中心」把近期记录整理成可复用的 Skill。

桌面端和命令行共用同一个 Rust 核心和 SQLite 工作区，数据目录权限收紧为 `0700`、`faro.db` 为 `0600`，启动不会弹钥匙串密码框。Bot 的环境变量只在启动子进程时注入内存，支持 `${VAR}` 和 `op://`（1Password CLI）引用，并在日志里自动脱敏。更多细节见[架构说明](docs/10-architecture-overview.md)。

## 安装与快速开始

桌面端目前面向 **Apple Silicon Mac**。内测安装包使用临时签名，尚未经过 Apple 公证；如果系统拦截启动，请按[安装与维护手册](docs/operations.md#安装与首次运行)处理。从源码运行需要 Xcode 命令行工具、Rust 1.85+ 和 Node.js 24。

> [!IMPORTANT]
> 从 0.2.x 升级前，请先[备份工作区](docs/operations.md#升级前备份)。新版首次打开会迁移含敏感字段的旧配置，恢复时需要原账户的登录钥匙串。

已有内测 DMG 时，先用随附的 SHA-256 文件校验，再将 **Faro** 拖入「应用程序」。从源码构建运行：

```bash
npm --prefix apps/gui ci
npm --prefix apps/gui run build
cargo run --locked -p faro-gui
```

### 30 秒跑通第一个 Bot

1. 新工作区默认空列表。点侧栏 Bots 旁的 **＋**，选「脚本任务」，点「填入本机示例」并创建（无需 AI 账号）。
2. 点「立即运行」，能看到 `Hello from Faro` 和退出码 `0`；点工具栏时间即可设置定时计划。
3. 想接告警规则或下游 AI Bot，打开「••• → 高级配置与形象」，参考[指标与告警示例](docs/metrics-and-rules.md)设置 `FARO_METRIC` 规则与上游联动。

### 命令行试跑

下面命令会在临时目录里建一个脚本 Bot，立即执行一次，并添加一条工作日早 9 点的计划：

```bash
cargo build --release --locked -p faro-cli
(
  FARO_DATA_DIR="$(mktemp -d)" || exit 1
  export FARO_DATA_DIR
  ./target/release/faro --data-dir "$FARO_DATA_DIR" bots create \
    --id hello --name Hello --bot-type cli_task \
    --params '{"script_command":"/usr/bin/printf","script_args":["Hello from Faro"]}'
  ./target/release/faro --data-dir "$FARO_DATA_DIR" bots run hello --json
  ./target/release/faro --data-dir "$FARO_DATA_DIR" schedules create \
    --id workdays --name Weekdays --bots hello --recurrence 'cron:0 9 * * 1-5'
)
```

需要长期后台调度时，执行 `./target/release/faro --data-dir /path/to/workspace daemon`。

## 开发、文档与许可证

```bash
node scripts/sync-version.mjs
bash scripts/guardrails.sh
npm --prefix apps/gui test
cargo test --workspace --locked
bash scripts/package-dmg.sh --build --app dist/beta/Faro.app
```

[产品设计](docs/product-direction.md) · [架构说明](docs/10-architecture-overview.md) · [指标与告警](docs/metrics-and-rules.md) · [备份、恢复与卸载](docs/operations.md)

MIT License，详见 [LICENSE](LICENSE)。
