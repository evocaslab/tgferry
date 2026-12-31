import { flushPromises, mount } from "@vue/test-utils";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  AccountStatus,
  ChatRow,
  ChatSearchResult,
  CredentialsInfo,
  DeleteInfo,
  PreviewInfo,
  TransferStatus,
} from "../src/api/generated";

// Start, Save (login keys) and Check (deletion): a spinner (aria-busy) while the call is out, and a second click or
// Enter sends nothing.
const recent: ChatSearchResult = { chats: [], found_by: "recent", min_query: 2, every_dialog: false, starred_missing: false };
const idle = { state: "idle", total: 0, done: 0, kinds: [], reading: null, chunk: null, chunks: null } as unknown as TransferStatus;
const finished = { ...idle, state: "finished" } as TransferStatus;
const counts = { title: "Family", mode: "forward", kinds: [], selected: 1, selected_bytes: 1, expired: 0, duplicates: 0 } as unknown as PreviewInfo;
const source = { id: 1, title: "Family", kind: "group", member: true } as unknown as ChatRow;

const transferStart = vi.fn<() => Promise<TransferStatus>>();
const transferStatus = vi.fn<() => Promise<TransferStatus>>();
const deletePreview = vi.fn<() => Promise<DeleteInfo>>();
const saveCredentials = vi.fn<() => Promise<CredentialsInfo>>();
vi.mock("../src/api/queries", () => ({
  chatSearch: () => Promise.resolve(recent),
  deletePreview: () => deletePreview(),
  deleteRun: vi.fn(),
  preview: () => Promise.resolve(counts),
  toApiError: (e: unknown) => e,
  transferPause: vi.fn(),
  transferReset: vi.fn(),
  transferResume: vi.fn(),
  transferStart: () => transferStart(),
  transferStatus: () => transferStatus(),
  account: () => Promise.resolve({ state: "logged_out" } as AccountStatus),
  credentials: () => Promise.resolve({ configured: false, api_id: null }),
  settings: () => Promise.resolve({ stay_logged_in: true }),
  saveCredentials: () => saveCredentials(),
  saveSettings: vi.fn(),
  loginCode: vi.fn(),
  loginPassword: vi.fn(),
  loginPhone: vi.fn(),
  logout: vi.fn(),
}));
vi.mock("../src/i18n", () => ({ t: (key: string) => key, errorText: () => "" }));

const { default: TransferScreen } = await import("../src/features/TransferScreen.vue");
const { default: LoginScreen } = await import("../src/features/LoginScreen.vue");
const { default: ChatPicker } = await import("../src/features/ChatPicker.vue");

describe("busy action buttons", () => {
  beforeEach(() => {
    transferStart.mockReset();
    transferStatus.mockReset();
    deletePreview.mockReset();
    saveCredentials.mockReset();
  });

  it("Start shows aria-busy and sends its call once while it is out", async () => {
    transferStatus.mockResolvedValue(idle);
    let answer: (s: TransferStatus) => void = () => undefined;
    transferStart.mockImplementation(() => new Promise((resolve) => (answer = resolve)));
    const w = mount(TransferScreen);
    await flushPromises();
    const pickers = w.findAllComponents(ChatPicker);
    pickers[0]?.vm.$emit("update:modelValue", source);
    await flushPromises();
    w.findAllComponents(ChatPicker)[1]?.vm.$emit("update:modelValue", { ...source, id: 2 });
    await flushPromises();
    const start = w.find('button[type="submit"]');
    expect(start.attributes("aria-busy")).toBe("false");
    await w.find("form").trigger("submit");
    await w.find("form").trigger("submit");
    expect(start.attributes("aria-busy")).toBe("true");
    expect(transferStart).toHaveBeenCalledTimes(1);
    answer({ ...idle, state: "running" } as TransferStatus);
    await flushPromises();
    expect(start.attributes("aria-busy")).toBe("false");
    w.unmount();
  });

  it("Check shows aria-busy and sends its call once while it is out", async () => {
    transferStatus.mockResolvedValue(finished);
    let answer: (d: DeleteInfo) => void = () => undefined;
    deletePreview.mockImplementation(() => new Promise((resolve) => (answer = resolve)));
    const w = mount(TransferScreen);
    await flushPromises();
    const check = w.findAll("button").find((b) => b.text() === "transfer.delete.check");
    expect(check).toBeDefined();
    await check?.trigger("click");
    await check?.trigger("click");
    expect(check?.attributes("aria-busy")).toBe("true");
    expect(deletePreview).toHaveBeenCalledTimes(1);
    answer({ title: "Family", count: 0 } as DeleteInfo);
    await flushPromises();
    expect(check?.attributes("aria-busy")).toBe("false");
    w.unmount();
  });

  it("Save (login keys) shows aria-busy and sends its call once while it is out", async () => {
    let answer: (c: CredentialsInfo) => void = () => undefined;
    saveCredentials.mockImplementation(() => new Promise((resolve) => (answer = resolve)));
    const w = mount(LoginScreen);
    await flushPromises();
    await w.find("#api-id").setValue("123");
    await w.find("#api-hash").setValue("abc");
    const save = w.find('form button[type="submit"]');
    expect(save.attributes("aria-busy")).toBe("false");
    await w.find("form").trigger("submit");
    await w.find("form").trigger("submit");
    expect(save.attributes("aria-busy")).toBe("true");
    expect(saveCredentials).toHaveBeenCalledTimes(1);
    answer({ configured: true, api_id: 123 });
    await flushPromises();
    expect(save.attributes("aria-busy")).toBe("false");
    w.unmount();
  });
});
