import { api, type BotConfig } from "./api";
import { esc } from "./bot-fields";
import { t } from "./i18n";
import { state } from "./state";

export function executionFields(cfg: BotConfig): string {
  const e = cfg.execution;
  const env = Object.entries(e?.env ?? {})
    .map(([k, v]) => k + "=" + v)
    .join("\n");
  return `<section class="insp-section">
    <h4 class="insp-section-title">${t("运行环境", "Execution environment")}</h4>
    <div class="field"><label for="exec-cwd">${t("工作目录", "Working directory")}</label>
      <input type="text" id="exec-cwd" placeholder="${esc(t("默认使用 Bot 运行目录", "Defaults to Bot run directory"))}" value="${esc(e?.cwd ?? "")}"></div>
    <div class="field"><label for="exec-output">${t("输出目录（可选）", "Output directory (optional)")}</label>
      <input type="text" id="exec-output" placeholder="${esc(t("绝对路径", "Absolute path"))}" value="${esc(e?.output_dir ?? "")}">
      <div class="pref-hint">${t("每次另存一份 JSON，脚本可读取 FARO_OUTPUT_DIR。导出文件不随历史清理。", "Saves a JSON copy per run; scripts can read FARO_OUTPUT_DIR. Exported files are not pruned.")}</div></div>
    <div class="field"><label for="exec-env">${t("环境变量", "Environment variables")}</label>
      <textarea rows="3" id="exec-env" spellcheck="false" placeholder="${esc(t("每行一个 KEY=value", "One KEY=value per line"))}">\n${esc(env)}</textarea>
      <div class="pref-hint">${t("macOS 使用登录钥匙串保护配置。变量会传给任务进程，勿在输出或参数中打印密钥。", "Protected by macOS Keychain. Variables are passed to the task process; avoid printing secrets.")}</div></div>
    <div class="field"><label for="exec-timeout">${t("超时秒数（0 使用默认值）", "Timeout in seconds (0 = default)")}</label>
      <input id="exec-timeout" type="number" min="0" max="1800" value="${e?.timeout ?? 0}"></div>
    <div class="field"><label for="exec-retries">${t("失败自动重试", "Auto-retry on failure")}</label>
      <select id="exec-retries">${[0, 1, 2, 3].map((n) => `<option value="${n}" ${e?.retries === n ? "selected" : ""}>${n ? (state.language === "en-US" ? `Retry ${n} time${n > 1 ? "s" : ""}` : `重试 ${n} 次`) : t("关闭", "Off")}</option>`).join("")}</select>
      <div class="pref-hint">${t("重试可能重复写入或计费。仅为可安全重复执行的任务开启。", "Retries may repeat side effects or incur charges. Enable only for idempotent tasks.")}</div></div>
    </section>`;
}

export function collectExecution(cfg: BotConfig, validate = false): BotConfig["execution"] {
  if (!document.getElementById("exec-cwd")) return cfg.execution;
  const value = (id: string) => document.querySelector<HTMLInputElement>("#exec-" + id)!.value;
  const env: Record<string, string> = Object.create(null);
  for (const line of value("env").split("\n")) {
    if (!line.trim()) continue;
    const pos = line.indexOf("=");
    const key = line.slice(0, pos).trim();
    if (validate && (pos < 1 || !/^[A-Za-z_][A-Za-z_0-9]*$/.test(key) || key in env))
      throw Error(t("环境变量需为 KEY=value，每行一个且名称不能重复", "Environment variables must be unique KEY=value lines"));
    if (pos > 0) env[key] = line.slice(pos + 1);
  }
  return {
    cwd: value("cwd").trim(),
    output_dir: value("output").trim(),
    env,
    timeout: Number(value("timeout")),
    retries: Number(value("retries")),
  };
}

export function setupConnectionTest(): void {
  document.addEventListener("click", async (ev) => {
    const button = (ev.target as Element).closest<HTMLButtonElement>("[data-test-cli]");
    if (!button) return;
    const cli = button.dataset.testCli!;
    const model =
      document.querySelector<HTMLSelectElement>("#" + button.dataset.prefix + "-model")?.value ?? "";
    const out = button.parentElement!.querySelector("output")!;
    button.disabled = true;
    out.textContent = "正在调用模型…";
    try {
      await api.consult(cli, model);
      out.textContent = `${cli} · ${model || "默认模型"} 已响应`;
    } catch (err) {
      out.textContent = `调用失败 · ${String(err).slice(0, 400)}`;
    } finally {
      button.disabled = false;
    }
  });
}
