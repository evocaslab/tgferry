import { flushPromises, mount } from "@vue/test-utils";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ApiError, ChatOverview } from "../src/api/generated";

const chatOverview = vi.fn<(chat: number) => Promise<ChatOverview>>();
vi.mock("../src/api/queries", () => ({
  chatOverview: (chat: number) => chatOverview(chat),
  previewWait: () => Promise.resolve({ resume_at_ms: Date.now() + 60_000 }),
  previewCancel: () => Promise.resolve({ resume_at_ms: null }),
  toApiError: (e: unknown) => ({ ...(e as ApiError) }),
}));
vi.mock("../src/i18n", () => ({
  // Shows the key and its arguments, so the tests see which text and values were chosen.
  t: (key: string, ...args: unknown[]) =>
    args.length > 0 ? `${key}(${args.join(",")})` : key,
  errorText: (e: { code: string }) => `error.${e.code}`,
}));

const { default: ChatOverviewCard } =
  await import("../src/features/ChatOverviewCard.vue");

const message = (
  id: number,
  over: Partial<ChatOverview["recent"][number]> = {},
): ChatOverview["recent"][number] => ({
  id,
  date: 1_700_000_000 + id,
  kind: "text",
  sender: "Olena",
  text: `hello ${id}`,
  file_name: null,
  size: 0,
  ...over,
});

const overview: ChatOverview = {
  chat: 1,
  title: "Family",
  total: 100_000,
  kinds: [
    { kind: "text", count: 10_000 },
    { kind: "photo", count: 90_000 },
  ],
  exact: false,
  recent: [
    message(1),
    message(2),
    message(3, { kind: "document", text: null, file_name: "a.pdf" }),
    message(4),
    message(5, { kind: "photo", text: null }),
  ],
};

describe("ChatOverviewCard", () => {
  // A block body: a returned mock would be taken as a teardown and called.
  beforeEach(() => {
    chatOverview.mockReset();
  });

  it("counts down Telegram's wait while the card is read", async () => {
    vi.useFakeTimers();
    chatOverview.mockReturnValue(new Promise(() => undefined));
    const w = mount(ChatOverviewCard, { props: { chat: 1 } });
    await vi.advanceTimersByTimeAsync(500);
    expect(w.get("[role=timer]").text()).toContain("transfer.countdown");
    w.unmount();
    vi.useRealTimers();
  });

  it("shows the counts, 'about' when not exact, and the five newest messages in order", async () => {
    chatOverview.mockResolvedValue(overview);
    const w = mount(ChatOverviewCard, { props: { chat: 1 } });
    expect(w.find('[role="status"]').text()).toBe("common.loading");
    await flushPromises();
    expect(chatOverview).toHaveBeenCalledWith(1);
    expect(w.text()).toContain("overview.total_about(100000)");
    expect(w.findAll(".overview-kinds li").map((li) => li.text())).toEqual([
      "content.text: 10000",
      "content.photo: 90000",
    ]);
    const lines = w.findAll(".overview-recent li").map((li) => li.text());
    expect(lines).toHaveLength(5);
    expect(lines[0]).toContain("hello 1");
    expect(lines[2]).toContain("a.pdf");
    expect(lines[4]).toContain("overview.no_text");
    expect(lines[4]).toContain("Olena");
  });

  it("says exact counts plainly and an empty chat has its own line", async () => {
    chatOverview.mockResolvedValueOnce({ ...overview, exact: true, total: 12 });
    const w = mount(ChatOverviewCard, { props: { chat: 1 } });
    await flushPromises();
    expect(w.text()).toContain("overview.total(12)");
    chatOverview.mockResolvedValueOnce({
      ...overview,
      chat: 2,
      total: 0,
      kinds: [],
      recent: [],
    });
    await w.setProps({ chat: 2 });
    await flushPromises();
    expect(w.text()).toContain("overview.empty");
    expect(w.find(".overview-recent").exists()).toBe(false);
  });

  it("shows an error, and a late answer for the chat picked before is dropped", async () => {
    let answerOld: (o: ChatOverview) => void = () => undefined;
    chatOverview.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answerOld = resolve;
        }),
    );
    chatOverview.mockRejectedValueOnce({ code: "telegram", message: "boom" });
    const w = mount(ChatOverviewCard, { props: { chat: 1 } });
    await w.setProps({ chat: 2 });
    await flushPromises();
    expect(w.find('[role="alert"]').exists()).toBe(true);
    answerOld(overview);
    await flushPromises();
    expect(w.find('[role="alert"]').exists()).toBe(true);
    expect(w.text()).not.toContain("overview.total");
  });
});
