<script setup lang="ts">
// A flood wait during a read outside a transfer (a search, the overview card, a preview, the list, a count's start):
// the time left and a button that gives the wait up. It asks the backend only while a read is out.
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { previewCancel, previewWait } from "../api/queries";
import { countdown } from "../countdown";
import { t } from "../i18n";

const props = defineProps<{ active: boolean }>();

const resumeAt = ref<number | null>(null);
const now = ref(Date.now());
let timer: ReturnType<typeof setInterval> | undefined;

const text = computed(() => (props.active ? countdown("transfer.countdown", resumeAt.value, now.value) : null));

async function ask(call: typeof previewWait): Promise<void> {
  try {
    resumeAt.value = (await call()).resume_at_ms;
  } catch {
    // A missed poll or cancel is no error of the read itself: the line and its button stay, the next try is open.
  }
}

watch(
  () => props.active,
  (active) => {
    clearInterval(timer);
    resumeAt.value = null;
    if (!active) return;
    timer = setInterval(() => {
      now.value = Date.now();
      void ask(previewWait);
    }, 500);
  },
  { immediate: true },
);

onBeforeUnmount(() => clearInterval(timer));
</script>

<template>
  <p v-if="text" class="muted" role="timer">
    {{ text }}
    <button type="button" @click="ask(previewCancel)">{{ t("transfer.preview_wait_cancel") }}</button>
  </p>
</template>
