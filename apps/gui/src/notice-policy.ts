/** Rows are newest first. Re-rendering, marking or deleting a run must never
 * replay an old alert. Start at the current head on each application launch. */
export function newNoticeFilter() {
  let newest: number | undefined;
  return <T extends { id: number; status: string }>(entries: T[], policy: string): T[] => {
    const last = newest;
    newest = Math.max(last ?? 0, entries[0]?.id ?? 0);
    if (last === undefined || last >= newest || policy === "off") return [];
    return entries.filter(
      (row) => row.id > last && (policy === "all" || ["failed", "partial"].includes(row.status)),
    );
  };
}
