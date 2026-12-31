import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { fill } from "../src/i18n";

const root = join(__dirname, "..", "..", "..");

function parse(file: string): Record<string, string> {
  const table: Record<string, string> = {};
  for (const raw of readFileSync(join(root, "assets", "i18n", file), "utf8").split("\n")) {
    const line = raw.trim();
    if (!line || line.startsWith("#")) continue;
    const at = line.indexOf("=");
    if (at > 0) table[line.slice(0, at).trim()] = line.slice(at + 1).trim();
  }
  return table;
}

function sources(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (path.includes("generated")) return [];
    return statSync(path).isDirectory() ? sources(path) : /\.(vue|ts)$/.test(name) ? [readFileSync(path, "utf8")] : [];
  });
}

const ua = parse("ua.txt");
const en = parse("en.txt");
const code = sources(join(__dirname, "..", "src")).join("\n");

describe("texts", () => {
  it("has the same keys in both languages", () => {
    expect(Object.keys(ua).sort()).toEqual(Object.keys(en).sort());
  });

  it("uses every static key it asks for", () => {
    const keys = [...code.matchAll(/\bt\(\s*["']([a-z0-9_.]+)["']/g)].map((m) => m[1] ?? "");
    expect(keys.length).toBeGreaterThan(20);
    expect(keys.filter((k) => !(k in ua))).toEqual([]);
  });

  it("has keys behind every dynamic prefix", () => {
    const prefixes = [...code.matchAll(/\bt\(\s*`([a-z0-9_.]+\.)\$\{/g)].map((m) => m[1] ?? "");
    expect(prefixes.length).toBeGreaterThan(3);
    for (const p of prefixes) {
      expect(Object.keys(ua).some((k) => k.startsWith(p)), p).toBe(true);
    }
  });

  it("has no unused keys", () => {
    const prefixes = [...code.matchAll(/\bt\(\s*`([a-z0-9_.]+\.)\$\{/g)].map((m) => m[1] ?? "");
    const errorPrefix = "error.";
    // The backend names some keys itself: the activity events (the UI shows them as sent) and the system notifications.
    const backend = ["activity.rs", "app.rs", "waiting.rs"]
      .map((f) => readFileSync(join(root, "rust", "crates", "tgferry-app", "src", f), "utf8"))
      .join("\n");
    const unused = Object.keys(ua).filter(
      (k) =>
        !code.includes(`"${k}"`) &&
        !backend.includes(`"${k}"`) &&
        !prefixes.some((p) => k.startsWith(p)) &&
        !k.startsWith(errorPrefix),
    );
    expect(unused).toEqual([]);
  });

  it("fills placeholders", () => {
    expect(fill("{0} of {1}", [3, 9])).toBe("3 of 9");
  });
});
