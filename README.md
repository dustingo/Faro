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
  <p><strong>Scheduled scripts and AI Bots on your Mac. Call AI only when a run needs it.</strong></p>
  <p>Routine checks, backups, and HTTP probes run as local scripts with alert rules, spending zero tokens when everything is green.<br/>When a rule fires or you want to dig into a past run, Faro brings in your local Claude Code, Codex, or Gemini CLI.</p>
  <p><a href="https://dustingo.github.io/Faro/"><strong>Try the interactive demo →</strong></a> &nbsp;·&nbsp; <a href="#quick-start">Quick start</a> &nbsp;·&nbsp; <a href="docs/product-direction.md">Docs</a></p>
</div>

<p align="center">
  <img src="docs/images/brief.png" alt="Faro showing a daily engineering brief, date history selector, and follow-up prompt bar" width="880" />
</p>

## Features

<table>
<tr>
<td width="50%" valign="middle">

### Scripts first, AI on escalation

Save shell scripts, HTTP probes, or stdout metrics (`FARO_METRIC`) as scheduled Bots, and match them against threshold or consecutive-hit rules. Healthy runs cost zero model tokens; when a rule fires, Faro automatically triggers a chained AI Bot with the failure summary and delta already attached.

</td>
<td width="50%">
  <img src="docs/images/compare.png" alt="Build comparison view showing metric deltas and stdout diff" width="100%" />
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### An inbox that keeps every run

Every run records its exit code, stdout/stderr, metrics, and delivery history. A retry that succeeds at 03:00 never erases the failed run from 02:00. Search across reports and logs with `⌘K`, and star important runs to keep them out of automatic pruning.

</td>
<td width="50%">
  <img src="docs/images/inbox.png" alt="Inbox view grouping Bot runs by date with status filters" width="100%" />
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Follow up on any past run

Open any stored record, pick a local CLI and model at the bottom, and ask a question. Faro resumes the original session when available, or opens an interactive terminal in a scratch workspace seeded with that run's `run.md` and `run.json`.

</td>
<td width="50%">
  <img src="docs/images/brief.png" alt="Asking a follow-up question directly below a saved Bot report" width="100%" />
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Pixel Watchroom

Every Bot sits at a desk as a pixel-art companion so you can spot what is running, idle, or flagged at a glance. Click an animal to inspect its Bot, or right-click to customize its name, avatar, and seat.

</td>
<td width="50%">
  <img src="docs/images/watchroom.png" alt="Faro pixel-art Watchroom showing six Bots across desks" width="100%" />
</td>
</tr>
</table>

## Works with 15 local AI CLIs

Each Bot saves its own CLI and model and reuses your terminal login, tools, MCP servers, and skills without separate API key setup.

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

## Scheduling, delivery, and local privacy

Schedules evaluate in **Beijing time (UTC+8)** across weekdays, fixed intervals, monthly dates, one-off times, and five-field cron. Closing the window leaves Faro active in the menu bar, and headless environments can run `faro daemon`.

Deliveries route by minimum severity and content fingerprint deduplication to Feishu, DingTalk, WeCom, generic webhooks, workspace Markdown files, or desktop alerts. Learning Center can also distill repeated runs from a Bot into a reusable Skill.

Both the desktop app and CLI share a Rust core and a local SQLite workspace (`0700` directory, `0600` `faro.db`) with zero Keychain password prompts. Bot environment variables are injected in memory at spawn time, support `${VAR}` and `op://` (1Password CLI) resolution, and are redacted from logs and outputs. See the [architecture overview](docs/10-architecture-overview.md) for details.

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

1. A new workspace starts empty. Click **＋** next to **Bots**, pick **Script task**, click **Fill in local example**, and create it (no AI account needed).
2. Click **Run now** to see `Hello from Faro` with exit code `0`, then click the schedule button in the toolbar to put it on a timer.
3. To add threshold rules or chain an AI Bot on failure, open **••• → Advanced settings & avatar** and follow the [metrics and rules guide](docs/metrics-and-rules.md).

### Command line

This snippet creates a temporary workspace, registers and runs a script Bot once, and adds a weekday 09:00 schedule:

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

To run the background scheduler continuously, start `./target/release/faro --data-dir /path/to/workspace daemon`.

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
