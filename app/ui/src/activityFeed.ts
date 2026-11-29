// What the backend did, for the status bar and the activity panel: the `activity` command is polled, every new event
// becomes a log entry in plain language (the technical text under "details"). A new error is said at once by the status
// bar's alert region and stays on the bar until it is dismissed in the panel (no toast: a floating box would cover the
// controls under it while it stays).
import { createActivityLog } from "@evocaslab/ui/activity";
import type { ActivityEntry, ActivityLevel } from "@evocaslab/ui/activity";
import { reactive } from "vue";
import type { ActivityEvent, ActivityPage, ActivityPhase, ConnectionState, LoginState } from "./api/generated";
import { activity } from "./api/queries";
import { t } from "./i18n";

/** How often the bar asks while something runs, and while nothing does. */
export const FAST_POLL_MS = 1000;
export const SLOW_POLL_MS = 3000;

const LEVEL: Record<ActivityPhase, ActivityLevel> = {
  start: "info",
  progress: "info",
  ok: "success",
  cancel: "info",
  retry: "warning",
  error: "error",
};

export const levelOf = (phase: ActivityPhase): ActivityLevel => LEVEL[phase];

/** The plain-language line of an event; a failed command names its error in the user's words. */
export function eventText(event: ActivityEvent): string {
  if (event.text === "activity.failed" && event.code !== null) return t("activity.failed", t(`error.${event.code}`));
  return t(event.text, ...event.args);
}

/** One log entry per event (start and end of an operation are two lines, so the log reads as a timeline). */
export function entryOf(event: ActivityEvent): ActivityEntry {
  const detail = [event.detail, event.code === null ? null : `code: ${event.code}`].filter((x) => x !== null).join("\n");
  return {
    id: `event-${String(event.seq)}`,
    time: event.time_ms,
    level: levelOf(event.phase),
    message: eventText(event),
    source: t(`activity.kind.${event.kind}`),
    ...(detail === "" ? {} : { detail }),
  };
}

export interface FeedState {
  connection: ConnectionState;
  waitUntil: number | null;
  login: LoginState;
  current: ActivityEvent | null;
  /** Some events were dropped before the UI read them (the log file keeps them). */
  dropped: boolean;
  /** The newest error line, for the bar's alert region. */
  lastError: string;
  /** The last poll failed: the bar says so instead of showing stale state as current. */
  unreachable: boolean;
}

export interface Feed {
  state: FeedState;
  log: ReturnType<typeof createActivityLog>;
  /** Ask once and apply the answer; returns whether something runs (the next poll then comes sooner). */
  poll: () => Promise<boolean>;
  start: () => void;
  stop: () => void;
}

export function createFeed(fetchPage: (since: number) => Promise<ActivityPage> = activity): Feed {
  const state = reactive<FeedState>({
    connection: "not_connected",
    waitUntil: null,
    login: "logged_out",
    current: null,
    dropped: false,
    lastError: "",
    unreachable: false,
  });
  const log = createActivityLog();
  let since = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let running = false;

  function apply(page: ActivityPage): void {
    for (const event of page.events) {
      const entry = log.push(entryOf(event));
      if (event.phase === "error") state.lastError = entry.message;
    }
    since = page.next;
    state.connection = page.connection;
    state.waitUntil = page.wait_until_ms;
    state.login = page.login;
    state.current = page.current;
    state.dropped = state.dropped || page.dropped;
  }

  async function poll(): Promise<boolean> {
    try {
      apply(await fetchPage(since));
      state.unreachable = false;
    } catch {
      state.unreachable = true;
    }
    return state.current !== null;
  }

  async function tick(): Promise<void> {
    const busy = await poll();
    if (running) timer = setTimeout(() => void tick(), busy ? FAST_POLL_MS : SLOW_POLL_MS);
  }

  return {
    state,
    log,
    poll,
    start: () => {
      if (running) return;
      running = true;
      void tick();
    },
    stop: () => {
      running = false;
      clearTimeout(timer);
    },
  };
}

/** The app's one feed. */
export const feed = createFeed();
