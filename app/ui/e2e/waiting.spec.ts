import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";
import { installBackend } from "./backend";

// A wait Telegram asked for is a normal state: a countdown with the time it ends, Pause and Cancel, no error.

test("a waiting transfer counts down, can be paused and cancelled", async ({ page }) => {
  await installBackend(page, { lang: "en", login: "logged_in", waiting: true });
  await page.goto("/");
  await page.locator("#tab-transfer").click();

  const timer = page.getByRole("timer");
  await expect(timer).toContainText("Continues by itself in 52:");
  const first = await timer.textContent();
  await expect(timer).not.toHaveText(first ?? "");
  await expect(page.getByRole("button", { name: "Start", exact: true })).toBeDisabled();
  await expect(page.getByRole("button", { name: "Start over" })).toBeDisabled();
  expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);

  await page.getByRole("button", { name: "Pause" }).click();
  await expect(timer).toContainText("Press Resume to continue.");
  await expect(page.getByRole("button", { name: "Resume" })).toBeEnabled();
});

test("cancel ends the wait", async ({ page }) => {
  await installBackend(page, { lang: "en", login: "logged_in", waiting: true });
  await page.goto("/");
  await page.locator("#tab-transfer").click();
  await expect(page.getByRole("timer")).toBeVisible();
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(page.getByRole("timer")).toHaveCount(0);
  await expect(page.getByRole("checkbox", { name: "Continue by itself" })).toBeEnabled();
});
