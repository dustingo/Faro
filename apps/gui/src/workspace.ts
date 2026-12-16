import { animateDetachedExit, prefersReducedMotion } from "./modal-motion";
import { closeAnySelect, enhanceSelectsIn } from "./select";
import { requestRender, state } from "./state";

const markup = new Map<string, string>();
const compact = matchMedia("(max-width: 759px)");

export function animateIn(el: Element | null, kind: "page" | "drawer" | "sheet" | "card" | "backdrop"): void {
  if (!el || prefersReducedMotion()) return;
  if (kind === "backdrop") {
    el.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 180, easing: "ease-out" });
    return;
  }
  const from = {
    page: "translateY(5px)",
    drawer: "translateX(24px)",
    sheet: "translateY(8px) scale(.975)",
    card: "translateY(8px) scale(.985)",
  }[kind];
  el.animate([{ opacity: kind === "page" ? 0.55 : 0, transform: from }, { opacity: 1, transform: "none" }],
    { duration: kind === "page" ? 170 : 210, easing: kind === "sheet" ? "cubic-bezier(.16,1,.3,1)" : "cubic-bezier(.2,.85,.25,1)" });
}

// Compare generated markup, never the live DOM (selects, xterm and drafts mutate it).
export function updateRegion(id: string, html: string, force = false): boolean {
  if (!force && markup.get(id) === html) return false;
  const host = document.getElementById(id)!;
  const focus = document.activeElement;
  const focusedId = !force && focus && host.contains(focus) ? focus.id : "";
  const body = host.querySelector(".sheet-body");
  const scroll = body?.scrollTop ?? 0;
  const mode = host.querySelector<HTMLElement>('[data-task-mode][aria-pressed="true"]')?.dataset.taskMode;
  if (host.querySelector(".dd.open")) closeAnySelect();
  if ((id === "sheets" || id === "menu") && !html && host.firstElementChild) {
    animateDetachedExit(host, id === "menu" ? 115 : 150);
  }
  markup.set(id, html);
  host.innerHTML = html;
  enhanceSelectsIn(host);
  if (body) host.querySelector(".sheet-body")?.scrollTo(0, scroll);
  if (mode && !prefersReducedMotion()) {
    const selected = host.querySelector<HTMLElement>('[data-task-mode][aria-pressed="true"]');
    const previous = host.querySelector<HTMLElement>(`[data-task-mode="${mode}"]`);
    if (selected && previous && selected !== previous) {
      host.querySelector(".mode-thumb")?.animate(
        [{ transform: `translateX(${previous.offsetLeft - selected.offsetLeft}px)` }, { transform: "none" }],
        { duration: 210, easing: "cubic-bezier(.2,.85,.25,1)" });
    }
  }
  if (focusedId) document.getElementById(focusedId)?.focus({ preventScroll: true });
  return true;
}

let returnFocus = "";
export function syncSheet(previous: string, current: string): void {
  const shell = document.querySelector<HTMLElement>(".ide-shell")!;
  if (current && !previous) returnFocus = document.activeElement?.id ?? "";
  shell.inert = !!current;
  if (!current) {
    document.getElementById(returnFocus)?.focus({ preventScroll: true });
    return;
  }
  const sheet = current === "settings"
    ? document.querySelector<HTMLElement>(".settings-sheet:not([data-closing])")
    : document.querySelector<HTMLElement>(".sheet:not(.settings-sheet):not([data-closing])");
  if (!sheet) return;
  sheet.setAttribute("role", "dialog");
  sheet.setAttribute("aria-modal", "true");
  sheet.setAttribute("aria-label", sheet.querySelector(".sheet-title")?.textContent ?? "");
  if (current !== previous) {
    animateIn(sheet.closest(".sheet-backdrop"), "backdrop");
    animateIn(sheet, "sheet");
  }
  if (!sheet.contains(document.activeElement)) {
    const first = sheet.querySelector<HTMLElement>('input:not([type="hidden"]):not(:disabled), textarea:not(:disabled), button:not(:disabled)');
    first?.focus({ preventScroll: true });
  }
}

export function setRailOpen(open: boolean): void {
  const show = compact.matches && open;
  document.querySelector(".ide-shell")?.classList.toggle("show-rail", show);
  document.getElementById("sidebar")!.inert = compact.matches && !show;
  document.querySelector<HTMLElement>(".canvas")!.inert = show;
}

export function setupNavigation(): void {
  setRailOpen(false);
  compact.addEventListener("change", () => setRailOpen(false));
  document.getElementById("sidebar-dismiss")!.addEventListener("click", () => setRailOpen(false));
  document.addEventListener("click", ev => {
    if ((ev.target as Element).closest("[data-select-bot], [data-center], #btn-open-create-bot")) setRailOpen(false);
  }, true);
  document.addEventListener("keydown", ev => {
    if (ev.key === "Escape" && document.querySelector(".show-rail") && !state.contextMenu && !state.createDraft) {
      ev.preventDefault();
      setRailOpen(false);
    }
  });
  document.addEventListener("scroll", ev => {
    if (state.contextMenu && ev.target instanceof Element && ev.target.matches(".rail-bots,.canvas-scroll,.insp-body")) {
      state.contextMenu = null;
      requestRender();
    }
  }, { capture: true, passive: true });
}
