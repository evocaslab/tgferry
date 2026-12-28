import { expect, test, type Page } from "@playwright/test";
import { installBackend, SCREENS, type Theme } from "./backend";

// Every screen at the default text size and at 200 % (the root font size doubled, as a browser's text-size setting
// does), phone and desktop width, both themes. Each run writes screenshots to e2e-shots/<browser>/ (gitignored) and
// fails on what a screenshot would show as broken: sideways scroll, text cut off by overflow, controls drawn over each
// other, a sticky bar that takes most of the window. Look at the pictures too: no rule sees "ugly".

const WIDTHS = [
  { name: "phone", width: 375, height: 844 },
  { name: "desktop", width: 1280, height: 800 },
];
const THEMES: Theme[] = ["light", "dark"];
const SCALES = [
  { name: "100", css: "" },
  { name: "200", css: "html { font-size: 200% !important; }" },
];

/** What is broken at this size, as readable lines. */
async function layoutProblems(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const problems: string[] = [];
    const name = (el: Element): string => `${el.tagName.toLowerCase()}${el.id ? `#${el.id}` : ""}${typeof el.className === "string" && el.className ? `.${el.className.split(" ")[0] ?? ""}` : ""}`;
    const visible = (el: Element): boolean => {
      const r = el.getBoundingClientRect();
      const s = getComputedStyle(el);
      // `.ui-activity__sr` is the shared UI kit's visually hidden live region (the status bar's announcements).
      const hidden = el.closest(".sr-only, .skip, .ui-activity__sr");
      if (!(r.width > 0 && r.height > 0 && s.visibility !== "hidden" && !hidden)) return false;
      // A row scrolled out of its list's box is hidden by design (the list scrolls), not cut off.
      for (let p = el.parentElement; p; p = p.parentElement) {
        if (!["auto", "scroll"].includes(getComputedStyle(p).overflowY)) continue;
        const box = p.getBoundingClientRect();
        if (r.bottom > box.bottom + 1 || r.top < box.top - 1) return false;
      }
      return true;
    };
    if (document.documentElement.scrollWidth > window.innerWidth) {
      problems.push(`sideways scroll: page ${String(document.documentElement.scrollWidth)} px in a ${String(window.innerWidth)} px window`);
      // Name the cause: text can run past its box while every box fits (one long word, a control's own content).
      const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        const range = document.createRange();
        range.selectNodeContents(node);
        if (range.getBoundingClientRect().right > window.innerWidth + 1) problems.push(`text past the edge: ${(node.textContent ?? "").trim().slice(0, 40)}`);
      }
      for (const el of document.querySelectorAll("body *")) {
        const r = el.getBoundingClientRect();
        const right = r.left + el.scrollWidth;
        if (r.width > 0 && right > window.innerWidth + 1) problems.push(`${name(el)}: ends at ${String(Math.round(right))} px`);
      }
    }
    for (const el of document.querySelectorAll("body *")) {
      if (!visible(el)) continue;
      const s = getComputedStyle(el);
      const cuts = ["hidden", "clip"].includes(s.overflowX) || s.textOverflow === "ellipsis";
      if (cuts && el.scrollWidth > el.clientWidth + 1) problems.push(`${name(el)}: content cut off horizontally (${String(el.scrollWidth)} > ${String(el.clientWidth)})`);
      if (["hidden", "clip"].includes(s.overflowY) && el.scrollHeight > el.clientHeight + 1 && !el.closest("svg")) {
        problems.push(`${name(el)}: content cut off vertically (${String(el.scrollHeight)} > ${String(el.clientHeight)})`);
      }
      const r = el.getBoundingClientRect();
      if (r.right > window.innerWidth + 1 && !el.closest("pre")) problems.push(`${name(el)}: sticks out on the right (${String(Math.round(r.right))} > ${String(window.innerWidth)})`);
    }
    // A control squeezed to nothing by a long label beside it (it has a box, but no size).
    for (const el of document.querySelectorAll("button, input:not([type=hidden]), select, a[href]")) {
      if (el.getClientRects().length === 0 || el.closest(".sr-only") || el.closest(".skip")) continue;
      const r = el.getBoundingClientRect();
      if (r.width < 8 || r.height < 8) problems.push(`${name(el)}: collapsed to ${String(r.width)} x ${String(r.height)} px`);
    }
    // Controls drawn over each other (a 2 px tolerance for borders and rings).
    const controls = [...document.querySelectorAll("button, input, select, a[href], summary")].filter(visible);
    for (let i = 0; i < controls.length; i++) {
      for (let j = i + 1; j < controls.length; j++) {
        const a = controls[i]!;
        const b = controls[j]!;
        if (a.contains(b) || b.contains(a)) continue;
        const ra = a.getBoundingClientRect();
        const rb = b.getBoundingClientRect();
        const w = Math.min(ra.right, rb.right) - Math.max(ra.left, rb.left);
        const h = Math.min(ra.bottom, rb.bottom) - Math.max(ra.top, rb.top);
        if (w > 2 && h > 2) problems.push(`${name(a)} overlaps ${name(b)} (${String(Math.round(w))} x ${String(Math.round(h))} px)`);
      }
    }
    const header = document.querySelector("header.bar");
    const bar = header?.getBoundingClientRect();
    if (header && bar && getComputedStyle(header).position === "sticky" && bar.height > window.innerHeight * 0.45) {
      problems.push(`the sticky bar is ${String(Math.round(bar.height))} px of a ${String(window.innerHeight)} px window`);
    }
    return problems;
  });
}

for (const scale of SCALES) {
  for (const theme of THEMES) {
    for (const size of WIDTHS) {
      test.describe(`text ${scale.name} %, ${size.name}, ${theme}`, () => {
        test.use({ viewport: { width: size.width, height: size.height }, colorScheme: theme });
        for (const screen of SCREENS) {
          test(`${screen.name}: nothing cut off or overlapping`, async ({ page }, info) => {
            await installBackend(page, { login: screen.login });
            await page.goto("/");
            if (scale.css) await page.addStyleTag({ content: scale.css });
            await screen.open(page);
            // Opening a step scrolls it into view under the sticky bar; the picture and the overlap check start at the top.
            await page.evaluate(() => window.scrollTo(0, 0));
            await page.screenshot({
              path: `e2e-shots/${info.project.name}/${screen.name}-${size.name}-${theme}-${scale.name}.png`,
              fullPage: true,
            });
            expect(await layoutProblems(page)).toEqual([]);
          });
        }
      });
    }
  }
}

// The 200 % run only means something if the text follows the root size, as a browser's text-size setting makes it
// (WCAG 1.4.4): a body font fixed in px ignores the setting and the screens above would look unchanged.
test("body text follows the root font size", async ({ page }) => {
  await installBackend(page);
  await page.goto("/");
  await page.locator("article.guide").waitFor();
  const size = (): Promise<number> => page.evaluate(() => parseFloat(getComputedStyle(document.querySelector("main p") ?? document.body).fontSize));
  const normal = await size();
  await page.addStyleTag({ content: "html { font-size: 200% !important; }" });
  expect(await size()).toBeGreaterThanOrEqual(normal * 1.9);
});

// The check must be able to fail: a wide unbreakable element forces sideways scroll.
test("catches sideways scroll", async ({ page }) => {
  await installBackend(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/");
  await page.locator("article.guide").waitFor();
  await page.evaluate(() => {
    const wide = document.createElement("div");
    wide.style.width = "900px";
    wide.textContent = "wide";
    document.querySelector("main")?.appendChild(wide);
  });
  expect((await layoutProblems(page)).some((line) => line.startsWith("sideways scroll"))).toBe(true);
});
