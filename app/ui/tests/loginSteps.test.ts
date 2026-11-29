import { flushPromises, mount } from "@vue/test-utils";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AccountStatus } from "../src/api/generated";

// The login code and the 2FA password are separate fields: a step change or a retry never carries a typed secret
// into the next field (the bug: a failed 2FA password showed up in clear text in the code field).
let state: AccountStatus["state"] = "code_sent";
const loginCode = vi.fn<(secret: string) => Promise<AccountStatus>>();
const loginPassword = vi.fn<(secret: string) => Promise<AccountStatus>>();
vi.mock("../src/api/queries", () => ({
  account: () => Promise.resolve({ state } as AccountStatus),
  credentials: () => Promise.resolve({ configured: true, api_id: 1 }),
  settings: () => Promise.resolve({ stay_logged_in: true }),
  saveCredentials: vi.fn(),
  saveSettings: vi.fn(),
  loginCode: (s: string) => loginCode(s),
  loginPassword: (s: string) => loginPassword(s),
  loginPhone: vi.fn(),
  logout: vi.fn(),
  toApiError: (e: unknown) => ({ code: "telegram", message: String(e) }),
}));
vi.mock("../src/i18n", () => ({ t: (key: string) => key, errorText: () => "" }));
const { default: LoginScreen } = await import("../src/features/LoginScreen.vue");

const value = (el: { element: Element }): string => (el.element as HTMLInputElement).value;

/** Submit the form that holds the field, as Enter in it would, and wait for the answers. */
async function submit(field: { element: Element }): Promise<void> {
  field.element.closest("form")?.dispatchEvent(new Event("submit"));
  await flushPromises();
}

describe("login steps", () => {
  beforeEach(() => {
    state = "code_sent";
    loginCode.mockReset();
    loginPassword.mockReset();
  });

  it("each step has its own field with the right type and autocomplete", async () => {
    const w = mount(LoginScreen);
    await flushPromises();
    const codeField = w.find("#login-code");
    expect(codeField.attributes("autocomplete")).toBe("one-time-code");
    expect(codeField.attributes("inputmode")).toBe("numeric");
    expect(w.find("#login-password").exists()).toBe(false);

    loginCode.mockImplementationOnce(() => {
      state = "password_needed";
      return Promise.resolve({ state } as AccountStatus);
    });
    await codeField.setValue("12345");
    await submit(codeField);
    expect(loginCode).toHaveBeenCalledWith("12345");

    const passwordField = w.find("#login-password");
    expect(passwordField.attributes("type")).toBe("password");
    expect(passwordField.attributes("autocomplete")).toBe("current-password");
    expect(value(passwordField)).toBe("");
    expect(w.find("#login-code").exists()).toBe(false);
    w.unmount();
  });

  it("a failed password and a step back to the code leave every field empty", async () => {
    state = "password_needed";
    const w = mount(LoginScreen);
    await flushPromises();
    // Wrong password: Telegram refuses it and the server asks for the code again (a new login attempt).
    loginPassword.mockImplementationOnce(() => {
      state = "code_sent";
      return Promise.reject(new Error("PASSWORD_HASH_INVALID"));
    });
    await w.find("#login-password").setValue("hunter2-secret");
    await submit(w.find("#login-password"));
    expect(loginPassword).toHaveBeenCalledWith("hunter2-secret");

    const codeField = w.find("#login-code");
    expect(codeField.exists()).toBe(true);
    expect(value(codeField)).toBe("");
    expect(w.html()).not.toContain("hunter2-secret");

    // Back to the password step: its field starts empty and masked too.
    loginCode.mockImplementationOnce(() => {
      state = "password_needed";
      return Promise.resolve({ state } as AccountStatus);
    });
    await codeField.setValue("54321");
    await submit(codeField);
    const passwordField = w.find("#login-password");
    expect(value(passwordField)).toBe("");
    expect(passwordField.attributes("type")).toBe("password");
    w.unmount();
  });

  it("a failed password on the same step clears the field for the retry", async () => {
    state = "password_needed";
    const w = mount(LoginScreen);
    await flushPromises();
    loginPassword.mockRejectedValueOnce(new Error("PASSWORD_HASH_INVALID"));
    const field = w.find("#login-password");
    await field.setValue("wrong-one");
    await submit(field);
    expect(value(w.find("#login-password"))).toBe("");
    expect(w.find('[role="alert"]').exists()).toBe(true);
    w.unmount();
  });
});
