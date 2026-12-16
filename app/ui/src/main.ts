import { uiShellConfigKey } from "@evocaslab/ui/activity";
import { createApp } from "vue";
import App from "./App.vue";
import { savedLang, setLang } from "./i18n";
import { shellConfig } from "./shellConfig";
import "./style.css";

// Texts load before the first paint so no key is ever shown to the user.
void setLang(savedLang()).then(() => {
  createApp(App).provide(uiShellConfigKey, shellConfig).mount("#app");
});
