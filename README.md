<div align="center">

# Faro

**Your local crew of Bots, always on watch.**

Run lightweight scripts on a schedule, wake local AI CLIs when something breaks, follow up side by side, and save winning workflows as Skills.

[Interactive Demo](https://dustingo.github.io/Faro/) · [简体中文](README.zh-CN.md) · [Product Design](docs/product-direction.md)

<br/>

![Faro Inbox and Chained Bots](docs/images/inbox.png)

</div>

---

## What Faro does

### 1. Chained Bots that save tokens and act fast

There is no reason to wake a frontier model every five minutes just to check if a service is healthy. Let a zero-cost shell script or HTTP probe watch your metrics first, and only hand off to an AI Bot when a threshold breaks, new findings appear, or a job fails. Multi-hop handoffs let one Bot diagnose the issue while another summarizes it for your team chat.

### 2. A live watchroom at a glance

Switch to the Watchroom to see your whole local crew together: how often each Bot runs, which ones are clean or alerting, how upstream checks connect to downstream analysts, and where notifications land.

![Faro Watchroom](docs/images/watchroom.png)

### 3. Side-by-side follow-ups and historical diffs

When an alert arrives, type a question right below the report to open a split terminal: the saved report stays pinned on the left while a live local AI CLI session opens on the right. Drag the divider, jump to full-screen Focus mode, or fold the session away while switching to another Bot and come right back where you left off.

![Faro Run Diff Comparison](docs/images/compare.png)

![Faro Brief and Follow-up](docs/images/brief.png)

### 4. Save dependable workflows as reusable Skills

Once a routine works reliably, you do not have to keep it locked inside one scheduled task. Learning Center watches 30-day run stability, lets you pick clean historical runs, drafts a `SKILL.md` with your chosen local model, tracks versions locally, and links straight into skill folders used by local CLIs like Claude Code.

![Faro Learning Center](docs/images/learning.png)

---

## Uses the AI CLIs already on your Mac

Faro needs no separate API keys. It invokes the AI CLIs already signed in on your machine, keeping your existing account, local tools, MCP servers, and Skills working as they are.

Common tools you can pair right away include **Claude Code**, **Codex**, **Gemini CLI**, **Cursor Agent**, and **Pi**.

Each Bot chooses its own runner or model independently. Keep checks on local shell scripts, route root-cause investigation to Claude Code, summarize daily digests with Codex, or set shared proxy and environment profiles once in Settings. During a follow-up, you can swap to any other local CLI or model at any moment.

---

## Quiet by default, private by design

- **Stays on your machine, zero telemetry**: No cloud relay and no analytics tracking. Every run report, setting, and follow-up session stays strictly on your own device.
- **Always watching in the background**: Runs on your schedule. Closing the main window leaves Faro active in the macOS menu bar, or run `faro daemon` on a headless host.
- **Structured cards and quiet-by-default routing**: Send native interactive cards to Feishu, DingTalk ActionCards, and Tuitui, colored Markdown to WeCom, structured payloads to generic webhooks, and local Markdown logs. Each Bot can run in alert-only mode (severity threshold + content-fingerprint deduplication) or every-run daily digest mode (delivering healthy checks and AI reports, with optional daily deduplication and unchanged-delta silencing).
- **Secrets stay out of plain files**: Credentials are injected into memory only when a Bot starts and redacted automatically from logs and exports.

For deeper scheduling, storage, and security design notes, see the [Architecture Overview](docs/10-architecture-overview.md) and [Metrics & Rules](docs/metrics-and-rules.md).

---

## Quick start

The desktop app targets Apple Silicon Macs. Building from source requires Xcode Command Line Tools, Rust 1.85+, and Node.js 24.

### Desktop app

```bash
npm --prefix apps/gui ci
npm --prefix apps/gui run build
cargo run --locked -p faro-gui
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
- [Operations Guide](docs/operations.md)
