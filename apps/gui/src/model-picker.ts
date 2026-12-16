import { type DetectedAgentCli } from "./api";
import { refreshAgentClis, isProbingAgentClis, registerAgentPickerRefresher } from "./actions";
import { esc } from "./bot-fields";
import { icon } from "./icons";
import { markDialogReady, prepareSmoothDialog } from "./modal-motion";
import { state, type LocalModel } from "./state";
import { t } from "./i18n";

const key = "faro.recentModels";
const CLI_MONOGRAMS: Record<string, string> = {
  agy: "AG",
  claude: "CL",
  codex: "CX",
  gemini: "GM",
  pi: "PI",
  opencode: "OC",
  qwen: "QW",
  cursor: "CR",
  copilot: "CP",
  grok: "GK",
  kimi: "KM",
  amp: "AM",
  droid: "DR",
  crush: "CS",
  goose: "GS",
};

function cliBadge(id: string, small = false): string {
  const code = CLI_MONOGRAMS[id] ?? (id.slice(0, 2).toUpperCase() || "AI");
  return `<span class="mp-badge${small ? " mp-badge-sm" : ""}" data-cli="${esc(id)}" aria-hidden="true">${esc(code)}</span>`;
}

function binaryName(command: string): string {
  return command.split(/[/\\]/).pop() || command;
}

function recent(): LocalModel[] {
  try {
    const list = JSON.parse(localStorage.getItem(key) || "[]");
    return Array.isArray(list)
      ? list.flatMap(({ cli_id, model }) => {
          const cli = state.agentClis?.find((c) => c.id === cli_id);
          if (!cli || (model && !cli.models.some((m) => m.id === model))) return [];
          return [{ cli_id, model, command: cli.command }];
        })
      : [];
  } catch {
    return [];
  }
}

export function rememberModel(m: LocalModel) {
  const list = [m, ...recent().filter((r) => r.cli_id !== m.cli_id || r.model !== m.model)].slice(0, 4);
  localStorage.setItem(key, JSON.stringify(list.map(({ cli_id, model }) => ({ cli_id, model }))));
}

export function modelName(m: Pick<LocalModel, "cli_id" | "model">) {
  const cli = state.agentClis?.find((c) => c.id === m.cli_id);
  const name = cli?.models.find((v) => v.id === m.model)?.label || m.model;
  return (
    (cli?.name ?? m.cli_id) + " / " + (!m.model || m.model === "default" ? t("默认模型", "Default") : name)
  );
}

export type FollowUpModel = LocalModel & { runtimeId?: string };

export function pickModel(
  initial: FollowUpModel | null,
  choose: (m: FollowUpModel) => void,
  anchor?: HTMLElement,
  submit = false,
) {
  const dlg = document.createElement("dialog");
  dlg.className = "commands model-menu";
  dlg.ariaLabel = submit ? t("选择模型并发送", "Select a model and send") : t("选择模型", "Select a model");
  if (anchor) dlg.classList.add("ask-popover");
  document.body.append(dlg);

  const close = prepareSmoothDialog(dlg, { closeOnBackdrop: true, durationMs: anchor ? 120 : 145 });
  dlg.innerHTML = `
    <header class="mp-header">
      <div class="mp-header-left"></div>
      <div class="mp-header-actions"></div>
    </header>
    <div class="mp-search-wrap" hidden>
      ${icon("search", 14)}
      <input type="search" class="mp-search-input" aria-label="${esc(t("筛选 CLI 或模型", "Filter CLIs or models"))}" placeholder="${esc(t("筛选 CLI 或模型…", "Filter CLIs or models…"))}" />
    </div>
    <div class="mp-body"><div class="mp-stage"></div></div>
    <footer class="mp-footer"></footer>`;

  const headerLeft = dlg.querySelector<HTMLElement>(".mp-header-left")!;
  const headerActions = dlg.querySelector<HTMLElement>(".mp-header-actions")!;
  const searchWrap = dlg.querySelector<HTMLElement>(".mp-search-wrap")!;
  const searchInput = dlg.querySelector<HTMLInputElement>(".mp-search-input")!;
  const body = dlg.querySelector<HTMLElement>(".mp-body")!;
  const stage = dlg.querySelector<HTMLElement>(".mp-stage")!;
  const footer = dlg.querySelector<HTMLElement>(".mp-footer")!;

  let level: { kind: 1 } | { kind: 2; cli: DetectedAgentCli; runtimeId: string; name: string } = { kind: 1 };
  let filterText = "";
  let lastCliFocusId = "";
  let slideDir: "none" | "forward" | "back" = "none";

  const select = (m: FollowUpModel) => {
    close();
    choose(m);
  };

  function visibleClis(): DetectedAgentCli[] {
    const all = state.agentClis ?? [];
    return anchor ? all.filter((c) => ["agy", "pi", "codex", "gemini", "claude"].includes(c.id)) : all;
  }

  function makeRow(opts: {
    badgeHtml: string;
    title: string;
    pill?: string;
    sub?: string;
    active?: boolean;
    chevron?: boolean;
    selected?: boolean;
    dataCli?: string;
    onClick: () => void;
  }): HTMLButtonElement {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "mp-row" + (opts.active ? " active" : "");
    if (opts.dataCli) btn.dataset.cliTarget = opts.dataCli;
    btn.innerHTML = `
      ${opts.badgeHtml}
      <span class="mp-row-main">
        <span class="mp-row-title-line">
          <span class="mp-row-title">${esc(opts.title)}</span>
          ${opts.pill ? `<span class="mp-version-pill">${esc(opts.pill)}</span>` : ""}
        </span>
        ${opts.sub ? `<span class="mp-row-sub">${esc(opts.sub)}</span>` : ""}
      </span>
      <span class="mp-row-trail">
        ${opts.selected ? `<span class="mp-check">${icon("check", 15)}</span>` : ""}
        ${opts.chevron ? `<span class="mp-trail-arrow">${icon("chevronRight", 14)}</span>` : ""}
      </span>`;
    btn.onclick = opts.onClick;
    return btn;
  }

  function updateFooter(showBack: boolean, showRescan: boolean) {
    footer.innerHTML = `
      <div class="mp-kbd-hints">
        <span class="mp-kbd"><kbd>↑↓</kbd>${t("选择", "Navigate")}</span>
        <span class="mp-kbd"><kbd>↵</kbd>${t("确认", "Select")}</span>
        ${showBack ? `<span class="mp-kbd"><kbd>←</kbd>${t("返回", "Back")}</span>` : ""}
      </div>
      ${showRescan ? `<button type="button" class="btn btn-ghost mp-footer-action" ${isProbingAgentClis() ? "disabled" : ""}>${t("重新探测")}</button>` : ""}`;
    footer.querySelector(".mp-footer-action")?.addEventListener("click", () => void refreshAgentClis());
  }

  function applySlide() {
    stage.classList.remove("is-forward", "is-back");
    if (slideDir === "forward") stage.classList.add("is-forward");
    else if (slideDir === "back") stage.classList.add("is-back");
    slideDir = "none";
  }

  function renderLevelTwo(restoreSearchFocus = false) {
    if (level.kind !== 2) return;
    const { cli, runtimeId, name } = level;
    const probing = state.agentClis === null || isProbingAgentClis();

    headerLeft.innerHTML = `
      <button type="button" class="icon-btn mp-back-btn" title="${esc(t("返回", "Back"))}" aria-label="${esc(t("返回", "Back"))}">${icon("chevronLeft", 15)}</button>
      ${cliBadge(cli.id, true)}
      <span class="mp-title">${esc(name)}</span>
      ${cli.version ? `<span class="mp-version-pill">${esc(cli.version)}</span>` : ""}`;
    headerLeft.querySelector(".mp-back-btn")!.addEventListener("click", () => {
      slideDir = "back";
      filterText = "";
      searchInput.value = "";
      level = { kind: 1 };
      renderLevelOne();
    });
    headerActions.innerHTML = `<button type="button" class="icon-btn mp-close-btn" title="${esc(t("关闭"))}" aria-label="${esc(t("关闭"))}">${icon("x", 14)}</button>`;
    headerActions.querySelector(".mp-close-btn")!.addEventListener("click", close);

    const options = [
      { id: "", label: t("CLI 默认模型"), description: t("使用该 CLI 当前默认配置", "Use the CLI default model") },
      ...cli.models.filter((m) => m.id && m.id !== "default"),
    ];
    searchWrap.hidden = options.length <= 6 && !filterText;
    searchInput.placeholder = t("筛选模型名称或 ID…", "Filter model name or ID…");

    const q = filterText.trim().toLowerCase();
    const filtered = q
      ? options.filter((m) => m.label.toLowerCase().includes(q) || m.id.toLowerCase().includes(q) || m.description.toLowerCase().includes(q))
      : options;

    stage.replaceChildren();
    applySlide();
    if (cli.note) {
      stage.insertAdjacentHTML("beforeend", `<div class="mp-note">${esc(cli.note)}</div>`);
    }
    if (!filtered.length) {
      stage.insertAdjacentHTML("beforeend", `<div class="mp-section-head"><span>${t("没有匹配的模型", "No matching models")}</span></div>`);
    } else {
      for (const m of filtered) {
        const selected =
          initial?.cli_id === cli.id &&
          (initial.runtimeId ?? "") === runtimeId &&
          (initial.model === "default" ? "" : initial.model) === m.id;
        const label = m.label && options.filter((v) => v.label === m.label).length === 1 ? m.label : m.id;
        const sub = m.description || (m.id && m.id !== label ? m.id : "");
        const pill = m.id && m.id !== label && m.description ? m.id : "";
        stage.append(
          makeRow({
            badgeHtml: cliBadge(cli.id, true),
            title: label,
            pill,
            sub,
            active: selected,
            selected,
            onClick: () => select({ cli_id: cli.id, model: m.id, command: cli.command, ...(anchor ? { runtimeId } : {}) }),
          }),
        );
      }
    }
    updateFooter(true, !probing);
    body.scrollTop = 0;
    place();
    if (!restoreSearchFocus) {
      (stage.querySelector<HTMLButtonElement>(".mp-row.active") ?? stage.querySelector<HTMLButtonElement>(".mp-row"))?.focus({ preventScroll: true });
    }
  }

  function renderLevelOne(restoreSearchFocus = false) {
    if (!dlg.open) return;
    const probing = state.agentClis === null || isProbingAgentClis();
    const clis = visibleClis();

    headerLeft.innerHTML = `
      ${icon("spark", 15)}
      <span class="mp-title">${esc(dlg.ariaLabel)}</span>
      <span class="mp-status-pill${probing ? " is-probing" : ""}">${probing ? t("扫描中…", "Scanning…") : `${clis.length} CLI`}</span>`;
    headerActions.innerHTML = `
      <button type="button" class="icon-btn mp-refresh-btn${probing ? " is-spinning" : ""}" title="${esc(t("重新探测", "Detect again"))}" aria-label="${esc(t("重新探测", "Detect again"))}" ${probing ? "disabled" : ""}>${icon("refresh", 14)}</button>
      <button type="button" class="icon-btn mp-close-btn" title="${esc(t("关闭"))}" aria-label="${esc(t("关闭"))}">${icon("x", 14)}</button>`;
    headerActions.querySelector(".mp-refresh-btn")!.addEventListener("click", () => void refreshAgentClis());
    headerActions.querySelector(".mp-close-btn")!.addEventListener("click", close);

    if (state.agentClis === null) {
      searchWrap.hidden = true;
      stage.replaceChildren();
      applySlide();
      stage.innerHTML = `
        <div class="mp-probing">
          <div class="mp-probing-head">
            <span class="mp-spinner" aria-hidden="true"></span>
            <div>
              <div class="mp-probing-title">${t("正在探测本机 Agent CLI…", "Scanning local Agent CLIs…")}</div>
              <div class="mp-probing-sub">${t("读取已安装工具与可用模型目录", "Checking installed CLIs and model catalogs")}</div>
            </div>
          </div>
          <div class="mp-skeleton-list" aria-hidden="true">
            <div class="mp-skeleton"></div>
            <div class="mp-skeleton"></div>
            <div class="mp-skeleton"></div>
          </div>
        </div>`;
      updateFooter(false, false);
      place();
      if (!isProbingAgentClis()) void refreshAgentClis();
      return;
    }

    searchWrap.hidden = (!anchor && clis.length <= 4 && !filterText) || clis.length === 0;
    searchInput.placeholder = t("筛选本机 CLI…", "Filter local CLIs…");
    stage.replaceChildren();
    applySlide();

    if (!clis.length) {
      stage.innerHTML = `
        <div class="mp-empty">
          <div class="mp-empty-icon">${icon("plug", 18)}</div>
          <div class="mp-empty-title">${state.agentCliProbeError ? t("探测本机 CLI 失败", "CLI detection failed") : t("未发现可用的本机 CLI", "No local CLIs detected")}</div>
          <div class="mp-empty-desc">${t("请先在系统终端安装并登录 CLI（如 Claude Code、Codex、Gemini、Antigravity），然后重新探测。", "Install and sign in to a CLI in your terminal first, then detect again.")}</div>
          <button type="button" class="btn btn-primary" data-mp-rescan>${icon("refresh", 14)}<span>${t("重新探测")}</span></button>
        </div>`;
      stage.querySelector("[data-mp-rescan]")?.addEventListener("click", () => void refreshAgentClis());
      updateFooter(false, false);
      place();
      stage.querySelector<HTMLButtonElement>("[data-mp-rescan]")?.focus({ preventScroll: true });
      return;
    }

    const q = filterText.trim().toLowerCase();
    const enterLevelTwo = (cli: DetectedAgentCli, runtimeId = "", label = cli.name) => {
      lastCliFocusId = cli.id;
      slideDir = "forward";
      filterText = "";
      searchInput.value = "";
      level = { kind: 2, cli, runtimeId, name: label };
      renderLevelTwo();
    };

    if (anchor && !q) {
      const profiles = state.settings?.agent_runtimes?.filter((r) => clis.some((c) => c.id === r.cli_id)) ?? [];
      if (profiles.length) {
        stage.insertAdjacentHTML("beforeend", `<div class="mp-section-head"><span>${t("共享环境", "Shared environments")}</span><span>${profiles.length}</span></div>`);
        for (const profile of profiles) {
          const cli = clis.find((c) => c.id === profile.cli_id)!;
          const label = `${cli.name} · ${profile.name || profile.id}`;
          const active = initial?.runtimeId === profile.id;
          stage.append(
            makeRow({
              badgeHtml: `<span class="mp-badge" data-cli="${esc(cli.id)}">${icon("plug", 13)}</span>`,
              title: label,
              sub: cli.models.length > 0 ? `${cli.models.length} ${t("个模型", "models")}` : t("CLI 默认模型"),
              active,
              selected: active,
              chevron: true,
              onClick: () => enterLevelTwo(cli, profile.id, label),
            }),
          );
        }
      }
    }

    const saved = recent().filter((m) => clis.some((c) => c.id === m.cli_id) && (!q || modelName(m).toLowerCase().includes(q)));
    if (saved.length) {
      stage.insertAdjacentHTML("beforeend", `<div class="mp-section-head"><span>${t("最近使用", "Recent")}</span></div>`);
      for (const m of saved) {
        const active = !initial?.runtimeId && initial?.cli_id === m.cli_id && (initial.model === "default" ? "" : initial.model) === (m.model === "default" ? "" : m.model);
        stage.append(
          makeRow({
            badgeHtml: cliBadge(m.cli_id),
            title: modelName(m),
            sub: binaryName(m.command),
            active,
            selected: active,
            onClick: () => select(m),
          }),
        );
      }
    }

    const filteredClis = q ? clis.filter((c) => c.name.toLowerCase().includes(q) || c.id.toLowerCase().includes(q)) : clis;
    stage.insertAdjacentHTML("beforeend", `<div class="mp-section-head"><span>${t("本机 CLI", "Local CLI")}</span><span>${filteredClis.length}</span></div>`);
    if (!filteredClis.length) {
      stage.insertAdjacentHTML("beforeend", `<div class="mp-section-head"><span>${t("没有匹配的 CLI", "No matching CLIs")}</span></div>`);
    } else {
      for (const cli of filteredClis) {
        const countText = cli.models.length > 0
          ? (state.language === "en-US" ? `${cli.models.length} models` : `${cli.models.length} 个可用模型`)
          : t("CLI 默认模型");
        const active = initial?.runtimeId === "" && initial?.cli_id === cli.id;
        stage.append(
          makeRow({
            badgeHtml: cliBadge(cli.id),
            title: cli.name,
            pill: cli.version,
            sub: `${countText} · ${binaryName(cli.command)}`,
            active,
            selected: active,
            chevron: true,
            dataCli: cli.id,
            onClick: () => enterLevelTwo(cli),
          }),
        );
      }
    }

    updateFooter(false, true);
    body.scrollTop = 0;
    place();
    if (!restoreSearchFocus) {
      const target = (lastCliFocusId ? stage.querySelector<HTMLButtonElement>(`[data-cli-target="${lastCliFocusId}"]`) : null)
        ?? stage.querySelector<HTMLButtonElement>(".mp-row.active")
        ?? stage.querySelector<HTMLButtonElement>(".mp-row");
      lastCliFocusId = "";
      target?.focus({ preventScroll: true });
    }
  }

  function refreshCurrent() {
    if (!dlg.open) return;
    if (level.kind === 2) {
      const updated = state.agentClis?.find((c) => c.id === (level as { kind: 2; cli: DetectedAgentCli }).cli.id);
      if (updated) {
        level = { ...level, cli: updated };
        renderLevelTwo();
        return;
      }
      level = { kind: 1 };
    }
    renderLevelOne();
  }

  searchInput.oninput = () => {
    filterText = searchInput.value;
    if (level.kind === 2) renderLevelTwo(true);
    else renderLevelOne(true);
  };

  dlg.onkeydown = (ev) => {
    const inSearch = document.activeElement === searchInput;
    if (ev.key === "ArrowDown" || ev.key === "ArrowUp") {
      ev.preventDefault();
      const items = Array.from(stage.querySelectorAll<HTMLButtonElement>("button.mp-row"));
      if (!items.length) return;
      const idx = items.indexOf(document.activeElement as HTMLButtonElement);
      const nextIdx = idx < 0 ? (ev.key === "ArrowDown" ? 0 : items.length - 1) : (idx + (ev.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
      items[nextIdx]?.focus();
      return;
    }
    if (ev.key === "ArrowRight" && !inSearch && level.kind === 1) {
      const focused = document.activeElement as HTMLElement | null;
      if (focused?.dataset.cliTarget) {
        ev.preventDefault();
        focused.click();
      }
      return;
    }
    if ((ev.key === "ArrowLeft" || (ev.key === "Backspace" && !inSearch)) && level.kind === 2) {
      ev.preventDefault();
      headerLeft.querySelector<HTMLButtonElement>(".mp-back-btn")?.click();
    }
  };

  function place() {
    if (!anchor) return;
    if (!anchor.isConnected) {
      close();
      return;
    }
    const box = (anchor.closest(".ask") ?? anchor).getBoundingClientRect();
    const above = box.top > innerHeight - box.bottom;
    dlg.dataset.placement = above ? "above" : "below";
    dlg.style.left = Math.max(8, Math.min(box.left, innerWidth - dlg.offsetWidth - 8)) + "px";
    dlg.style.top = above ? "auto" : box.bottom + 6 + "px";
    dlg.style.bottom = above ? innerHeight - box.top + 6 + "px" : "auto";
    dlg.style.maxHeight = Math.max(140, (above ? box.top : innerHeight - box.bottom) - 16) + "px";
  }

  if (anchor) window.addEventListener("resize", place);
  dlg.onclose = () => {
    window.removeEventListener("resize", place);
    if (refreshMenu === refreshCurrent) refreshMenu = undefined;
    dlg.remove();
  };

  refreshMenu = refreshCurrent;
  dlg.showModal();
  renderLevelOne();
  place();
  markDialogReady(dlg);
}

let refreshMenu: (() => void) | undefined;
registerAgentPickerRefresher(() => refreshMenu?.());

export function localModelFields(prefix: string, runtime: LocalModel | null | undefined) {
  return `<div class="field model-field">
    <label for="${prefix}-choose">${t("模型")}</label>
    <button id="${prefix}-choose" type="button" class="dd-trigger" data-model-picker="${prefix}" aria-label="模型 · ${runtime ? esc(modelName(runtime)) : "选择本机 CLI 和模型"}" aria-haspopup="dialog">
      <span class="dd-text">${runtime ? esc(modelName(runtime)) : t("选择本机 CLI 和模型", "Select CLI and model")}</span>${icon("chevronDown", 14)}
    </button>
    <input type="hidden" id="${prefix}-cli" value="${esc(runtime?.cli_id ?? "")}" data-command="${esc(runtime?.command ?? "")}">
    <input type="hidden" id="${prefix}-model" value="${esc(runtime?.model ?? "")}">
    ${runtime ? `<details class="model-check"><summary>测试连接</summary><span>将向模型发送简短请求，可能计费。</span><button type="button" class="btn" data-test-cli="${esc(runtime.cli_id)}" data-prefix="${prefix}">开始测试</button><output></output></details>` : ""}
  </div>`;
}

export function setupModelPickers() {
  document.addEventListener("click", (ev) => {
    const trigger = (ev.target as Element).closest<HTMLElement>("[data-model-picker]");
    if (!trigger) return;
    const prefix = trigger.dataset.modelPicker!;
    const cli = document.querySelector<HTMLInputElement>("#" + prefix + "-cli")!;
    const model = document.querySelector<HTMLInputElement>("#" + prefix + "-model")!;
    const host = trigger.closest(".sheet,.inspector");
    pickModel(
      cli.value ? { cli_id: cli.value, model: model.value, command: cli.dataset.command ?? "" } : null,
      (m) => {
        // Discovery may replace the picker while this dialog is open.
        const cli = host?.querySelector<HTMLInputElement>("#" + prefix + "-cli");
        const model = host?.querySelector<HTMLInputElement>("#" + prefix + "-model");
        if (!host?.isConnected || !cli || !model) return;
        cli.value = m.cli_id;
        cli.dataset.command = m.command;
        model.value = m.model;
        cli.dispatchEvent(new Event("change", { bubbles: true }));
      },
    );
  });
}
