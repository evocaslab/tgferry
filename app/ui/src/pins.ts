// Starred (favourite) chats: ids kept in this browser profile, shared by both pickers. A convenience: with no storage
// the stars last for this run only. They are the app's own and apart from the chats pinned in Telegram.
import { ref } from "vue";

const KEY = "tgferry.pins";

function load(): number[] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(saved) ? saved.filter((id): id is number => typeof id === "number") : [];
  } catch {
    return [];
  }
}

export const starred = ref<number[]>(load());

export const isStarred = (id: number): boolean => starred.value.includes(id);

export function toggleStar(id: number): void {
  starred.value = isStarred(id) ? starred.value.filter((p) => p !== id) : [...starred.value, id];
  try {
    localStorage.setItem(KEY, JSON.stringify(starred.value));
  } catch {
    // Not saved; the star still works for this run.
  }
}

/** Telegram's pinned chats, then the starred ones, then the rest; each group keeps its own order. */
export function pinnedThenStarred<T extends { id: number; pinned: boolean }>(rows: T[]): T[] {
  const rank = (r: T): number => (r.pinned ? 0 : isStarred(r.id) ? 1 : 2);
  return [...rows].sort((a, b) => rank(a) - rank(b));
}
