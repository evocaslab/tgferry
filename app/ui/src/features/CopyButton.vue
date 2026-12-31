<script setup lang="ts">
// The one copy button of the app: a thin wrapper over the shared `UiCopyButton` (copies `text`, or what the function
// returns, shows "Copied" for 1.5 s, announces it through a polite live region). `what` names the value ("chat id") for
// a screen reader; the visible text stays short. The shell texts come from `shellConfig.ts` (provided in main.ts).
import { UiCopyButton } from "@evocaslab/ui/activity";
import { t } from "../i18n";

const props = defineProps<{
  text: string | (() => string | Promise<string>);
  /** What is copied, for the accessible name: "Copy chat id". */
  what?: string;
  /** The visible label; default "Copy". */
  label?: string;
}>();
</script>

<template>
  <span class="copy">
    <UiCopyButton :value="props.text" :label="props.what ?? props.label ?? t('copy.label')" :text="props.label ?? t('copy.label')" show-error />
  </span>
</template>
