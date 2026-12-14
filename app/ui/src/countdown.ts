// The countdown of a wait Telegram asked for.
import { t } from "./i18n";

/** Seconds as h:mm:ss or m:ss (language neutral). */
export function clock(total: number): string {
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = String(total % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
}

/** The line of a wait that ends at `at` (the time left and the clock time), or null once it has ended. */
export function countdown(key: string, at: number | null, now: number): string | null {
  if (at === null) return null;
  const left = Math.ceil((at - now) / 1000);
  if (left <= 0) return null;
  const when = new Date(at);
  const today = when.toDateString() === new Date(now).toDateString();
  const label = today ? when.toLocaleTimeString() : when.toLocaleString();
  return t(key, clock(left), label);
}
