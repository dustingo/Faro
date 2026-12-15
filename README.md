<div align="center">
  <img src="artwork/app-icon.svg" width="78" height="78" alt="" />
  <h1>Faro</h1>
  <p><strong>Schedule AI tasks and local scripts. Review every run in one inbox.</strong></p>
  <p><strong>English</strong> · <a href="README.zh-CN.md">简体中文</a></p>
  <p><a href="#quick-start">Quick start</a> · <a href="#command-line">Command line</a> · 0.3.0-beta.1 · macOS Apple Silicon</p>
</div>

Faro runs scheduled jobs on your Mac. Turn a local script or an instruction for your AI CLI into a **Bot**. Each run gets its own record with the output, timing, and any errors.

If a backup fails at 02:00 and succeeds at 03:00, the failed run stays in your inbox. Inspect the error, compare the logs, or ask AI what changed without starting another backup.

![Faro showing a daily engineering brief, its run date, and the follow-up input](docs/images/brief.png)

*Faro on macOS. Screenshots use a sample workspace.*

## Quick start

This beta is for **macOS on Apple Silicon**. The app is signed ad hoc and has not been notarized by Apple. If macOS refuses to open it, see the [install and maintenance guide](docs/operations.md#安装与首次运行).

> [!IMPORTANT]
> Upgrading from 0.2.x? [Back up your workspace](docs/operations.md#升级前备份) **before opening it**. The first launch on macOS migrates sensitive configuration. Recovery requires access to the original login Keychain.

If you have the beta DMG, verify it against the accompanying SHA-256 file, open it, and drag **Faro** to **Applications**. To build from source, run the following at the repository root with the Xcode Command Line Tools, current stable Rust, Node.js 24, and npm installed.

```bash
npm --prefix apps/gui ci
npm --prefix apps/gui run build
cargo run --locked -p faro-gui
```

### Run your first Bot

No AI account is required for scripts. A new workspace starts empty.

1. Click **＋** beside **Bots**, select **Script task** (脚本任务), then **Fill in local example** (填入本机示例).
2. Keep the schedule manual, create the Bot, and click **Run now** (立即运行).
3. Look for `Hello from Faro` and exit code `0`. Click the time in the toolbar to add a schedule.

For an AI task, sign in to a [supported CLI](docs/10-architecture-overview.md#ai-任务和本机模型) in your terminal first. Create an **AI task**, write an instruction, then choose the CLI and model. **Each Bot saves its own selection.**

### Learning center

**Learning Center** shows the last 30 days of runs. Select one Bot, review the excerpts and send them to your chosen model to draft a Skill. Review before saving. Distribution links the master in the workspace to user-level CLI directories. Updates and restores affect all linked CLIs. Catalog discovery is separate from an optional model call, which may incur charges.

## Review results

| [Inbox](docs/images/inbox.png) | [Watchroom](docs/images/watchroom.png) |
| :---: | :---: |
| [![Inbox with reports from six Bots grouped by date](docs/images/inbox.png)](docs/images/inbox.png) | [![Watchroom showing six animal avatars in a pixel-art office](docs/images/watchroom.png)](docs/images/watchroom.png) |
| Filter unread, flagged, or starred runs across Bots. | Click an animal to open its Bot. Right-click to change its name, avatar, or desk. |

- **Find a run.** Press `⌘K` to search commands, Bot names, reports, and logs. Click the date above a result to open that Bot’s history. Each Bot keeps its latest 30 runs by default; change this in **Settings → Execution & Notifications** (0 = unlimited). Stars stay out of automatic pruning.
- **Compare runs.** Open **••• → Compare runs** (对比运行结果) to choose two runs from the same Bot. The example below shows two successful builds. The second finished **14 seconds faster**, dropping from 52 to 38 seconds.
- **Ask a follow-up.** Choose a model below a result and press Enter to send a question. Faro resumes the original session when possible, or opens a terminal with the saved `run.md` and `run.json`. AI comparison sends excerpts of both runs only after confirmation.

<details>
<summary>View the build comparison and line diff</summary>

![Build comparison showing exit code 0 for both runs and a decrease of 14 seconds](docs/images/compare.png)

A script can print `FARO_METRIC build_seconds=38` on its own line to make the number available for comparisons, trends, and [alert rules](docs/metrics-and-rules.md).

</details>

## Scheduling and delivery

All schedules use **Beijing time (UTC+8)**. Choose weekdays, a fixed interval, a monthly date, a one-time run, or a five-field cron expression. Manage shared schedules in **Settings → Manage schedules** (管理计划).

Closing the window leaves Faro in the menu bar. Keep the app or `faro daemon` running for scheduled jobs. Retries are off by default. Enable them only when repeating a job is safe.

Under **••• → Edit Bot → Advanced settings**, set a working directory, environment variables, timeout, and output directory. For scripts, put each argument on its own line. Faro passes the arguments directly to the executable.

Bots can save Markdown reports, send notifications to Feishu, DingTalk, WeCom, or a webhook, and trigger downstream Bots. Configure delivery per Bot and desktop notifications in Settings.

## Command line

This example creates a temporary workspace and runs a script immediately. It also saves a weekday schedule. No daemon starts automatically.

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

To run the scheduler, use `./target/release/faro --data-dir /path/to/workspace daemon` with the printed directory. Explicit `FARO_DB` and `FARO_REPORTS_DIR` overrides take precedence over paths derived from `--data-dir`.

## Data and permissions

The desktop app and CLI share a [Rust core](crates/core/) and SQLite workspace. On macOS the default directory is `~/Library/Application Support/Faro`. Settings shows the active database path.

- **Local storage.** Faro enforces owner-only permissions (`0700` on the data directory and `0600` on `faro.db`) with zero Keychain password prompts. Bot environment variables are injected in memory at process spawn (never written to `.env`), support `${VAR}` host references and `op://` 1Password CLI references, and are redacted from logs and outputs. History, backups, and exported files should still be treated as private.
- **Model access.** AI requests may send content to the selected provider. Faro delegates Agent Bot execution and interactive sessions to the selected CLI with that CLI's native tools, network, MCP, plugins, skills, workspace trust, and permission settings. Keep secrets out of prompts and command arguments.

## Development

[Desktop app](apps/gui/) · [CLI and daemon](crates/cli/) · [Rust core](crates/core/) · [Build scripts](scripts/) · [CI](.github/workflows/acceptance.yml)

```bash
node scripts/sync-version.mjs
bash scripts/guardrails.sh
npm --prefix apps/gui test
cargo test --workspace --locked
bash scripts/package-dmg.sh --build --app dist/beta/Faro.app
```

The packaging script creates a DMG and SHA-256 file under `dist/`, mounts the image read-only, and compares the bundled app with the build.

### Further reading

The following guides are in Simplified Chinese.

[Product design](docs/product-direction.md) · [Architecture](docs/10-architecture-overview.md) · [Metrics and rules](docs/metrics-and-rules.md) · [Backup, restore, and removal](docs/operations.md)

The [Cargo workspace](Cargo.toml) declares the MIT license.
