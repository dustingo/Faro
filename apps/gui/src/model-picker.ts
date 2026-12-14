import { type DetectedAgentCli } from "./api";
import { refreshAgentClis, isProbingAgentClis, registerAgentPickerRefresher } from "./actions";
import { esc } from "./bot-fields";
import { icon } from "./icons";
import { state, type LocalModel } from "./state";
import { t } from "./i18n";

const key = "faro.recentModels";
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

export function pickModel(initial: LocalModel | null, choose: (m: LocalModel) => void, _explore = false) {
  const dlg = document.createElement("dialog");
  dlg.className = "commands model-menu";
  dlg.ariaLabel = t("选择模型", "Select a model");
  document.body.append(dlg);
  dlg.innerHTML = `<header><strong>${dlg.ariaLabel}</strong><button class="icon-btn" title="关闭">${icon("x")}</button></header><section></section>`;
  dlg.querySelector("button")!.onclick = () => dlg.close();
  const list = dlg.querySelector("section")!;
  const select = (m: LocalModel) => {
    dlg.close();
    choose(m);
  };
  function item(label: string, click: () => void, symbol = "", active = false) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "rail-entry" + (active ? " active" : "");
    button.innerHTML = `<span class="command-label">${esc(label)}</span>${symbol}`;
    button.onclick = click;
    list.append(button);
  }
  function levelTwo(cli: DetectedAgentCli) {
    list.replaceChildren();
    item("‹  " + cli.name, levelOne);
    if(cli.note)list.insertAdjacentHTML("beforeend", `<small>${esc(cli.note)}</small>`);
    const options = [
      { id: "", label: t("CLI 默认模型") },
      ...cli.models.filter((m) => m.id && m.id !== "default"),
    ];
    for (const m of options) {
      const selected =
        initial?.cli_id === cli.id && (initial.model === "default" ? "" : initial.model) === m.id;
      const label = m.label && options.filter((v) => v.label === m.label).length === 1 ? m.label : m.id;
      item(
        label,
        () => select({ cli_id: cli.id, model: m.id, command: cli.command }),
        selected ? icon("check") : "",
        selected,
      );
    }
    list.querySelector<HTMLButtonElement>(".active,button:nth-child(2)")?.focus();
  }
  function levelOne() {
    if (!dlg.open) return;
    list.replaceChildren();
    if (state.agentClis === null) {
      list.textContent = t("正在检测本机 CLI…");
      if (!isProbingAgentClis()) void refreshAgentClis();
      return;
    }
    const clis = state.agentClis;
    const saved = recent();
    if (saved.length) {
      list.insertAdjacentHTML("beforeend", "<small>最近使用</small>");
      for (const m of saved) item(modelName(m), () => select(m));
    }
    list.insertAdjacentHTML("beforeend", "<small>本机 CLI</small>");
    for (const cli of clis)
      item(cli.name, () => levelTwo(cli), icon("chevronRight"), initial?.cli_id === cli.id);
    if (!clis.length) list.append(t("未发现可用 CLI。")+"请先在终端安装并登录 CLI，然后重新探测。");
    item(t("重新探测"), () => void refreshAgentClis());
    list.querySelector("button")?.focus();
  }
  dlg.onkeydown = (ev) => {
    if (!["ArrowDown", "ArrowUp"].includes(ev.key)) return;
    ev.preventDefault();
    const items = Array.from(list.querySelectorAll("button"));
    const n = items.indexOf(document.activeElement as HTMLButtonElement);
    items[(n + (ev.key === "ArrowDown" ? 1 : -1) + items.length) % items.length]?.focus();
  };
  dlg.onclose = () => {
    if (refreshMenu === levelOne) refreshMenu = undefined;
    dlg.remove();
  };
  refreshMenu = levelOne;
  dlg.showModal();
  levelOne();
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
