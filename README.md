<div align="center">

# Faro

**Your local crew of Bots, always on watch.**

Describe what to watch in plain words or import a starter chain in one click. Run lightweight scripts on a schedule, wake local AI CLIs when something breaks, take over live runs in a split terminal, and track your 14-day pulse in a native Rust desktop app.

[Download macOS Beta](https://github.com/dustingo/Faro/releases) · [Interactive Demo](https://dustingo.github.io/Faro/) · [简体中文](README.zh-CN.md) · [Product Design](docs/product-direction.md)

<br/>

![Faro Overview Dashboard](docs/images/overview.png)

</div>

---

## What Faro does

### 1. Build a Bot chain in 30 seconds—scripts check first, AI steps in when needed

There is no reason to wire complex forms by hand—or wake a frontier model every five minutes just to check if a service is healthy:
- **Build with AI or 1-click Starter Templates**: From an empty workspace or the sidebar `+` button, open the built-in **AI Bot Builder** to tell your local AI CLI what you want watched—it writes the helper scripts and generates a validated Bot chain without ever seeing your secrets—or import a read-only Script/Probe → AI starter template in one click.
- **Top-pinned chain bar & smart handoffs**: Let a zero-cost shell script or HTTP probe watch your metrics first, and only hand off downstream on alert, on clean success (so a failed Build never triggers Push), on new findings, on failure, or after every run. Any chained Bot keeps a compact pipeline bar pinned at the top so live handoffs and stage status stay clear at a glance. Both downstream AI Bots and script Bots (`FARO_UPSTREAM_*` env vars and redacted context files) receive upstream findings automatically, and whole chains export/import cleanly as secret-sanitized JSON.

### 2. A scannable inbox and a zero-idle-animation overview

Every run becomes a calm report card: the Bot's Watch Crew avatar with a corner status badge (click the avatar in a Bot's header anytime to swap portraits), an unread dot, a two-line summary, aligned time/status/trigger metadata, and one-click starring. The list is virtualized, rendering only the cards on screen.

The **Overview** (`⌘4`) turns that history into a dashboard with zero idle animation loops: total runs, success rate, attention count, active Bots, a 14-day stacked run trend, status mix, and per-Bot pulse cards showing the last 12 runs at a glance—all drawn with static native GPUI primitives.

![Faro Inbox report cards](docs/images/inbox.png)

### 3. Mid-run terminal takeover, side-by-side follow-ups, and historical diffs

- **Live action focus & mid-run takeover**: While an AI Bot is running, Faro extracts the live tool or command it is executing from the real-time JSON stream. Want to steer it yourself? Click **Take over in terminal** to gracefully stop the background run and resume that exact session inside the right-hand interactive terminal. Long builds and patrols also support a **No timeout limit** toggle (or explicit timeouts up to 24 hours).
- **Split follow-ups & run diffs**: When an alert arrives, ask a question below any saved report to open a split terminal—report pinned on the left, live local AI CLI on the right. Drag the divider, jump to full-screen Focus mode, fold the session away while checking another Bot, or compare any two runs in Unified / Split diff view with metric trend charts.

![Faro Run Diff Comparison](docs/images/compare.png)

![Faro Brief and Follow-up](docs/images/brief.png)

### 4. Native Rust (GPUI) desktop built for speed and focus

Built natively with GPUI on macOS—no WebView or Electron process tree, and no background pixel-office animation loop. The Inbox and Overview use cached, static native GPUI primitives, while the embedded terminal caches shaped rows and batches PTY updates; measured in a 7-Bot workspace at 1800×1040, steady memory is about **87 MB** in the Inbox and **114 MB** on the Overview, with **~0% idle CPU**. Also included: an integrated macOS titlebar and native menus, SQLite WAL with connection reuse and FTS5 trigram search, Unified/Split diffs with metric trend charts, virtualized inbox and history lists, drag-and-drop file paths and scripts straight onto the terminal or window, and keyboard-first navigation (`⌘K`, `⌘2`/`⌘3`/`⌘4`, `⌥↑`/`⌥↓`, `j`/`k`).

---

## Uses the AI CLIs already on your Mac

Faro needs no separate API keys. It invokes the AI CLIs already signed in on your machine, keeping your existing account, local tools, MCP servers, and Skills working as they are.

Common tools you can pair right away include **Claude Code**, **Codex**, **Gemini CLI**, **Antigravity**, **Pi**, **OpenCode**, **Cursor Agent**, and more.

Each Bot chooses its own runner or model independently. Keep checks on local shell scripts, route root-cause investigation to Claude Code, summarize daily digests with Codex, or set shared proxy and environment profiles once in Settings. During a follow-up, you can swap to any other local CLI or model at any moment.

> [!NOTE]
> Scheduled and headless AI runs invoke local CLIs with their native unattended-execution flags (for example `--dangerously-skip-permissions` or `--approval-mode yolo`) so background jobs do not block on interactive prompts. Only schedule prompts and working directories you trust.

---

## Quiet by default, private by design

- **Stays on your machine, zero telemetry**: No cloud relay and no analytics tracking. Every run report, setting, and follow-up session stays strictly on your own device (Faro checks GitHub Releases once on launch to show a quiet sidebar update badge—toggleable in Settings—and supports verified one-click in-app updates via GitHub Releases).
- **Always watching in the background**: Runs in your system's local timezone on your schedule. Closing the main window leaves Faro active in the macOS menu bar, toggle **Launch at login** in Settings to start automatically, or run `faro daemon` on a headless host.
- **Structured cards and quiet-by-default routing**: Send native interactive cards to Feishu, DingTalk ActionCards, Slack Block Kit, Discord Embeds, Telegram, Bark (iOS push), and Tuitui, colored Markdown to WeCom, structured payloads to generic webhooks, and local Markdown logs. Each Bot can run in alert-only mode (severity threshold, AI self-assessed alert severity, per-rule cooldown, and content-fingerprint deduplication) or every-run daily digest mode (delivering healthy checks and AI reports, with optional daily deduplication and unchanged-delta silencing).
- **Secrets stay out of plain files, storage stays bounded**: Credentials are injected into memory only when a Bot starts (supporting `${VAR}` host env references and `op://` 1Password dynamic lookups) and redacted automatically from logs and exports. Automatic 30-day retention, per-Bot run caps, and a 256 MB SQLite size budget with incremental compaction keep long-running workspaces lean while preserving starred runs.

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
