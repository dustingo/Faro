import { noticeSetting } from "./desktop";
import {
  api,
  type AppSettings,
} from "./api";
import {
  askRunSchedule,
  openScheduleContextMenu,
  openScheduleModalFor,
  refreshWorkspace,
} from "./actions";
import {
  bindGlobalDeliveryEvents,
  collectGlobalDeliveryTargets,
  renderGlobalDeliverySection,
} from "./delivery-ui";
import { esc } from "./bot-fields";
import { t, languageLabel, setLanguage } from "./i18n";
import { icon } from "./icons";
import {
  DAILY_WEEKDAYS,
  scheduleLabel,
  helpTip,
  notify,
  requestRender,
  state,
} from "./state";

export { bindScheduleEvents, renderScheduleModal } from "./schedule-modal-ui";

let scheduleSearchQuery = "";

function readSettingsFromDom(base: AppSettings): AppSettings & { desktopNotice: string } {
  const rawMaxRuns = Number.parseInt(
    (document.getElementById("glob-max-runs") as HTMLInputElement)?.value ?? String(base.max_runs_per_bot ?? 30),
    10,
  );
  const rawCatchUp = Number.parseInt(
    (document.getElementById("glob-catch-up-hours") as HTMLInputElement)?.value ?? String(base.schedule_catch_up_hours ?? 6),
    10,
  );
  const rawTimeout = Number(
    (document.getElementById("glob-timeout") as HTMLInputElement)?.value || base.http_timeout_seconds || 20,
  );
  const desktopNotice =
    document.querySelector<HTMLSelectElement>("#desktop-notice")?.value ??
    (localStorage.getItem("faro_notices") ?? "off");
  return {
    ...base,
    egress_proxy_url: (document.getElementById("glob-proxy") as HTMLInputElement)?.value.trim() ?? base.egress_proxy_url,
    proxy_filters_destinations:
      document.querySelector<HTMLInputElement>("#glob-proxy-filters")?.checked ?? base.proxy_filters_destinations,
    http_timeout_seconds: Number.isFinite(rawTimeout) ? Math.max(3, rawTimeout) : base.http_timeout_seconds,
    max_runs_per_bot: Number.isFinite(rawMaxRuns) && rawMaxRuns >= 0 ? rawMaxRuns : (base.max_runs_per_bot ?? 30),
    allow_private_network:
      (document.getElementById("glob-private") as HTMLInputElement)?.checked ?? base.allow_private_network,
    keep_awake_while_running:
      (document.getElementById("glob-keep-awake-run") as HTMLInputElement)?.checked ?? (base.keep_awake_while_running !== false),
    keep_awake_on_ac_watch:
      (document.getElementById("glob-keep-awake-watch") as HTMLInputElement)?.checked ?? Boolean(base.keep_awake_on_ac_watch),
    schedule_catch_up_hours: Number.isFinite(rawCatchUp) && rawCatchUp >= 0 ? Math.min(48, rawCatchUp) : (base.schedule_catch_up_hours ?? 6),
    delivery_targets: document.getElementById("delivery-channels-root")
      ? collectGlobalDeliveryTargets()
      : (base.delivery_targets ?? []),
    desktopNotice,
  };
}

function isSettingsDirty(draft: (AppSettings & { desktopNotice: string }) | null): boolean {
  const saved = state.settings;
  if (!draft || !saved) return false;
  const savedNotice = localStorage.getItem("faro_notices") ?? "off";
  if (draft.desktopNotice !== savedNotice) return true;
  if (draft.egress_proxy_url !== saved.egress_proxy_url) return true;
  if (Boolean(draft.proxy_filters_destinations) !== Boolean(saved.proxy_filters_destinations)) return true;
  if (draft.http_timeout_seconds !== saved.http_timeout_seconds) return true;
  if ((draft.max_runs_per_bot ?? 30) !== (saved.max_runs_per_bot ?? 30)) return true;
  if (Boolean(draft.allow_private_network) !== Boolean(saved.allow_private_network)) return true;
  if ((draft.keep_awake_while_running !== false) !== (saved.keep_awake_while_running !== false)) return true;
  if (Boolean(draft.keep_awake_on_ac_watch) !== Boolean(saved.keep_awake_on_ac_watch)) return true;
  if ((draft.schedule_catch_up_hours ?? 6) !== (saved.schedule_catch_up_hours ?? 6)) return true;
  return JSON.stringify(draft.delivery_targets ?? []) !== JSON.stringify(saved.delivery_targets ?? []);
}

export function captureSettingsDraftFromDom(): boolean {
  if (!state.settings || !document.getElementById("settings-form-root")) return isSettingsDirty(state.settingsDraft);
  const next = readSettingsFromDom(state.settingsDraft ?? state.settings);
  if (isSettingsDirty(next)) {
    state.settingsDraft = next;
    return true;
  }
  state.settingsDraft = null;
  return false;
}

export function renderCenterAutomations(): string {
  const q = scheduleSearchQuery.trim().toLowerCase();
  const filtered = state.schedules.filter((s) => {
    if (!q) return true;
    if (s.name.toLowerCase().includes(q)) return true;
    return s.bot_ids.some((bid) => (state.bots.find((b) => b.id === bid)?.name ?? bid).toLowerCase().includes(q));
  });

  const listHtml =
    state.schedules.length === 0
      ? `<div class="empty-state">${t("暂无定时计划，点击右上角「新建计划」创建。")}</div>`
      : filtered.length === 0
        ? `<div class="empty-state">${t("没有匹配的定时计划", "No matching schedules")}</div>`
        : `<div class="sched-list">
          ${filtered
            .map((s) => {
              const targetNames = s.bot_ids.map((bid) => state.bots.find((b) => b.id === bid)?.name ?? bid);
              const sep = state.language === "en-US" ? ", " : "、";
              const fullTargets = targetNames.join(sep);
              const compactTargets =
                targetNames.length > 3
                  ? state.language === "en-US"
                    ? `${targetNames.slice(0, 3).join(sep)} +${targetNames.length - 3}`
                    : `${targetNames.slice(0, 3).join(sep)} 等 ${targetNames.length} 个`
                  : fullTargets;
              const targetCountText =
                state.language === "en-US"
                  ? `${s.bot_ids.length} Bot${s.bot_ids.length === 1 ? "" : "s"}`
                  : `${s.bot_ids.length} 个目标`;
              const nextText =
                s.enabled && s.next_run_at
                  ? `${t("下次")} <span class="num">${esc(s.next_run_at.slice(5, 16).replace("T", " "))}</span>`
                  : `<span>${s.enabled ? t("暂无下次运行", "No upcoming run") : t("已暂停")}</span>`;
              return `
                <div class="sched-item ${s.enabled ? "" : "paused"}" data-select-sched="${esc(s.id)}">
                  <div class="sched-item-main">
                    <div class="sched-item-head">
                      <strong class="sched-item-title" title="${esc(s.name)}">${esc(s.name)}</strong>
                      ${s.enabled ? "" : `<span class="mono-pill">${t("已暂停")}</span>`}
                    </div>
                    <div class="sched-item-meta">
                      <span class="num">${esc(scheduleLabel(s))}</span>
                      <span aria-hidden="true">·</span>
                      <span>${nextText}</span>
                      <span aria-hidden="true">·</span>
                      <span class="num">${esc(targetCountText)}</span>
                    </div>
                    <div class="sched-item-targets" title="${esc(fullTargets)}">${esc(compactTargets || t("未选择 Bot"))}</div>
                  </div>
                  <div class="sched-item-actions">
                    <button type="button" class="btn btn-ghost sched-action-btn" data-edit-sched="${esc(s.id)}" title="${esc(t("编辑计划"))}">
                      ${icon("sliders", 13)}<span>${t("编辑")}</span>
                    </button>
                    <button type="button" class="btn btn-ghost sched-action-btn" data-run-sched="${esc(s.id)}" title="${esc(t("运行本组计划", "Run schedule group"))}">
                      ${icon("play", 13)}<span>${t("运行本组", "Run group")}</span>
                    </button>
                    <label class="switch sched-switch-wrap" title="${esc(s.enabled ? t("暂停此计划", "Pause schedule") : t("启用此计划", "Enable schedule"))}">
                      <input type="checkbox" class="toggle-sched" data-id="${esc(s.id)}" ${s.enabled ? "checked" : ""} />
                      <span class="slider"></span>
                    </label>
                  </div>
                </div>
              `;
            })
            .join("")}
        </div>`;

  return `
    <div class="timeline-wrap">
      <button id="btn-back-settings" class="btn btn-ghost">${icon("chevronLeft", 14)}<span>${t("设置", "Settings")}${isSettingsDirty(state.settingsDraft) ? ` (${t("未保存", "Unsaved")})` : ""}</span></button>
      <div class="sched-page-head">
        <div>
          <p class="sched-page-sub">${t("查看、编辑和执行定时计划。")}</p>
        </div>
        <div class="sched-page-tools">
          <input id="sched-list-search" type="search" class="sched-search-input" value="${esc(scheduleSearchQuery)}" placeholder="${esc(t("搜索计划或 Bot…", "Search schedules or Bots…"))}" aria-label="${esc(t("搜索定时计划", "Search schedules"))}" />
          <button id="btn-new-sched" class="btn btn-primary">${icon("plus", 14)}<span>${t("新建计划")}</span></button>
        </div>
      </div>
      ${listHtml}
    </div>
  `;
}

export function renderCenterGlobalSettings(): string {
  const saved = state.settings;
  if (!saved) return `<div class="empty-state">${t("加载中...")}</div>`;
  const s = state.settingsDraft ?? saved;
  const noticeVal = state.settingsDraft?.desktopNotice ?? (localStorage.getItem("faro_notices") ?? "off");
  const dirty = isSettingsDirty(state.settingsDraft);

  return `
    <div id="settings-form-root" class="timeline-wrap settings-page">
      <p class="settings-intro">${t("在这里管理桌面提醒、网络与历史记录。模型和运行环境在各 Bot 中设置。", "Manage desktop alerts, networking, history retention, and delivery channels. Models and execution environments are configured per Bot.")}</p>

      <section class="settings-group">
        <h3 class="settings-group-title">${t("通用", "General")}</h3>
        <div class="pref-row">
          <span>${t("界面语言", "Language")}</span>
          <button class="btn" id="btn-language">${languageLabel(state.language)}</button>
        </div>
        <div class="pref-row">
          <div>
            <div>${t("定时计划", "Schedules")}</div>
            <div class="pref-hint">${t("管理共享计划和各 Bot 的运行时间", "Manage shared schedules and per-Bot run times")}</div>
          </div>
          <button class="btn" id="btn-plans">${t("管理计划", "Manage schedules")} ${icon("chevronRight", 14)}</button>
        </div>
        <div class="pref-row">
          <div>
            <div class="pref-label">${t("SQLite 本地存储", "SQLite local storage")}</div>
            <div class="pref-hint code-id">${esc(state.status?.db_path ?? "")}</div>
          </div>
          <button id="btn-open-reports-2" class="btn">${icon("folder", 14)}<span>${t("报告目录")}</span></button>
        </div>
      </section>

      <section class="settings-group">
        <h3 class="settings-group-title">${t("运行与通知", "Execution & Notifications")}</h3>
        ${noticeSetting(noticeVal)}
        <div class="field">
          <label for="glob-max-runs">${t("每个 Bot 自动保留历史条数（0 不限制）", "History runs kept per Bot (0 = unlimited)")}</label>
          <input id="glob-max-runs" type="number" min="0" max="500" value="${s.max_runs_per_bot ?? 30}" />
        </div>
        <div class="pref-row">
          <div>
            <div class="pref-label">${t("任务运行期间阻止系统休眠")}</div>
            <div class="pref-hint">${t("开启后仍允许锁屏和关闭显示器，仅防止长任务因系统空闲休眠中断。")}</div>
          </div>
          <label class="switch">
            <input id="glob-keep-awake-run" type="checkbox" ${s.keep_awake_while_running !== false ? "checked" : ""} />
            <span class="slider"></span>
          </label>
        </div>
        <div class="pref-row">
          <div>
            <div class="pref-label">${t("锁屏值守模式（仅接通电源时）")}</div>
            <div class="pref-hint">${t("只要存在启用的定时计划且正在充电，锁屏后也保持调度活跃。合盖拔电深度休眠仍受硬件限制。")}</div>
          </div>
          <label class="switch">
            <input id="glob-keep-awake-watch" type="checkbox" ${s.keep_awake_on_ac_watch ? "checked" : ""} />
            <span class="slider"></span>
          </label>
        </div>
        <div class="field" style="margin-top:8px">
          <label for="glob-catch-up-hours">${t("唤醒后漏跑补执行窗口（小时，0=不补跑）")}</label>
          <input id="glob-catch-up-hours" type="number" min="0" max="48" value="${s.schedule_catch_up_hours ?? 6}" />
        </div>
      </section>

      <section class="settings-group">
        <h3 class="settings-group-title">${t("网络", "Network")}</h3>
        <div class="field">
          <label for="glob-proxy">${t("HTTPS 出口代理（例如 http://127.0.0.1:7890）", "HTTPS egress proxy (e.g. http://127.0.0.1:7890)")}</label>
          <input id="glob-proxy" type="text" value="${esc(s.egress_proxy_url)}" />
        </div>
        <div class="field">
          <label class="check-inline"><input id="glob-proxy-filters" type="checkbox" ${s.proxy_filters_destinations ? "checked" : ""} /><span>${t("代理限制私网目标", "Proxy blocks private-network targets")}</span></label>
          <span class="pref-hint">${t("代理解析域名时，仅在代理已配置为阻止访问私网和环回地址的情况下启用。", "Enable only when your proxy resolves DNS and blocks private/loopback destinations.")}</span>
        </div>
        <div class="field">
          <label for="glob-timeout">${t("默认 HTTP 超时（秒）", "Default HTTP timeout (seconds)")}</label>
          <input id="glob-timeout" type="number" min="3" max="120" value="${s.http_timeout_seconds}" />
        </div>
        <div class="pref-row">
          <div>
            <div class="pref-label">${t("允许访问内网或环回地址", "Allow private or loopback addresses")}</div>
            <div class="pref-hint">${t("默认关闭防 SSRF", "Disabled by default to prevent SSRF")} ${helpTip(t("默认关闭私网访问以防 SSRF。仅当 Bot 需要监控内网自建服务时开启。", "Private-network access is blocked by default to prevent SSRF. Enable only if Bots monitor internal services."))}</div>
          </div>
          <label class="switch">
            <input id="glob-private" type="checkbox" ${s.allow_private_network ? "checked" : ""} />
            <span class="slider"></span>
          </label>
        </div>
      </section>

      <section class="settings-group">
        <h3 class="settings-group-title">${t("投递", "Delivery")}</h3>
        ${renderGlobalDeliverySection(s.delivery_targets ?? [])}
      </section>

      <div id="settings-save-bar" class="settings-save-bar ${dirty ? "is-dirty" : ""}">
        <span id="settings-dirty-label" class="settings-dirty-label">${dirty ? t("未保存（保存后生效）", "Unsaved changes (save to apply)") : t("当前配置已保存", "All settings saved")}</span>
        <div class="settings-save-actions">
          <button type="button" id="btn-discard-global-settings" class="btn btn-ghost" ${dirty ? "" : "hidden"}>${t("放弃", "Discard")}</button>
          <button type="button" id="btn-save-global-settings" class="btn btn-primary">${t("保存设置", "Save settings")}</button>
        </div>
      </div>
    </div>
  `;
}

export function bindViewsEvents(): void {
  const syncSettingsBar = () => {
    const dirty = captureSettingsDraftFromDom();
    const bar = document.getElementById("settings-save-bar");
    const label = document.getElementById("settings-dirty-label");
    const discardBtn = document.getElementById("btn-discard-global-settings") as HTMLButtonElement | null;
    if (bar) bar.classList.toggle("is-dirty", dirty);
    if (label) {
      label.textContent = dirty
        ? t("未保存（保存后生效）", "Unsaved changes (save to apply)")
        : t("当前配置已保存", "All settings saved");
    }
    if (discardBtn) discardBtn.hidden = !dirty;
  };

  const settingsRoot = document.getElementById("settings-form-root");
  if (settingsRoot) {
    settingsRoot.addEventListener("input", syncSettingsBar);
    settingsRoot.addEventListener("change", syncSettingsBar);
  }

  document.getElementById("btn-language")?.addEventListener("click", () => {
    captureSettingsDraftFromDom();
    state.language = state.language === "zh-CN" ? "en-US" : "zh-CN";
    setLanguage(state.language);
    requestRender();
  });
  document.getElementById("btn-plans")?.addEventListener("click", () => {
    captureSettingsDraftFromDom();
    state.center = { kind: "automations" };
    requestRender();
  });
  document.getElementById("btn-back-settings")?.addEventListener("click", () => {
    state.center = { kind: "settings" };
    requestRender();
  });

  const schedSearch = document.getElementById("sched-list-search") as HTMLInputElement | null;
  if (schedSearch) {
    schedSearch.addEventListener("input", () => {
      scheduleSearchQuery = schedSearch.value;
      const pos = schedSearch.selectionStart ?? scheduleSearchQuery.length;
      requestRender();
      const nextInput = document.getElementById("sched-list-search") as HTMLInputElement | null;
      if (nextInput) {
        nextInput.focus();
        nextInput.setSelectionRange(pos, pos);
      }
    });
  }

  document.getElementById("btn-new-sched")?.addEventListener("click", () => {
    state.scheduleModal = {
      id: "",
      name: t("每日任务", "Daily schedule"),
      enabled: true,
      hour: 9,
      minute: 0,
      weekdays: [...DAILY_WEEKDAYS],
      botIds: [],
    };
    requestRender();
  });
  document.querySelectorAll<HTMLElement>("[data-select-sched]").forEach((row) => {
    row.addEventListener("contextmenu", (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      const s = state.schedules.find((x) => x.id === row.dataset.selectSched!);
      if (s) openScheduleContextMenu(s, ev.clientX, ev.clientY);
    });
  });
  document.querySelectorAll<HTMLElement>(".sched-switch-wrap").forEach((lbl) => {
    lbl.addEventListener("click", (ev) => ev.stopPropagation());
  });
  document.querySelectorAll<HTMLInputElement>(".toggle-sched").forEach((chk) => {
    chk.addEventListener("change", async () => {
      const s = state.schedules.find((x) => x.id === chk.dataset.id);
      if (chk.checked && s && !s.recurrence && s.weekdays.length === 0) {
        chk.checked = false;
        notify(t("请先选择至少一个重复星期后再启用", "Select at least one weekday before enabling"));
        openScheduleModalFor(s);
        return;
      }
      try {
        state.schedules = await api.toggleSchedule(chk.dataset.id!, chk.checked);
        notify(chk.checked ? t("定时计划已启用", "Schedule enabled") : t("定时计划已暂停", "Schedule paused"));
        requestRender();
      } catch (err) {
        notify(`${t("切换失败", "Toggle failed")}: ${err}`);
      }
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-edit-sched]").forEach((button) => {
    button.addEventListener("click", () => {
      const schedule = state.schedules.find((item) => item.id === button.dataset.editSched);
      if (schedule) openScheduleModalFor(schedule);
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-run-sched]").forEach((btn) => {
    btn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      askRunSchedule(btn.dataset.runSched!);
    });
  });

  bindGlobalDeliveryEvents(syncSettingsBar);

  document.getElementById("btn-discard-global-settings")?.addEventListener("click", () => {
    state.settingsDraft = null;
    notify(t("已放弃未保存的设置修改", "Discarded unsaved settings"));
    requestRender();
  });

  document.getElementById("btn-save-global-settings")?.addEventListener("click", async () => {
    if (!state.settings) return;
    const draft = readSettingsFromDom(state.settingsDraft ?? state.settings);
    const { desktopNotice, ...next } = draft;
    try {
      if (desktopNotice !== "off" && navigator.userAgent.includes("Windows") && "Notification" in window) {
        await Notification.requestPermission();
      }
      const saved = await api.saveSettings(next);
      localStorage.setItem("faro_notices", desktopNotice);
      state.settings = saved.settings;
      state.settingsDraft = null;
      state.scheduler = saved.scheduler;
      await refreshWorkspace();
      notify(t("全局设置已保存"));
      requestRender();
    } catch (err) {
      notify(`${t("保存失败", "Save failed")}: ${err}`);
    }
  });
}
