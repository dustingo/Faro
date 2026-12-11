export type UiLanguage = "zh-CN" | "en-US";

const STORAGE_KEY = "faro_language";

type Message = { zh: string; en: string };

/**
 * Translation is deliberately render-time and key based.  The renderer calls
 * `t` for each piece of static chrome; user names, IDs, URLs, reports, and
 * generated output are never passed through this table.
 */
const MESSAGES: Record<string, Message> = {
  // Navigation and global chrome
  "Faro": { zh: "Faro", en: "Faro" },
  "Bots": { zh: "Bot 列表", en: "Bots" },
  "更多功能": { zh: "更多功能", en: "More" },
  "全局搜索": { zh: "全局搜索", en: "Search" },
  "Search": { zh: "全局搜索", en: "Search" },
  "待关注": { zh: "待关注", en: "Attention" },
  "Needs you": { zh: "待关注", en: "Attention" },
  "定时计划": { zh: "定时计划", en: "Schedules" },
  "Automations": { zh: "定时计划", en: "Schedules" },
  "工具与能力": { zh: "工具与能力", en: "Tools & Skills" },
  "工具 · MCP · Skill": { zh: "工具 · MCP · Skill", en: "Tools · MCP · Skills" },
  "工具注册表": { zh: "工具注册表", en: "Tool registry" },
  "全局设置": { zh: "全局设置", en: "Settings" },
  "报告目录": { zh: "报告目录", en: "Reports" },
  "切换深色或浅色主题": { zh: "切换深色或浅色主题", en: "Toggle theme" },
  "新建 Bot": { zh: "新建 Bot", en: "New Bot" },
  "编辑配置": { zh: "编辑配置", en: "Edit configuration" },
  "立即运行": { zh: "立即运行", en: "Run now" },
  "停止运行": { zh: "停止运行", en: "Stop" },
  "正在停止…": { zh: "正在停止…", en: "Stopping…" },
  "任务已停止": { zh: "任务已停止", en: "Run stopped" },
  "运行中": { zh: "运行中", en: "Running" },
  "启用 Bot": { zh: "启用 Bot", en: "Enable Bot" },
  "手动运行": { zh: "手动运行", en: "Manual run" },
  "定时触发": { zh: "定时触发", en: "Scheduled" },
  "定时": { zh: "定时", en: "Scheduled" },
  "手动": { zh: "手动", en: "Manual" },
  "每天": { zh: "每天", en: "Every day" },
  "工作日": { zh: "工作日", en: "Weekdays" },
  "已暂停": { zh: "已暂停", en: "Paused" },
  "已启用": { zh: "已启用", en: "Enabled" },
  "正在执行...": { zh: "正在执行...", en: "Running..." },
  "正在执行": { zh: "正在执行", en: "Running" },
  "等待执行输出…": { zh: "等待执行输出…", en: "Waiting for execution output…" },
  "采集数据": { zh: "采集数据", en: "Collect" },
  "分析变化": { zh: "分析变化", en: "Analyze" },
  "生成结果": { zh: "生成结果", en: "Deliver" },
  "待配置": { zh: "待配置", en: "Needs setup" },
  "历史记录": { zh: "历史记录", en: "History" },
  "定时执行": { zh: "定时执行", en: "Scheduled run" },
  "手动执行": { zh: "手动执行", en: "Manual run" },
  "其他观察结论": { zh: "其他观察结论", en: "Other observations" },
  "汇集全部 Bot 需要处理的高危漏洞、异常状态与故障。": { zh: "汇集全部 Bot 需要处理的高危漏洞、异常状态与故障。", en: "Critical vulnerabilities, anomalies, and failures across all Bots." },
  "搜索 Bot 名称、CVE 编号或标题...": { zh: "搜索 Bot 名称、CVE 编号或标题...", en: "Search Bots, CVEs, or titles..." },
  "匹配的 Bots": { zh: "匹配的 Bots", en: "Matching Bots" },
  "最新运行结果": { zh: "最新运行结果", en: "Latest findings" },
  "编辑计划": { zh: "编辑计划", en: "Edit schedule" },
  "未选择 Bot": { zh: "未选择 Bot", en: "No Bot selected" },
  "下次": { zh: "下次", en: "Next" },
  "已完成": { zh: "已完成", en: "Completed" },
  "运行失败": { zh: "运行失败", en: "Failed" },

  // Bot creation and editing
  "任务类型": { zh: "任务类型", en: "Task type" },
  "AI 任务": { zh: "AI 任务", en: "AI task" },
  "脚本任务": { zh: "脚本任务", en: "Script task" },
  "其他模板": { zh: "其他模板", en: "Other template" },
  "名称": { zh: "名称", en: "Name" },
  "职责说明": { zh: "职责说明", en: "Description" },
  "任务指令": { zh: "任务指令", en: "Task instruction" },
  "运行方式": { zh: "运行方式", en: "Run mode" },
  "每天定时": { zh: "每天定时", en: "Daily schedule" },
  "创建 Bot": { zh: "创建 Bot", en: "Create Bot" },
  "正在创建…": { zh: "正在创建…", en: "Creating…" },
  "取消": { zh: "取消", en: "Cancel" },
  "保存": { zh: "保存", en: "Save" },
  "保存修改": { zh: "保存修改", en: "Save changes" },
  "保存配置": { zh: "保存配置", en: "Save configuration" },
  "保存全局设置": { zh: "保存全局设置", en: "Save settings" },
  "编辑 Bot": { zh: "编辑 Bot", en: "Edit Bot" },
  "高级设置": { zh: "高级设置", en: "Advanced settings" },
  "头像": { zh: "头像", en: "Avatar" },
  "健康": { zh: "健康", en: "Health" },
  "通知投递渠道": { zh: "通知投递渠道", en: "Delivery channels" },
  "Webhook 设置": { zh: "Webhook 设置", en: "Webhook settings" },
  "提示词": { zh: "提示词", en: "Prompt" },
  "模型": { zh: "模型", en: "Model" },
  "模型连接": { zh: "模型连接", en: "Model connection" },
  "工具": { zh: "工具", en: "Tools" },
  "数据源": { zh: "数据源", en: "Sources" },
  "添加数据源": { zh: "添加数据源", en: "Add source" },
  "可用工具": { zh: "可用工具", en: "Available tools" },
  "管理": { zh: "管理", en: "Manage" },
  "关闭": { zh: "关闭", en: "Close" },
  "删除": { zh: "删除", en: "Delete" },
  "编辑": { zh: "编辑", en: "Edit" },
  "运行历史": { zh: "运行历史", en: "Run history" },
  "最近一次结果": { zh: "最近一次结果", en: "Latest result" },
  "历史结果": { zh: "历史结果", en: "Historical result" },
  "查看执行详情": { zh: "查看执行详情", en: "View execution details" },
  "用 AI 探索": { zh: "用 AI 探索", en: "Explore with AI" },
  "AI 探索终端": { zh: "AI 探索终端", en: "AI Terminal" },
  "重新启动": { zh: "重新启动", en: "Restart" },
  "展开终端": { zh: "展开终端", en: "Expand" },
  "收起终端": { zh: "收起终端", en: "Restore" },
  "已退出": { zh: "已退出", en: "Exited" },
  "正在启动…": { zh: "正在启动…", en: "Starting…" },
  "已衔接原会话": { zh: "已衔接原会话", en: "Session resumed" },
  "已载入上下文": { zh: "已载入上下文", en: "Context loaded" },

  // Workspace states and operations
  "正在初始化工作台...": { zh: "正在初始化工作台...", en: "Initializing workspace..." },
  "点击左上角 + 新建第一个 Bot。": { zh: "点击左上角 + 新建第一个 Bot。", en: "Click + in the upper-left corner to create your first Bot." },
  "点击右上角 + 创建 Bot": { zh: "点击右上角 + 创建 Bot", en: "Click + in the upper-right corner to create a Bot" },
  "工作台已就绪": { zh: "工作台已就绪", en: "Workspace ready" },
  "这个 Bot 正在等待第一条信号": { zh: "这个 Bot 正在等待第一条信号", en: "This Bot is waiting for its first signal" },
  "等待第一次运行": { zh: "等待第一次运行", en: "Waiting for the first run" },
  "等待数据源接入": { zh: "等待数据源接入", en: "Waiting for a source" },
  "Bot 当前已暂停": { zh: "Bot 当前已暂停", en: "Bot is paused" },
  "Faro 正在等待可验证的信号": { zh: "Faro 正在等待可验证的信号", en: "Faro is waiting for a verifiable signal" },
  "重新探测": { zh: "重新探测", en: "Detect again" },
  "本机 CLI": { zh: "本机 CLI", en: "Local CLI" },
  "先选择 CLI": { zh: "先选择 CLI", en: "Select a CLI first" },
  "选择本机 CLI": { zh: "选择本机 CLI", en: "Select local CLI" },
  "CLI 默认模型": { zh: "CLI 默认模型", en: "CLI default model" },
  "正在检测本机 CLI…": { zh: "正在检测本机 CLI…", en: "Detecting local CLIs…" },
  "发送时会将本次运行的输出片段和问题交给所选模型。": { zh: "发送时会将本次运行的输出片段和问题交给所选模型。", en: "The selected model will receive the question and an excerpt of this run." },
  "未发现可用 CLI。": { zh: "未发现可用 CLI。", en: "No usable CLI found." },
  "没有可用的模型": { zh: "没有可用的模型", en: "No model available" },
  "加载中...": { zh: "加载中...", en: "Loading..." },
  "工作台共享出口代理与 SSRF 安全边界，具体业务参数配置在各 Bot 的 Connectors 与 Files 中。": { zh: "工作台共享出口代理与 SSRF 安全边界，具体业务参数配置在各 Bot 的 Connectors 与 Files 中。", en: "The workspace shares an egress proxy and SSRF boundary; configure business parameters in each Bot's connectors and files." },

  // Timeline and result labels
  "本地窗口预览": { zh: "本地窗口预览", en: "Local window preview" },
  "执行详情": { zh: "执行详情", en: "Execution details" },
  "执行完成": { zh: "执行完成", en: "Completed" },
  "执行中": { zh: "执行中", en: "In progress" },
  "执行失败": { zh: "执行失败", en: "Failed" },
  "成功": { zh: "成功", en: "Success" },
  "部分完成": { zh: "部分完成", en: "Partially complete" },
  "已跳过": { zh: "已跳过", en: "Skipped" },
  "失败": { zh: "失败", en: "Failed" },
  "标准输出": { zh: "标准输出", en: "Standard output" },
  "错误输出": { zh: "错误输出", en: "Error output" },
  "输出已截断": { zh: "输出已截断", en: "Output truncated" },
  "这次运行没有输出。": { zh: "这次运行没有输出。", en: "This run produced no output." },
  "无更多执行详情": { zh: "无更多执行详情", en: "No more execution details" },
  "当前窗口内暂无重点高危漏洞。": { zh: "当前窗口内暂无重点高危漏洞。", en: "No priority high-risk vulnerabilities in this window." },
  "窗口内暂无命中文章。": { zh: "窗口内暂无命中文章。", en: "No matching articles in this window." },
  "当前所有 Bot 运行平稳，暂无待处理告警。": { zh: "当前所有 Bot 运行平稳，暂无待处理告警。", en: "All Bots are running normally; there are no alerts to handle." },
  "暂无需要关注的结论。": { zh: "暂无需要关注的结论。", en: "No findings need attention." },
  "摘要": { zh: "摘要", en: "Summary" },
  "链接": { zh: "链接", en: "Link" },
  "阅读原文": { zh: "阅读原文", en: "Read original" },
  "正常": { zh: "正常", en: "OK" },
  "异常": { zh: "异常", en: "Issue" },
  "状态码": { zh: "状态码", en: "Status code" },
  "延迟": { zh: "延迟", en: "Latency" },
  "详情": { zh: "详情", en: "Details" },
  "错误": { zh: "错误", en: "Error" },
  "提示": { zh: "提示", en: "Info" },
  "空": { zh: "空", en: "empty" },
  "已抓取": { zh: "已抓取", en: "Fetched" },

  // Tools, schedules, sources, and settings
  "新建计划": { zh: "新建计划", en: "New schedule" },
  "暂无定时计划，点击右上角「新建计划」创建。": { zh: "暂无定时计划，点击右上角「新建计划」创建。", en: "No schedules yet. Click New schedule above to create one." },
  "查看、编辑和执行定时计划。": { zh: "查看、编辑和执行定时计划。", en: "View, edit, and run scheduled plans." },
  "运行时间": { zh: "运行时间", en: "Run time" },
  "编辑定时计划": { zh: "编辑定时计划", en: "Edit schedule" },
  "新建定时计划": { zh: "新建定时计划", en: "New schedule" },
  "时间（北京时间 UTC+8）": { zh: "时间（北京时间 UTC+8）", en: "Time (China Standard Time, UTC+8)" },
  "时间（北京时间）": { zh: "时间（北京时间）", en: "Time (China Standard Time)" },
  "重复星期": { zh: "重复星期", en: "Repeat on" },
  "目标 Bots（支持多选）": { zh: "目标 Bots（支持多选）", en: "Target Bots (multi-select)" },
  "启用定时": { zh: "启用定时", en: "Enable schedule" },
  "保存计划": { zh: "保存计划", en: "Save schedule" },
  "没有注册任何能力。": { zh: "没有注册任何能力。", en: "No capabilities registered." },
  "CLI 命令": { zh: "CLI 命令", en: "CLI command" },
  "MCP Server": { zh: "MCP Server", en: "MCP server" },
  "Skill 目录": { zh: "Skill 目录", en: "Skill directory" },
  "再注册一个": { zh: "再注册一个", en: "Register another" },
  "注册": { zh: "注册", en: "Register" },
  "说明": { zh: "说明", en: "Description" },
  "允许 Bot 执行": { zh: "允许 Bot 执行", en: "Allow Bot execution" },
  "高级设置 · 环境变量": { zh: "高级设置 · 环境变量", en: "Advanced settings · environment variables" },
  "保存并试运行": { zh: "保存并试运行", en: "Save and test" },
  "试运行": { zh: "试运行", en: "Test run" },
  "保存工具失败": { zh: "保存工具失败", en: "Failed to save tool" },
  "工具能做什么": { zh: "工具能做什么", en: "What this tool does" },
  "独占": { zh: "独占", en: "Exclusive" },
  "共享": { zh: "共享", en: "Shared" },
  "未授权执行": { zh: "未授权执行", en: "Execution not authorized" },
  "已停用": { zh: "已停用", en: "Disabled" },
  "被引用": { zh: "被引用", en: "Referenced by" },
  "已被独占": { zh: "已被独占", en: "Owned by" },
  "未授权": { zh: "未授权", en: "Unauthorized" },
  "判定规则": { zh: "判定规则", en: "Judgement rules" },
  "规则": { zh: "规则", en: "Rule" },
  "指标": { zh: "指标", en: "Metric" },
  "运算": { zh: "运算", en: "Operator" },
  "阈值": { zh: "阈值", en: "Threshold" },
  "级别": { zh: "级别", en: "Severity" },
  "连续": { zh: "连续", en: "Consecutive" },
  "连续窗口数": { zh: "连续窗口数", en: "Consecutive windows" },
  "聚合方式": { zh: "聚合方式", en: "Aggregation" },
  "基线对比": { zh: "基线对比", en: "Baseline" },
  "绝对阈值": { zh: "绝对阈值", en: "Absolute threshold" },
  "对比上次运行": { zh: "对比上次运行", en: "Compare with previous run" },
  "对比上周同期": { zh: "对比上周同期", en: "Compare with same time last week" },
  "低置信升级阈值": { zh: "低置信升级阈值", en: "Low-confidence escalation threshold" },
  "投递规则": { zh: "投递规则", en: "Delivery rules" },
  "最低级别": { zh: "最低级别", en: "Minimum severity" },
  "需要关注": { zh: "需要关注", en: "Needs attention" },
  "其余": { zh: "其余", en: "Other" },
  "模型裁决": { zh: "模型裁决", en: "Model decision" },
  "规则判定": { zh: "规则判定", en: "Rule decision" },
  "全局设置已保存": { zh: "全局设置已保存", en: "Settings saved" },
  "添加连接": { zh: "添加连接", en: "Add connection" },
  "添加提示词": { zh: "添加提示词", en: "Add prompt" },
  "删除这套提示词": { zh: "删除这套提示词", en: "Delete prompt" },
  "删除这条连接": { zh: "删除这条连接", en: "Delete connection" },
  "默认连接（Bot 未指定时使用）": { zh: "默认连接（Bot 未指定时使用）", en: "Default connection (used when a Bot has none)" },
  "不设置": { zh: "不设置", en: "Not set" },
  "默认": { zh: "默认", en: "Default" },

  // Source fields and form language
  "回溯小时数": { zh: "回溯小时数", en: "Lookback hours" },
  "包含未交叉印证的高危漏洞": { zh: "包含未交叉印证的高危漏洞", en: "Include high-risk vulnerabilities without corroboration" },
  "包含首次回填": { zh: "包含首次回填", en: "Include initial backfill" },
  "订阅地址（每行一个）": { zh: "订阅地址（每行一个）", en: "Feed URLs (one per line)" },
  "过滤关键词（每行一个）": { zh: "过滤关键词（每行一个）", en: "Filter keywords (one per line)" },
  "最多条目": { zh: "最多条目", en: "Maximum items" },
  "简报任务指令": { zh: "简报任务指令", en: "Briefing instruction" },
  "参考网页（每行一个）": { zh: "参考网页（每行一个）", en: "Reference pages (one per line)" },
  "单页最大字符数": { zh: "单页最大字符数", en: "Maximum characters per page" },
  "目标名称": { zh: "目标名称", en: "Target name" },
  "预期 HTTP 状态码": { zh: "预期 HTTP 状态码", en: "Expected HTTP status code" },
  "响应正文需要包含的关键词": { zh: "响应正文需要包含的关键词", en: "Keyword required in response body" },
  "请求超时秒数（留空用全局设置）": { zh: "请求超时秒数（留空用全局设置）", en: "Request timeout (leave blank for global setting)" },
  "某一步失败后停止": { zh: "某一步失败后停止", en: "Stop after a step fails" },
  "每步最大输出字符数": { zh: "每步最大输出字符数", en: "Maximum output characters per step" },
  "Agent 任务指令": { zh: "Agent 任务指令", en: "Agent task instruction" },
  "执行超时秒数": { zh: "执行超时秒数", en: "Execution timeout (seconds)" },
  "最大轮数": { zh: "最大轮数", en: "Maximum turns" },
  "允许使用的已绑定工具 ID（每行一个）": { zh: "允许使用的已绑定工具 ID（每行一个）", en: "Allowed bound tool IDs (one per line)" },
  "命令或可执行脚本": { zh: "命令或可执行脚本", en: "Command or executable script" },
  "参数（可选，每行一个）": { zh: "参数（可选，每行一个）", en: "Arguments (optional, one per line)" },
  "执行选项": { zh: "执行选项", en: "Execution options" },
  "全局启用此来源": { zh: "全局启用此来源", en: "Enable this source globally" },
  "没有已注册的 CLI 工具。": { zh: "没有已注册的 CLI 工具。", en: "No CLI tools are registered." },
  "添加执行步骤": { zh: "添加执行步骤", en: "Add execution step" },
  "选择已注册的工具": { zh: "选择已注册的工具", en: "Select a registered tool" },
  "追加参数（每行一个）": { zh: "追加参数（每行一个）", en: "Additional arguments (one per line)" },
  "超时秒数（留空用工具设置）": { zh: "超时秒数（留空用工具设置）", en: "Timeout (leave blank for tool setting)" },
  "允许非零退出码": { zh: "允许非零退出码", en: "Allow non-zero exit code" },
  "删除第": { zh: "删除第", en: "Delete step" },
  "参数需要是 JSON 对象": { zh: "参数需要是 JSON 对象", en: "Parameters must be a JSON object" },

  // Miscellaneous fixed labels
  "查看说明": { zh: "查看说明", en: "View explanation" },
  "名称不能为空": { zh: "名称不能为空", en: "Name cannot be empty" },
  "添加": { zh: "添加", en: "Add" },
  "启用": { zh: "启用", en: "Enable" },
  "取消新增": { zh: "取消新增", en: "Cancel adding" },
  "新增 RSS 源": { zh: "新增 RSS 源", en: "Add RSS source" },
  "导入 AVD": { zh: "导入 AVD", en: "Import AVD" },
  "导入外部 / 阿里云 AVD JSON": { zh: "导入外部 / 阿里云 AVD JSON", en: "Import external / Alibaba Cloud AVD JSON" },
  "目标信源 ID": { zh: "目标信源 ID", en: "Target source ID" },
  "粘贴 JSON 数组或对象": { zh: "粘贴 JSON 数组或对象", en: "Paste a JSON array or object" },
  "导入入库": { zh: "导入入库", en: "Import" },
  "确认": { zh: "确认", en: "Confirm" },

  // Keep-awake, memory, and multi-bot collaboration
  "后台保活与锁屏值守": { zh: "后台保活与锁屏值守", en: "Background Keep-Awake & Screen Lock" },
  "任务运行期间阻止系统休眠": { zh: "任务运行期间阻止系统休眠", en: "Keep system awake while Bots run" },
  "开启后仍允许锁屏和关闭显示器，仅防止长任务因系统空闲休眠中断。": {
    zh: "开启后仍允许锁屏和关闭显示器，仅防止长任务因系统空闲休眠中断。",
    en: "Still allows screen lock and display sleep; only prevents idle system sleep during active runs.",
  },
  "锁屏值守模式（仅接通电源时）": { zh: "锁屏值守模式（仅接通电源时）", en: "Watch mode while on AC power" },
  "只要存在启用的定时计划且正在充电，锁屏后也保持调度活跃。合盖拔电深度休眠仍受硬件限制。": {
    zh: "只要存在启用的定时计划且正在充电，锁屏后也保持调度活跃。合盖拔电深度休眠仍受硬件限制。",
    en: "Keeps scheduler awake across screen lock while plugged in and schedules are enabled.",
  },
  "唤醒后漏跑补执行窗口（小时，0=不补跑）": { zh: "唤醒后漏跑补执行窗口（小时，0=不补跑）", en: "Missed-schedule catch-up window (hours, 0 = off)" },
  "协同": { zh: "协同", en: "Chained" },
  "协作链路": { zh: "协作链路", en: "Collaboration Chain" },
  "协作联动（上游触发）": { zh: "协作联动（上游触发）", en: "Chained Trigger (Upstream)" },
  "由上游 Bot 完成后自动触发": { zh: "由上游 Bot 完成后自动触发", en: "Auto-trigger after upstream Bot completes" },
  "上游 Bot": { zh: "上游 Bot", en: "Upstream Bot" },
  "触发条件": { zh: "触发条件", en: "Trigger condition" },
  "有异常或需关注时（推荐）": { zh: "有异常或需关注时（推荐）", en: "On attention / failure (recommended)" },
  "有新发现或状态变动时": { zh: "有新发现或状态变动时", en: "On findings or delta" },
  "仅上游失败或部分异常时": { zh: "仅上游失败或部分异常时", en: "Only on upstream failure" },
  "上游每次完成后": { zh: "上游每次完成后", en: "Always after upstream finishes" },
  "跨次记忆与增量对比": { zh: "跨次记忆与增量对比", en: "Cross-Run Memory & Incremental Diff" },
  "启用跨次记忆与增量对比": { zh: "启用跨次记忆与增量对比", en: "Enable cross-run memory & diff" },
  "无新增变化时静默通知": { zh: "无新增变化时静默通知", en: "Quiet notifications when unchanged" },
  "清空记忆": { zh: "清空记忆", en: "Clear memory" },
  "有新增变化": { zh: "有新增变化", en: "Changed" },
  "无变化静默": { zh: "无变化静默", en: "Unchanged · Quiet" },
  "待命": { zh: "待命", en: "Ready" },
  "传递信号": { zh: "传递信号", en: "Relaying" },
  "接收协同": { zh: "接收协同", en: "Receiving" },
  "已协同完成": { zh: "已协同完成", en: "Synced" },
  "跳过": { zh: "跳过", en: "Skipped" },
  "回放协作": { zh: "回放协作", en: "Replay" },
  "正在回放…": { zh: "正在回放…", en: "Replaying…" },
};

let activeLanguage: UiLanguage = "zh-CN";

export function getLanguage(): UiLanguage {
  if (typeof window === "undefined") return activeLanguage;
  const value = window.localStorage.getItem(STORAGE_KEY);
  return value === "en-US" ? "en-US" : "zh-CN";
}

export function setLanguage(language: UiLanguage): void {
  activeLanguage = language;
  if (typeof window !== "undefined") {
    window.localStorage.setItem(STORAGE_KEY, language);
    document.documentElement.lang = language;
  }
}

export function toggleLanguage(): UiLanguage {
  const next = getLanguage() === "zh-CN" ? "en-US" : "zh-CN";
  setLanguage(next);
  return next;
}

/** Translate one explicitly selected static message. Never call this on user data. */
export function t(zh: string, en?: string, language: UiLanguage = activeLanguage): string {
  const message = MESSAGES[zh];
  const english = en ?? message?.en ?? zh;
  return language === "en-US" ? english : zh;
}

/** Translate a static message and substitute simple, non-user-data format values. */
export function tf(
  zh: string,
  en: string,
  values: Record<string, string | number> | Array<string | number>,
  language: UiLanguage = activeLanguage,
): string {
  const message = t(zh, en, language);
  return message.replace(/\{(\w+)\}/g, (_, name: string) => {
    const value = Array.isArray(values) ? values[Number(name)] : values[name];
    return String(value ?? `{${name}}`);
  });
}

export function languageLabel(language: UiLanguage): string {
  return language === "zh-CN" ? "English" : "中文";
}
