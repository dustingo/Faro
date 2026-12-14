import { api } from "./api";
import { esc } from "./bot-fields";
import { t } from "./i18n";
import { botTypeLabel, icon } from "./icons";
import {
  notify,
  pad2,
  previewScheduleTrigger,
  requestRender,
  state,
} from "./state";

export function renderScheduleModal(): string {
  const d = state.scheduleModal;
  if (!d) return "";
  const wds = new Set(d.weekdays);
  const rule = d.recurrence ?? "";
  const kind = rule.split(":")[0];
  const arg = rule.slice(kind.length + 1);
  const once = kind === "once" ? arg : "";
  const targetBots = new Set(d.botIds);
  const dayNames =
    state.language === "en-US"
      ? ["", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
      : ["", "一", "二", "三", "四", "五", "六", "日"];
  const intervalValue = kind === "interval" ? Math.max(1, Number(arg) || 30) : 30;
  const intervalIsHours = kind === "interval" && intervalValue >= 60 && intervalValue % 60 === 0;
  const intervalDisplay = intervalIsHours ? intervalValue / 60 : intervalValue;

  return `
    <div class="sheet-backdrop">
      <div class="sheet sched-sheet" role="dialog" aria-modal="true" aria-labelledby="sched-modal-title">
        <div class="sheet-header">
          <h2 class="sheet-title" id="sched-modal-title">${d.forBot ? t("运行时间") : d.id ? t("编辑定时计划") : t("新建定时计划")}</h2>
          <button id="btn-cancel-sched-modal" class="icon-btn" aria-label="${esc(t("关闭"))}">${icon("x", 16)}</button>
        </div>
        <div class="sheet-body">
          <input id="sched-edit-id" type="hidden" value="${esc(d.id)}" />
          ${d.forBot
            ? `<input id="sched-edit-name" type="hidden" value="${esc(d.name)}" />`
            : `<div class="field"><label for="sched-edit-name">${t("名称")}</label><input id="sched-edit-name" type="text" value="${esc(d.name)}" /></div>`}
          <div class="field"><label for="rule-kind">${t("重复方式 · 北京时间", "Repeat · UTC+8")}</label>
            <select id="rule-kind">${[
              ["", t("每天或指定星期", "Daily or selected weekdays")],
              ["interval", t("固定间隔", "Fixed interval")],
              ["monthly", t("每月", "Monthly")],
              ["once", t("仅一次", "Once")],
              ["cron", t("自定义 Cron", "Custom Cron")],
            ].map(([value, name]) => `<option value="${value}" ${kind === value ? "selected" : ""}>${esc(name)}</option>`).join("")}</select></div>
          <div class="field" data-rule="interval"><label for="rule-every">${t("间隔（从保存时刻所在分钟起算）", "Interval (starts from current minute)")}</label><div class="range">
            <input id="rule-every" type="number" min="1" value="${intervalDisplay}">
            <select id="rule-unit">
              <option value="1" ${intervalIsHours ? "" : "selected"}>${t("分钟", "Minutes")}</option>
              <option value="60" ${intervalIsHours ? "selected" : ""}>${t("小时", "Hours")}</option>
            </select></div></div>
          <div class="field" data-rule="monthly"><label for="rule-day">${t("日期（当月没有这一天时跳过）", "Day of month (skipped if month has fewer days)")}</label><input id="rule-day" type="number" min="1" max="31" value="${kind === "monthly" ? Number(arg) || 1 : 1}"></div>
          <div class="field" data-rule="once"><label for="rule-once">${t("运行日期与时间", "Date and time")}</label><input type="datetime-local" id="rule-once" value="${esc(once)}"></div>
          <div class="field" data-rule="cron"><label for="rule-cron">${t("分 时 日 月 星期（0 或 7 为周日）", "Min Hour Day Month Weekday (0 or 7 = Sun)")}</label><input id="rule-cron" type="text" placeholder="*/15 9-18 * * 1-5" value="${kind === "cron" ? esc(arg) : ""}"></div>
          <div class="field" data-rule="clock"><label for="sched-edit-time">${t("时间（北京时间 UTC+8）")}</label><input id="sched-edit-time" type="time" value="${pad2(d.hour)}:${pad2(d.minute)}" /></div>
          <div class="field" data-rule="weekly">
            <label>${t("重复星期")}</label>
            <div class="weekday-strip">
              ${[1, 2, 3, 4, 5, 6, 7].map((day) => `<button type="button" class="wd-cell ${wds.has(day) ? "active" : ""}" data-wd="${day}" aria-pressed="${wds.has(day)}">${dayNames[day]}</button>`).join("")}
            </div>
          </div>
          ${d.forBot ? `<div class="pref-row sched-all-link-row">
            <span class="pref-hint">${t("需要管理共享计划或批量定时？", "Need shared schedules or bulk timing?")}</span>
            <button type="button" id="btn-sched-open-all" class="btn btn-ghost">${t("管理全部计划", "Manage all schedules")} ${icon("chevronRight", 13)}</button>
          </div>` : `<div class="field">
            <div class="sched-target-head">
              <label for="sched-bot-search">${t("目标 Bots（支持多选）")}</label>
              <div class="sched-target-tools">
                <button type="button" id="btn-sched-select-all" class="btn btn-ghost">${t("全选", "Select all")}</button>
                <button type="button" id="btn-sched-clear-all" class="btn btn-ghost">${t("清空", "Clear")}</button>
              </div>
            </div>
            <input id="sched-bot-search" type="search" class="sched-bot-search" placeholder="${esc(t("搜索 Bot 名称…", "Filter Bots by name…"))}" />
            <div class="check-list sched-bot-list">
              ${state.bots
                .map(
                  (b) => `
                <div class="check-option" data-sched-bot-row data-bot-name="${esc(b.name.toLowerCase())}">
                  <div style="min-width:0;flex:1">
                    <div style="white-space:nowrap;overflow:hidden;text-overflow:ellipsis" title="${esc(b.name)}">${esc(b.name)}</div>
                    <div style="font-size:12px;color:var(--ink-muted)">${esc(botTypeLabel(b.bot_type))}${b.enabled ? "" : ` · ${t("已暂停")}`}</div>
                  </div>
                  <label class="switch">
                    <input type="checkbox" class="sched-bot-chk" value="${esc(b.id)}" ${targetBots.has(b.id) ? "checked" : ""} />
                    <span class="slider"></span>
                  </label>
                </div>`
                )
                .join("")}
            </div>
          </div>`}
          <div class="pref-row">
            <span class="pref-label">${t("启用定时")}</span>
            <label class="switch">
              <input id="sched-edit-enabled" type="checkbox" ${d.enabled ? "checked" : ""} />
              <span class="slider"></span>
            </label>
          </div>
          <div id="sched-modal-error" class="sev-crit sched-modal-error" role="alert"></div>
        </div>
        <div class="sheet-footer sched-sheet-footer">
          <div id="sched-footer-summary" class="sched-footer-summary num"></div>
          <div class="sched-footer-btns">
            <button id="btn-cancel-sched-modal-2" class="btn btn-ghost">${t("取消")}</button>
            <button id="btn-save-sched" class="btn btn-primary">${t("保存计划")}</button>
          </div>
        </div>
      </div>
    </div>
  `;
}

export function bindScheduleEvents(): void {
  const kind = document.querySelector<HTMLSelectElement>("#rule-kind");
  if (!kind) return;
  const errorEl = document.getElementById("sched-modal-error");
  const summaryEl = document.getElementById("sched-footer-summary");

  const readModalState = () => {
    const time = (document.getElementById("sched-edit-time") as HTMLInputElement)?.value || "09:00";
    const [hStr, mStr] = time.split(":");
    const parsedHour = Number.parseInt(hStr ?? "", 10);
    const parsedMinute = Number.parseInt(mStr ?? "", 10);
    const hour = Number.isFinite(parsedHour) && parsedHour >= 0 && parsedHour <= 23 ? parsedHour : 9;
    const minute = Number.isFinite(parsedMinute) && parsedMinute >= 0 && parsedMinute <= 59 ? parsedMinute : 0;
    const enabled = (document.getElementById("sched-edit-enabled") as HTMLInputElement)?.checked ?? true;
    const weekdays = Array.from(document.querySelectorAll<HTMLButtonElement>("[data-wd].active")).map((b) =>
      Number(b.dataset.wd),
    );
    const botIds = state.scheduleModal?.forBot
      ? state.scheduleModal.botIds
      : Array.from(document.querySelectorAll<HTMLInputElement>(".sched-bot-chk"))
          .filter((c) => c.checked)
          .map((c) => c.value);
    const val = (key: string) => document.querySelector<HTMLInputElement | HTMLSelectElement>("#rule-" + key)?.value ?? "";
    const arg =
      kind.value === "interval"
        ? String(Number(val("every")) * Number(val("unit")))
        : kind.value === "monthly"
          ? val("day")
          : kind.value === "once"
            ? val("once")
            : val("cron").trim();
    const recurrence = kind.value ? `${kind.value}:${arg}` : "";
    return { hour, minute, enabled, weekdays, botIds, recurrence };
  };

  const updateSummary = () => {
    const cur = readModalState();
    const preview = previewScheduleTrigger({
      recurrence: cur.recurrence,
      hour: cur.hour,
      minute: cur.minute,
      weekdays: cur.weekdays,
      enabled: cur.enabled,
      botCount: cur.botIds.length,
    });
    const parts: string[] = [];
    if (!state.scheduleModal?.forBot) {
      parts.push(
        state.language === "en-US" ? `${cur.botIds.length} selected` : `已选 ${cur.botIds.length} 个`,
      );
    }
    parts.push(preview.cadence);
    if (!cur.enabled) {
      parts.push(t("已暂停"));
    } else if (preview.invalidReason) {
      parts.push(t("待完善", "Incomplete"));
    } else if (cur.botIds.length === 0) {
      parts.push(t("未选目标将暂停", "Will save paused"));
    } else if (preview.nextRun) {
      parts.push(`${t("下次")} ${preview.nextRun}`);
    }
    if (summaryEl) summaryEl.textContent = parts.join(" · ");
    if (errorEl && errorEl.textContent && !preview.invalidReason) errorEl.textContent = "";
  };

  const sync = () => {
    document.querySelectorAll<HTMLElement>("[data-rule]").forEach((el) => {
      const target = kind.value || "weekly";
      el.hidden = el.dataset.rule === "clock" ? !["weekly", "monthly"].includes(target) : target !== el.dataset.rule;
    });
    updateSummary();
  };
  kind.onchange = sync;

  const closeSchedModal = () => {
    state.scheduleModal = null;
    requestRender();
  };
  document.getElementById("btn-cancel-sched-modal")?.addEventListener("click", closeSchedModal);
  document.getElementById("btn-cancel-sched-modal-2")?.addEventListener("click", closeSchedModal);
  document.getElementById("btn-sched-open-all")?.addEventListener("click", () => {
    state.scheduleModal = null;
    state.center = { kind: "automations" };
    state.inspectorCollapsed = true;
    requestRender();
  });

  document.querySelectorAll<HTMLButtonElement>("[data-wd]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const active = btn.classList.toggle("active");
      btn.setAttribute("aria-pressed", String(active));
      updateSummary();
    });
  });

  for (const id of ["sched-edit-time", "sched-edit-enabled", "rule-every", "rule-unit", "rule-day", "rule-once", "rule-cron"]) {
    document.getElementById(id)?.addEventListener("input", updateSummary);
    document.getElementById(id)?.addEventListener("change", updateSummary);
  }
  document.querySelectorAll<HTMLInputElement>(".sched-bot-chk").forEach((chk) => {
    chk.addEventListener("change", updateSummary);
  });

  const botSearch = document.getElementById("sched-bot-search") as HTMLInputElement | null;
  botSearch?.addEventListener("input", () => {
    const q = botSearch.value.trim().toLowerCase();
    document.querySelectorAll<HTMLElement>("[data-sched-bot-row]").forEach((row) => {
      const name = row.dataset.botName ?? "";
      row.hidden = Boolean(q && !name.includes(q));
    });
  });
  document.getElementById("btn-sched-select-all")?.addEventListener("click", () => {
    document.querySelectorAll<HTMLElement>("[data-sched-bot-row]").forEach((row) => {
      if (row.hidden) return;
      const chk = row.querySelector<HTMLInputElement>(".sched-bot-chk");
      if (chk) chk.checked = true;
    });
    updateSummary();
  });
  document.getElementById("btn-sched-clear-all")?.addEventListener("click", () => {
    document.querySelectorAll<HTMLElement>("[data-sched-bot-row]").forEach((row) => {
      if (row.hidden) return;
      const chk = row.querySelector<HTMLInputElement>(".sched-bot-chk");
      if (chk) chk.checked = false;
    });
    updateSummary();
  });

  sync();

  document.getElementById("btn-save-sched")?.addEventListener("click", async () => {
    const id = (document.getElementById("sched-edit-id") as HTMLInputElement)?.value.trim() || "";
    const name = (document.getElementById("sched-edit-name") as HTMLInputElement)?.value.trim();
    if (!name) {
      if (errorEl) errorEl.textContent = t("请填写计划名称", "Enter a schedule name");
      return;
    }
    const cur = readModalState();
    const preview = previewScheduleTrigger({
      recurrence: cur.recurrence,
      hour: cur.hour,
      minute: cur.minute,
      weekdays: cur.weekdays,
      enabled: cur.enabled,
      botCount: cur.botIds.length,
    });

    if (!kind.value && cur.weekdays.length === 0 && cur.enabled) {
      if (errorEl) {
        errorEl.textContent =
          preview.invalidReason ??
          t("请至少选择一天，或关闭「启用定时」保存为暂停", "Select at least one weekday, or disable to save paused");
      }
      return;
    }
    if (cur.enabled && preview.invalidReason) {
      if (errorEl) errorEl.textContent = preview.invalidReason;
      return;
    }

    const finalEnabled = cur.botIds.length > 0 && (Boolean(kind.value) || cur.weekdays.length > 0) ? cur.enabled : false;
    try {
      state.schedules = await api.upsertSchedule({
        recurrence: cur.recurrence,
        id,
        name,
        enabled: finalEnabled,
        hour: cur.hour,
        minute: cur.minute,
        weekdays: cur.weekdays,
        botIds: cur.botIds,
      });
      state.scheduleModal = null;
      notify(
        !kind.value && cur.weekdays.length === 0
          ? state.language === "en-US"
            ? `Saved "${name}" as paused (no weekdays selected)`
            : `未选择重复星期，计划「${name}」已保存为暂停`
          : cur.botIds.length === 0
            ? state.language === "en-US"
              ? `Saved "${name}" as paused (no target Bots selected)`
              : `未选择目标 Bot，计划「${name}」已保存并自动暂停`
            : state.language === "en-US"
              ? `Saved schedule "${name}"`
              : `定时计划「${name}」已保存`,
      );
      requestRender();
    } catch (err) {
      if (errorEl) errorEl.textContent = `${t("保存失败", "Save failed")}: ${err}`;
    }
  });
}
