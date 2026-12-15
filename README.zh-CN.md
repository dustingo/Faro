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
  <p><strong>让本地脚本和 AI 组队值守。</strong></p>
  <p>把定时脚本、HTTP 探测和本机 AI 任务统一成 Bot。<br/>支持多 Bot 联动编排、结果对照分屏追问，还能在学习中心把跑顺手的流程沉淀为本机 Skill。</p>
  <p><a href="https://dustingo.github.io/Faro/"><strong>在线互动演示 →</strong></a> &nbsp;·&nbsp; <a href="#安装与快速开始">快速开始</a> &nbsp;·&nbsp; <a href="docs/product-direction.md">产品设计</a></p>
</div>

<p align="center">
  <img src="docs/images/brief.png" alt="Faro 工作台展示 3 级 Bot 联动树与左右对照分屏追问终端" width="900" />
</p>

## 主要功能

<table>
<tr>
<td width="50%" valign="middle">

### 多 Bot 联动编排与指标对比

一个 Bot 可以监听另一个 Bot 的运行结果，按「异常时」「有新发现」「失败时」或「完成后」自动交接，最多支持 5 级联动并校验成环。脚本打印 `FARO_METRIC` 后还能跨次追踪趋势，直接对比两次运行的指标变化与输出差异。

</td>
<td width="50%">
  <img src="docs/images/compare.png" alt="Faro 对比两次构建结果的指标差值与 stdout 差异" width="100%" />
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 不漏掉半夜的失败，随时分屏追问

每次执行都会保存退出码、完整日志、指标与通知状态，凌晨两点的失败不会因为三点重试成功而被覆盖。点开任意一条历史记录，在底部输入问题就能拉起**左报告、右终端**的对照分屏，带着当次现场 `run.md` 与 `run.json` 继续排查。

</td>
<td width="50%">
  <img src="docs/images/inbox.png" alt="按日期汇集全部 Bot 运行记录的收件箱，保留未读与历史失败" width="100%" />
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 学习中心：把日常经验沉淀为 Skill

学习中心会统计各 Bot 近 30 天的执行次数和成功率，达到稳定阈值后提示「建议学习」。你可以挑选历史记录提炼出版本化的 `SKILL.md`，再一键分发到本机的 CLI Skill 目录里复用。

</td>
<td width="50%">
  <img src="docs/images/learning.png" alt="Faro 学习中心统计近 30 天运行稳定性并给出学习建议" width="100%" />
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 像素值班室

所有 Bot 在值班室里都有自己的像素形象和工位，谁在执行、谁在休眠、哪条链路正在交接一眼看清。单击小动物就能切到对应 Bot，右键可以直接改名、换形象或挪工位。

</td>
<td width="50%">
  <img src="docs/images/watchroom.png" alt="Faro 像素值班室展示六个 Bot 的实时工位与协作状态" width="100%" />
</td>
</tr>
</table>

## 完全调用你本机环境的 AI CLI

Faro 不需要单独配置 API Key，也不会对 CLI 做权限阉割。它直接调用你本机终端里已经登录的 AI CLI，完整沿用现有的账号、工具、MCP 服务、工作区信任和 Skills。

常见可直接配合使用的本机工具包括 **Claude Code**、**Codex**、**Gemini CLI**、**Cursor Agent**、**Pi** 等。每个 Bot 可以各自指定不同的 CLI 和模型，也可以在设置里共用代理和共享环境变量。

## 定时、投递与本地隐私

定时任务按**北京时间（UTC+8）**调度，支持指定星期、固定间隔、每月日期、单次运行和五段 Cron。关掉主窗口后 Faro 会留在菜单栏继续值守，无头环境可以运行 `faro daemon`。

通知支持飞书、钉钉、企业微信、通用 Webhook、工作区 Markdown 报告和系统提醒，按渠道最低告警级别和内容指纹去重投递。

桌面端和命令行共用同一个 Rust 核心和 SQLite 工作区，数据目录权限收紧为 `0700`、`faro.db` 为 `0600`，启动不弹钥匙串密码框。Bot 环境变量只在启动子进程时注入内存，支持 `${VAR}` 和 `op://`（1Password CLI）引用，并在日志里自动脱敏。更多细节见[架构说明](docs/10-architecture-overview.md)。

## 安装与快速开始

桌面端目前面向 **Apple Silicon Mac**。内测安装包使用临时签名，尚未经过 Apple 公证；如果系统拦截启动，请按[安装与维护手册](docs/operations.md#安装与首次运行)处理。从源码构建需要 Xcode 命令行工具、Rust 1.85+ 和 Node.js 24。

> [!IMPORTANT]
> 从 0.2.x 升级前，请先[备份工作区](docs/operations.md#升级前备份)。新版首次打开会迁移含敏感字段的旧配置，恢复时需要原账户的登录钥匙串。

已有内测 DMG 时，先用随附的 SHA-256 文件校验，再将 **Faro** 拖入「应用程序」。从源码构建运行：

```bash
npm --prefix apps/gui ci
npm --prefix apps/gui run build
cargo run --locked -p faro-gui
```

### 30 秒跑通第一个 Bot

1. 新工作区默认空列表。点侧栏 Bots 旁的 **＋**，选「脚本任务」，点「填入本机示例」并创建。
2. 点「立即运行」，确认看到 `Hello from Faro` 和退出码 `0`；点工具栏时间即可设置定时计划。
3. 想添加告警规则或串联下游 AI Bot，打开「••• → 高级配置与形象」，参考[指标与告警示例](docs/metrics-and-rules.md)配置即可。

### 命令行试跑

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
