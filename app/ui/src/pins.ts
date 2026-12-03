// Pinned (favourite) chats: ids kept in this browser profile, shared by both pickers. A convenience: with no storage
// the pins last for this run only. Pinned chats float to the top of a picker's list.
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

export const pinned = ref<number[]>(load());

export const isPinned = (id: number): boolean => pinned.value.includes(id);

export function togglePin(id: number): void {
  pinned.value = isPinned(id) ? pinned.value.filter((p) => p !== id) : [...pinned.value, id];
  try {
    localStorage.setItem(KEY, JSON.stringify(pinned.value));
  } catch {
    // Not saved; the pin still works for this run.
  }
}

/** The rows with the pinned ones first; each group keeps its own order. */
export function pinnedFirst<T extends { id: number }>(rows: T[]): T[] {
  return [...rows.filter((r) => isPinned(r.id)), ...rows.filter((r) => !isPinned(r.id))];
}
