---
id: B-261129-ui-typescript-7
status: later
requested: 2026-11-29
area: ui
priority: -5
request: R-2611291351-3504
---

# UI: move to TypeScript 7 once vue-tsc and typescript-eslint support it

Dependabot PR #6 (npm group in `app/ui`) proposed `typescript` 5.9 → 7.0.2. The other bumps of that group landed on
`chore/deps-2026-11-29`; TypeScript 7 was left out because `pnpm check` fails at its first step, `vue-tsc --noEmit`:

```text
Error [ERR_PACKAGE_PATH_NOT_EXPORTED]: Package subpath './lib/tsc' is not defined by "exports" in
.../node_modules/typescript/package.json
    at resolveTscPath (.../vue-tsc/index.js:73:43)
```

`pnpm peers check` also reports unmet peers for TypeScript 7.0.2: `@volar/typescript` and `@volar/language-service`
2.4.30 want `<7`, and `typescript-eslint` 8.73.0 (all `@typescript-eslint/*` packages) wants `>=4.8.4 <6.1.0`.
vue-tsc 3.3.14 is the newest release. Ignore the TypeScript major in Dependabot until both support 7.

**Done when.** `typescript` is on 7.x in `app/ui/package.json`, `pnpm peers check` is clean and `just q-check` passes
with no rule or `tsconfig` strictness lowered.

## Progress

- 2026-12-10 (autopilot): rechecked the registry. TypeScript is 7.0.2; vue-tsc is now 3.4.1 (peer `>=5.0.0`; not tried
  with 7 here); typescript-eslint 8.75.0 still requires `>=4.8.4 <6.1.0`. Still blocked on typescript-eslint.
