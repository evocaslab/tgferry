// UI texts: the key/value table of one language comes from the backend (assets/i18n/{ua,en}.txt). Default: Ukrainian.
import { ref } from "vue";
import type { ApiError, Lang } from "./api/generated";
import { texts } from "./api/queries";

export const lang = ref<Lang>("ua");
export const table = ref<Record<string, string>>({});

/** Fill `{0}`, `{1}` placeholders. */
export function fill(text: string, args: readonly (string | number)[]): string {
  return args.reduce<string>((acc, a, i) => acc.split(`{${i}}`).join(String(a)), text);
}

/** The text for a key; a missing key shows the key itself (a test keeps that from happening). */
export function t(key: string, ...args: (string | number)[]): string {
  return fill(table.value[key] ?? key, args);
}

export function errorText(e: ApiError): string {
  return t(`error.${e.code}`);
}

export async function setLang(next: Lang): Promise<void> {
  table.value = await texts(next);
  lang.value = next;
  document.documentElement.lang = next === "ua" ? "uk" : "en";
  try {
    localStorage.setItem("lang", next);
  } catch {
    // Storage can be blocked; the language then resets on the next start.
  }
}

export function savedLang(): Lang {
  try {
    return localStorage.getItem("lang") === "en" ? "en" : "ua";
  } catch {
    return "ua";
  }
}
