import { api, type BotRecord, type SaveLearnedCliPayload } from "./api";
import { showBot } from "./actions";
import { esc } from "./bot-fields";
import { t } from "./i18n";
import { extractScriptBody, slugifyLearningName, type CliInterpreter } from "./learning";
import { requestRender, state } from "./state";

export type OpenLearningDialog = (
  title: string,
  html: string,
  action: string,
  submit: (d: HTMLDialogElement) => Promise<void>,
  footerMetaHtml?: string,
) => HTMLDialogElement;

const INTERPRETER_OPTIONS: Array<{ id: CliInterpreter; label: string }> = [
  { id: "bash", label: "Bash (/bin/bash)" },
  { id: "zsh", label: "Zsh (/bin/zsh)" },
  { id: "sh", label: "POSIX sh (/bin/sh)" },
  { id: "python3", label: "Python 3 (python3)" },
  { id: "node", label: "Node.js (node)" },
];

function openCliSavedDialog(
  res: SaveLearnedCliPayload,
  openDialog: OpenLearningDialog,
) {
  const rows: string[] = [];
  if (res.bot) {
    rows.push(
      `<div class="learn-result-row">
        <div>
          <strong>${esc(t("已创建脚本 Bot", "Script Bot created"))}</strong>
          <small class="code-id">${esc(res.bot.name)} (${esc(res.bot.id)})</small>
        </div>
        <button type="button" class="btn btn-ghost" data-jump-bot="${esc(res.bot.id)}">${esc(t("打开 Bot", "Open Bot"))}</button>
      </div>`,
    );
  }
  if (res.tool) {
    rows.push(
      `<div class="learn-result-row">
        <div>
          <strong>${esc(t("已注册共享工具", "Shared Tool registered"))}</strong>
          <small class="code-id">${esc(res.tool.name)} (${esc(res.tool.id)})</small>
        </div>
      </div>`,
    );
  }
  if (res.script_path) {
    rows.push(
      `<div class="learn-result-row">
        <div>
          <strong>${esc(t("已导出可执行脚本", "Executable script saved"))}</strong>
          <small class="code-id">${esc(res.script_path)}</small>
        </div>
        <button type="button" class="btn btn-ghost" data-open-scripts>${esc(t("打开目录", "Open folder"))}</button>
      </div>`,
    );
  }
  const done = openDialog(
    t("CLI 脚本已保存", "CLI script saved"),
    `<div class="learn-result-list">${rows.join("")}</div>`,
    t("完成", "Done"),
    async () => {},
  );
  const jumpBtn = done.querySelector<HTMLButtonElement>("[data-jump-bot]");
  if (jumpBtn) {
    jumpBtn.onclick = () => {
      const botId = jumpBtn.dataset.jumpBot!;
      done.close();
      void showBot(botId);
    };
  }
  const openBtn = done.querySelector<HTMLButtonElement>("[data-open-scripts]");
  if (openBtn) {
    openBtn.onclick = () => {
      void api.openScriptsFolder();
    };
  }
}

export function openCliDraftDialog(params: {
  bot: BotRecord;
  interpreter: CliInterpreter;
  rawScript: string;
  envKeys: string[];
  workingDir: string;
  openDialog: OpenLearningDialog;
  onSaved: () => void;
}) {
  const { bot, interpreter, rawScript, envKeys, workingDir, openDialog, onSaved } = params;
  const defaultSlug = slugifyLearningName(`${bot.id}-cli`, "faro-cli");
  const defaultTitle =
    state.language === "en-US" ? `${bot.name} (CLI)` : `${bot.name}（脚本版）`;
  const defaultDesc =
    state.language === "en-US"
      ? `Deterministic CLI workflow distilled from "${bot.name}"`
      : `从「${bot.name}」沉淀的可独立运行脚本`;
  const scriptBody = extractScriptBody(rawScript);
  const effectiveCwd = workingDir || bot.config.execution?.cwd || "";

  const envHint =
    envKeys.length > 0
      ? `<p class="learn-env-hint">${esc(
          state.language === "en-US"
            ? `Required env vars (configure manually on the new Bot, secrets are never copied): ${envKeys.join(", ")}`
            : `涉及环境变量名（新建脚本 Bot 后请按需在执行配置中手动补充密钥）：${envKeys.join("、")}`,
        )}</p>`
      : "";

  const footerHtml = `<span class="learn-sync-none">${esc(
    t("不复制原 Bot 密钥 · 保存后可直接试跑", "Secrets are never copied · Ready to test-run"),
  )}</span>`;

  openDialog(
    t("CLI 脚本草稿", "CLI script draft"),
    `<div class="learn-cli-grid">
      <div class="field"><label for="cli-name">${esc(t("标识名（小写/连字符）", "Slug name"))}</label><input id="cli-name" type="text" value="${esc(defaultSlug)}"></div>
      <div class="field"><label for="cli-interp">${esc(t("解释器", "Interpreter"))}</label><select id="cli-interp">${INTERPRETER_OPTIONS.map(
        (opt) => `<option value="${opt.id}" ${opt.id === interpreter ? "selected" : ""}>${esc(opt.label)}</option>`,
      ).join("")}</select></div>
    </div>
    <div class="learn-cli-grid">
      <div class="field"><label for="cli-title">${esc(t("显示名称", "Title"))}</label><input id="cli-title" type="text" value="${esc(defaultTitle)}"></div>
      <div class="field"><label for="cli-cwd">${esc(t("工作目录（可选）", "Working dir (optional)"))}</label><input id="cli-cwd" type="text" value="${esc(effectiveCwd)}"></div>
    </div>
    <div class="field"><label for="cli-desc">${esc(t("说明", "Description"))}</label><input id="cli-desc" type="text" value="${esc(defaultDesc)}"></div>
    <div class="field learn-body-field"><label for="cli-script">${esc(t("脚本源码", "Script source"))}</label><textarea id="cli-script" rows="12" spellcheck="false">\n${esc(scriptBody)}</textarea></div>
    <div class="learn-targets-box">
      <div class="learn-targets-title">${esc(t("保存去向（至少选一项）", "Save targets (pick at least one)"))}</div>
      <label class="learn-sample"><input type="checkbox" id="cli-create-bot" checked><span>${esc(t("创建为新的脚本任务 Bot（零 Token 定时跑，继承判定规则）", "Create new Script Bot (zero-token schedule, inherits judge rules)"))}</span></label>
      <label class="learn-sample"><input type="checkbox" id="cli-register-tool"><span>${esc(t("注册为共享 CLI 工具（供其他 Bot 步骤复用）", "Register as shared CLI Tool (reusable across Bot steps)"))}</span></label>
      <label class="learn-sample"><input type="checkbox" id="cli-export-file" checked><span>${esc(t("导出为本机可执行脚本（保存到 Faro scripts/ 目录）", "Export executable script file (saved in Faro scripts/ folder)"))}</span></label>
    </div>
    ${envHint}`,
    t("保存 CLI 脚本", "Save CLI script"),
    async (d) => {
      const val = (id: string) =>
        d.querySelector<HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement>("#" + id)!.value.trim();
      const checked = (id: string) => d.querySelector<HTMLInputElement>("#" + id)!.checked;
      const res = await api.saveLearnedCli({
        name: val("cli-name"),
        title: val("cli-title"),
        description: val("cli-desc"),
        interpreter: val("cli-interp"),
        script: d.querySelector<HTMLTextAreaElement>("#cli-script")!.value.trim(),
        working_dir: val("cli-cwd"),
        source_bot_id: bot.id,
        create_bot: checked("cli-create-bot"),
        register_tool: checked("cli-register-tool"),
        export_file: checked("cli-export-file"),
      });
      state.bots = res.bots;
      onSaved();
      requestRender();
      openCliSavedDialog(res, openDialog);
    },
    footerHtml,
  );
}
