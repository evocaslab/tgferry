import { flushPromises, mount } from "@vue/test-utils";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ApiError } from "../src/api/generated";

vi.mock("../src/api/queries", () => ({
  about: () => Promise.resolve({ version: "0.1.0", commit: "abc1234", build_date: "2026-11-21" }),
  account: vi.fn(),
  credentials: () => Promise.resolve({ configured: true, api_id: 1 }),
  loginCode: vi.fn(),
  loginPassword: vi.fn(),
  loginPhone: vi.fn(),
  logout: vi.fn(),
  saveCredentials: vi.fn(),
  saveSettings: vi.fn(),
  settings: () => Promise.resolve({ stay_logged_in: true }),
  toApiError: (e: unknown): ApiError =>
    typeof e === "object" && e !== null && "code" in e && "message" in e
      ? (e as ApiError)
      : { code: "internal", message: String(e) },
}));
vi.mock("../src/i18n", () => ({
  t: (key: string, ...args: (string | number)[]) => (args.length ? `${key}(${args.join(",")})` : key),
  errorText: (e: ApiError) => `error.${e.code}`,
}));

const queries = await import("../src/api/queries");
const account = vi.mocked(queries.account);
const logout = vi.mocked(queries.logout);
const { default: LoginScreen } = await import("../src/features/LoginScreen.vue");

beforeEach(() => {
  account.mockReset();
  logout.mockReset();
});

describe("LoginScreen logout errors", () => {
  it("shows that Telegram was not told when local logout still succeeded", async () => {
    account.mockResolvedValueOnce({ state: "logged_in" }).mockResolvedValueOnce({ state: "logged_out" });
    logout.mockRejectedValueOnce({
      code: "telegram",
      message: "logged out on this computer, but Telegram was not told (offline); end this device in Telegram, Settings, Devices",
    });
    const w = mount(LoginScreen, { attachTo: document.body });
    await flushPromises();
    const button = w.findAll("button").find((b) => b.text() === "login.logout");
    expect(button).toBeDefined();
    await button?.trigger("click");
    await flushPromises();
    const alert = w.get("[role='alert']");
    expect(alert.text()).toContain("login.logout.local_only");
    expect(alert.text()).toContain("offline");
    expect(w.text()).toContain("login.state.logged_out");
    expect(w.findAll("button").some((b) => b.text() === "login.logout")).toBe(false);
    w.unmount();
  });

  it("keeps the regular busy error when a running transfer refuses logout", async () => {
    account.mockResolvedValue({ state: "logged_in" });
    logout.mockRejectedValueOnce({
      code: "busy",
      message: "a transfer is running; stop it first",
    });
    const w = mount(LoginScreen, { attachTo: document.body });
    await flushPromises();
    const button = w.findAll("button").find((b) => b.text() === "login.logout");
    await button?.trigger("click");
    await flushPromises();
    const alert = w.get("[role='alert']");
    expect(alert.text()).toContain("error.busy");
    expect(alert.text()).not.toContain("login.logout.local_only");
    expect(w.text()).toContain("login.state.logged_in");
    w.unmount();
  });
});
