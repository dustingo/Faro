<div align="center">
  <img src="artwork/app-icon.svg" width="78" height="78" alt="" />
  <h1>Faro</h1>
  <p><strong>让 AI 任务和本地脚本按时运行，在同一个收件箱里看结果。</strong></p>
  <p><a href="README.md">English</a> · <strong>简体中文</strong></p>
  <p><a href="#快速开始">快速开始</a> · <a href="#命令行">命令行</a> · 0.3.0-beta.1 · macOS Apple Silicon</p>
</div>

在 Faro 里，一条交给 AI 的指令、一个本地脚本，都可以保存为 **Bot**。设好时间，Faro 就会在你的 Mac 上执行任务，逐次保存运行状态、报告和日志。

凌晨两点的备份失败了，三点重试成功。早上打开收件箱，你仍然能找到两点的错误日志，对比两次输出，或让 AI 分析原因，无需重新执行备份。

![Faro 的研发晨报页面，顶部可以切换运行日期，底部可以针对这次结果追问](docs/images/brief.png)

*截图来自 macOS 桌面端，使用示例工作区。*

## 快速开始

当前 Beta 版适用于 **Apple Silicon Mac**。安装包使用临时签名，尚未完成 Apple 公证。若系统拒绝打开，见[安装与维护手册](docs/operations.md#安装与首次运行)。

> [!IMPORTANT]
> 从 0.2.x 升级时，请在首次打开新版前[备份工作区](docs/operations.md#升级前备份)。macOS 版会迁移含敏感字段的旧配置，恢复时需要原账户的登录钥匙串。

已有内测安装包时，先用随附的 SHA-256 文件核对 DMG，再打开镜像，将 **Faro** 拖入「应用程序」。如需从源码启动，安装 Xcode 命令行工具、当前稳定版 Rust、Node.js 24 和 npm，在仓库根目录执行以下命令。

```bash
npm --prefix apps/gui ci
npm --prefix apps/gui run build
cargo run --locked -p faro-gui
```

### 运行第一个 Bot

新工作区从空列表开始。先试一次本地脚本，**不需要 AI 账号**。

1. 点击侧栏 Bots 旁的 **＋**，选择「脚本任务」，点击「填入本机示例」。
2. 保留「手动运行」，创建 Bot，再点「立即运行」。
3. 结果页应显示 `Hello from Faro` 和退出码 `0`。点击工具栏上的运行时间，即可添加计划。

创建 AI 任务前，先在终端登录要使用的 [AI CLI](docs/10-architecture-overview.md#ai-任务和本机模型)。选择「AI 任务」，填写任务指令，点击模型选择框，先选 CLI，再选模型。**每个 Bot 独立保存自己的选择**。

### 学习中心

查看全部 Bot 近 30 天的统计。在「开始学习」中选取同一 Bot 的执行记录，检查并编辑节选，再发送给选定模型。生成的 Skill 需要确认后才会保存。分发后，更新或恢复版本会影响所有关联的 CLI。检测技能列表不调用模型，勾选试调用可能产生费用。详见[学习与分发](docs/product-direction.md#学习与分发)。

## 查看与追问

| [收件箱](docs/images/inbox.png) | [值班室](docs/images/watchroom.png) |
| :---: | :---: |
| [![收件箱按日期汇集六个 Bot 的运行结果](docs/images/inbox.png)](docs/images/inbox.png) | [![值班室以像素动物展示六个 Bot 的工作状态](docs/images/watchroom.png)](docs/images/watchroom.png) |
| 集中查看所有 Bot 的结果，按未读、异常或收藏筛选。 | 单击动物打开对应 Bot，右键调整名字、形象和工位。 |

- **找回记录**　按 `⌘K` 搜索命令、Bot 名称、报告正文和错误日志。点击结果上方的日期切换历史。每个 Bot 默认保留最近 30 条运行记录，可在「设置 → 运行与通知」调整（填 0 不限制）；点星号收藏后，记录会在自动清理时保留。
- **对比两次运行**　打开「••• → 对比运行结果」，任选同一 Bot 的两条记录。下图中，两次构建都成功了，第二次耗时从 52 秒降到 38 秒，**快了 14 秒**。
- **继续追问**　在结果底部选择模型，输入问题后按 Enter。Faro 会尝试续接原会话，或在包含 `run.md` 和 `run.json` 的临时目录中打开交互终端。对比两次结果时，只有确认发送后，AI 才会收到两条记录的节选。

<details>
<summary>查看构建耗时对比与逐行差异</summary>

![两次构建的退出码均为 0，构建耗时减少 14 秒，原始输出按行高亮变化](docs/images/compare.png)

脚本只需在标准输出中单独打印一行 `FARO_METRIC build_seconds=38`，就可以用这个数值查看变化趋势、比较两次运行或配置[告警规则](docs/metrics-and-rules.md)。

</details>

## 定时与投递

所有计划均按**北京时间（UTC+8）**计算。支持指定星期、固定间隔、每月、仅一次和五段 Cron。多个 Bot 共用的计划可在「设置 → 管理计划」中维护。

关闭窗口后，Faro 仍在菜单栏运行。定时任务需要桌面进程或 `faro daemon` 保持运行。失败重试默认关闭。涉及扣费、写入或外部投递时，请先确认重复执行不会造成问题。

在「••• → 编辑 Bot → 高级设置」中可以指定工作目录、环境变量、超时和输出目录。脚本参数每行填写一个，Faro 按原样传给可执行文件。

Bot 可以保存 Markdown 报告，向飞书、钉钉、企业微信或通用 Webhook 投递结果，也可以触发下游 Bot。投递规则按 Bot 设置，系统通知在「设置」中开启。

## 命令行

下面的示例会在临时目录中创建一个脚本 Bot，立即运行一次，再为它保存一条周一至周五早上 9 点的计划。示例不会启动后台服务。

```bash
cargo build --release --locked -p faro-cli
(
  FARO_DATA_DIR="$(mktemp -d)" || exit 1
  export FARO_DATA_DIR
  export FARO_DB="$FARO_DATA_DIR/faro.db" FARO_REPORTS_DIR="$FARO_DATA_DIR/reports"
  echo "$FARO_DATA_DIR"
  faro=./target/release/faro

  "$faro" bots create --id hello --name Hello --bot-type cli_task \
    --params '{"script_command":"/usr/bin/printf","script_args":["Hello from Faro"]}'
  "$faro" bots run hello --json
  "$faro" schedules create --id workdays --name Weekdays --bots hello \
    --recurrence 'cron:0 9 * * 1-5'
  "$faro" schedules list
)
```

要启用调度，把 `./target/release/faro --data-dir /path/to/workspace daemon` 中的路径换成示例打印的目录。若已设置 `FARO_DB` 或 `FARO_REPORTS_DIR`，对应文件会优先使用环境变量指定的路径。

## 数据与权限

桌面端和命令行共用 [Rust 核心](crates/core/) 和 SQLite 工作区。macOS 默认数据目录为 `~/Library/Application Support/Faro`，实际数据库路径可在「设置」中查看。

- **本地存储与环境变量**　Faro 将数据目录收紧为 `0700`、`faro.db` 权限收紧为仅当前用户可读写（`0600`），启动不弹钥匙串密码框。Bot 环境变量仅在拉起子进程时内存注入、不写 `.env` 文件，支持 `${VAR}` 引用宿主机变量或 `op://` 调用 1Password CLI 动态注入密钥，并在日志与运行输出中自动脱敏。运行历史、备份和导出文件仍请妥善保管。
- **模型访问**　AI 请求可能将内容发送给所选服务商。Agent Bot 的运行和交互终端都交给所选 CLI，沿用该 CLI 自带的工具、网络、MCP、插件、技能、工作区信任和权限设置，因此可在无需逐次审批的情况下执行操作。请勿在提示词和命令参数里填写密钥。

## 开发与打包

[桌面端](apps/gui/) · [CLI 与守护进程](crates/cli/) · [Rust 核心](crates/core/) · [构建脚本](scripts/) · [持续集成](.github/workflows/acceptance.yml)

```bash
node scripts/sync-version.mjs
bash scripts/guardrails.sh
npm --prefix apps/gui test
cargo test --workspace --locked
bash scripts/package-dmg.sh --build --app dist/beta/Faro.app
```

打包脚本在 `dist/` 下生成 DMG 和 SHA-256 文件，随后只读挂载镜像，逐文件核对镜像内的应用和本地构建产物。

### 更多文档

[产品设计](docs/product-direction.md) · [架构说明](docs/10-architecture-overview.md) · [指标与告警](docs/metrics-and-rules.md) · [备份、恢复与卸载](docs/operations.md)

项目在 [Cargo.toml](Cargo.toml) 中声明使用 MIT 许可证。
