import { uiShellConfigKey } from "@evocaslab/ui/activity";
import { createApp } from "vue";
import App from "./App.vue";
import { savedLang, setLang } from "./i18n";
import { shellConfig } from "./shellConfig";
// The kit's page layout and main-action button as plain CSS (PageHeader.vue); style.css comes last and wins.
import "@evocaslab/ui/spacing.css";
import "@evocaslab/ui/actions.css";
import "@evocaslab/ui/static/pages.css";
import "./style.css";

// Texts load before the first paint so no key is ever shown to the user.
void setLang(savedLang()).then(() => {
  createApp(App).provide(uiShellConfigKey, shellConfig).mount("#app");
});
