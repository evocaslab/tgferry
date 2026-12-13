import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ApiError, TransferStatus } from "../src/api/generated";

vi.mock("../src/i18n", () => ({ t: (key: string) => key, errorText: () => "oops" }));
vi.mock("../src/api/queries", () => ({
  about: () => Promise.resolve({ version: "0.1.0", commit: "abc1234", build_date: "2026-11-21" }),
}));
const { default: CopyButton } = await import("../src/features/CopyButton.vue");
const { default: ErrorBox } = await import("../src/features/ErrorBox.vue");
const { buildErrorDetails, buildReport, scrub } = await import("../src/copyDetails");

const write = vi.fn<(text: string) => Promise<void>>();

beforeEach(() => {
  write.mockReset().mockResolvedValue();
  Object.defineProperty(navigator, "clipboard", { value: { writeText: write }, configurable: true });
});
afterEach(() => vi.useRealTimers());

describe("CopyButton", () => {
  it("copies the text, confirms for 1.5 s and announces it", async () => {
    vi.useFakeTimers();
    const w = mount(CopyButton, { props: { text: "-1001234", what: "chat id" } });
    expect(w.find("button").text()).toContain("copy.label");
    expect(w.find("button").text()).toContain("chat id");
    await w.get("button").trigger("click");
    await flushPromises();
    expect(write).toHaveBeenCalledWith("-1001234");
    expect(w.get("button").text()).toContain("common.copied");
    const live = w.get("[aria-live='polite']");
    expect(live.attributes("role")).toBe("status");
    expect(live.text()).toBe("common.copied");
    vi.advanceTimersByTime(1499);
    await flushPromises();
    expect(w.get("button").text()).toContain("common.copied");
    vi.advanceTimersByTime(2);
    await flushPromises();
    expect(w.get("button").text()).toContain("copy.label");
    expect(live.text()).toBe("");
    w.unmount();
  });

  it("is a real button, so Enter and Space work by default", () => {
    const w = mount(CopyButton, { props: { text: "x" } });
    expect(w.get("button").attributes("type")).toBe("button");
    w.unmount();
  });

  it("takes a function and awaits it", async () => {
    const w = mount(CopyButton, { props: { text: () => Promise.resolve("later") } });
    await w.get("button").trigger("click");
    await flushPromises();
    expect(write).toHaveBeenCalledWith("later");
    w.unmount();
  });

  it("falls back to execCommand when the clipboard API refuses", async () => {
    write.mockRejectedValue(new Error("denied"));
    const exec = vi.fn(() => true);
    Object.defineProperty(document, "execCommand", { value: exec, configurable: true });
    const w = mount(CopyButton, { props: { text: "fallback" } });
    await w.get("button").trigger("click");
    await flushPromises();
    expect(exec).toHaveBeenCalledWith("copy");
    expect(w.get("button").text()).toContain("common.copied");
    w.unmount();
  });

  it("says so when nothing could be copied", async () => {
    write.mockRejectedValue(new Error("denied"));
    Object.defineProperty(document, "execCommand", { value: () => false, configurable: true });
    const w = mount(CopyButton, { props: { text: "nope" } });
    await w.get("button").trigger("click");
    await flushPromises();
    expect(w.get("[aria-live='polite']").text()).toBe("copy.failed");
    expect(w.get("button").text()).not.toContain("common.copied");
    w.unmount();
  });
});

describe("error details", () => {
  const build = { version: "0.1.0", commit: "abc1234", build_date: "2026-11-21" };

  it("holds the error, the version and the commit", () => {
    const text = buildErrorDetails({ code: "telegram", message: "FLOOD_WAIT_30" }, build);
    expect(text).toBe(
      "error: telegram\nmessage: FLOOD_WAIT_30\nversion: 0.1.0\ncommit: abc1234\nbuild date: 2026-11-21",
    );
  });

  it("never carries a secret-looking field: only code and message are read", () => {
    const hostile = {
      code: "internal",
      message: "boom",
      phone: "+380501234567",
      api_id: 1234567,
      api_hash: "abababababababababababababababab",
      password: "hunter2",
      session: "AQAAAA-session-bytes",
    } as unknown as ApiError;
    const text = buildErrorDetails(hostile, build);
    for (const secret of ["380501234567", "1234567", "abababababababab", "hunter2", "AQAAAA"]) {
      expect(text).not.toContain(secret);
    }
  });

  it("scrubs a phone number, an api hash and named secrets out of the message text", () => {
    const text = buildErrorDetails(
      {
        code: "telegram",
        message:
          "phone +380 50 123 45 67 api_hash=abababababababababababababababab password: hunter2 and 0501234567 (050) 123-45-67 chat -1001234567890",
      },
      build,
    );
    expect(text).not.toMatch(/380 50 123|abababababababab|hunter2|123-45-67/);
    expect(text).toContain("-1001234567890");
  });

  it("scrub leaves ordinary text alone", () => {
    expect(scrub("Sent 12 of 40 messages in 3.5 s")).toBe("Sent 12 of 40 messages in 3.5 s");
  });

  it("builds the report from the status", () => {
    const status = {
      state: "finished",
      total: 10,
      done: 9,
      forwarded: 4,
      reuploaded: 5,
      failed: 1,
      skipped_repeated: 2,
      skipped_expired: 0,
      skipped_present: 3,
      already_done: 0,
      message: "call me on +380501234567",
    } as unknown as TransferStatus;
    const text = buildReport(status, (k, ...a) => [k, ...a].join(" "), build);
    expect(text).toContain("transfer.state.finished");
    expect(text).toContain("transfer.progress 9 10");
    expect(text).toContain("transfer.skipped_repeated 2");
    expect(text).toContain("transfer.skipped_present 3");
    expect(text).not.toContain("transfer.skipped_expired");
    expect(text).toContain("0.1.0 (abc1234)");
    expect(text).not.toContain("380501234567");
  });
});

describe("ErrorBox", () => {
  it("copies the details with the version and commit", async () => {
    const w = mount(ErrorBox, { props: { error: { code: "files", message: "disk full" } } });
    await w.get("button").trigger("click");
    await flushPromises();
    expect(write).toHaveBeenCalledWith(expect.stringContaining("commit: abc1234"));
    expect(write).toHaveBeenCalledWith(expect.stringContaining("message: disk full"));
    w.unmount();
  });
});
