import {
  api,
  type AppSettings,
  type Finding,
  type PromptProfile,
} from "./api";
import {
  openScheduleContextMenu,
  openScheduleModalFor,
  refreshWorkspace,
  runSchedule,
} from "./actions";
import { esc } from "./bot-fields";
import { t } from "./i18n";
import { botTypeLabel, icon } from "./icons";
import {
  activeBot,
  collectAttentionItems,
  DAILY_WEEKDAYS,
  formatWeekdays,
  helpPanel,
  helpToggle,
  notify,
  pad2,
  renderTierBadge,
  requestRender,
  state,
} from "./state";

const PROMPT_PURPOSES: Array<{ value: string; label: string }> = [
  { value: "summary", label: "漏洞摘要（漏洞雷达）" },
  { value: "brief", label: "定时简报（AI 简报）" },
  { value: "agent", label: "Agent 交付规范（Agent 数据源）" },
];

export function promptRow(profile: PromptProfile, index: number): string {
  return `<div class="conn-row prompt-row" data-prompt-idx="${index}" data-prompt-id="${esc(profile.id)}">
    <div style="display:grid;grid-template-columns:1fr 1fr;gap:10px">
      <div class="field" style="margin:0"><label>名称</label><input class="prompt-name" type="text" value="${esc(profile.name)}" placeholder="例如 安全摘要·严格版" /></div>
      <div class="field" style="margin:0"><label>用途</label>
        <select class="prompt-purpose">
          ${PROMPT_PURPOSES.map(
            (p) => `<option value="${p.value}" ${profile.purpose === p.value ? "selected" : ""}>${p.label}</option>`
          ).join("")}
        </select>
      </div>
    </div>
    <div class="field" style="margin-top:8px"><label>正文</label>
      <textarea class="prompt-text" rows="6" placeholder="留空表示沿用内置默认">${esc(profile.text)}</textarea>
    </div>
    <button class="btn btn-ghost" data-del-prompt="${index}">${icon("trash", 13)}<span>删除这套提示词</span></button>
  </div>`;
}

export function renderCenterSearch(): string {
  const q = state.searchQuery.trim().toLowerCase();
  const matchedBots = state.bots.filter(
    (b) => !q || b.name.toLowerCase().includes(q) || b.description.toLowerCase().includes(q)
  );
  const matchedVulns: Array<{ botId: string; botName: string; id: string; title: string; sev: string; key: string }> = [];
  for (const b of state.bots) {
    const run = state.latestRuns[b.id];
    if (run?.digest) {
      for (const e of run.digest.items) {
        const id = e.vuln.cve_id ?? e.vuln.canonical_key;
        if (!q || id.toLowerCase().includes(q) || e.vuln.title.toLowerCase().includes(q)) {
          matchedVulns.push({ botId: b.id, botName: b.name, id, title: e.vuln.title, sev: e.vuln.severity, key: e.vuln.canonical_key });
        }
      }
    }
  }

  return `
    <div class="timeline-wrap">
      <div class="field" style="margin-bottom:18px">
        <input id="input-global-search" type="text" value="${esc(state.searchQuery)}" placeholder="${esc(t("搜索 Bot 名称、CVE 编号或标题..."))}" autofocus />
      </div>
      <div class="insp-section">
        <h3 class="insp-section-title">${t("匹配的 Bots")} (${matchedBots.length})</h3>
        <div class="finding-stream">
          ${matchedBots
            .map(
              (b) => `
            <div class="finding-row" data-select-bot="${esc(b.id)}">
              <div class="finding-main">
                <div class="finding-title">${esc(b.name)} ${renderTierBadge(b.bot_type)}</div>
                <div class="finding-sub">${esc(b.description || botTypeLabel(b.bot_type))}</div>
              </div>
              <span class="mono-pill">${esc(botTypeLabel(b.bot_type))}</span>
            </div>`
            )
            .join("")}
        </div>
      </div>
      ${
        matchedVulns.length > 0
          ? `<div class="insp-section">
              <h3 class="insp-section-title">${t("最新运行结果")} (${matchedVulns.length})</h3>
              <div class="finding-stream">
                ${matchedVulns
                  .slice(0, 20)
                  .map(
                    (v) => `
                  <div class="finding-row" data-jump-finding-bot="${esc(v.botId)}" data-jump-finding-key="${esc(v.key)}">
                    <div class="finding-main">
                      <div class="finding-head"><span class="mono-pill">${esc(v.id)}</span><span style="color:var(--ink-muted);font-size:var(--fs-sm)">${esc(v.botName)}</span></div>
                      <div class="finding-title">${esc(v.title)}</div>
                    </div>
                  </div>`
                  )
                  .join("")}
              </div>
            </div>`
          : ""
      }
    </div>
  `;
}

export function renderCenterNeedsYou(): string {
  const items = collectAttentionItems();
  const otherFindings: Finding[] = [];
  for (const [botId, run] of Object.entries(state.latestRuns)) {
    const raw = (run.output?.payload as Record<string, unknown> | undefined)?.findings;
    if (!Array.isArray(raw)) continue;
    for (const f of raw as Finding[]) {
      if (f.severity !== "critical" && f.severity !== "high") {
        otherFindings.push({ ...f, bot_id: f.bot_id || botId });
      }
    }
  }
  const rank = (s: string) => ({ medium: 3, low: 2, info: 1 })[s] ?? 0;
  otherFindings.sort((a, b) => rank(b.severity) - rank(a.severity));

  return `
    <div class="timeline-wrap">
      <h2 style="margin:0 0 6px;font-size:18px;font-weight:600">${t("待关注")}</h2>
      <p style="margin:0 0 18px;font-size:var(--fs-sm);color:var(--ink-muted)">${t("汇集全部 Bot 需要处理的高危漏洞、异常状态与故障。")}</p>
      ${
        items.length === 0
          ? `<div class="empty-state">${t("当前所有 Bot 运行平稳，暂无待处理告警。")}</div>`
          : `<div class="finding-stream">
              ${items
                .map(
                  (it) => `
                <div class="finding-row" data-jump-attn-bot="${esc(it.botId)}" data-jump-attn-fid="${esc(it.findingId ?? "")}">
                  <div class="finding-main">
                    <div class="finding-head">
                      <span class="sev-crit" style="font-size:var(--fs-sm);font-weight:600">${esc(it.tag)}</span>
                      <span class="mono-pill">${esc(it.botName)}</span>
                    </div>
                    <div class="finding-title">${esc(it.title)}</div>
                  </div>
                  <span style="color:var(--ink-muted)">${icon("chevronRight", 15)}</span>
                </div>`
                )
                .join("")}
            </div>`
      }
      ${
        otherFindings.length
          ? `<details class="task-details" style="margin-top:20px">
              <summary>${t("其他观察结论")} (${otherFindings.length})</summary>
              <div class="finding-stream" style="margin-top:8px">
                ${otherFindings
                  .map(
                    (f) => `
                  <div class="finding-row" data-jump-attn-bot="${esc(f.bot_id)}" data-jump-attn-fid="observation:${esc(f.id)}">
                    <div class="finding-main">
                      <div class="finding-head">
                        <span class="mono-pill">${esc(f.severity.toUpperCase())}</span>
                        <span class="mono-pill">${(f.confidence * 100).toFixed(0)}%</span>
                        <span class="tier-badge ${f.provenance === "agent" ? "reasoning" : "deterministic"}">${f.provenance === "agent" ? t("模型裁决") : t("规则判定")}</span>
                        <span class="code-id" style="color:var(--ink-muted);font-size:11px">${esc(f.bot_id)}</span>
                      </div>
                      <div class="finding-title">${esc(f.title)}</div>
                      <div class="finding-sub">${esc(f.summary || f.subject)}</div>
                    </div>
                  </div>`
                  )
                  .join("")}
              </div>
            </details>`
          : ""
      }
    </div>
  `;
}

export function renderCenterAutomations(): string {
  const listHtml =
    state.schedules.length === 0
      ? `<div class="empty-state">${t("暂无定时计划，点击右上角「新建计划」创建。")}</div>`
      : `<div class="sched-list">
          ${state.schedules
            .map((s) => {
              const targets = s.bot_ids
                .map((bid) => state.bots.find((b) => b.id === bid)?.name ?? bid)
                .join("、");
              const nextText =
                s.enabled && s.next_run_at
                  ? `${t("下次")} <span class="num">${esc(s.next_run_at.slice(5, 16).replace("T", " "))}</span>`
                  : `<span>${t("已暂停")}</span>`;
              return `
                <div class="sched-item ${s.enabled ? "" : "paused"}" data-select-sched="${esc(s.id)}">
                  <div style="min-width:0">
                    <div class="num" style="font-size:20px;font-weight:600;letter-spacing:-0.02em">${pad2(s.hour)}:${pad2(s.minute)}</div>
                    <div style="font-weight:500;margin-top:2px">${esc(s.name)}</div>
                    <div style="font-size:var(--fs-sm);color:var(--ink-muted);margin-top:2px">
                      ${esc(formatWeekdays(s.weekdays))} · ${nextText}
                    </div>
                    <div style="font-size:var(--fs-sm);color:var(--ink-secondary);margin-top:4px">${esc(targets || t("未选择 Bot"))}</div>
                  </div>
                  <div style="display:flex;align-items:center;gap:8px;flex-shrink:0">
                    <button class="icon-btn" data-edit-sched="${esc(s.id)}" title="${esc(t("编辑计划"))}">${icon("sliders", 14)}</button>
                    <button class="icon-btn" data-run-sched="${esc(s.id)}" title="${esc(t("立即运行"))}">${icon("play", 14)}</button>
                    <label class="switch sched-switch-wrap">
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
      <div style="display:flex;align-items:flex-start;justify-content:space-between;gap:12px;margin-bottom:18px">
        <div>
          <h2 style="margin:0 0 4px;font-size:18px;font-weight:600">${t("定时计划")}</h2>
          <p style="margin:0;font-size:var(--fs-sm);color:var(--ink-muted)">${t("查看、编辑和执行定时计划。")}</p>
        </div>
        <button id="btn-new-sched" class="btn btn-primary">${icon("plus", 14)}<span>${t("新建计划")}</span></button>
      </div>
      ${listHtml}
    </div>
  `;
}

export function renderScheduleModal(): string {
  const d = state.scheduleModal;
  if (!d) return "";
  const wds = new Set(d.weekdays);
  const targetBots = new Set(d.botIds);
  const dayNames = ["", "一", "二", "三", "四", "五", "六", "日"];
  return `
    <div class="sheet-backdrop">
      <div class="sheet">
        <div class="sheet-header">
          <h2 class="sheet-title">${d.forBot ? "运行时间" : d.id ? "编辑定时计划" : "新建定时计划"}</h2>
          <button id="btn-cancel-sched-modal" class="icon-btn">${icon("x", 16)}</button>
        </div>
        <div class="sheet-body">
          <input id="sched-edit-id" type="hidden" value="${esc(d.id)}" />
          ${d.forBot
            ? `<input id="sched-edit-name" type="hidden" value="${esc(d.name)}" />`
            : `<div class="field"><label for="sched-edit-name">名称</label><input id="sched-edit-name" type="text" value="${esc(d.name)}" /></div>`}
          <div class="field"><label>时间（北京时间 UTC+8）</label><input id="sched-edit-time" type="time" value="${pad2(d.hour)}:${pad2(d.minute)}" /></div>
          <div class="field">
            <label>重复星期</label>
            <div class="weekday-strip">
              ${[1, 2, 3, 4, 5, 6, 7].map((day) => `<button type="button" class="wd-cell ${wds.has(day) ? "active" : ""}" data-wd="${day}">${dayNames[day]}</button>`).join("")}
            </div>
          </div>
          ${d.forBot ? "" : `<div class="field">
            <label>目标 Bots（支持多选）</label>
            <div class="check-list">
              ${state.bots
                .map(
                  (b) => `
                <div class="check-option">
                  <div style="min-width:0;flex:1">
                    <div style="white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${esc(b.name)}</div>
                    <div style="font-size:12px;color:var(--ink-muted)">${esc(botTypeLabel(b.bot_type))}</div>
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
            <span class="pref-label">启用定时</span>
            <label class="switch">
              <input id="sched-edit-enabled" type="checkbox" ${d.enabled ? "checked" : ""} />
              <span class="slider"></span>
            </label>
          </div>
        </div>
        <div class="sheet-footer">
          <button id="btn-cancel-sched-modal-2" class="btn btn-ghost">取消</button>
          <button id="btn-save-sched" class="btn btn-primary">保存计划</button>
        </div>
      </div>
    </div>
  `;
}

export function renderCenterGlobalSettings(): string {
  const s = state.settings;
  if (!s) return `<div class="empty-state">加载中...</div>`;
  const prompts = s.prompt_profiles ?? [];
  return `
    <div class="timeline-wrap" style="max-width:640px">
      <h2 style="margin:0 0 6px;font-size:18px;font-weight:600">${t("全局设置")}</h2>
      <p style="margin:0 0 20px;font-size:var(--fs-sm);color:var(--ink-muted)">工作台共享出口代理与 SSRF 安全边界，具体业务参数配置在各 Bot 的 Connectors 与 Files 中。</p>
      <div class="field"><label>HTTPS 出口代理（例如 http://127.0.0.1:7890）</label><input id="glob-proxy" type="text" value="${esc(s.egress_proxy_url)}" /></div>
      <div class="field">
        <label><input id="glob-proxy-filters" type="checkbox" ${s.proxy_filters_destinations ? "checked" : ""} /> 代理限制私网目标</label>
        <span class="pref-hint">代理解析域名时，仅在代理已配置为阻止访问私网和环回地址的情况下启用。</span>
      </div>
      <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
        <div class="field"><label>默认 HTTP 超时（秒）</label><input id="glob-timeout" type="number" min="3" max="120" value="${s.http_timeout_seconds}" /></div>
        <div class="field"><label>每个 Bot 自动保留历史条数（0 不限制）</label><input id="glob-max-runs" type="number" min="0" max="500" value="${s.max_runs_per_bot ?? 30}" /></div>
      </div>
      <div class="pref-row">
        <div>
          <div class="pref-label">允许访问内网或环回地址</div>
          <div class="pref-hint">默认关闭防 SSRF ${helpToggle("ssrf-help")}</div>
          ${helpPanel("ssrf-help", "默认关闭私网访问以防 SSRF。仅当 Bot 需要监控内网自建服务时开启。")}
        </div>
        <label class="switch">
          <input id="glob-private" type="checkbox" ${s.allow_private_network ? "checked" : ""} />
          <span class="slider"></span>
        </label>
      </div>

      <div style="margin-top:26px;padding-top:18px;border-top:1px solid var(--hairline)">
        <h3 style="margin:0 0 10px;font-size:15px;font-weight:600">${t("后台保活与锁屏值守")}</h3>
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
          <label>${t("唤醒后漏跑补执行窗口（小时，0=不补跑）")}</label>
          <input id="glob-catch-up-hours" type="number" min="0" max="48" value="${s.schedule_catch_up_hours ?? 6}" />
        </div>
      </div>

      <div style="margin-top:26px;padding-top:18px;border-top:1px solid var(--hairline)">
        <h3 style="margin:0 0 4px;font-size:15px;font-weight:600">提示词</h3>
        <p style="margin:0 0 12px;font-size:var(--fs-sm);color:var(--ink-muted)">
          Bot 侧只选用哪一套，正文只在这里维护。留空正文表示沿用内置默认，等于不用这套。
        </p>
        <div id="prompt-list">${prompts.map((profile, index) => promptRow(profile, index)).join("")}</div>
        ${prompts.length === 0 ? `<div class="pref-hint" style="margin-bottom:10px">还没有自定义提示词。不配置也能跑 —— 各类型会用它自带的默认提示词。</div>` : ""}
        <button id="btn-add-prompt" class="btn btn-ghost">${icon("plus", 12)}<span>添加提示词</span></button>
      </div>

      <div style="margin-top:14px">
        <button id="btn-save-global-settings" class="btn btn-primary">保存全局设置</button>
      </div>
      <div style="margin-top:28px;padding-top:18px;border-top:1px solid var(--hairline)">
        <div class="pref-row">
          <div>
            <div class="pref-label">SQLite 本地存储</div>
            <div class="pref-hint code-id">${esc(state.status?.db_path ?? "")}</div>
          </div>
          <button id="btn-open-reports-2" class="btn">${icon("folder", 14)}<span>报告目录</span></button>
        </div>
      </div>
    </div>
  `;
}

export function bindViewsEvents(): void {
  document.getElementById("input-global-search")?.addEventListener("input", (ev) => {
    state.searchQuery = (ev.target as HTMLInputElement).value;
    requestRender();
    const inp = document.getElementById("input-global-search") as HTMLInputElement | null;
    if (inp) {
      inp.focus();
      inp.setSelectionRange(inp.value.length, inp.value.length);
    }
  });
  document.querySelectorAll<HTMLElement>("[data-jump-finding-bot]").forEach((el) => {
    el.addEventListener("click", () => {
      state.center = { kind: "bot", botId: el.dataset.jumpFindingBot! };
      state.expandedFindingId = `vuln:${el.dataset.jumpFindingKey!}`;
      state.inspectorCollapsed = true;
      requestRender();
    });
  });
  document.querySelectorAll<HTMLElement>("[data-jump-attn-bot]").forEach((el) => {
    el.addEventListener("click", () => {
      state.center = { kind: "bot", botId: el.dataset.jumpAttnBot! };
      state.expandedFindingId = el.dataset.jumpAttnFid || null;
      state.inspectorCollapsed = true;
      requestRender();
    });
  });

  document.getElementById("btn-new-sched")?.addEventListener("click", () => {
    state.scheduleModal = {
      id: "",
      name: "每日巡检任务",
      enabled: true,
      hour: 9,
      minute: 0,
      weekdays: [...DAILY_WEEKDAYS],
      botIds: state.bots.filter((b) => b.enabled).map((b) => b.id),
    };
    requestRender();
  });
  const closeSchedModal = () => {
    state.scheduleModal = null;
    requestRender();
  };
  document.getElementById("btn-cancel-sched-modal")?.addEventListener("click", closeSchedModal);
  document.getElementById("btn-cancel-sched-modal-2")?.addEventListener("click", closeSchedModal);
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
      try {
        state.schedules = await api.toggleSchedule(chk.dataset.id!, chk.checked);
        notify(chk.checked ? "定时计划已启用" : "定时计划已暂停");
        requestRender();
      } catch (err) {
        notify(`切换失败: ${err}`);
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
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      await runSchedule(btn.dataset.runSched!);
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-wd]").forEach((btn) => {
    btn.addEventListener("click", () => btn.classList.toggle("active"));
  });
  document.getElementById("btn-save-sched")?.addEventListener("click", async () => {
    const id = (document.getElementById("sched-edit-id") as HTMLInputElement)?.value.trim() || "";
    const name = (document.getElementById("sched-edit-name") as HTMLInputElement)?.value.trim();
    const time = (document.getElementById("sched-edit-time") as HTMLInputElement)?.value || "09:00";
    const rawEnabled = (document.getElementById("sched-edit-enabled") as HTMLInputElement)?.checked ?? true;
    const weekdays = Array.from(document.querySelectorAll<HTMLButtonElement>("[data-wd].active")).map((b) => Number(b.dataset.wd));
    const botIds = state.scheduleModal?.forBot
      ? state.scheduleModal.botIds
      : Array.from(document.querySelectorAll<HTMLInputElement>(".sched-bot-chk")).filter((c) => c.checked).map((c) => c.value);
    if (!name) {
      notify("请填写计划名称");
      return;
    }
    const [hStr, mStr] = time.split(":");
    const parsedHour = Number.parseInt(hStr ?? "", 10);
    const parsedMinute = Number.parseInt(mStr ?? "", 10);
    const hour = Number.isFinite(parsedHour) && parsedHour >= 0 && parsedHour <= 23 ? parsedHour : 9;
    const minute = Number.isFinite(parsedMinute) && parsedMinute >= 0 && parsedMinute <= 59 ? parsedMinute : 0;
    const finalEnabled = botIds.length > 0 ? rawEnabled : false;
    try {
      state.schedules = await api.upsertSchedule({
        id,
        name,
        enabled: finalEnabled,
        hour,
        minute,
        weekdays: weekdays.length > 0 ? weekdays : [...DAILY_WEEKDAYS],
        botIds,
      });
      state.scheduleModal = null;
      notify(botIds.length === 0 ? `未选择目标 Bot，计划「${name}」已保存并自动暂停` : `定时计划「${name}」已保存`);
      requestRender();
    } catch (err) {
      notify(`保存失败: ${err}`);
    }
  });

  document.getElementById("btn-add-prompt")?.addEventListener("click", () => {
    const list = document.getElementById("prompt-list");
    if (!list) return;
    const index = list.querySelectorAll(".prompt-row").length;
    const blank: PromptProfile = { id: `prompt_${Math.random().toString(36).slice(2, 10)}`, name: "", purpose: "summary", text: "" };
    list.insertAdjacentHTML("beforeend", promptRow(blank, index));
  });
  document.querySelectorAll<HTMLButtonElement>("[data-del-prompt]").forEach((button) => {
    button.addEventListener("click", () => button.closest(".prompt-row")?.remove());
  });
  document.getElementById("btn-save-global-settings")?.addEventListener("click", async () => {
    if (!state.settings) return;
    const rawMaxRuns = Number.parseInt((document.getElementById("glob-max-runs") as HTMLInputElement)?.value ?? "30", 10);
    const promptProfiles: PromptProfile[] = Array.from(document.querySelectorAll<HTMLElement>(".prompt-row"))
      .map((row, index) => ({
        id: row.dataset.promptId || `prompt_${index}_${Math.random().toString(36).slice(2, 8)}`,
        name: row.querySelector<HTMLInputElement>(".prompt-name")?.value.trim() ?? "",
        purpose: row.querySelector<HTMLSelectElement>(".prompt-purpose")?.value ?? "summary",
        text: row.querySelector<HTMLTextAreaElement>(".prompt-text")?.value ?? "",
      }))
      .filter((profile) => profile.text.trim() !== "");
    const rawCatchUp = Number.parseInt((document.getElementById("glob-catch-up-hours") as HTMLInputElement)?.value ?? "6", 10);
    const next: AppSettings = {
      ...state.settings,
      egress_proxy_url: (document.getElementById("glob-proxy") as HTMLInputElement)?.value.trim() ?? "",
      proxy_filters_destinations: document.querySelector<HTMLInputElement>("#glob-proxy-filters")?.checked ?? false,
      http_timeout_seconds: Math.max(3, Number((document.getElementById("glob-timeout") as HTMLInputElement)?.value || 20)),
      max_runs_per_bot: Number.isFinite(rawMaxRuns) && rawMaxRuns >= 0 ? rawMaxRuns : 30,
      allow_private_network: (document.getElementById("glob-private") as HTMLInputElement)?.checked ?? false,
      keep_awake_while_running: (document.getElementById("glob-keep-awake-run") as HTMLInputElement)?.checked ?? true,
      keep_awake_on_ac_watch: (document.getElementById("glob-keep-awake-watch") as HTMLInputElement)?.checked ?? false,
      schedule_catch_up_hours: Number.isFinite(rawCatchUp) && rawCatchUp >= 0 ? Math.min(48, rawCatchUp) : 6,
      prompt_profiles: promptProfiles,
    };
    try {
      const saved = await api.saveSettings(next);
      state.settings = saved.settings;
      state.scheduler = saved.scheduler;
      state.botRunsCache = {};
      await refreshWorkspace();
      const b = activeBot();
      if (b) state.botRunsCache[b.id] = await api.getBotRuns(b.id, 25);
      notify("全局设置已保存");
      requestRender();
    } catch (err) {
      notify(`保存失败: ${err}`);
    }
  });
}
