import { plainElementProblems } from "@evocaslab/ui/testing/plain-elements";
import { test } from "@playwright/test";
import { installBackend, SCREENS } from "./backend";

// The shared kit's report of what still looks unfinished (docs/usage.md "Find unfinished pages"), one line per screen.
// Report only: it never fails. Make it fail once the lists are empty.
for (const screen of SCREENS) {
  test(`plain elements: ${screen.name}`, async ({ page }) => {
    await installBackend(page, { login: screen.login });
    await page.goto("/");
    await screen.open(page);
    const problems = await page.evaluate(plainElementProblems);
    const list = problems.map((p) => `${p.rule}: ${p.element}`).join("; ");
    console.log(`plain elements on ${screen.name}: ${String(problems.length)}${list === "" ? "" : ` (${list})`}`);
  });
}
