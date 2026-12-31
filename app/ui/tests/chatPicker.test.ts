import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ChatRow, ChatSearchResult } from "../src/api/generated";

const chatSearch = vi.fn<(query: string, all?: boolean) => Promise<ChatSearchResult>>();
vi.mock("../src/api/queries", () => ({
  // A plain query is recorded as [q], a "search all my chats" one as [q, true].
  chatSearch: (q: string, all = false) => (all ? chatSearch(q, true) : chatSearch(q)),
  toApiError: (e: unknown) => ({ code: "internal", message: String(e) }),
  previewWait: () => Promise.resolve({ resume_at_ms: Date.now() + 60_000 }),
  previewCancel: () => Promise.resolve({ resume_at_ms: null }),
}));
vi.mock("../src/i18n", () => ({
  t: (key: string) => key,
  errorText: (e: { code: string }) => `error.${e.code}`,
}));

const { default: ChatPicker } = await import("../src/features/ChatPicker.vue");

function row(id: number, title: string, kind = "group", member = true): ChatRow {
  const flags = { protected: false, counted: false, member, deleted: false, pinned: false };
  return { id, title, kind, kinds: [], total: 0, username: null, ...flags };
}

/** A person who deleted their account, as the backend lists it from the dialogs. */
const deletedPerson: ChatRow = { ...row(777001, "Deleted Account", "private"), deleted: true };

const recent: ChatSearchResult = {
  chats: [row(1, "Family"), row(2, "Work")],
  found_by: "recent",
  min_query: 2,
  every_dialog: false,
  starred_missing: false,
};

function picker(modelValue: ChatRow | null = null, exclude: number | null = null, destination = false) {
  return mount(ChatPicker, {
    props: { id: "from", label: "Source", modelValue, exclude, destination },
    attachTo: document.body,
  });
}

describe("ChatPicker", () => {
  beforeEach(() => {
    localStorage.clear();
    vi.useFakeTimers();
    chatSearch.mockReset();
    chatSearch.mockResolvedValue(recent);
  });
  afterEach(() => vi.useRealTimers());

  it("shows the recent chats on open with one request", async () => {
    const w = picker();
    await flushPromises();
    expect(chatSearch.mock.calls).toEqual([[""]]);
    expect(w.findAll("li").map((li) => li.text())).toEqual([
      expect.stringContaining("Family"),
      expect.stringContaining("Work"),
    ]);
  });

  it("counts down Telegram's wait while a search is out", async () => {
    chatSearch.mockReturnValue(new Promise(() => undefined));
    const w = picker();
    await vi.advanceTimersByTimeAsync(500);
    expect(w.get("[role=timer]").text()).toContain("transfer.countdown");
    w.unmount();
  });

  it("asks once after fast typing stops, not per keystroke", async () => {
    const w = picker();
    await flushPromises();
    const input = w.find("input");
    for (const text of ["w", "wo", "wor", "work"]) {
      await input.setValue(text);
      vi.advanceTimersByTime(100);
    }
    vi.advanceTimersByTime(400);
    await flushPromises();
    expect(chatSearch.mock.calls).toEqual([[""], ["work"]]);
    await input.setValue("work ");
    vi.advanceTimersByTime(400);
    await flushPromises();
    expect(chatSearch).toHaveBeenCalledTimes(2);
  });

  it("hides the excluded chat and emits the picked one", async () => {
    const w = picker(null, 1);
    await flushPromises();
    const buttons = w.findAll("li button:not(.pin)");
    expect(buttons).toHaveLength(1);
    await buttons[0]?.trigger("click");
    expect(w.emitted("update:modelValue")).toEqual([[recent.chats[1]]]);
  });

  it("shows the empty state and the error state", async () => {
    chatSearch.mockResolvedValueOnce({ chats: [], found_by: "search", min_query: 2, every_dialog: false, starred_missing: false });
    const w = picker();
    await flushPromises();
    expect(w.text()).toContain("picker.empty");
    chatSearch.mockRejectedValueOnce(new Error("boom"));
    await w.find("input").setValue("xyz");
    vi.advanceTimersByTime(400);
    await flushPromises();
    expect(w.find('[role="alert"]').exists()).toBe(true);
  });

  it("autofocus puts the caret in the search; arrows walk the results and back", async () => {
    const w = mount(ChatPicker, {
      props: { id: "to", label: "Destination", modelValue: null, autofocus: true },
      attachTo: document.body,
    });
    await flushPromises();
    const input = w.find("input").element;
    expect(document.activeElement).toBe(input);
    const [first, second] = w.findAll("li button:not(.pin)").map((b) => b.element);
    // Keys go to whatever has focus, as in the real window.
    const press = (key: string): void => {
      document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
    };
    press("ArrowDown");
    expect(document.activeElement).toBe(first);
    press("ArrowDown");
    expect(document.activeElement).toBe(second);
    press("ArrowDown");
    expect(document.activeElement).toBe(second);
    press("Home");
    expect(document.activeElement).toBe(first);
    press("ArrowUp");
    expect(document.activeElement).toBe(input);
    w.unmount();
  });

  it("Escape in the field clears the query", async () => {
    const w = picker();
    await flushPromises();
    const input = w.find("input");
    await input.setValue("wor");
    await input.trigger("keydown", { key: "Escape" });
    expect((input.element as HTMLInputElement).value).toBe("");
    w.unmount();
  });

  it("a chat the account is not in is marked and cannot be picked", async () => {
    chatSearch.mockResolvedValueOnce({
      chats: [row(1, "Family"), row(77, "Family recipes", "channel", false)],
      found_by: "search",
      min_query: 2,
      every_dialog: false,
      starred_missing: false,
    });
    const w = picker();
    await flushPromises();
    const [mine, stranger] = w.findAll("li button:not(.pin)");
    expect(mine?.attributes("disabled")).toBeUndefined();
    expect(stranger?.attributes("disabled")).toBeDefined();
    expect(stranger?.text()).toContain("picker.not_member");
    expect(stranger?.attributes("aria-describedby")).toBe("from-strangers");
    expect(w.find("#from-strangers").text()).toBe("picker.not_member_help");
    await stranger?.trigger("click");
    expect(w.emitted("update:modelValue")).toBeUndefined();
  });

  it("drops a late answer to an older query", async () => {
    let answerOld: (r: ChatSearchResult) => void = () => undefined;
    const w = picker();
    await flushPromises();
    chatSearch.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answerOld = resolve;
        }),
    );
    chatSearch.mockResolvedValueOnce({ chats: [row(2, "Work")], found_by: "search", min_query: 2, every_dialog: false, starred_missing: false });
    const input = w.find("input");
    await input.setValue("fam");
    vi.advanceTimersByTime(400);
    await input.setValue("work");
    vi.advanceTimersByTime(400);
    await flushPromises();
    answerOld({ chats: [row(1, "Family")], found_by: "search", min_query: 2, every_dialog: false, starred_missing: false });
    await flushPromises();
    expect(chatSearch.mock.calls).toEqual([[""], ["fam"], ["work"]]);
    expect(w.findAll("li").map((li) => li.text())).toEqual([expect.stringContaining("Work")]);
    expect(w.find(".picker-heading").text()).toBe("picker.results");
  });

  it("'Search all my chats' asks for every dialog and finds a deleted account as a source", async () => {
    const w = picker();
    await flushPromises();
    const all = w.find(".search-all button");
    expect(all.text()).toContain("picker.all");
    chatSearch.mockResolvedValueOnce({ chats: [deletedPerson], found_by: "search", min_query: 2, every_dialog: true, starred_missing: false });
    await w.find("input").setValue("deleted");
    await all.trigger("click");
    await flushPromises();
    expect(chatSearch.mock.calls).toEqual([[""], ["deleted", true]]);
    expect(w.find(".picker-heading").text()).toBe("picker.results_all");
    // Every dialog is searched now: the offer is gone.
    expect(w.find(".search-all").exists()).toBe(false);
    const found = w.find("li button:not(.pin)");
    expect(found.text()).toContain("Deleted Account");
    expect(found.find(".deleted").text()).toContain("chats.deleted");
    expect(found.attributes("disabled")).toBeUndefined();
    await found.trigger("click");
    expect(w.emitted("update:modelValue")).toEqual([[deletedPerson]]);
    // The debounced search for the typed text does not ask again for the same query.
    vi.advanceTimersByTime(400);
    await flushPromises();
    expect(chatSearch).toHaveBeenCalledTimes(2);
  });

  it("a deleted account is shown but cannot be picked as a destination", async () => {
    chatSearch.mockResolvedValueOnce({ chats: [deletedPerson, row(2, "Work")], found_by: "search", min_query: 2, every_dialog: true, starred_missing: false });
    const w = picker(null, null, true);
    await flushPromises();
    const [gone, work] = w.findAll("li button:not(.pin)");
    expect(gone?.attributes("disabled")).toBeDefined();
    expect(work?.attributes("disabled")).toBeUndefined();
    expect(w.text()).toContain("picker.deleted_help");
    await gone?.trigger("click");
    expect(w.emitted("update:modelValue")).toBeUndefined();
  });

  it("a deleted account with no title gets the deleted label, not an empty row", async () => {
    chatSearch.mockResolvedValueOnce({
      chats: [{ ...deletedPerson, title: "" }],
      found_by: "search",
      min_query: 2,
      every_dialog: true,
      starred_missing: false,
    });
    const w = picker();
    await flushPromises();
    expect(w.find("li button:not(.pin) .row-text").text()).toContain("chats.deleted_title");
  });

  it("a picked chat shows with Change, which clears it", async () => {
    const w = picker(row(2, "Work"));
    await flushPromises();
    expect(chatSearch).not.toHaveBeenCalled();
    expect(w.text()).toContain("Work");
    await w.find("button").trigger("click");
    expect(w.emitted("update:modelValue")).toEqual([[null]]);
  });

  it("an account with pins: Telegram's first and marked, then the starred, each picked with one click", async () => {
    const { starred } = await import("../src/pins");
    starred.value = [3];
    const chats = [row(1, "Family"), row(2, "Work"), row(3, "Old"), { ...row(4, "News"), pinned: true }];
    chatSearch.mockResolvedValue({ ...recent, chats });
    const w = picker();
    await flushPromises();
    const rows = w.findAll("li button:not(.pin)");
    expect(rows.map((b) => b.find(".row-text").text().split(" ")[0])).toEqual(["News", "Old", "Family", "Work"]);
    expect(w.findAll("li").map((li) => li.find(".telegram-pinned").exists())).toEqual([true, false, false, false]);
    await rows[0]?.trigger("click");
    await rows[1]?.trigger("click");
    expect(w.emitted("update:modelValue")).toEqual([[chats[3]], [chats[2]]]);
    starred.value = [];
  });

  it("an account without pins marks none", async () => {
    const w = picker();
    await flushPromises();
    expect(w.find(".telegram-pinned").exists()).toBe(false);
  });

  it("lists every chat once when a starred one is older than the recent list", async () => {
    chatSearch.mockResolvedValueOnce({ ...recent, starred_missing: true });
    chatSearch.mockResolvedValueOnce({ ...recent, chats: [...recent.chats, row(9, "Old")], every_dialog: true, starred_missing: false });
    const w = picker();
    await flushPromises();
    expect(chatSearch.mock.calls).toEqual([[""], ["", true]]);
    expect(w.text()).toContain("Old");
  });

  it("stars a chat to the top and keeps the star", async () => {
    const { starred } = await import("../src/pins");
    starred.value = [];
    const w = picker();
    await flushPromises();
    const stars = w.findAll("button.pin");
    expect(stars).toHaveLength(2);
    await stars[1]!.trigger("click");
    expect(w.findAll("li").map((li) => li.text())[0]).toContain("Work");
    expect(w.find("li button.pin").attributes("aria-pressed")).toBe("true");
    expect(JSON.parse(localStorage.getItem("tgferry.pins") ?? "[]")).toEqual([2]);
    await w.find("li button.pin").trigger("click");
    expect(w.findAll("li").map((li) => li.text())[0]).toContain("Family");
    expect(JSON.parse(localStorage.getItem("tgferry.pins") ?? "[]")).toEqual([]);
  });
});
