<div align="center">

# Faro

**Your local crew of Bots, always on watch.**

Run lightweight scripts on a schedule, wake local AI CLIs when something breaks, follow up side by side, and watch your run pulse in a native Rust desktop app.

[Download macOS Beta](https://github.com/dustingo/Faro/releases) · [Interactive Demo](https://dustingo.github.io/Faro/) · [简体中文](README.zh-CN.md) · [Product Design](docs/product-direction.md)

<br/>

![Faro Overview Dashboard](docs/images/overview.png)

</div>

---

## What Faro does

### 1. Chained Bots that save tokens and act fast

There is no reason to wake a frontier model every five minutes just to check if a service is healthy. Let a zero-cost shell script or HTTP probe watch your metrics first, and only hand off to an AI Bot when a threshold breaks, new findings appear, or a job fails. Both downstream AI Bots and script Bots receive structured upstream context automatically (`FARO_UPSTREAM_*` env vars and redacted context files for scripts). Each link chooses its trigger rule: on attention, only on success (no errors), on findings, on failure, or after every run—so a failed Build never triggers Push. Whole Bot chains can be exported and imported cleanly with secret env sanitization.

### 2. A refined inbox and a live overview

Every run becomes a calm, scannable report card: a status badge, success/partial/failed pill, trigger and focus tags, a two-line summary, and one-click starring. The list stays virtualized, so even a long history renders only the visible cards.

The **Overview** (`⌘4`) turns that history into a dashboard with no idle animation: total runs, success rate, attention count, active Bots, a 14-day stacked run trend, status distribution, and per-Bot pulse cards showing the last 12 runs at a glance. Everything is drawn with static native GPUI primitives using the app palette.

![Faro Inbox report cards](docs/images/inbox.png)

### 3. Side-by-side follow-ups and historical diffs

When an alert arrives, type a question right below the report to open a split terminal: the saved report stays pinned on the left while a live local AI CLI session opens on the right. Drag the divider, jump to full-screen Focus mode, or fold the session away while switching to another Bot and come right back where you left off.

![Faro Run Diff Comparison](docs/images/compare.png)

![Faro Brief and Follow-up](docs/images/brief.png)

### 4. Native Rust (GPUI) desktop built for speed and focus

Built natively with GPUI on macOS—no WebView or Electron process tree, and no background pixel-office animation loop. The Inbox and Overview use cached, static native GPUI primitives, while the embedded terminal caches shaped rows and batches PTY updates; measured in a 7-Bot workspace at 1800×1040, steady memory is about **87 MB** in the Inbox and **114 MB** on the Overview, with **~0% idle CPU**. Also included: an integrated macOS titlebar and native menus, SQLite WAL with connection reuse and FTS5 trigram search, Unified/Split diffs with metric trend charts, virtualized inbox and history lists, drag-and-drop file paths and scripts straight onto the terminal or window, and keyboard-first navigation (`⌘K`, `⌘2`/`⌘3`/`⌘4`, `⌥↑`/`⌥↓`, `j`/`k`).

---

## Uses the AI CLIs already on your Mac

Faro needs no separate API keys. It invokes the AI CLIs already signed in on your machine, keeping your existing account, local tools, MCP servers, and Skills working as they are.

Common tools you can pair right away include **Claude Code**, **Codex**, **Gemini CLI**, **Cursor Agent**, and **Pi**.

Each Bot chooses its own runner or model independently. Keep checks on local shell scripts, route root-cause investigation to Claude Code, summarize daily digests with Codex, or set shared proxy and environment profiles once in Settings. During a follow-up, you can swap to any other local CLI or model at any moment.

> [!NOTE]
> Scheduled and headless AI runs invoke local CLIs with their native unattended-execution flags (for example `--dangerously-skip-permissions` or `--approval-mode yolo`) so background jobs do not block on interactive prompts. Only schedule prompts and working directories you trust.

---

## Quiet by default, private by design

- **Stays on your machine, zero telemetry**: No cloud relay and no analytics tracking. Every run report, setting, and follow-up session stays strictly on your own device (Faro checks GitHub Releases once on launch to show a quiet sidebar update badge—toggleable in Settings—and supports verified one-click in-app updates via GitHub Releases).
- **Always watching in the background**: Runs in your system's local timezone on your schedule. Closing the main window leaves Faro active in the macOS menu bar, toggle **Launch at login** in Settings to start automatically, or run `faro daemon` on a headless host.
- **Structured cards and quiet-by-default routing**: Send native interactive cards to Feishu, DingTalk ActionCards, Slack Block Kit, Discord Embeds, Telegram, Bark (iOS push), and Tuitui, colored Markdown to WeCom, structured payloads to generic webhooks, and local Markdown logs. Each Bot can run in alert-only mode (severity threshold, AI self-assessed alert severity, per-rule cooldown, and content-fingerprint deduplication) or every-run daily digest mode (delivering healthy checks and AI reports, with optional daily deduplication and unchanged-delta silencing).
- **Secrets stay out of plain files**: Credentials are injected into memory only when a Bot starts and redacted automatically from logs and exports.

For deeper scheduling, storage, and security design notes, see the [Architecture Overview](docs/10-architecture-overview.md) and [Metrics & Rules](docs/metrics-and-rules.md).

---

## Quick start

The desktop app is built natively in Rust (GPUI) and targets Apple Silicon Macs.

### Download Beta DMG (Apple Silicon macOS)

Grab the latest `.dmg` and `.dmg.sha256` from [GitHub Releases](https://github.com/dustingo/Faro/releases), verify the checksum (`shasum -a 256 -c *.dmg.sha256`), and drag **Faro.app** into **Applications**.

### Build desktop app from source

Requires Xcode Command Line Tools and Rust 1.85+:

```bash
cargo run --locked -p faro_gpui
```

### CLI & headless daemon

```bash
cargo build --release --locked -p faro-cli
FARO_DATA_DIR="$(mktemp -d)"
./target/release/faro --data-dir "$FARO_DATA_DIR" bots create \
  --id hello --name Hello --bot-type cli_task \
  --params '{"script_command":"/usr/bin/printf","script_args":["Hello from Faro"]}'
./target/release/faro --data-dir "$FARO_DATA_DIR" bots run hello --json
```

---

## Documentation

- [Product Design](docs/product-direction.md)
- [Architecture Overview](docs/10-architecture-overview.md)
- [Metrics & Rules](docs/metrics-and-rules.md)
- [Recipes & Tips (ZH)](docs/recipes.md)
- [Operations Guide](docs/operations.md)
