// The chats of the last transfer: ids only, in this browser profile. A convenience: with no storage nothing is
// restored. An id of another account is not in its recent list, so it is simply ignored.

export type Side = "from" | "to";

const key = (side: Side): string => `tgferry.last_${side}`;

export function lastChat(side: Side): number | null {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(key(side)) ?? "null");
    return typeof saved === "number" ? saved : null;
  } catch {
    return null;
  }
}

/** Keep a picked chat; clearing a picker ("change") keeps the last one. */
export function rememberChat(side: Side, row: { id: number } | null): void {
  if (row === null) return;
  try {
    localStorage.setItem(key(side), JSON.stringify(row.id));
  } catch {
    // Not saved; nothing to restore next time.
  }
}
