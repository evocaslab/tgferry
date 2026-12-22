// The mocked backend for the browser checks: the page's only way out is Tauri's `invoke("call", {name, args})`, so
// `window.__TAURI_INTERNALS__.invoke` is replaced before the app starts. Texts and the guide are the real files
// (assets/i18n, docs/GUIDE*.md), so the longest copy (Ukrainian) is what gets laid out.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import type { Page } from "@playwright/test";

const root = resolve(import.meta.dirname, "../../..");

/** The same parsing as `texts::parse` in tgferry-app: `key = text`, `#` comments, `\n` is a line break. */
function parseTexts(file: string): Record<string, string> {
  const table: Record<string, string> = {};
  for (const raw of readFileSync(resolve(root, file), "utf8").split("\n")) {
    const line = raw.trim();
    if (line === "" || line.startsWith("#")) continue;
    const at = line.indexOf("=");
    if (at < 0) continue;
    table[line.slice(0, at).trim()] = line.slice(at + 1).trim().replaceAll("\\n", "\n");
  }
  return table;
}

export type LoginState = "logged_out" | "code_sent" | "password_needed" | "logged_in";
export type Theme = "light" | "dark";
export type Lang = "ua" | "en";

export interface BackendOptions {
  lang?: Lang;
  login?: LoginState;
  theme?: Theme;
  /** A transfer is sitting out a wait Telegram asked for. */
  waiting?: boolean;
}

const fixtures = {
  texts: { ua: parseTexts("assets/i18n/ua.txt"), en: parseTexts("assets/i18n/en.txt") },
  guide: {
    ua: readFileSync(resolve(root, "docs/GUIDE.md"), "utf8"),
    en: readFileSync(resolve(root, "docs/GUIDE.en.md"), "utf8"),
  },
};

/** Install the mock before the app starts. Call before `page.goto`. */
export async function installBackend(page: Page, options: BackendOptions = {}): Promise<void> {
  const { lang = "ua", login = "logged_out", waiting = false } = options;
  await page.addInitScript(
    ({ data, savedLang, loginState, waits }) => {
      try {
        localStorage.setItem("lang", savedLang);
      } catch {
        // Blocked storage: the app starts in Ukrainian, which is the default anyway.
      }
      const kindsOf = (counts: number[]) =>
        ["text", "photo", "video", "document", "voice_note", "audio", "sticker_gif", "link", "poll_or_location", "other"].map(
          (kind, i) => ({ kind, count: counts[i] ?? 0, bytes: (counts[i] ?? 0) * 123_456 }),
        );
      const counts = [120, 48, 12, 7, 3, 0, 22, 15, 1, 0];
      const chat = (id: number, title: string, kind: string, extra: Record<string, unknown> = {}) => ({
        id,
        title,
        kind,
        protected: false,
        kinds: [],
        total: 0,
        username: null,
        counted: false,
        member: true,
        deleted: false,
        pinned: false,
        ...extra,
      });
      const chats = [
        chat(1, "Родина", "group", { pinned: true }),
        chat(2, "Дуже довга назва каналу з новинами про роботу, яка не вміщується в один рядок на вузькому екрані", "channel", {
          username: "very_long_channel_name_for_wrapping_checks",
          protected: true,
        }),
        chat(3, "Олена Коваленко", "private"),
        chat(4, "Таємна розмова", "secret"),
        chat(5, "Public channel never joined", "channel", { username: "public_one", member: false }),
        chat(6, "Робочий чат команди", "group"),
        chat(7, "Фотоархів 2019", "channel", { username: "photo_archive_2019" }),
      ];
      let state = loginState;
      const status = (over: Record<string, unknown> = {}) => ({
        state: "idle",
        total: 0,
        done: 0,
        forwarded: 0,
        reuploaded: 0,
        failed: 0,
        skipped_repeated: 0,
        skipped_expired: 0,
        skipped_present: 0,
        already_done: 0,
        bytes_done: 0,
        bytes_total: 0,
        elapsed_seconds: 0,
        speed_bps: 0,
        eta_seconds: null,
        wait_seconds: null,
        resume_at_ms: null,
        reading: null,
        reading_page: null,
        reading_destination: null,
        message: null,
        kinds: [],
        chunk: null,
        chunks: null,
        waits_last_hour: 0,
        at_risk: false,
        ...over,
      });
      // The transfer the status poll answers with: idle, or one waiting 52 minutes until a button changes it.
      const wait = { state: "waiting", total: 228, done: 10, wait_seconds: 3147, resume_at_ms: Date.now() + 3_148_000 };
      let transfer = status(waits ? wait : {});
      const handlers: Record<string, (args: Record<string, unknown>) => unknown> = {
        about: () => ({
          version: "0.1.0",
          commit: "abc1234",
          build_date: "2026-11-22",
          version_line: "0.1.0 (abc1234, 2026-11-22)",
          config: "~/.config/tgferry",
          data: "~/.local/share/tgferry",
          logs: "~/.local/state/tgferry/logs",
          cache: "~/.cache/tgferry",
          demo: true,
          real_client: false,
        }),
        texts: (a) => ({ entries: data.texts[a.lang as "ua" | "en"] }),
        guide: (a) => ({ markdown: data.guide[a.lang as "ua" | "en"] }),
        credentials: () => ({ configured: false, api_id: null }),
        credentials_save: () => ({ configured: true, api_id: 12345 }),
        account: () => ({ state }),
        login_phone: () => ({ state: (state = "code_sent") }),
        login_code: () => ({ state: (state = "logged_in") }),
        login_password: () => ({ state: (state = "logged_in") }),
        logout: () => ({ state: (state = "logged_out") }),
        settings: () => ({ stay_logged_in: true }),
        settings_save: (a) => ({ stay_logged_in: a.stay_logged_in }),
        chat_search: (a) => {
          const q = String(a.query).trim().toLowerCase();
          const every_dialog = a.all === true;
          const answer = { min_query: 2, every_dialog, starred_missing: false };
          if (q === "") return { ...answer, chats, found_by: "recent" };
          if (q.length < 2) return { ...answer, chats, found_by: "too_short" };
          const found = chats.filter((c) => c.title.toLowerCase().includes(q));
          return { ...answer, chats: found, found_by: "search" };
        },
        delete_preview: () => ({ title: "Родина", count: 0 }),
        delete_run: () => ({ requested: 0, deleted: 0, failed: 0 }),
        delete_status: () => ({ reading: null, total: 0, deleted: 0, resume_at_ms: null }),
        delete_cancel: () => ({ reading: null, total: 0, deleted: 0, resume_at_ms: null }),
        preview: () => ({
          title: "Родина",
          mode: "forward",
          restricted: false,
          kinds: kindsOf(counts),
          selected: 228,
          selected_bytes: 228 * 123_456,
          expired: 2,
          duplicates: 5,
          albums: 3,
          album_items: 9,
          skipped_by_limit: 0,
          at_destination: 0,
          complete: true,
        }),
        saved_position: () => ({ kind: "this_choice", after: 4210, moved: 36, saved_at_ms: 1_770_000_000_000 }),
        preview_wait: () => ({ resume_at_ms: null, listed: null, destination: null }),
        preview_cancel: () => ({ resume_at_ms: null, listed: null, destination: null }),
        count_start: (a) => ({ chat: a.chat, state: "complete", read: 240, expected: null, message: null, resume_at_ms: null }),
        count_status: () => ({ chat: null, state: "idle", read: 0, expected: null, message: null, resume_at_ms: null }),
        count_cancel: () => ({ chat: null, state: "idle", read: 0, expected: null, message: null, resume_at_ms: null }),
        chat_overview: (a) => ({
          chat: a.chat,
          title: "Родина",
          total: 240,
          kinds: [
            { kind: "text", count: 200 },
            { kind: "photo", count: 40 },
          ],
          exact: false,
          recent: [1, 2, 3, 4, 5].map((n) => ({
            id: 1000 + n,
            date: Date.UTC(2026, 10, 29, 12, n) / 1000,
            kind: n === 5 ? "photo" : "text",
            sender: "Олена",
            text: n === 5 ? null : `Повідомлення ${n}`,
            file_name: null,
            size: n === 5 ? 1000 : 0,
          })),
        }),
        transfer_start: () => status({ state: "running", total: 228 }),
        transfer_pause: () => (transfer = status({ ...(waits ? wait : { total: 228, done: 10 }), state: "paused" })),
        transfer_resume: () => status({ state: "running", total: 228, done: 10 }),
        transfer_cancel: () => (transfer = status()),
        transfer_reset: () => status(),
        transfer_status: () => transfer,
        // A short history with one wait and one error, so the status bar, the panel and the toast are all checked.
        activity: (a) => {
          const at = Date.UTC(2026, 10, 29, 12, 0, 0);
          const event = (seq: number, op: number, kind: string, phase: string, text: string, extra: Record<string, unknown> = {}) => ({
            seq,
            op,
            time_ms: at + seq * 1000,
            kind,
            phase,
            text,
            args: [],
            detail: null,
            code: null,
            ...extra,
          });
          const events = [
            event(1, 1, "connect", "start", "activity.connect"),
            event(2, 1, "connect", "ok", "activity.connect.demo"),
            event(3, 2, "chats", "start", "activity.chats.fetch"),
            event(4, 2, "chats", "retry", "activity.retry.temporary", { args: ["4", "2", "6"] }),
            event(5, 2, "chats", "ok", "activity.chats.ok", { args: ["7"] }),
            event(6, 3, "preview", "start", "activity.preview.fetch"),
            event(7, 3, "preview", "error", "activity.failed", {
              args: ["telegram"],
              code: "telegram",
              detail: "connection reset by peer",
            }),
          ];
          const since = Number(a.since ?? 0);
          return {
            events: events.filter((e) => e.seq > since),
            next: events.length,
            dropped: false,
            connection: "connected",
            wait_until_ms: null,
            login: state,
            current: null,
          };
        },
      };
      const internals = {
        invoke: (cmd: string, args: { name: string; args: Record<string, unknown> | null }) => {
          if (cmd !== "call") return Promise.reject({ code: "unknown_command", message: cmd });
          const handler = handlers[args.name];
          if (!handler) return Promise.reject({ code: "unknown_command", message: args.name });
          return Promise.resolve(handler(args.args ?? {}));
        },
        transformCallback: () => 0,
        unregisterCallback: () => undefined,
        convertFileSrc: (p: string) => p,
      };
      Object.defineProperty(window, "__TAURI_INTERNALS__", { value: internals });
    },
    { data: fixtures, savedLang: lang, loginState: login, waits: waiting },
  );
}

/** The five screens and the state each needs; `open` leaves the page on it, ready to be checked. */
export interface Screen {
  name: string;
  login?: LoginState;
  open: (page: Page) => Promise<void>;
}

async function settle(page: Page): Promise<void> {
  await page.waitForLoadState("networkidle");
  await page.locator("#main").waitFor();
}

async function tab(page: Page, name: string): Promise<void> {
  await page.locator(`#tab-${name}`).click();
  await settle(page);
}

export const SCREENS: Screen[] = [
  {
    name: "guide",
    open: async (page) => {
      await settle(page);
      await page.locator("article.guide").waitFor();
    },
  },
  { name: "login", open: async (page) => tab(page, "login") },
  { name: "login-code", login: "code_sent", open: async (page) => tab(page, "login") },
  {
    name: "transfer-1-from",
    open: async (page) => {
      await tab(page, "transfer");
      await page.locator("#from-search").waitFor();
      await page.locator("#from-results button").first().waitFor();
    },
  },
  {
    name: "transfer-2-to",
    open: async (page) => {
      await tab(page, "transfer");
      await page.locator("#from-results button").first().click();
      await page.locator("#to-results button").first().waitFor();
    },
  },
  {
    name: "transfer-3-what",
    open: async (page) => {
      await tab(page, "transfer");
      await page.locator("#from-results button").first().click();
      // The second chat's row button; each row also holds a pin button.
      await page.locator("#to-results li > button:first-child").nth(1).click();
      await page.locator("fieldset.step input[type=checkbox]").first().waitFor();
      await settle(page);
    },
  },
  { name: "about", open: async (page) => tab(page, "about") },
  {
    name: "activity",
    open: async (page) => {
      await settle(page);
      await page.getByTestId("activity-toggle").click();
      await page.getByTestId("activity-panel").waitFor();
    },
  },
];
