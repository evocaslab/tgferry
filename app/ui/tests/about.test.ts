import { flushPromises, mount } from "@vue/test-utils";
import { beforeEach, describe, expect, it, vi } from "vitest";

const info = {
  version: "0.2.11",
  commit: "abc1234",
  build_date: "2026-12-03",
  version_line: "0.2.11 (abc1234, 2026-12-03)",
  config: "/cfg/someone/tgferry",
  data: "/data/someone/tgferry",
  logs: "/logs/someone/tgferry",
  cache: "/cache/someone/tgferry",
  demo: false,
  real_client: true,
};
vi.mock("../src/api/queries", () => ({
  about: () => Promise.resolve(info),
  toApiError: (e: unknown) => e,
}));
vi.mock("../src/i18n", () => ({ t: (key: string) => key, errorText: () => "oops" }));
const { default: AboutScreen } = await import("../src/features/AboutScreen.vue");

const write = vi.fn<(text: string) => Promise<void>>();
beforeEach(() => {
  write.mockReset().mockResolvedValue();
  Object.defineProperty(navigator, "clipboard", { value: { writeText: write }, configurable: true });
});

describe("AboutScreen", () => {
  it("shows the version, the licence, the source and the not-affiliated line", async () => {
    const w = mount(AboutScreen);
    await flushPromises();
    expect(w.get("[data-testid=about-version]").text()).toContain(info.version);
    expect(w.get("[data-testid=licence]").text()).toBe("about.licence_value");
    expect(w.text()).toContain("https://github.com/evocaslab/tgferry");
    expect(w.get("[data-testid=disclaimer]").text()).toBe("about.disclaimer");
  });

  it("copies the bug-report details without any folder", async () => {
    const w = mount(AboutScreen);
    await flushPromises();
    const button = w.findAll("button").find((b) => b.text().includes("about.copy_all"));
    expect(button).toBeDefined();
    await button!.trigger("click");
    await flushPromises();
    const text = write.mock.calls[0]?.[0] ?? "";
    expect(text).toContain("version: 0.2.11");
    expect(text).toContain("commit: abc1234");
    expect(text).toContain("real client: yes");
    expect(text).not.toContain("someone");
  });
});
