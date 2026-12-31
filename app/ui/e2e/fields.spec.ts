import { expect, test } from "@playwright/test";
import { installBackend, SCREENS, type Theme } from "./backend";

// Fields side by side (or stacked on a phone) are one width: a date field must not be narrower than its pair.
const THEMES: Theme[] = ["light", "dark"];
const what = SCREENS.find((s) => s.name === "transfer-3-what");

for (const theme of THEMES) {
  for (const width of [400, 1280]) {
    test(`paired fields have equal widths, ${String(width)} px, ${theme}`, async ({ page }) => {
      await page.setViewportSize({ width, height: 900 });
      await page.emulateMedia({ colorScheme: theme });
      await installBackend(page, { login: "logged_in", theme });
      await page.goto("/");
      await what?.open(page);
      for (const [first, second] of [
        ["#since", "#until"],
        ["#max-messages", "#max-megabytes"],
        ["#page-size", "#search-text"],
      ] as const) {
        const a = await page.locator(first).boundingBox();
        const b = await page.locator(second).boundingBox();
        expect(a?.width, `${first} and ${second}`).toBeCloseTo(b?.width ?? 0, 0);
      }
    });
  }
}
