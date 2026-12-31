import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

describe("transport", () => {
  beforeEach(() => invoke.mockReset());

  it("calls the single `call` command with the name and arguments", async () => {
    invoke.mockResolvedValue({ entries: { a: "b" } });
    const { texts } = await import("../src/api/queries");
    expect(await texts("ua")).toEqual({ a: "b" });
    expect(invoke).toHaveBeenCalledWith("call", { name: "texts", args: { lang: "ua" } });
  });

  it("passes null for a command without arguments", async () => {
    invoke.mockResolvedValue({});
    const { account } = await import("../src/api/queries");
    await account();
    expect(invoke).toHaveBeenCalledWith("call", { name: "account", args: null });
  });

  it("turns the limit fields into request fields: dates as typed, messages as a count, megabytes as bytes", async () => {
    const { limitFields } = await import("../src/api/queries");
    expect(limitFields({ since: "", until: "" })).toEqual({});
    expect(limitFields({ since: "2024-01-01", until: "2024-01-31", maxMessages: "5", maxMegabytes: "2" })).toEqual({
      since: "2024-01-01",
      until: "2024-01-31",
      max_messages: 5,
      max_bytes: 2 * 1024 * 1024,
    });
    expect(limitFields({ since: "", until: "", maxMegabytes: "0.5" })).toEqual({ max_bytes: 512 * 1024 });
    // Empty, zero, negative and text mean no limit; a fraction of a message rounds down but never to zero.
    for (const bad of ["", " ", "0", "-3", "many"]) {
      expect(limitFields({ since: "", until: "", maxMessages: bad, maxMegabytes: bad })).toEqual({});
    }
    expect(limitFields({ since: "", until: "", maxMessages: "2.7" })).toEqual({ max_messages: 2 });
    expect(limitFields({ since: "", until: "", maxMessages: "0.4" })).toEqual({ max_messages: 1 });
    expect(limitFields({ since: "", until: "", maxMessages: "99999999999" })).toEqual({ max_messages: 4_294_967_295 });
  });

  it("turns the paging fields into request fields and leaves empty ones out", async () => {
    invoke.mockResolvedValue({});
    const { pagingFields, transferStart } = await import("../src/api/queries");
    expect(pagingFields({ since: "", until: "" })).toEqual({});
    expect(pagingFields({ since: "", until: "", pageSize: "50", search: " invoice ", restart: true })).toEqual({
      page_size: 50,
      search: "invoice",
      restart: true,
    });
    await transferStart(1, 2, ["text"], false, { since: "", until: "", search: " invoice ", maxMessages: "5" });
    expect(invoke).toHaveBeenLastCalledWith("call", {
      name: "transfer_start",
      args: { from: 1, to: 2, kinds: ["text"], copy_without_label: false, search: "invoice" },
    });
    for (const bad of ["", "0", "-1", "many"]) {
      expect(pagingFields({ since: "", until: "", pageSize: bad, search: " ", restart: false })).toEqual({});
    }
  });

  it("turns the big-chat fields into request fields and drops the caps when they are set", async () => {
    invoke.mockResolvedValue({});
    const { pagedFields, transferStart } = await import("../src/api/queries");
    expect(pagedFields({})).toEqual({});
    expect(pagedFields({ pageSize: " ", search: "  ", restart: true })).toEqual({});
    expect(pagedFields({ pageSize: "200.9", search: " sale ", restart: true })).toEqual({
      page_size: 200,
      search: "sale",
      restart: true,
    });
    await transferStart(1, 2, ["text"], false, { since: "2024-01-01", until: "", maxMessages: "5" }, { pageSize: "50" });
    expect(invoke).toHaveBeenLastCalledWith("call", {
      name: "transfer_start",
      args: { from: 1, to: 2, kinds: ["text"], copy_without_label: false, since: "2024-01-01", page_size: 50 },
    });
    await transferStart(1, 2, ["text"], false, { since: "", until: "", maxMessages: "5" });
    expect(invoke).toHaveBeenLastCalledWith("call", {
      name: "transfer_start",
      args: { from: 1, to: 2, kinds: ["text"], copy_without_label: false, max_messages: 5 },
    });
  });

  it("sends the list and the report commands with the same limit fields", async () => {
    invoke.mockResolvedValue({});
    const { planList, reportSave } = await import("../src/api/queries");
    await planList(1, ["photo"], true, { since: "", until: "", maxMessages: "3" });
    expect(invoke).toHaveBeenLastCalledWith("call", {
      name: "plan_list",
      args: { from: 1, kinds: ["photo"], copy_without_label: true, max_messages: 3 },
    });
    await planList(1, ["photo"], true, { since: "", until: "" }, 5);
    expect(invoke).toHaveBeenLastCalledWith("call", {
      name: "plan_list",
      args: { from: 1, kinds: ["photo"], copy_without_label: true, to: 5 },
    });
    await reportSave("r.json");
    expect(invoke).toHaveBeenLastCalledWith("call", { name: "report_save", args: { file_name: "r.json" } });
  });

  it("keeps the backend's error and wraps anything else as internal", async () => {
    const { toApiError } = await import("../src/api/transport");
    expect(toApiError({ code: "not_logged_in", message: "Old account" })).toEqual({
      code: "not_logged_in",
      message: "Old account",
    });
    expect(toApiError(new Error("boom"))).toEqual({ code: "internal", message: "Error: boom" });
    expect(toApiError("text")).toEqual({ code: "internal", message: "text" });
  });
});
