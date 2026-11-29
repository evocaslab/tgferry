import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";
import { installBackend, SCREENS, type Theme } from "./backend";

// HQ practices/accessibility.md "The gate checks it": axe over every screen, phone and desktop width, both themes,
// against the mocked backend (e2e/backend.ts). Every violation fails, whatever its impact; incomplete results are
// counted and printed, not failed. A canary proves the scan can fail.

const TAGS = ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"];
const THEMES: Theme[] = ["light", "dark"];
const WIDTHS = [
  { name: "phone", width: 390, height: 844 },
  { name: "desktop", width: 1280, height: 800 },
];

/** Every violation as a `rule (impact): target` line. */
async function violations(page: Page): Promise<string[]> {
  const result = await new AxeBuilder({ page }).withTags(TAGS).analyze();
  if (result.incomplete.length > 0) {
    console.log(`incomplete: ${result.incomplete.map((v) => v.id).join(", ")}`);
  }
  return result.violations.flatMap((v) => v.nodes.map((n) => `${v.id} (${v.impact ?? "unknown"}): ${n.target.join(" ")}`));
}

for (const theme of THEMES) {
  for (const size of WIDTHS) {
    test.describe(`axe, ${size.name}, ${theme}`, () => {
      test.use({ viewport: { width: size.width, height: size.height }, colorScheme: theme });
      for (const screen of SCREENS) {
        test(`${screen.name} has no violations`, async ({ page }) => {
          await installBackend(page, { login: screen.login });
          await page.goto("/");
          await screen.open(page);
          expect(await violations(page)).toEqual([]);
          // Reflow (1.4.10): no sideways scroll at 390 px.
          expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
        });
      }
    });
  }
}

// The check must be able to fail: an icon-only button without a name is a critical `button-name` violation.
test("catches a button without a name", async ({ page }) => {
  await installBackend(page);
  await page.goto("/");
  await page.locator("article.guide").waitFor();
  await page.evaluate(() => {
    const button = document.createElement("button");
    button.innerHTML = '<svg width="24" height="24"></svg>';
    document.querySelector("main")?.appendChild(button);
  });
  expect((await violations(page)).some((line) => line.startsWith("button-name"))).toBe(true);
});
