<div align="center">
  <img src="artwork/app-icon.svg" width="76" height="76" alt="Faro" />
  <h1>Faro</h1>
  <p>
    <img src="https://img.shields.io/badge/license-MIT-4FB286?style=flat" alt="License: MIT" />
    <img src="https://img.shields.io/badge/macOS-Apple%20Silicon-1F2937?style=flat" alt="macOS Apple Silicon" />
    <img src="https://img.shields.io/badge/version-0.3.0--beta.1-D9A441?style=flat" alt="v0.3.0-beta.1" />
    <a href="https://dustingo.github.io/Faro/"><img src="https://img.shields.io/badge/demo-Interactive%20Site-4FB286?style=flat" alt="Interactive Demo" /></a>
  </p>
  <p><strong>English</strong> · <a href="README.zh-CN.md">简体中文</a></p>
  <p><strong>Your local crew of Bots, always on watch.</strong></p>
  <p>Schedule scripts, HTTP probes, and local AI CLIs as unified Bots.<br/>Chain them into workflows, follow up side by side in a split terminal, and distill proven runs into local Skills.</p>
  <p><a href="https://dustingo.github.io/Faro/"><strong>Try the interactive demo →</strong></a> &nbsp;·&nbsp; <a href="#install-and-quick-start">Quick start</a> &nbsp;·&nbsp; <a href="docs/product-direction.md">Docs</a></p>
</div>

<p align="center">
  <img src="docs/images/brief.png" alt="Faro showing a 3-Bot orchestration tree, incident report, and side-by-side split follow-up terminal" width="900" />
</p>

## Features

<table>
<tr>
<td width="50%" valign="middle">

### Chained Bot orchestration and metric diffs

Any Bot can trigger a downstream Bot on alert, findings, failure, or completion (up to 5 hops with cycle checks on save). Scripts emitting `FARO_METRIC` feed into trend tracking and side-by-side comparisons of metrics and stdout diffs.

</td>
<td width="50%">
  <img src="docs/images/compare.png" alt="Faro run comparison showing metric deltas and stdout diff" width="100%" />
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Keep every run, follow up side by side

Every run preserves its exit code, logs, metrics, and delivery status so a 03:00 recovery never erases a 02:00 failure. Open any saved record and ask a question at the bottom to launch a **side-by-side split terminal** seeded with `run.md` and `run.json`.

</td>
<td width="50%">
  <img src="docs/images/inbox.png" alt="Faro Inbox grouping Bot runs by date with unread failures preserved" width="100%" />
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Learning Center: turn runs into Skills

Learning Center scores each Bot's last 30 days of reliability and flags stable workflows as ready to learn. Select sample runs to draft a versioned `SKILL.md`, then distribute it straight into your local CLI skill directories.

</td>
<td width="50%">
  <img src="docs/images/learning.png" alt="Faro Learning Center showing 30-day Bot statistics and Skill readiness" width="100%" />
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Pixel Watchroom

Every Bot sits at a desk as a pixel-art companion so you can spot active runs, idle workers, and chained handoffs at a glance. Click an animal to inspect its Bot, or right-click to rename and customize it.

</td>
<td width="50%">
  <img src="docs/images/watchroom.png" alt="Faro pixel-art Watchroom showing six Bots across desks" width="100%" />
</td>
</tr>
</table>

## Runs directly on your local AI CLIs

Faro needs no separate API keys and never strips CLI permissions. It invokes the AI CLIs already signed in on your machine, keeping your terminal account, local tools, MCP servers, workspace trust, and skills intact.

Common local CLIs include **Claude Code**, **Codex**, **Gemini CLI**, **Cursor Agent**, **Pi**, and more. Each Bot saves its own CLI and model independently, and can share proxy or environment profiles from global settings.

## Scheduling, delivery, and local privacy

Schedules evaluate in **Beijing time (UTC+8)** across weekdays, fixed intervals, monthly dates, one-off times, and five-field cron. Closing the window leaves Faro active in the menu bar, or run `faro daemon` headless.

Deliveries route by minimum severity and content fingerprint deduplication to Feishu, DingTalk, WeCom, generic webhooks, workspace Markdown files, or desktop alerts.

Both the desktop app and CLI share one Rust core and local SQLite workspace (`0700` directory, `0600` `faro.db`) with zero Keychain password prompts. Bot environment variables are injected in memory at spawn time, support `${VAR}` and `op://` (1Password CLI) resolution, and are redacted from logs and outputs. See the [architecture overview](docs/10-architecture-overview.md) for details.

## Install and quick start

The desktop app targets **Apple Silicon Macs**. This beta is signed ad hoc and not yet notarized by Apple; if macOS blocks launch, see the [install and maintenance guide](docs/operations.md#安装与首次运行). Building from source requires Xcode Command Line Tools, Rust 1.85+, and Node.js 24.

> [!IMPORTANT]
> Upgrading from 0.2.x? [Back up your workspace](docs/operations.md#升级前备份) before opening the new version. First launch migrates sensitive fields using your original login Keychain.

With a beta DMG, verify its SHA-256 checksum and drag **Faro** into **Applications**. To build and run from source:

```bash
npm --prefix apps/gui ci
npm --prefix apps/gui run build
cargo run --locked -p faro-gui
```

### Quick start

1. A new workspace starts empty. Click **＋** beside **Bots**, pick **Script task**, click **Fill in local example**, and create it.
2. Click **Run now** to see `Hello from Faro` with exit code `0`, then click the schedule button in the toolbar to put it on a timer.
3. To add alert rules or chain an AI Bot downstream, open **••• → Advanced settings & avatar** and follow the [metrics and rules guide](docs/metrics-and-rules.md).

### Command line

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

To run the scheduler continuously, start `./target/release/faro --data-dir /path/to/workspace daemon`.

## Development, docs, and license

```bash
node scripts/sync-version.mjs
bash scripts/guardrails.sh
npm --prefix apps/gui test
cargo test --workspace --locked
bash scripts/package-dmg.sh --build --app dist/beta/Faro.app
```

[Product design](docs/product-direction.md) · [Architecture](docs/10-architecture-overview.md) · [Metrics and rules](docs/metrics-and-rules.md) · [Backup, restore, and removal](docs/operations.md)

Note: linked guides in `docs/` are written in Simplified Chinese.

MIT License. See [LICENSE](LICENSE).
