import type { BotRunRecord } from "./api.ts";

export function contentOf(r: BotRunRecord) {
  const metrics = new Map<string, number>();
  const parts: string[] = [];
  const obs = r.output.payload?.observations;
  if (Array.isArray(obs))
    for (const item of obs) {
      const p = item.payload ?? {};
      for (const field of ["stdout", "stderr", "text", "error"]) {
        if (typeof p[field] === "string" && p[field]) parts.push(field + "\n" + p[field]);
      }
      for (const k of [
        "exit_code",
        "duration_ms",
        "latency_ms",
        "status_code",
        ...(Array.isArray(p.custom_metrics) ? p.custom_metrics : []),
      ]) {
        if (Number.isFinite(p[k])) metrics.set((obs.length > 1 ? item.subject + " · " : "") + k, p[k]);
      }
    }
  if (!parts.length) parts.push(r.output.markdown || r.output.summary);
  if (r.error) parts.push(r.error);
  return { metrics, text: parts.join("\n") };
}

// Bound memory for very large logs. Outside the LCS budget keep the common edges.
export function lineDiff(before: string, after: string) {
  const a = before.split("\n"),
    b = after.split("\n");
  const lines: [string, string][] = [];
  let i = 0,
    j = 0,
    endA = a.length,
    endB = b.length;
  while (i < endA && j < endB && a[i] === b[j]) {
    lines.push([" ", a[i++]]);
    j++;
  }
  while (endA > i && endB > j && a[endA - 1] === b[endB - 1]) {
    endA--;
    endB--;
  }
  const width = endB - j + 1,
    start = i;
  const cells = width * (endA - i + 1);
  const dp = cells <= 1_500_000 ? new Uint32Array(cells) : null;
  if (dp)
    for (let x = endA - 1; x >= i; x--)
      for (let y = endB - 1; y >= j; y--) {
        const k = (x - start) * width + y - start;
        dp[k] = a[x] === b[y] ? 1 + dp[k + width + 1] : Math.max(dp[k + 1], dp[k + width]);
      }
  while (i < endA || j < endB) {
    const k = (i - start) * width + j - start;
    if (i < endA && j < endB && a[i] === b[j]) {
      lines.push([" ", a[i++]]);
      j++;
    } else if (i < endA && (j === endB || !dp || dp[k + width] >= dp[k + 1])) lines.push(["-", a[i++]]);
    else lines.push(["+", b[j++]]);
  }
  for (; i < a.length; i++) lines.push([" ", a[i]]);
  return lines;
}
