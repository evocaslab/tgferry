import vue from "eslint-plugin-vue";
import vueA11y from "eslint-plugin-vuejs-accessibility";
import tseslint from "typescript-eslint";

export default tseslint.config(
  { ignores: ["dist", "node_modules", "src/api/generated", "test-results", "e2e-shots"] },
  ...tseslint.configs.recommended,
  ...vue.configs["flat/recommended"],
  // Accessibility rules for templates (HQ practices/accessibility.md); `pnpm lint` runs with --max-warnings 0.
  ...vueA11y.configs["flat/recommended"],
  {
    files: ["**/*.vue"],
    rules: {
      // A picker moves the caret to its search field on open (the step the user is on) through its own `autofocus`
      // prop, not the native attribute, which stays an error. Pinned by tests/chatPicker.test.ts and e2e/keyboard.spec.ts.
      "vuejs-accessibility/no-autofocus": ["error", { ignoreNonDOM: true }],
      // Either way of binding a label is valid HTML (`for` + `id`, or the control nested in the label); the plugin's
      // default demands both at once and flags every `for`/`id` pair. A label bound neither way still fails
      // (`form-control-has-label`), and the axe run in e2e/a11y.spec.ts checks the bound name in the real page.
      "vuejs-accessibility/label-has-for": ["error", { required: { some: ["nesting", "id"] } }],
    },
  },
  {
    files: ["**/*.vue"],
    languageOptions: { parserOptions: { parser: tseslint.parser } },
    rules: { "vue/max-attributes-per-line": "off", "vue/singleline-html-element-content-newline": "off", "vue/html-self-closing": "off" },
  },
  { files: ["**/*.vue", "**/*.ts"], rules: { "vue/html-indent": "off", "vue/html-closing-bracket-newline": "off" } },
  {
    // One query layer: screens reach the backend only through src/api/queries (which wraps the transport).
    files: ["src/**/*.vue", "src/**/*.ts"],
    ignores: ["src/api/**"],
    rules: {
      "no-restricted-imports": [
        "error",
        {
          patterns: [
            { group: ["@tauri-apps/*"], message: "Tauri is reached only through src/api/transport.ts." },
            { group: ["**/api/transport", "**/api/transport.ts", "**/api/generated/commands*"], message: "Use src/api/queries, not the transport." },
          ],
        },
      ],
      "no-restricted-globals": ["error", { name: "fetch", message: "Use a query in src/api/queries." }],
    },
  },
);
