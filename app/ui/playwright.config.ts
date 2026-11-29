import { defineConfig } from "@playwright/test";

// Browser checks on the mocked backend (e2e/backend.ts stands in for Tauri's invoke): no Telegram, no Rust. The UI is
// built once and served by `vite preview`. Run with `just app-e2e`; it is not part of `just q-check` because it needs a
// browser (`pnpm exec playwright install chromium`, one download, no sudo). WebKit runs only with APP_E2E_WEBKIT=1.
// APP_E2E_PORT picks the port, so two runs in different worktrees do not collide.
const port = Number(process.env.APP_E2E_PORT ?? "5198");
const outDir = `node_modules/.e2e-dist-${String(port)}`;
const webkit = process.env.APP_E2E_WEBKIT === "1";

export default defineConfig({
  testDir: "e2e",
  outputDir: "test-results",
  fullyParallel: true,
  workers: 4,
  timeout: 30_000,
  expect: { timeout: 10_000 },
  retries: 0,
  reporter: [["list"]],
  use: { baseURL: `http://localhost:${String(port)}`, trace: "retain-on-failure" },
  projects: [
    { name: "chromium", use: { browserName: "chromium" } },
    ...(webkit ? [{ name: "webkit", use: { browserName: "webkit" as const } }] : []),
  ],
  webServer: {
    command: `pnpm exec vite build --outDir ${outDir} --emptyOutDir --logLevel warn && pnpm exec vite preview --outDir ${outDir} --port ${String(port)} --strictPort`,
    url: `http://localhost:${String(port)}/`,
    reuseExistingServer: false,
    stdout: "ignore",
    timeout: 120_000,
  },
});
