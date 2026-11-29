import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

// Vitest runs in app/ui. The UI keeps a copy of the master logo (the bundler cannot import from outside the UI
// folder); it must not drift.
const master = (): string => readFileSync(resolve(process.cwd(), "../../assets/logo.svg"), "utf8");
const copy = (): string => readFileSync(resolve(process.cwd(), "src/assets/logo.svg"), "utf8");

describe("logo", () => {
  it("the UI copy is the master assets/logo.svg", () => {
    expect(copy()).toBe(master());
  });

  it("the master is the small tgferry mark", () => {
    expect(master().length).toBeLessThan(4096);
    expect(master()).toContain('aria-label="tgferry"');
  });
});
