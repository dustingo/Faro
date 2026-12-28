const AVATAR_CATALOG = [
  { id: "ink-blue", zh: "墨蓝领航", en: "Ink Blue" },
  { id: "warm-terracotta", zh: "赤陶巡航", en: "Terracotta" },
  { id: "silver-lilac", zh: "银紫观测", en: "Silver Lilac" },
  { id: "teal-night", zh: "青夜守望", en: "Teal Night" },
  { id: "rose-noon", zh: "暮粉通讯", en: "Rose Noon" },
  { id: "golden-hour", zh: "暖金灯塔", en: "Golden Hour" },
  { id: "soft-sage", zh: "柔绿记录", en: "Soft Sage" },
  { id: "plum-dusk", zh: "梅紫值班", en: "Plum Dusk" },
];

const AVATAR_IDS = new Set(AVATAR_CATALOG.map((a) => a.id));

function renderAvatarSvg(key) {
  const id = AVATAR_IDS.has(key) ? key : "ink-blue";
  return `<img src="assets/avatars/${id}.png" alt="" draggable="false" />`;
}

function cornerGlyphSvg(kind) {
  const open =
    '<svg width="9" height="9" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">';
  if (kind === "ok") return `${open}<path d="m5 12.5 4.2 4.2 9.8-9.8"/></svg>`;
  if (kind === "warn") return `${open}<path d="M12 7v6"/><circle cx="12" cy="17" r="1"/></svg>`;
  if (kind === "crit") return `${open}<path d="M6.5 6.5l11 11"/><path d="M17.5 6.5l-11 11"/></svg>`;
  return `${open}<circle cx="12" cy="12" r="7"/></svg>`;
}

function renderAvatarWithStatus(avatarKey, kind) {
  return `<span class="inbox-avatar-wrap">
    <span class="inbox-avatar-pic">${renderAvatarSvg(avatarKey)}</span>
    <span class="inbox-avatar-corner is-${kind}">${cornerGlyphSvg(kind)}</span>
  </span>`;
}

const UI_TEXT = {
  zh: {
    navDemo: "互动演示",
    navFlow: "核心能力",
    navClis: "本机环境",
    navInstall: "安装",
    navScreens: "界面一览",
    heroTitle: "让本地脚本和 AI 组队值守",
    heroSub: "一句话用本机 AI 搭好巡检链，或一键套用联动模板；平时跑轻量脚本巡检，发现异常自动拉起 AI 排查，运行中随时切入终端接管，纯原生 Rust 桌面端静默值守。",
    heroDownload: "下载 macOS Beta (Apple Silicon)",
    heroCta: "前往 GitHub",
    appInbox: "收件箱",
    appOverview: "数据概览",
    appSettings: "设置",
    appChainTree: "含联动编排",
    demoHint: "试试点左侧「+」体验一句话搭建与模板，或点「收件箱」、Bot 顶栏头像与「立即运行」体验实时接管。",
    flowTitle: "把巡检、数据概览、实时接管和历史对比串起来",
    flowSub: "切换下面三个场景，看看 Faro 怎么把单次脚本变成会协作的值守小队。",
    flowTabChain: "30 秒搭建与联动编排",
    flowTabSplit: "运行接管与分屏追问",
    flowTabNative: "数据概览与原生体验",
    clisTitle: "直接复用你本机装好的 AI CLI",
    clisBody: "不用再填一遍 API Key。Faro 直接拉起你终端里已经登录的本地 AI CLI，原有账号、工具、MCP 和 Skills 都能接着用。",
    clisCommon: "常见支持：Claude Code、Codex、Gemini CLI、Antigravity、Pi、OpenCode、Cursor Agent 等。",
    clisRightTitle: "每个 Bot 各自选模型，互不打架",
    clisRightBody: "前置巡检跑不花钱的本地脚本，根因排查交给 Claude Code，日报整理交给 Codex；需要统一代理或环境变量，在全局设置里配一次就行。",
    clisRightBody2: "长耗时任务支持开启「无超时限制」；运行中或跑完后，都能随时拉起终端接手或换另一个本地 CLI 接着聊。",
    archLeftTitle: "静默值守，只在真有事时打扰你",
    archLeftBody: "按你的计划自动在后台值班，关掉窗口也留在菜单栏继续跑，服务器无桌面环境也能常驻。",
    archLeftBody2: "支持飞书交互卡片、钉钉 ActionCard、企业微信彩色 Markdown、Slack Block Kit、Discord Embeds、Telegram、Bark、推推卡片与通用 Webhook；可按「仅异常告警」结合 AI 自主判定级别、按规则冷却与指纹去重防刷屏，也能切到「日报 / 巡检模式」每次运行稳定投递结果。",
    archRightTitle: "数据不出本机，零遥测",
    archRightBody: "没有云端中转，不收集任何遥测。所有运行记录、配置和历史会话都安安静静留在你自己的设备里。",
    archRightBody2: "凭证支持 ${VAR} 与 1Password op:// 动态注入，日志与导出自动打码；默认按 30 天保留期与 256 MB 数据库预算自动清理瘦身（星标记录永久保留）。",
    installTitle: "下载 Beta 或几条命令从源码运行",
    installSub: "桌面端基于 Rust（GPUI）原生构建，面向 Apple Silicon Mac。可直接从 GitHub Releases 下载 DMG，或使用 Xcode 命令行工具与 Rust 1.85+ 从源码启动。",
    installTabDmg: "下载 macOS DMG",
    installTabDesktop: "桌面端源码启动",
    installTabCli: "命令行与守护进程",
    copyBtn: "复制命令",
    copiedBtn: "已复制",
    docProduct: "产品设计",
    docArch: "架构说明",
    docMetrics: "指标与告警",
    docRecipes: "实战技巧",
    docOps: "安装与维护",
    runNow: "立即运行",
    running: "联动执行中...",
    compareBtn: "对比记录",
    filterAll: "全部",
    filterUnread: "未读",
    filterAlert: "异常",
    filterStarred: "收藏",
    filterAllBots: "全部 Bot",
    simulateEscalation: "回放链式联动",
    followupPlaceholder: "对这次结果继续提问…",
    compareTitle: "对比两次运行",
    analyzeDiffBtn: "用 AI 分析差异",
    searchPlaceholder: "搜索 Bot 名称、输出或日志...",
    close: "关闭",
    metricBaseline: "基准",
    metricCurrent: "对比",
    metricDelta: "差值",
    screensTitle: "界面一览",
    screensSub: "数据概览、报告卡片、运行简报与追问以及差异对比——全部由原生 GPUI 绘制。",
    shotOverview: "数据概览：运行趋势、状态分布与 Bot 脉搏",
    shotInbox: "收件箱：守塔员头像与状态角标、按 Bot 筛选与两行摘要报告卡",
    shotBrief: "联动简报与追问：顶部常驻联动条、排版报告与底部本机 CLI 追问框",
    shotCompare: "运行对比：Unified / Split 差异与指标趋势",
    ovTitle: "运行脉搏",
    ovSub: "最近 14 天运行趋势、状态分布与 Bot 健康度",
    ovTrend: "运行趋势",
    ovMix: "状态分布",
    ovLegendOk: "成功",
    ovLegendPartial: "部分",
    ovLegendFailed: "失败",
    ovBotsTitle: "Bot 脉搏",
    ovBotsSub: "最近 12 次运行状态 · 点击卡片查看详情",
    ovTotalRuns: "运行总数",
    ovSuccessRate: "成功率",
    ovAttention: "待关注",
    ovActiveBots: "在岗 Bot",
  },
  en: {
    navDemo: "Demo",
    navFlow: "Workflows",
    navClis: "Local CLI",
    navInstall: "Install",
    navScreens: "Screens",
    heroTitle: "Your local crew of Bots, always on watch.",
    heroSub: "Describe what to watch in plain words or import a starter chain in one click. Run lightweight scripts on a schedule, wake local AI CLIs when something breaks, take over live runs in a split terminal, and track a 14-day pulse in a native Rust desktop app.",
    heroDownload: "Download macOS Beta (Apple Silicon)",
    heroCta: "View on GitHub",
    appInbox: "Inbox",
    appOverview: "Overview",
    appSettings: "Settings",
    appChainTree: "Chained tree",
    demoHint: "Try '+' on the left for AI Builder & starter templates, or click Inbox, the Bot avatar, and Run now for live takeover.",
    flowTitle: "Connect checks, overview, live takeover, and historical diffs",
    flowSub: "Switch between these three workflows to see how single scripts grow into a native local crew.",
    flowTabChain: "30s setup & Bot chaining",
    flowTabSplit: "Live takeover & split follow-up",
    flowTabNative: "Overview & native desktop",
    clisTitle: "Uses the AI CLIs already on your Mac",
    clisBody: "No extra API keys needed. Faro calls the local AI CLIs already signed in on your machine, keeping your account, tools, MCP servers, and Skills.",
    clisCommon: "Works with Claude Code, Codex, Gemini CLI, Antigravity, Pi, OpenCode, Cursor Agent, and more.",
    clisRightTitle: "Each Bot picks its own CLI and model",
    clisRightBody: "Run zero-cost shell scripts for checks, route root-cause analysis to Claude Code, summarize digests with Codex, and share proxy or env profiles in Settings.",
    clisRightBody2: "Enable 'No timeout limit' for long runs, take over a live session mid-run, or swap to another local CLI anytime when following up.",
    archLeftTitle: "Quiet on watch, loud only when it matters",
    archLeftBody: "Runs on your schedule in the background. Close the window and Faro keeps watching from the menu bar or as a headless daemon.",
    archLeftBody2: "Deliver native cards to Feishu, DingTalk ActionCards, Slack Block Kit, Discord Embeds, Telegram, Bark, and Tuitui, colored Markdown to WeCom, and structured JSON to webhooks. Run in alert-only mode with AI self-assessed severity, per-rule cooldown, and fingerprint deduplication, or switch to daily digest mode to deliver every healthy check and AI report.",
    archRightTitle: "Stays on your machine, zero telemetry",
    archRightBody: "No cloud relay and no telemetry. Every run report, config, and session stays strictly on your own device.",
    archRightBody2: "Supports ${VAR} and 1Password op:// dynamic secret lookups with automatic log/export redaction, plus 30-day retention and a 256 MB SQLite size budget (starred runs are never pruned).",
    installTitle: "Download Beta DMG or build from source",
    installSub: "Desktop app is built natively in Rust (GPUI) for Apple Silicon Macs. Grab the DMG from GitHub Releases, or build from source with Xcode Command Line Tools and Rust 1.85+.",
    installTabDmg: "macOS DMG",
    installTabDesktop: "Build from source",
    installTabCli: "CLI & daemon",
    copyBtn: "Copy",
    copiedBtn: "Copied",
    docProduct: "Product design",
    docArch: "Architecture",
    docMetrics: "Metrics & rules",
    docRecipes: "Recipes & tips",
    docOps: "Operations",
    runNow: "Run now",
    running: "Running chain...",
    compareBtn: "Compare runs",
    filterAll: "All",
    filterUnread: "Unread",
    filterAlert: "Issues",
    filterStarred: "Starred",
    filterAllBots: "All Bots",
    simulateEscalation: "Replay chain",
    followupPlaceholder: "Ask about this result…",
    compareTitle: "Compare runs",
    analyzeDiffBtn: "Analyze diff with AI",
    searchPlaceholder: "Search Bots, reports, or logs...",
    close: "Close",
    metricBaseline: "Baseline",
    metricCurrent: "Current",
    metricDelta: "Delta",
    screensTitle: "Screens",
    screensSub: "Overview, report cards, brief & follow-ups, and run diffs—all rendered natively with GPUI.",
    shotOverview: "Overview: run trend, status mix, and Bot pulse",
    shotInbox: "Inbox: Watch Crew avatars with status badges, Bot filter, and scannable cards",
    shotBrief: "Brief & follow-up: top-pinned chain bar, formatted report, and local CLI prompt",
    shotCompare: "Run comparison: Unified / Split diff and metric trends",
    ovTitle: "Run pulse",
    ovSub: "14-day trends, status mix, and Bot health",
    ovTrend: "Run trend",
    ovMix: "Status mix",
    ovLegendOk: "OK",
    ovLegendPartial: "Partial",
    ovLegendFailed: "Failed",
    ovBotsTitle: "Bot pulse",
    ovBotsSub: "Last 12 run statuses · click a card for details",
    ovTotalRuns: "Total runs",
    ovSuccessRate: "Success rate",
    ovAttention: "Needs attention",
    ovActiveBots: "Active Bots",
  },
};

const WHEN_LABELS = {
  on_attention: { zh: "异常时", en: "On alert" },
  on_success: { zh: "仅成功时", en: "On success" },
  on_findings: { zh: "有新发现", en: "On findings" },
  on_failure: { zh: "失败时", en: "On failure" },
  always: { zh: "完成后", en: "Always" },
};

const FLOW_SCENARIOS = {
  chain: {
    zh: [
      {
        title: "1. 一句话搭建或套用模板起步",
        desc: "在内置「AI 创建工作台」告诉本机 AI 你想监控什么（自动写脚本并生成配置，不接触任何密钥），或一键导入只读模板；上游脚本定时巡检不花 Token。",
        code: "AI Builder / 1-click template\ndisk-watch · shell script\ndisk_pct = 89% (> 85% -> HIGH)",
        tone: "gold",
      },
      {
        title: "2. 顶部常驻联动条，按条件自动交棒",
        desc: "联动 Bot 顶部常驻紧凑链路条；下游可选触发时机（异常时 / 仅成功时 / 有新发现 / 失败时 / 完成后），AI 与脚本（FARO_UPSTREAM_*）均自动接收上游结论。",
        code: "disk-watch -> analyst (on_attention)\nscript downstream: FARO_UPSTREAM_*\nbuild -> push: on_success (skip on error)",
        tone: "gold",
      },
      {
        title: "3. 多级协作再合并发群",
        desc: "「故障分析」用本机 Claude Code 查明根因并自主判定告警级别（faro:alert），交给「值班汇总」推送飞书、Slack、Discord、Telegram 或 Bark；整条链路支持导出分享。",
        code: "analyst -> ops-digest (faro:alert=high)\nfeishu / slack / telegram / bark\nfaro bots export --with-chain -> JSON",
        tone: "emerald",
      },
    ],
    en: [
      {
        title: "1. Start with AI Builder or a template",
        desc: "Describe what to watch in the built-in AI Bot Builder (writes scripts and validates chains without touching secrets) or import a 1-click starter template. Upstream scripts run at zero token cost.",
        code: "AI Builder / 1-click template\ndisk-watch · shell script\ndisk_pct = 89% (> 85% -> HIGH)",
        tone: "gold",
      },
      {
        title: "2. Top-pinned chain bar & smart handoffs",
        desc: "Chained Bots keep a compact pipeline bar pinned at the top. Downstream AI Bots and script Bots (via FARO_UPSTREAM_* env vars and redacted context files) receive upstream findings automatically.",
        code: "disk-watch -> analyst (on_attention)\nscript downstream: FARO_UPSTREAM_*\nbuild -> push: on_success (skip on error)",
        tone: "gold",
      },
      {
        title: "3. Chain deeper and notify cleanly",
        desc: "Incident Analyst investigates with local Claude Code and self-assesses severity (faro:alert), then hands off to Ops Digest for Feishu, Slack, Discord, Telegram, or Bark—and whole chains export cleanly.",
        code: "analyst -> ops-digest (faro:alert=high)\nfeishu / slack / telegram / bark\nfaro bots export --with-chain -> JSON",
        tone: "emerald",
      },
    ],
  },
  split: {
    zh: [
      {
        title: "1. 运行中看实时动作，随时终端接管",
        desc: "AI 后台排查时实时提炼当前正在调用的工具或命令；想亲自插手，点一下「转入终端接管」就能停掉后台并在右侧终端无缝续上原会话。",
        code: "live stream -> Bash: tail access.log\nclick: Take over in terminal\nresume live session in split PTY",
        tone: "emerald",
      },
      {
        title: "2. 跑完后左看报告，右接本机终端",
        desc: "点开任意历史记录（哪怕凌晨两点的报错），在底部输入问题即展开左右分屏：左边钉住原始结论对照，右边直接拉起本机 AI CLI 接着聊。",
        code: "$ claude --resume\ncontext: report + raw log\nsplit: 46% doc | 54% pty",
        tone: "emerald",
      },
      {
        title: "3. 专注全屏、收起保留或切换模型",
        desc: "拖拽分割线调整宽度，一键专注全屏，按 Esc 收到底部保留对话切去别的 Bot，或开启「无超时限制」跑长耗时任务。",
        code: "Esc -> fold, keep alive\nFocus -> 100% terminal\nExecution -> no_timeout / 24h cap",
        tone: "emerald",
      },
    ],
    en: [
      {
        title: "1. Live action stream & mid-run takeover",
        desc: "Watch the active tool or command extracted live while an AI Bot runs. Click 'Take over in terminal' anytime to stop the background run and resume that exact session in the split PTY.",
        code: "live stream -> Bash: tail access.log\nclick: Take over in terminal\nresume live session in split PTY",
        tone: "emerald",
      },
      {
        title: "2. Post-run side-by-side split terminal",
        desc: "Open any saved run—even a 2 a.m. failure—and ask a question to open a split view: original report pinned on the left, live local CLI terminal on the right.",
        code: "$ claude --resume\ncontext: report + raw log\nsplit: 46% doc | 54% pty",
        tone: "emerald",
      },
      {
        title: "3. Resize, focus, fold, or run without timeout",
        desc: "Drag the divider, jump to full-width Focus mode, press Esc to fold while keeping the session alive, or enable 'No timeout limit' for long jobs.",
        code: "Esc -> fold, keep alive\nFocus -> 100% terminal\nExecution -> no_timeout / 24h cap",
        tone: "emerald",
      },
    ],
  },
  native: {
    zh: [
      {
        title: "1. 数据概览：运行脉搏一目了然",
        desc: "4 张 KPI 卡、14 天堆叠趋势、状态分布与 Bot 脉搏；全部静态原生绘制，没有第三方图表库，待机不重绘。",
        code: "kpi: runs · success · alerts · bots\ntrend: 14-day stacked bars\nbot pulse: last 12 run dots",
        tone: "emerald",
      },
      {
        title: "2. 纯原生 Rust (GPUI) 与存储预算",
        desc: "无 WebView / Electron、无待机动画循环（实测稳态约 87 MB、待机 CPU ~0%）；默认 30 天保留期与 256 MB SQLite 预算自动增量瘦身，星标记录永久保留。",
        code: "idle: ~87 MB · ~0% CPU\nretention: 30d · 256 MB budget\nsqlite: WAL + FTS5 trigram",
        tone: "emerald",
      },
      {
        title: "3. 对比、拖放与全键盘导航",
        desc: "同 Bot 任意两次运行并排或行内比对输出差异，自动绘制历史指标趋势线；拖入文件或脚本即可继续追问或新建 Bot；快捷键 ⌘K、⌘2/3/4、⌥↑/⌥↓ 与 j/k。",
        code: "diff: Unified / Split + metric trends\ndrop: file -> PTY / new script Bot\nkeys: ⌘K · ⌘2/3/4 · ⌥↑↓ · j/k",
        tone: "emerald",
      },
    ],
    en: [
      {
        title: "1. Overview: the run pulse at a glance",
        desc: "Four KPI cards, a 14-day stacked trend, status mix, and Bot pulse cards—all static native GPUI primitives with no chart library and no idle repaint.",
        code: "kpi: runs · success · alerts · bots\ntrend: 14-day stacked bars\nbot pulse: last 12 run dots",
        tone: "emerald",
      },
      {
        title: "2. Native Rust (GPUI) & bounded storage",
        desc: "No WebView or Electron and zero idle animation (~87 MB steady, ~0% idle CPU). Default 30-day retention and a 256 MB SQLite budget compact old runs automatically while keeping starred runs.",
        code: "idle: ~87 MB · ~0% CPU\nretention: 30d · 256 MB budget\nsqlite: WAL + FTS5 trigram",
        tone: "emerald",
      },
      {
        title: "3. Diffs, drag-and-drop, and keyboard-first flow",
        desc: "Compare any two runs inline or side by side with historical metric trends; drop files or scripts to follow up or create a Bot; move fast with ⌘K, ⌘2/3/4, ⌥↑/⌥↓, and j/k.",
        code: "diff: Unified / Split + metric trends\ndrop: file -> PTY / new script Bot\nkeys: ⌘K · ⌘2/3/4 · ⌥↑↓ · j/k",
        tone: "emerald",
      },
    ],
  },
};

const INSTALL_SNIPPETS = {
  dmg: {
    label: "macOS Apple Silicon · GitHub Releases (v0.3.0-beta.5)",
    code: `# 1. Download Faro-0.3.0-beta.5-arm64.dmg & .sha256 from:\n#    https://github.com/dustingo/Faro/releases\n# 2. Verify SHA-256 checksum:\nshasum -a 256 -c Faro-0.3.0-beta.5-arm64.dmg.sha256\n# 3. Open the DMG and drag Faro.app to /Applications`,
  },
  desktop: {
    label: "macOS Apple Silicon · faro_gpui",
    code: `cargo run --locked -p faro_gpui`,
  },
  cli: {
    label: "faro-cli · isolated workspace, runs & chain export",
    code: `cargo build --release --locked -p faro-cli
FARO_DATA_DIR="$(mktemp -d)"
./target/release/faro --data-dir "$FARO_DATA_DIR" bots create \\
  --id hello --name Hello --bot-type cli_task \\
  --params '{"script_command":"/usr/bin/printf","script_args":["Hello from Faro"]}'
./target/release/faro --data-dir "$FARO_DATA_DIR" bots run hello --json
./target/release/faro --data-dir "$FARO_DATA_DIR" runs list --bot hello
./target/release/faro --data-dir "$FARO_DATA_DIR" bots export hello --with-chain -o hello-chain.json`,
  },
};

function createInitialBots() {
  return [
    {
      id: "disk-watch",
      avatar: "warm-terracotta",
      seat: { x: 40, y: 58 },
      name: { zh: "磁盘巡检", en: "Disk Watch" },
      sub: { zh: "当前 2 项异常", en: "2 current issues" },
      schedule: { zh: "每 15 分钟", en: "Every 15m" },
      upstreamId: null,
      when: null,
      hasCompare: true,
      runs: [
        {
          id: "dw-2",
          numId: 101,
          time: "2026-12-15 08:45:02",
          status: "alert",
          statusLabel: { zh: "部分完成", en: "Partial" },
          triggerLabel: { zh: "定时执行 · 规则连续命中 2/2", en: "Scheduled · Rule matched 2/2" },
          unread: true,
          starred: false,
          metrics: [
            { label: { zh: "根分区占用", en: "Root disk" }, value: "89%", delta: { zh: "阈值 > 85%", en: "Rule > 85%" }, tone: "alert" },
            { label: { zh: "退出码", en: "Exit code" }, value: "0", delta: { zh: "脚本正常退出", en: "Script exited 0" }, tone: "ok" },
            { label: { zh: "执行耗时", en: "Duration" }, value: "48 ms", delta: { zh: "无模型调用", en: "Local script" }, tone: "ok" },
          ],
          heading: { zh: "磁盘占用连续两次超过 85%", en: "Disk usage exceeded 85% twice in a row" },
          bullets: {
            zh: [
              "触发告警规则：disk_pct > 85（连续命中 2 次），已自动交接给下游「故障分析」。",
            ],
            en: [
              "Rule disk_pct > 85 matched twice in a row and automatically triggered Incident Analyst.",
            ],
          },
          stdout: `$ /usr/local/bin/check-disk.sh
/dev/disk3s1s1   460Gi  409Gi   51Gi    89%  /
TOP_GROWTH /var/log/nginx/access.log (+14.2 GiB)
FARO_METRIC disk_pct=89`,
          compareData: {
            baseLabel: "#98 · 08:30:02",
            currLabel: "#101 · 08:45:02",
            rows: [
              { metric: "disk_pct", base: "86", curr: "89", delta: "+3" },
              { metric: "duration_ms", base: "44", curr: "48", delta: "+4" },
              { metric: "exit_code", base: "0", curr: "0", delta: "0" },
            ],
            diffDel: "- FARO_METRIC disk_pct=86",
            diffAdd: "+ FARO_METRIC disk_pct=89\n+ TOP_GROWTH /var/log/nginx/access.log (+14.2 GiB)",
            aiSummary: {
              zh: "15 分钟内 /var/log/nginx/access.log 继续增长，占用从 86% 升至 89%。",
              en: "Root disk rose from 86% to 89% due to ongoing writes in /var/log/nginx/access.log.",
            },
          },
        },
        {
          id: "dw-1",
          numId: 98,
          time: "2026-12-15 08:30:02",
          status: "alert",
          statusLabel: { zh: "部分完成", en: "Partial" },
          triggerLabel: { zh: "定时执行 · 第 1/2 次命中", en: "Scheduled · Match 1/2" },
          unread: false,
          starred: false,
          metrics: [
            { label: { zh: "根分区占用", en: "Root disk" }, value: "86%", delta: { zh: "首次超阈值", en: "First breach" }, tone: "alert" },
            { label: { zh: "退出码", en: "Exit code" }, value: "0", delta: { zh: "正常", en: "Clean" }, tone: "ok" },
            { label: { zh: "执行耗时", en: "Duration" }, value: "44 ms", delta: { zh: "本地脚本", en: "Local script" }, tone: "ok" },
          ],
          heading: { zh: "首次检测到磁盘占用 86%", en: "First sample above 85% threshold" },
          bullets: {
            zh: ["规则要求连续两次命中，本次仅落盘观察数据，未提前触发下游。"],
            en: ["Requires 2 consecutive hits; stored observation without triggering downstream yet."],
          },
          stdout: `$ /usr/local/bin/check-disk.sh\nFARO_METRIC disk_pct=86`,
        },
      ],
    },
    {
      id: "incident-analyst",
      avatar: "ink-blue",
      seat: { x: 60, y: 58 },
      name: { zh: "故障分析", en: "Incident Analyst" },
      sub: { zh: "已定位 /var/log/nginx/access...", en: "Located access.log spike" },
      schedule: { zh: "上游联动", en: "Chained" },
      upstreamId: "disk-watch",
      when: "on_attention",
      hasCompare: false,
      runs: [
        {
          id: "ia-1",
          numId: 102,
          parentBotId: "disk-watch",
          parentRunNum: 101,
          time: "2026-12-15 08:45:09",
          status: "ok",
          statusLabel: { zh: "成功", en: "Succeeded" },
          triggerLabel: { zh: "协同触发 · Claude Code / Sonnet", en: "Chained · Claude Code / Sonnet" },
          unread: true,
          starred: true,
          metrics: [
            { label: { zh: "根分区占用", en: "Root disk" }, value: "89%", delta: { zh: "阈值 > 85%", en: "Rule > 85%" }, tone: "alert" },
            { label: { zh: "可回收空间", en: "Reclaimable" }, value: "14.2 GiB", delta: { zh: "/var/log/nginx", en: "/var/log/nginx" }, tone: "ok" },
            { label: { zh: "排查耗时", en: "Duration" }, value: "6.4 s", delta: { zh: "claude / sonnet", en: "claude / sonnet" }, tone: "ok" },
          ],
          heading: { zh: "根因定位 · Nginx 502 重试导致日志暴涨", en: "Root cause: Nginx 502 retry loop" },
          bullets: {
            zh: [
              "仅接收上游「磁盘巡检」的触发摘要与变化增量，通过本机 Claude Code 只读排查确认 02:10 起的压测重放写入了 14.2 GiB 错误日志。",
              "建议：先停掉 127.0.0.1 的重放进程，再执行 sudo nginx -s reopen 安全轮转。",
            ],
            en: [
              "Received Disk Watch trigger summary and delta; local Claude Code traced 14.2 GiB of writes in access.log to a replay worker.",
              "Next step: stop the replay worker and run sudo nginx -s reopen to rotate safely.",
            ],
          },
          stdout: `$ claude -p --model sonnet\n[upstream] disk-watch #101 -> HIGH (disk_pct=89)\n[summary] 14.2 GiB from 127.0.0.1 upstream 502 retries`,
        },
      ],
    },
    {
      id: "ops-digest",
      avatar: "plum-dusk",
      seat: { x: 77, y: 58 },
      name: { zh: "值班汇总", en: "Ops Digest" },
      sub: { zh: "已将根因摘要同步至飞书值班群", en: "Sent summary to Feishu" },
      schedule: { zh: "上游联动", en: "Chained" },
      upstreamId: "incident-analyst",
      when: "always",
      hasCompare: false,
      runs: [
        {
          id: "od-1",
          numId: 103,
          parentBotId: "incident-analyst",
          parentRunNum: 102,
          time: "2026-12-15 08:45:14",
          status: "ok",
          statusLabel: { zh: "成功", en: "Succeeded" },
          triggerLabel: { zh: "协同触发 · Codex / GPT-5", en: "Chained · Codex / GPT-5" },
          unread: false,
          starred: false,
          metrics: [
            { label: { zh: "联动深度", en: "Chain depth" }, value: "第 3 级", delta: { zh: "最多支持 5 级", en: "Max 5 hops" }, tone: "ok" },
            { label: { zh: "投递渠道", en: "Channel" }, value: "飞书卡片", delta: { zh: "内容指纹去重", en: "Deduped" }, tone: "ok" },
            { label: { zh: "执行耗时", en: "Duration" }, value: "3.1 s", delta: { zh: "codex / gpt-5", en: "codex / gpt-5" }, tone: "ok" },
          ],
          heading: { zh: "值班通报已送达飞书值班群", en: "On-call digest delivered to Feishu" },
          bullets: {
            zh: ["已把上游「故障分析」定位的 Nginx 日志异常与恢复命令合并推送到值班群。"],
            en: ["Consolidated Incident Analyst findings and recovery commands into a Feishu on-call message."],
          },
          stdout: `[chain] triggered by incident-analyst #102\n[notify] feishu -> delivered`,
        },
      ],
    },
    {
      id: "build-perf",
      avatar: "silver-lilac",
      seat: { x: 31, y: 80 },
      name: { zh: "构建性能", en: "Build Perf" },
      sub: { zh: "前端构建耗时 38 秒，比前一天...", en: "Build 38s (-14s)" },
      schedule: { zh: "每天 08:45", en: "Daily 08:45" },
      upstreamId: null,
      when: null,
      hasCompare: true,
      runs: [
        {
          id: "bp-2",
          numId: 106,
          time: "2026-12-15 08:45:12",
          status: "ok",
          statusLabel: { zh: "成功", en: "Succeeded" },
          triggerLabel: { zh: "定时执行 · exit_code=0", en: "Scheduled · exit_code=0" },
          unread: false,
          starred: false,
          metrics: [
            { label: { zh: "build_seconds", en: "build_seconds" }, value: "38 s", delta: { zh: "比上次快 14 秒", en: "14s faster" }, tone: "ok" },
            { label: { zh: "退出码", en: "Exit code" }, value: "0", delta: { zh: "构建通过", en: "Clean" }, tone: "ok" },
            { label: { zh: "产物体积", en: "Binary size" }, value: "14.2 MB", delta: { zh: "-0.4 MB", en: "-0.4 MB" }, tone: "ok" },
          ],
          heading: { zh: "原生桌面端构建耗时从 52 秒降到 38 秒", en: "Native desktop build dropped from 52s to 38s" },
          bullets: {
            zh: ["点击右上角「对比记录」可直接查看两次运行的指标差值、Unified / Split diff 与趋势变化。"],
            en: ["Click Compare runs in the toolbar to inspect metric deltas, Unified/Split diffs, and trend charts."],
          },
          stdout: `$ cargo build --release --locked -p faro_gpui\nFinished release target(s) in 38s\nFARO_METRIC build_seconds=38`,
          compareData: {
            baseLabel: "#99 · 2026-12-14 08:45:12",
            currLabel: "#106 · 2026-12-15 08:45:12",
            rows: [
              { metric: "exit_code", base: "0", curr: "0", delta: "0" },
              { metric: "duration_ms", base: "52000 ms", curr: "38000 ms", delta: "-14000 ms" },
              { metric: "build_seconds", base: "52", curr: "38", delta: "-14" },
            ],
            diffDel: "- Finished release target(s) in 52s\n- FARO_METRIC build_seconds=52",
            diffAdd: "+ Finished release target(s) in 38s\n+ FARO_METRIC build_seconds=38",
            aiSummary: {
              zh: "启用增量编译缓存并移除冗余构建步骤后，原生桌面端编译耗时从 52 秒降至 38 秒（缩短 26.9%），零警告通过。",
              en: "Incremental Rust cache dropped native build duration 26.9% (52s -> 38s) with zero warnings.",
            },
          },
        },
        {
          id: "bp-1",
          numId: 99,
          time: "2026-12-14 08:45:12",
          status: "ok",
          statusLabel: { zh: "成功", en: "Succeeded" },
          triggerLabel: { zh: "定时执行 · 基准记录", en: "Scheduled · Baseline" },
          unread: false,
          starred: false,
          metrics: [
            { label: { zh: "build_seconds", en: "build_seconds" }, value: "52 s", delta: { zh: "基准记录", en: "Baseline" }, tone: "ok" },
            { label: { zh: "退出码", en: "Exit code" }, value: "0", delta: { zh: "正常", en: "Clean" }, tone: "ok" },
            { label: { zh: "产物体积", en: "Binary size" }, value: "14.6 MB", delta: { zh: "基准", en: "Baseline" }, tone: "ok" },
          ],
          heading: { zh: "基准构建记录（52 秒）", en: "Baseline build record (52s)" },
          bullets: {
            zh: ["上一期构建完成。"],
            en: ["Baseline build finished cleanly."],
          },
          stdout: `$ cargo build --release --locked -p faro_gpui\nFinished release target(s) in 52s\nFARO_METRIC build_seconds=52`,
        },
      ],
    },
    {
      id: "backup-check",
      avatar: "teal-night",
      seat: { x: 56, y: 40 },
      name: { zh: "备份检查", en: "Nightly Backup" },
      sub: { zh: "1 条历史异常未读", en: "1 unread past error" },
      schedule: { zh: "每天 02:00 / 03:00", en: "Daily 02:00 & 03:00" },
      upstreamId: null,
      when: null,
      hasCompare: true,
      runs: [
        {
          id: "bc-2",
          numId: 104,
          time: "2026-12-15 03:00:18",
          status: "ok",
          statusLabel: { zh: "成功", en: "Succeeded" },
          triggerLabel: { zh: "定时执行 · 02:00 失败仍保留", en: "Scheduled · 02:00 kept" },
          unread: false,
          starred: false,
          metrics: [
            { label: { zh: "快照大小", en: "Snapshot" }, value: "1.84 GB", delta: { zh: "SHA-256 已校验", en: "SHA-256 verified" }, tone: "ok" },
            { label: { zh: "退出码", en: "Exit code" }, value: "0", delta: { zh: "正常完成", en: "Clean" }, tone: "ok" },
            { label: { zh: "历史失败未读", en: "Unread error" }, value: "1", delta: { zh: "切换日期查看", en: "Pick 02:00 above" }, tone: "alert" },
          ],
          heading: { zh: "03:00 全量备份校验通过", en: "03:00 backup snapshot verified" },
          bullets: {
            zh: ["后来的成功不会擦除之前的未读失败，在上方日期选择框切到 02:00:14 即可直接复盘并追问原因。"],
            en: ["Later successes never erase earlier unread failures. Switch to 02:00:14 above to inspect and follow up."],
          },
          stdout: `$ /usr/local/bin/verify-backup.sh\nbackup_ok snapshot=2026-12-15T03:00Z sha256=8d91...4e2f`,
          compareData: {
            baseLabel: "#100 · 02:00:14 (Failed)",
            currLabel: "#104 · 03:00:18 (OK)",
            rows: [
              { metric: "exit_code", base: "1", curr: "0", delta: "-1" },
              { metric: "duration_ms", base: "30012 ms", curr: "4180 ms", delta: "-25832 ms" },
            ],
            diffDel: "- stderr: pg_dump: connection to server at 10.0.4.12 timed out",
            diffAdd: "+ backup_ok snapshot=2026-12-15T03:00Z sha256=8d91...4e2f",
            aiSummary: {
              zh: "02:00 因连接 10.0.4.12 超时（30s）失败，03:00 避开夜间批处理窗口后 4.18 秒成功。",
              en: "02:00 timed out after 30s; 03:00 succeeded in 4.18s.",
            },
          },
        },
        {
          id: "bc-1",
          numId: 100,
          time: "2026-12-15 02:00:14",
          status: "alert",
          statusLabel: { zh: "失败", en: "Failed" },
          triggerLabel: { zh: "定时执行 · exit_code=1", en: "Scheduled · exit_code=1" },
          unread: true,
          starred: true,
          metrics: [
            { label: { zh: "退出码", en: "Exit code" }, value: "1", delta: { zh: "连接超时", en: "Timed out" }, tone: "alert" },
            { label: { zh: "耗时", en: "Duration" }, value: "30.0 s", delta: { zh: "达到超时上限", en: "Hit limit" }, tone: "alert" },
            { label: { zh: "星标保留", en: "Starred" }, value: "★", delta: { zh: "不自动清理", en: "Never pruned" }, tone: "ok" },
          ],
          heading: { zh: "02:00 数据库备份连接超时", en: "02:00 backup timed out" },
          bullets: {
            zh: ["可在下方输入问题直接拉起左右对照分屏终端排查这次超时原因。"],
            en: ["Ask a question below to launch a split terminal grounded on this failed run."],
          },
          stdout: `$ /usr/local/bin/verify-backup.sh\nstderr: pg_dump: error: connection to server at 10.0.4.12 timed out`,
        },
      ],
    },
    {
      id: "daily-brief",
      avatar: "rose-noon",
      seat: { x: 76, y: 40 },
      name: { zh: "研发晨报", en: "Daily Brief" },
      sub: { zh: "昨天合并了 8 个改动，回归通过", en: "8 PRs merged, 124/124 pass" },
      schedule: { zh: "工作日 09:00", en: "Weekdays 09:00" },
      upstreamId: null,
      when: null,
      hasCompare: false,
      runs: [
        {
          id: "db-1",
          numId: 107,
          time: "2026-12-15 09:00:16",
          status: "ok",
          statusLabel: { zh: "成功", en: "Succeeded" },
          triggerLabel: { zh: "定时执行 · Codex / GPT-5", en: "Scheduled · Codex / GPT-5" },
          unread: false,
          starred: true,
          metrics: [
            { label: { zh: "合并请求", en: "Merged PRs" }, value: "8", delta: { zh: "比前一天多 2 个", en: "+2 vs yesterday" }, tone: "ok" },
            { label: { zh: "回归测试", en: "Regression" }, value: "124 / 124", delta: { zh: "全部通过", en: "All passing" }, tone: "ok" },
            { label: { zh: "导出耗时", en: "Export time" }, value: "3.2 s", delta: { zh: "缩短 46%", en: "46% faster" }, tone: "ok" },
          ],
          heading: { zh: "研发晨报 · 订单导出完成回归验证", en: "Morning brief: Order export verified" },
          bullets: {
            zh: [
              "已开启「每次运行投递（日报模式）」，每日晨报完整推送飞书，同时自动记录跨次趋势与无变化静默。",
            ],
            en: [
              "Daily digest delivery sends every morning brief to Feishu while tracking cross-run trends and unchanged silencing.",
            ],
          },
          stdout: `[codex / gpt-5] summarized 8 merged PRs and nightly CI results`,
        },
      ],
    },
  ];
}

const state = {
  lang: "zh",
  appTheme: "dark",
  view: "overview", // bot | inbox | overview
  selectedBotId: "incident-analyst",
  selectedRunIndex: 0,
  inboxFilter: "all",
  inboxBotId: "all",
  flowScenario: "chain",
  installTab: "dmg",
  isRunningChain: false,
  chainPhase: "idle", // idle | step1 | relay1 | step2 | relay2 | step3 | done
  dockLayout: "", // "" | "split" | "focus" | "fold"
  dockQuestion: "",
  dockModel: "Claude Code / Sonnet",
  dockStreaming: false,
  dockLines: [],
  bots: createInitialBots(),
};

let toastTimer = null;
let chainTimers = [];

function clearChainTimers() {
  chainTimers.forEach((id) => clearTimeout(id));
  chainTimers = [];
}

function tr(key) {
  return UI_TEXT[state.lang][key] ?? key;
}

function getBot(id = state.selectedBotId) {
  return state.bots.find((b) => b.id === id) || state.bots[0];
}

function getCurrentRun(bot = getBot()) {
  const idx = Math.min(state.selectedRunIndex, bot.runs.length - 1);
  return bot.runs[Math.max(0, idx)];
}

function showToast(msg) {
  const el = document.getElementById("app-toast");
  if (!el) return;
  el.textContent = msg;
  el.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    el.hidden = true;
  }, 3600);
}

function escapeHtml(str) {
  return String(str)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function renderStaticI18n() {
  document.documentElement.lang = state.lang === "zh" ? "zh-CN" : "en";
  document.querySelectorAll("[data-i18n]").forEach((el) => {
    const key = el.dataset.i18n;
    if (UI_TEXT[state.lang][key]) el.textContent = UI_TEXT[state.lang][key];
  });
  document.querySelectorAll(".lang-btn").forEach((btn) => {
    btn.classList.toggle("is-active", btn.dataset.lang === state.lang);
  });
}

function renderRailBotNode(bot) {
  const latest = bot.runs[0];
  const children = state.bots.filter((b) => b.upstreamId === bot.id);
  const active = state.view === "bot" && state.selectedBotId === bot.id;
  const isPulsing =
    (state.chainPhase === "step1" && bot.id === "disk-watch") ||
    ((state.chainPhase === "relay1" || state.chainPhase === "step2") && bot.id === "incident-analyst") ||
    ((state.chainPhase === "relay2" || state.chainPhase === "step3") && bot.id === "ops-digest");
  const dotClass = isPulsing ? "running" : latest.status === "alert" ? "alert" : "ok";
  const whenText = bot.when ? (WHEN_LABELS[bot.when]?.[state.lang] ?? bot.when) : "";

  const childrenHtml = children.length
    ? `<div class="bot-chain-children ${state.isRunningChain ? "is-active-chain" : ""}">
        ${children.map((c) => renderRailBotNode(c)).join("")}
      </div>`
    : "";

  return `
    <div class="bot-chain-node">
      <button type="button" class="rail-bot-item ${active ? "is-active" : ""} ${isPulsing ? "is-pulsing" : ""}" data-select-bot="${bot.id}">
        <span class="bot-avatar">${renderAvatarSvg(bot.avatar)}</span>
        <span class="rail-bot-meta">
          <span class="rail-bot-title-row">
            <span class="rail-bot-name">${escapeHtml(bot.name[state.lang])}</span>
            ${whenText ? `<span class="chain-when-text">${escapeHtml(whenText)}</span>` : ""}
            <span class="status-dot ${dotClass}"></span>
          </span>
          <span class="rail-bot-sub">${escapeHtml(bot.sub[state.lang])}</span>
        </span>
      </button>
      ${childrenHtml}
    </div>`;
}

function renderRail() {
  const unread = state.bots.reduce(
    (sum, bot) => sum + bot.runs.filter((r) => r.unread).length,
    0,
  );
  document.getElementById("rail-unread-count").textContent = String(unread);
  document.getElementById("nav-inbox").classList.toggle("is-active", state.view === "inbox");
  document.getElementById("nav-overview")?.classList.toggle("is-active", state.view === "overview");

  const roots = state.bots.filter((b) => !b.upstreamId);
  const listEl = document.getElementById("rail-bot-list");
  listEl.innerHTML = roots.map((b) => renderRailBotNode(b)).join("");

  listEl.querySelectorAll("[data-select-bot]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.view = "bot";
      state.selectedBotId = btn.dataset.selectBot;
      state.selectedRunIndex = 0;
      state.dockLayout = "";
      renderApp();
    });
  });
}

function renderToolbar() {
  const bar = document.getElementById("app-toolbar");
  if (state.view === "inbox") {
    bar.innerHTML = `
      <div class="toolbar-left">
        <h2 class="toolbar-title">${tr("appInbox")}</h2>
      </div>
      <div class="toolbar-actions">
        <button type="button" class="app-btn" id="btn-mark-all-read">${state.lang === "zh" ? "全部标为已读" : "Mark all read"}</button>
      </div>`;
    document.getElementById("btn-mark-all-read")?.addEventListener("click", () => {
      state.bots.forEach((b) => b.runs.forEach((r) => (r.unread = false)));
      renderApp();
    });
    return;
  }

  if (state.view === "overview") {
    bar.innerHTML = `
      <div class="toolbar-left">
        <h2 class="toolbar-title">${tr("appOverview")}</h2>
        <span class="toolbar-sub">${state.lang === "zh" ? "⌘4 · 近 14 天运行脉搏" : "⌘4 · 14-day run pulse"}</span>
      </div>
      <div class="toolbar-actions"></div>`;
    return;
  }

  const bot = getBot();
  const run = getCurrentRun(bot);
  bar.innerHTML = `
    <div class="toolbar-left">
      <button type="button" class="toolbar-avatar-btn" id="btn-toolbar-avatar" title="${state.lang === "zh" ? "点击更换守塔员形象" : "Click to change Watch Crew avatar"}">
        <span class="bot-avatar">${renderAvatarSvg(bot.avatar)}</span>
      </button>
      <h2 class="toolbar-title">${escapeHtml(bot.name[state.lang])}</h2>
    </div>
    <div class="toolbar-actions">
      <button type="button" class="app-btn app-btn-ghost" id="btn-sched-info" title="${escapeHtml(bot.schedule[state.lang])}">
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3.5 2"/></svg>
        <span>${escapeHtml(bot.schedule[state.lang])}</span>
      </button>
      ${bot.hasCompare && run.compareData ? `<button type="button" class="app-btn" id="btn-open-compare">${tr("compareBtn")}</button>` : ""}
      <button type="button" class="app-btn app-btn-primary" id="btn-run-now" ${state.isRunningChain ? "disabled" : ""}>
        <svg width="13" height="13" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M7 5.5v13l11-6.5-11-6.5z"/></svg>
        <span>${state.isRunningChain ? tr("running") : tr("runNow")}</span>
      </button>
      <button type="button" class="app-icon-btn" id="btn-app-more" aria-label="More actions" title="•••">•••</button>
    </div>`;

  document.getElementById("btn-toolbar-avatar")?.addEventListener("click", () => openAvatarPickerOverlay(bot));
  document.getElementById("btn-sched-info")?.addEventListener("click", () => {
    showToast(state.lang === "zh" ? `当前调度：${bot.schedule.zh}` : `Schedule: ${bot.schedule.en}`);
  });
  document.getElementById("btn-open-compare")?.addEventListener("click", openCompareOverlay);
  document.getElementById("btn-run-now")?.addEventListener("click", simulateRunNow);
  document.getElementById("btn-app-more")?.addEventListener("click", () => {
    if (bot.hasCompare && run.compareData) openCompareOverlay();
    else openSettingsOverlay();
  });
}

function renderChainStageHtml(bot) {
  if (!["disk-watch", "incident-analyst", "ops-digest"].includes(bot.id)) return "";
  const disk = getBot("disk-watch");
  const analyst = getBot("incident-analyst");
  const digest = getBot("ops-digest");

  const nodeState = (id) => {
    if (state.chainPhase === "step1" && id === "disk-watch") return state.lang === "zh" ? "正在执行" : "Running";
    if (state.chainPhase === "relay1" && id === "disk-watch") return state.lang === "zh" ? "传递信号" : "Sending";
    if ((state.chainPhase === "relay1" || state.chainPhase === "step2") && id === "incident-analyst")
      return state.lang === "zh" ? "接收协同" : "Receiving";
    if ((state.chainPhase === "relay2" || state.chainPhase === "step3") && id === "ops-digest")
      return state.lang === "zh" ? "接收协同" : "Receiving";
    if (state.chainPhase === "done") return state.lang === "zh" ? "已协同完成" : "Synced";
    return id === "disk-watch"
      ? (state.lang === "zh" ? "部分完成" : "Partial")
      : (state.lang === "zh" ? "已协同完成" : "Synced");
  };

  const e1Class =
    state.chainPhase === "relay1"
      ? "is-relaying"
      : state.chainPhase === "step2"
        ? "is-streaming"
        : state.chainPhase === "done" || state.chainPhase === "relay2" || state.chainPhase === "step3"
          ? "is-done"
          : "";
  const e2Class =
    state.chainPhase === "relay2"
      ? "is-relaying"
      : state.chainPhase === "step3"
        ? "is-streaming"
        : state.chainPhase === "done"
          ? "is-done"
          : "";
  const e1Label =
    state.chainPhase === "relay1"
      ? (state.lang === "zh" ? "交棒传递" : "Relaying")
      : (WHEN_LABELS[analyst.when]?.[state.lang] ?? analyst.when);
  const e2Label =
    state.chainPhase === "relay2"
      ? (state.lang === "zh" ? "交棒传递" : "Relaying")
      : (WHEN_LABELS[digest.when]?.[state.lang] ?? digest.when);

  const conduitSvg = `
    <svg class="chain-edge-line" viewBox="0 0 80 14" aria-hidden="true">
      <path class="conduit-track" d="M 3 7 L 73 7" />
      <circle class="conduit-comet" cx="8" cy="7" r="2.3" />
      <path class="conduit-chevron" d="M 70.5 3.6 L 75.5 7 L 70.5 10.4" />
    </svg>`;

  const whenOptions = Object.entries(WHEN_LABELS)
    .map(
      ([val, lbl]) =>
        `<option value="${val}" ${analyst.when === val ? "selected" : ""}>${state.lang === "zh" ? `联动条件：${lbl.zh}` : `Trigger: ${lbl.en}`}</option>`,
    )
    .join("");

  return `
    <section class="chain-stage ${state.isRunningChain ? "is-live" : ""}">
      <div class="chain-stage-head">
        <span class="chain-stage-title">${state.lang === "zh" ? "协作链路 · 顶部常驻" : "Pipeline chain · Top-pinned"}</span>
        <div class="chain-stage-controls">
          <select class="chain-select" id="chain-when-select" aria-label="Trigger condition">${whenOptions}</select>
        </div>
      </div>
      <div class="chain-flow-row">
        <button type="button" class="chain-node-btn ${bot.id === disk.id ? "is-current" : ""} ${state.chainPhase === "step1" ? "is-active-node" : ""}" data-chain-jump="disk-watch">
          <span class="bot-avatar">${renderAvatarSvg(disk.avatar)}</span>
          <span>
            <span class="chain-node-name">${escapeHtml(disk.name[state.lang])}</span>
            <span class="chain-node-state">${escapeHtml(nodeState("disk-watch"))}</span>
          </span>
        </button>

        <div class="chain-edge ${e1Class}">
          <span class="chain-edge-label">${escapeHtml(e1Label)}</span>
          ${conduitSvg}
        </div>

        <button type="button" class="chain-node-btn ${bot.id === analyst.id ? "is-current" : ""} ${state.chainPhase === "step2" ? "is-active-node" : ""}" data-chain-jump="incident-analyst">
          <span class="bot-avatar">${renderAvatarSvg(analyst.avatar)}</span>
          <span>
            <span class="chain-node-name">${escapeHtml(analyst.name[state.lang])}</span>
            <span class="chain-node-state">${escapeHtml(nodeState("incident-analyst"))}</span>
          </span>
        </button>

        <div class="chain-edge ${e2Class}">
          <span class="chain-edge-label">${escapeHtml(e2Label)}</span>
          ${conduitSvg}
        </div>

        <button type="button" class="chain-node-btn ${bot.id === digest.id ? "is-current" : ""} ${state.chainPhase === "step3" ? "is-active-node" : ""}" data-chain-jump="ops-digest">
          <span class="bot-avatar">${renderAvatarSvg(digest.avatar)}</span>
          <span>
            <span class="chain-node-name">${escapeHtml(digest.name[state.lang])}</span>
            <span class="chain-node-state">${escapeHtml(nodeState("ops-digest"))}</span>
          </span>
        </button>
      </div>
    </section>`;
}

function renderLiveFocusBarHtml(bot) {
  if (!state.isRunningChain) return "";
  let actionText = "";
  let canTakeover = false;
  if (state.chainPhase === "step1" && bot.id === "disk-watch") {
    actionText = "/usr/local/bin/check-disk.sh · sampling /dev/disk3s1s1";
  } else if ((state.chainPhase === "relay1" || state.chainPhase === "step2") && bot.id === "incident-analyst") {
    actionText =
      state.lang === "zh"
        ? "Claude Code · Bash: tail -n 120 /var/log/nginx/access.log"
        : "Claude Code · Bash: tail -n 120 /var/log/nginx/access.log";
    canTakeover = true;
  } else if ((state.chainPhase === "relay2" || state.chainPhase === "step3") && bot.id === "ops-digest") {
    actionText =
      state.lang === "zh"
        ? "Codex · 正在汇总根因摘要并组装飞书卡片…"
        : "Codex · Formatting root-cause digest for Feishu card…";
    canTakeover = true;
  }
  if (!actionText) return "";
  return `
    <div class="live-focus-bar">
      <div class="live-focus-left">
        <span class="fine-spinner" aria-hidden="true"></span>
        <span class="live-focus-text">${escapeHtml(actionText)}</span>
      </div>
      ${
        canTakeover
          ? `<button type="button" class="takeover-btn" id="btn-takeover-live">${state.lang === "zh" ? "转入终端接管" : "Take over in terminal"}</button>`
          : ""
      }
    </div>`;
}

function takeoverLiveSession() {
  clearChainTimers();
  state.isRunningChain = false;
  state.chainPhase = "idle";
  const bot = getBot();
  const isDigest = bot.id === "ops-digest";
  state.dockModel = isDigest ? "Codex / GPT-5" : "Claude Code / Sonnet";
  state.dockQuestion =
    state.lang === "zh"
      ? "（已从运行中实时流接管原会话）"
      : "(Took over live session mid-run)";
  state.dockLayout = "split";
  state.dockLines = [
    { cls: "ansi-ok", text: isDigest ? "$ codex resume sess_92c4" : "$ claude --resume sess_84a1" },
    {
      cls: "ansi-muted",
      text:
        state.lang === "zh"
          ? `已平稳停止后台执行，在交互终端内续接「${bot.name.zh}」当前上下文`
          : `Stopped background run and resumed ${bot.name.en} live session in split PTY`,
    },
    { cls: "", text: "" },
    {
      cls: "ansi-bold",
      text:
        state.lang === "zh"
          ? "最近动作：tail -n 120 /var/log/nginx/access.log -> 发现 127.0.0.1 压测重放导致 502 日志激增 (+14.2 GiB)"
          : "Last tool call: tail -n 120 /var/log/nginx/access.log -> 127.0.0.1 replay loop wrote 14.2 GiB",
    },
    {
      cls: "ansi-warn",
      text:
        state.lang === "zh"
          ? "终端就绪：现在可以直接输入后续排查或轮转指令。"
          : "Interactive PTY ready: continue investigating or rotate logs directly.",
    },
  ];
  showToast(state.lang === "zh" ? "已转入右侧终端接管当前会话" : "Resumed live session in split terminal");
  renderApp();
}

function renderBotBody() {
  const bot = getBot();
  const run = getCurrentRun(bot);
  const optionsHtml = bot.runs
    .map((r, i) => `<option value="${i}" ${i === state.selectedRunIndex ? "selected" : ""}>${escapeHtml(r.time)}</option>`)
    .join("");

  const provenanceHtml = run.parentBotId
    ? `<button type="button" class="provenance-link" id="btn-jump-parent">
        ↳ ${escapeHtml(
          state.lang === "zh"
            ? `由「${getBot(run.parentBotId).name.zh}」#${run.parentRunNum} 协同触发`
            : `Triggered by ${getBot(run.parentBotId).name.en} #${run.parentRunNum}`,
        )}
      </button>`
    : "";

  const metricsHtml = run.metrics
    .map(
      (m) => `
      <div class="metric-tile ${m.tone === "alert" ? "is-alert" : "is-ok"}">
        <div class="metric-label">${escapeHtml(m.label[state.lang])}</div>
        <div class="metric-value">${escapeHtml(m.value)}</div>
        <div class="metric-delta ${m.tone}">${escapeHtml(m.delta[state.lang])}</div>
      </div>`,
    )
    .join("");

  const bulletsHtml = (run.bullets[state.lang] || [])
    .map((item) => `<li>${escapeHtml(item)}</li>`)
    .join("");

  const body = document.getElementById("app-body");
  body.innerHTML = `
    ${renderChainStageHtml(bot)}
    ${renderLiveFocusBarHtml(bot)}
    <div class="run-meta-bar">
      <div class="run-meta-left">
        <label class="history-ghost-wrap">
          <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3.5 12a8.5 8.5 0 1 0 2.5-6"/><path d="M3.5 3.5v4h4"/><path d="M12 7.5V12l3 2"/></svg>
          <span>${state.lang === "zh" ? "历史" : "History"}</span>
          <select class="history-select" id="history-select" aria-label="Run history">${optionsHtml}</select>
        </label>
        <span class="status-text ${run.status === "alert" ? "alert" : "ok"}">${escapeHtml(run.statusLabel[state.lang])}</span>
        <span class="trigger-note">${escapeHtml(run.triggerLabel[state.lang])}</span>
      </div>
      <button type="button" class="star-btn ${run.starred ? "is-starred" : ""}" id="btn-toggle-run-star" aria-label="Star run">
        ${run.starred ? "★" : "☆"}
      </button>
    </div>
    ${provenanceHtml}
    <div class="report-block">
      <h3>${escapeHtml(run.heading[state.lang])}</h3>
      <div class="metric-row">${metricsHtml}</div>
      <ul>${bulletsHtml}</ul>
      <pre class="log-box">${escapeHtml(run.stdout)}</pre>
    </div>`;

  document.getElementById("btn-takeover-live")?.addEventListener("click", takeoverLiveSession);

  document.getElementById("chain-when-select")?.addEventListener("change", (ev) => {
    const analyst = getBot("incident-analyst");
    analyst.when = ev.target.value;
    renderRail();
    renderBotBody();
  });

  body.querySelectorAll("[data-chain-jump]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.selectedBotId = btn.dataset.chainJump;
      state.selectedRunIndex = 0;
      state.dockLayout = "";
      renderApp();
    });
  });

  document.getElementById("btn-jump-parent")?.addEventListener("click", () => {
    state.selectedBotId = run.parentBotId;
    state.selectedRunIndex = 0;
    state.dockLayout = "";
    renderApp();
  });

  document.getElementById("history-select")?.addEventListener("change", (ev) => {
    state.selectedRunIndex = Number(ev.target.value) || 0;
    state.dockLayout = "";
    renderApp();
  });

  document.getElementById("btn-toggle-run-star")?.addEventListener("click", () => {
    run.starred = !run.starred;
    renderApp();
  });
}

function shortTriggerLabel(run) {
  const label = run.triggerLabel?.[state.lang] || "";
  if (/定时|Scheduled/i.test(label)) return state.lang === "zh" ? "定时" : "Scheduled";
  if (/协同|Chained/i.test(label)) return state.lang === "zh" ? "协同" : "Chained";
  if (/手动|Manual/i.test(label)) return state.lang === "zh" ? "手动" : "Manual";
  return label.split(/[ ·]/)[0] || "";
}

function formatDayHeading(timeStr) {
  const day = String(timeStr || "").slice(0, 10);
  const date = new Date(`${day}T00:00:00`);
  if (!day || Number.isNaN(date.getTime())) return day;
  const zhDays = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"];
  const enDays = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
  return `${day} · ${(state.lang === "zh" ? zhDays : enDays)[date.getDay()]}`;
}

function runStatusMeta(run) {
  const failed =
    (run.statusLabel?.zh || "").includes("失败") || run.statusLabel?.en === "Failed";
  if (run.status === "alert") return failed ? { kind: "crit" } : { kind: "warn" };
  if (run.status === "ok") return { kind: "ok" };
  return { kind: "muted" };
}

function statusBadgeSvg(kind) {
  const open =
    '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">';
  if (kind === "ok") return `${open}<path d="m5.5 12.5 4 4 9-9"/></svg>`;
  if (kind === "warn") return `${open}<path d="M3 12h4l3-7 4 14 3-7h4"/></svg>`;
  if (kind === "crit") return `${open}<path d="M6 6l12 12"/><path d="M18 6 6 18"/></svg>`;
  return `${open}<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3.5 2"/></svg>`;
}

function renderInboxBody() {
  const rows = [];
  state.bots.forEach((bot) => {
    if (state.inboxBotId !== "all" && bot.id !== state.inboxBotId) return;
    bot.runs.forEach((run, runIndex) => {
      if (state.inboxFilter === "unread" && !run.unread) return;
      if (state.inboxFilter === "alert" && run.status !== "alert") return;
      if (state.inboxFilter === "starred" && !run.starred) return;
      rows.push({ bot, run, runIndex });
    });
  });
  rows.sort((a, b) => b.run.numId - a.run.numId);

  const filters = [
    ["all", tr("filterAll")],
    ["unread", tr("filterUnread")],
    ["alert", tr("filterAlert")],
    ["starred", tr("filterStarred")],
  ];

  const groups = [];
  rows.forEach((item) => {
    const day = String(item.run.time || "").slice(0, 10);
    const last = groups[groups.length - 1];
    if (!last || last.day !== day) groups.push({ day, items: [item] });
    else last.items.push(item);
  });

  const rowsHtml = groups
    .map(
      (group) => `
      <div class="inbox-day-header"><span>${escapeHtml(formatDayHeading(group.day))}</span><i></i></div>
      ${group.items
        .map(({ bot, run, runIndex }) => {
          const meta = runStatusMeta(run);
          return `
        <div class="inbox-card" data-open-run="${bot.id}:${runIndex}">
          <div class="inbox-card-main">
            ${renderAvatarWithStatus(bot.avatar, meta.kind)}
            <div class="inbox-card-center">
              <div class="inbox-card-title-row">
                <span class="inbox-unread-dot ${run.unread ? "is-on" : ""}"></span>
                <span class="inbox-card-title">${escapeHtml(bot.name[state.lang])}</span>
              </div>
              <div class="inbox-card-excerpt">${escapeHtml(run.heading[state.lang])}</div>
            </div>
            <div class="inbox-card-meta">
              <span class="inbox-card-time">${escapeHtml(run.time.slice(11, 16))}</span>
              <span class="inbox-status-pill is-${meta.kind}">${escapeHtml(run.statusLabel[state.lang])}</span>
              <span class="inbox-card-trigger">${escapeHtml(shortTriggerLabel(run))}</span>
            </div>
          </div>
          <button type="button" class="star-btn ${run.starred ? "is-starred" : ""}" data-inbox-star="${bot.id}:${runIndex}" aria-label="Toggle star">
            ${run.starred ? "★" : "☆"}
          </button>
        </div>`;
        })
        .join("")}`,
    )
    .join("");

  const botFilterOptions = [
    `<option value="all" ${state.inboxBotId === "all" ? "selected" : ""}>${escapeHtml(tr("filterAllBots"))}</option>`,
    ...state.bots.map(
      (b) =>
        `<option value="${escapeHtml(b.id)}" ${state.inboxBotId === b.id ? "selected" : ""}>${escapeHtml(b.name[state.lang])}</option>`,
    ),
  ].join("");

  const body = document.getElementById("app-body");
  body.innerHTML = `
    <div class="inbox-filter-row">
      <div class="inbox-filter-left">
        <div class="inbox-tabs">
          ${filters
            .map(
              ([id, label]) =>
                `<button type="button" class="inbox-tab ${state.inboxFilter === id ? "is-active" : ""}" data-inbox-filter="${id}">${label}</button>`,
            )
            .join("")}
        </div>
        <select class="inbox-bot-select" id="inbox-bot-filter" aria-label="Filter by Bot">${botFilterOptions}</select>
      </div>
      <span class="toolbar-sub num">${rows.length} ${state.lang === "zh" ? "条记录" : "runs"}</span>
    </div>
    ${
      rows.length
        ? `<div class="inbox-list">${rowsHtml}</div>`
        : `<div class="inbox-empty"><div class="inbox-empty-icon">${statusBadgeSvg("muted")}</div><div class="inbox-empty-title">${state.lang === "zh" ? "还没有运行报告" : "No run reports yet"}</div><div class="toolbar-sub">${state.lang === "zh" ? "创建 Bot 并点击「立即运行」，结果会出现在这里。" : "Create a Bot and click Run now — reports will appear here."}</div></div>`
    }`;

  body.querySelectorAll("[data-inbox-filter]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.inboxFilter = btn.dataset.inboxFilter;
      renderInboxBody();
    });
  });

  document.getElementById("inbox-bot-filter")?.addEventListener("change", (ev) => {
    state.inboxBotId = ev.target.value;
    renderInboxBody();
  });

  body.querySelectorAll("[data-inbox-star]").forEach((btn) => {
    btn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      const [botId, idx] = btn.dataset.inboxStar.split(":");
      const target = getBot(botId).runs[Number(idx)];
      if (target) target.starred = !target.starred;
      renderInboxBody();
    });
  });

  body.querySelectorAll("[data-open-run]").forEach((row) => {
    row.addEventListener("click", () => {
      const [botId, idx] = row.dataset.openRun.split(":");
      state.view = "bot";
      state.selectedBotId = botId;
      state.selectedRunIndex = Number(idx);
      const target = getBot(botId).runs[Number(idx)];
      if (target) target.unread = false;
      renderApp();
    });
  });
}

const OV_ICONS = {
  activity:
    '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 12h4l3-7 4 14 3-7h4"/></svg>',
  shield:
    '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 3 4.5 6.2v5.4c0 4.6 3.2 8.7 7.5 9.9 4.3-1.2 7.5-5.3 7.5-9.9V6.2L12 3z"/></svg>',
  alert:
    '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 4 2.8 19h18.4L12 4z"/><path d="M12 9.5v4"/></svg>',
  spark:
    '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9L12 3z"/></svg>',
};

function renderOverviewBody() {
  const all = [];
  state.bots.forEach((bot) => {
    bot.runs.forEach((run, runIndex) => all.push({ bot, run, runIndex }));
  });
  const total = all.length;
  const unread = all.filter((x) => x.run.unread).length;
  let okCount = 0;
  let partialCount = 0;
  let failCount = 0;
  all.forEach(({ run }) => {
    const meta = runStatusMeta(run);
    if (meta.kind === "ok") okCount += 1;
    else if (meta.kind === "crit") failCount += 1;
    else partialCount += 1;
  });
  const attention = state.bots.filter((bot) => !bot.runs[0] || runStatusMeta(bot.runs[0]).kind !== "ok").length;
  const successPct = total ? Math.round((okCount / total) * 100) : 0;

  const dates = all.map((x) => String(x.run.time || "").slice(0, 10)).filter(Boolean).sort();
  const endKey = dates[dates.length - 1] || "2026-12-15";
  const end = new Date(`${endKey}T00:00:00`);
  const days = [];
  for (let i = 13; i >= 0; i -= 1) {
    const d = new Date(end);
    d.setDate(end.getDate() - i);
    const key = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
    days.push({
      key,
      label: `${String(d.getMonth() + 1).padStart(2, "0")}/${String(d.getDate()).padStart(2, "0")}`,
      ok: 0,
      partial: 0,
      failed: 0,
    });
  }
  all.forEach(({ run }) => {
    const bucket = days.find((day) => day.key === String(run.time || "").slice(0, 10));
    if (!bucket) return;
    const meta = runStatusMeta(run);
    if (meta.kind === "ok") bucket.ok += 1;
    else if (meta.kind === "crit") bucket.failed += 1;
    else bucket.partial += 1;
  });
  const recent14 = days.reduce((n, d) => n + d.ok + d.partial + d.failed, 0);
  const maxTotal = Math.max(1, ...days.map((d) => d.ok + d.partial + d.failed));
  const isZh = state.lang === "zh";
  const barsHtml = days
    .map((day) => {
      const tot = day.ok + day.partial + day.failed;
      const h = tot === 0 ? 2 : Math.max(16, Math.round((tot / maxTotal) * 96));
      const seg = (n, cls) =>
        n > 0 ? `<span class="ov-seg ${cls}" style="height:${Math.max(2, Math.round((n / tot) * h))}px"></span>` : "";
      const tip =
        tot === 0
          ? `${day.label} · ${isZh ? "无运行" : "No runs"}`
          : `${day.label} · ${day.ok} ${isZh ? "成功" : "ok"} · ${day.partial + day.failed} ${isZh ? "异常" : "issues"}`;
      return `<div class="ov-bar-col" title="${escapeHtml(tip)}"><div class="ov-bar ${tot === 0 ? "is-empty" : ""}" style="height:${h}px">${tot ? seg(day.failed, "crit") + seg(day.partial, "warn") + seg(day.ok, "ok") : ""}</div><span class="ov-bar-label">${day.label}</span></div>`;
    })
    .join("");

  const mixParts = [
    { n: okCount, cls: "ok" },
    { n: partialCount, cls: "warn" },
    { n: failCount, cls: "crit" },
  ];
  const mixBar = total
    ? mixParts
        .filter((p) => p.n > 0)
        .map((p) => `<span class="ov-mix-seg ${p.cls}" style="width:${(p.n / total) * 100}%"></span>`)
        .join("")
    : `<span class="ov-mix-seg empty"></span>`;
  const mixLegend = [
    [tr("ovLegendOk"), okCount, "ok"],
    [tr("ovLegendPartial"), partialCount, "warn"],
    [tr("ovLegendFailed"), failCount, "crit"],
  ]
    .map(
      ([label, count, cls]) =>
        `<div class="ov-mix-row"><span class="ov-dot is-${cls}"></span><span class="ov-mix-label">${escapeHtml(label)}</span><span class="ov-mix-val">${count} · ${total ? Math.round((count / total) * 100) : 0}%</span></div>`,
    )
    .join("");

  const botCards = state.bots
    .map((bot) => {
      const runs = bot.runs;
      const totalRuns = runs.length;
      const okRuns = runs.filter((run) => runStatusMeta(run).kind === "ok").length;
      const rate = totalRuns ? Math.round((okRuns / totalRuns) * 100) : null;
      const latest = runs[0];
      const meta = latest ? runStatusMeta(latest) : { kind: "muted" };
      const statusLabel = latest ? latest.statusLabel[state.lang] : isZh ? "待运行" : "Idle";
      const recent = runs.slice(0, 12).reverse();
      const dots =
        Array.from({ length: 12 - recent.length }, () => `<span class="ov-dot is-empty"></span>`).join("") +
        recent.map((run) => `<span class="ov-dot is-${runStatusMeta(run).kind}"></span>`).join("");
      const sub = latest
        ? `${isZh ? "最近运行" : "Last run"} ${latest.time.slice(5, 16)}`
        : isZh
          ? "尚未运行"
          : "No runs yet";
      const stats =
        rate === null
          ? isZh
            ? "暂无运行记录"
            : "No runs yet"
          : isZh
            ? `近 ${recent.length} 次 · 成功率 ${rate}% · 共 ${totalRuns} 次`
            : `Last ${recent.length} · ${rate}% ok · ${totalRuns} total`;
      const isBotRunning =
        state.isRunningChain &&
        ((state.chainPhase === "step1" && bot.id === "disk-watch") ||
          ((state.chainPhase === "relay1" || state.chainPhase === "step2") && bot.id === "incident-analyst") ||
          ((state.chainPhase === "relay2" || state.chainPhase === "step3") && bot.id === "ops-digest"));
      const pillHtml = isBotRunning
        ? `<span class="ov-pill is-running"><span class="fine-spinner" aria-hidden="true"></span>${isZh ? "运行中" : "Running"}</span>`
        : `<span class="ov-pill is-${meta.kind}">${escapeHtml(statusLabel)}</span>`;
      return `<button type="button" class="ov-bot-card" data-overview-bot="${bot.id}">
        <span class="ov-bot-head">
          <span class="bot-avatar">${renderAvatarSvg(bot.avatar)}</span>
          <span class="ov-bot-meta"><span class="ov-bot-name">${escapeHtml(bot.name[state.lang])}</span><span class="ov-bot-sub">${escapeHtml(sub)}</span></span>
          ${pillHtml}
        </span>
        <span class="ov-dots">${dots}</span>
        <span class="ov-bot-stats">${escapeHtml(stats)}</span>
      </button>`;
    })
    .join("");

  const kpis = [
    [
      "activity",
      "sky",
      tr("ovTotalRuns"),
      String(total),
      isZh ? `近 14 天 ${recent14} 次` : `${recent14} in the last 14 days`,
    ],
    [
      "shield",
      "ok",
      tr("ovSuccessRate"),
      `${successPct}%`,
      isZh ? `成功 ${okCount} · 异常 ${partialCount + failCount}` : `${okCount} ok · ${partialCount + failCount} issues`,
    ],
    [
      "alert",
      "warn",
      tr("ovAttention"),
      String(attention),
      isZh ? `未读 ${unread} 条` : `${unread} unread`,
    ],
    [
      "spark",
      "muted",
      tr("ovActiveBots"),
      `${state.bots.length}/${state.bots.length}`,
      isZh ? "运行中 0 · 定时计划" : "0 running · scheduled",
    ],
  ]
    .map(
      ([icon, tone, label, value, sub]) =>
        `<article class="ov-kpi"><div class="ov-kpi-head"><span class="ov-kpi-icon is-${tone}">${OV_ICONS[icon]}</span><span>${escapeHtml(label)}</span></div><strong class="ov-kpi-value">${escapeHtml(value)}</strong><span class="ov-kpi-sub">${escapeHtml(sub)}</span></article>`,
    )
    .join("");

  const body = document.getElementById("app-body");
  body.innerHTML = `
    <div class="overview-page">
      <div class="ov-header">
        <div>
          <h3 class="ov-title">${escapeHtml(tr("ovTitle"))}</h3>
          <p class="ov-sub">${escapeHtml(tr("ovSub"))}</p>
        </div>
      </div>
      <div class="ov-kpis">${kpis}</div>
      <div class="ov-grid">
        <section class="ov-card ov-trend-card">
          <div class="ov-card-head">
            <div>
              <div class="ov-card-title">${escapeHtml(tr("ovTrend"))}</div>
              <div class="ov-card-sub">${isZh ? `近 14 天 · ${recent14} 次运行` : `Last 14 days · ${recent14} runs`}</div>
            </div>
            <div class="ov-legend">
              <span class="ov-legend-item"><span class="ov-dot is-ok"></span>${escapeHtml(tr("ovLegendOk"))}</span>
              <span class="ov-legend-item"><span class="ov-dot is-warn"></span>${escapeHtml(tr("ovLegendPartial"))}</span>
              <span class="ov-legend-item"><span class="ov-dot is-crit"></span>${escapeHtml(tr("ovLegendFailed"))}</span>
            </div>
          </div>
          <div class="ov-bars">${barsHtml}</div>
        </section>
        <section class="ov-card ov-mix-card">
          <div class="ov-card-head">
            <div>
              <div class="ov-card-title">${escapeHtml(tr("ovMix"))}</div>
              <div class="ov-card-sub">${isZh ? `全部 ${total} 次运行` : `${total} runs total`}</div>
            </div>
          </div>
          <div class="ov-mix-bar">${mixBar}</div>
          <div class="ov-mix-legend">${mixLegend}</div>
        </section>
      </div>
      <div class="ov-section-head">
        <div class="ov-card-title">${escapeHtml(tr("ovBotsTitle"))}</div>
        <div class="ov-card-sub">${escapeHtml(tr("ovBotsSub"))}</div>
      </div>
      <div class="ov-bots">${botCards}</div>
    </div>`;

  body.querySelectorAll("[data-overview-bot]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.view = "bot";
      state.selectedBotId = btn.dataset.overviewBot;
      state.selectedRunIndex = 0;
      state.dockLayout = "";
      renderApp();
    });
  });
}

const DOCK_ICONS = {
  spark: `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9L12 3z"/></svg>`,
  maximize: `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M8 3H3v5m13-5h5v5M3 16v5h5m13-5v5h-5"/></svg>`,
  panelRight: `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="3" y="4" width="18" height="16" rx="2"/><path d="M15 4v16"/></svg>`,
  minus: `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M5 12h14"/></svg>`,
  refresh: `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 11a8 8 0 0 0-14.7-3L4 10"/><path d="M4 5v5h5"/><path d="M4 13a8 8 0 0 0 14.7 3L20 14"/><path d="M20 19v-5h-5"/></svg>`,
  square: `<svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><rect x="6" y="6" width="12" height="12" rx="2"/></svg>`,
  arrowUp: `<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 19V5M5 12l7-7 7 7"/></svg>`,
};

function bindSplitter(ws, splitter) {
  splitter.addEventListener("dblclick", () => {
    ws.style.setProperty("--report-w", "42%");
  });
  splitter.addEventListener("pointerdown", (ev) => {
    if (!ev.isPrimary || ev.button !== 0) return;
    ev.preventDefault();
    const rect = ws.getBoundingClientRect();
    const onMove = (move) => {
      const pct = Math.min(57, Math.max(30, ((move.clientX - rect.left) / rect.width) * 100));
      ws.style.setProperty("--report-w", `${pct.toFixed(1)}%`);
    };
    splitter.classList.add("is-dragging");
    splitter.setPointerCapture(ev.pointerId);
    splitter.addEventListener("pointermove", onMove);
    const stop = () => {
      splitter.classList.remove("is-dragging");
      splitter.removeEventListener("pointermove", onMove);
      splitter.removeEventListener("pointerup", stop);
      splitter.removeEventListener("lostpointercapture", stop);
    };
    splitter.addEventListener("pointerup", stop);
    splitter.addEventListener("lostpointercapture", stop);
  });
}

function renderDockBodyHtml() {
  return state.dockLines
    .map((line) => {
      const text = escapeHtml(line.text);
      return line.cls ? `<span class="${line.cls}">${text}</span>` : text;
    })
    .join("\n");
}

function renderFollowupWorkspace() {
  const ws = document.getElementById("app-workspace");
  const dock = document.getElementById("app-dock");
  const composer = document.getElementById("app-composer");

  if (state.view !== "bot") {
    ws.dataset.layout = "";
    dock.hidden = true;
    dock.innerHTML = "";
    composer.hidden = true;
    composer.innerHTML = "";
    return;
  }

  const showDock = state.dockLayout === "split" || state.dockLayout === "focus";
  ws.dataset.layout = showDock ? state.dockLayout : "";
  dock.hidden = !showDock;

  if (showDock) {
    dock.innerHTML = `
      <div class="splitter" id="dock-splitter" role="separator" aria-label="Resize follow-up"></div>
      <header class="follow-head">
        <div class="follow-title">${DOCK_ICONS.spark}<span>${state.lang === "zh" ? "AI 追问" : "Follow-up"}</span></div>
        <span class="follow-status">${state.lang === "zh" ? "已衔接原会话" : "Resumed"}</span>
        <div class="follow-meta">
          <select class="follow-model-select" id="dock-model-select" aria-label="Follow-up CLI model">
            <option value="Claude Code / Sonnet" ${state.dockModel === "Claude Code / Sonnet" ? "selected" : ""}>Claude Code / Sonnet</option>
            <option value="Codex / GPT-5" ${state.dockModel === "Codex / GPT-5" ? "selected" : ""}>Codex / GPT-5</option>
            <option value="Gemini CLI / Pro" ${state.dockModel === "Gemini CLI / Pro" ? "selected" : ""}>Gemini CLI / Pro</option>
          </select>
        </div>
        <div class="follow-tools">
          ${state.dockLayout !== "focus" ? `<button type="button" class="app-icon-btn" id="dock-btn-focus" title="${state.lang === "zh" ? "专注" : "Focus"}" aria-label="${state.lang === "zh" ? "专注" : "Focus"}">${DOCK_ICONS.maximize}</button>` : ""}
          ${state.dockLayout !== "split" ? `<button type="button" class="app-icon-btn" id="dock-btn-split" title="${state.lang === "zh" ? "对照" : "Compare"}" aria-label="${state.lang === "zh" ? "对照" : "Compare"}">${DOCK_ICONS.panelRight}</button>` : ""}
          <button type="button" class="app-icon-btn" id="dock-btn-fold" title="${state.lang === "zh" ? "收起，保留会话" : "Collapse and keep session"}" aria-label="${state.lang === "zh" ? "收起" : "Fold"}">${DOCK_ICONS.minus}</button>
          <button type="button" class="app-icon-btn" id="dock-btn-restart" title="${state.lang === "zh" ? "重新启动" : "Restart"}" aria-label="${state.lang === "zh" ? "重新启动" : "Restart"}">${DOCK_ICONS.refresh}</button>
          <button type="button" class="app-icon-btn is-end" id="dock-btn-end" title="${state.lang === "zh" ? "结束会话" : "End session"}" aria-label="${state.lang === "zh" ? "结束会话" : "End session"}">${DOCK_ICONS.square}</button>
        </div>
      </header>
      <div class="follow-question">${escapeHtml(state.dockQuestion)}</div>
      <div class="follow-body" id="dock-terminal-log">${renderDockBodyHtml()}</div>`;

    const splitter = document.getElementById("dock-splitter");
    if (splitter) bindSplitter(ws, splitter);

    document.getElementById("dock-model-select")?.addEventListener("change", (ev) => {
      state.dockModel = ev.target.value;
      submitFollowup(state.dockQuestion);
    });
    document.getElementById("dock-btn-split")?.addEventListener("click", () => {
      state.dockLayout = "split";
      renderFollowupWorkspace();
    });
    document.getElementById("dock-btn-focus")?.addEventListener("click", () => {
      state.dockLayout = "focus";
      renderFollowupWorkspace();
    });
    document.getElementById("dock-btn-fold")?.addEventListener("click", () => {
      state.dockLayout = "fold";
      renderFollowupWorkspace();
    });
    document.getElementById("dock-btn-restart")?.addEventListener("click", () => {
      submitFollowup(state.dockQuestion);
    });
    document.getElementById("dock-btn-end")?.addEventListener("click", () => {
      state.dockLayout = "";
      renderFollowupWorkspace();
    });
  } else {
    dock.innerHTML = "";
  }

  composer.hidden = showDock;
  if (showDock) {
    composer.innerHTML = "";
    return;
  }

  if (state.dockLayout === "fold") {
    composer.innerHTML = `
      <button type="button" class="resume-dock-btn" id="btn-resume-dock">
        ${DOCK_ICONS.spark}
        <strong>${state.lang === "zh" ? "AI 追问" : "Follow-up"}</strong>
        <span class="follow-status">${state.lang === "zh" ? "已衔接原会话" : "Resumed"}</span>
        <span class="toolbar-sub" style="overflow:hidden;text-overflow:ellipsis">${escapeHtml(state.dockQuestion)}</span>
        <span class="resume-dock-right">${state.lang === "zh" ? "继续追问" : "Resume"}</span>
      </button>`;
    document.getElementById("btn-resume-dock")?.addEventListener("click", () => {
      state.dockLayout = "split";
      renderFollowupWorkspace();
    });
    return;
  }

  const suggestions =
    state.lang === "zh"
      ? ["这次 access.log 为什么突然暴涨？", "对比上次执行有什么异常？"]
      : ["Why did access.log spike?", "What changed since the last run?"];

  composer.innerHTML = `
    <div class="followup-suggestions">
      ${suggestions
        .map((q) => `<button type="button" class="suggest-btn" data-suggest-q="${escapeHtml(q)}">${escapeHtml(q)}</button>`)
        .join("")}
    </div>
    <form class="ask-card" id="followup-form">
      <input
        type="text"
        class="ask-input"
        id="followup-input"
        placeholder="${escapeHtml(tr("followupPlaceholder"))}"
      />
      <div class="ask-tools">
        <label class="ask-model-wrap">
          ${DOCK_ICONS.spark}
          <select class="ask-model-select" id="followup-model" aria-label="Local CLI model">
            <option value="Claude Code / Sonnet" ${state.dockModel === "Claude Code / Sonnet" ? "selected" : ""}>Claude Code / Sonnet</option>
            <option value="Codex / GPT-5" ${state.dockModel === "Codex / GPT-5" ? "selected" : ""}>Codex / GPT-5</option>
            <option value="Gemini CLI / Pro" ${state.dockModel === "Gemini CLI / Pro" ? "selected" : ""}>Gemini CLI / Pro</option>
          </select>
        </label>
        <button type="submit" class="ask-send" aria-label="Send question">${DOCK_ICONS.arrowUp}</button>
      </div>
    </form>`;

  composer.querySelectorAll("[data-suggest-q]").forEach((btn) => {
    btn.addEventListener("click", () => submitFollowup(btn.dataset.suggestQ));
  });

  document.getElementById("followup-form")?.addEventListener("submit", (ev) => {
    ev.preventDefault();
    const input = document.getElementById("followup-input");
    const q = input.value.trim();
    if (!q) return;
    submitFollowup(q);
  });
}

function submitFollowup(question) {
  const bot = getBot();
  const run = getCurrentRun(bot);
  const model = document.getElementById("followup-model")?.value || state.dockModel;
  const cliCmd = model.toLowerCase().split(" ")[0];
  state.dockModel = model;
  state.dockQuestion = question;
  state.dockLayout = "split";
  state.dockLines = [
    { cls: "ansi-ok", text: `$ ${cliCmd} --resume sess_84a1` },
    { cls: "ansi-muted", text: state.lang === "zh" ? `已挂载 run.md 与 run.json（${bot.name.zh} #${run.numId}）` : `Mounted run.md and run.json (${bot.name.en} #${run.numId})` },
    { cls: "", text: "" },
    { cls: "ansi-bold", text: (state.lang === "zh" ? "问题：" : "Prompt: ") + question },
  ];
  renderFollowupWorkspace();

  setTimeout(() => {
    state.dockLines.push(
      { cls: "", text: "" },
      { cls: "", text: `1. ${run.heading[state.lang]}` },
      { cls: "", text: `2. ${run.bullets[state.lang][0] || run.stdout.split("\n")[0]}` },
      { cls: "ansi-warn", text: state.lang === "zh" ? "3. 建议处理：确认上游摘要后可拖拽左侧分割线或按 Esc 折叠保留会话" : "3. Tip: drag the center divider to resize, or press Esc to fold and keep this session" },
    );
    const logEl = document.getElementById("dock-terminal-log");
    if (logEl) logEl.innerHTML = renderDockBodyHtml();
  }, 320);
}

function simulateRunNow() {
  if (state.isRunningChain) return;
  const bot = getBot();
  const isChain = ["disk-watch", "incident-analyst", "ops-digest"].includes(bot.id);

  if (!isChain) {
    state.isRunningChain = true;
    renderToolbar();
    setTimeout(() => {
      state.isRunningChain = false;
      bot.runs.unshift({
        ...bot.runs[0],
        id: `${bot.id}-${Date.now()}`,
        numId: 108,
        time: "2026-12-15 09:10:00",
        unread: true,
        triggerLabel: { zh: "手动立即执行 · 刚完成", en: "Manual run · Just finished" },
      });
      state.selectedRunIndex = 0;
      showToast(state.lang === "zh" ? `「${bot.name.zh}」运行完成` : `${bot.name.en} finished`);
      renderApp();
    }, 650);
    return;
  }

  clearChainTimers();
  state.isRunningChain = true;
  state.selectedBotId = "disk-watch";
  state.chainPhase = "step1";
  renderApp();

  chainTimers.push(
    setTimeout(() => {
      state.chainPhase = "relay1";
      showToast(state.lang === "zh" ? "⚡ 「磁盘巡检」->「故障分析」：连续命中阈值" : "⚡ Disk Watch -> Incident Analyst: threshold breached");
      renderApp();
    }, 650),
    setTimeout(() => {
      state.selectedBotId = "incident-analyst";
      state.chainPhase = "step2";
      renderApp();
    }, 1300),
    setTimeout(() => {
      state.chainPhase = "relay2";
      showToast(state.lang === "zh" ? "⚡ 「故障分析」->「值班汇总」：交付根因摘要" : "⚡ Incident Analyst -> Ops Digest: handing off summary");
      renderApp();
    }, 2600),
    setTimeout(() => {
      state.selectedBotId = "ops-digest";
      state.chainPhase = "step3";
      renderApp();
    }, 3250),
    setTimeout(() => {
      state.isRunningChain = false;
      state.chainPhase = "done";
      showToast(state.lang === "zh" ? "✓ 3 级链式协同完成，结果已推送飞书" : "✓ 3-Bot chain completed and delivered to Feishu");
      renderApp();
    }, 4100),
  );
}

function openAvatarPickerOverlay(bot) {
  const overlay = document.getElementById("app-overlay");
  overlay.hidden = false;
  overlay.innerHTML = `
    <div class="overlay-card" role="dialog" aria-modal="true" aria-label="Choose avatar">
      <div class="overlay-head">
        <h3>${state.lang === "zh" ? `更换守塔员形象 · ${escapeHtml(bot.name.zh)}` : `Choose Watch Crew avatar · ${escapeHtml(bot.name.en)}`}</h3>
        <button type="button" class="app-btn" id="btn-close-overlay">${tr("close")}</button>
      </div>
      <div class="avatar-picker-grid">
        ${AVATAR_CATALOG.map(
          (item) => `
          <button type="button" class="avatar-pick-card ${bot.avatar === item.id ? "is-selected" : ""}" data-pick-avatar="${item.id}">
            <span class="bot-avatar">${renderAvatarSvg(item.id)}</span>
            <span class="avatar-pick-name">${escapeHtml(state.lang === "zh" ? item.zh : item.en)}</span>
          </button>`,
        ).join("")}
      </div>
    </div>`;

  document.getElementById("btn-close-overlay")?.addEventListener("click", closeOverlay);
  overlay.querySelectorAll("[data-pick-avatar]").forEach((btn) => {
    btn.addEventListener("click", () => {
      bot.avatar = btn.dataset.pickAvatar;
      closeOverlay();
      renderApp();
      showToast(state.lang === "zh" ? "已更新守塔员形象" : "Updated Watch Crew avatar");
    });
  });
}

function openOnboardingOverlay() {
  const isZh = state.lang === "zh";
  const templates = [
    {
      id: "mac-health",
      up: "teal-night",
      down: "silver-lilac",
      title: isZh ? "模板：本机健康巡检 → AI 诊断" : "Template: Mac Health Check → AI Triage",
      desc: isZh ? "只读采集磁盘与负载；仅磁盘 > 85% 或异常时交棒 AI 排查。" : "Read-only disk & load check; hands off to AI only when disk > 85% or on error.",
      targetBot: "disk-watch",
    },
    {
      id: "git-brief",
      up: "warm-terracotta",
      down: "rose-noon",
      title: isZh ? "模板：Git 变更巡检 → AI 简报" : "Template: Git Status Watch → AI Brief",
      desc: isZh ? "只读查看分支、未提交改动与近期提交，再由 AI 整理简洁日报。" : "Read-only branch & recent commits summary, formatted cleanly by AI.",
      targetBot: "daily-brief",
    },
    {
      id: "http-probe",
      up: "ink-blue",
      down: "plum-dusk",
      title: isZh ? "模板：接口健康探测 → AI 研判" : "Template: Endpoint Probe → AI Analyst",
      desc: isZh ? "只读 GET 探活并记录耗时；仅失败时拉起 AI 分析可能根因。" : "Read-only GET probe with latency tracking; wakes AI triage only on failure.",
      targetBot: "incident-analyst",
    },
  ];

  const overlay = document.getElementById("app-overlay");
  overlay.hidden = false;
  overlay.innerHTML = `
    <div class="overlay-card" role="dialog" aria-modal="true" aria-label="New Bot or template">
      <div class="overlay-head">
        <h3>${isZh ? "30 秒快速上手 · 新建或导入联动链" : "30-second Quick Start · Build or import a chain"}</h3>
        <button type="button" class="app-btn" id="btn-close-overlay">${tr("close")}</button>
      </div>
      <div class="starter-list">
        <button type="button" class="starter-card is-builder" id="btn-demo-ai-builder">
          <div>
            <div class="starter-card-title">${isZh ? "✦ 用 AI 一句话搭建（AI 创建工作台）" : "✦ Build with AI (AI Bot Builder workspace)"}</div>
            <div class="starter-card-desc">${isZh ? "拉起本机 AI CLI 终端自动写脚本并生成校验通过的联动链（全程零密钥暴露）。" : "Launch your local AI CLI in a split PTY to write scripts and generate a validated Bot chain (zero secrets exposed)."}</div>
          </div>
          <span class="app-btn app-btn-primary">${isZh ? "试一试" : "Try"}</span>
        </button>
        ${templates
          .map(
            (tpl) => `
          <button type="button" class="starter-card" data-demo-tpl="${tpl.targetBot}">
            <div>
              <div class="starter-card-title">${escapeHtml(tpl.title)}</div>
              <div class="starter-card-desc">${escapeHtml(tpl.desc)}</div>
            </div>
            <span class="starter-avatars">
              <span class="bot-avatar">${renderAvatarSvg(tpl.up)}</span>
              <span class="toolbar-sub">›</span>
              <span class="bot-avatar">${renderAvatarSvg(tpl.down)}</span>
            </span>
          </button>`,
          )
          .join("")}
      </div>
    </div>`;

  document.getElementById("btn-close-overlay")?.addEventListener("click", closeOverlay);
  document.getElementById("btn-demo-ai-builder")?.addEventListener("click", () => {
    closeOverlay();
    state.view = "bot";
    state.selectedBotId = "disk-watch";
    state.selectedRunIndex = 0;
    state.dockModel = "Claude Code / Sonnet";
    state.dockQuestion = isZh
      ? "帮我建一条每 15 分钟检查磁盘占用、超 85% 时让 Claude 排查日志并汇总发飞书的联动链"
      : "Build a 15m disk check chain that wakes Claude when usage > 85% and posts a Feishu summary";
    state.dockLayout = "split";
    state.dockLines = [
      { cls: "ansi-ok", text: "$ claude  # AI Bot Builder (SKILL.md + desensitized workspace_context.json)" },
      { cls: "ansi-muted", text: isZh ? "✓ 已写入只读脚本 ~/Library/Application Support/Faro/scripts/check-disk.sh" : "✓ Wrote read-only script ~/Library/Application Support/Faro/scripts/check-disk.sh" },
      { cls: "ansi-ok", text: isZh ? "✓ 已生成并校验 bundle.json（faro-bots-v1 · 3 个联动节点，0 明文密钥）" : "✓ Generated & validated bundle.json (faro-bots-v1 · 3 chained Bots, 0 plaintext secrets)" },
      { cls: "ansi-warn", text: isZh ? "点击右上角「立即运行」即可预览整条联动链交棒与中途接管。" : "Click 'Run now' in the toolbar to watch the chain relay and test mid-run takeover." },
    ];
    renderApp();
  });

  overlay.querySelectorAll("[data-demo-tpl]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const target = btn.dataset.demoTpl;
      closeOverlay();
      state.view = "bot";
      state.selectedBotId = target;
      state.selectedRunIndex = 0;
      state.dockLayout = "";
      renderApp();
      showToast(isZh ? "已载入只读联动模板，点击「立即运行」即可体验" : "Loaded read-only starter chain — click Run now to try it");
    });
  });
}

function openCompareOverlay() {
  const bot = getBot();
  const run = getCurrentRun(bot);
  const cmp = run.compareData;
  if (!cmp) return;

  const overlay = document.getElementById("app-overlay");
  overlay.hidden = false;
  overlay.innerHTML = `
    <div class="overlay-card" role="dialog" aria-modal="true" aria-label="${tr("compareTitle")}">
      <div class="overlay-head">
        <h3>${tr("compareTitle")} · ${escapeHtml(bot.name[state.lang])}</h3>
        <button type="button" class="app-btn" id="btn-close-overlay">${tr("close")}</button>
      </div>
      <p class="toolbar-sub">${escapeHtml(cmp.baseLabel)} -> ${escapeHtml(cmp.currLabel)}</p>
      <table class="compare-table">
        <thead>
          <tr>
            <th>Metric</th>
            <th>${tr("metricBaseline")}</th>
            <th>${tr("metricCurrent")}</th>
            <th>${tr("metricDelta")}</th>
          </tr>
        </thead>
        <tbody>
          ${cmp.rows
            .map(
              (r) => `
            <tr>
              <td><code>${escapeHtml(r.metric)}</code></td>
              <td>${escapeHtml(r.base)}</td>
              <td>${escapeHtml(r.curr)}</td>
              <td>${escapeHtml(r.delta)}</td>
            </tr>`,
            )
            .join("")}
        </tbody>
      </table>
      <div class="diff-box"><div class="diff-del">${escapeHtml(cmp.diffDel)}</div><div class="diff-add">${escapeHtml(cmp.diffAdd)}</div></div>
      <button type="button" class="app-btn app-btn-primary" id="btn-ai-diff">${tr("analyzeDiffBtn")}</button>
      <div class="ai-diff-box" id="ai-diff-output" hidden></div>
    </div>`;

  document.getElementById("btn-close-overlay")?.addEventListener("click", closeOverlay);
  document.getElementById("btn-ai-diff")?.addEventListener("click", () => {
    const out = document.getElementById("ai-diff-output");
    out.hidden = false;
    out.textContent = cmp.aiSummary[state.lang];
  });
}

function openSettingsOverlay() {
  const overlay = document.getElementById("app-overlay");
  overlay.hidden = false;
  overlay.innerHTML = `
    <div class="overlay-card" role="dialog" aria-modal="true" aria-label="${tr("appSettings")}">
      <div class="overlay-head">
        <h3>${state.lang === "zh" ? "全局设置 · 通用" : "Global settings · General"}</h3>
        <button type="button" class="app-btn" id="btn-close-overlay">${tr("close")}</button>
      </div>
      <div class="settings-group-general">
        <div class="pref-row">
          <span>${state.lang === "zh" ? "界面语言" : "Language"}</span>
          <button type="button" class="app-btn" id="btn-settings-lang">${state.lang === "zh" ? "English" : "中文"}</button>
        </div>
        <div class="pref-row">
          <div>
            <div>${state.lang === "zh" ? "定时计划" : "Schedules"}</div>
            <div class="toolbar-sub">${state.lang === "zh" ? "管理各 Bot 的定时计划与运行时间" : "Manage Bot schedules and run times"}</div>
          </div>
          <button type="button" class="app-btn" id="btn-settings-plans">${state.lang === "zh" ? "管理计划" : "Manage schedules"}</button>
        </div>
        <div class="pref-row">
          <div>
            <div>${state.lang === "zh" ? "SQLite 本地存储" : "SQLite local storage"}</div>
            <div class="toolbar-sub" style="font-family:var(--font-mono)">~/Library/Application Support/Faro/faro.db</div>
          </div>
          <button type="button" class="app-btn" id="btn-settings-reports">${state.lang === "zh" ? "报告目录" : "Reports"}</button>
        </div>
      </div>
    </div>`;

  document.getElementById("btn-close-overlay")?.addEventListener("click", closeOverlay);
  document.getElementById("btn-settings-lang")?.addEventListener("click", () => {
    state.lang = state.lang === "zh" ? "en" : "zh";
    renderAll();
    openSettingsOverlay();
  });
  document.getElementById("btn-settings-plans")?.addEventListener("click", () => {
    closeOverlay();
    showToast(state.lang === "zh" ? "定时计划正常运行中" : "Schedules active");
  });
  document.getElementById("btn-settings-reports")?.addEventListener("click", () => {
    closeOverlay();
    showToast("~/Library/Application Support/Faro/reports");
  });
}

function openSearchOverlay() {
  const overlay = document.getElementById("app-overlay");
  overlay.hidden = false;
  overlay.innerHTML = `
    <div class="overlay-card" role="dialog" aria-modal="true" aria-label="Search">
      <div class="overlay-head">
        <h3>${state.lang === "zh" ? "快速搜索 Bot 与记录 (⌘K)" : "Search Bots & runs (⌘K)"}</h3>
        <button type="button" class="app-btn" id="btn-close-overlay">${tr("close")}</button>
      </div>
      <input type="search" class="search-input" id="overlay-search-input" placeholder="${escapeHtml(tr("searchPlaceholder"))}" autofocus />
      <div id="overlay-search-results"></div>
    </div>`;

  const renderMatches = (query) => {
    const q = query.trim().toLowerCase();
    const list = [];
    state.bots.forEach((bot) => {
      bot.runs.forEach((run, idx) => {
        const hay = `${bot.name.zh} ${bot.name.en} ${run.heading.zh} ${run.heading.en} ${run.stdout}`.toLowerCase();
        if (!q || hay.includes(q)) list.push({ bot, run, idx });
      });
    });
    const container = document.getElementById("overlay-search-results");
    container.innerHTML = list
      .slice(0, 6)
      .map(
        ({ bot, run, idx }) => `
      <button type="button" class="search-result-btn" data-search-pick="${bot.id}:${idx}">
        <span><strong>${escapeHtml(bot.name[state.lang])}</strong> · ${escapeHtml(run.heading[state.lang])}</span>
        <span class="toolbar-sub num">${escapeHtml(run.time.slice(11, 16))}</span>
      </button>`,
      )
      .join("");
    container.querySelectorAll("[data-search-pick]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const [botId, idx] = btn.dataset.searchPick.split(":");
        state.view = "bot";
        state.selectedBotId = botId;
        state.selectedRunIndex = Number(idx);
        state.dockLayout = "";
        closeOverlay();
        renderApp();
      });
    });
  };

  renderMatches("");
  const input = document.getElementById("overlay-search-input");
  input?.addEventListener("input", () => renderMatches(input.value));
  input?.focus();
  document.getElementById("btn-close-overlay")?.addEventListener("click", closeOverlay);
}

function closeOverlay() {
  const overlay = document.getElementById("app-overlay");
  overlay.hidden = true;
  overlay.innerHTML = "";
}

function renderApp() {
  document.getElementById("faro-app-window").dataset.appTheme = state.appTheme;
  renderRail();
  renderToolbar();
  if (state.view === "inbox") renderInboxBody();
  else if (state.view === "overview") renderOverviewBody();
  else renderBotBody();
  renderFollowupWorkspace();
}

function renderFlowSection() {
  const grid = document.getElementById("flow-grid");
  const steps = FLOW_SCENARIOS[state.flowScenario][state.lang];
  grid.innerHTML = steps
    .map(
      (step) => `
      <article class="flow-step ${step.tone === "gold" ? "is-gold" : step.tone === "emerald" ? "is-highlighted" : ""}">
        <h3 class="flow-step-title">${escapeHtml(step.title)}</h3>
        <p class="flow-step-desc">${escapeHtml(step.desc)}</p>
        <pre><code>${escapeHtml(step.code)}</code></pre>
      </article>`,
    )
    .join("");

  document.querySelectorAll("#flow-tabs .seg-btn").forEach((btn) => {
    const active = btn.dataset.flow === state.flowScenario;
    btn.classList.toggle("is-active", active);
    btn.setAttribute("aria-selected", String(active));
  });
}

function renderInstallPanel() {
  const snippet = INSTALL_SNIPPETS[state.installTab];
  document.getElementById("install-label").textContent = snippet.label;
  document.getElementById("install-code").textContent = snippet.code;
  document.getElementById("install-copy-btn").textContent = tr("copyBtn");
  document.querySelectorAll("#install-tabs .seg-btn").forEach((btn) => {
    const active = btn.dataset.install === state.installTab;
    btn.classList.toggle("is-active", active);
    btn.setAttribute("aria-selected", String(active));
  });
}

function renderAll() {
  renderStaticI18n();
  renderApp();
  renderFlowSection();
  renderInstallPanel();
}

function initEvents() {
  window.addEventListener("scroll", () => {
    document.getElementById("site-header").classList.toggle("is-scrolled", window.scrollY > 12);
  });

  document.querySelectorAll(".lang-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.lang = btn.dataset.lang;
      renderAll();
    });
  });

  document.getElementById("nav-inbox")?.addEventListener("click", () => {
    state.view = "inbox";
    state.dockLayout = "";
    renderApp();
  });

  document.getElementById("nav-overview")?.addEventListener("click", () => {
    state.view = "overview";
    state.dockLayout = "";
    renderApp();
  });

  document.getElementById("nav-settings")?.addEventListener("click", openSettingsOverlay);
  document.getElementById("btn-rail-add")?.addEventListener("click", openOnboardingOverlay);

  document.getElementById("app-btn-theme")?.addEventListener("click", () => {
    state.appTheme = state.appTheme === "dark" ? "light" : "dark";
    renderApp();
  });

  document.getElementById("app-btn-search")?.addEventListener("click", openSearchOverlay);

  document.getElementById("app-overlay")?.addEventListener("click", (ev) => {
    if (ev.target.id === "app-overlay") closeOverlay();
  });

  document.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape") {
      if (!document.getElementById("app-overlay").hidden) closeOverlay();
      else if (state.dockLayout === "split" || state.dockLayout === "focus") {
        state.dockLayout = "fold";
        renderFollowupWorkspace();
      }
    }
    if ((ev.metaKey || ev.ctrlKey) && ev.key.toLowerCase() === "k") {
      ev.preventDefault();
      openSearchOverlay();
    }
  });

  document.querySelectorAll("#flow-tabs .seg-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.flowScenario = btn.dataset.flow;
      renderFlowSection();
    });
  });

  document.querySelectorAll("#install-tabs .seg-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.installTab = btn.dataset.install;
      renderInstallPanel();
    });
  });

  document.getElementById("install-copy-btn")?.addEventListener("click", async () => {
    const code = INSTALL_SNIPPETS[state.installTab].code;
    const btn = document.getElementById("install-copy-btn");
    try {
      await navigator.clipboard.writeText(code);
      btn.textContent = tr("copiedBtn");
      setTimeout(() => {
        btn.textContent = tr("copyBtn");
      }, 1500);
    } catch {
      btn.textContent = tr("copiedBtn");
    }
  });
}

initEvents();
renderAll();
