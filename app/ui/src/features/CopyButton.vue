<script setup lang="ts">
// The one copy button of the app: copies `text` (or what the function returns), shows "Copied" for 1.5 s, and says it
// to a screen reader through a polite live region. A real <button>, so Enter and Space work. `what` names the value
// ("chat id") for a screen reader; the visible text stays short.
import { onBeforeUnmount, ref } from "vue";
import { COPIED_MS, copyText } from "../clipboard";
import { t } from "../i18n";
import AppIcon from "./AppIcon.vue";

const props = defineProps<{
  text: string | (() => string | Promise<string>);
  /** What is copied, for the accessible name: "Copy chat id". */
  what?: string;
  /** The visible label; default "Copy". */
  label?: string;
}>();

const state = ref<"idle" | "copied" | "failed">("idle");
let timer: ReturnType<typeof setTimeout> | undefined;

async function copy(): Promise<void> {
  let ok: boolean;
  try {
    const value = typeof props.text === "function" ? await props.text() : props.text;
    ok = await copyText(value);
  } catch {
    ok = false;
  }
  state.value = ok ? "copied" : "failed";
  clearTimeout(timer);
  timer = setTimeout(() => {
    state.value = "idle";
  }, COPIED_MS);
}

onBeforeUnmount(() => clearTimeout(timer));
</script>

<template>
  <span class="copy">
    <button type="button" class="with-icon" @click="copy">
      <AppIcon :name="state === 'copied' ? 'check' : 'copy'" />
      <span>{{ state === "copied" ? t("common.copied") : (label ?? t("copy.label")) }}</span>
      <span v-if="what" class="sr-only"> {{ what }}</span>
    </button>
    <span class="sr-only" role="status" aria-live="polite">
      {{ state === "copied" ? t("common.copied") : state === "failed" ? t("copy.failed") : "" }}
    </span>
    <span v-if="state === 'failed'" class="muted" aria-hidden="true">{{ t("copy.failed") }}</span>
  </span>
</template>
