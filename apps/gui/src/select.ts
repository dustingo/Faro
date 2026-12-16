/**
 * 自绘下拉菜单。
 *
 * 原生 `<select>` 的闭合框可以靠 CSS 改，但展开后的选项列表由操作系统绘制，
 * 在 macOS 上永远是系统那个浅色圆角菜单，和本应用的深色界面冲突，CSS 也无法
 * 触及。所以这里把原生元素保留为**唯一数据源**（隐藏但仍在 DOM 里），另画
 * 触发器和弹层：
 *
 * - 读取用 `select.value`，和以前完全一样；现有读值代码不用改
 * - 选中后写回 `select.value` 并派发 `change`，现有监听照常触发
 * - 触发器是 `<button>`，键盘可开合；方向键 / Home / End / Enter / Esc 都能用
 *
 * 用法：`enhanceSelectsIn(container)`，幂等。
 */

import { prefersReducedMotion } from "./modal-motion";

const ENHANCED = "faroSelect";

/** 屏幕上同时只允许一个下拉展开。 */
let openMenu: ((instant?: boolean) => void) | null = null;

export function closeAnySelect(): void {
  openMenu?.(true);
  openMenu = null;
}

function labelFor(opt: HTMLOptionElement): string {
  return opt.label || opt.textContent?.trim() || opt.value;
}

function currentLabel(select: HTMLSelectElement): string {
  const opt = select.selectedOptions[0] ?? select.options[select.selectedIndex];
  return opt ? labelFor(opt) : select.dataset.placeholder ?? "";
}

/** 把 `<select>` 换成自绘外观。原元素保留在 DOM 中作为数据源。 */
export function enhanceSelect(select: HTMLSelectElement): void {
  if (select.dataset[ENHANCED] === "1") {
    syncTrigger(select);
    return;
  }
  select.dataset[ENHANCED] = "1";

  const wrap = document.createElement("div");
  wrap.className = "dd";
  select.parentNode?.insertBefore(wrap, select);
  wrap.appendChild(select);
  select.classList.add("dd-native");
  select.tabIndex = -1;
  select.setAttribute("aria-hidden", "true");

  const trigger = document.createElement("button");
  trigger.type = "button";
  trigger.className = "dd-trigger";
  trigger.setAttribute("aria-haspopup", "listbox");
  trigger.setAttribute("aria-expanded", "false");
  trigger.disabled = select.disabled;

  const text = document.createElement("span");
  text.className = "dd-text";
  const caret = document.createElement("span");
  caret.className = "dd-caret";
  caret.setAttribute("aria-hidden", "true");
  trigger.append(text, caret);
  wrap.appendChild(trigger);

  let menu: HTMLDivElement | null = null;
  let activeIndex = -1;

  const refresh = () => {
    text.textContent = currentLabel(select);
    trigger.title = text.textContent;
    const label = select.getAttribute("aria-label") ?? select.labels?.[0]?.textContent?.trim();
    if (label) trigger.setAttribute("aria-label", `${label}：${text.textContent}`);
  };

  const optionEls = (): HTMLButtonElement[] =>
    menu ? Array.from(menu.querySelectorAll<HTMLButtonElement>(".dd-option:not([disabled])")) : [];

  const highlight = (index: number) => {
    const items = optionEls();
    if (items.length === 0) return;
    activeIndex = (index + items.length) % items.length;
    items.forEach((el, i) => {
      el.classList.toggle("active", i === activeIndex);
      if (i === activeIndex) el.scrollIntoView({ block: "nearest" });
    });
  };

  const onDocDown = (ev: MouseEvent) => {
    const target = ev.target as Node;
    if (wrap.contains(target) || menu?.contains(target)) return;
    close(false);
  };

  const onDocKey = (ev: KeyboardEvent) => {
    if (!menu) return;
    switch (ev.key) {
      case "Tab":
        close(false);
        break;
      case "Escape":
        ev.preventDefault();
        close(true);
        break;
      case "ArrowDown":
        ev.preventDefault();
        highlight(activeIndex + 1);
        break;
      case "ArrowUp":
        ev.preventDefault();
        highlight(activeIndex - 1);
        break;
      case "Home":
        ev.preventDefault();
        highlight(0);
        break;
      case "End":
        ev.preventDefault();
        highlight(optionEls().length - 1);
        break;
      case "Enter":
        ev.preventDefault();
        chooseActive();
        break;
    }
  };

  const onViewportChange = (ev: Event) => {
    if (ev.target !== menu) close(false);
  };

  function close(restoreFocus: boolean, instant = false): void {
    if (!menu) return;
    const closingMenu = menu;
    menu = null;
    activeIndex = -1;
    wrap.classList.remove("open");
    trigger.setAttribute("aria-expanded", "false");
    document.removeEventListener("mousedown", onDocDown, true);
    document.removeEventListener("keydown", onDocKey, true);
    window.removeEventListener("resize", onViewportChange, true);
    window.removeEventListener("scroll", onViewportChange, true);
    if (openMenu === closeAll) openMenu = null;
    if (restoreFocus) trigger.focus();
    if (instant || prefersReducedMotion()) {
      closingMenu.remove();
    } else {
      closingMenu.classList.add("is-closing");
      window.setTimeout(() => closingMenu.remove(), 125);
    }
  }

  /** 无参包装，供 closeAnySelect 调用。 */
  function closeAll(instant = false): void {
    close(false, instant);
  }

  function chooseActive(): void {
    const items = optionEls();
    if (activeIndex < 0 || !items[activeIndex]) return;
    choose(items[activeIndex].dataset.value ?? "");
  }

  function choose(value: string): void {
    if (select.value === value) {
      refresh();
      close(true);
      return;
    }
    select.value = value;
    refresh();
    // 顺序要紧：先收掉弹层与监听，再派发 change。
    // 现有监听（如模板选择、工具类型）会调 render() 重写整棵 DOM，
    // 若先派发，事件处理期间本组件的节点已被替换，后续 close() 会操作孤儿节点。
    close(false);
    select.dispatchEvent(new Event("change", { bubbles: true }));
    // 监听可能已重渲染；若原触发器仍在文档里，把焦点还回去。
    if (trigger.isConnected) trigger.focus();
  }

  function open(): void {
    if (menu || select.disabled) return;
    closeAnySelect();

    menu = document.createElement("div");
    menu.className = "dd-menu";
    menu.setAttribute("role", "listbox");

    // 扁平化 option / optgroup，分组标题渲染成不可点的说明行。
    const walk = (parent: Element) => {
      Array.from(parent.children).forEach((child) => {
        if (child.tagName === "OPTGROUP") {
          const group = child as HTMLOptGroupElement;
          const head = document.createElement("div");
          head.className = "dd-group";
          head.textContent = group.label;
          menu!.appendChild(head);
          walk(group);
        } else if (child.tagName === "OPTION") {
          const opt = child as HTMLOptionElement;
          const item = document.createElement("button");
          item.type = "button";
          item.className = "dd-option";
          item.setAttribute("role", "option");
          item.tabIndex = -1;
          item.dataset.value = opt.value;
          item.textContent = labelFor(opt);
          item.disabled = opt.disabled || Boolean(opt.closest("optgroup")?.disabled);
          const selected = opt.value === select.value;
          item.setAttribute("aria-selected", String(selected));
          if (selected) item.classList.add("selected");
          item.addEventListener("click", () => choose(opt.value));
          item.addEventListener("mousemove", () => {
            const idx = optionEls().indexOf(item);
            if (idx >= 0 && idx !== activeIndex) highlight(idx);
          });
          menu!.appendChild(item);
        }
      });
    };
    walk(select);

    // 挂在 body 上定位，避免被侧栏 / 弹窗的 overflow 裁掉。
    document.body.appendChild(menu);
    wrap.classList.add("open");
    trigger.setAttribute("aria-expanded", "true");

    // 先量尺寸再决定朝上还是朝下。
    const r = trigger.getBoundingClientRect();
    const gap = 4;
    const menuH = menu.offsetHeight;
    const spaceBelow = window.innerHeight - r.bottom - gap;
    const spaceAbove = r.top - gap;

    menu.style.minWidth = `${r.width}px`;
    menu.style.maxWidth = `${Math.max(r.width, 320)}px`;
    menu.style.left = `${Math.max(8, Math.min(r.left, window.innerWidth - menu.offsetWidth - 8))}px`;
    if (spaceBelow < menuH && spaceAbove > spaceBelow) {
      menu.style.bottom = `${window.innerHeight - r.top + gap}px`;
      menu.classList.add("up");
    } else {
      menu.style.top = `${r.bottom + gap}px`;
    }

    const selectedIdx = optionEls().findIndex((el) => el.classList.contains("selected"));
    highlight(selectedIdx >= 0 ? selectedIdx : 0);

    openMenu = closeAll;
    document.addEventListener("mousedown", onDocDown, true);
    document.addEventListener("keydown", onDocKey, true);
    window.addEventListener("resize", onViewportChange, true);
    window.addEventListener("scroll", onViewportChange, true);
  }

  trigger.addEventListener("click", () => (menu ? close(true) : open()));
  trigger.addEventListener("keydown", (ev) => {
    if (!menu && (ev.key === "ArrowDown" || ev.key === "ArrowUp")) {
      ev.preventDefault();
      open();
    }
  });

  // 外部改值（如套用模板）后同步触发器文案。
  select.addEventListener("change", refresh);
  refresh();
}

/** 外部改了值但没派发事件时调用，同步触发器文案。 */
export function syncTrigger(select: HTMLSelectElement): void {
  const wrap = select.closest(".dd");
  if (!wrap) return;
  const text = wrap.querySelector<HTMLElement>(".dd-text");
  if (text) text.textContent = currentLabel(select);
}

/** 增强容器内所有尚未处理的 select。重渲染后重复调用是安全的。 */
export function enhanceSelectsIn(root: ParentNode): void {
  root.querySelectorAll<HTMLSelectElement>("select").forEach((el) => {
    if (el.dataset[ENHANCED] === "1") {
      // 重渲染后原生元素可能是新节点但仍带着旧标记：补一次 class 与文案同步。
      if (!el.classList.contains("dd-native")) el.classList.add("dd-native");
      syncTrigger(el);
      return;
    }
    enhanceSelect(el);
  });
}
