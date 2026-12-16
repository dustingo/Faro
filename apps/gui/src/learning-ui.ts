import { api, type LearningStat, type LearnedSkill, type SkillDraft } from "./api";
import { icon, renderBotAvatar, botTypeLabel } from "./icons";
import { markDialogReady, prepareSmoothDialog } from "./modal-motion";
import { showBot } from "./actions";
import { esc } from "./bot-fields";
import { t, tf } from "./i18n";
import { requestRender, runStatusLabel, state, type LocalModel } from "./state";
import { pickModel, modelName } from "./model-picker";
import {
  recommendation,
  buildSkillPrompt,
  buildCliPrompt,
  slugifyLearningName,
  summarizeEvidence,
  type CliInterpreter,
} from "./learning";
import { openCliDraftDialog } from "./learning-cli";
import "./learning.css";

let stats: LearningStat[] = [];
let skills: LearnedSkill[] = [];
let error = "";
let tab = 0;
let lastEntries: typeof state.entries | undefined;
let generation = 0;
let loading = false;

export function syncLearning(force = false) {
  if (!force && lastEntries === state.entries) return;
  lastEntries = state.entries;
  const token = ++generation;
  loading = true;
  error = "";
  void Promise.all([api.learningStats(), api.skills()]).then(([rows, assets]) => {
    if (token === generation) {
      stats = rows;
      [skills] = assets;
      error = assets[1].join(" · ");
    }
  }).catch((err) => {
    if (token === generation) error = String(err);
  }).finally(() => {
    if (token !== generation) return;
    loading = false;
    if (state.center.kind === "learning") requestRender();
  });
}

function taskRow(row: LearningStat) {
  const { candidate, label } = recommendation(row, skills);
  const bot = state.bots.find((b) => b.id === row.bot_id);
  const id = esc(row.bot_id);
  const rateText = row.runs ? `${Math.round((row.successful_runs / row.runs) * 100)}%` : "—";
  const runsText = state.language === "en-US" ? `${row.runs} runs` : `${row.runs} 次`;
  const daysText = state.language === "en-US" ? `${row.active_days}d` : `${row.active_days} 天`;
  const matchedSummary =
    state.language === "en-US"
      ? `Current version ${row.matched_ok}/${row.matched} ok · ${row.matched_days}d`
      : `当前版本 ${row.matched_ok}/${row.matched} 成功 · ${row.matched_days} 天`;
  const compactStats = `${runsText} · ${daysText} · ${rateText}`;

  return `<tr>
    <td class="learn-bot-cell">
      <button class="learn-open" data-learn-bot="${id}" title="${esc(row.bot_name)}">
        ${renderBotAvatar(bot?.config.avatar, 30)}
        <span class="learn-open-text">
          <strong>${esc(row.bot_name)}</strong>
          <small class="learn-type-sub">${esc(botTypeLabel(row.bot_type))}</small>
          <small class="learn-compact-meta num">${esc(compactStats)}</small>
        </span>
      </button>
    </td>
    <td class="learn-col-runs num">${esc(runsText)}<small>${esc(daysText)}</small></td>
    <td class="learn-col-rate num">${esc(rateText)}</td>
    <td class="learn-col-avg num">${row.average_seconds == null ? "—" : `${row.average_seconds.toFixed(1)}s`}</td>
    <td class="learn-status-cell ${candidate ? "learn-ready" : ""}">
      <div>${esc(t(label))}</div>
      <small>${esc(matchedSummary)}</small>
    </td>
    <td class="learn-action-cell">
      <button class="btn ${candidate ? "btn-primary" : "btn-ghost"}" data-learn-start="${id}" ${bot?.last_run_at || row.runs ? "" : "disabled"}>
        ${t("开始学习", "Learn")}
      </button>
    </td>
  </tr>`;
}

const destinations: Record<string, string[]> = {
  agents: ["codex", "gemini", "pi"],
  claude: ["claude"],
};

const groupLabels: Record<string, { zh: string; en: string }> = {
  agents: { zh: "通用 Agent 目录（Codex / Gemini / Pi）", en: "Shared Agents (Codex / Gemini / Pi)" },
  claude: { zh: "Claude Code 目录", en: "Claude Code" },
};

function skillRow(s: LearnedSkill) {
  const sourceBot = state.bots.find((b) => b.id === s.draft.bot_id);
  const sourceLabel = sourceBot ? sourceBot.name : s.draft.bot_id || t("未知来源", "Unknown source");
  const runsList = s.draft.runs.map((n) => "#" + Number(n)).join(" · ");

  return `<section class="learn-skill" data-skill="${esc(s.draft.name)}">
    <header class="learn-skill-head">
      <div class="learn-skill-title-wrap">
        <strong>${esc(s.draft.name)}</strong>
        <span class="mono-pill">v${s.number}</span>
        <span class="learn-skill-source">${t("来源 Bot", "Source")}: ${esc(sourceLabel)}</span>
      </div>
      <div class="learn-skill-actions">
        <button class="btn btn-ghost" data-edit>${t("查看与编辑", "Edit")}</button>
        ${s.number > 1 ? `<button class="btn btn-ghost" data-history>${icon("history", 13)}<span>${t("版本记录", "Versions")}</span></button>` : ""}
      </div>
    </header>
    ${s.draft.description ? `<p class="learn-skill-desc">${esc(s.draft.description)}</p>` : ""}
    <div class="learn-dist-groups">
      ${s.targets
        .map((target) => {
          const linked = target.status === "linked";
          const conflict = target.status === "conflict";
          const clis = destinations[target.id] ?? [target.id];
          const grpTitle = groupLabels[target.id]
            ? state.language === "en-US"
              ? groupLabels[target.id].en
              : groupLabels[target.id].zh
            : clis.join(" / ");
          const statusLabel = linked
            ? t("已分发", "Distributed")
            : conflict
              ? t("同名冲突", "Name conflict")
              : t("未分发", "Not distributed");

          return `<div class="learn-dist-group ${linked ? "is-linked" : ""}">
            <div class="learn-dist-head">
              <div class="learn-dist-meta">
                <span class="learn-dist-name">${esc(grpTitle)}</span>
                <span class="learn-status-badge ${linked ? "ok" : conflict ? "crit" : "muted"}">${esc(statusLabel)}</span>
              </div>
              <button class="btn btn-ghost" data-link="${esc(target.id)}" ${conflict ? "disabled" : ""}>
                ${linked ? t("取消分发", "Unlink") : t("分发", "Distribute")}
              </button>
            </div>
            ${
              linked
                ? `<div class="learn-cli-list">
                    ${clis
                      .map((cliId) => {
                        const isVerified = s.verified.includes(cliId);
                        const isRecognized = s.recognized.includes(cliId);
                        const cliStatusCls = isVerified ? "ok" : isRecognized ? "info" : "muted";
                        const cliStatusText = isVerified
                          ? `${icon("check", 12)}<span>${t("试调用通过", "Verified")}</span>`
                          : isRecognized
                            ? `<span>${t("已识别", "Recognized")}</span>`
                            : `<span>${t("未检测", "Not checked")}</span>`;
                        return `<div class="learn-cli-row">
                          <span class="learn-cli-name code-id">${esc(cliId)}</span>
                          <span class="learn-cli-status ${cliStatusCls}">${cliStatusText}</span>
                          <button type="button" class="btn btn-ghost learn-verify-btn" data-verify="${esc(cliId)}" title="${esc(t("检查技能目录或试调用", "Check skill registry or test invoke"))}">
                            ${isVerified || isRecognized ? t("重新检测", "Re-check") : t("检测", "Check")}
                          </button>
                        </div>`;
                      })
                      .join("")}
                  </div>`
                : ""
            }
          </div>`;
        })
        .join("")}
    </div>
    <details class="learn-skill-details">
      <summary>${t("路径与样本详情", "Paths & sample runs")}</summary>
      <div class="learn-detail-lines">
        <div><span>${t("Skill 文件", "Skill file")}</span><code class="code-id">${esc(s.path)}</code></div>
        ${runsList ? `<div><span>${t("提炼样本", "Sample runs")}</span><code class="code-id">${esc(runsList)}</code></div>` : ""}
        ${s.targets
          .map(
            (target) =>
              `<div><span>${esc((destinations[target.id] ?? [target.id]).join(" / "))}</span><code class="code-id">${esc(target.path)}</code></div>`,
          )
          .join("")}
      </div>
    </details>
  </section>`;
}

export function renderLearningCenter() {
  const candidates = stats.filter((r) => recommendation(r, skills).candidate);
  const rows = tab === 1 ? candidates : stats;
  const tabLabels = [
    t("任务分析", "Tasks"),
    `${t("学习建议", "Suggested")} ${candidates.length}`,
    `${t("我的 Skills", "My Skills")} ${skills.length}`,
  ];
  return `<section class="learning-page">
    <div class="result-tools">
      <div class="segmented">${tabLabels
        .map(
          (name, i) =>
            `<button class="segmented-item ${tab === i ? "active" : ""}" data-learn-tab="${i}" aria-pressed="${tab === i}">${esc(name)}</button>`,
        )
        .join("")}</div>
      <button class="icon-btn" id="refresh-learning" title="${esc(t("刷新", "Refresh"))}" aria-label="${esc(t("刷新", "Refresh"))}">${icon("refresh")}</button>
    </div>
    ${error ? `<p class="sev-crit" role="alert">${esc(error)}</p>` : ""}
    ${
      loading
        ? `<p class="pref-hint">${t("正在读取…", "Loading…")}</p>`
        : tab === 2
          ? skills.map(skillRow).join("") || `<p class="empty-state">${t("暂无已保存的 Skill", "No saved Skills yet")}</p>`
          : `<p class="pref-hint">${t("近 30 天 · 推荐条件：当前版本至少执行 5 次，覆盖 3 天，成功率 ≥ 80%", "Last 30 days · Suggested when current version has ≥ 5 runs across ≥ 3 days with ≥ 80% success")}</p>
             ${
               rows.length
                 ? `<div class="learn-table"><table><thead><tr>
                     <th>Bot</th>
                     <th class="learn-col-runs">${t("执行", "Runs")}</th>
                     <th class="learn-col-rate">${t("成功率", "Success")}</th>
                     <th class="learn-col-avg">${t("平均耗时", "Avg time")}</th>
                     <th>${t("学习状态", "Status")}</th>
                     <th></th>
                   </tr></thead>
                   <tbody>${rows.map(taskRow).join("")}</tbody></table></div>`
                 : `<p class="empty-state">${tab ? t("暂无学习建议", "No learning suggestions yet") : t("还没有 Bot", "No Bots yet")}</p>`
             }`
    }
  </section>`;
}

function dialog(
  title: string,
  html: string,
  action: string,
  submit: (d: HTMLDialogElement) => Promise<void>,
  footerMetaHtml = "",
) {
  const d = document.createElement("dialog");
  d.className = "compare learn-dialog";
  const close = prepareSmoothDialog(d);
  d.ariaLabel = title;
  d.innerHTML = `<header class="learn-dialog-head"><strong>${esc(title)}</strong><button type="button" class="icon-btn" title="${esc(t("关闭"))}" aria-label="${esc(t("关闭"))}">${icon("x")}</button></header>
    <section class="learn-dialog-body">${html}</section>
    <footer class="learn-dialog-foot">
      <div class="learn-dialog-foot-meta">
        ${footerMetaHtml}
        <output class="sev-crit" role="alert"></output>
      </div>
      <button type="button" class="btn btn-primary">${esc(action)}</button>
    </footer>`;
  const button = d.querySelector<HTMLButtonElement>("footer button.btn-primary")!;
  d.querySelector("header button")!.addEventListener("click", close);
  d.onclose = () => d.remove();
  button.onclick = async () => {
    const status = d.querySelector("output")!;
    status.textContent = t("处理中…", "Working…");
    const inputs = Array.from(
      d.querySelectorAll<HTMLInputElement | HTMLButtonElement | HTMLTextAreaElement | HTMLSelectElement>(
        "section input:enabled,section button:enabled,section textarea:enabled,section select:enabled,footer button",
      ),
    );
    inputs.forEach((i) => (i.disabled = true));
    try {
      await submit(d);
      close();
    } catch (e) {
      status.textContent = String(e);
    } finally {
      inputs.forEach((i) => (i.disabled = false));
    }
  };
  document.body.append(d);
  d.showModal();
  markDialogReady(d);
  return d;
}

function refreshSkills() {
  tab = 2;
  syncLearning(true);
  requestRender();
}

function edit(draft: SkillDraft, existing?: LearnedSkill, title = t("Skill 草稿", "Skill draft")) {
  const linkedClis =
    existing?.targets
      .filter((item) => item.status === "linked")
      .flatMap((item) => destinations[item.id] ?? [item.id]) ?? [];

  const footerScopeHtml =
    linkedClis.length > 0
      ? `<details class="learn-sync-scope">
          <summary>${esc(tf("同步更新 {0} 个 CLI", "Syncs to {0} CLIs", [linkedClis.length]))}</summary>
          <div class="learn-sync-list">${esc(linkedClis.join(" · "))}</div>
        </details>`
      : `<span class="learn-sync-none">${esc(t("仅保存到 Faro", "Saved to Faro only"))}</span>`;

  const nameControl = existing
    ? `<div class="field"><label>${t("名称")}</label><div class="learn-readonly-name code-id">${esc(draft.name)}</div><input type="hidden" id="skill-name" value="${esc(draft.name)}" /></div>`
    : `<div class="field"><label for="skill-name">${t("名称")}</label><input id="skill-name" type="text" value="${esc(draft.name)}" /></div>`;

  dialog(
    title,
    `${nameControl}
    <div class="field"><label for="skill-desc">${t("描述", "Description")}</label><input id="skill-desc" type="text" value="${esc(draft.description)}" /></div>
    <div class="field learn-body-field"><label for="skill-body">${t("SKILL.md 正文", "SKILL.md content")}</label><textarea rows="12" id="skill-body">\n${esc(draft.body)}</textarea></div>
    <small>${t("保存时将附加版本验证指令。", "A version verification instruction is appended on save.")}</small>`,
    existing
      ? state.language === "en-US"
        ? `Save v${existing.number + 1}`
        : `确认保存 v${existing.number + 1}`
      : t("确认保存", "Save"),
    async (d) => {
      const get = (key: string) => d.querySelector<HTMLInputElement | HTMLTextAreaElement>("#skill-" + key)!.value.trim();
      await api.skills({
        op: "save",
        draft: { ...draft, name: get("name"), description: get("desc"), body: get("body") },
        expected: existing?.number ?? 0,
      });
      refreshSkills();
    },
    footerScopeHtml,
  );
}

function begin(row: LearningStat) {
  const bot = state.bots.find((b) => b.id === row.bot_id);
  if (!bot) return;
  const entries = state.entries.filter((e) => e.bot_id === bot.id && (!e.task_version || e.task_version === row.version));
  let chosen = 0;
  dialog(
    `${t("选择执行记录", "Select runs")} · ${bot.name}`,
    `<small>${t("仅当前任务版本及版本未知的记录 · 最多 10 条", "Current task version and unversioned runs only · up to 10")}</small>
    ${entries
      .map(
        (r) => `<label class="learn-sample">
      <input type="checkbox" value="${r.id}" ${r.task_version && chosen++ < 6 ? "checked" : ""}>
      <span>#${r.id} · ${esc(r.finished_at.slice(0, 16).replace("T", " "))} · ${esc(runStatusLabel(r.status))}${r.task_version ? "" : ` · ${t("版本未知", "Version unknown")}`}
      <small>${esc(r.summary)}</small></span></label>`,
      )
      .join("") || `<p>${t("暂无匹配的记录", "No matching runs")}</p>`}`,
    t("预览节选", "Preview excerpts"),
    async (d) => {
      const ids = Array.from(d.querySelectorAll<HTMLInputElement>("input:checked"), (i) => Number(i.value));
      if (!ids.length || ids.length > 10) throw Error(t("请选择 1 至 10 条记录", "Select between 1 and 10 runs"));
      const data = await api.learningEvidence(bot.id, row.version, ids);
      if (!d.open) return;
      const runtimes = state.settings?.agent_runtimes ?? [];
      const inherited =
        runtimes.find((r) => r.id === (bot.config.agent_runtime_id || state.settings?.default_agent_runtime_id)) ?? runtimes[0];
      let model: LocalModel | null = bot.config.agent_runtime ?? (bot.config.inherit_agent_runtime ? (inherited ?? null) : null);
      let learnMode: "skill" | "cli" = "skill";
      let interpreter: CliInterpreter = "bash";
      const summary = summarizeEvidence(data);
      const summaryHtml = summary.hasTaskDefinition
        ? `<div class="learn-evidence-summary ok">${esc(
            state.language === "en-US"
              ? `Task definition ready · ${summary.sourceCount} sources · ${summary.ruleCount} rules · ${summary.sampleCount} runs · ${summary.eventCount} tool traces`
              : `已包含完整任务定义 · ${summary.sourceCount} 个来源 · ${summary.ruleCount} 条规则 · ${summary.sampleCount} 条样本 · ${summary.eventCount} 条工具轨迹`,
          )}</div>`
        : `<div class="learn-evidence-summary warn">${esc(
            state.language === "en-US"
              ? `Unversioned legacy runs only (${summary.sampleCount}): task definition omitted to avoid version drift.`
              : `当前仅选中无任务版本记录（${summary.sampleCount} 条）：未附带当前任务定义，建议先跑一次新版任务。`,
          )}</div>`;

      const preview = dialog(
        t("确认发送给模型", "Confirm excerpts to send"),
        `<div class="learn-mode-bar">
          <div class="segmented" role="group" aria-label="${esc(t("学习产出", "Distill target"))}">
            <button type="button" class="segmented-item active" data-learn-mode="skill">${esc(t("提炼为 Skill (SKILL.md)", "Skill (SKILL.md)"))}</button>
            <button type="button" class="segmented-item" data-learn-mode="cli">${esc(t("沉淀为 CLI 脚本", "CLI Script"))}</button>
          </div>
          <select id="learn-interp" hidden>
            <option value="bash">Bash</option>
            <option value="zsh">Zsh</option>
            <option value="sh">POSIX sh</option>
            <option value="python3">Python 3</option>
            <option value="node">Node.js</option>
          </select>
          <button type="button" class="btn btn-ghost" id="learn-model">${esc(model ? modelName(model) : t("选择模型", "Choose model"))}</button>
        </div>
        ${summaryHtml}
        <div class="field"><label for="learn-excerpt">${t("节选（含任务定义与运行轨迹，可编辑删减）", "Excerpts (task definition + traces, editable)")}</label><textarea id="learn-excerpt" rows="13" spellcheck="false">\n${esc(data)}</textarea></div>
        <small>${t("节选会作为本机 CLI 参数发送给所选模型，可能计费。已对环境变量值与密钥做脱敏，请再次核对。", "Excerpts are passed to the local CLI and may incur model charges. Env values and secrets are redacted; review before sending.")}</small>`,
        t("生成 Skill 草稿", "Generate Skill draft"),
        async (p) => {
          if (!model) throw Error(t("请选择模型", "Please select a model"));
          const sample = p.querySelector("textarea")!.value.trim();
          if (!sample) throw Error(t("节选不能为空", "Excerpts cannot be empty"));
          const prompt = learnMode === "cli" ? buildCliPrompt(sample, interpreter) : buildSkillPrompt(sample);
          const body = await api.consult(model.cli_id, model.model, prompt);
          if (!p.open) return;
          if (learnMode === "cli") {
            const parsed = summarizeEvidence(sample);
            openCliDraftDialog({
              bot,
              interpreter,
              rawScript: body,
              envKeys: parsed.envKeys,
              workingDir: parsed.workingDir,
              openDialog: dialog,
              onSaved: () => syncLearning(true),
            });
            return;
          }
          const existing = skills.find((s) => s.draft.bot_id === bot.id);
          edit(
            {
              name: existing?.draft.name ?? slugifyLearningName(bot.id, "faro-" + row.version.slice(0, 10)),
              description:
                existing?.draft.description ??
                (state.language === "en-US" ? `Workflow distilled from "${bot.name}"` : `用于处理「${bot.name}」相关任务`),
              body,
              bot_id: bot.id,
              task_version: row.version,
              runs: ids,
            },
            existing,
          );
        },
      );
      const picker = preview.querySelector<HTMLButtonElement>("#learn-model")!;
      picker.onclick = () =>
        pickModel(model, (m) => {
          model = m;
          picker.textContent = modelName(m);
        });
      const interpSelect = preview.querySelector<HTMLSelectElement>("#learn-interp")!;
      const submitBtn = preview.querySelector<HTMLButtonElement>("footer button.btn-primary")!;
      interpSelect.onchange = () => {
        interpreter = interpSelect.value as CliInterpreter;
      };
      preview.querySelectorAll<HTMLButtonElement>("[data-learn-mode]").forEach((btn) => {
        btn.onclick = () => {
          learnMode = btn.dataset.learnMode === "cli" ? "cli" : "skill";
          preview.querySelectorAll<HTMLButtonElement>("[data-learn-mode]").forEach((b) => {
            b.classList.toggle("active", b === btn);
          });
          interpSelect.hidden = learnMode !== "cli";
          submitBtn.textContent =
            learnMode === "cli"
              ? t("生成 CLI 脚本草稿", "Generate CLI script draft")
              : t("生成 Skill 草稿", "Generate Skill draft");
        };
      });
    },
  );
}

export function bindLearningCenter() {
  const page = document.querySelector<HTMLElement>(".learning-page");
  if (!page) return;
  page.onclick = (ev) => {
    const b = (ev.target as Element).closest("button");
    if (!b) return;
    const a = b.dataset;
    if (b.id === "refresh-learning") {
      syncLearning(true);
      requestRender();
      return;
    }
    if (a.learnTab !== undefined) {
      tab = Number(a.learnTab);
      requestRender();
      return;
    }
    if (a.learnBot) {
      void showBot(a.learnBot);
      return;
    }
    const row = stats.find((r) => r.bot_id === a.learnStart);
    if (row) {
      begin(row);
      return;
    }
    const name = b.closest<HTMLElement>("[data-skill]")?.dataset.skill;
    const skill = skills.find((s) => s.draft.name === name);
    if (!skill || !name) return;
    if (a.edit !== undefined) {
      edit(skill.draft, skill, name);
      return;
    }
    if (a.history !== undefined) {
      dialog(
        `${t("版本记录", "Versions")} · ${name}`,
        Array.from(
          { length: skill.number - 1 },
          (_, i) => `<label class="learn-sample">
      <input type="radio" name="version" value="${skill.number - i - 1}" ${i === 0 ? "checked" : ""}>v${skill.number - i - 1}</label>`,
        ).join(""),
        t("预览回滚", "Preview rollback"),
        async (d) => {
          const n = Number(d.querySelector<HTMLInputElement>("input:checked")!.value);
          const draft = await api.revision(name, n);
          if (d.open) {
            edit(
              draft,
              skill,
              state.language === "en-US" ? `Restore v${n} · keep history` : `恢复 v${n} · 保留所有版本`,
            );
          }
        },
      );
      return;
    }
    const target = skill.targets.find((item) => item.id === a.link);
    const enabled = target?.status === "absent";
    const op = a.verify ? "verify" : "distribute";
    const title = a.verify
      ? `${t("检测", "Check")} ${a.verify}`
      : enabled
        ? t("确认分发", "Distribute")
        : t("取消分发", "Unlink");
    const groupClis = target ? (destinations[target.id] ?? [target.id]).join(" / ") : "";
    dialog(
      `${title} · ${name}`,
      target
        ? `<p>${esc(groupClis)}</p><small class="code-id">${esc(target.path)}</small>`
        : `<p>${t("检查本机 CLI 技能列表", "Verify skill visibility in local CLI")}</p>
           <label class="learn-sample"><input type="checkbox"><span>${t("同时用默认模型试调用并核对版本校验码（可能计费）", "Also test-invoke with default model to verify version token (may incur charges)")}</span></label>`,
      title,
      async (d) => {
        try {
          await api.skills({
            op,
            name,
            expected: skill.number,
            cli: a.verify,
            target: a.link,
            enabled,
            invoke: !!d.querySelector("input:checked"),
          });
        } finally {
          refreshSkills();
        }
      },
    );
  };
}
