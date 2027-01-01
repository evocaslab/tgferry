<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import type { ApiError } from "../api/generated";
import { loadBuildInfo } from "../buildInfo";
import { buildErrorDetails } from "../copyDetails";
import { errorText, t } from "../i18n";
import AppIcon from "./AppIcon.vue";
import CopyButton from "./CopyButton.vue";

// `focus`: move focus here when it appears or its error changes (an action the user ran failed). Errors from
// background work (a search, a preview, a status poll) leave `focus` off, so late content never steals the caret;
// the same error again (code and message) never moves focus.
const props = defineProps<{ error: ApiError; focus?: boolean; message?: string }>();
const box = ref<HTMLElement | null>(null);
const text = computed(() => props.message ?? errorText(props.error));
const copyLabel = computed(() => t("common.copy"));

/** Error, version and commit; never a phone number, a key, a password or session data (`buildErrorDetails`). */
async function details(): Promise<string> {
  return buildErrorDetails(props.error, await loadBuildInfo());
}

function grab(): void {
  if (props.focus) box.value?.focus();
}

onMounted(grab);
// A string key: a new object with the same code and message does not trigger the watch.
watch(() => `${props.error.code}\u0000${props.error.message}`, grab);
</script>

<template>
  <div ref="box" class="error" role="alert" tabindex="-1">
    <strong class="with-icon"><AppIcon name="alert" /> {{ text }}</strong>
    <details>
      <summary>{{ t("error.details") }}</summary>
      <code>{{ error.code }}: {{ error.message }}</code>
    </details>
    <CopyButton :text="details" :label="copyLabel" />
  </div>
</template>
