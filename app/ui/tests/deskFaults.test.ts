import { flushPromises, mount } from "@vue/test-utils";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AccountStatus, DeleteInfo, SettingsInfo, TransferStatus } from "../src/api/generated";

// A stale delete panel across transfers, a double send of the phone number, and a "stay logged in" box that keeps a
// value that was never saved.
const idle = { state: "idle", total: 0, done: 0, kinds: [], reading: null, chunk: null, chunks: null } as unknown as TransferStatus;
const finished = { ...idle, state: "finished" } as TransferStatus;

const transferStatus = vi.fn<() => Promise<TransferStatus>>();
const deletePreview = vi.fn<() => Promise<DeleteInfo>>();
const loginPhone = vi.fn<(phone: string) => Promise<AccountStatus>>();
const saveSettings = vi.fn<(stay: boolean) => Promise<SettingsInfo>>();
vi.mock("../src/api/queries", () => ({
  chatSearch: () => Promise.resolve({ chats: [], found_by: "recent", min_query: 2, every_dialog: false, starred_missing: false }),
  deletePreview: () => deletePreview(),
  deleteRun: vi.fn(),
  preview: vi.fn(),
  toApiError: (e: unknown) => ({ code: "files", message: String(e) }),
  transferPause: vi.fn(),
  transferReset: () => Promise.resolve(idle),
  transferResume: vi.fn(),
  transferStart: () => Promise.resolve(finished),
  transferStatus: () => transferStatus(),
  account: () => Promise.resolve({ state: "logged_out" } as AccountStatus),
  credentials: () => Promise.resolve({ configured: true, api_id: 1 }),
  settings: () => Promise.resolve({ stay_logged_in: true }),
  saveCredentials: vi.fn(),
  saveSettings: (stay: boolean) => saveSettings(stay),
  loginCode: vi.fn(),
  loginPassword: vi.fn(),
  loginPhone: (phone: string) => loginPhone(phone),
  logout: vi.fn(),
}));
vi.mock("../src/i18n", () => ({ t: (key: string) => key, errorText: () => "" }));

const { default: TransferScreen } = await import("../src/features/TransferScreen.vue");
const { default: LoginScreen } = await import("../src/features/LoginScreen.vue");

beforeEach(() => {
  transferStatus.mockReset();
  deletePreview.mockReset();
  loginPhone.mockReset();
  saveSettings.mockReset();
});

describe("desk faults", () => {
  it("the delete panel of one transfer is gone after a reset and the next finished transfer", async () => {
    transferStatus.mockResolvedValue(finished);
    deletePreview.mockResolvedValue({ title: "Family", count: 3 } as DeleteInfo);
    const w = mount(TransferScreen);
    await flushPromises();
    const button = (label: string) => w.findAll("button").find((b) => b.text() === label);
    await button("transfer.delete.check")?.trigger("click");
    await flushPromises();
    expect(w.text()).toContain("transfer.delete.count");
    await button("transfer.reset")?.trigger("click");
    await flushPromises();
    await w.find("form").trigger("submit");
    await flushPromises();
    expect(button("transfer.delete.check")).toBeDefined();
    expect(w.text()).not.toContain("transfer.delete.count");
    w.unmount();
  });

  it("the phone number is sent once while the call is out", async () => {
    let answer: (s: AccountStatus) => void = () => undefined;
    loginPhone.mockImplementation(() => new Promise((resolve) => (answer = resolve)));
    const w = mount(LoginScreen);
    await flushPromises();
    await w.find("#phone").setValue("+380501234567");
    const form = w.find("#phone").element.closest("form");
    form?.dispatchEvent(new Event("submit"));
    form?.dispatchEvent(new Event("submit"));
    await flushPromises();
    expect(loginPhone).toHaveBeenCalledTimes(1);
    answer({ state: "code_sent" });
    await flushPromises();
    w.unmount();
  });

  it("a stay-logged-in choice that could not be saved goes back", async () => {
    saveSettings.mockRejectedValue(new Error("config not writable"));
    const w = mount(LoginScreen);
    await flushPromises();
    const box = w.find<HTMLInputElement>('input[type="checkbox"]');
    expect(box.element.checked).toBe(true);
    await box.setValue(false);
    await flushPromises();
    expect(saveSettings).toHaveBeenCalledWith(false);
    expect(box.element.checked).toBe(true);
    w.unmount();
  });
});
