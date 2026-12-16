import type { BotConfig, DeliveryTarget, RouteSpec, Severity } from "./api";
import { esc } from "./bot-fields";
import { t } from "./i18n";
import { icon } from "./icons";
import { helpTip, state } from "./state";

export interface DeliveryChannelMeta {
  id: string;
  label: string;
  labelEn: string;
  placeholder: string;
}

export const DELIVERY_CHANNELS: DeliveryChannelMeta[] = [
  { id: "feishu", label: "飞书", labelEn: "Feishu / Lark", placeholder: "https://open.feishu.cn/open-apis/bot/v2/hook/..." },
  { id: "dingtalk", label: "钉钉", labelEn: "DingTalk", placeholder: "https://oapi.dingtalk.com/robot/send?access_token=..." },
  { id: "wecom", label: "企业微信", labelEn: "WeCom", placeholder: "https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=..." },
  { id: "generic", label: "通用 Webhook", labelEn: "Generic Webhook", placeholder: "https://your-service.example.com/webhook" },
  { id: "tuitui", label: "推推机器人", labelEn: "Tuitui Bot", placeholder: "账号、UID 或群组 ID" },
];

function channelLabel(ch: DeliveryChannelMeta): string {
  return state.language === "en-US" ? ch.labelEn : ch.label;
}

export const ROUTE_MODE_OPTIONS: Array<{ value: "alerts" | "always"; label: string; labelEn: string }> = [
  { value: "alerts", label: "仅异常 / 命中规则时投递（监控告警）", labelEn: "Only on alerts / matched rules (Monitoring)" },
  { value: "always", label: "每次运行都投递结果（日报 / 巡检模式）", labelEn: "Deliver every run result (Daily digest)" },
];

export const ROUTE_ALWAYS_DEDUPE_OPTIONS: Array<{ value: "none" | "day"; label: string; labelEn: string }> = [
  { value: "none", label: "每次运行都推送", labelEn: "Every run" },
  { value: "day", label: "每天最多推送一次", labelEn: "At most once per day" },
];

export const ROUTE_BOUNDARY_OPTIONS: Array<{ value: Severity; label: string }> = [
  { value: "info", label: "全部结论（提示及以上 · 5 级全投递）" },
  { value: "low", label: "低及以上（低 / 中 / 高 / 严重）" },
  { value: "medium", label: "中及以上（中 / 高 / 严重）" },
  { value: "high", label: "高及以上（高 / 严重 · 含默认执行失败）" },
  { value: "critical", label: "仅严重（只投递「严重」级别）" },
];

const LEGACY_CHANNEL_LABELS: Record<string, string> = {
  feishu: "飞书（旧配置）",
  dingtalk: "钉钉（旧配置）",
  wecom: "企业微信（旧配置）",
  generic: "通用（旧配置）",
};

function channelMeta(channelId: string): DeliveryChannelMeta {
  return DELIVERY_CHANNELS.find((c) => c.id === channelId) ?? DELIVERY_CHANNELS[3];
}

export function renderDeliveryTargetRow(target: DeliveryTarget): string {
  const meta = channelMeta(target.channel);
  if (target.channel === "tuitui") {
    return `
      <div class="delivery-target-row delivery-target-tuitui" data-target-id="${esc(target.id)}" data-target-channel="tuitui">
        <input class="dt-name" type="text" value="${esc(target.name)}" placeholder="${esc(t("目标名称", "Target name"))}" aria-label="${esc(t("目标名称"))}" />
        <input class="dt-app-id" type="text" autocomplete="off" value="${esc(target.app_id ?? "")}" placeholder="App ID" aria-label="App ID" />
        <input class="dt-app-secret" type="password" autocomplete="off" value="${esc(target.app_secret ?? "")}" placeholder="App Secret" aria-label="App Secret" />
        <select class="dt-target-kind" aria-label="${esc(t("目标类型", "Target type"))}">
          ${[["account", "账号"], ["uid", "UID"], ["group", "群组"]].map(([value, label]) => `<option value="${value}" ${(target.target_kind || "account") === value ? "selected" : ""}>${label}</option>`).join("")}
        </select>
        <input class="dt-target" type="text" value="${esc(target.target ?? "")}" placeholder="${esc(meta.placeholder)}" aria-label="${esc(t("接收目标", "Recipient"))}" />
        <label class="switch" title="${esc(t("启用此投递目标", "Enable this delivery target"))}"><input class="dt-enabled" type="checkbox" ${target.enabled ? "checked" : ""} /><span class="slider"></span></label>
        <button type="button" class="icon-btn" data-del-delivery-target title="${esc(t("删除目标", "Remove target"))}">${icon("trash", 13)}</button>
      </div>`;
  }
  return `
    <div class="delivery-target-row" data-target-id="${esc(target.id)}" data-target-channel="${esc(meta.id)}">
      <input class="dt-name" type="text" value="${esc(target.name)}" placeholder="${esc(t("目标名称（如：安全告警群）", "Target name (e.g. Alerts)"))}" aria-label="${esc(t("目标名称"))}" />
      <input class="dt-url" type="password" autocomplete="off" value="${esc(target.url)}" placeholder="${esc(meta.placeholder)}" aria-label="Webhook URL" />
      <label class="switch" title="${esc(t("启用此投递目标", "Enable this delivery target"))}">
        <input class="dt-enabled" type="checkbox" ${target.enabled ? "checked" : ""} />
        <span class="slider"></span>
      </label>
      <button type="button" class="icon-btn" data-del-delivery-target title="${esc(t("删除目标", "Remove target"))}">${icon("trash", 13)}</button>
    </div>
  `;
}

function targetCountText(count: number): string {
  return state.language === "en-US" ? `${count} target${count === 1 ? "" : "s"}` : `${count} 个目标`;
}

export function renderGlobalDeliverySection(targets: DeliveryTarget[]): string {
  const list = targets ?? [];
  return `
    <div id="delivery-channels-root">
      <p style="margin:0 0 12px;font-size:var(--fs-sm);color:var(--ink-muted)">
        ${t("统一维护 Webhook 投递目标，一个渠道可添加多个群或接收端，Bot 侧直接下拉选用。", "Manage webhook targets centrally. Add multiple endpoints per channel and pick them per Bot.")}
      </p>
      <div class="delivery-channel-grid">
        ${DELIVERY_CHANNELS.map((ch) => {
          const chTargets = list.filter((item) => item.channel === ch.id);
          return `
            <div class="delivery-channel-card" data-channel-card="${ch.id}">
              <div class="delivery-channel-head">
                <div style="display:flex;align-items:center;gap:8px">
                  <span style="font-weight:600;font-size:var(--fs-sm)">${esc(channelLabel(ch))}</span>
                  <span class="mono-pill delivery-channel-count" data-channel-count="${ch.id}">${esc(targetCountText(chTargets.length))}</span>
                </div>
                <button type="button" class="btn btn-ghost" data-add-delivery-target="${ch.id}" style="height:26px;padding:0 10px">${icon("plus", 12)}<span>${t("添加目标", "Add target")}</span></button>
              </div>
              <div class="delivery-target-list" data-channel-list="${ch.id}">
                ${chTargets.map((item) => renderDeliveryTargetRow(item)).join("")}
              </div>
            </div>
          `;
        }).join("")}
      </div>
    </div>
  `;
}

function updateChannelCount(channelId: string): void {
  const listEl = document.querySelector<HTMLElement>(`[data-channel-list="${channelId}"]`);
  const badgeEl = document.querySelector<HTMLElement>(`[data-channel-count="${channelId}"]`);
  if (listEl && badgeEl) {
    badgeEl.textContent = targetCountText(listEl.querySelectorAll(".delivery-target-row").length);
  }
}

export function bindGlobalDeliveryEvents(onChange?: () => void): void {
  const root = document.getElementById("delivery-channels-root");
  if (!root) return;
  root.addEventListener("click", (ev) => {
    const target = ev.target as HTMLElement;
    const addBtn = target.closest<HTMLElement>("[data-add-delivery-target]");
    if (addBtn) {
      const ch = addBtn.dataset.addDeliveryTarget!;
      const listEl = root.querySelector<HTMLElement>(`[data-channel-list="${ch}"]`);
      if (!listEl) return;
      const blank: DeliveryTarget = {
        id: `dt_${ch}_${Math.random().toString(36).slice(2, 8)}`,
        name: "",
        channel: ch,
        url: "",
        app_id: "",
        app_secret: "",
        target_kind: "account",
        target: "",
        enabled: true,
      };
      listEl.insertAdjacentHTML("beforeend", renderDeliveryTargetRow(blank));
      updateChannelCount(ch);
      onChange?.();
      listEl.lastElementChild?.querySelector<HTMLInputElement>(".dt-name")?.focus();
      return;
    }
    const delBtn = target.closest<HTMLElement>("[data-del-delivery-target]");
    if (delBtn) {
      const row = delBtn.closest<HTMLElement>(".delivery-target-row");
      const ch = row?.dataset.targetChannel;
      row?.remove();
      if (ch) updateChannelCount(ch);
      onChange?.();
    }
  });
}

export function collectGlobalDeliveryTargets(): DeliveryTarget[] {
  const root = document.getElementById("delivery-channels-root");
  if (!root) return [];
  const counters: Record<string, number> = {};
  const out: DeliveryTarget[] = [];
  root.querySelectorAll<HTMLElement>(".delivery-target-row").forEach((row) => {
    const id = row.dataset.targetId || `dt_${Math.random().toString(36).slice(2, 10)}`;
    const channel = row.dataset.targetChannel || "generic";
    const name = row.querySelector<HTMLInputElement>(".dt-name")?.value.trim() ?? "";
    const url = row.querySelector<HTMLInputElement>(".dt-url")?.value.trim() ?? "";
    const appId = row.querySelector<HTMLInputElement>(".dt-app-id")?.value.trim() ?? "";
    const appSecret = row.querySelector<HTMLInputElement>(".dt-app-secret")?.value.trim() ?? "";
    const targetKind = row.querySelector<HTMLSelectElement>(".dt-target-kind")?.value ?? "account";
    const target = row.querySelector<HTMLInputElement>(".dt-target")?.value.trim() ?? "";
    const enabled = row.querySelector<HTMLInputElement>(".dt-enabled")?.checked ?? true;
    if (!name && !url && !appId && !appSecret && !target) return;
    counters[channel] = (counters[channel] ?? 0) + 1;
    out.push({
      id,
      name: name || `${channelMeta(channel).label} 目标 ${counters[channel]}`,
      channel,
      url,
      app_id: appId,
      app_secret: appSecret,
      target_kind: targetKind,
      target,
      enabled,
    });
  });
  return out;
}

export function renderBotDeliveryTargetRow(
  selected: string,
  targets: DeliveryTarget[],
  removable: boolean,
): string {
  const hasSelected = Boolean(selected) && targets.some((t) => t.id === selected);
  const groups = DELIVERY_CHANNELS.map((ch) => {
    const items = targets.filter((t) => t.channel === ch.id);
    if (items.length === 0) return "";
    return `
      <optgroup label="${esc(ch.label)}">
        ${items
          .map(
            (t) =>
              `<option value="${esc(t.id)}" ${t.id === selected ? "selected" : ""}>${esc(ch.label)} · ${esc(t.name || t.id)}${t.enabled ? "" : "（已暂停）"}</option>`
          )
          .join("")}
      </optgroup>
    `;
  }).join("");

  const fallbackLabel = LEGACY_CHANNEL_LABELS[selected] ?? `${selected}（已删除）`;

  return `
    <div class="bot-delivery-target-row">
      <select class="bot-delivery-select" aria-label="外部投递目标">
        <option value="">不推送外部渠道</option>
        ${selected && !hasSelected ? `<option value="${esc(selected)}" selected>${esc(fallbackLabel)}</option>` : ""}
        ${groups}
      </select>
      ${removable ? `<button type="button" class="icon-btn" data-del-bot-target title="移除目标">${icon("x", 12)}</button>` : ""}
    </div>
  `;
}

export function renderBotDeliverySection(opts: {
  legacy: boolean;
  route: RouteSpec;
  config: BotConfig;
  targets: DeliveryTarget[];
}): string {
  const channels = opts.legacy ? opts.config.notify_channels : opts.route.channels;
  const keepFile = channels.includes("file") || channels.length === 0;
  const externalIds = channels.filter((c) => c !== "file");
  const rows = externalIds.length
    ? externalIds.map((id, i) => renderBotDeliveryTargetRow(id, opts.targets, externalIds.length > 1 || i > 0)).join("")
    : renderBotDeliveryTargetRow("", opts.targets, false);
  const mode = opts.route.mode === "always" ? "always" : "alerts";
  const alwaysDedupe = opts.route.dedupe === "day" ? "day" : "none";

  return `
    <div class="insp-section">
      <h4 class="insp-section-title">投递规则 ${helpTip("支持两种模式：<br />1. <b>监控告警</b>：仅在命中告警条件并达到最低级别时投递，按内容指纹去重；<br />2. <b>日报 / 巡检模式</b>：即使运行正常无告警，也会把脚本输出或 AI 报告推送出去。<br />飞书、钉钉、推推会发送交互卡片，企业微信发送彩色 Markdown。")}</h4>
      ${opts.legacy ? "" : `
        <div class="field" style="margin:0 0 10px">
          <label style="font-size:11px">投递模式</label>
          <select id="route-mode">
            ${ROUTE_MODE_OPTIONS.map((opt) => `<option value="${opt.value}" ${opt.value === mode ? "selected" : ""}>${esc(state.language === "en-US" ? opt.labelEn : opt.label)}</option>`).join("")}
          </select>
        </div>
        ${mode === "always" ? `
          <div class="field" style="margin:0 0 10px">
            <label style="font-size:11px">推送频率</label>
            <select id="route-dedupe">
              ${ROUTE_ALWAYS_DEDUPE_OPTIONS.map((opt) => `<option value="${opt.value}" ${opt.value === alwaysDedupe ? "selected" : ""}>${esc(state.language === "en-US" ? opt.labelEn : opt.label)}</option>`).join("")}
            </select>
            <div class="pref-hint" style="margin-top:4px">正常结果、脚本输出与 AI 分析报告也会推送（若 Agent 开启无变化静默，无新变化时自动跳过）。</div>
          </div>
        ` : `
          <div class="field" style="margin:0 0 10px">
            <label style="font-size:11px">触发投递边界</label>
            <select id="route-minsv">
              ${ROUTE_BOUNDARY_OPTIONS.map((opt) => `<option value="${opt.value}" ${opt.value === opts.route.min_severity ? "selected" : ""}>${opt.label}</option>`).join("")}
            </select>
          </div>
        `}
      `}
      <div class="field" style="margin:0">
        <div style="display:flex;align-items:center;justify-content:space-between;margin-bottom:5px">
          <label style="margin:0;font-size:11px">外部投递目标</label>
          ${opts.targets.length > 0 ? `<button type="button" id="btn-add-bot-target" class="btn btn-ghost" style="height:22px;padding:0 8px;font-size:11.5px">${icon("plus", 11)}<span>追加目标</span></button>` : ""}
        </div>
        <div id="bot-delivery-targets" class="bot-delivery-targets">${rows}</div>
      </div>
      <label class="check-inline" style="margin-top:8px">
        <input type="checkbox" id="bot-delivery-keep-file" ${keepFile ? "checked" : ""} />
        <span>同时保存本地 Markdown 报告</span>
      </label>
      ${opts.targets.length === 0
        ? `<div class="pref-hint" style="margin-top:6px">尚未配置外部投递渠道。 <button type="button" id="btn-goto-delivery-settings" class="btn btn-ghost" style="height:22px;padding:0 8px;margin-left:4px;font-size:11.5px">前往全局设置配置</button></div>`
        : ""}
    </div>
  `;
}

export function collectBotDeliveryChannels(): string[] | null {
  const keepFileEl = document.getElementById("bot-delivery-keep-file") as HTMLInputElement | null;
  const selectEls = Array.from(document.querySelectorAll<HTMLSelectElement>(".bot-delivery-select"));
  if (!keepFileEl && selectEls.length === 0) return null;

  const out: string[] = [];
  if (keepFileEl?.checked ?? true) out.push("file");
  for (const sel of selectEls) {
    const val = sel.value.trim();
    if (val && !out.includes(val)) out.push(val);
  }
  return out.length > 0 ? out : ["file"];
}
