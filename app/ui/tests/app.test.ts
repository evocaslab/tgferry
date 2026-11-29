import { flushPromises, mount } from "@vue/test-utils";
import { describe, expect, it, vi } from "vitest";
import { h, ref, type FunctionalComponent } from "vue";

vi.mock("../src/api/queries", () => ({
  about: () => Promise.resolve({ demo: true, real_client: false, version_line: "0.1.0 (abc1234, 2026-11-21)" }),
  activity: () =>
    Promise.resolve({ events: [], next: 0, dropped: false, connection: "not_connected", wait_until_ms: null, login: "logged_out", current: null }),
}));
vi.mock("../src/i18n", () => ({
  lang: ref("ua"),
  setLang: vi.fn(),
  t: (key: string) => key,
}));

const { default: App } = await import("../src/App.vue");

/** A screen with a text field and a search field, like the transfer screen. */
const Fields: FunctionalComponent = () =>
  h("div", [h("input", { id: "name", type: "text" }), h("input", { id: "find", type: "search" })]);
const Empty: FunctionalComponent = () => h("div");

function app() {
  return mount(App, {
    attachTo: document.body,
    global: { stubs: { GuideScreen: Fields, LoginScreen: Empty, TransferScreen: Empty, AboutScreen: Empty } },
  });
}

function press(key: string): void {
  (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
}

describe("App footer", () => {
  it("shows the version line `0.1.0 (commit, build date)`", async () => {
    const w = app();
    await flushPromises();
    expect(w.get("[data-testid='footer-version']").text()).toContain("0.1.0 (abc1234, 2026-11-21)");
    w.unmount();
  });
});

describe("App keys", () => {
  it("/ focuses the search field, but types normally inside a field", async () => {
    const w = app();
    await flushPromises();
    press("/");
    expect(document.activeElement?.id).toBe("find");
    const name = document.getElementById("name") as HTMLInputElement;
    name.focus();
    press("/");
    expect(document.activeElement).toBe(name);
    w.unmount();
  });

  it("arrow keys, Home and End move the focus along the tabs in order", async () => {
    const w = app();
    await flushPromises();
    document.getElementById("tab-guide")?.focus();
    press("ArrowRight");
    await flushPromises();
    expect(document.activeElement?.id).toBe("tab-login");
    press("End");
    await flushPromises();
    expect(document.activeElement?.id).toBe("tab-about");
    press("ArrowRight");
    await flushPromises();
    expect(document.activeElement?.id).toBe("tab-guide");
    press("ArrowLeft");
    await flushPromises();
    expect(document.activeElement?.id).toBe("tab-about");
    w.unmount();
  });
});
