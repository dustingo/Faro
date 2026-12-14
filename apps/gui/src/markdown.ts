// shortcut: covers GFM subset for bot/AI output (no raw HTML, reference links, or Setext headings); swap in marked + DOMPurify if full CommonMark is needed.

function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function isSafeUrl(escapedUrl: string): boolean {
  const trimmed = escapedUrl.trim();
  if (!trimmed || /[\s\x00-\x1f]/.test(trimmed)) return false;
  return /^(?:https?:\/\/|mailto:)/i.test(trimmed);
}

function applyInlineStyles(text: string): string {
  return text
    .replace(/\*\*\*([^\s*](?:[^*]*?[^\s*])?)\*\*\*/g, "<strong><em>$1</em></strong>")
    .replace(/\*\*([^\s*](?:[^*]*?[^\s*])?)\*\*/g, "<strong>$1</strong>")
    .replace(/(^|[^\w])__([^\s_](?:.*?[^\s_])?)__(?=[^\w]|$)/g, "$1<strong>$2</strong>")
    .replace(/\*([^\s*](?:[^*]*?[^\s*])?)\*/g, "<em>$1</em>")
    .replace(/(^|[^A-Za-z0-9_])_([^\s_](?:[^_]*?[^\s_])?)_(?=[^A-Za-z0-9_]|$)/g, "$1<em>$2</em>")
    .replace(/~~([^\s~](?:.*?[^\s~])?)~~/g, "<del>$1</del>");
}

function renderInline(raw: string): string {
  if (!raw) return "";

  // 1. Extract inline code spans before HTML escaping or emphasis rules touch them.
  const codeTokens: string[] = [];
  let out = "";
  let i = 0;
  while (i < raw.length) {
    if (raw[i] === "`") {
      let tickLen = 0;
      while (i + tickLen < raw.length && raw[i + tickLen] === "`") tickLen++;
      let closeIdx = -1;
      let j = i + tickLen;
      while (j < raw.length) {
        if (raw[j] === "`") {
          let run = 0;
          while (j + run < raw.length && raw[j + run] === "`") run++;
          if (run === tickLen) {
            closeIdx = j;
            break;
          }
          j += run;
        } else {
          j++;
        }
      }
      if (closeIdx !== -1) {
        let code = raw.slice(i + tickLen, closeIdx);
        if (code.length >= 2 && code.startsWith(" ") && code.endsWith(" ") && /[^ ]/.test(code)) {
          code = code.slice(1, -1);
        }
        const token = `\x00C${codeTokens.length}\x00`;
        codeTokens.push(`<code>${escapeHtml(code)}</code>`);
        out += token;
        i = closeIdx + tickLen;
        continue;
      }
      out += "`".repeat(tickLen);
      i += tickLen;
      continue;
    }
    out += raw[i];
    i++;
  }

  // 2. Escape remaining text so raw HTML can never pass through.
  let escaped = escapeHtml(out);

  // 3. Parse [label](url) links into placeholders before emphasis/autolinks.
  const linkTokens: string[] = [];
  let linked = "";
  i = 0;
  while (i < escaped.length) {
    if (escaped[i] === "[") {
      const closeBracket = escaped.indexOf("]", i + 1);
      if (closeBracket !== -1 && escaped[closeBracket + 1] === "(" && !escaped.slice(i + 1, closeBracket).includes("\n")) {
        const label = escaped.slice(i + 1, closeBracket);
        let p = closeBracket + 2;
        let depth = 1;
        while (p < escaped.length && depth > 0 && escaped[p] !== "\n") {
          if (escaped[p] === "(") depth++;
          else if (escaped[p] === ")") depth--;
          if (depth > 0) p++;
        }
        if (depth === 0) {
          const inner = escaped.slice(closeBracket + 2, p).trim();
          // Strip optional link title like url "title"
          const urlPart = inner.replace(/\s+(?:&quot;[^]*?&quot;|&#39;[^]*?&#39;)$/, "").trim();
          const labelHtml = applyInlineStyles(label);
          const token = `\x00L${linkTokens.length}\x00`;
          if (isSafeUrl(urlPart)) {
            linkTokens.push(
              `<a class="ext-link" href="${urlPart}" target="_blank" rel="noreferrer noopener">${labelHtml}</a>`
            );
          } else {
            linkTokens.push(labelHtml);
          }
          linked += token;
          i = p + 1;
          continue;
        }
      }
    }
    linked += escaped[i];
    i++;
  }

  // 4. Autolink bare http(s) URLs.
  linked = linked.replace(/https?:\/\/[^\s<>\x00]+/g, (match) => {
    let url = match;
    let trail = "";
    while (url.length > 0) {
      const last = url[url.length - 1];
      if (".,;:!?'\"]。，；！？）》】".includes(last)) {
        trail = last + trail;
        url = url.slice(0, -1);
      } else if (last === ")") {
        const opens = (url.match(/\(/g) ?? []).length;
        const closes = (url.match(/\)/g) ?? []).length;
        if (closes > opens) {
          trail = last + trail;
          url = url.slice(0, -1);
        } else {
          break;
        }
      } else {
        break;
      }
    }
    if (!isSafeUrl(url)) return match;
    const token = `\x00L${linkTokens.length}\x00`;
    linkTokens.push(`<a class="ext-link" href="${url}" target="_blank" rel="noreferrer noopener">${url}</a>`);
    return token + trail;
  });

  // 5. Apply emphasis & strikethrough, then restore placeholders.
  let styled = applyInlineStyles(linked);
  styled = styled.replace(/\x00L(\d+)\x00/g, (_, idx) => linkTokens[Number(idx)] ?? "");
  styled = styled.replace(/\x00C(\d+)\x00/g, (_, idx) => codeTokens[Number(idx)] ?? "");
  return styled;
}

const FENCE_RE = /^[ \t]*(`{3,}|~{3,})(.*)$/;
const HEADING_RE = /^(#{1,6})(?:[ \t]+(.*)|[ \t]*)$/;
const HR_RE = /^[ \t]*(?:(\*[ \t]*){3,}|(-[ \t]*){3,}|(_[ \t]*){3,})$/;
const BLOCKQUOTE_RE = /^[ \t]*>[ \t]?(.*)$/;
const TABLE_DELIM_RE = /^\s*\|?\s*:?-{3,}:?\s*(\|\s*:?-{3,}:?\s*)*\|?\s*$/;
const UL_RE = /^([ \t]*)[-*+][ \t]+(.*)$/;
const OL_RE = /^([ \t]*)(\d+)[.)][ \t]+(.*)$/;

function indentWidth(rawIndent: string): number {
  let width = 0;
  for (const ch of rawIndent) width += ch === "\t" ? 2 : 1;
  return width;
}

function splitTableRow(line: string): string[] {
  let trimmed = line.trim();
  if (trimmed.startsWith("|")) trimmed = trimmed.slice(1);
  if (trimmed.endsWith("|") && !trimmed.endsWith("\\|")) trimmed = trimmed.slice(0, -1);
  const cells: string[] = [];
  let cur = "";
  for (let i = 0; i < trimmed.length; i++) {
    if (trimmed[i] === "\\" && trimmed[i + 1] === "|") {
      cur += "|";
      i++;
    } else if (trimmed[i] === "|") {
      cells.push(cur.trim());
      cur = "";
    } else {
      cur += trimmed[i];
    }
  }
  cells.push(cur.trim());
  return cells;
}

function parseTableAlignments(delimLine: string): Array<"" | "left" | "center" | "right"> {
  return splitTableRow(delimLine).map((cell) => {
    const left = cell.startsWith(":");
    const right = cell.endsWith(":");
    if (left && right) return "center";
    if (right) return "right";
    if (left) return "left";
    return "";
  });
}

function isTableStart(lines: string[], idx: number): boolean {
  if (idx + 1 >= lines.length) return false;
  if (!lines[idx].includes("|")) return false;
  if (!TABLE_DELIM_RE.test(lines[idx + 1])) return false;
  return splitTableRow(lines[idx]).length === splitTableRow(lines[idx + 1]).length;
}

function isBlockStart(lines: string[], idx: number): boolean {
  const line = lines[idx];
  return (
    FENCE_RE.test(line) ||
    HEADING_RE.test(line) ||
    HR_RE.test(line) ||
    BLOCKQUOTE_RE.test(line) ||
    UL_RE.test(line) ||
    OL_RE.test(line) ||
    isTableStart(lines, idx)
  );
}

interface ListMatch {
  indent: number;
  ordered: boolean;
  start: number;
  text: string;
}

function matchListLine(line: string): ListMatch | null {
  const ul = UL_RE.exec(line);
  if (ul) return { indent: indentWidth(ul[1]), ordered: false, start: 1, text: ul[2] };
  const ol = OL_RE.exec(line);
  if (ol) return { indent: indentWidth(ol[1]), ordered: true, start: Number(ol[2]), text: ol[3] };
  return null;
}

function renderListItemText(raw: string): string {
  const task = /^\[([ xX])\][ \t]+(.*)$/.exec(raw);
  if (task) {
    const checked = task[1] !== " " ? " checked" : "";
    return `<input class="md-task-box" type="checkbox" disabled${checked} />${renderInline(task[2])}`;
  }
  return renderInline(raw);
}

function parseList(lines: string[], startIdx: number): { html: string; nextIdx: number } {
  const first = matchListLine(lines[startIdx])!;
  const baseIndent = first.indent;
  const ordered = first.ordered;
  const tag = ordered ? "ol" : "ul";
  const startAttr = ordered && first.start !== 1 ? ` start="${first.start}"` : "";
  const items: string[] = [];
  let i = startIdx;

  while (i < lines.length) {
    const m = matchListLine(lines[i]);
    if (!m || m.indent !== baseIndent || m.ordered !== ordered) break;

    const textLines = [m.text];
    let nestedHtml = "";
    i++;

    while (i < lines.length) {
      if (!lines[i].trim()) {
        // Peek past blank lines to see if the same list continues.
        let peek = i;
        while (peek < lines.length && !lines[peek].trim()) peek++;
        const nextList = peek < lines.length ? matchListLine(lines[peek]) : null;
        if (nextList && nextList.indent > baseIndent) {
          i = peek;
          continue;
        }
        break;
      }

      const nextList = matchListLine(lines[i]);
      if (nextList) {
        if (nextList.indent > baseIndent) {
          const sub = parseList(lines, i);
          nestedHtml += sub.html;
          i = sub.nextIdx;
          continue;
        }
        break;
      }

      if (isBlockStart(lines, i)) break;
      textLines.push(lines[i].trim());
      i++;
    }

    const bodyHtml = textLines.map(renderListItemText).join("<br />");
    items.push(`<li>${bodyHtml}${nestedHtml}</li>`);

    // Consume single blank line between items of the same list.
    if (i < lines.length && !lines[i].trim()) {
      let peek = i;
      while (peek < lines.length && !lines[peek].trim()) peek++;
      const afterBlank = peek < lines.length ? matchListLine(lines[peek]) : null;
      if (afterBlank && afterBlank.indent === baseIndent && afterBlank.ordered === ordered) {
        i = peek;
      }
    }
  }

  return { html: `<${tag}${startAttr}>${items.join("")}</${tag}>`, nextIdx: i };
}

type VisualStatus = "" | "ok" | "warn" | "crit" | "sky";

function normalizeVisualStatus(raw: unknown): VisualStatus {
  const s = String(raw ?? "").trim().toLowerCase();
  if (s === "ok" || s === "good" || s === "success" || s === "正常") return "ok";
  if (s === "warn" || s === "warning" || s === "medium" || s === "警告" || s === "注意") return "warn";
  if (s === "crit" || s === "critical" || s === "error" || s === "high" || s === "fail" || s === "严重" || s === "异常") return "crit";
  if (s === "sky" || s === "info" || s === "changed") return "sky";
  return "";
}

function tryParseJsonArray(body: string): Array<Record<string, unknown>> | null {
  const trimmed = body.trim();
  if (!trimmed.startsWith("[")) return null;
  try {
    const parsed = JSON.parse(trimmed);
    if (!Array.isArray(parsed)) return null;
    const objs = parsed.filter((x): x is Record<string, unknown> => Boolean(x) && typeof x === "object");
    return objs.length ? objs : null;
  } catch {
    return null;
  }
}

function renderMetricsFence(body: string): string | null {
  type MetricItem = { label: string; value: string; delta: string; status: VisualStatus };
  let items: MetricItem[] = [];
  const jsonArr = tryParseJsonArray(body);
  if (jsonArr) {
    items = jsonArr
      .map<MetricItem>((row) => ({
        label: String(row.label ?? row.name ?? "").trim(),
        value: String(row.value ?? "").trim(),
        delta: String(row.delta ?? row.note ?? "").trim(),
        status: normalizeVisualStatus(row.status),
      }))
      .filter((x) => Boolean(x.label && x.value));
  } else {
    items = body
      .split("\n")
      .map((line) => line.trim())
      .filter((line) => line && !line.startsWith("#"))
      .map<MetricItem | null>((line) => {
        const sep = line.indexOf(":") >= 0 ? ":" : line.indexOf("：") >= 0 ? "：" : "";
        if (!sep) return null;
        const idx = line.indexOf(sep);
        const label = line.slice(0, idx).replace(/^[-*]\s*/, "").trim();
        const rest = line.slice(idx + 1).trim();
        const parts = rest.split("|").map((p) => p.trim());
        const value = parts[0] ?? "";
        const delta = parts[1] ?? "";
        const status = normalizeVisualStatus(parts[2] ?? "");
        return label && value ? { label, value, delta, status } : null;
      })
      .filter((x): x is MetricItem => x !== null);
  }
  if (!items.length) return null;
  return `<div class="md-metrics-grid">${items
    .map(
      (item) =>
        `<div class="md-metric-card ${item.status ? `is-${item.status}` : ""}">` +
        `<div class="md-metric-label">${escapeHtml(item.label)}</div>` +
        `<div class="md-metric-val num">${escapeHtml(item.value)}</div>` +
        (item.delta ? `<div class="md-metric-delta">${escapeHtml(item.delta)}</div>` : "") +
        `</div>`
    )
    .join("")}</div>`;
}

function renderChartFence(body: string): string | null {
  type BarItem = { label: string; num: number; display: string; max: number | undefined; status: VisualStatus };
  let items: BarItem[] = [];
  const jsonArr = tryParseJsonArray(body);
  if (jsonArr) {
    items = jsonArr
      .map<BarItem | null>((row) => {
        const label = String(row.label ?? row.name ?? "").trim();
        const rawVal = row.value;
        const num = typeof rawVal === "number" ? rawVal : Number.parseFloat(String(rawVal ?? ""));
        if (!label || !Number.isFinite(num)) return null;
        const unit = String(row.unit ?? "").trim();
        const display = typeof rawVal === "string" && rawVal.trim() ? rawVal.trim() : `${num}${unit}`;
        const max = typeof row.max === "number" && row.max > 0 ? row.max : undefined;
        return { label, num: Math.max(0, num), display, max, status: normalizeVisualStatus(row.status) };
      })
      .filter((x): x is BarItem => x !== null);
  } else {
    items = body
      .split("\n")
      .map((line) => line.trim())
      .filter((line) => line && !line.startsWith("#"))
      .map<BarItem | null>((line) => {
        const sepIdx = line.indexOf(":") >= 0 ? line.indexOf(":") : line.indexOf("：");
        if (sepIdx < 0) return null;
        const label = line.slice(0, sepIdx).replace(/^[-*]\s*/, "").trim();
        const rest = line.slice(sepIdx + 1).trim();
        const parts = rest.split("|").map((p) => p.trim());
        const display = parts[0] ?? "";
        const numMatch = /-?\d+(?:\.\d+)?/.exec(display);
        if (!label || !numMatch) return null;
        const num = Math.max(0, Number.parseFloat(numMatch[0]));
        const isPct = display.includes("%");
        const status = normalizeVisualStatus(parts[1] ?? (isPct && num >= 85 ? "crit" : isPct && num >= 70 ? "warn" : ""));
        return { label, num, display, max: isPct ? 100 : undefined, status };
      })
      .filter((x): x is BarItem => x !== null);
  }
  if (!items.length) return null;
  const globalMax = Math.max(...items.map((x) => x.num), 1);
  return `<div class="md-bar-chart">${items
    .map((item) => {
      const denom = item.max ?? globalMax;
      const pct = Math.max(2, Math.min(100, Math.round((item.num / (denom || 1)) * 100)));
      return (
        `<div class="md-bar-row ${item.status ? `is-${item.status}` : ""}">` +
        `<div class="md-bar-meta"><span>${escapeHtml(item.label)}</span><span class="num">${escapeHtml(item.display)}</span></div>` +
        `<div class="md-bar-track"><span class="md-bar-fill" style="width:${pct}%"></span></div>` +
        `</div>`
      );
    })
    .join("")}</div>`;
}

function renderFlowFence(body: string): string | null {
  const lines = body
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean);
  if (!lines.length) return null;

  const nodes: string[] = [];
  const edges: string[] = [];
  for (const line of lines) {
    const colonIdx = line.indexOf(":") >= 0 && !line.slice(line.indexOf(":") + 1).includes("->") ? line.indexOf(":") : -1;
    const edgeLabel = colonIdx >= 0 ? line.slice(colonIdx + 1).trim() : "";
    const chainPart = (colonIdx >= 0 ? line.slice(0, colonIdx) : line).trim();
    const segs = chainPart.split(/\s*(?:->|→|=>)\s*/).map((s) => s.trim()).filter(Boolean);
    if (segs.length < 2) continue;
    for (let k = 0; k < segs.length; k++) {
      if (nodes.length === 0 || nodes[nodes.length - 1] !== segs[k]) {
        if (nodes.length > 0) edges.push(k === 1 ? edgeLabel : "");
        nodes.push(segs[k]);
      }
    }
  }
  if (nodes.length < 2) return null;
  return `<div class="md-flow">${nodes
    .map((label, idx) => {
      const arrow =
        idx === 0
          ? ""
          : `<span class="md-flow-arrow">${edges[idx - 1] ? `<span class="md-flow-edge">${escapeHtml(edges[idx - 1])}</span>` : ""}<svg viewBox="0 0 28 12" aria-hidden="true"><path d="M1 6H24M20 2L25 6L20 10" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg></span>`;
      return `${arrow}<span class="md-flow-node">${escapeHtml(label)}</span>`;
    })
    .join("")}</div>`;
}

function renderVisualFence(lang: string, codeLines: string[]): string | null {
  const key = lang.trim().toLowerCase();
  const body = codeLines.join("\n");
  if (key === "metrics" || key === "kpi") return renderMetricsFence(body);
  if (key === "chart" || key === "bars") return renderChartFence(body);
  if (key === "flow" || key === "steps") return renderFlowFence(body);
  return null;
}

export function renderMarkdown(source: string): string {
  const clean = (source ?? "").replace(/\r\n?/g, "\n").replace(/\x00/g, "");
  if (!clean.trim()) return "";

  const lines = clean.split("\n");
  const blocks: string[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) {
      i++;
      continue;
    }

    // Fenced code block
    const fence = FENCE_RE.exec(line);
    if (fence) {
      const marker = fence[1];
      const fenceChar = marker[0];
      const fenceLen = marker.length;
      const lang = /^[a-zA-Z0-9_+-]+/.exec(fence[2].trim())?.[0] ?? "";
      const codeLines: string[] = [];
      i++;
      while (i < lines.length) {
        const closeMatch = FENCE_RE.exec(lines[i]);
        if (
          closeMatch &&
          closeMatch[1][0] === fenceChar &&
          closeMatch[1].length >= fenceLen &&
          !closeMatch[2].trim()
        ) {
          i++;
          break;
        }
        codeLines.push(lines[i]);
        i++;
      }
      const visualHtml = renderVisualFence(lang, codeLines);
      if (visualHtml) {
        blocks.push(visualHtml);
      } else {
        const cls = lang ? ` class="lang-${escapeHtml(lang)}"` : "";
        blocks.push(`<pre><code${cls}>${escapeHtml(codeLines.join("\n"))}</code></pre>`);
      }
      continue;
    }

    // Horizontal rule (check before list so `---` or `* * *` isn't misread)
    if (HR_RE.test(line)) {
      blocks.push("<hr />");
      i++;
      continue;
    }

    // ATX Heading
    const heading = HEADING_RE.exec(line);
    if (heading) {
      const level = heading[1].length;
      const text = (heading[2] ?? "").replace(/[ \t]+#+[ \t]*$/, "").trim();
      blocks.push(`<h${level}>${renderInline(text)}</h${level}>`);
      i++;
      continue;
    }

    // Blockquote
    if (BLOCKQUOTE_RE.test(line)) {
      const quoteLines: string[] = [];
      while (i < lines.length) {
        const qm = BLOCKQUOTE_RE.exec(lines[i]);
        if (!qm) break;
        quoteLines.push(qm[1]);
        i++;
      }
      blocks.push(`<blockquote>${renderMarkdown(quoteLines.join("\n"))}</blockquote>`);
      continue;
    }

    // GFM Table
    if (isTableStart(lines, i)) {
      const headers = splitTableRow(lines[i]);
      const aligns = parseTableAlignments(lines[i + 1]);
      i += 2;
      const bodyRows: string[][] = [];
      while (i < lines.length && lines[i].trim() && lines[i].includes("|") && !isBlockStart(lines, i)) {
        bodyRows.push(splitTableRow(lines[i]));
        i++;
      }
      const alignAttr = (col: number) => (aligns[col] ? ` style="text-align:${aligns[col]}"` : "");
      const thead = `<thead><tr>${headers
        .map((cell, col) => `<th${alignAttr(col)}>${renderInline(cell)}</th>`)
        .join("")}</tr></thead>`;
      const tbody = bodyRows.length
        ? `<tbody>${bodyRows
            .map(
              (row) =>
                `<tr>${headers
                  .map((_, col) => `<td${alignAttr(col)}>${renderInline(row[col] ?? "")}</td>`)
                  .join("")}</tr>`
            )
            .join("")}</tbody>`
        : "";
      blocks.push(`<div class="md-table-wrap"><table>${thead}${tbody}</table></div>`);
      continue;
    }

    // Ordered / unordered list
    if (matchListLine(line)) {
      const list = parseList(lines, i);
      blocks.push(list.html);
      i = list.nextIdx;
      continue;
    }

    // Paragraph
    const paraLines: string[] = [];
    while (i < lines.length && lines[i].trim() && !isBlockStart(lines, i)) {
      paraLines.push(lines[i]);
      i++;
    }
    blocks.push(`<p>${paraLines.map((l) => renderInline(l)).join("<br />")}</p>`);
  }

  return blocks.join("");
}

/** Convert a Markdown summary/excerpt into a clean single-line plain-text preview. */
export function stripMarkdownExcerpt(raw: string | null | undefined): string {
  if (!raw) return "";
  const lines = raw.replace(/\r\n?/g, "\n").split("\n");
  for (const original of lines) {
    let line = original.trim();
    if (!line || /^```/.test(line) || /^(-{3,}|\*{3,}|_{3,})$/.test(line)) continue;
    line = line
      .replace(/^#{1,6}\s+/, "")
      .replace(/^(?:>\s*)+/, "")
      .replace(/^(?:[-*+]|\d+\.)\s+/, "")
      .replace(/^\[[ xX]\]\s+/, "")
      .replace(/!\[([^\]]*)\]\([^)]*\)/g, "$1")
      .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
      .replace(/`([^`]+)`/g, "$1")
      .replace(/(\*\*|__)(.*?)\1/g, "$2")
      .replace(/(\*|_)(.*?)\1/g, "$2")
      .replace(/~~(.*?)~~/g, "$1")
      .replace(/\s+#+\s*$/, "")
      .replace(/\s+/g, " ")
      .trim();
    if (line) return line;
  }
  return "";
}
