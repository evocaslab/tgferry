import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { PreviewWait } from "../src/api/generated";

const previewWait = vi.fn<() => Promise<PreviewWait>>();
const previewCancel = vi.fn<() => Promise<PreviewWait>>();
vi.mock("../src/api/queries", () => ({
  previewWait: () => previewWait(),
  previewCancel: () => previewCancel(),
}));
vi.mock("../src/i18n", () => ({ t: (key: string) => key }));

const { default: ReadWait } = await import("../src/features/ReadWait.vue");

const read = (over: Partial<PreviewWait> = {}): PreviewWait => ({
  resume_at_ms: null,
  listed: null,
  destination: null,
  ...over,
});

describe("ReadWait", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    previewWait.mockReset();
    previewCancel.mockReset();
    previewWait.mockResolvedValue(read({ resume_at_ms: Date.now() + 60_000 }));
    previewCancel.mockResolvedValue(read());
  });
  afterEach(() => vi.useRealTimers());

  it("asks nothing while no read is out", async () => {
    const w = mount(ReadWait, { props: { active: false } });
    await vi.advanceTimersByTimeAsync(2000);
    expect(previewWait).not.toHaveBeenCalled();
    expect(w.find("[role=timer]").exists()).toBe(false);
    w.unmount();
  });

  it("counts down Telegram's wait, stops it on request and goes away with the read", async () => {
    const w = mount(ReadWait, { props: { active: true } });
    await vi.advanceTimersByTimeAsync(500);
    expect(w.get("[role=timer]").text()).toContain("transfer.countdown");
    previewWait.mockResolvedValue(read());
    await w.get("button").trigger("click");
    await flushPromises();
    expect(previewCancel).toHaveBeenCalledOnce();
    expect(w.find("[role=timer]").exists()).toBe(false);
    previewWait.mockClear();
    await w.setProps({ active: false });
    await vi.advanceTimersByTimeAsync(2000);
    expect(previewWait).not.toHaveBeenCalled();
    w.unmount();
  });

  it("shows how far a long read is and stops it on request", async () => {
    const w = mount(ReadWait, { props: { active: true } });
    for (const [over, key] of [
      [{ listed: 40 }, "transfer.listing_chats"],
      [{ destination: 200 }, "transfer.reading_destination"],
    ] as const) {
      previewWait.mockResolvedValue(read(over));
      await vi.advanceTimersByTimeAsync(500);
      expect(w.get("[role=timer]").text()).toContain(key);
      expect(w.get("button").text()).toBe("transfer.read_stop");
    }
    await w.get("button").trigger("click");
    await flushPromises();
    expect(previewCancel).toHaveBeenCalledOnce();
    expect(w.find("[role=timer]").exists()).toBe(false);
    w.unmount();
  });
});
