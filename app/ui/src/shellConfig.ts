// The shared UI kit's shell texts in the app's language, from the backend table (`assets/i18n`). One reactive object,
// provided once in main.ts: a language switch changes `text` and every mounted shared block re-renders.
import type { ShellConfig } from "@evocaslab/ui/activity";
import { reactive, watchEffect } from "vue";
import { t } from "./i18n";

export const shellConfig: ShellConfig = reactive({ text: {} });

watchEffect(() => {
  shellConfig.text = {
    // `{n}` is filled in by the component; `t` fills `{0}`, so the placeholder is passed as an argument.
    copy: t("copy.named", "{n}"),
    copied: t("common.copied"),
    copyFailed: t("copy.failed"),
  };
});
