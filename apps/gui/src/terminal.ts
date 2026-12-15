import { terminalHintDetector } from "./terminal-help";
import { Terminal, type ITheme } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { api, type PtySpawnPayload } from "./api";

const DARK_THEME: ITheme = {
  background: "#0a0b0d",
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
let resizeObserver: ResizeObserver | null = null;
let activeSessionId: string | null = null;
let onExitCallback: (() => void) | null = null;
let terminalListeners: Promise<unknown> | null = null;
let launchQueue = Promise.resolve();
let launchGeneration = 0;
let fitRaf = 0;
let outputRaf = 0;
let outputQueue = "";
let lastPtySize = "";
let hint = terminalHintDetector();
let onHint: ((message:string)=>void) | undefined;

function flushOutput(): void {
  outputRaf = 0;
  if (!outputQueue) return;
  const data = outputQueue;
  outputQueue = "";
  term?.write(data);
  const message = hint(data);
  if (message) onHint?.(message);
}

function ensureListeners(): Promise<unknown> {
  terminalListeners ??= Promise.all([
    api.onPtyOutput((ev) => {
      if (ev.session_id !== activeSessionId) return;
      outputQueue += ev.data;
      if (!outputRaf) outputRaf = requestAnimationFrame(flushOutput);
    }),
    api.onPtyExit((ev) => {
      if (ev.session_id === activeSessionId) {
        activeSessionId = null;
        term?.writeln("\r\n\x1b[2m[进程已退出]\x1b[0m");
        onExitCallback?.();
      }
    }),
  ]);
  return terminalListeners;
}

function ensureTerminal(theme: "dark" | "light") {
  if (!hostEl) {
    hostEl = document.createElement("div");
    hostEl.className = "pty-xterm-host";
  }
  if (!term) {
    fitAddon = new FitAddon();
    term = new Terminal({
      cursorBlink: true,
      fontSize: 13,
      lineHeight: 1.4,
      fontFamily: 'ui-monospace, "SF Mono", Menlo, Consolas, monospace',
      scrollback: 5000,
      theme: theme === "light" ? LIGHT_THEME : DARK_THEME,
    });
    term.loadAddon(fitAddon);
    term.open(hostEl);
    term.onData((data) => {
      if (activeSessionId) {
        void api.ptyWrite(activeSessionId, data);
      }
    });
    resizeObserver = new ResizeObserver(() => scheduleFit());
    resizeObserver.observe(hostEl);
  }
}

function scheduleFit() {
  if (fitRaf) cancelAnimationFrame(fitRaf);
  fitRaf = requestAnimationFrame(() => {
    fitRaf = 0;
    if (!term || !fitAddon || !hostEl || !hostEl.isConnected) return;
    const rect = hostEl.getBoundingClientRect();
    if (rect.width < 40 || rect.height < 40) return;
    fitAddon.fit();
    if (activeSessionId) {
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

export function attachTerminal(
  mountEl: HTMLElement,
  theme: "dark" | "light",
  preserveFocus = false,
): void {
  ensureTerminal(theme);
  syncTerminalTheme(theme);
  if (hostEl && hostEl.parentElement !== mountEl) {
    mountEl.innerHTML = "";
    mountEl.appendChild(hostEl);
  }
  scheduleFit();
  if (preserveFocus) {
    term?.focus();
  }
}

export async function startTerminalSession(params: {
  mountEl: HTMLElement;
  question?: string;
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
    await ensureListeners();
    if (generation !== launchGeneration) return null;
    const mount = document.getElementById("terminal-mount") ?? params.mountEl;
    attachTerminal(mount, params.theme, false);
    if (activeSessionId) {
      const previous = activeSessionId;
      activeSessionId = null;
      await api.ptyClose(previous);
    }
    if (generation !== launchGeneration) return null;
    onExitCallback = () => {
      if (generation === launchGeneration) params.onExit();
    };
    term?.reset();
    fitAddon?.fit();
    outputQueue = "";
    lastPtySize = "";

    const sessionId = crypto.randomUUID();
    hint = terminalHintDetector();
    onHint = params.onHint;
    activeSessionId = sessionId;
    try {
      const payload = await api.ptySpawn({
        sessionId,
        question: params.question,
        botId: params.botId,
        runId: params.runId,
        cliId: params.cliId,
        model: params.model,
        cols: Math.max(20, term?.cols ?? 80),
        rows: Math.max(4, term?.rows ?? 20),
      });
      if (generation !== launchGeneration) {
        await api.ptyClose(payload.session_id);
        return null;
      }
      if (payload.session_id === "preview-pty") {
        activeSessionId = payload.session_id;
        term?.writeln(`\x1b[2m[预览模式] 将在 ${payload.work_dir} 启动 ${payload.cli_id}\x1b[0m`);
      }
      term?.focus();
      scheduleFit();
      return payload;
    } catch (error) {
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
  onExitCallback = null;
  onHint = undefined;
  hint = terminalHintDetector();
  outputQueue = "";
  if (outputRaf) {
    cancelAnimationFrame(outputRaf);
    outputRaf = 0;
  }
  lastPtySize = "";
  if (fitRaf) {
    cancelAnimationFrame(fitRaf);
    fitRaf = 0;
  }
  resizeObserver?.disconnect();
  resizeObserver = null;
  term?.dispose();
  term = null;
  fitAddon = null;
  hostEl?.remove();
  hostEl = null;
}
