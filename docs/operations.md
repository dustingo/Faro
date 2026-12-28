# Faro 安装与维护手册

## 安装与首次运行

当前 Beta 版适用于 Apple Silicon Mac。已有工作区时，先按[升级前备份](#升级前备份)保存数据。

将 DMG 和同名的 `.dmg.sha256` 文件放在同一目录中，进入该目录，按实际文件名执行校验。

```bash
shasum -a 256 -c Faro-0.3.0-beta.5-arm64.dmg.sha256
```

确认校验结果为 `OK` 后，挂载 DMG，将 Faro 拖入「应用程序」。可从 [GitHub Releases](https://github.com/dustingo/Faro/releases) 下载最新 Beta 安装包；若当前安装包尚未完成 Apple 公证或系统拦截，可[从源码构建](../README.zh-CN.md#快速开始)。

1. 新建工作区默认干净无预塞数据。首次打开可直接在空态引导页（或左侧 `Bots` 旁的 `＋` 菜单）一键导入只读联动模板（如「本机健康巡检 → AI 诊断」）、打开「用 AI 一句话搭建」终端工作台，或点击「手动新建 → 脚本任务 → 填入本机示例」（`/usr/bin/printf`）立即试跑。
2. 在终端先登录所需 CLI。新建 AI 任务时，点模型选择框，选择 CLI 和具体模型。测试连接只验证一次短请求，可能产生费用。后台 AI 任务会自动透传本机 CLI 权限（无需人工确认），请仅对可信的提示词与工作目录启用自动运行；长耗时任务可在执行环境中开启「无超时限制」或调高超时上限（最高 24 小时）。
3. AI 任务运行期间可查看实时动作流，若当前 CLI 支持续接，点击「转入终端接管」即可停止后台运行并在右侧终端接手同一会话；对已完成结果追问同样会打开交互终端，继承 CLI 自身的权限及信任策略。授权前请确认 CLI 请求访问的目录范围。若默认模型被拒绝，显式选择账号支持的模型，再输入问题。切换模型不会自动重发原问题。
4. 关闭窗口后托盘进程仍在运行；如需开机自动值守，可在「设置 → 通用」打开「登录 macOS 时自动启动」。应用启动时默认检查一次 GitHub Releases，检测到新版本后会在左侧栏底部轻提示（可在「设置 → 通用」关闭「启动时检查更新」）；若当前为公证版 `.app` 且位于可写目录（如 `/Applications`），可直接在「设置 → 通用 → 版本与更新」点击「立即更新并重启」，Faro 会自动走全局代理下载 `.app.zip`、校验 SHA-256 与代码签名/公证票据、安全退出并原地替换重启。手动升级、还原、卸载前，请先从托盘退出 Faro 并停止自行启动的 `faro daemon`。

## 升级前备份

默认数据目录是 `~/Library/Application Support/Faro`。先到「设置」核对实际 SQLite 路径。`FARO_DB`、`FARO_DATA_DIR`、`FARO_REPORTS_DIR` 或命令行参数可能改变位置。

在源码根目录运行以下命令，替换为自己的实际路径。脚本使用 SQLite 备份接口，能包含已经提交但仍在 WAL 中的事务，不覆盖已有文件。备份文件的访问权限为 `0600`。如果源库使用 WAL 且辅助文件已清理，SQLite 可能需要在源目录重新创建 `-wal` 和 `-shm` 文件。请确保源目录可写。备份脚本对源库只执行查询。

```bash
db="$HOME/Library/Application Support/Faro/faro.db"
backup="$HOME/Faro-backups/$(date +%Y%m%d-%H%M%S)/faro.db"
python3 scripts/store-copy.py "$db" "$backup"
```

数据库包含 Bot、配置、计划、运行记录和收藏。请另外备份报告目录、运行目录、外部脚本与自行指定的输出目录。模型账号、系统钥匙串与 CLI 原生会话不包含在 SQLite 备份中。主题、界面语言、通知与分栏偏好保存在本地 `gui_prefs.json` 中。

**兼容性提醒**　若旧库包含早期版本的钥匙串加密配置（`faro-sealed-v1:`），首次打开新版时会在原账户登录钥匙串下自动解封一次并转存到 `0600` 权限的 `faro.db`，此后启动不再弹窗。升级前仍建议保留备份。

## 验证与恢复

先还原到独立目录。下例沿用上一步的 `backup` 变量，使用[从源码构建的 CLI](../README.zh-CN.md#仅使用-cli-与后台常驻)。列出 Bot 和计划时，Faro 会在恢复副本上执行必要的初始化和迁移，不会启动调度。

```bash
restore="$HOME/Faro-restore-$(date +%Y%m%d-%H%M%S)"
python3 scripts/store-copy.py "$backup" "$restore/faro.db"
FARO_DB="$restore/faro.db" ./target/release/faro --data-dir "$restore" bots list
FARO_DB="$restore/faro.db" ./target/release/faro --data-dir "$restore" schedules list
```

核对后退出旧实例，把原数据目录整体改名保留，再将已验证的恢复目录放回原位置。不要混用不同备份的 `-wal`、`-shm` 文件。若是自定义路径，同步核对实际数据库文件名。启动 GUI 前检查补跑窗口及启用的计划，避免恢复后重复对外写入。

## 运行记录查询、存储保留与配置导出/导入

除桌面端外，也可以通过 `faro-cli` 直接检索历史运行、调整本地存储预算，或跨设备分享 Bot 与联动链配置：

```bash
# 查看最近运行记录（支持按 Bot / 状态筛选，--json 便于脚本消费）
./target/release/faro runs list --bot mac_disk_check --limit 20
./target/release/faro runs show 72 --json

# 调整运行记录保留天数、单 Bot 保留上限与 SQLite 体积预算（默认 30 天 / 30 条 / 256 MB，收藏记录不清理）
./target/release/faro config set --retention-days 30 --max-runs 30 --max-db-mb 256

# 导出单个 Bot 或整条联动链（默认自动剥离明文密钥，保留 ${VAR} 与 op:// 引用）
./target/release/faro bots export mac_disk_check --with-chain -o disk-chain.json

# 导入到当前或新工作区（冲突时可附加 --overwrite，或在桌面端左侧 Bots 栏点击导入图标）
./target/release/faro bots import disk-chain.json
```

## 凭据和记录

- Faro 将 `faro.db`（含 `-wal` / `-shm`）与导出的 JSON 文件权限收紧为 `0600`（仅当前用户可读），数据目录收紧为 `0700`，不再在常规保存或启动时读写 macOS 钥匙串，因此 GUI 和 CLI 均无密码弹窗。
- Bot 环境变量仅在拉起子进程（后台运行或交互追问终端）时通过内存注入，绝不在工作目录生成 `.env` 文件；敏感密钥推荐使用 `${HOST_VAR}`（读取宿主机环境）或 `op://vault/item/field`（通过本机 1Password CLI 动态读取），实现数据库零静态密钥落盘。
- 已识别的常见令牌、授权头、Webhook、敏感变量及所有动态解析的密钥值会在运行输出、日志与导出中自动脱敏（`[REDACTED]`）。请勿把密钥写在提示词、命令行参数或追问内容里。

## 常见问题

| 现象 | 建议检查 |
| --- | --- |
| 模型列表为空 | 在终端确认所需 CLI 已安装并登录，再打开模型选择框，点击「重新探测」。 |
| 可以选模型，运行却被拒绝 | 运行「测试连接」，核对当前 CLI、供应商、模型权限和额度。若使用自定义服务地址，请检查服务端允许的网络范围。 |
| 后台任务能运行，交互追问失败 | 后台和交互会话的配置与权限可能不同。在追问框显式选模型，再核对 CLI 的登录与目录信任提示。 |
| 到了时间没有运行 | 核对本机系统时间与时区、Bot 和计划的启用状态，以及桌面进程或守护进程是否仍在运行。若电脑曾休眠，请检查「设置」中的补跑窗口。 |
| 桌面和命令行看到的 Bot 不同 | 对照「设置」中的数据库路径，检查 `--data-dir` 和环境变量。`FARO_DB` 与 `FARO_REPORTS_DIR` 会分别覆盖从数据目录推导的路径。 |

## 卸载

先从菜单栏退出并停止守护进程，移除自己安装的 Faro.app、CLI 以及（若开启了开机自启）`~/Library/LaunchAgents/io.faro.desktop.plist`。默认保留数据。需要彻底清理时，确认备份可恢复后再删除对应数据目录、导出、GUI 偏好（`gui_prefs.json`）与不再使用的 Faro 钥匙串条目。不要移除其他 CLI、模型账号或用户自己的脚本。
