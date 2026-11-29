import { flushPromises, mount } from "@vue/test-utils";
import { describe, expect, it, vi } from "vitest";
import type { AccountStatus } from "../src/api/generated";

// The two secret fields of the login screen (api hash, 2FA password) are masked and have a show/hide button.
let state: AccountStatus["state"] = "logged_out";
vi.mock("../src/api/queries", () => ({
  account: () => Promise.resolve({ state } as AccountStatus),
  credentials: () => Promise.resolve({ configured: false, api_id: null }),
  settings: () => Promise.resolve({ stay_logged_in: true }),
  saveCredentials: vi.fn(),
  saveSettings: vi.fn(),
  loginCode: vi.fn(),
  loginPassword: vi.fn(),
  loginPhone: vi.fn(),
  logout: vi.fn(),
  toApiError: (e: unknown) => e,
}));
vi.mock("../src/i18n", () => ({ t: (key: string) => key, errorText: () => "" }));
const { default: LoginScreen } = await import("../src/features/LoginScreen.vue");

async function toggles(id: string, reveal: string): Promise<void> {
  const w = mount(LoginScreen);
  await flushPromises();
  const input = w.find(`#${id}`);
  const button = w.find(`button[aria-controls="${id}"]`);
  expect(input.attributes("type")).toBe("password");
  expect(button.attributes("aria-label")).toBe(reveal);
  await button.trigger("click");
  expect(input.attributes("type")).toBe("text");
  expect(button.attributes("aria-pressed")).toBe("true");
  expect(button.attributes("aria-label")).toBe("common.hide_password");
  await button.trigger("click");
  expect(input.attributes("type")).toBe("password");
  w.unmount();
}

describe("login secret fields", () => {
  it("the api hash is masked and revealed by its button", async () => {
    state = "logged_out";
    await toggles("api-hash", "common.show_password");
  });
  it("the 2FA password is masked and revealed by its button", async () => {
    state = "password_needed";
    await toggles("login-password", "common.show_password");
  });
});
