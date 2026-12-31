import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  ApiError,
  ChatRow,
  ChatSearchResult,
  CountStatus,
  PlanList,
  PreviewInfo,
  PreviewWait,
  ReportSaved,
  SavedPosition,
  TransferStatus,
} from "../src/api/generated";

const transferStatus = vi.fn<() => Promise<TransferStatus>>();
const transferPause = vi.fn<() => Promise<TransferStatus>>();
const transferStart = vi.fn<(...args: unknown[]) => Promise<TransferStatus>>();
const preview = vi.fn<(...args: unknown[]) => Promise<PreviewInfo>>();
const planList = vi.fn<(...args: unknown[]) => Promise<PlanList>>();
const reportSave = vi.fn<(...args: unknown[]) => Promise<ReportSaved>>();
const countStart = vi.fn<(...args: unknown[]) => Promise<CountStatus>>();
const countStatus = vi.fn<() => Promise<CountStatus>>();
const countCancel = vi.fn<() => Promise<CountStatus>>();
const read = (resume_at_ms: number | null = null): PreviewWait => ({ resume_at_ms, listed: null, destination: null });
const previewWait = vi.fn<() => Promise<PreviewWait>>(() => Promise.resolve(read()));
const previewCancel = vi.fn<() => Promise<PreviewWait>>(() => Promise.resolve(read()));
const savedPosition = vi.fn<(...args: unknown[]) => Promise<SavedPosition>>(() =>
  Promise.resolve({ kind: "none", after: null, moved: 0, saved_at_ms: null }),
);
const recent: ChatSearchResult = { chats: [], found_by: "recent", min_query: 2, every_dialog: false, starred_missing: false };
vi.mock("../src/api/queries", () => ({
  chatSearch: () => Promise.resolve(recent),
  // The overview card has its own tests (chatOverview.test.ts); here it only must not break the screen.
  chatOverview: () => new Promise(() => undefined),
  countStart: (...args: unknown[]) => countStart(...args),
  countStatus: () => countStatus(),
  countCancel: () => countCancel(),
  deletePreview: vi.fn(),
  deleteRun: vi.fn(),
  deleteStatus: vi.fn(),
  deleteCancel: vi.fn(),
  preview: (...args: unknown[]) => preview(...args),
  planList: (...args: unknown[]) => planList(...args),
  previewWait: () => previewWait(),
  previewCancel: () => previewCancel(),
  reportSave: (...args: unknown[]) => reportSave(...args),
  savedPosition: (...args: unknown[]) => savedPosition(...args),
  // A new object per call, as the real transport makes: the same error twice must not look like a new one.
  toApiError: (e: unknown) => ({ ...(e as ApiError) }),
  transferPause: () => transferPause(),
  transferReset: vi.fn(),
  transferResume: vi.fn(),
  transferStart: (...args: unknown[]) => transferStart(...args),
  transferStatus: () => transferStatus(),
}));
vi.mock("../src/i18n", () => ({
  t: (key: string) => key,
  errorText: (e: { code: string }) => `error.${e.code}`,
}));

const { default: TransferScreen } = await import("../src/features/TransferScreen.vue");
const { default: ChatPicker } = await import("../src/features/ChatPicker.vue");

const running: TransferStatus = {
  state: "running",
  total: 10,
  done: 1,
  forwarded: 1,
  reuploaded: 0,
  failed: 0,
  skipped_repeated: 0,
  skipped_expired: 0,
  skipped_present: 0,
  already_done: 0,
  bytes_done: 0,
  bytes_total: 0,
  elapsed_seconds: 1,
  speed_bps: 0,
  eta_seconds: null,
  wait_seconds: null,
  resume_at_ms: null,
  reading: null,
  reading_page: null,
  reading_destination: null,
  file: null,
  message: null,
  kinds: [],
  chunk: null,
  chunks: null,
  waits_last_hour: 0,
  at_risk: false,
};
const busy: ApiError = { code: "busy", message: "another call is in progress" };
const source: ChatRow = {
  id: 1,
  title: "Family",
  kind: "group",
  protected: false,
  kinds: [],
  total: 0,
  username: null,
  counted: false,
  member: true,
  deleted: false,
  pinned: false,
};

const counts: PreviewInfo = {
  title: "Family",
  mode: "forward",
  restricted: false,
  kinds: [
    { kind: "photo", count: 2, bytes: 100 },
    { kind: "video", count: 1, bytes: 500 },
  ],
  selected: 3,
  selected_bytes: 600,
  expired: 0,
  duplicates: 0,
  albums: 0,
  album_items: 0,
  skipped_by_limit: 0,
  at_destination: 0,
  complete: true,
};

/** A field outside the screen where the user is typing. */
function typingField(): HTMLInputElement {
  const field = document.createElement("input");
  document.body.append(field);
  field.focus();
  return field;
}

describe("TransferScreen waits", () => {
  it("shows the count of waits, and a warning once the account is at risk", async () => {
    transferStatus.mockResolvedValue({ ...running, state: "waiting", waits_last_hour: 1 });
    const calm = mount(TransferScreen);
    await flushPromises();
    expect(calm.text()).toContain("transfer.waits_last_hour");
    expect(calm.text()).not.toContain("transfer.at_risk");
    calm.unmount();
    transferStatus.mockResolvedValue({ ...running, state: "waiting", waits_last_hour: 3, at_risk: true });
    const risky = mount(TransferScreen);
    await flushPromises();
    expect(risky.get("[role=alert]").text()).toContain("transfer.at_risk");
    risky.unmount();
  });
});

describe("TransferScreen errors", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    transferStatus.mockReset();
    transferPause.mockReset();
    transferStart.mockReset();
    preview.mockReset();
    planList.mockReset();
    reportSave.mockReset();
    document.body.innerHTML = "";
  });
  afterEach(() => vi.useRealTimers());

  it("a late preview error is shown but never takes the focus from step 2", async () => {
    transferStatus.mockResolvedValue({ ...running, state: "idle" });
    let fail: (e: ApiError) => void = () => undefined;
    preview.mockImplementation(
      () =>
        new Promise((_resolve, reject) => {
          fail = reject;
        }),
    );
    const w = mount(TransferScreen, { attachTo: document.body });
    await flushPromises();
    w.findComponent(ChatPicker).vm.$emit("update:modelValue", source);
    await flushPromises();
    // Step 2 opened with the caret in its search; the user types while the preview is still out.
    const typing = document.getElementById("to-search");
    expect(document.activeElement).toBe(typing);
    fail(busy);
    await flushPromises();
    expect(w.find('[role="alert"]').exists()).toBe(true);
    expect(document.activeElement).toBe(typing);
    w.unmount();
  });

  it("a late preview answer for the chat picked before touches no error of the chat picked now", async () => {
    transferStatus.mockResolvedValue({ ...running, state: "idle" });
    let answerOld: (p: PreviewInfo) => void = () => undefined;
    preview.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answerOld = resolve;
        }),
    );
    preview.mockRejectedValueOnce(busy);
    const w = mount(TransferScreen, { attachTo: document.body });
    await flushPromises();
    const from = w.findComponent(ChatPicker);
    from.vm.$emit("update:modelValue", source);
    await flushPromises();
    from.vm.$emit("update:modelValue", { ...source, id: 2, title: "Work" });
    await flushPromises();
    expect(w.find('[role="alert"]').text()).toContain("error.busy");
    // The answer for the first chat arrives last: it neither clears this error nor shows its counts.
    answerOld({} as PreviewInfo);
    await flushPromises();
    expect(w.find('[role="alert"]').text()).toContain("error.busy");
    w.unmount();
  });

  it("after a user error and then a user success, a background error is shown again", async () => {
    transferStatus.mockResolvedValue(running);
    transferPause.mockRejectedValueOnce({ code: "internal", message: "pause failed" });
    transferPause.mockResolvedValueOnce(running);
    const w = mount(TransferScreen, { attachTo: document.body });
    await flushPromises();
    const pause = (): Promise<void> | undefined =>
      w.findAll(".actions button").find((b) => b.text().includes("transfer.pause"))?.trigger("click");
    await pause();
    await flushPromises();
    expect(w.find('[role="alert"]').text()).toContain("error.internal");
    await pause();
    await flushPromises();
    expect(w.find('[role="alert"]').exists()).toBe(false);
    transferStatus.mockRejectedValue(busy);
    vi.advanceTimersByTime(500);
    await flushPromises();
    const alert = w.find('[role="alert"]');
    expect(alert.text()).toContain("error.busy");
    expect(document.activeElement).not.toBe(alert.element);
    w.unmount();
  });

  it("a refused Start takes focus; another destination removes it; a later preview error does not take focus", async () => {
    transferStatus.mockResolvedValue({ ...running, state: "idle" });
    preview.mockResolvedValue(counts);
    transferStart.mockRejectedValue({ code: "not_member", message: "not in this chat" });
    const w = mount(TransferScreen, { attachTo: document.body });
    await flushPromises();
    w.findAllComponents(ChatPicker)[0]?.vm.$emit("update:modelValue", source);
    await flushPromises();
    const pickTo = (row: ChatRow): void => {
      w.findAllComponents(ChatPicker)[1]?.vm.$emit("update:modelValue", row);
    };
    pickTo({ ...source, id: 3, title: "Channel", kind: "channel" });
    await flushPromises();
    await w.find("form").trigger("submit");
    await flushPromises();
    const refused = w.find('[role="alert"]');
    expect(refused.text()).toContain("error.not_member");
    expect(document.activeElement).toBe(refused.element);
    // The user's answer to the error: another destination.
    pickTo({ ...source, id: 4, title: "Archive" });
    await flushPromises();
    expect(w.find('[role="alert"]').exists()).toBe(false);
    // Then a background preview fails (the label option changed): shown, focus stays on the option.
    preview.mockRejectedValue(busy);
    // The last checkbox is "continue by itself"; the one before it is the label option.
    const label = w.findAll('input[type="checkbox"]').at(-2);
    (label?.element as HTMLInputElement | undefined)?.focus();
    await label?.setValue(true);
    await flushPromises();
    const alert = w.find('[role="alert"]');
    expect(alert.text()).toContain("error.busy");
    expect(document.activeElement).toBe(label?.element);
    w.unmount();
  });

  it("the date fields are labelled, ask the preview again, reach Start, and an empty period says so", async () => {
    transferStatus.mockResolvedValue({ ...running, state: "idle" });
    preview.mockResolvedValue(counts);
    transferStart.mockResolvedValue({ ...running, state: "idle" });
    const w = mount(TransferScreen, { attachTo: document.body });
    await flushPromises();
    w.findAllComponents(ChatPicker)[0]?.vm.$emit("update:modelValue", source);
    await flushPromises();
    w.findAllComponents(ChatPicker)[1]?.vm.$emit("update:modelValue", { ...source, id: 3, title: "Archive" });
    await flushPromises();
    // Real labels, so a screen reader and a click on the text reach the field.
    expect(w.find('label[for="since"]').text()).toBe("transfer.since");
    expect(w.find('label[for="until"]').text()).toBe("transfer.until");
    expect(w.find("#since").attributes("type")).toBe("date");
    preview.mockClear();
    preview.mockResolvedValue({ ...counts, selected: 0, selected_bytes: 0 });
    await w.find("#since").setValue("2024-01-01");
    await w.find("#until").setValue("2024-01-31");
    await flushPromises();
    expect(preview).toHaveBeenLastCalledWith(
      1,
      expect.any(Array),
      false,
      { since: "2024-01-01", until: "2024-01-31", maxMessages: "", maxMegabytes: "" },
      3,
    );
    expect(w.text()).toContain("transfer.range.nothing");
    await w.find("form").trigger("submit");
    await flushPromises();
    expect(transferStart).toHaveBeenCalledWith(
      1,
      3,
      expect.any(Array),
      false,
      { since: "2024-01-01", until: "2024-01-31", maxMessages: "", maxMegabytes: "" },
      { pageSize: "", search: "", restart: false }, true);
    w.unmount();
  });

  /** Mount with both chats picked (the preview answers `counts`) and a status that is `state`. */
  async function mountPicked(state: TransferStatus["state"] = "idle"): Promise<ReturnType<typeof mount>> {
    transferStatus.mockResolvedValue({ ...running, state });
    preview.mockResolvedValue(counts);
    transferStart.mockResolvedValue({ ...running, state: "idle" });
    const w = mount(TransferScreen, { attachTo: document.body });
    await flushPromises();
    w.findAllComponents(ChatPicker)[0]?.vm.$emit("update:modelValue", source);
    await flushPromises();
    w.findAllComponents(ChatPicker)[1]?.vm.$emit("update:modelValue", { ...source, id: 3, title: "Archive" });
    await flushPromises();
    return w;
  }

  it("says whether a position is saved and why starting over is disabled", async () => {
    savedPosition.mockResolvedValue({ kind: "this_choice", after: 42, moved: 12, saved_at_ms: 1 });
    const w = await mountPicked();
    expect(w.get("p.position").text()).toBe("transfer.position.here");
    expect(w.text()).toContain("transfer.position.moved");
    expect(w.get("#restart-why").text()).toBe("transfer.restart.why");
    savedPosition.mockResolvedValue({ kind: "other_choice", after: null, moved: 0, saved_at_ms: 1 });
    await w.find("#search-text").setValue("cat");
    await flushPromises();
    expect(savedPosition).toHaveBeenLastCalledWith(1, 3, expect.any(Array), expect.any(Object), "cat");
    expect(w.get("p.position").text()).toBe("transfer.position.other");
    expect(w.text()).not.toContain("transfer.position.moved");
    expect(w.find("#restart-why").exists()).toBe(false);
    w.unmount();
  });

  it("counts down a wait during a preview and offers to stop waiting", async () => {
    const w = await mountPicked();
    preview.mockReturnValue(new Promise(() => undefined));
    previewWait.mockResolvedValue(read(Date.now() + 60_000));
    await w.find("#since").setValue("2024-01-01");
    await vi.advanceTimersByTimeAsync(1000);
    expect(w.get("[role=timer]").text()).toContain("transfer.countdown");
    const stop = w.findAll("button").find((b) => b.text() === "transfer.preview_wait_cancel");
    await stop?.trigger("click");
    expect(previewCancel).toHaveBeenCalled();
    previewWait.mockResolvedValue(read());
    w.unmount();
  });

  it("counts down a wait while the list is read", async () => {
    const w = await mountPicked();
    planList.mockReturnValue(new Promise(() => undefined));
    previewWait.mockResolvedValue(read(Date.now() + 60_000));
    await w.findAll("button").find((b) => b.text().includes("transfer.list.show"))?.trigger("click");
    await vi.advanceTimersByTimeAsync(1000);
    expect(w.get("[role=timer]").text()).toContain("transfer.countdown");
    previewWait.mockResolvedValue(read());
    w.unmount();
  });

  it("counts down a wait on the lookup that starts a count", async () => {
    const w = await mountPicked();
    preview.mockResolvedValue({ ...counts, complete: false });
    await w.find("#since").setValue("2024-01-01");
    await flushPromises();
    countStart.mockReturnValue(new Promise(() => undefined));
    previewWait.mockResolvedValue(read(Date.now() + 60_000));
    await w.findAll("button").find((b) => b.text() === "transfer.count_all")?.trigger("click");
    await vi.advanceTimersByTimeAsync(1000);
    expect(w.get("[role=timer]").text()).toContain("transfer.countdown");
    previewWait.mockResolvedValue(read());
    w.unmount();
  });

  it("counts down a wait during a count, with the count's cancel button", async () => {
    const w = await mountPicked();
    preview.mockResolvedValue({ ...counts, complete: false });
    await w.find("#since").setValue("2024-01-01");
    await flushPromises();
    const waits: CountStatus = {
      chat: source.id,
      state: "running",
      read: 100,
      expected: null,
      message: null,
      resume_at_ms: Date.now() + 60_000,
    };
    countStart.mockResolvedValue(waits);
    countStatus.mockResolvedValue(waits);
    await w.findAll("button").find((b) => b.text() === "transfer.count_all")?.trigger("click");
    await flushPromises();
    expect(w.get("[role=timer]").text()).toContain("transfer.countdown");
    expect(w.get("[role=timer] button").text()).toBe("transfer.count_cancel");
    w.unmount();
  });

  it("shows how far the file in flight is", async () => {
    transferStatus.mockResolvedValue({ ...running, file: { uploading: true, done: 1024, total: 4096 } });
    const w = mount(TransferScreen, { attachTo: document.body });
    await flushPromises();
    expect(w.text()).toContain("transfer.file_sending");
    w.unmount();
  });

  it("says which page a paged run is reading, only while it runs", async () => {
    transferStatus.mockResolvedValue({ ...running, reading_page: 2 });
    const w = mount(TransferScreen, { attachTo: document.body });
    await flushPromises();
    expect(w.text()).toContain("transfer.reading_page");
    transferStatus.mockResolvedValue({ ...running, state: "paused", reading_page: 2 });
    await vi.advanceTimersByTimeAsync(500);
    expect(w.text()).not.toContain("transfer.reading_page");
    w.unmount();
  });

  it("shows how far the destination is read while a run reads it", async () => {
    transferStatus.mockResolvedValue({ ...running, reading_destination: 300 });
    const w = mount(TransferScreen, { attachTo: document.body });
    await flushPromises();
    expect(w.text()).toContain("transfer.reading_destination");
    w.unmount();
  });

  it("shows how many messages are read instead of 0 of 0, and Pause is on", async () => {
    transferStatus.mockResolvedValue({ ...running, total: 0, done: 0, reading: 1200 });
    const w = mount(TransferScreen, { attachTo: document.body });
    await flushPromises();
    expect(w.text()).toContain("transfer.reading");
    expect(w.text()).not.toContain("transfer.progress");
    expect(w.find("progress").attributes("value")).toBeUndefined();
    const pause = w.findAll("button").find((b) => b.text() === "transfer.pause");
    expect(pause?.attributes("disabled")).toBeUndefined();
    w.unmount();
  });

  it("the max messages and max size fields are labelled and reach the preview, the list and Start", async () => {
    const w = await mountPicked();
    expect(w.find('label[for="max-messages"]').text()).toBe("transfer.max_messages");
    expect(w.find('label[for="max-megabytes"]').text()).toBe("transfer.max_megabytes");
    expect(w.find("#max-messages").attributes("type")).toBe("number");
    preview.mockClear();
    // The fields apply on change (leaving the field), not on every key.
    await w.find("#max-messages").setValue("5");
    await w.find("#max-messages").trigger("change");
    await w.find("#max-megabytes").setValue("1.5");
    await w.find("#max-megabytes").trigger("change");
    await flushPromises();
    const limits = { since: "", until: "", maxMessages: "5", maxMegabytes: "1.5" };
    expect(preview).toHaveBeenLastCalledWith(1, expect.any(Array), false, limits, 3);
    await w.find("form").trigger("submit");
    await flushPromises();
    expect(transferStart).toHaveBeenCalledWith(1, 3, expect.any(Array), false, limits, {
      pageSize: "",
      search: "",
      restart: false,
    }, true);
    w.unmount();
  });

  it("the big-chat fields are labelled, reach Start and switch the two caps off", async () => {
    const w = await mountPicked();
    expect(w.find('label[for="page-size"]').text()).toBe("transfer.page_size");
    expect(w.find('label[for="search-text"]').text()).toBe("transfer.search");
    expect(w.find("#max-messages").attributes("disabled")).toBeUndefined();
    await w.find("#page-size").setValue("200");
    await w.find("#page-size").trigger("change");
    await w.find("#search-text").setValue("sale");
    await w.find("form").trigger("submit");
    await flushPromises();
    expect(w.find("#max-messages").attributes("disabled")).toBeDefined();
    expect(transferStart).toHaveBeenCalledWith(
      1,
      3,
      expect.any(Array),
      false,
      expect.objectContaining({ since: "", until: "" }),
      { pageSize: "200", search: "sale", restart: false }, true);
    w.unmount();
  });

  it("the paging fields are labelled and reach Start only", async () => {
    const w = await mountPicked();
    expect(w.find('label[for="page-size"]').text()).toBe("transfer.page_size");
    expect(w.find('label[for="search-text"]').text()).toBe("transfer.search");
    expect(w.find("#page-size").attributes("type")).toBe("number");
    preview.mockClear();
    await w.find("#page-size").setValue("50");
    await w.find("#page-size").trigger("change");
    await w.find("#search-text").setValue("invoice");
    await w.find("#search-text").trigger("change");
    await w.find("#restart").setValue(true);
    await flushPromises();
    expect(preview).not.toHaveBeenCalled();
    await w.find("form").trigger("submit");
    await flushPromises();
    expect(transferStart).toHaveBeenCalledWith(
      1,
      3,
      expect.any(Array),
      false,
      expect.objectContaining({ pageSize: "50", search: "invoice", restart: true }),
    );
    w.unmount();
  });

  it("asks the counts again with the destination when it changes, and shows what is already there", async () => {
    const w = await mountPicked();
    preview.mockClear();
    preview.mockResolvedValue({ ...counts, at_destination: 4 });
    w.findAllComponents(ChatPicker)[1]?.vm.$emit("update:modelValue", { ...source, id: 9, title: "Other" });
    await flushPromises();
    expect(preview).toHaveBeenLastCalledWith(1, expect.any(Array), false, expect.any(Object), 9);
    expect(w.text()).toContain("transfer.at_destination");
    w.unmount();
  });

  it("Count all counts in the background, shows the growing count and reads the preview again when done", async () => {
    vi.useFakeTimers();
    const w = await mountPicked();
    preview.mockResolvedValue({ ...counts, complete: false });
    await w.find("#max-messages").setValue("9");
    await w.find("#max-messages").trigger("change");
    await flushPromises();
    expect(w.text()).toContain("transfer.partial");
    expect(w.text()).toContain("transfer.kind_at_least");
    const status = (state: CountStatus["state"], read: number): CountStatus => ({
      chat: 1,
      state,
      read,
      expected: 1000,
      message: null,
      resume_at_ms: null,
    });
    countStart.mockResolvedValue(status("running", 100));
    countStatus.mockResolvedValue(status("running", 400));
    const countAll = w.findAll("button").find((b) => b.text().includes("transfer.count_all"));
    await countAll?.trigger("click");
    await flushPromises();
    expect(countStart).toHaveBeenCalledWith(1);
    expect(w.text()).toContain("transfer.counting_of");
    expect(w.text()).not.toContain("transfer.count_all");
    const asked = preview.mock.calls.length;
    await vi.advanceTimersByTimeAsync(500);
    expect(countStatus).toHaveBeenCalled();
    expect(preview.mock.calls.length).toBe(asked);
    // Done: the preview is read again (the app answers from what it counted).
    preview.mockResolvedValue(counts);
    countStatus.mockResolvedValue(status("complete", 1000));
    await vi.advanceTimersByTimeAsync(500);
    await flushPromises();
    expect(preview).toHaveBeenLastCalledWith(1, expect.any(Array), false, expect.any(Object), 3);
    expect(w.text()).not.toContain("transfer.partial");
    expect(w.text()).not.toContain("transfer.counting");
    const polls = countStatus.mock.calls.length;
    await vi.advanceTimersByTimeAsync(2000);
    expect(countStatus.mock.calls.length).toBe(polls);
    w.unmount();
    vi.useRealTimers();
  });

  it("Cancel stops the count and says how far it got; another chat stops a count that runs", async () => {
    vi.useFakeTimers();
    const w = await mountPicked();
    preview.mockResolvedValue({ ...counts, complete: false });
    await w.find("#max-messages").setValue("9");
    await w.find("#max-messages").trigger("change");
    await flushPromises();
    const running = {
      chat: 1,
      state: "running",
      read: 100,
      expected: null,
      message: null,
      resume_at_ms: null,
    } as const;
    countStart.mockResolvedValue(running);
    countStatus.mockResolvedValue(running);
    await w
      .findAll("button")
      .find((b) => b.text().includes("transfer.count_all"))
      ?.trigger("click");
    await flushPromises();
    expect(w.text()).toContain("transfer.counting");
    countCancel.mockResolvedValue({ ...running, state: "cancelled", read: 300 });
    await w
      .findAll("button")
      .find((b) => b.text().includes("transfer.count_cancel"))
      ?.trigger("click");
    await flushPromises();
    expect(countCancel).toHaveBeenCalled();
    expect(w.text()).toContain("transfer.count_cancelled");
    expect(w.text()).toContain("transfer.count_all");

    countCancel.mockClear();
    await w
      .findAll("button")
      .find((b) => b.text().includes("transfer.count_all"))
      ?.trigger("click");
    await flushPromises();
    w.findAllComponents(ChatPicker)[0]?.vm.$emit("update:modelValue", { ...source, id: 5 });
    await flushPromises();
    expect(countCancel).toHaveBeenCalled();
    expect(w.text()).not.toContain("transfer.counting");
    expect(w.text()).not.toContain("transfer.count_cancel");
    w.unmount();
    vi.useRealTimers();
  });

  it("shows what the limits left out only when it is not zero", async () => {
    const w = await mountPicked();
    expect(w.text()).not.toContain("transfer.by_limit");
    preview.mockResolvedValue({ ...counts, skipped_by_limit: 7 });
    await w.find("#max-messages").setValue("2");
    await w.find("#max-messages").trigger("change");
    await flushPromises();
    expect(w.text()).toContain("transfer.by_limit");
    w.unmount();
  });

  it("the list view opens on request, shows one line per unit and follows the limits", async () => {
    const w = await mountPicked();
    planList.mockResolvedValue({ units: 2, lines: ["10 photo 100 bytes", "11 photo 200 bytes album of 2"], more: 0, complete: true });
    expect(w.find("#plan-list").exists()).toBe(false);
    const toggle = w.findAll("button").find((b) => b.text().includes("transfer.list.show"));
    await toggle?.trigger("click");
    await flushPromises();
    expect(planList).toHaveBeenLastCalledWith(1, expect.any(Array), false, expect.objectContaining({ maxMessages: "" }), 3);
    expect(w.findAll("#plan-list li").map((li) => li.text())).toEqual([
      "10 photo 100 bytes",
      "11 photo 200 bytes album of 2",
    ]);
    expect(w.text()).not.toContain("transfer.list.more");
    // An open list is asked again when the selection changes.
    expect(w.text()).not.toContain("transfer.list.partial");
    planList.mockResolvedValue({ units: 1, lines: ["10 photo 100 bytes"], more: 4, complete: false });
    await w.find("#max-messages").setValue("1");
    await w.find("#max-messages").trigger("change");
    await flushPromises();
    expect(planList).toHaveBeenLastCalledWith(1, expect.any(Array), false, expect.objectContaining({ maxMessages: "1" }), 3);
    expect(w.findAll("#plan-list li")).toHaveLength(1);
    expect(w.text()).toContain("transfer.list.more");
    expect(w.text()).toContain("transfer.list.partial");
    // Hiding it.
    const hide = w.findAll("button").find((b) => b.text().includes("transfer.list.hide"));
    await hide?.trigger("click");
    expect(w.find("#plan-list").exists()).toBe(false);
    w.unmount();
  });

  it("an ended run offers Save report with a default name; the path or the error is shown", async () => {
    const w = await mountPicked("finished");
    reportSave.mockResolvedValueOnce({ path: "/data/reports/x.json" });
    const name = w.find("#report-name");
    expect((name.element as HTMLInputElement).value).toMatch(/^tgferry-report-\d{4}-\d{2}-\d{2}\.json$/);
    await name.setValue("mine.csv");
    const save = w.findAll("button").find((b) => b.text().includes("transfer.report.save"));
    await save?.trigger("click");
    await flushPromises();
    expect(reportSave).toHaveBeenLastCalledWith("mine.csv");
    expect(w.text()).toContain("transfer.report.saved");
    reportSave.mockRejectedValueOnce({ code: "bad_report_name", message: "no" });
    await name.setValue("x.txt");
    await save?.trigger("click");
    await flushPromises();
    expect(w.find('[role="alert"]').text()).toContain("error.bad_report_name");
    expect(w.text()).not.toContain("transfer.report.saved");
    w.unmount();
  });

  it("offers no Save report while the run is going or before any run", async () => {
    const w = await mountPicked("running");
    expect(w.find("#report-name").exists()).toBe(false);
    w.unmount();
    const idle = await mountPicked("idle");
    expect(idle.find("#report-name").exists()).toBe(false);
    idle.unmount();
  });

  it("a preview refresh keeps the kinds on screen until its answer comes", async () => {
    transferStatus.mockResolvedValue({ ...running, state: "idle" });
    // The first pick of the source and the pick of the destination each ask the counts.
    preview.mockResolvedValueOnce(counts);
    preview.mockResolvedValueOnce(counts);
    let answer: (p: PreviewInfo) => void = () => undefined;
    preview.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answer = resolve;
        }),
    );
    const w = mount(TransferScreen, { attachTo: document.body });
    await flushPromises();
    w.findAllComponents(ChatPicker)[0]?.vm.$emit("update:modelValue", source);
    await flushPromises();
    w.findAllComponents(ChatPicker)[1]?.vm.$emit("update:modelValue", { ...source, id: 3 });
    await flushPromises();
    const photo = (): HTMLInputElement | undefined =>
      w.find('[role="group"] input[type="checkbox"]').element as HTMLInputElement | undefined;
    const box = photo();
    box?.focus();
    await w.find('[role="group"] input[type="checkbox"]').setValue(false);
    await flushPromises();
    // The refresh is out: the same checkbox stays mounted and focused, the group says it is busy.
    expect(photo()).toBe(box);
    expect(document.activeElement).toBe(box);
    expect(w.find('[role="group"]').attributes("aria-busy")).toBe("true");
    answer({ ...counts, selected: 0 });
    await flushPromises();
    expect(w.find('[role="group"]').attributes("aria-busy")).toBe("false");
    expect(document.activeElement).toBe(box);
    w.unmount();
  });

  it("starts with every type ticked; Clear all and Select all change the set and Start follows", async () => {
    localStorage.clear();
    transferStatus.mockResolvedValue({ ...running, state: "idle" });
    preview.mockResolvedValue(counts);
    const w = mount(TransferScreen, { attachTo: document.body });
    await flushPromises();
    w.findAllComponents(ChatPicker)[0]?.vm.$emit("update:modelValue", source);
    await flushPromises();
    w.findAllComponents(ChatPicker)[1]?.vm.$emit("update:modelValue", { ...source, id: 3 });
    await flushPromises();
    const boxes = (): HTMLInputElement[] =>
      w.findAll('[role="group"] input[type="checkbox"]').map((b) => b.element as HTMLInputElement);
    const start = (): HTMLButtonElement => w.find('button[type="submit"]').element as HTMLButtonElement;
    const button = (key: string): ReturnType<typeof w.find> =>
      w.findAll("button").find((b) => b.text() === key) ?? w.find("#none");
    expect(boxes().slice(0, 2).every((b) => b.checked)).toBe(true);
    expect(start().disabled).toBe(false);
    expect(w.find("#since").classes()).toContain("empty");
    expect((w.find("#since").element as HTMLInputElement).value).toBe("");
    await button("transfer.kinds_none").trigger("click");
    await flushPromises();
    expect(start().disabled).toBe(true);
    expect(w.text()).toContain("transfer.kinds_pick");
    await button("transfer.kinds_all").trigger("click");
    await flushPromises();
    expect(boxes().some((b) => b.checked)).toBe(true);
    expect(start().disabled).toBe(false);
    expect(JSON.parse(localStorage.getItem("tgferry.ticked") ?? "[]").length).toBeGreaterThan(0);
    await button("transfer.kinds_none").trigger("click");
    await flushPromises();
    expect(boxes().some((b) => b.checked)).toBe(false);
    expect(start().disabled).toBe(true);
    w.unmount();
  });

  it("restores the last ticked types when a chat is picked", async () => {
    localStorage.setItem("tgferry.ticked", JSON.stringify(["photo"]));
    transferStatus.mockResolvedValue({ ...running, state: "idle" });
    preview.mockResolvedValue(counts);
    const w = mount(TransferScreen, { attachTo: document.body });
    await flushPromises();
    w.findAllComponents(ChatPicker)[0]?.vm.$emit("update:modelValue", source);
    await flushPromises();
    w.findAllComponents(ChatPicker)[1]?.vm.$emit("update:modelValue", { ...source, id: 3 });
    await flushPromises();
    expect(preview).toHaveBeenLastCalledWith(source.id, ["photo"], expect.anything(), expect.anything(), 3);
    localStorage.clear();
    w.unmount();
  });

  it("a failed preview refresh drops the old counts and selection but keeps the checkbox and its focus", async () => {
    transferStatus.mockResolvedValue({ ...running, state: "idle" });
    // The first pick of the source and the pick of the destination each ask the counts.
    preview.mockResolvedValueOnce(counts);
    preview.mockResolvedValueOnce(counts);
    preview.mockRejectedValueOnce(busy);
    preview.mockResolvedValueOnce(counts);
    const w = mount(TransferScreen, { attachTo: document.body });
    await flushPromises();
    w.findAllComponents(ChatPicker)[0]?.vm.$emit("update:modelValue", source);
    await flushPromises();
    w.findAllComponents(ChatPicker)[1]?.vm.$emit("update:modelValue", { ...source, id: 3 });
    await flushPromises();
    const group = (): ReturnType<typeof w.find> => w.find('[role="group"]');
    expect(group().text()).toContain("content.photo: 2");
    expect(w.text()).toContain("transfer.selected");
    const box = group().find('input[type="checkbox"]');
    (box.element as HTMLInputElement).focus();
    await box.setValue(false);
    await flushPromises();
    // The refresh failed: the error shows, the counts and "N selected" of before are gone, the checkbox stays.
    expect(w.find('[role="alert"]').text()).toContain("error.busy");
    expect(group().text()).toContain("content.photo");
    expect(group().text()).not.toContain("content.photo: 2");
    expect(w.text()).not.toContain("transfer.selected");
    expect(document.activeElement).toBe(box.element);
    // The next answer brings them back.
    await box.setValue(true);
    await flushPromises();
    expect(group().text()).toContain("content.photo: 2");
    expect(w.text()).toContain("transfer.selected");
    w.unmount();
  });

  it("a repeated poll error keeps one box and never moves focus; a failed Pause does", async () => {
    transferStatus.mockResolvedValueOnce(running);
    transferStatus.mockRejectedValue(busy);
    transferPause.mockRejectedValue({ code: "internal", message: "pause failed" });
    const w = mount(TransferScreen, { attachTo: document.body });
    await flushPromises();
    vi.advanceTimersByTime(500);
    await flushPromises();
    const box = w.find('[role="alert"]').element;
    const field = typingField();
    for (let i = 0; i < 3; i += 1) {
      vi.advanceTimersByTime(500);
      await flushPromises();
    }
    expect(transferStatus.mock.calls.length).toBeGreaterThanOrEqual(4);
    expect(w.find('[role="alert"]').element).toBe(box);
    expect(document.activeElement).toBe(field);
    const pause = w.findAll(".actions button").find((b) => b.text().includes("transfer.pause"));
    await pause?.trigger("click");
    await flushPromises();
    const alert = w.find('[role="alert"]');
    expect(alert.text()).toContain("error.internal");
    expect(document.activeElement).toBe(alert.element);
    // Later polls fail with their own error, but the user's error stays and keeps the focus.
    vi.advanceTimersByTime(500);
    await flushPromises();
    expect(w.find('[role="alert"]').text()).toContain("error.internal");
    w.unmount();
  });
});

describe("TransferScreen progress and remembered chats", () => {
  afterEach(() => localStorage.clear());

  it("shows each type's done and total", async () => {
    transferStatus.mockResolvedValue({
      ...running,
      kinds: [{ kind: "photo", done: 3, total: 10 }],
    });
    const wrapper = mount(TransferScreen);
    await flushPromises();
    expect(wrapper.findAll("li").map((li) => li.text())).toContain("transfer.kind_progress");
    wrapper.unmount();
  });

  it("names the part of a page-by-page run", async () => {
    transferStatus.mockResolvedValue({ ...running, chunk: 12, chunks: 75 });
    const wrapper = mount(TransferScreen);
    await flushPromises();
    expect(wrapper.text()).toContain("transfer.chunk_of");
    wrapper.unmount();
  });

  it("says it is reading while the source is read", async () => {
    transferStatus.mockResolvedValue({ ...running, reading: 100 });
    const wrapper = mount(TransferScreen);
    await flushPromises();
    expect(wrapper.text()).toContain("transfer.phase.reading");
    wrapper.unmount();
  });

  it("selects the last source again when the recent list holds it", async () => {
    transferStatus.mockResolvedValue({ ...running, state: "idle" });
    localStorage.setItem("tgferry.last_from", "1");
    recent.chats = [source];
    const wrapper = mount(TransferScreen);
    await flushPromises();
    expect(wrapper.findAllComponents(ChatPicker)[0]?.props("modelValue")).toEqual(source);
    recent.chats = [];
    wrapper.unmount();
  });
});
