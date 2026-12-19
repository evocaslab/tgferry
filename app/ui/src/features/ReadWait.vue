<script setup lang="ts">
// A read outside a transfer (a search, the overview card, a preview, the list, a count's start): the time left of a
// flood wait, or how far a long read is, and a button that gives it up. It asks the backend only while a read is out.
import { computed, onBeforeUnmount, ref, watch } from "vue";
import type { PreviewWait } from "../api/generated";
import { previewCancel, previewWait } from "../api/queries";
import { countdown } from "../countdown";
import { t } from "../i18n";

const props = defineProps<{ active: boolean }>();

const state = ref<PreviewWait | null>(null);
const now = ref(Date.now());
let timer: ReturnType<typeof setInterval> | undefined;

const waiting = computed(() =>
  props.active ? countdown("transfer.countdown", state.value?.resume_at_ms ?? null, now.value) : null,
);
const counted = computed(() => {
  const s = state.value;
  if (!props.active || !s) return null;
  if (s.listed !== null) return t("transfer.listing_chats", s.listed);
  return s.destination !== null ? t("transfer.reading_destination", s.destination) : null;
});

async function ask(call: typeof previewWait): Promise<void> {
  try {
    state.value = await call();
  } catch {
    // A missed poll or cancel is no error of the read itself: the line and its button stay, the next try is open.
  }
}

watch(
  () => props.active,
  (active) => {
    clearInterval(timer);
    state.value = null;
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
  <p v-if="waiting" class="muted" role="timer">
    {{ waiting }}
    <button type="button" @click="ask(previewCancel)">{{ t("transfer.preview_wait_cancel") }}</button>
  </p>
  <!-- A timer role: a count that changes twice a second is not read out each time. -->
  <p v-else-if="counted" class="muted" role="timer">
    {{ counted }}
    <button type="button" @click="ask(previewCancel)">{{ t("transfer.read_stop") }}</button>
  </p>
</template>
