export const ACTIVE_MODAL_SELECTOR = ".sheet:not([data-closing]),dialog[open]:not([data-closing])";
export const ACTIVE_NON_SETTINGS_MODAL_SELECTOR =
  ".sheet:not(.settings-sheet):not([data-closing]),dialog[open]:not([data-closing])";

const reduceMotion = matchMedia("(prefers-reduced-motion: reduce)");

export function prefersReducedMotion(): boolean {
  return reduceMotion.matches;
}

function isOutsideRect(rect: DOMRect, x: number, y: number): boolean {
  return x < rect.left || x > rect.right || y < rect.top || y > rect.bottom;
}

export function prepareSmoothDialog(
  dlg: HTMLDialogElement,
  options?: { closeOnBackdrop?: boolean; durationMs?: number },
): () => void {
  const closeOnBackdrop = options?.closeOnBackdrop ?? true;
  const durationMs = options?.durationMs ?? 145;
  let timer = 0;

  const close = () => {
    if (!dlg.open || dlg.dataset.closing === "1") return;
    if (prefersReducedMotion()) {
      dlg.close();
      return;
    }
    dlg.dataset.closing = "1";
    let finished = false;
    const finish = () => {
      if (finished) return;
      finished = true;
      window.clearTimeout(timer);
      dlg.removeEventListener("animationend", onEnd);
      delete dlg.dataset.closing;
      if (dlg.open) dlg.close();
    };
    const onEnd = (ev: AnimationEvent) => {
      if (ev.target === dlg) finish();
    };
    dlg.addEventListener("animationend", onEnd);
    timer = window.setTimeout(finish, durationMs + 40);
  };

  dlg.addEventListener("cancel", (ev) => {
    ev.preventDefault();
    close();
  });

  if (closeOnBackdrop) {
    let downPointerId: number | null = null;
    dlg.addEventListener("pointerdown", (ev) => {
      if (ev.button !== 0 || ev.target !== dlg) {
        downPointerId = null;
        return;
      }
      downPointerId = isOutsideRect(dlg.getBoundingClientRect(), ev.clientX, ev.clientY) ? ev.pointerId : null;
    });
    dlg.addEventListener("pointerup", (ev) => {
      if (downPointerId === null || ev.pointerId !== downPointerId) return;
      downPointerId = null;
      if (ev.target === dlg && isOutsideRect(dlg.getBoundingClientRect(), ev.clientX, ev.clientY)) {
        close();
      }
    });
    dlg.addEventListener("pointercancel", () => {
      downPointerId = null;
    });
  }

  return close;
}

export function markDialogReady(dlg: HTMLDialogElement): void {
  dlg.dataset.ready = "1";
}

export function bindBackdropDismiss(
  backdrop: HTMLElement | null,
  onClose: () => void,
  canClose?: () => boolean,
): void {
  if (!backdrop) return;
  let downPointerId: number | null = null;
  backdrop.addEventListener("pointerdown", (ev) => {
    if (ev.button !== 0 || ev.target !== backdrop) {
      downPointerId = null;
      return;
    }
    downPointerId = ev.pointerId;
  });
  backdrop.addEventListener("pointerup", (ev) => {
    if (downPointerId === null || ev.pointerId !== downPointerId) return;
    downPointerId = null;
    if (ev.target === backdrop && (!canClose || canClose())) {
      onClose();
    }
  });
  backdrop.addEventListener("pointercancel", () => {
    downPointerId = null;
  });
}

export function animateDetachedExit(host: HTMLElement, durationMs = 150): void {
  if (prefersReducedMotion()) return;
  const node = host.firstElementChild as HTMLElement | null;
  if (!node) return;
  if (node.id) node.removeAttribute("id");
  node.querySelectorAll("[id]").forEach((el) => el.removeAttribute("id"));
  node.inert = true;
  node.setAttribute("aria-hidden", "true");
  node.dataset.closing = "1";
  node.classList.add("is-closing");
  node.querySelectorAll<HTMLElement>(".sheet").forEach((s) => {
    s.dataset.closing = "1";
  });
  document.body.appendChild(node);
  window.setTimeout(() => node.remove(), durationMs + 25);
}
