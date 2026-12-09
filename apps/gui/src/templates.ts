import { emptySpec, type BotConfig, type BotSpec } from "./api";
import type { IconName } from "./icons";

/**
 * Bot 能力分两档，这是整个产品最重要的一条分界：
 *
 * - `deterministic`（非推理）：按配置确定性执行，不调大模型、不启 agent。
 *   每次运行结果可复现、成本可预测、输出是结构化的。
 * - `reasoning`（推理）：交由 Agent 运行时自主判断与选工具。
 *   结果不可复现、按 token 计费、输出是自由文本。
 *
 * 绝大多数「我有现成 CLI / MCP / Skill」的需求都属于前者，应当优先用非推理档。
 */
export type BotTier = "deterministic" | "reasoning";

export const TIER_LABEL: Record<BotTier, string> = {
  deterministic: "非推理",
  reasoning: "推理",
};

export const TIER_HINT: Record<BotTier, string> = {
  deterministic: "按配置确定性执行，不调大模型。结果可复现、成本可预测。",
  reasoning: "交由 Agent 自主判断与选工具。结果不可复现，按 token 计费。",
};

/** 模板 = 一个可复用的配置包：能力类型 + 类型专属参数 + 提示词 + 通知默认值。 */
export interface BotTemplate {
  id: string;
  title: string;
  desc: string;
  iconName: IconName;
  botType: "vuln_radar" | "rss_digest" | "http_monitor" | "ai_brief" | "cli_task" | "agent_task";
  /** 该能力属于推理档还是非推理档 */
  tier: BotTier;
  /** 套用模板时写入 config.params 的类型专属参数（legacy 兼容层） */
  params: Record<string, unknown>;
  /** 套用模板时写入的 BotSpec —— 这才是统一模型的真实配置 */
  spec: BotSpec;
  /** 套用模板时写入的 System Prompt 覆盖（留空表示沿用该类型默认提示词） */
  promptOverride: string;
  /** 模板是否默认开启 LLM（ai_brief / agent_task 必须依赖模型） */
  llmEnabled: boolean;
  notifyChannels: string[];
}

export const BOT_TEMPLATES: BotTemplate[] = [
  {
    id: "rss_digest",
    title: "RSS 资讯订阅",
    desc: "定时汇总博客、社区与新闻",
    iconName: "rss",
    botType: "rss_digest",
    tier: "deterministic",
    params: { feed_urls: [], lookback_hours: 24, keywords: [], max_items: 25 },
    spec: {
      ...emptySpec(),
      sources: [{ id: "legacy", adapter: "legacy", target: "rss_digest", enabled: true, every_seconds: 3600, window_seconds: 86400, auth_ref: "", params: {} }],
    },
    promptOverride: "",
    llmEnabled: false,
    notifyChannels: ["file"],
  },
  {
    id: "http_monitor",
    title: "接口站点巡检",
    desc: "拨测状态码、延迟与关键字",
    iconName: "activity",
    botType: "http_monitor",
    tier: "deterministic",
    params: { targets: [], timeout_seconds: 15, notify_on_failure_only: true },
    spec: {
      ...emptySpec(),
      sources: [],
      judge: {
        ...emptySpec().judge,
        predicates: [{ metric: "failed", op: "gt", value: 0, severity: "high", require_windows: 1, title_template: "目标不可用" }],
      },
    },
    promptOverride: "",
    llmEnabled: false,
    notifyChannels: ["file"],
  },
  {
    id: "ai_brief",
    title: "AI 定时简报",
    desc: "抓网页上下文并由大模型总结",
    iconName: "spark",
    botType: "ai_brief",
    tier: "reasoning",
    params: { instruction: "", reference_urls: [], max_context_chars: 4000 },
    spec: {
      ...emptySpec(),
      sources: [{ id: "legacy", adapter: "legacy", target: "ai_brief", enabled: true, every_seconds: 86400, window_seconds: 86400, auth_ref: "", params: {} }],
    },
    promptOverride: "",
    llmEnabled: true,
    notifyChannels: ["file"],
  },
  {
    id: "faro",
    title: "高危漏洞雷达",
    desc: "多源聚合 24H 高危与 KEV",
    iconName: "shield",
    botType: "vuln_radar",
    tier: "deterministic",
    params: {
      source_ids: ["cisa_kev", "ghsa", "redhat_cve", "nvd_cve"],
      lookback_hours: 24,
      all_high: false,
      include_backfill: false,
      github_token: "",
      nvd_api_key: "",
    },
    spec: {
      ...emptySpec(),
      sources: [{ id: "legacy", adapter: "legacy", target: "faro", enabled: true, every_seconds: 3600, window_seconds: 86400, auth_ref: "", params: {} }],
    },
    promptOverride: "",
    llmEnabled: false,
    notifyChannels: ["file"],
  },
  {
    id: "cli_task",
    title: "CLI 工具编排",
    desc: "按顺序执行已注册的 CLI / MCP / Skill",
    iconName: "plug",
    botType: "cli_task",
    tier: "deterministic",
    params: { steps: [], max_output_chars: 20000, stop_on_failure: true },
    spec: {
      ...emptySpec(),
      sources: [{ id: "cli", adapter: "cli", target: "", enabled: true, every_seconds: 3600, window_seconds: 3600, auth_ref: "", params: { steps: [] } }],
    },
    promptOverride: "",
    llmEnabled: false,
    notifyChannels: ["file"],
  },
  {
    id: "agent_task",
    title: "Agent 推理任务",
    desc: "由 Agent 自主选工具完成，需大模型",
    iconName: "spark",
    botType: "agent_task",
    tier: "reasoning",
    params: {
      instruction: "",
      bridge_command: "python3",
      bridge_script: "",
      timeout_seconds: 300,
      max_turns: 8,
      allowed_tool_ids: [],
    },
    spec: {
      ...emptySpec(),
      sources: [{ id: "agent", adapter: "agent", target: "", enabled: true, every_seconds: 86400, window_seconds: 86400, auth_ref: "", params: {} }],
      judge: { ...emptySpec().judge, escalate_below: 0 },
    },
    promptOverride: "",
    llmEnabled: true,
    notifyChannels: ["file"],
  },
];

/** 下拉菜单里「不套用模板」的空值标记。 */
export const NO_TEMPLATE = "";

export function findTemplate(id: string | null | undefined): BotTemplate | null {
  if (!id) return null;
  return BOT_TEMPLATES.find((t) => t.id === id) ?? null;
}

/** 按能力类型查模板（BotRecord.bot_type -> 模板），用于展示该 Bot 属于哪一档。 */
export function templateForBotType(botType: string): BotTemplate | null {
  return BOT_TEMPLATES.find((t) => t.botType === botType) ?? null;
}

/** Bot 属于哪一档；尚未选择能力类型时返回 null。 */
export function tierOfBotType(botType: string): BotTier | null {
  return templateForBotType(botType)?.tier ?? null;
}

/**
 * 把模板合并进一份 BotConfig。
 * 只覆盖模板真正拥有的字段（params / prompt / 类型相关的 LLM 开关 / 通知渠道），
 * 密钥、Webhook 地址等用户已填内容一律保留。
 */
export function applyTemplateToConfig(base: BotConfig, tpl: BotTemplate): BotConfig {
  return {
    ...base,
    params: structuredClone(tpl.params),
    prompt_override: tpl.promptOverride,
    llm_enabled: tpl.llmEnabled,
    notify_channels: [...tpl.notifyChannels],
  };
}
