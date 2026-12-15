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
    navFlow: "核心能力",
    navClis: "本机环境",
    navInstall: "安装",
    heroTitle: "让本地脚本和 AI 组队值守",
    heroSub: "定时执行、多 Bot 联动编排、随时对照分屏追问，还能把日常经验沉淀为本机 Skill。",
    heroCta: "前往 GitHub",
    appInbox: "收件箱",
    appWatchroom: "值班室",
    appLearning: "学习中心",
    appSettings: "设置",
    appChainTree: "含联动编排",
    demoHint: "可在上方窗口切换编排树里的 Bot、调整联动触发条件并点「立即运行」、在底部提问拉起左右对照分屏终端，或进入值班室与学习中心体验 Skill 提炼。",
    flowTitle: "从定时值守到经验沉淀的完整闭环",
    flowSub: "切换下面三种工作流，看 Faro 如何把多 Bot 联动编排、对照分屏追问与 Skill 学习串成一条线。",
    flowTabChain: "多 Bot 联动编排",
    flowTabSplit: "左右对照分屏追问",
    flowTabSkill: "学习中心沉淀 Skill",
    clisTitle: "完全调用你本机环境的 AI CLI",
    clisBody: "Faro 不要求额外填 API Key，也不限制 CLI 权限。它直接调用你终端里已登录的本地 AI CLI，完整沿用你现有的账号体系、本地工具、MCP 服务、工作区信任和 Skills。",
    clisCommon: "常见可直接配合使用的本机工具包括 Claude Code、Codex、Gemini CLI、Cursor Agent、Pi 等。",
    clisRightTitle: "每个 Bot 独立选模型、互不干扰",
    clisRightBody: "你可以让上游巡检跑零 Token 的本地脚本，让根因分析走 Claude Code，让晨报摘要走 Codex，也可以在「全局设置」里为多个 Bot 共享同一套代理或运行环境变量。",
    clisRightBody2: "对着任意历史记录追问时，还能随时切换另一个本地 CLI 或模型继续对话。",
    archLeftTitle: "按北京时间值守，只发值得看的消息",
    archLeftBody: "定时计划支持指定星期、固定间隔、每月日期、单次执行和五段 Cron。关掉主窗口后 Faro 会留在菜单栏继续调度，服务器或无头环境也可以运行 faro daemon。",
    archLeftBody2: "飞书、钉钉、企业微信、通用 Webhook 和本地 Markdown 报告各自配置最低触发级别，并按内容指纹去重，避免同一条故障连续刷屏。",
    archRightTitle: "数据全在本地，不写 .env 明文",
    archRightBody: "桌面端与命令行共用同一个 Rust 核心和 SQLite 工作区。数据目录收紧为 0700、数据库文件收紧为 0600，启动时不会反复弹出钥匙串密码框。",
    archRightBody2: "Bot 环境变量只在拉起子进程时注入内存，支持 ${VAR} 宿主机变量和 op:// 1Password 引用，并在输出日志与导出记录中自动脱敏。",
    installTitle: "几条命令即可运行",
    installSub: "桌面端面向 Apple Silicon Mac。从源码构建需要 Xcode 命令行工具、Rust 1.85+ 和 Node.js 24。",
    installTabDesktop: "桌面端源码启动",
    installTabCli: "命令行与守护进程",
    copyBtn: "复制命令",
    copiedBtn: "已复制",
    docProduct: "产品设计",
    docArch: "架构说明",
    docMetrics: "指标与告警",
    docOps: "安装与维护",
    runNow: "立即运行",
    running: "联动执行中...",
    compareBtn: "对比记录",
    filterAll: "全部",
    filterUnread: "未读",
    filterAlert: "异常",
    filterStarred: "收藏",
    simulateEscalation: "回放链式联动",
    watchroomHint: "点击小动物直接进入对应 Bot 详情，黄色虚线表示「磁盘巡检 -> 故障分析 -> 值班汇总」正在联动交接。",
    followupPlaceholder: "对这次结果继续提问…",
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
    navFlow: "Workflows",
    navClis: "Local CLI",
    navInstall: "Install",
    heroTitle: "Your local crew of Bots, always on watch.",
    heroSub: "Schedule scripts and local AI CLIs, chain them into workflows, follow up side by side, and turn runs into reusable Skills.",
    heroCta: "View on GitHub",
    appInbox: "Inbox",
    appWatchroom: "Watchroom",
    appLearning: "Learning",
    appSettings: "Settings",
    appChainTree: "Chained tree",
    demoHint: "Switch Bots in the chain tree, tweak the trigger condition and click Run now, ask a follow-up to open the side-by-side split terminal, or inspect Learning Center and Watchroom.",
    flowTitle: "One local loop from scheduled runs to reusable Skills",
    flowSub: "Switch workflows below to see how chained orchestration, side-by-side follow-ups, and Skill distillation fit together.",
    flowTabChain: "Chained Bot orchestration",
    flowTabSplit: "Side-by-side follow-up",
    flowTabSkill: "Distill into Skills",
    clisTitle: "Runs directly on your local AI CLI environment",
    clisBody: "Faro needs no separate API keys and never restricts CLI permissions. It invokes the AI CLIs already signed in on your machine, keeping your account, local tools, MCP servers, workspace trust, and skills intact.",
    clisCommon: "Common local CLIs include Claude Code, Codex, Gemini CLI, Cursor Agent, Pi, and more.",
    clisRightTitle: "Each Bot picks its own CLI and model",
    clisRightBody: "Keep upstream checks as local scripts, route root-cause analysis to Claude Code, summarize digests with Codex, or share proxy and environment profiles across Bots in Settings.",
    clisRightBody2: "When following up on any past run, you can switch to another local CLI or model at any time.",
    archLeftTitle: "Scheduled in UTC+8, delivered without noise",
    archLeftBody: "Run tasks on weekdays, fixed intervals, monthly dates, one-off times, or five-field cron. Closing the window leaves Faro active in the menu bar, or run faro daemon headless.",
    archLeftBody2: "Route alerts by minimum severity and content fingerprint deduplication to Feishu, DingTalk, WeCom, generic webhooks, or Markdown files.",
    archRightTitle: "Local SQLite workspace, zero plaintext .env",
    archRightBody: "Both desktop and CLI share one Rust core and SQLite store with 0700 directory and 0600 database permissions and zero Keychain password prompts.",
    archRightBody2: "Bot environment variables stay in memory only at child spawn, support ${VAR} and op:// 1Password lookups, and are redacted from logs and exports.",
    installTitle: "Run from source in three commands",
    installSub: "Desktop app targets Apple Silicon Macs. Building from source requires Xcode Command Line Tools, Rust 1.85+, and Node.js 24.",
    installTabDesktop: "Desktop app",
    installTabCli: "CLI & daemon",
    copyBtn: "Copy",
    copiedBtn: "Copied",
    docProduct: "Product design",
    docArch: "Architecture",
    docMetrics: "Metrics & rules",
    docOps: "Operations",
    runNow: "Run now",
    running: "Running chain...",
    compareBtn: "Compare runs",
    filterAll: "All",
    filterUnread: "Unread",
    filterAlert: "Issues",
    filterStarred: "Starred",
    simulateEscalation: "Replay chain",
    watchroomHint: "Click any animal to inspect its Bot. Dashed gold paths show the live Disk Watch -> Incident Analyst -> Ops Digest chain.",
    followupPlaceholder: "Ask about this result…",
    compareTitle: "Compare runs",
    analyzeDiffBtn: "Analyze diff with AI",
    searchPlaceholder: "Search Bots, reports, or logs...",
    close: "Close",
    metricBaseline: "Baseline",
    metricCurrent: "Current",
    metricDelta: "Delta",
  },
};

const WHEN_LABELS = {
  on_attention: { zh: "异常时", en: "On alert" },
  on_findings: { zh: "有新发现", en: "On findings" },
  on_failure: { zh: "失败时", en: "On failure" },
  always: { zh: "完成后", en: "Always" },
};

const FLOW_SCENARIOS = {
  chain: {
    zh: [
      {
        title: "1. 上游节点执行并打标",
        desc: "上游 Bot 可以是脚本、HTTP 探测或另一个 AI 任务，原样保存输出、指标和严重级别。",
        code: "disk-watch (cli_task)\nFARO_METRIC disk_pct=89\njudge: disk_pct > 85 -> HIGH",
        tone: "gold",
      },
      {
        title: "2. 按条件自动交接",
        desc: "下游 Bot 声明上游与触发条件（异常时 / 有新发现 / 失败时 / 完成后），保存时自动检查成环。",
        code: "chain: disk -> analyst\nwhen: on_attention\npayload: reason + latest delta",
        tone: "gold",
      },
      {
        title: "3. 多级联动与去重送达",
        desc: "「故障分析」用本机 Claude Code 查完根因后，再交接给「值班汇总」整理并发往飞书群。",
        code: "analyst -> ops-digest\nwhen: always (depth 2/5)\nfeishu: sent (deduped)",
        tone: "emerald",
      },
    ],
    en: [
      {
        title: "1. Upstream Bot runs and scores",
        desc: "An upstream Bot can be a script, HTTP probe, or AI task. Outputs, metrics, and findings are stored verbatim.",
        code: "disk-watch (cli_task)\nFARO_METRIC disk_pct=89\njudge: disk_pct > 85 -> HIGH",
        tone: "gold",
      },
      {
        title: "2. Conditional handoff",
        desc: "Downstream Bots pick an upstream Bot and trigger rule (on alert, on findings, on failure, or always) with cycle checks.",
        code: "chain: disk -> analyst\nwhen: on_attention\npayload: reason + latest delta",
        tone: "gold",
      },
      {
        title: "3. Multi-hop chain and delivery",
        desc: "Incident Analyst investigates via local Claude Code, then hands off to Ops Digest for Feishu delivery.",
        code: "analyst -> ops-digest\nwhen: always (depth 2/5)\nfeishu: sent (deduped)",
        tone: "emerald",
      },
    ],
  },
  split: {
    zh: [
      {
        title: "1. 挑中任意一条运行记录",
        desc: "收件箱与历史列表保存每次执行的完整正文和原始输出，哪怕是凌晨两点的失败记录。",
        code: "run #102 · incident-analyst\nparent: disk-watch #101\nsession: sess_84a1 (resumable)",
      },
      {
        title: "2. 左报告、右终端对照分屏",
        desc: "输入问题后自动展开左右分屏：左边保留原始结论与指标，右边拉起本机 CLI 交互终端。",
        code: "$ claude --resume sess_84a1\ncontext: run.md + run.json mounted\nlayout: split (46% report | 54% pty)",
        tone: "emerald",
      },
      {
        title: "3. 专注 / 收起随时切换",
        desc: "支持拖拽分割线、切到专注全屏，或按 Esc 收起到底部保留会话条，切换回来继续聊。",
        code: "Esc -> fold & keep session alive\nFocus -> 100% terminal width\nSwitch model -> relaunch on run.json",
        tone: "emerald",
      },
    ],
    en: [
      {
        title: "1. Open any saved record",
        desc: "Inbox and run history retain every execution report and raw output, including earlier failures.",
        code: "run #102 · incident-analyst\nparent: disk-watch #101\nsession: sess_84a1 (resumable)",
      },
      {
        title: "2. Side-by-side split terminal",
        desc: "Ask a question to open a split view: original report on the left, live local CLI PTY on the right.",
        code: "$ claude --resume sess_84a1\ncontext: run.md + run.json mounted\nlayout: split (46% report | 54% pty)",
        tone: "emerald",
      },
      {
        title: "3. Resize, focus, or fold",
        desc: "Drag the divider, switch to full-width Focus mode, or press Esc to fold while keeping the session alive.",
        code: "Esc -> fold & keep session alive\nFocus -> 100% terminal width\nSwitch model -> relaunch on run.json",
        tone: "emerald",
      },
    ],
  },
  skill: {
    zh: [
      {
        title: "1. 追踪近 30 天运行稳定性",
        desc: "学习中心自动统计每个 Bot 的当前版本执行次数、覆盖天数与成功率，达标后标为「建议学习」。",
        code: "daily-brief · v1\nruns: 12 · days: 6 · success: 100%\nstatus: 建议学习",
      },
      {
        title: "2. 挑选样本提炼 SKILL.md",
        desc: "选取 1 至 10 条历史记录检查并编辑节选，交给选定本机模型生成结构化 Skill 草案。",
        code: "selected: #102, #98, #94\ngenerate: nginx-disk-triage/SKILL.md\nreview & edit before saving",
        tone: "emerald",
      },
      {
        title: "3. 版本管理并分发到本机 CLI",
        desc: "确认保存后以工作区为主副本，可一键链接或回滚到本机 Claude Code 及通用 Agent Skill 目录。",
        code: "version: v2 saved in workspace\nlinked: ~/.agents/skills/nginx-disk-triage\nlinked: ~/.claude/skills/nginx-disk-triage",
        tone: "emerald",
      },
    ],
    en: [
      {
        title: "1. Track 30-day reliability",
        desc: "Learning Center scores runs, active days, and pass rates on the current task version and flags candidates.",
        code: "daily-brief · v1\nruns: 12 · days: 6 · success: 100%\nstatus: Ready to learn",
      },
      {
        title: "2. Distill proven runs into SKILL.md",
        desc: "Select 1 to 10 runs, review redacted excerpts, and draft a transferable Skill using your chosen local CLI.",
        code: "selected: #102, #98, #94\ngenerate: nginx-disk-triage/SKILL.md\nreview & edit before saving",
        tone: "emerald",
      },
      {
        title: "3. Version and link to local CLIs",
        desc: "Keep the master Skill in Faro with revision history, and link or unlink it to local CLI skill folders.",
        code: "version: v2 saved in workspace\nlinked: ~/.agents/skills/nginx-disk-triage\nlinked: ~/.claude/skills/nginx-disk-triage",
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
      avatar: "owl",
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
      avatar: "shiba",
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
            { label: { zh: "投递渠道", en: "Channel" }, value: "飞书", delta: { zh: "内容指纹去重", en: "Deduped" }, tone: "ok" },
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
      avatar: "cat",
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
            { label: { zh: "产物体积", en: "Bundle gzip" }, value: "184 kB", delta: { zh: "-3 kB", en: "-3 kB" }, tone: "ok" },
          ],
          heading: { zh: "前端构建耗时从 52 秒降到 38 秒", en: "Frontend build dropped from 52s to 38s" },
          bullets: {
            zh: ["点击右上角「对比记录」可直接查看两次运行的指标差值、stdout diff 与 AI 差异分析。"],
            en: ["Click Compare runs in the toolbar to inspect metric deltas, stdout diffs, and AI diff summary."],
          },
          stdout: `$ npm --prefix apps/gui run build\n✓ 58 modules transformed.\n耗时 38 秒\nFARO_METRIC build_seconds=38`,
          compareData: {
            baseLabel: "#99 · 2026-12-14 08:45:12",
            currLabel: "#106 · 2026-12-15 08:45:12",
            rows: [
              { metric: "exit_code", base: "0", curr: "0", delta: "0" },
              { metric: "duration_ms", base: "52000 ms", curr: "38000 ms", delta: "-14000 ms" },
              { metric: "build_seconds", base: "52", curr: "38", delta: "-14" },
            ],
            diffDel: "- 耗时 52 秒\n- FARO_METRIC build_seconds=52",
            diffAdd: "+ 耗时 38 秒\n+ FARO_METRIC build_seconds=38",
            aiSummary: {
              zh: "缓存命中并拆除了旧模板打包步骤后，构建耗时从 52 秒降至 38 秒（缩短 26.9%），无错误输出。",
              en: "Build duration dropped 26.9% (52s -> 38s) with zero regressions.",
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
            { label: { zh: "产物体积", en: "Bundle gzip" }, value: "187 kB", delta: { zh: "基准", en: "Baseline" }, tone: "ok" },
          ],
          heading: { zh: "基准构建记录（52 秒）", en: "Baseline build record (52s)" },
          bullets: {
            zh: ["上一期构建完成。"],
            en: ["Baseline build finished cleanly."],
          },
          stdout: `$ npm --prefix apps/gui run build\n耗时 52 秒\nFARO_METRIC build_seconds=52`,
        },
      ],
    },
    {
      id: "backup-check",
      avatar: "bear",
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
      avatar: "panda",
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
              "近 30 天已稳定运行 12 次（成功率 100%），可在左侧「学习中心」一键提炼为 Skill。",
            ],
            en: [
              "12 successful runs across 6 days in the last 30 days. Open Learning Center on the left to turn this Bot into a Skill.",
            ],
          },
          stdout: `[codex / gpt-5] summarized 8 merged PRs and nightly CI results`,
        },
      ],
    },
  ];
}

const LEARNING_STATS = [
  { id: "daily-brief", name: { zh: "研发晨报", en: "Daily Brief" }, kind: { zh: "AI 任务", en: "AI task" }, runs: "12 次", runsEn: "12 runs", rate: "100%", avg: "14.2s", status: { zh: "建议学习", en: "Ready to learn" }, ready: true },
  { id: "incident-analyst", name: { zh: "故障分析", en: "Incident Analyst" }, kind: { zh: "AI 任务", en: "AI task" }, runs: "8 次", runsEn: "8 runs", rate: "100%", avg: "6.4s", status: { zh: "已生成 Skill", en: "Skill created" }, ready: false },
  { id: "ops-digest", name: { zh: "值班汇总", en: "Ops Digest" }, kind: { zh: "AI 任务", en: "AI task" }, runs: "8 次", runsEn: "8 runs", rate: "100%", avg: "3.1s", status: { zh: "当前版本样本不足", en: "Needs more runs" }, ready: false },
  { id: "disk-watch", name: { zh: "磁盘巡检", en: "Disk Watch" }, kind: { zh: "脚本任务", en: "Script task" }, runs: "28 次", runsEn: "28 runs", rate: "93%", avg: "0.1s", status: { zh: "已脚本化", en: "Already scripted" }, ready: false },
  { id: "build-perf", name: { zh: "构建性能", en: "Build Perf" }, kind: { zh: "脚本任务", en: "Script task" }, runs: "14 次", runsEn: "14 runs", rate: "100%", avg: "41.5s", status: { zh: "已脚本化", en: "Already scripted" }, ready: false },
];

const state = {
  lang: "zh",
  appTheme: "dark",
  view: "bot", // bot | inbox | watchroom | learning
  selectedBotId: "incident-analyst",
  selectedRunIndex: 0,
  inboxFilter: "all",
  learningTab: "stats", // stats | skills
  skillTargets: { agents: true, claude: true },
  flowScenario: "chain",
  installTab: "desktop",
  isRunningChain: false,
  chainPhase: "idle", // idle | step1 | relay1 | step2 | relay2 | step3 | done
  relayActive: true,
  dockLayout: "", // "" | "split" | "focus" | "fold"
  dockQuestion: "",
  dockModel: "Claude Code / Sonnet",
  dockStreaming: false,
  dockLines: [],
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
  document.getElementById("nav-watchroom").classList.toggle("is-active", state.view === "watchroom");
  document.getElementById("nav-learning").classList.toggle("is-active", state.view === "learning");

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

  if (state.view === "watchroom") {
    bar.innerHTML = `
      <div class="toolbar-left">
        <h2 class="toolbar-title">${tr("appWatchroom")}</h2>
        <span class="toolbar-sub num">${state.lang === "zh" ? "6 在岗" : "6 on duty"}</span>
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
            ? "已回放 3 级链式协同：磁盘巡检 -> 故障分析 -> 值班汇总"
            : "Replayed 3-Bot chain: Disk Watch -> Incident Analyst -> Ops Digest",
        );
      }
    });
    return;
  }

  if (state.view === "learning") {
    bar.innerHTML = `
      <div class="toolbar-left">
        <h2 class="toolbar-title">${tr("appLearning")}</h2>
        <span class="toolbar-sub">${state.lang === "zh" ? "近 30 天运行分析与 Skill 分发" : "30-day stats & Skill distribution"}</span>
      </div>
      <div class="toolbar-actions"></div>`;
    return;
  }

  const bot = getBot();
  const run = getCurrentRun(bot);
  bar.innerHTML = `
    <div class="toolbar-left">
      <span class="bot-avatar">${renderAvatarSvg(bot.avatar)}</span>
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

  document.getElementById("btn-sched-info")?.addEventListener("click", () => {
    showToast(state.lang === "zh" ? `当前调度：${bot.schedule.zh}（北京时间）` : `Schedule: ${bot.schedule.en} (UTC+8)`);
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

  const e1Class = state.chainPhase === "relay1" ? "is-relaying" : state.chainPhase === "done" ? "is-done" : "";
  const e2Class = state.chainPhase === "relay2" ? "is-relaying" : state.chainPhase === "done" ? "is-done" : "";
  const e1Label =
    state.chainPhase === "relay1"
      ? (state.lang === "zh" ? "⚡ 传递信号" : "⚡ Relaying")
      : (WHEN_LABELS[analyst.when]?.[state.lang] ?? analyst.when);
  const e2Label =
    state.chainPhase === "relay2"
      ? (state.lang === "zh" ? "⚡ 传递信号" : "⚡ Relaying")
      : (WHEN_LABELS[digest.when]?.[state.lang] ?? digest.when);

  const whenOptions = Object.entries(WHEN_LABELS)
    .map(
      ([val, lbl]) =>
        `<option value="${val}" ${analyst.when === val ? "selected" : ""}>${state.lang === "zh" ? `联动条件：${lbl.zh}` : `Trigger: ${lbl.en}`}</option>`,
    )
    .join("");

  return `
    <section class="chain-stage ${state.isRunningChain ? "is-live" : ""}">
      <div class="chain-stage-head">
        <span class="chain-stage-title">${state.lang === "zh" ? "协作链路 · 3 个 Bot 编排" : "Chain orchestration · 3 Bots"}</span>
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
          <svg class="chain-edge-line" viewBox="0 0 80 14" aria-hidden="true">
            <path class="conduit-track" d="M 2 7 L 72 7" />
            <polygon points="70,3 78,7 70,11" fill="currentColor" opacity="0.6" />
          </svg>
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
          <svg class="chain-edge-line" viewBox="0 0 80 14" aria-hidden="true">
            <path class="conduit-track" d="M 2 7 L 72 7" />
            <polygon points="70,3 78,7 70,11" fill="currentColor" opacity="0.6" />
          </svg>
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
  rows.sort((a, b) => b.run.numId - a.run.numId);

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

function renderLearningBody() {
  const body = document.getElementById("app-body");
  const tabsHtml = `
    <div class="inbox-filter-row">
      <div class="inbox-tabs">
        <button type="button" class="inbox-tab ${state.learningTab === "stats" ? "is-active" : ""}" data-learn-tab="stats">
          ${state.lang === "zh" ? "任务分析" : "Run stats"}
        </button>
        <button type="button" class="inbox-tab ${state.learningTab === "skills" ? "is-active" : ""}" data-learn-tab="skills">
          ${state.lang === "zh" ? "我的 Skills 1" : "My Skills 1"}
        </button>
      </div>
      <span class="toolbar-sub">${state.lang === "zh" ? "近 30 天 · 满足 ≥5 次且成功率 ≥80% 推荐提炼" : "Last 30d · ≥5 runs & ≥80% pass rate"}</span>
    </div>`;

  if (state.learningTab === "skills") {
    body.innerHTML = `
      ${tabsHtml}
      <div class="skill-panel">
        <div class="skill-panel-head">
          <strong>nginx-disk-triage · v2</strong>
          <span class="toolbar-sub">${state.lang === "zh" ? "来源：故障分析" : "Source: Incident Analyst"}</span>
        </div>
        <p class="watchroom-caption">${state.lang === "zh" ? "遇到磁盘 85%+ 告警时只读定位大日志并给出安全轮转建议。" : "Inspects /var/log spikes read-only when disk_pct exceeds 85% and suggests safe rotation."}</p>
        <div class="skill-dist-row">
          <div>
            <div>${state.lang === "zh" ? "通用 Agent 目录（Codex / Gemini / Pi）" : "Shared Agents (~/.agents/skills)"}</div>
            <div class="toolbar-sub">${state.skillTargets.agents ? (state.lang === "zh" ? "已分发" : "Linked") : (state.lang === "zh" ? "未分发" : "Not linked")}</div>
          </div>
          <button type="button" class="app-btn" data-toggle-dist="agents">
            ${state.skillTargets.agents ? (state.lang === "zh" ? "取消分发" : "Unlink") : (state.lang === "zh" ? "分发" : "Link")}
          </button>
        </div>
        <div class="skill-dist-row">
          <div>
            <div>${state.lang === "zh" ? "Claude Code 目录" : "Claude Code (~/.claude/skills)"}</div>
            <div class="toolbar-sub">${state.skillTargets.claude ? (state.lang === "zh" ? "已分发" : "Linked") : (state.lang === "zh" ? "未分发" : "Not linked")}</div>
          </div>
          <button type="button" class="app-btn" data-toggle-dist="claude">
            ${state.skillTargets.claude ? (state.lang === "zh" ? "取消分发" : "Unlink") : (state.lang === "zh" ? "分发" : "Link")}
          </button>
        </div>
      </div>`;

    body.querySelectorAll("[data-toggle-dist]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const key = btn.dataset.toggleDist;
        state.skillTargets[key] = !state.skillTargets[key];
        renderLearningBody();
      });
    });
  } else {
    body.innerHTML = `
      ${tabsHtml}
      <table class="learn-table">
        <thead>
          <tr>
            <th>Bot</th>
            <th>${state.lang === "zh" ? "执行" : "Runs"}</th>
            <th>${state.lang === "zh" ? "成功率" : "Success"}</th>
            <th>${state.lang === "zh" ? "平均耗时" : "Avg"}</th>
            <th>${state.lang === "zh" ? "学习状态" : "Status"}</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          ${LEARNING_STATS.map(
            (row) => `
            <tr>
              <td>
                <div class="learn-bot-cell">
                  <span class="bot-avatar">${renderAvatarSvg(getBot(row.id).avatar)}</span>
                  <span>${escapeHtml(row.name[state.lang])}</span>
                </div>
              </td>
              <td>${escapeHtml(state.lang === "zh" ? row.runs : row.runsEn)}</td>
              <td>${escapeHtml(row.rate)}</td>
              <td>${escapeHtml(row.avg)}</td>
              <td class="${row.ready ? "learn-status-ready" : ""}">${escapeHtml(row.status[state.lang])}</td>
              <td style="text-align:right">
                <button type="button" class="app-btn ${row.ready ? "app-btn-primary" : ""}" data-learn-bot="${row.id}">
                  ${state.lang === "zh" ? "开始学习" : "Learn"}
                </button>
              </td>
            </tr>`,
          ).join("")}
        </tbody>
      </table>`;

    body.querySelectorAll("[data-learn-bot]").forEach((btn) => {
      btn.addEventListener("click", () => openSkillDraftOverlay(btn.dataset.learnBot));
    });
  }

  body.querySelectorAll("[data-learn-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.learningTab = btn.dataset.learnTab;
      renderLearningBody();
    });
  });
}

function renderWatchroomBody() {
  const imgSrc = state.appTheme === "light" ? "assets/office-light.webp" : "assets/office-dark.webp";
  const actorsHtml = state.bots
    .map((bot) => {
      const latest = bot.runs[0];
      const cls = latest.status === "alert" ? "is-alert" : state.relayActive && ["incident-analyst", "ops-digest"].includes(bot.id) ? "is-running" : "";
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
                <path class="relay-arc" d="M 40 56 Q 50 47 60 56" vector-effect="non-scaling-stroke" />
                <path class="relay-arc" d="M 60 56 Q 68.5 47 77 56" vector-effect="non-scaling-stroke" />
              </svg>`
            : ""
        }
        ${actorsHtml}
      </div>
      <span class="watchroom-caption">${tr("watchroomHint")}</span>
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

  state.isRunningChain = true;
  state.selectedBotId = "disk-watch";
  state.chainPhase = "step1";
  renderApp();

  setTimeout(() => {
    state.chainPhase = "relay1";
    showToast(state.lang === "zh" ? "⚡ 「磁盘巡检」->「故障分析」：连续命中阈值" : "⚡ Disk Watch -> Incident Analyst: threshold breached");
    renderApp();
  }, 550);

  setTimeout(() => {
    state.selectedBotId = "incident-analyst";
    state.chainPhase = "step2";
    renderApp();
  }, 1150);

  setTimeout(() => {
    state.chainPhase = "relay2";
    showToast(state.lang === "zh" ? "⚡ 「故障分析」->「值班汇总」：交付根因摘要" : "⚡ Incident Analyst -> Ops Digest: handing off summary");
    renderApp();
  }, 1750);

  setTimeout(() => {
    state.selectedBotId = "ops-digest";
    state.chainPhase = "step3";
    renderApp();
  }, 2250);

  setTimeout(() => {
    state.isRunningChain = false;
    state.chainPhase = "done";
    state.relayActive = true;
    showToast(state.lang === "zh" ? "✓ 3 级链式协同完成，结果已推送飞书" : "✓ 3-Bot chain completed and delivered to Feishu");
    renderApp();
  }, 2800);
}

function openSkillDraftOverlay(botId) {
  const bot = getBot(botId);
  const overlay = document.getElementById("app-overlay");
  overlay.hidden = false;
  overlay.innerHTML = `
    <div class="overlay-card" role="dialog" aria-modal="true" aria-label="Skill draft">
      <div class="overlay-head">
        <h3>${state.lang === "zh" ? `从「${bot.name.zh}」提炼 SKILL.md` : `Draft SKILL.md from ${bot.name.en}`}</h3>
        <button type="button" class="app-btn" id="btn-close-overlay">${tr("close")}</button>
      </div>
      <div class="diff-box"># ${escapeHtml(bot.id)}-workflow

## 适用条件
- 自动汇总最近一次运行指标、异常日志与上游状态。

## 稳定步骤
1. 读取结构化运行记录并核对指标变化。
2. 输出可执行结论与下一步建议。</div>
      <button type="button" class="app-btn app-btn-primary" id="btn-save-skill">
        ${state.lang === "zh" ? "保存并切换到「我的 Skills」" : "Save and view My Skills"}
      </button>
    </div>`;

  document.getElementById("btn-close-overlay")?.addEventListener("click", closeOverlay);
  document.getElementById("btn-save-skill")?.addEventListener("click", () => {
    closeOverlay();
    state.learningTab = "skills";
    renderLearningBody();
    showToast(state.lang === "zh" ? "已保存 Skill 并可在我的 Skills 中分发到本机 CLI" : "Skill saved. Link it to local CLI directories below.");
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
    showToast(state.lang === "zh" ? "北京时间（UTC+8）按计划自动调度中" : "Scheduler active (UTC+8)");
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
  else if (state.view === "watchroom") renderWatchroomBody();
  else if (state.view === "learning") renderLearningBody();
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

  document.getElementById("nav-watchroom")?.addEventListener("click", () => {
    state.view = "watchroom";
    state.dockLayout = "";
    renderApp();
  });

  document.getElementById("nav-learning")?.addEventListener("click", () => {
    state.view = "learning";
    state.dockLayout = "";
    renderApp();
  });

  document.getElementById("nav-settings")?.addEventListener("click", openSettingsOverlay);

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
