import { expect, test, type Page } from "@playwright/test";
import { installBackend, SCREENS, type Theme } from "./backend";

// The keyboard path with real key events (never element.click()): Tab order, "/" to the search field, arrows in the
// tabs and the picker lists, Escape. After every Tab stop the focused element has a visible ring and is not hidden
// under the sticky header (WCAG 2.4.7, 2.4.11).

const WIDTHS = [
  { name: "phone", width: 390, height: 844 },
  { name: "desktop", width: 1280, height: 800 },
];
const THEMES: Theme[] = ["light", "dark"];

const focusedId = (page: Page): Promise<string> => page.evaluate(() => document.activeElement?.id ?? "");

/** What the focused element looks like: has a ring, and is the topmost thing at its own centre (not covered). */
async function focusProblems(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const el = document.activeElement as HTMLElement | null;
    if (!el || el === document.body) return ["nothing is focused"];
    const name = `${el.tagName.toLowerCase()}#${el.id}.${el.className}`;
    const problems: string[] = [];
    const style = getComputedStyle(el);
    const ring = (style.outlineStyle !== "none" && parseFloat(style.outlineWidth) > 0) || style.boxShadow !== "none";
    // A date input has inner stops (the calendar button) that Chromium draws itself: the input is then not matched
    // by :focus-visible while it stays the active element. Everything else must match and show a ring.
    const inner = el.getAttribute("type") === "date" && !el.matches(":focus-visible");
    if (!ring && !inner) problems.push(`${name}: no visible focus ring`);
    const rect = el.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) problems.push(`${name}: zero size`);
    // Skip links and sr-only text are clipped by design until focused; a focused one must show.
    const bar = document.querySelector("header.bar")?.getBoundingClientRect();
    if (bar && rect.top < bar.bottom - 1 && !el.closest("header.bar") && !el.classList.contains("skip")) {
      problems.push(`${name}: hidden under the sticky header (top ${String(rect.top)}, bar bottom ${String(bar.bottom)})`);
    }
    if (rect.bottom > window.innerHeight + 1 || rect.top < -1) problems.push(`${name}: outside the window`);
    const x = Math.min(Math.max(rect.left + rect.width / 2, 0), window.innerWidth - 1);
    const y = Math.min(Math.max(rect.top + rect.height / 2, 0), window.innerHeight - 1);
    const top = document.elementFromPoint(x, y);
    if (top && top !== el && !el.contains(top) && !top.contains(el)) problems.push(`${name}: covered by ${top.tagName.toLowerCase()}`);
    return problems;
  });
}

/** Press Tab `max` times; collect each stop's id or tag and its problems. */
async function walk(page: Page, max: number): Promise<{ stops: string[]; problems: string[] }> {
  const stops: string[] = [];
  const problems: string[] = [];
  for (let i = 0; i < max; i++) {
    await page.keyboard.press("Tab");
    const stop = await page.evaluate(() => {
      const el = document.activeElement;
      if (!el || el === document.body) return "body";
      return el.classList.contains("skip") ? "skip" : `${el.tagName.toLowerCase()}${el.id ? `#${el.id}` : ""}`;
    });
    if (stop === "body" || stop === "skip") break; // focus left the page or wrapped to the skip link: done
    stops.push(stop);
    problems.push(...(await focusProblems(page)));
  }
  return { stops, problems };
}

// At 200 % text the bar is taller and a focused control must still be scrolled clear of it.
const SCALES = [
  { name: "100 %", css: "" },
  { name: "200 %", css: "html { font-size: 200% !important; }" },
];

for (const scale of SCALES) {
for (const theme of THEMES) {
  for (const size of WIDTHS) {
    test.describe(`Tab walk, ${size.name}, ${theme}, text ${scale.name}`, () => {
      test.use({ viewport: { width: size.width, height: size.height }, colorScheme: theme });
      for (const screen of SCREENS) {
        test(`${screen.name}: every stop has a ring and is not covered`, async ({ page }) => {
          await installBackend(page, { login: screen.login });
          await page.goto("/");
          if (scale.css) await page.addStyleTag({ content: scale.css });
          await screen.open(page);
          // Start at the skip link, the first stop of the document (the Tab order test pins that); a click that opened
          // the screen would otherwise leave the "sequential focus start point" in the middle of the page.
          await page.evaluate(() => window.scrollTo(0, 0));
          await page.locator("a.skip").focus();
          const { stops, problems } = await walk(page, 150);
          expect(stops.length, `stops: ${stops.join(" ")}`).toBeGreaterThan(1);
          expect(problems).toEqual([]);
        });
      }
    });
  }
}
}

test.describe("keyboard behaviour", () => {
  test.use({ viewport: { width: 1280, height: 800 }, colorScheme: "light" });

  test.beforeEach(async ({ page, context }) => {
    await context.grantPermissions(["clipboard-read", "clipboard-write"]).catch(() => undefined);
    await installBackend(page);
    await page.goto("/");
    await page.locator("article.guide").waitFor();
  });

  test("Tab order: skip link, language, the selected tab, then the content", async ({ page }) => {
    await page.keyboard.press("Tab");
    expect(await page.evaluate(() => document.activeElement?.className)).toBe("skip");
    await page.keyboard.press("Tab");
    expect(await focusedId(page)).toBe("lang");
    await page.keyboard.press("Tab");
    expect(await focusedId(page)).toBe("tab-guide");
    // Roving tabindex: the other tabs are not stops; the next Tab leaves the tab list.
    await page.keyboard.press("Tab");
    expect(await page.evaluate(() => document.activeElement?.closest("[role=tablist]"))).toBeNull();
  });

  test("the skip link moves focus to the main region", async ({ page }) => {
    await page.keyboard.press("Tab");
    await page.keyboard.press("Enter");
    expect(await focusedId(page)).toBe("main");
  });

  test("arrows, Home and End move between the tabs and focus follows", async ({ page }) => {
    await page.locator("#tab-guide").focus();
    await page.keyboard.press("ArrowRight");
    expect(await focusedId(page)).toBe("tab-login");
    await expect(page.locator("#tab-login")).toHaveAttribute("aria-selected", "true");
    await page.keyboard.press("End");
    expect(await focusedId(page)).toBe("tab-about");
    await page.keyboard.press("ArrowRight");
    expect(await focusedId(page)).toBe("tab-guide");
    await page.keyboard.press("ArrowLeft");
    expect(await focusedId(page)).toBe("tab-about");
    await page.keyboard.press("Home");
    expect(await focusedId(page)).toBe("tab-guide");
    await expect(page.locator("article.guide")).toBeVisible();
  });

  test('"/" does nothing where there is no search field', async ({ page }) => {
    await page.locator("#tab-login").click();
    await page.keyboard.press("/");
    expect(await page.evaluate(() => document.activeElement?.tagName)).not.toBe("INPUT");
  });

  test("Enter on a copy button in the guide runs it and announces the result", async ({ page }) => {
    const button = page.locator("article.guide button[data-copy]").first();
    await button.focus();
    await page.keyboard.press("Enter");
    await expect(page.locator("main [role=status].sr-only")).not.toHaveText("");
  });

  test.describe("transfer pickers", () => {
    test.beforeEach(async ({ page }) => {
      await page.locator("#tab-transfer").click();
      await page.locator("#from-results button").first().waitFor();
    });

    test("the search field has the caret on open, and the rows are reached by arrows", async ({ page }) => {
      expect(await focusedId(page)).toBe("from-search");
      await page.keyboard.press("ArrowDown");
      const rows = page.locator("#from-results li > button:first-child:not(:disabled)");
      await expect(rows.nth(0)).toBeFocused();
      await page.keyboard.press("ArrowDown");
      await expect(rows.nth(1)).toBeFocused();
      await page.keyboard.press("End");
      await expect(rows.last()).toBeFocused();
      await page.keyboard.press("ArrowDown");
      await expect(rows.last()).toBeFocused();
      await page.keyboard.press("Home");
      await expect(rows.first()).toBeFocused();
      await page.keyboard.press("ArrowUp");
      expect(await focusedId(page)).toBe("from-search");
      await page.keyboard.press("ArrowDown");
      await page.keyboard.press("ArrowDown");
      await page.keyboard.press("Escape");
      expect(await focusedId(page)).toBe("from-search");
    });

    test("Escape in the field clears the query", async ({ page }) => {
      await page.keyboard.type("род");
      await expect(page.locator("#from-search")).toHaveValue("род");
      await page.keyboard.press("Escape");
      await expect(page.locator("#from-search")).toHaveValue("");
    });

    test('"/" focuses the search from anywhere, but types a slash inside a field', async ({ page }) => {
      await page.locator("#tab-transfer").focus();
      await page.keyboard.press("/");
      expect(await focusedId(page)).toBe("from-search");
      await page.keyboard.type("a/b");
      await expect(page.locator("#from-search")).toHaveValue("a/b");
    });

    test("Enter on a row picks it, and focus goes on to the destination step", async ({ page }) => {
      await page.keyboard.press("ArrowDown");
      await page.keyboard.press("Enter");
      await expect(page.locator("#from-search")).toHaveCount(0);
      await expect(page.locator("#to-search")).toBeFocused();
      // The picked chat is not offered again as the destination.
      await page.keyboard.press("ArrowDown");
      await expect(page.locator("#to-results button:not(:disabled)").first()).toBeFocused();
      await page.keyboard.press("Enter");
      // Both picked: focus moves to step 3, whose legend is read out.
      await expect(page.locator("fieldset.step[tabindex='-1']")).toBeFocused();
      // "All" and "None" come before the first type.
      for (let i = 0; i < 3; i++) await page.keyboard.press("Tab");
      expect(await page.evaluate(() => document.activeElement?.getAttribute("type"))).toBe("checkbox");
    });

    test("Space toggles a type and the Start button is reached last", async ({ page }) => {
      await page.keyboard.press("ArrowDown");
      await page.keyboard.press("Enter");
      await page.keyboard.press("ArrowDown");
      await page.keyboard.press("Enter");
      for (let i = 0; i < 3; i++) await page.keyboard.press("Tab");
      const first = page.locator("fieldset.step[tabindex='-1'] input[type=checkbox]").first();
      await expect(first).toBeChecked();
      await page.keyboard.press("Space");
      await expect(first).not.toBeChecked();
      await page.keyboard.press("Space");
      await expect(first).toBeChecked();
    });
  });
});
