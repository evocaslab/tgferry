import { flushPromises, mount } from "@vue/test-utils";
import { describe, expect, it, vi } from "vitest";
import { ref } from "vue";
import type { ActivityEvent, ActivityPage } from "../src/api/generated";

vi.mock("../src/api/queries", () => ({ activity: vi.fn() }));
vi.mock("../src/i18n", () => ({
  lang: ref("en"),
  // Shows the key and its arguments, so the tests see which text and values were chosen.
  t: (key: string, ...args: (string | number)[]) => (args.length ? `${key}(${args.join(",")})` : key),
}));

const { createFeed, entryOf, eventText, levelOf } = await import("../src/activityFeed");
const { default: ActivityBar } = await import("../src/features/ActivityBar.vue");
const { default: ActivityPanel } = await import("../src/features/ActivityPanel.vue");

function event(seq: number, over: Partial<ActivityEvent> = {}): ActivityEvent {
  return {
    seq,
    op: seq,
    time_ms: 1_000 * seq,
    kind: "chats",
    phase: "start",
    text: "activity.chats.fetch",
    args: [],
    detail: null,
    code: null,
    ...over,
  };
}

function page(over: Partial<ActivityPage> = {}): ActivityPage {
  return {
    events: [],
    next: 0,
    dropped: false,
    connection: "connected",
    wait_until_ms: null,
    login: "logged_in",
    current: null,
    ...over,
  };
}

const failed = event(2, { phase: "error", text: "activity.failed", args: ["telegram"], code: "telegram", detail: "RPC 500" });

describe("activity events in plain language", () => {
  it("gives each phase a level: waits warn, errors are errors", () => {
    expect(["start", "progress", "ok", "retry", "error", "cancel"].map((p) => levelOf(p as ActivityEvent["phase"]))).toEqual([
      "info",
      "info",
      "success",
      "warning",
      "error",
      "info",
    ]);
  });

  it("names a failed command's error in the user's words and keeps the technical text as details", () => {
    expect(eventText(failed)).toBe("activity.failed(error.telegram)");
    expect(entryOf(failed)).toEqual({
      id: "event-2",
      time: 2000,
      level: "error",
      message: "activity.failed(error.telegram)",
      source: "activity.kind.chats",
      detail: "RPC 500\ncode: telegram",
    });
  });

  it("fills the text's values and leaves out empty details", () => {
    const ok = entryOf(event(3, { phase: "ok", text: "activity.chats.ok", args: ["7"] }));
    expect(ok.message).toBe("activity.chats.ok(7)");
    expect(ok).not.toHaveProperty("detail");
  });
});

describe("the feed", () => {
  it("asks only for new events, keeps the link state and the newest error", async () => {
    const fetchPage = vi
      .fn<(since: number) => Promise<ActivityPage>>()
      .mockResolvedValueOnce(page({ events: [event(1), failed], next: 2, current: event(1) }))
      .mockResolvedValueOnce(page({ next: 2, connection: "waiting", wait_until_ms: 9000, dropped: true }));
    const feed = createFeed(fetchPage);
    expect(await feed.poll()).toBe(true);
    expect(await feed.poll()).toBe(false);
    expect(fetchPage.mock.calls).toEqual([[0], [2]]);
    expect(feed.log.entries.map((e) => e.id)).toEqual(["event-1", "event-2"]);
    expect(feed.log.openErrors).toHaveLength(1);
    expect(feed.state).toMatchObject({ connection: "waiting", waitUntil: 9000, dropped: true, current: null });
    expect(feed.state.lastError).toBe("activity.failed(error.telegram)");
  });

  it("says the core does not answer when a poll fails, and recovers", async () => {
    const fetchPage = vi
      .fn<(since: number) => Promise<ActivityPage>>()
      .mockRejectedValueOnce({ code: "internal", message: "gone" })
      .mockResolvedValueOnce(page());
    const feed = createFeed(fetchPage);
    await feed.poll();
    expect(feed.state.unreachable).toBe(true);
    await feed.poll();
    expect(feed.state.unreachable).toBe(false);
  });
});

describe("the status bar", () => {
  it("always shows the link, the account and what runs now, and counts open errors on its button", async () => {
    const feed = createFeed(() => Promise.resolve(page({ events: [failed], next: 2, current: event(3, { phase: "retry", text: "activity.retry.flood", args: ["31", "1", "6"] }) })));
    await feed.poll();
    const w = mount(ActivityBar, { props: { feed, open: false } });
    const text = w.text();
    expect(text).toContain("activity.conn.connected");
    expect(text).toContain("activity.account.logged_in");
    expect(text).toContain("activity.retry.flood(31,1,6)");
    const button = w.get("[data-testid='activity-toggle']");
    expect(button.text()).toBe("activity.bar.open (activity.bar.errors(1))");
    expect(button.attributes("aria-expanded")).toBe("false");
    expect(button.attributes("aria-controls")).toBe("activity-panel");
    expect(w.find("[role='status']").exists()).toBe(true);
    // The open error stays on the bar and is said at once.
    expect(text).toContain("activity.bar.error");
    expect(w.get("[role='alert']").text()).toBe("activity.failed(error.telegram)");
    await button.trigger("click");
    expect(w.emitted("toggle")).toHaveLength(1);
    feed.log.dismissAll();
    await flushPromises();
    expect(w.text()).not.toContain("activity.bar.error");
  });

  it("says a call waits for another operation", async () => {
    const queued = event(4, { kind: "app", text: "activity.session.queued" });
    const feed = createFeed(() => Promise.resolve(page({ events: [queued], next: 4, current: queued })));
    const w = mount(ActivityBar, { props: { feed, open: false } });
    await feed.poll();
    await flushPromises();
    // On the bar, and said to a screen reader as a new step.
    expect(w.text()).toContain("activity.session.queued");
    expect(w.get("[role='status']").text()).toContain("activity.session.queued");
  });

  it("shows when Telegram asked to wait", async () => {
    const feed = createFeed(() => Promise.resolve(page({ connection: "waiting", wait_until_ms: Date.UTC(2026, 0, 1, 10, 0, 5) })));
    await feed.poll();
    const w = mount(ActivityBar, { props: { feed, open: false } });
    expect(w.text()).toMatch(/activity\.conn\.waiting, activity\.bar\.wait\(\d\d:00:05\)/);
  });
});

describe("the activity panel", () => {
  it("lists the events, keeps an error until it is dismissed, and closes on Esc", async () => {
    const feed = createFeed(() => Promise.resolve(page({ events: [event(1), failed], next: 2 })));
    await feed.poll();
    const w = mount(ActivityPanel, { props: { feed }, attachTo: document.body });
    await flushPromises();
    expect(document.activeElement?.id).toBe("activity-panel-title");
    expect(w.text()).toContain("activity.failed(error.telegram)");
    expect(w.text()).toContain("RPC 500");
    expect(feed.log.openErrors).toHaveLength(1);
    const dismiss = w.findAll("button").find((b) => b.attributes("aria-label")?.startsWith("activity.panel.dismiss:"));
    expect(dismiss).toBeDefined();
    await dismiss?.trigger("click");
    expect(feed.log.openErrors).toHaveLength(0);
    expect(feed.log.entries).toHaveLength(2);
    await w.get("[data-testid='activity-close']").trigger("keydown", { key: "Escape" });
    expect(w.emitted("close")).toHaveLength(1);
    w.unmount();
  });
});
