//! Static UI translations for the native GPUI desktop app.
//! Learning-center-only entries are intentionally omitted.

use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UiLanguage {
    Zh,
    En,
}

impl UiLanguage {
    pub fn as_str(self) -> &'static str {
        match self {
            UiLanguage::Zh => "zh-CN",
            UiLanguage::En => "en-US",
        }
    }

    pub fn from_code(code: &str) -> Self {
        if code == "en-US" {
            UiLanguage::En
        } else {
            UiLanguage::Zh
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            UiLanguage::Zh => UiLanguage::En,
            UiLanguage::En => UiLanguage::Zh,
        }
    }
}

static MESSAGES: LazyLock<HashMap<&'static str, (&'static str, &'static str)>> = LazyLock::new(
    || {
        let mut m = HashMap::with_capacity(256);
        for (zh, pair) in [
    ("Faro", ("Faro", "Faro")),
    ("收件箱", ("收件箱", "Inbox")),
    ("Bots", ("Bot 列表", "Bots")),
    ("更多功能", ("更多功能", "More")),
    ("全局搜索", ("全局搜索", "Search")),
    ("Search", ("全局搜索", "Search")),
    ("待关注", ("待关注", "Attention")),
    ("Needs you", ("待关注", "Attention")),
    ("定时计划", ("定时计划", "Schedules")),
    ("Automations", ("定时计划", "Schedules")),
    ("工具与能力", ("工具与能力", "Tools & Skills")),
    ("工具 · MCP · Skill", ("工具 · MCP · Skill", "Tools · MCP · Skills")),
    ("工具注册表", ("工具注册表", "Tool registry")),
    ("全局设置", ("全局设置", "Settings")),
    ("报告目录", ("报告目录", "Reports")),
    ("切换深色或浅色主题", ("切换深色或浅色主题", "Toggle theme")),
    ("新建 Bot", ("新建 Bot", "New Bot")),
    ("编辑配置", ("编辑配置", "Edit configuration")),
    ("立即运行", ("立即运行", "Run now")),
    ("停止运行", ("停止运行", "Stop")),
    ("正在停止…", ("正在停止…", "Stopping…")),
    ("任务已停止", ("任务已停止", "Run stopped")),
    ("运行中", ("运行中", "Running")),
    ("启用 Bot", ("启用 Bot", "Enable Bot")),
    ("手动运行", ("手动运行", "Manual run")),
    ("定时触发", ("定时触发", "Scheduled")),
    ("定时", ("定时", "Scheduled")),
    ("手动", ("手动", "Manual")),
    ("每天", ("每天", "Every day")),
    ("工作日", ("工作日", "Weekdays")),
    ("已暂停", ("已暂停", "Paused")),
    ("已启用", ("已启用", "Enabled")),
    ("正在执行...", ("正在执行...", "Running...")),
    ("正在执行", ("正在执行", "Running")),
    ("等待执行输出…", ("等待执行输出…", "Waiting for execution output…")),
    ("采集数据", ("采集数据", "Collect")),
    ("分析变化", ("分析变化", "Analyze")),
    ("生成结果", ("生成结果", "Deliver")),
    ("待配置", ("待配置", "Needs setup")),
    ("历史记录", ("历史记录", "History")),
    ("定时执行", ("定时执行", "Scheduled run")),
    ("手动执行", ("手动执行", "Manual run")),
    ("其他观察结论", ("其他观察结论", "Other observations")),
    ("汇集全部 Bot 需要处理的告警、异常状态与故障。", ("汇集全部 Bot 需要处理的告警、异常状态与故障。", "Alerts, anomalies, and failures across all Bots.")),
    ("搜索 Bot 名称或标题...", ("搜索 Bot 名称或标题...", "Search Bots or titles...")),
    ("匹配的 Bots", ("匹配的 Bots", "Matching Bots")),
    ("最新运行结果", ("最新运行结果", "Latest findings")),
    ("编辑计划", ("编辑计划", "Edit schedule")),
    ("未选择 Bot", ("未选择 Bot", "No Bot selected")),
    ("下次", ("下次", "Next")),
    ("已完成", ("已完成", "Completed")),
    ("运行失败", ("运行失败", "Failed")),
    ("任务类型", ("任务类型", "Task type")),
    ("AI 任务", ("AI 任务", "AI task")),
    ("脚本任务", ("脚本任务", "Script task")),
    ("名称", ("名称", "Name")),
    ("职责说明", ("职责说明", "Description")),
    ("任务指令", ("任务指令", "Task instruction")),
    ("运行方式", ("运行方式", "Run mode")),
    ("每天定时", ("每天定时", "Daily schedule")),
    ("创建 Bot", ("创建 Bot", "Create Bot")),
    ("正在创建…", ("正在创建…", "Creating…")),
    ("取消", ("取消", "Cancel")),
    ("保存", ("保存", "Save")),
    ("保存修改", ("保存修改", "Save changes")),
    ("保存配置", ("保存配置", "Save configuration")),
    ("保存全局设置", ("保存全局设置", "Save settings")),
    ("编辑 Bot", ("编辑 Bot", "Edit Bot")),
    ("高级设置", ("高级设置", "Advanced settings")),
    ("头像", ("头像", "Avatar")),
    ("健康", ("健康", "Health")),
    ("通知投递渠道", ("通知投递渠道", "Delivery channels")),
    ("Webhook 设置", ("Webhook 设置", "Webhook settings")),
    ("提示词", ("提示词", "Prompt")),
    ("模型", ("模型", "Model")),
    ("模型连接", ("模型连接", "Model connection")),
    ("工具", ("工具", "Tools")),
    ("数据源", ("数据源", "Sources")),
    ("添加数据源", ("添加数据源", "Add source")),
    ("可用工具", ("可用工具", "Available tools")),
    ("管理", ("管理", "Manage")),
    ("关闭", ("关闭", "Close")),
    ("删除", ("删除", "Delete")),
    ("编辑", ("编辑", "Edit")),
    ("运行历史", ("运行历史", "Run history")),
    ("最近一次结果", ("最近一次结果", "Latest result")),
    ("历史结果", ("历史结果", "Historical result")),
    ("查看执行详情", ("查看执行详情", "View execution details")),
    ("用 AI 探索", ("用 AI 探索", "Explore with AI")),
    ("AI 探索终端", ("AI 探索终端", "AI Terminal")),
    ("重新启动", ("重新启动", "Restart")),
    ("展开终端", ("展开终端", "Expand")),
    ("收起终端", ("收起终端", "Restore")),
    ("已退出", ("已退出", "Exited")),
    ("正在启动…", ("正在启动…", "Starting…")),
    ("已衔接原会话", ("已衔接原会话", "Session resumed")),
    ("已载入上下文", ("已载入上下文", "Context loaded")),
    ("正在初始化工作台...", ("正在初始化工作台...", "Initializing workspace...")),
    ("点击左上角 + 新建第一个 Bot。", ("点击左上角 + 新建第一个 Bot。", "Click + in the upper-left corner to create your first Bot.")),
    ("点击右上角 + 创建 Bot", ("点击右上角 + 创建 Bot", "Click + in the upper-right corner to create a Bot")),
    ("工作台已就绪", ("工作台已就绪", "Workspace ready")),
    ("这个 Bot 正在等待第一条信号", ("这个 Bot 正在等待第一条信号", "This Bot is waiting for its first signal")),
    ("等待第一次运行", ("等待第一次运行", "Waiting for the first run")),
    ("等待数据源接入", ("等待数据源接入", "Waiting for a source")),
    ("Bot 当前已暂停", ("Bot 当前已暂停", "Bot is paused")),
    ("Faro 正在等待可验证的信号", ("Faro 正在等待可验证的信号", "Faro is waiting for a verifiable signal")),
    ("重新探测", ("重新探测", "Detect again")),
    ("本机 CLI", ("本机 CLI", "Local CLI")),
    ("先选择 CLI", ("先选择 CLI", "Select a CLI first")),
    ("选择本机 CLI", ("选择本机 CLI", "Select local CLI")),
    ("CLI 默认模型", ("CLI 默认模型", "CLI default model")),
    ("正在检测本机 CLI…", ("正在检测本机 CLI…", "Detecting local CLIs…")),
    ("发送时会将本次运行的输出片段和问题交给所选模型。", ("发送时会将本次运行的输出片段和问题交给所选模型。", "The selected model will receive the question and an excerpt of this run.")),
    ("未发现可用 CLI。", ("未发现可用 CLI。", "No usable CLI found.")),
    ("没有可用的模型", ("没有可用的模型", "No model available")),
    ("加载中...", ("加载中...", "Loading...")),
    ("工作台共享出口代理与 SSRF 安全边界，具体业务参数配置在各 Bot 的 Connectors 与 Files 中。", ("工作台共享出口代理与 SSRF 安全边界，具体业务参数配置在各 Bot 的 Connectors 与 Files 中。", "The workspace shares an egress proxy and SSRF boundary; configure business parameters in each Bot's connectors and files.")),
    ("本地窗口预览", ("本地窗口预览", "Local window preview")),
    ("执行详情", ("执行详情", "Execution details")),
    ("执行完成", ("执行完成", "Completed")),
    ("执行中", ("执行中", "In progress")),
    ("执行失败", ("执行失败", "Failed")),
    ("成功", ("成功", "Success")),
    ("部分完成", ("部分完成", "Partially complete")),
    ("已跳过", ("已跳过", "Skipped")),
    ("失败", ("失败", "Failed")),
    ("标准输出", ("标准输出", "Standard output")),
    ("错误输出", ("错误输出", "Error output")),
    ("诊断输出 (stderr)", ("诊断输出 (stderr)", "Diagnostic output (stderr)")),
    ("输出已截断", ("输出已截断", "Output truncated")),
    ("这次运行没有输出。", ("这次运行没有输出。", "This run produced no output.")),
    ("无更多执行详情", ("无更多执行详情", "No more execution details")),
    ("当前所有 Bot 运行平稳，暂无待处理告警。", ("当前所有 Bot 运行平稳，暂无待处理告警。", "All Bots are running normally; there are no alerts to handle.")),
    ("暂无需要关注的结论。", ("暂无需要关注的结论。", "No findings need attention.")),
    ("摘要", ("摘要", "Summary")),
    ("链接", ("链接", "Link")),
    ("阅读原文", ("阅读原文", "Read original")),
    ("正常", ("正常", "OK")),
    ("异常", ("异常", "Issue")),
    ("状态码", ("状态码", "Status code")),
    ("延迟", ("延迟", "Latency")),
    ("详情", ("详情", "Details")),
    ("错误", ("错误", "Error")),
    ("提示", ("提示", "Info")),
    ("空", ("空", "empty")),
    ("已抓取", ("已抓取", "Fetched")),
    ("新建计划", ("新建计划", "New schedule")),
    ("暂无定时计划，点击右上角「新建计划」创建。", ("暂无定时计划，点击右上角「新建计划」创建。", "No schedules yet. Click New schedule above to create one.")),
    ("查看、编辑和执行定时计划。", ("查看、编辑和执行定时计划。", "View, edit, and run scheduled plans.")),
    ("运行时间", ("运行时间", "Run time")),
    ("编辑定时计划", ("编辑定时计划", "Edit schedule")),
    ("新建定时计划", ("新建定时计划", "New schedule")),
    ("时间（北京时间 UTC+8）", ("时间（北京时间 UTC+8）", "Time (China Standard Time, UTC+8)")),
    ("时间（北京时间）", ("时间（北京时间）", "Time (China Standard Time)")),
    ("重复星期", ("重复星期", "Repeat on")),
    ("所属 Bot", ("所属 Bot", "Bot")),
    ("启用定时", ("启用定时", "Enable schedule")),
    ("保存计划", ("保存计划", "Save schedule")),
    ("没有注册任何能力。", ("没有注册任何能力。", "No capabilities registered.")),
    ("CLI 命令", ("CLI 命令", "CLI command")),
    ("MCP Server", ("MCP Server", "MCP server")),
    ("Skill 目录", ("Skill 目录", "Skill directory")),
    ("再注册一个", ("再注册一个", "Register another")),
    ("注册", ("注册", "Register")),
    ("说明", ("说明", "Description")),
    ("允许 Bot 执行", ("允许 Bot 执行", "Allow Bot execution")),
    ("高级设置 · 环境变量", ("高级设置 · 环境变量", "Advanced settings · environment variables")),
    ("保存并试运行", ("保存并试运行", "Save and test")),
    ("试运行", ("试运行", "Test run")),
    ("保存工具失败", ("保存工具失败", "Failed to save tool")),
    ("工具能做什么", ("工具能做什么", "What this tool does")),
    ("独占", ("独占", "Exclusive")),
    ("共享", ("共享", "Shared")),
    ("未授权执行", ("未授权执行", "Execution not authorized")),
    ("已停用", ("已停用", "Disabled")),
    ("被引用", ("被引用", "Referenced by")),
    ("已被独占", ("已被独占", "Owned by")),
    ("未授权", ("未授权", "Unauthorized")),
    ("判定规则", ("判定规则", "Judgement rules")),
    ("规则", ("规则", "Rule")),
    ("指标", ("指标", "Metric")),
    ("运算", ("运算", "Operator")),
    ("阈值", ("阈值", "Threshold")),
    ("级别", ("级别", "Severity")),
    ("连续", ("连续", "Consecutive")),
    ("连续窗口数", ("连续窗口数", "Consecutive windows")),
    ("投递规则", ("投递规则", "Delivery rules")),
    ("最低级别", ("最低级别", "Minimum severity")),
    ("需要关注", ("需要关注", "Needs attention")),
    ("其余", ("其余", "Other")),
    ("全局设置已保存", ("全局设置已保存", "Settings saved")),
    ("添加连接", ("添加连接", "Add connection")),
    ("删除这条连接", ("删除这条连接", "Delete connection")),
    ("默认连接（Bot 未指定时使用）", ("默认连接（Bot 未指定时使用）", "Default connection (used when a Bot has none)")),
    ("不设置", ("不设置", "Not set")),
    ("默认", ("默认", "Default")),
    ("目标名称", ("目标名称", "Target name")),
    ("预期 HTTP 状态码", ("预期 HTTP 状态码", "Expected HTTP status code")),
    ("响应正文需要包含的关键词", ("响应正文需要包含的关键词", "Keyword required in response body")),
    ("请求超时秒数（留空用全局设置）", ("请求超时秒数（留空用全局设置）", "Request timeout (leave blank for global setting)")),
    ("某一步失败后停止", ("某一步失败后停止", "Stop after a step fails")),
    ("每步最大输出字符数", ("每步最大输出字符数", "Maximum output characters per step")),
    ("Agent 任务指令", ("Agent 任务指令", "Agent task instruction")),
    ("执行超时秒数", ("执行超时秒数", "Execution timeout (seconds)")),
    ("最大轮数", ("最大轮数", "Maximum turns")),
    ("允许使用的已绑定工具 ID（每行一个）", ("允许使用的已绑定工具 ID（每行一个）", "Allowed bound tool IDs (one per line)")),
    ("命令或可执行脚本", ("命令或可执行脚本", "Command or executable script")),
    ("参数（可选，每行一个）", ("参数（可选，每行一个）", "Arguments (optional, one per line)")),
    ("执行选项", ("执行选项", "Execution options")),
    ("全局启用此来源", ("全局启用此来源", "Enable this source globally")),
    ("没有已注册的 CLI 工具。", ("没有已注册的 CLI 工具。", "No CLI tools are registered.")),
    ("添加执行步骤", ("添加执行步骤", "Add execution step")),
    ("选择已注册的工具", ("选择已注册的工具", "Select a registered tool")),
    ("追加参数（每行一个）", ("追加参数（每行一个）", "Additional arguments (one per line)")),
    ("超时秒数（留空用工具设置）", ("超时秒数（留空用工具设置）", "Timeout (leave blank for tool setting)")),
    ("允许非零退出码", ("允许非零退出码", "Allow non-zero exit code")),
    ("删除第", ("删除第", "Delete step")),
    ("参数需要是 JSON 对象", ("参数需要是 JSON 对象", "Parameters must be a JSON object")),
    ("查看说明", ("查看说明", "View explanation")),
    ("名称不能为空", ("名称不能为空", "Name cannot be empty")),
    ("添加", ("添加", "Add")),
    ("启用", ("启用", "Enable")),
    ("确认", ("确认", "Confirm")),
    ("后台保活与锁屏值守", ("后台保活与锁屏值守", "Background Keep-Awake & Screen Lock")),
    ("任务运行期间阻止系统休眠", ("任务运行期间阻止系统休眠", "Keep system awake while Bots run")),
    ("开启后仍允许锁屏和关闭显示器，仅防止长任务因系统空闲休眠中断。", ("开启后仍允许锁屏和关闭显示器，仅防止长任务因系统空闲休眠中断。", "Still allows screen lock and display sleep; only prevents idle system sleep during active runs.")),
    ("锁屏值守模式（仅接通电源时）", ("锁屏值守模式（仅接通电源时）", "Watch mode while on AC power")),
    ("只要存在启用的定时计划且正在充电，锁屏后也保持调度活跃。合盖拔电深度休眠仍受硬件限制。", ("只要存在启用的定时计划且正在充电，锁屏后也保持调度活跃。合盖拔电深度休眠仍受硬件限制。", "Keeps scheduler awake across screen lock while plugged in and schedules are enabled.")),
    ("唤醒后漏跑补执行窗口（小时，0=不补跑）", ("唤醒后漏跑补执行窗口（小时，0=不补跑）", "Missed-schedule catch-up window (hours, 0 = off)")),
    ("协同", ("协同", "Chained")),
    ("协作链路", ("协作链路", "Collaboration Chain")),
    ("协作联动（上游触发）", ("协作联动（上游触发）", "Chained Trigger (Upstream)")),
    ("由上游 Bot 完成后自动触发", ("由上游 Bot 完成后自动触发", "Auto-trigger after upstream Bot completes")),
    ("上游 Bot", ("上游 Bot", "Upstream Bot")),
    ("触发条件", ("触发条件", "Trigger condition")),
    ("有异常或需关注时（推荐）", ("有异常或需关注时（推荐）", "On attention / failure (recommended)")),
    ("仅上游成功完成时（无报错）", ("仅上游成功完成时（无报错）", "Only when upstream succeeds (no errors)")),
    ("有新发现或状态变动时", ("有新发现或状态变动时", "On findings or delta")),
    ("仅上游失败或部分异常时", ("仅上游失败或部分异常时", "Only on upstream failure")),
    ("上游每次完成后", ("上游每次完成后", "Always after upstream finishes")),
    ("跨次记忆与增量对比", ("跨次记忆与增量对比", "Cross-Run Memory & Incremental Diff")),
    ("启用跨次记忆与增量对比", ("启用跨次记忆与增量对比", "Enable cross-run memory & diff")),
    ("无新增变化时静默通知", ("无新增变化时静默通知", "Quiet notifications when unchanged")),
    ("清空记忆", ("清空记忆", "Clear memory")),
    ("有新增变化", ("有新增变化", "Changed")),
    ("无变化静默", ("无变化静默", "Unchanged · Quiet")),
    ("待命", ("待命", "Ready")),
    ("传递信号", ("传递信号", "Relaying")),
    ("接收协同", ("接收协同", "Receiving")),
    ("已协同完成", ("已协同完成", "Synced")),
    ("跳过", ("跳过", "Skipped")),
    ("值班室", ("值班室", "Watchroom")),
    ("请填写 Bot 名称", ("请填写 Bot 名称", "Enter a Bot name")),
    ("请填写任务指令", ("请填写任务指令", "Enter a task instruction")),
    ("请选择本机 CLI 和模型", ("请选择本机 CLI 和模型", "Select a local CLI and model")),
    ("请填写命令或脚本路径", ("请填写命令或脚本路径", "Enter a command or script path")),
    ("请填写有效的运行时间", ("请填写有效的运行时间", "Enter a valid run time")),

    ] {
        m.insert(zh, pair);
    }
        m
    },
);

/// Translate one explicitly selected static message. Never call this on user data.
pub fn t(lang: UiLanguage, zh: &str) -> String {
    match lang {
        UiLanguage::Zh => zh.to_string(),
        UiLanguage::En => MESSAGES
            .get(zh)
            .map(|(_, en)| (*en).to_string())
            .unwrap_or_else(|| zh.to_string()),
    }
}

/// Translate with an explicit English override (mirrors `t(zh, en, lang)`).
pub fn t_en(lang: UiLanguage, zh: &str, en: &str) -> String {
    match lang {
        UiLanguage::Zh => zh.to_string(),
        UiLanguage::En => en.to_string(),
    }
}

/// Translate a static message and substitute `{name}` placeholders.
pub fn tf(lang: UiLanguage, zh: &str, en: &str, values: &[(&str, &str)]) -> String {
    let message = t_en(lang, zh, en);
    let bytes = message.as_bytes();
    let mut out = String::with_capacity(message.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            if let Some(rel_end) = message[i + 1..].find('}') {
                let end = i + 1 + rel_end;
                let name = &message[i + 1..end];
                if !name.is_empty() && name.chars().all(|ch| ch.is_alphanumeric() || ch == '_') {
                    if let Some((_, value)) = values.iter().find(|entry| entry.0 == name) {
                        out.push_str(value);
                        i = end + 1;
                        continue;
                    }
                    out.push_str(&message[i..=end]);
                    i = end + 1;
                    continue;
                }
            }
        }
        let ch = message[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn language_label(lang: UiLanguage) -> &'static str {
    match lang {
        UiLanguage::Zh => "English",
        UiLanguage::En => "中文",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zh_lookup_returns_original_and_en_uses_table() {
        assert_eq!(t(UiLanguage::Zh, "收件箱"), "收件箱");
        assert_eq!(t(UiLanguage::En, "收件箱"), "Inbox");
        assert_eq!(
            t(UiLanguage::En, "actually not a table key"),
            "actually not a table key"
        );
        assert_eq!(UiLanguage::from_code("en-US"), UiLanguage::En);
        assert_eq!(UiLanguage::from_code("zh-CN"), UiLanguage::Zh);
        assert_eq!(UiLanguage::Zh.as_str(), "zh-CN");
        assert_eq!(language_label(UiLanguage::Zh), "English");
        assert_eq!(language_label(UiLanguage::En), "中文");
    }

    #[test]
    fn tf_substitutes_known_placeholders_and_keeps_unknown() {
        assert_eq!(
            tf(
                UiLanguage::Zh,
                "下次 {when}",
                "Next {when}",
                &[("when", "09:00")]
            ),
            "下次 09:00"
        );
        assert_eq!(
            tf(
                UiLanguage::En,
                "下次 {when}",
                "Next {when}",
                &[("when", "09:00")]
            ),
            "Next 09:00"
        );
        assert_eq!(
            tf(UiLanguage::En, "{a} and {b}", "{a} and {b}", &[("a", "1")]),
            "1 and {b}"
        );
    }
}
