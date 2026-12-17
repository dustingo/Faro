import { terminalHintDetector } from "./terminal-help";
import { Terminal, type ITheme } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { api, type PtySpawnPayload } from "./api";
import { ACTIVE_MODAL_SELECTOR } from "./modal-motion";

const DARK_THEME: ITheme = {
  background: "#101013",
  foreground: "#f0f1f4",
  cursor: "#38bdf8",
  cursorAccent: "#0a0b0d",
  selectionBackground: "rgba(56, 189, 248, 0.24)",
};

const LIGHT_THEME: ITheme = {
  background: "#ffffff",
  foreground: "#111318",
  cursor: "#0284c7",
  cursorAccent: "#ffffff",
  selectionBackground: "rgba(2, 132, 199, 0.2)",
};

let hostEl: HTMLDivElement | null = null;
let term: Terminal | null = null;
let fitAddon: FitAddon | null = null;
let webglAddon: import("@xterm/addon-webgl").WebglAddon | null = null;
let resizeObserver: ResizeObserver | null = null;
let activeSessionId: string | null = null;
let launchQueue = Promise.resolve();
let launchGeneration = 0;
let fitRaf = 0;
let lastPtySize = "";
let ready = false;
const savedSize = Number(localStorage.getItem("faro.terminal.font"));
let fontSize = savedSize >= 11 && savedSize <= 22 ? savedSize : 14;

export function focusTerminal() {
  if (ready && hostEl?.getClientRects().length && !document.querySelector(ACTIVE_MODAL_SELECTOR)) term?.focus();
}

async function enableGpu(terminal: Terminal) {
  let addon: import("@xterm/addon-webgl").WebglAddon | undefined;
  try {
    const { WebglAddon } = await import("@xterm/addon-webgl");
    if (term !== terminal || !terminal.element?.isConnected) return;
    const renderer = new WebglAddon();
    addon = renderer;
    webglAddon = renderer;
    renderer.onContextLoss(() => {
      if (webglAddon === renderer) webglAddon = null;
      renderer.dispose();
    });
    terminal.loadAddon(renderer);
  } catch {
    // The built-in DOM renderer also works on WebViews without WebGL2.
    addon?.dispose();
  }
}

export function attachTerminal(
  mountEl: HTMLElement,
  theme: "dark" | "light",
  preserveFocus = false,
): void {
  if (!hostEl) {
    hostEl = document.createElement("div");
    hostEl.className = "pty-xterm-host";
  }
  if (hostEl.parentElement !== mountEl) mountEl.replaceChildren(hostEl);
  if (!term) {
    fitAddon = new FitAddon();
    term = new Terminal({
      cursorBlink: true,
      fontSize,
      lineHeight: 1.26,
      fontFamily: 'ui-monospace, "SF Mono", Menlo, Consolas, monospace',
      scrollback: 2000,
      theme: theme === "light" ? LIGHT_THEME : DARK_THEME,
    });
    term.loadAddon(fitAddon);
    term.open(hostEl);
    term.attachCustomKeyEventHandler(ev => {
      if (!(ev.metaKey || ev.ctrlKey) || !["+", "=", "-", "0"].includes(ev.key)) return true;
      ev.preventDefault();
      if (ev.type === "keydown" && term) {
        fontSize = ev.key === "0" ? 14 : Math.max(11, Math.min(22, fontSize + (ev.key === "-" ? -1 : 1)));
        term.options.fontSize = fontSize;
        localStorage.setItem("faro.terminal.font", String(fontSize));
        scheduleFit();
      }
      return false;
    });
    void enableGpu(term);
    let inputQueue = Promise.resolve();
    term.onData((data) => {
      const id = activeSessionId;
      if (!id) return;
      inputQueue = inputQueue.then(async () => {
        if (id === activeSessionId) await api.ptyWrite(id, data);
      }).catch((err) => {
        if (id === activeSessionId) console.warn("PTY write failed", err);
      });
    });
    resizeObserver = new ResizeObserver(() => scheduleFit());
    resizeObserver.observe(hostEl);
  }
  scheduleFit();
  if (preserveFocus) term.focus();
}

function scheduleFit() {
  if (fitRaf) return;
  fitRaf = requestAnimationFrame(() => {
    fitRaf = 0;
    if (!term || !fitAddon || !hostEl || !hostEl.isConnected) return;
    const rect = hostEl.getBoundingClientRect();
    if (rect.width < 40 || rect.height < 40) return;
    fitAddon.fit();
    if (activeSessionId && ready) {
      const size = `${term.cols}x${term.rows}`;
      if (size === lastPtySize) return;
      lastPtySize = size;
      void api.ptyResize(activeSessionId, term.cols, term.rows);
    }
  });
}

export function syncTerminalTheme(theme: "dark" | "light"): void {
  if (term) {
    term.options.theme = theme === "light" ? LIGHT_THEME : DARK_THEME;
  }
}

export async function startTerminalSession(params: {
  mountEl: HTMLElement;
  question?: string;
  runtimeId?: string;
  onFirstOutput: () => void;
  botId: string;
  runId: number;
  cliId: string;
  model: string;
  theme: "dark" | "light";
  onExit: () => void;
  onHint: (message:string)=>void;
}): Promise<PtySpawnPayload | null> {
  const generation = ++launchGeneration;
  const launch = launchQueue.then(async () => {
    if (generation !== launchGeneration) return null;
    ready = false;
    const mount = document.getElementById("terminal-mount") ?? params.mountEl;
    attachTerminal(mount, params.theme, false);
    if (activeSessionId) {
      const previous = activeSessionId;
      activeSessionId = null;
      await api.ptyClose(previous);
    }
    if (generation !== launchGeneration) return null;
    // reset() does not discard xterm's pending writes. Restart with a fresh parser.
    if (lastPtySize) {
      releaseTerminal();
      attachTerminal(mount, params.theme);
    }
    const terminal = term!;
    const firstPaint = terminal.onRender(({start, end}) => {
      if (generation !== launchGeneration) return firstPaint.dispose();
      const buffer = terminal.buffer.active;
      for (let i = start; i <= end; i++) {
        if (buffer.getLine(buffer.viewportY + i)?.translateToString(true).trim()) {
          firstPaint.dispose();
          params.onFirstOutput();
          break;
        }
      }
    });
    fitAddon?.fit();
    const cols = Math.max(20, terminal.cols);
    const rows = Math.max(4, terminal.rows);
    lastPtySize = `${cols}x${rows}`;
    const sessionId = crypto.randomUUID();
    const hint = terminalHintDetector();
    const decoder = new TextDecoder();
    activeSessionId = sessionId;
    try {
      const payload = await api.ptySpawn({
        sessionId,
        question: params.question,
        runtimeId: params.runtimeId,
        botId: params.botId,
        runId: params.runId,
        cliId: params.cliId,
        model: params.model,
        cols, rows,
      }, (bytes) => {
        if (generation !== launchGeneration || activeSessionId !== sessionId) return;
        if (!bytes.byteLength) {
          activeSessionId = null;
          ready = false;
          terminal.writeln(decoder.decode() + "\r\n\x1b[2m[进程已退出]\x1b[0m");
          params.onExit();
          return;
        }
        const data = decoder.decode(bytes, { stream: true });
        // Acknowledge every parsed chunk: the reader never depends on a batch
        // size we would have to keep in sync, and surplus receipts are cheap.
        const acknowledge = () => {
          if (sessionId !== activeSessionId) return;
          void api.ptyParsed(sessionId).catch(() => {
            if (sessionId !== activeSessionId) return;
            void api.ptyClose(sessionId);
            params.onHint("终端连接中断，请重新启动。");
          });
        };
        terminal.write(data, acknowledge);
        const message = hint(data);
        if (message) params.onHint(message);
      });
      if (generation !== launchGeneration) {
        await api.ptyClose(payload.session_id);
        return null;
      }
      if (payload.session_id === "preview-pty") {
        activeSessionId = payload.session_id;
        term?.writeln(`\x1b[2m[预览模式] 将在 ${payload.work_dir} 启动 ${payload.cli_id}\x1b[0m`);
      }
      ready = activeSessionId !== null;
      if (document.activeElement === document.body || mount.closest("#dock")?.contains(document.activeElement)) focusTerminal();
      scheduleFit();
      return payload;
    } catch (error) {
      firstPaint.dispose();
      if (activeSessionId === sessionId) activeSessionId = null;
      if (generation !== launchGeneration) return null;
      throw error;
    }
  });
  launchQueue = launch.then(() => {}, () => {});
  return launch;
}

export function disposeTerminal(): void {
  launchGeneration++;
  if (activeSessionId) {
    const prev = activeSessionId;
    activeSessionId = null;
    void api.ptyClose(prev);
  }
  releaseTerminal();
}

function releaseTerminal(): void {
  ready = false;
  lastPtySize = "";
  if (fitRaf) {
    cancelAnimationFrame(fitRaf);
    fitRaf = 0;
  }
  resizeObserver?.disconnect();
  resizeObserver = null;
  webglAddon?.dispose();
  webglAddon = null;
  term?.dispose();
  term = null;
  fitAddon = null;
  hostEl?.remove();
  hostEl = null;
}
