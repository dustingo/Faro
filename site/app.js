const AVATARS = {
  fox: {
    bg: "#3f2922",
    pal: {
      O: "#161412", C: "#d97a45", c: "#ae592d", W: "#f2ece1", I: "#f5ccb0",
      D: "#3b2822", B: "#261c19", E: "#141214", e: "#ffffff", K: "#e88a78",
      S: "#bd583a", s: "#8a3c25",
    },
    rows: [
      "..OO..........OO..", ".ODDO........ODDO.", ".ODIOO......OOIDO.",
      ".OCIIOOOOOOOOIICO.", ".OCcCCCCCCCCCCcCO.", ".OCCeEOCCCCeEOCCO.",
      ".OCCEECCCCCCEECCO.", ".OCWWCKWWWWKCWWCO.", "..OOWWWWBBWWWWOO..",
      "..OCWWWWWWWWWWCO..", "...OOcCCCCCCcOO...",
    ],
  },
  owl: {
    bg: "#263348",
    pal: {
      O: "#161412", C: "#4e6488", c: "#374966", W: "#f2ece1", D: "#2d3b54",
      B: "#ebb248", E: "#141214", e: "#ffffff", K: "#d48b90",
      S: "#4c7eb8", s: "#325884",
    },
    rows: [
      ".OOO..........OOO.", ".ODcOO......OOcDO.", ".OCCCOOOOOOOOCCCO.",
      ".OCcCCCCCCCCCCcCO.", ".OCCWWWWCCWWWWCCO.", ".OCWWeEOCCOWWeECO.",
      ".OCWWEEOBBOEEWWCO.", ".OCKWWWWBBWWWWKCO.", ".OCCWWWWWWWWWWCCO.",
      "..OCCCCCCCCCCCCO..", "..OOcCCCCCCCCcOO..",
    ],
  },
  cat: {
    bg: "#213336",
    pal: {
      O: "#161412", C: "#3b424c", c: "#272c34", W: "#f2ece1", I: "#e696a4",
      B: "#ea95a4", E: "#141214", e: "#ffffff", K: "#d48594",
      S: "#39918b", s: "#256662",
    },
    rows: [
      "..OO..........OO..", ".OCIO........OICO.", ".OCIIOOOOOOOOIICO.",
      ".OCcCCCCCCCCCCcCO.", ".OCCCCCCCCCCCCCCO.", ".OCCeEOCCCCeEOCCO.",
      ".OCCEECCCCCCEECCO.", ".OCKCCCCBBCCCCKCO.", "..OCCCCWWWWCCCCO..",
      "..OCCcCCCCCCcCCO..", "...OOOOOOOOOOOO...",
    ],
  },
  bear: {
    bg: "#26382b",
    pal: {
      O: "#161412", C: "#8d6245", c: "#69452e", W: "#f2ece1", I: "#d4ab87",
      B: "#241914", E: "#141214", e: "#ffffff", K: "#d68d85",
      S: "#5d9168", s: "#3f6948",
    },
    rows: [
      "..OOOO......OOOO..", ".OCIIOO....OOIICO.", ".OCIIOOOOOOOOIICO.",
      ".OCcCCCCCCCCCCcCO.", ".OCCCCCCCCCCCCCCO.", ".OCCeEOCCCCeEOCCO.",
      ".OCCEECCCCCCEECCO.", ".OCKCCWWBBWWCCKCO.", ".OCCCCWWWWWWCCCCO.",
      "..OCCcWWWWWWcCCO..", "...OOCCCCCCCCOO...",
    ],
  },
  shiba: {
    bg: "#422b31",
    pal: {
      O: "#161412", C: "#d89c52", c: "#af7835", W: "#f2ece1", I: "#f2d6b6",
      B: "#261d18", E: "#141214", e: "#ffffff", K: "#ea8f9a",
      S: "#c96879", s: "#944553",
    },
    rows: [
      "..OO..........OO..", ".OCcO........OcCO.", ".OCIOOOOOOOOOOICO.",
      ".OCcCCCCCCCCCCcCO.", ".OCCWWCCCCCCWWCCO.", ".OCCeEOCCCCeEOCCO.",
      ".OCCEECCCCCCEECCO.", ".OCWWCKWBBWKCWWCO.", ".OCWWWWWWWWWWWWCO.",
      "..OOWWWWWWWWWWOO..", "...OOcCCCCCCcOO...",
    ],
  },
  panda: {
    bg: "#382736",
    pal: {
      O: "#161412", C: "#edeae4", c: "#cdc7be", W: "#f2ece1", D: "#262328",
      B: "#1e1b20", E: "#141214", e: "#ffffff", K: "#df8fa2",
      S: "#965d83", s: "#683b59",
    },
    rows: [
      "..OOOO......OOOO..", ".ODDDDO....ODDDDO.", ".ODDDDOOOOOODDDDO.",
      ".OCcCCCCCCCCCCcCO.", ".OCCCCCCCCCCCCCCO.", ".OCDDDeCCCCeDDDCO.",
      ".OCDDDECCCCEDDDCO.", ".OCKCCCDDBBDCCKCO.", ".OCCCCWWWWWWCCCCO.",
      "..OCCcWWWWWWcCCO..", "...OOCCCCCCCCOO...",
    ],
  },
};

const COLLAR = ["..OOSSSSSSSSSSOO..", "..OSSSSssssSSSSO..", "..OOCCSSssSSCCOO.."];

function renderAvatarSvg(key) {
  const spec = AVATARS[key] || AVATARS.fox;
  const rows = [...spec.rows, ...COLLAR];
  const rects = [`<rect width="18" height="18" fill="${spec.bg}"/>`];
  for (let y = 0; y < rows.length; y++) {
    const row = rows[y];
    let x = 0;
    while (x < row.length) {
      const ch = row[x];
      const color = ch !== "." ? spec.pal[ch] : null;
      if (!color) {
        x++;
        continue;
      }
      let span = 1;
      while (x + span < row.length && row[x + span] === ch) span++;
      rects.push(`<rect x="${x}" y="${y + 2}" width="${span}" height="1" fill="${color}"/>`);
      x += span;
    }
  }
  return `<svg viewBox="0 0 18 18" shape-rendering="crispEdges" aria-hidden="true">${rects.join("")}</svg>`;
}

const UI_TEXT = {
  zh: {
    navDemo: "互动演示",
    navFlow: "工作方式",
    navClis: "本机 CLI",
    navInstall: "安装",
    heroTitle: "定时跑脚本，出事再叫 AI",
    heroSub: "日常巡检由本地脚本与规则把关，零 Token 消耗。规则命中或追问旧记录时，再唤醒你的本机 AI CLI。",
    heroCta: "前往 GitHub",
    appInbox: "收件箱",
    appWatchroom: "值班室",
    appClickSwitch: "点击切换",
    demoHint: "可直接在上方窗口中切换 Bot、点「立即运行」触发告警联动、查看值班室，或在底部输入问题体验续接追问。",
    flowTitle: "先用规则筛选，再决定要不要叫模型",
    flowSub: "每次执行都拆成「观察、判定、投递」三步。切换下面三种常见场景，看 Faro 在本地如何流转数据。",
    flowTabNormal: "正常巡检 · 0 Token",
    flowTabAlert: "规则告警 · 唤醒 AI",
    flowTabFollowup: "事后追问 · 续接现场",
    clisTitle: "直接复用你本机已登录的 15 种 AI CLI",
    clisSub: "每个 Bot 各自保存要用的 CLI 和模型，沿用终端里现有的登录态、工具、MCP 和 Skill，无需另填 API Key。",
    archLeftTitle: "按北京时间值守，只发值得看的消息",
    archLeftBody: "定时计划支持指定星期、固定间隔、每月日期、单次执行和五段 Cron。关掉主窗口后 Faro 会留在菜单栏继续调度，服务器或无头环境也可以运行 faro daemon。",
    archLeftBody2: "飞书、钉钉、企业微信、通用 Webhook 和本地 Markdown 报告各自配置最低触发级别，并按内容指纹去重，避免同一条故障每五分钟刷一次屏。",
    archRightTitle: "数据全在本地，不写 .env 明文",
    archRightBody: "桌面端与命令行共用同一个 Rust 核心和 SQLite 工作区。数据目录收紧为 0700、数据库文件收紧为 0600，启动时不会反复弹出钥匙串密码框。",
    archRightBody2: "Bot 环境变量只在拉起子进程时注入内存，支持 ${VAR} 宿主机变量和 op:// 1Password 引用，并在输出日志与导出记录中自动脱敏。",
    installTitle: "几条命令即可运行",
    installSub: "面向 Apple Silicon Mac。构建桌面端需要 Xcode 命令行工具、Rust 1.85+ 和 Node.js 24。",
    installTabDesktop: "桌面端源码启动",
    installTabCli: "命令行与守护进程",
    copyBtn: "复制命令",
    copiedBtn: "已复制",
    docProduct: "产品设计",
    docArch: "架构说明",
    docMetrics: "指标与告警",
    docOps: "安装与维护",
    runNow: "立即运行",
    running: "运行中...",
    compareBtn: "对比记录",
    jumpAnalyst: "查看故障分析",
    filterAll: "全部",
    filterUnread: "未读",
    filterAlert: "异常",
    filterStarred: "收藏",
    simulateEscalation: "模拟告警联动",
    watchroomHint: "点击小动物直接进入对应 Bot 详情，黄色虚线表示上游告警正在联动下游 AI Bot。",
    followupPlaceholder: "针对当前运行记录继续提问，按 Enter 发送...",
    compareTitle: "对比两次运行",
    analyzeDiffBtn: "用 AI 分析差异",
    searchPlaceholder: "搜索 Bot 名称、输出或日志...",
    close: "关闭",
    metricBaseline: "基准",
    metricCurrent: "对比",
    metricDelta: "差值",
  },
  en: {
    navDemo: "Demo",
    navFlow: "Flow",
    navClis: "Local CLIs",
    navInstall: "Install",
    heroTitle: "Scripts on schedule. AI when it matters.",
    heroSub: "Routine checks run as local scripts with alert rules at zero token cost. Call your local AI CLI only when a rule fires or you follow up.",
    heroCta: "View on GitHub",
    appInbox: "Inbox",
    appWatchroom: "Watchroom",
    appClickSwitch: "Click to open",
    demoHint: "Switch Bots inside the window, click Run now to trigger a chained AI escalation, open Watchroom, or ask a follow-up question below.",
    flowTitle: "Filter with rules first, call a model only when needed",
    flowSub: "Every run follows three stages: observe, judge, and notify. Switch scenarios below to see how data moves locally.",
    flowTabNormal: "Healthy check · 0 tokens",
    flowTabAlert: "Alert fires · AI wakes",
    flowTabFollowup: "Follow-up · Resume context",
    clisTitle: "Reuses 15 local AI CLIs already signed in on your Mac",
    clisSub: "Each Bot keeps its own CLI and model and inherits your existing terminal login, tools, MCP servers, and skills with no extra API key.",
    archLeftTitle: "Scheduled in UTC+8, delivered without noise",
    archLeftBody: "Run tasks on weekdays, fixed intervals, monthly dates, one-off times, or five-field cron. Closing the window leaves Faro in the menu bar, or run faro daemon headless.",
    archLeftBody2: "Route alerts by minimum severity and content fingerprint deduplication to Feishu, DingTalk, WeCom, generic webhooks, or Markdown files.",
    archRightTitle: "Local SQLite workspace, zero plaintext .env",
    archRightBody: "Both desktop and CLI share one Rust core and SQLite store with 0700 directory and 0600 database permissions and zero Keychain password prompts.",
    archRightBody2: "Bot environment variables stay in memory only at child spawn, support ${VAR} and op:// 1Password lookups, and are redacted from logs and exports.",
    installTitle: "Run from source in three commands",
    installSub: "Targets Apple Silicon Macs. Building from source requires Xcode Command Line Tools, Rust 1.85+, and Node.js 24.",
    installTabDesktop: "Desktop app",
    installTabCli: "CLI & daemon",
    copyBtn: "Copy",
    copiedBtn: "Copied",
    docProduct: "Product design",
    docArch: "Architecture",
    docMetrics: "Metrics & rules",
    docOps: "Operations",
    runNow: "Run now",
    running: "Running...",
    compareBtn: "Compare runs",
    jumpAnalyst: "Open Incident Analyst",
    filterAll: "All",
    filterUnread: "Unread",
    filterAlert: "Alerts",
    filterStarred: "Starred",
    simulateEscalation: "Simulate escalation",
    watchroomHint: "Click any animal to inspect its Bot. The dashed gold path shows an active upstream alert waking an AI Bot.",
    followupPlaceholder: "Ask a follow-up about this exact run and press Enter...",
    compareTitle: "Compare runs",
    analyzeDiffBtn: "Analyze diff with AI",
    searchPlaceholder: "Search Bots, reports, or logs...",
    close: "Close",
    metricBaseline: "Baseline",
    metricCurrent: "Current",
    metricDelta: "Delta",
  },
};

const CLIS = [
  { name: "Claude Code", cmd: "claude" },
  { name: "Codex", cmd: "codex" },
  { name: "Gemini CLI", cmd: "gemini" },
  { name: "Antigravity", cmd: "agy" },
  { name: "Pi", cmd: "pi" },
  { name: "OpenCode", cmd: "opencode" },
  { name: "Qwen Code", cmd: "qwen" },
  { name: "Cursor Agent", cmd: "cursor-agent" },
  { name: "GitHub Copilot", cmd: "copilot" },
  { name: "Grok CLI", cmd: "grok" },
  { name: "Kimi Code", cmd: "kimi" },
  { name: "Amp", cmd: "amp" },
  { name: "Droid", cmd: "droid" },
  { name: "Crush", cmd: "crush" },
  { name: "Goose", cmd: "goose" },
];

const FLOW_SCENARIOS = {
  normal: {
    zh: [
      {
        title: "1. 观察（脚本 / 探测）",
        desc: "cron 每 15 分钟执行一次本地脚本，原样保存退出码与指标，不调用任何大模型。",
        code: "$ /usr/local/bin/check-disk.sh\nFARO_METRIC disk_pct=62\nexit_code=0 · 42ms",
      },
      {
        title: "2. 判定（确定性规则）",
        desc: "检查已保存的观察值。disk_pct=62 未命中规则 disk_pct > 85（连续 2 次），本次判定全部正常。",
        code: "rule: disk_pct > 85 (x2)\nobserved: 62 -> pass\nfindings: 0 · tokens: 0",
      },
      {
        title: "3. 投递与沉淀",
        desc: "仅静默写入 SQLite 历史记录。没有误报，也不打扰飞书群或桌面通知。",
        code: "notify: skipped (below min severity)\nupstream_trigger: idle\nwritten: faro.db#run_418",
      },
    ],
    en: [
      {
        title: "1. Observe (script or probe)",
        desc: "A local script runs on schedule and stores its exit code and metrics verbatim, without touching an LLM.",
        code: "$ /usr/local/bin/check-disk.sh\nFARO_METRIC disk_pct=62\nexit_code=0 · 42ms",
      },
      {
        title: "2. Judge (deterministic rules)",
        desc: "Rules evaluate the stored metrics. disk_pct=62 does not match disk_pct > 85 twice in a row.",
        code: "rule: disk_pct > 85 (x2)\nobserved: 62 -> pass\nfindings: 0 · tokens: 0",
      },
      {
        title: "3. Store without noise",
        desc: "The record is saved to SQLite for later trends and diffs, while Feishu and desktop alerts stay quiet.",
        code: "notify: skipped (below min severity)\nupstream_trigger: idle\nwritten: faro.db#run_418",
      },
    ],
  },
  alert: {
    zh: [
      {
        title: "1. 观察（连续异常样本）",
        desc: "磁盘巡检连续两次输出超过阈值，Faro 将原始日志与指标落盘。",
        code: "$ /usr/local/bin/check-disk.sh\nFARO_METRIC disk_pct=89\nWARN /var/log/nginx +14.2 GB",
        tone: "gold",
      },
      {
        title: "2. 判定（命中高危结论）",
        desc: "规则连续两次命中，生成「高」级别结论，满足下游 AI Bot 的触发条件。",
        code: "rule: disk_pct > 85 (2/2)\nseverity: HIGH\ntrigger: on_attention -> analyst",
        tone: "gold",
      },
      {
        title: "3. 唤醒本机 AI 并投递",
        desc: "仅把本次摘要与变化传给 Claude Code 定位大文件，并将根因与清理建议推送到飞书。",
        code: "claude -p --model sonnet\ncause: nginx access.log (+14.2G)\nfeishu: delivered (dedupe ok)",
        tone: "emerald",
      },
    ],
    en: [
      {
        title: "1. Observe (consecutive spike)",
        desc: "The disk check prints two consecutive samples over 85% and persists raw stdout and metrics.",
        code: "$ /usr/local/bin/check-disk.sh\nFARO_METRIC disk_pct=89\nWARN /var/log/nginx +14.2 GB",
        tone: "gold",
      },
      {
        title: "2. Judge (HIGH finding)",
        desc: "Matching twice in a row raises a HIGH finding and satisfies the downstream AI Bot trigger.",
        code: "rule: disk_pct > 85 (2/2)\nseverity: HIGH\ntrigger: on_attention -> analyst",
        tone: "gold",
      },
      {
        title: "3. Wake local AI & notify",
        desc: "Faro passes only the alert summary and delta to Claude Code, then sends root cause and fix steps to Feishu.",
        code: "claude -p --model sonnet\ncause: nginx access.log (+14.2G)\nfeishu: delivered (dedupe ok)",
        tone: "emerald",
      },
    ],
  },
  followup: {
    zh: [
      {
        title: "1. 打开任意一条旧记录",
        desc: "不管是凌晨 2 点的备份报错，还是两周前的构建变慢，原始输出和指标都完整保留。",
        code: "run: #2 · 2026-12-15 02:00:14\nexit_code=1 · pg_dump timeout\nartifacts: run.md, run.json",
      },
      {
        title: "2. 原地选择模型并提问",
        desc: "在结果底部选中本机 CLI（例如 codex / gpt-5），输入问题后按 Enter。",
        code: "model: codex / gpt-5\nprompt: 为什么凌晨两点超时，三点重试却成功了？",
        tone: "emerald",
      },
      {
        title: "3. 续接原会话或载入现场",
        desc: "Faro 优先恢复原 session_id，或打开已写入当次 run.md 与 run.json 的临时终端继续对话。",
        code: "$ codex --resume sess_9a3f\ncontext: run.md + run.json mounted\nready in interactive terminal",
        tone: "emerald",
      },
    ],
    en: [
      {
        title: "1. Pick any past run",
        desc: "Whether it is a 02:00 backup failure or last week's build regression, logs and metrics stay intact.",
        code: "run: #2 · 2026-12-15 02:00:14\nexit_code=1 · pg_dump timeout\nartifacts: run.md, run.json",
      },
      {
        title: "2. Ask right below the report",
        desc: "Choose a local CLI and model at the bottom of the result view and press Enter.",
        code: "model: codex / gpt-5\nprompt: Why did the 02:00 dump time out while 03:00 succeeded?",
        tone: "emerald",
      },
      {
        title: "3. Resume session or scratch dir",
        desc: "Faro resumes the original session ID when present, or opens a terminal seeded with run.md and run.json.",
        code: "$ codex --resume sess_9a3f\ncontext: run.md + run.json mounted\nready in interactive terminal",
        tone: "emerald",
      },
    ],
  },
};

const INSTALL_SNIPPETS = {
  desktop: {
    label: "macOS Apple Silicon · faro-gui",
    code: `npm --prefix apps/gui ci\nnpm --prefix apps/gui run build\ncargo run --locked -p faro-gui`,
  },
  cli: {
    label: "faro-cli · isolated workspace & daemon",
    code: `cargo build --release --locked -p faro-cli\nFARO_DATA_DIR="$(mktemp -d)"\n./target/release/faro --data-dir "$FARO_DATA_DIR" bots create \\\n  --id hello --name Hello --bot-type cli_task \\\n  --params '{"script_command":"/usr/bin/printf","script_args":["Hello from Faro"]}'\n./target/release/faro --data-dir "$FARO_DATA_DIR" bots run hello --json`,
  },
};

function createInitialBots() {
  return [
    {
      id: "disk-watch",
      avatar: "fox",
      seat: { x: 43, y: 58 },
      name: { zh: "磁盘巡检", en: "Disk Watch" },
      sub: { zh: "disk_pct 89% · 已触发告警", en: "disk_pct 89% · Alert fired" },
      schedule: { zh: "每 15 分钟", en: "Every 15m" },
      kind: "cli_task",
      hasCompare: true,
      runs: [
        {
          id: "dw-2",
          time: "2026-12-15 08:45:02",
          status: "alert",
          statusLabel: { zh: "高危告警 · 已联动 AI", en: "HIGH Alert · Escalated" },
          triggerLabel: { zh: "定时执行 · 规则连续命中 2/2", en: "Scheduled · Rule matched 2/2" },
          unread: true,
          starred: true,
          metrics: [
            { label: { zh: "根分区占用", en: "Root disk" }, value: "89%", delta: { zh: "阈值 > 85%", en: "Rule > 85%" }, tone: "alert" },
            { label: { zh: "退出码", en: "Exit code" }, value: "0", delta: { zh: "脚本正常退出", en: "Script exited 0" }, tone: "ok" },
            { label: { zh: "执行耗时", en: "Duration" }, value: "48 ms", delta: { zh: "Token 消耗 0", en: "0 model tokens" }, tone: "ok" },
          ],
          heading: { zh: "磁盘占用连续两次超过 85%", en: "Disk usage exceeded 85% twice in a row" },
          bullets: {
            zh: [
              "触发告警规则：disk_pct > 85（要求连续 2 次，当前第 2 次命中）。",
              "自动唤醒下游 AI Bot「故障分析」，并推送告警摘要到飞书群。",
            ],
            en: [
              "Alert rule fired: disk_pct > 85 (2 consecutive hits, 2/2 matched).",
              "Automatically woke chained AI Bot 'Incident Analyst' and sent alert to Feishu.",
            ],
          },
          stdout: `$ /usr/local/bin/check-disk.sh
/dev/disk3s1s1   460Gi  409Gi   51Gi    89%  /
TOP_GROWTH /var/log/nginx/access.log (+14.2 GiB since 02:00)
FARO_METRIC disk_pct=89
[judge] rule "disk_pct > 85" matched (2/2) -> HIGH
[chain] triggered downstream Bot: incident-analyst`,
          chainedTo: "incident-analyst",
          compareData: {
            baseLabel: "#1 · 08:30:02",
            currLabel: "#2 · 08:45:02",
            rows: [
              { metric: "disk_pct", base: "86", curr: "89", delta: "+3" },
              { metric: "duration_ms", base: "44", curr: "48", delta: "+4" },
              { metric: "exit_code", base: "0", curr: "0", delta: "0" },
            ],
            diffDel: "- FARO_METRIC disk_pct=86",
            diffAdd: "+ FARO_METRIC disk_pct=89\n+ TOP_GROWTH /var/log/nginx/access.log (+14.2 GiB)",
            aiSummary: {
              zh: "3 小时内 /var/log/nginx/access.log 增长 14.2 GiB 导致占用从 86% 升至 89%，建议检查 logrotate 配置。",
              en: "Growth in /var/log/nginx/access.log (+14.2 GiB) pushed root disk from 86% to 89%. Check logrotate status.",
            },
          },
        },
        {
          id: "dw-1",
          time: "2026-12-15 08:30:02",
          status: "alert",
          statusLabel: { zh: "高危告警 · 待复核", en: "HIGH Alert" },
          triggerLabel: { zh: "定时执行 · 第 1/2 次命中", en: "Scheduled · Match 1/2" },
          unread: false,
          starred: false,
          metrics: [
            { label: { zh: "根分区占用", en: "Root disk" }, value: "86%", delta: { zh: "首次超阈值", en: "First breach" }, tone: "alert" },
            { label: { zh: "退出码", en: "Exit code" }, value: "0", delta: { zh: "正常", en: "Clean" }, tone: "ok" },
            { label: { zh: "执行耗时", en: "Duration" }, value: "44 ms", delta: { zh: "Token 消耗 0", en: "0 tokens" }, tone: "ok" },
          ],
          heading: { zh: "首次检测到磁盘占用 86%", en: "First sample above 85% threshold" },
          bullets: {
            zh: ["规则要求连续两次命中，本次仅保存观察数据，未重复唤醒下游 AI。"],
            en: ["Rule requires 2 consecutive hits; stored observation without waking downstream AI."],
          },
          stdout: `$ /usr/local/bin/check-disk.sh\n/dev/disk3s1s1   460Gi  395Gi   65Gi    86%  /\nFARO_METRIC disk_pct=86`,
        },
      ],
    },
    {
      id: "incident-analyst",
      avatar: "owl",
      seat: { x: 64, y: 58 },
      name: { zh: "故障分析", en: "Incident Analyst" },
      sub: { zh: "已定位 access.log 膨胀", en: "Located access.log spike" },
      schedule: { zh: "由磁盘巡检触发", en: "Chained from Disk Watch" },
      kind: "agent_task",
      hasCompare: false,
      runs: [
        {
          id: "ia-1",
          time: "2026-12-15 08:45:09",
          status: "ok",
          statusLabel: { zh: "联动分析完成", en: "Escalation complete" },
          triggerLabel: { zh: "上游联动 · claude / claude-sonnet-4", en: "Upstream chain · claude / claude-sonnet-4" },
          unread: true,
          starred: false,
          metrics: [
            { label: { zh: "定位耗时", en: "Analysis time" }, value: "6.4 s", delta: { zh: "仅传递摘要上下文", en: "Delta context only" }, tone: "ok" },
            { label: { zh: "可回收空间", en: "Reclaimable" }, value: "14.2 GB", delta: { zh: "未自动删文件", en: "Read-only check" }, tone: "ok" },
            { label: { zh: "投递状态", en: "Delivery" }, value: "Feishu", delta: { zh: "指纹去重已发送", en: "Sent (deduped)" }, tone: "ok" },
          ],
          heading: { zh: "根因：Nginx 昨晚起打印重复 502 重试日志", en: "Root cause: Nginx retry loop filling access.log" },
          bullets: {
            zh: [
              "仅接收上游「磁盘巡检」的触发摘要与增量变化，未加载历史全量日志。",
              "确认 02:10 后本地网关重放导致 /var/log/nginx/access.log 写入 14.2 GiB。",
              "建议：先停掉重放脚本，再执行 sudo nginx -s reopen 轮转日志。",
            ],
            en: [
              "Received only Disk Watch trigger reason and latest delta rather than full run history.",
              "Found a local gateway replay loop writing 14.2 GiB to /var/log/nginx/access.log since 02:10.",
              "Next step: stop the replay worker and run sudo nginx -s reopen to rotate safely.",
            ],
          },
          stdout: `[upstream] disk-watch -> HIGH (disk_pct=89, delta=+3%)
[claude-sonnet-4] inspected /var/log/nginx/access.log (read-only)
[summary] 14.2 GiB from 127.0.0.1 upstream 502 retries`,
        },
      ],
    },
    {
      id: "build-perf",
      avatar: "cat",
      seat: { x: 31, y: 80 },
      name: { zh: "构建性能", en: "Build Perf" },
      sub: { zh: "前端构建耗时 38 秒", en: "Frontend build 38s (-14s)" },
      schedule: { zh: "每天 08:45", en: "Daily 08:45" },
      kind: "cli_task",
      hasCompare: true,
      runs: [
        {
          id: "bp-2",
          time: "2026-12-15 08:45:12",
          status: "ok",
          statusLabel: { zh: "成功", en: "Succeeded" },
          triggerLabel: { zh: "定时执行 · exit_code=0", en: "Scheduled · exit_code=0" },
          unread: false,
          starred: false,
          metrics: [
            { label: { zh: "build_seconds", en: "build_seconds" }, value: "38 s", delta: { zh: "比上次快 14 秒", en: "14s faster vs #1" }, tone: "ok" },
            { label: { zh: "退出码", en: "Exit code" }, value: "0", delta: { zh: "全部产物通过", en: "All bundles ok" }, tone: "ok" },
            { label: { zh: "产物体积", en: "Bundle gzip" }, value: "184 kB", delta: { zh: "-3 kB", en: "-3 kB" }, tone: "ok" },
          ],
          heading: { zh: "Vite + Rust 构建耗时从 52 秒降到 38 秒", en: "Build duration dropped from 52s to 38s" },
          bullets: {
            zh: [
              "脚本 stdout 打印 FARO_METRIC build_seconds=38，自动纳入历史趋势与对比。",
              "点击右上角「对比记录」可直接查看两次运行的指标差值与输出 diff。",
            ],
            en: [
              "Stdout emitted FARO_METRIC build_seconds=38 for trends and comparisons.",
              "Click Compare runs in the toolbar to inspect metric deltas and stdout diffs.",
            ],
          },
          stdout: `$ npm --prefix apps/gui run build\n✓ 58 modules transformed.\n耗时 38 秒\nFARO_METRIC build_seconds=38`,
          compareData: {
            baseLabel: "#1 · 2026-12-14 08:45:12",
            currLabel: "#6 · 2026-12-15 08:45:12",
            rows: [
              { metric: "exit_code", base: "0", curr: "0", delta: "0" },
              { metric: "duration_ms", base: "52000", curr: "38000", delta: "-14000" },
              { metric: "build_seconds", base: "52", curr: "38", delta: "-14" },
            ],
            diffDel: "- 耗时 52 秒\n- FARO_METRIC build_seconds=52",
            diffAdd: "+ 耗时 38 秒\n+ FARO_METRIC build_seconds=38",
            aiSummary: {
              zh: "缓存命中并拆除了旧模板打包步骤后，构建耗时下降 26.9%（52s -> 38s），产物体积同步微降。",
              en: "Build time fell 26.9% (52s -> 38s) with zero regressions after removing unused template chunks.",
            },
          },
        },
        {
          id: "bp-1",
          time: "2026-12-14 08:45:12",
          status: "ok",
          statusLabel: { zh: "成功", en: "Succeeded" },
          triggerLabel: { zh: "定时执行 · 基准版本", en: "Scheduled · Baseline" },
          unread: false,
          starred: false,
          metrics: [
            { label: { zh: "build_seconds", en: "build_seconds" }, value: "52 s", delta: { zh: "基准记录", en: "Baseline" }, tone: "ok" },
            { label: { zh: "退出码", en: "Exit code" }, value: "0", delta: { zh: "正常", en: "Clean" }, tone: "ok" },
            { label: { zh: "产物体积", en: "Bundle gzip" }, value: "187 kB", delta: { zh: "基准", en: "Baseline" }, tone: "ok" },
          ],
          heading: { zh: "基准构建记录（52 秒）", en: "Baseline build record (52s)" },
          bullets: {
            zh: ["上一期构建完成，所有单元测试通过。"],
            en: ["Baseline build finished cleanly with all unit tests passing."],
          },
          stdout: `$ npm --prefix apps/gui run build\n耗时 52 秒\nFARO_METRIC build_seconds=52`,
        },
      ],
    },
    {
      id: "backup-check",
      avatar: "bear",
      seat: { x: 58, y: 41 },
      name: { zh: "备份检查", en: "Nightly Backup" },
      sub: { zh: "03:00 成功 · 保留 02:00 失败", en: "03:00 OK · 02:00 error kept" },
      schedule: { zh: "每天 02:00 / 03:00", en: "Daily 02:00 & 03:00" },
      kind: "cli_task",
      hasCompare: true,
      runs: [
        {
          id: "bc-2",
          time: "2026-12-15 03:00:18",
          status: "ok",
          statusLabel: { zh: "重试成功", en: "Succeeded" },
          triggerLabel: { zh: "定时执行 · 02:00 记录仍保留", en: "Scheduled · 02:00 preserved" },
          unread: false,
          starred: false,
          metrics: [
            { label: { zh: "快照大小", en: "Snapshot size" }, value: "1.84 GB", delta: { zh: "SHA-256 已校验", en: "SHA-256 verified" }, tone: "ok" },
            { label: { zh: "退出码", en: "Exit code" }, value: "0", delta: { zh: "正常完成", en: "Clean" }, tone: "ok" },
            { label: { zh: "保留失败记录", en: "Preserved error" }, value: "1", delta: { zh: "切换日期可查", en: "Select date above" }, tone: "ok" },
          ],
          heading: { zh: "03:00 全量备份校验通过", en: "03:00 backup snapshot verified" },
          bullets: {
            zh: [
              "在上方日期下拉框切换到 02:00:14，即可查看凌晨两点失败时的完整 stderr 现场。",
              "后续成功不会覆盖之前的未读失败，也不用重新跑一遍备份来复现报错。",
            ],
            en: [
              "Switch the date dropdown above to 02:00:14 to inspect the preserved stderr log.",
              "Later successes never overwrite earlier failures in your history.",
            ],
          },
          stdout: `$ /usr/local/bin/verify-backup.sh\nbackup_ok snapshot=2026-12-15T03:00Z sha256=8d91...4e2f`,
          compareData: {
            baseLabel: "#1 · 02:00:14 (Failed)",
            currLabel: "#2 · 03:00:18 (OK)",
            rows: [
              { metric: "exit_code", base: "1", curr: "0", delta: "-1" },
              { metric: "duration_ms", base: "30012", curr: "4180", delta: "-25832" },
              { metric: "snapshot_gb", base: "0", curr: "1.84", delta: "+1.84" },
            ],
            diffDel: "- stderr: pg_dump: connection to server at 10.0.4.12 timed out",
            diffAdd: "+ backup_ok snapshot=2026-12-15T03:00Z sha256=8d91...4e2f",
            aiSummary: {
              zh: "02:00 备份因内网库连接超时（30s）失败，03:00 避开夜间批处理窗口后 4.18 秒顺利完成。",
              en: "The 02:00 run timed out connecting to 10.0.4.12 after 30s; 03:00 succeeded in 4.18s after batch traffic cleared.",
            },
          },
        },
        {
          id: "bc-1",
          time: "2026-12-15 02:00:14",
          status: "alert",
          statusLabel: { zh: "运行失败 · 已保存现场", en: "Failed · Preserved" },
          triggerLabel: { zh: "定时执行 · exit_code=1", en: "Scheduled · exit_code=1" },
          unread: false,
          starred: true,
          metrics: [
            { label: { zh: "退出码", en: "Exit code" }, value: "1", delta: { zh: "连接超时", en: "Timed out" }, tone: "alert" },
            { label: { zh: "耗时", en: "Duration" }, value: "30.0 s", delta: { zh: "达到超时上限", en: "Hit 30s limit" }, tone: "alert" },
            { label: { zh: "收藏保留", en: "Starred" }, value: "★", delta: { zh: "不自动清理", en: "Never pruned" }, tone: "ok" },
          ],
          heading: { zh: "凌晨 02:00 备份连接超时（已星标保留）", en: "02:00 backup timed out (starred)" },
          bullets: {
            zh: ["可在底部直接选模型追问这条失败记录，Faro 会挂载当次 run.md 和 run.json。"],
            en: ["Ask a follow-up below to inspect this failed run with run.md and run.json mounted."],
          },
          stdout: `$ /usr/local/bin/verify-backup.sh\nstderr: pg_dump: error: connection to server at "10.0.4.12", port 5432 failed: Operation timed out`,
        },
      ],
    },
    {
      id: "daily-brief",
      avatar: "shiba",
      seat: { x: 75, y: 80 },
      name: { zh: "研发晨报", en: "Daily Brief" },
      sub: { zh: "订单导出提速，回归通过", en: "Export 46% faster, 124/124 pass" },
      schedule: { zh: "工作日 09:00", en: "Weekdays 09:00" },
      kind: "agent_task",
      hasCompare: false,
      runs: [
        {
          id: "db-1",
          time: "2026-12-15 09:00:16",
          status: "ok",
          statusLabel: { zh: "成功", en: "Succeeded" },
          triggerLabel: { zh: "定时执行 · codex / gpt-5", en: "Scheduled · codex / gpt-5" },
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
              "订单导出改用分批读取，十万行订单导出耗时从 5.9 秒降到 3.2 秒。",
              "移动端修复了离线恢复后重复提交的问题，新增 6 个回归用例。",
            ],
            en: [
              "Batched reader cut 100k-row order export latency from 5.9s to 3.2s.",
              "Mobile fixed duplicate submission on reconnect with 6 new regression tests.",
            ],
          },
          stdout: `[codex / gpt-5] summarized 8 merged PRs and nightly CI metrics`,
        },
      ],
    },
    {
      id: "endpoint-probe",
      avatar: "panda",
      seat: { x: 78, y: 41 },
      name: { zh: "站点巡检", en: "Endpoint Probe" },
      sub: { zh: "5 个站点全部正常", en: "5/5 endpoints 200 OK" },
      schedule: { zh: "每 5 分钟", en: "Every 5m" },
      kind: "http_probe",
      hasCompare: false,
      runs: [
        {
          id: "ep-1",
          time: "2026-12-15 08:50:00",
          status: "ok",
          statusLabel: { zh: "全部正常", en: "Healthy" },
          triggerLabel: { zh: "HTTP 探测 · 0 Token", en: "HTTP probe · 0 tokens" },
          unread: false,
          starred: false,
          metrics: [
            { label: { zh: "在线节点", en: "Endpoints" }, value: "5 / 5", delta: { zh: "全部 200 OK", en: "All 200 OK" }, tone: "ok" },
            { label: { zh: "平均延迟", en: "Avg latency" }, value: "118 ms", delta: { zh: "正常范围", en: "Nominal" }, tone: "ok" },
            { label: { zh: "Token 消耗", en: "Tokens" }, value: "0", delta: { zh: "确定性探测", en: "Deterministic" }, tone: "ok" },
          ],
          heading: { zh: "5 个核心接口与文档站响应正常", en: "All 5 production endpoints returned 200 OK" },
          bullets: {
            zh: ["纯 Rust HTTP 客户端探测，默认禁止访问内网环回地址（防 SSRF）。"],
            en: ["Pure Rust HTTP probe with SSRF private-network guard enabled by default."],
          },
          stdout: `GET https://api.example.com/health -> 200 (94ms)\nGET https://docs.example.com/ -> 200 (118ms)`,
        },
      ],
    },
  ];
}

const state = {
  lang: "zh",
  appTheme: "dark",
  view: "bot", // bot | inbox | watchroom
  selectedBotId: "disk-watch",
  selectedRunIndex: 0,
  inboxFilter: "all",
  flowScenario: "normal",
  installTab: "desktop",
  isRunningBot: false,
  relayActive: true,
  terminalOpen: false,
  terminalLog: "",
  bots: createInitialBots(),
};

let toastTimer = null;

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
  }, 3400);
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

function renderRail() {
  const unread = state.bots.reduce(
    (sum, bot) => sum + bot.runs.filter((r) => r.unread).length,
    0,
  );
  document.getElementById("rail-unread-count").textContent = String(unread);
  document.getElementById("nav-inbox").classList.toggle("is-active", state.view === "inbox");
  document.getElementById("nav-watchroom").classList.toggle("is-active", state.view === "watchroom");

  const listEl = document.getElementById("rail-bot-list");
  listEl.innerHTML = state.bots
    .map((bot) => {
      const latest = bot.runs[0];
      const dotClass =
        state.isRunningBot && state.selectedBotId === bot.id
          ? "running"
          : latest.status === "alert"
            ? "alert"
            : "ok";
      const active = state.view === "bot" && state.selectedBotId === bot.id;
      return `
        <button type="button" class="rail-bot-item ${active ? "is-active" : ""}" data-select-bot="${bot.id}">
          <span class="bot-avatar">${renderAvatarSvg(bot.avatar)}</span>
          <span class="rail-bot-meta">
            <span class="rail-bot-title-row">
              <span class="rail-bot-name">${escapeHtml(bot.name[state.lang])}</span>
              <span class="status-dot ${dotClass}"></span>
            </span>
            <span class="rail-bot-sub">${escapeHtml(bot.sub[state.lang])}</span>
          </span>
        </button>`;
    })
    .join("");

  listEl.querySelectorAll("[data-select-bot]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.view = "bot";
      state.selectedBotId = btn.dataset.selectBot;
      state.selectedRunIndex = 0;
      state.terminalOpen = false;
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

  if (state.view === "watchroom") {
    const runningCount = state.bots.length;
    bar.innerHTML = `
      <div class="toolbar-left">
        <h2 class="toolbar-title">${tr("appWatchroom")}</h2>
        <span class="toolbar-sub num">${state.lang === "zh" ? `${runningCount} 个 Bot 在岗` : `${runningCount} Bots active`}</span>
      </div>
      <div class="toolbar-actions">
        <button type="button" class="app-btn app-btn-primary" id="btn-sim-relay">${tr("simulateEscalation")}</button>
      </div>`;
    document.getElementById("btn-sim-relay")?.addEventListener("click", () => {
      state.relayActive = !state.relayActive;
      renderApp();
      if (state.relayActive) {
        showToast(
          state.lang === "zh"
            ? "磁盘巡检触发 HIGH 告警，已唤醒「故障分析」"
            : "Disk Watch fired HIGH alert -> woke Incident Analyst",
        );
      }
    });
    return;
  }

  const bot = getBot();
  const run = getCurrentRun(bot);
  bar.innerHTML = `
    <div class="toolbar-left">
      <span class="bot-avatar">${renderAvatarSvg(bot.avatar)}</span>
      <h2 class="toolbar-title">${escapeHtml(bot.name[state.lang])}</h2>
      <span class="toolbar-sub">${escapeHtml(bot.schedule[state.lang])}</span>
    </div>
    <div class="toolbar-actions">
      ${bot.hasCompare && run.compareData ? `<button type="button" class="app-btn" id="btn-open-compare">${tr("compareBtn")}</button>` : ""}
      <button type="button" class="app-btn app-btn-primary" id="btn-run-now" ${state.isRunningBot ? "disabled" : ""}>
        ${state.isRunningBot ? tr("running") : tr("runNow")}
      </button>
    </div>`;

  document.getElementById("btn-open-compare")?.addEventListener("click", openCompareOverlay);
  document.getElementById("btn-run-now")?.addEventListener("click", simulateRunNow);
}

function renderBotBody() {
  const bot = getBot();
  const run = getCurrentRun(bot);
  const optionsHtml = bot.runs
    .map((r, i) => `<option value="${i}" ${i === state.selectedRunIndex ? "selected" : ""}>${escapeHtml(r.time)}</option>`)
    .join("");

  const metricsHtml = run.metrics
    .map(
      (m) => `
      <div class="metric-tile">
        <div class="metric-label">${escapeHtml(m.label[state.lang])}</div>
        <div class="metric-value">${escapeHtml(m.value)}</div>
        <div class="metric-delta ${m.tone}">${escapeHtml(m.delta[state.lang])}</div>
      </div>`,
    )
    .join("");

  const bulletsHtml = (run.bullets[state.lang] || [])
    .map((item) => `<li>${escapeHtml(item)}</li>`)
    .join("");

  const chainHtml = run.chainedTo
    ? `<div class="chain-callout">
        <span>${state.lang === "zh" ? "规则已触发下游 AI Bot「故障分析」并带去本次摘要。" : "Rule triggered chained AI Bot 'Incident Analyst' with this run's delta."}</span>
        <button type="button" class="app-btn" id="btn-jump-chained">${tr("jumpAnalyst")}</button>
      </div>`
    : "";

  const body = document.getElementById("app-body");
  body.innerHTML = `
    <div class="run-meta-bar">
      <div class="run-meta-left">
        <select class="history-select" id="history-select" aria-label="Run history">${optionsHtml}</select>
        <span class="status-text ${run.status === "alert" ? "alert" : "ok"}">${escapeHtml(run.statusLabel[state.lang])}</span>
        <span class="trigger-note">${escapeHtml(run.triggerLabel[state.lang])}</span>
      </div>
      <button type="button" class="star-btn ${run.starred ? "is-starred" : ""}" id="btn-toggle-run-star" aria-label="Star run">
        ${run.starred ? "★" : "☆"}
      </button>
    </div>

    <div class="report-block">
      <h3>${escapeHtml(run.heading[state.lang])}</h3>
      <div class="metric-row">${metricsHtml}</div>
      <ul>${bulletsHtml}</ul>
      <pre class="log-box">${escapeHtml(run.stdout)}</pre>
      ${chainHtml}
    </div>`;

  document.getElementById("history-select")?.addEventListener("change", (ev) => {
    state.selectedRunIndex = Number(ev.target.value) || 0;
    state.terminalOpen = false;
    renderApp();
  });

  document.getElementById("btn-toggle-run-star")?.addEventListener("click", () => {
    run.starred = !run.starred;
    renderApp();
  });

  document.getElementById("btn-jump-chained")?.addEventListener("click", () => {
    state.selectedBotId = run.chainedTo;
    state.selectedRunIndex = 0;
    state.terminalOpen = false;
    renderApp();
  });
}

function renderInboxBody() {
  const rows = [];
  state.bots.forEach((bot) => {
    bot.runs.forEach((run, runIndex) => {
      if (state.inboxFilter === "unread" && !run.unread) return;
      if (state.inboxFilter === "alert" && run.status !== "alert") return;
      if (state.inboxFilter === "starred" && !run.starred) return;
      rows.push({ bot, run, runIndex });
    });
  });

  const filters = [
    ["all", tr("filterAll")],
    ["unread", tr("filterUnread")],
    ["alert", tr("filterAlert")],
    ["starred", tr("filterStarred")],
  ];

  const body = document.getElementById("app-body");
  body.innerHTML = `
    <div class="inbox-filter-row">
      <div class="inbox-tabs">
        ${filters
          .map(
            ([id, label]) =>
              `<button type="button" class="inbox-tab ${state.inboxFilter === id ? "is-active" : ""}" data-inbox-filter="${id}">${label}</button>`,
          )
          .join("")}
      </div>
      <span class="toolbar-sub num">${rows.length} ${state.lang === "zh" ? "条记录" : "runs"}</span>
    </div>
    <div class="inbox-list">
      ${rows
        .map(
          ({ bot, run, runIndex }) => `
        <div class="inbox-row" data-open-run="${bot.id}:${runIndex}">
          <span class="bot-avatar">${renderAvatarSvg(bot.avatar)}</span>
          <div>
            <div class="inbox-row-title">${escapeHtml(bot.name[state.lang])}</div>
            <div class="inbox-row-sub">${escapeHtml(run.heading[state.lang])}</div>
          </div>
          <div class="inbox-row-meta">
            <div>${escapeHtml(run.time.slice(11, 16))}</div>
            <div class="status-text ${run.status === "alert" ? "alert" : "ok"}">${escapeHtml(run.statusLabel[state.lang])}</div>
          </div>
          <button type="button" class="star-btn ${run.starred ? "is-starred" : ""}" data-inbox-star="${bot.id}:${runIndex}" aria-label="Toggle star">
            ${run.starred ? "★" : "☆"}
          </button>
        </div>`,
        )
        .join("")}
    </div>`;

  body.querySelectorAll("[data-inbox-filter]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.inboxFilter = btn.dataset.inboxFilter;
      renderInboxBody();
    });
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

function renderWatchroomBody() {
  const imgSrc = state.appTheme === "light" ? "assets/office-light.webp" : "assets/office-dark.webp";
  const actorsHtml = state.bots
    .map((bot) => {
      const latest = bot.runs[0];
      const cls = latest.status === "alert" ? "is-alert" : state.relayActive && bot.id === "incident-analyst" ? "is-running" : "";
      return `
        <button
          type="button"
          class="desk-actor ${cls}"
          style="left: ${bot.seat.x}%; top: ${bot.seat.y}%"
          data-watch-bot="${bot.id}"
        >
          <span class="desk-avatar">${renderAvatarSvg(bot.avatar)}</span>
          <span class="desk-label">${escapeHtml(bot.name[state.lang])}</span>
        </button>`;
    })
    .join("");

  const body = document.getElementById("app-body");
  body.innerHTML = `
    <div class="watchroom-wrap">
      <div class="watchroom-stage">
        <img class="watchroom-bg" src="${imgSrc}" alt="Faro Watchroom pixel office" />
        ${
          state.relayActive
            ? `<svg class="watchroom-relay-svg" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
                <path class="relay-arc" d="M 43 56 Q 53.5 47 64 56" vector-effect="non-scaling-stroke" />
              </svg>`
            : ""
        }
        ${actorsHtml}
      </div>
      <div class="watchroom-bar">
        <span class="watchroom-caption">${tr("watchroomHint")}</span>
      </div>
    </div>`;

  body.querySelectorAll("[data-watch-bot]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.view = "bot";
      state.selectedBotId = btn.dataset.watchBot;
      state.selectedRunIndex = 0;
      renderApp();
    });
  });
}

function renderFollowupDock() {
  const dock = document.getElementById("app-followup");
  if (state.view !== "bot") {
    dock.innerHTML = "";
    return;
  }

  const bot = getBot();
  const suggestions =
    state.lang === "zh"
      ? ["这次变化的原因是什么？", "对比上次执行有什么异常？"]
      : ["What caused this change?", "What is different from last run?"];

  const termHtml = state.terminalOpen
    ? `<div class="followup-terminal">
        <div class="followup-term-head">
          <span class="followup-term-cmd">faro explore ${escapeHtml(bot.id)} · run.md + run.json mounted</span>
          <button type="button" class="followup-term-close" id="btn-close-term" aria-label="Close terminal">×</button>
        </div>
        <pre class="followup-term-log" id="followup-term-log">${escapeHtml(state.terminalLog)}</pre>
      </div>`
    : "";

  dock.innerHTML = `
    ${termHtml}
    <div class="followup-bar">
      <div class="followup-suggestions">
        ${suggestions
          .map((q) => `<button type="button" class="suggest-btn" data-suggest-q="${escapeHtml(q)}">${escapeHtml(q)}</button>`)
          .join("")}
      </div>
      <form class="followup-form" id="followup-form">
        <select class="followup-model" id="followup-model" aria-label="Follow-up model">
          <option value="claude / claude-sonnet-4">claude / sonnet</option>
          <option value="codex / gpt-5">codex / gpt-5</option>
          <option value="gemini / gemini-2.5-pro">gemini / pro</option>
        </select>
        <input
          type="text"
          class="followup-input"
          id="followup-input"
          placeholder="${escapeHtml(tr("followupPlaceholder"))}"
        />
        <button type="submit" class="followup-send" aria-label="Send question">↑</button>
      </form>
    </div>`;

  document.getElementById("btn-close-term")?.addEventListener("click", () => {
    state.terminalOpen = false;
    renderFollowupDock();
  });

  dock.querySelectorAll("[data-suggest-q]").forEach((btn) => {
    btn.addEventListener("click", () => {
      submitFollowup(btn.dataset.suggestQ);
    });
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
  const model = document.getElementById("followup-model")?.value || "claude / claude-sonnet-4";
  state.terminalOpen = true;
  state.terminalLog =
    state.lang === "zh"
      ? `> [${model}] 已载入「${bot.name.zh}」(${run.time}) 的 run.md 与 run.json\n> 问题: ${question}\n\n正在基于当次记录输出分析...\n`
      : `> [${model}] loaded run.md and run.json for "${bot.name.en}" (${run.time})\n> prompt: ${question}\n\nAnalyzing saved record...\n`;
  renderFollowupDock();

  setTimeout(() => {
    const answer =
      state.lang === "zh"
        ? `结论：${run.heading.zh}。\n依据：${run.bullets.zh[0] || run.stdout.split("\n")[0]}\n建议：此结论仅基于 ${run.time} 的本地快照，未修改现有定时配置。`
        : `Finding: ${run.heading.en}.\nEvidence: ${run.bullets.en[0] || run.stdout.split("\n")[0]}\nNote: Answer grounded strictly on the ${run.time} snapshot.`;
    state.terminalLog += answer;
    const logEl = document.getElementById("followup-term-log");
    if (logEl) logEl.textContent = state.terminalLog;
  }, 420);
}

function simulateRunNow() {
  if (state.isRunningBot) return;
  const bot = getBot();
  state.isRunningBot = true;
  renderToolbar();
  renderRail();

  const body = document.getElementById("app-body");
  const isDisk = bot.id === "disk-watch";
  const streamLines = isDisk
    ? [
        "$ /usr/local/bin/check-disk.sh",
        "/dev/disk3s1s1   460Gi  418Gi   42Gi    91%  /",
        "FARO_METRIC disk_pct=91",
        "[judge] rule disk_pct > 85 matched -> HIGH",
        "[chain] waking Incident Analyst (claude-sonnet-4)...",
      ]
    : [
        `$ executing ${bot.name[state.lang]}...`,
        "collecting latest observations...",
        "exit_code=0 · rules passed (0 alerts)",
      ];

  body.innerHTML = `
    <div class="report-block">
      <h3>${state.lang === "zh" ? `正在执行「${bot.name.zh}」...` : `Running ${bot.name.en}...`}</h3>
      <pre class="log-box" id="live-run-log"></pre>
    </div>`;

  const logEl = document.getElementById("live-run-log");
  streamLines.forEach((line, idx) => {
    setTimeout(() => {
      if (logEl) logEl.textContent += (idx > 0 ? "\n" : "") + line;
    }, 280 * (idx + 1));
  });

  setTimeout(() => {
    state.isRunningBot = false;
    const nowTime = "2026-12-15 09:05:00";
    if (isDisk) {
      bot.sub = { zh: "disk_pct 91% · 已触发告警", en: "disk_pct 91% · Alert fired" };
      bot.runs.unshift({
        ...bot.runs[0],
        id: `dw-${Date.now()}`,
        time: nowTime,
        unread: true,
        metrics: [
          { label: { zh: "根分区占用", en: "Root disk" }, value: "91%", delta: { zh: "较上次 +2%", en: "+2% vs last" }, tone: "alert" },
          { label: { zh: "退出码", en: "Exit code" }, value: "0", delta: { zh: "脚本正常退出", en: "Script exited 0" }, tone: "ok" },
          { label: { zh: "执行耗时", en: "Duration" }, value: "46 ms", delta: { zh: "Token 消耗 0", en: "0 model tokens" }, tone: "ok" },
        ],
        stdout: streamLines.join("\n"),
      });
      const analyst = getBot("incident-analyst");
      analyst.sub = { zh: "已更新 91% 告警分析", en: "Updated for 91% spike" };
      analyst.runs[0].unread = true;
      analyst.runs[0].time = "2026-12-15 09:05:07";
      state.relayActive = true;
      showToast(
        state.lang === "zh"
          ? "磁盘巡检命中规则 (91%)，已联动唤醒「故障分析」"
          : "Disk Watch hit 91% -> triggered Incident Analyst",
      );
    } else {
      bot.runs.unshift({
        ...bot.runs[0],
        id: `${bot.id}-${Date.now()}`,
        time: nowTime,
        unread: true,
        triggerLabel: { zh: "手动立即执行 · 刚完成", en: "Manual run · Just finished" },
      });
      showToast(
        state.lang === "zh"
          ? `「${bot.name.zh}」运行完成并已存入收件箱`
          : `${bot.name.en} finished and saved to Inbox`,
      );
    }
    state.selectedRunIndex = 0;
    renderApp();
  }, 1650);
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
      <div class="diff-box">
        <div class="diff-del">${escapeHtml(cmp.diffDel)}</div>
        <div class="diff-add">${escapeHtml(cmp.diffAdd)}</div>
      </div>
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
  else if (state.view === "watchroom") renderWatchroomBody();
  else renderBotBody();
  renderFollowupDock();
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

function renderCliGrid() {
  document.getElementById("cli-grid").innerHTML = CLIS.map(
    (cli) => `
    <div class="cli-cell">
      <div class="cli-name">${escapeHtml(cli.name)}</div>
      <div class="cli-cmd">${escapeHtml(cli.cmd)}</div>
    </div>`,
  ).join("");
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
  renderCliGrid();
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
    state.terminalOpen = false;
    renderApp();
  });

  document.getElementById("nav-watchroom")?.addEventListener("click", () => {
    state.view = "watchroom";
    state.terminalOpen = false;
    renderApp();
  });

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
      else if (state.terminalOpen) {
        state.terminalOpen = false;
        renderFollowupDock();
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
