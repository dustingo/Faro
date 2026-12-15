import { api, type BotConfig } from "./api";
import { esc, parseEnvText } from "./bot-fields";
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
      <textarea rows="3" id="exec-env" spellcheck="false" placeholder="${esc(t("每行一个 KEY=value（支持 ${VAR} 与 op:// 引用）", "One KEY=value per line (${VAR} and op:// supported)"))}">\n${esc(env)}</textarea>
      <div class="pref-hint">${t("仅在启动子进程时内存注入，不写入 .env 文件。可用 ${VAR} 读取宿主机变量或 op:// 调用 1Password CLI 动态注入密钥；输出自动脱敏。", "Injected into child processes in memory only (no .env on disk). Use ${VAR} or op:// for dynamic secrets; outputs are redacted.")}</div></div>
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
  const env = parseEnvText(value("env"), validate);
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
