<script setup lang="ts">
// The quick look at the picked source chat: how many messages of each type, and its newest few, so the user sees it is
// the right chat. A few requests whatever the chat's size; nothing is downloaded.
import { ref, watch } from "vue";
import type { ApiError, ChatOverview, RecentMessage } from "../api/generated";
import { chatOverview, toApiError } from "../api/queries";
import { t } from "../i18n";
import ErrorBox from "./ErrorBox.vue";
import ReadWait from "./ReadWait.vue";

const props = defineProps<{ chat: number }>();

const overview = ref<ChatOverview | null>(null);
const loading = ref(false);
const error = ref<ApiError | null>(null);
// Only the answer for the chat picked last counts.
let asked = 0;

async function load(chat: number): Promise<void> {
  const mine = ++asked;
  overview.value = null;
  error.value = null;
  loading.value = true;
  try {
    const result = await chatOverview(chat);
    if (mine === asked) overview.value = result;
  } catch (e) {
    if (mine === asked) error.value = toApiError(e);
  } finally {
    if (mine === asked) loading.value = false;
  }
}

/** Date and time of a message, in the user's locale; empty when unknown. */
function when(m: RecentMessage): string {
  return m.date > 0 ? new Date(m.date * 1000).toLocaleString() : "";
}

/** What a message shows in one line: its text, else its file name, else a "no text" mark. */
function line(m: RecentMessage): string {
  return m.text ?? m.file_name ?? t("overview.no_text");
}

watch(
  () => props.chat,
  (chat) => void load(chat),
  { immediate: true },
);
</script>

<template>
  <section class="overview" aria-labelledby="overview-title" :aria-busy="loading">
    <p id="overview-title" class="muted">{{ t("overview.title") }}</p>
    <ReadWait :active="loading" />
    <p v-if="loading" class="muted" role="status">{{ t("common.loading") }}</p>
    <ErrorBox v-else-if="error" :error="error" :focus="false" />
    <template v-else-if="overview">
      <p v-if="overview.total === 0" class="muted">{{ t("overview.empty") }}</p>
      <template v-else>
        <p>
          {{
            overview.exact
              ? t("overview.total", overview.total)
              : t("overview.total_about", overview.total)
          }}
        </p>
        <ul class="overview-kinds">
          <li v-for="k in overview.kinds" :key="k.kind">
            {{ t(`content.${k.kind}`) }}: {{ k.count }}
          </li>
        </ul>
        <p class="muted">{{ t("overview.recent") }}</p>
        <ul class="overview-recent">
          <li v-for="m in overview.recent" :key="m.id">
            <span class="muted">{{ when(m) }}</span>
            <span v-if="m.sender"> · {{ m.sender }}</span>
            · {{ t(`content.${m.kind}`) }}: {{ line(m) }}
          </li>
        </ul>
      </template>
    </template>
  </section>
</template>

<style scoped>
.overview-kinds,
.overview-recent {
  margin: 0.25rem 0;
  padding-left: 1.25rem;
}
.overview-recent li {
  overflow-wrap: anywhere;
}
</style>
