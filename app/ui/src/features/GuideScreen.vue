<script setup lang="ts">
import { copyText } from "@evocaslab/ui/activity";
import { UiPageHeader } from "@evocaslab/ui/pages";
import { computed, nextTick, onMounted, ref, watch } from "vue";
import type { ApiError } from "../api/generated";
import { guide, toApiError } from "../api/queries";
import { guideTarget } from "../guideLink";
import { lang, t } from "../i18n";
import { renderMarkdown } from "../markdown";
import ErrorBox from "./ErrorBox.vue";

const emit = defineEmits<{ login: [] }>();

// The guide's own `# Title` line is the screen's heading (UiPageHeader), so it is not rendered a second time.
const title = ref("");
const header = computed(() => ({ fallback: t("tab.guide"), subtitle: t("guide.subtitle"), action: { label: t("guide.start") } }));
const html = ref("");
const loading = ref(true);
const error = ref<ApiError | null>(null);

async function load(): Promise<void> {
  loading.value = true;
  error.value = null;
  try {
    const markdown = await guide(lang.value);
    const heading = /^#\s+(.*)\n/.exec(markdown);
    title.value = heading?.[1]?.trim() ?? "";
    html.value = renderMarkdown(markdown.slice(heading?.[0].length ?? 0), { copyLabel: t("copy.label") });
  } catch (e) {
    error.value = toApiError(e);
  } finally {
    loading.value = false;
    await showTarget();
  }
}

async function showTarget(): Promise<void> {
  const section = guideTarget.value;
  if (!section) return;
  await nextTick();
  document.getElementById(section)?.scrollIntoView({ block: "start" });
  guideTarget.value = null;
}

// The copy buttons next to every `code` value (the app title, short name and so on that the Telegram form asks for):
// one click handler for the whole article; the button shows "Copied" for a moment and a live region says it.
const status = ref("");
const COPIED_MS = 1500;
// A failed copy is also shown: an icon button has no room to say so.
const failed = ref(false);

async function onClick(event: MouseEvent): Promise<void> {
  const button = (event.target as HTMLElement).closest<HTMLButtonElement>("button[data-copy]");
  if (!button) return;
  const label = button.innerHTML;
  const icon = button.classList.contains("icon-copy");
  const ok = await copyText(button.dataset.copy ?? "");
  const said = ok ? t("common.copied") : t("copy.failed");
  const mark = ok ? "✓" : "✗";
  button.textContent = icon ? mark : said;
  failed.value = !ok;
  status.value = ok && button.dataset.placeholders ? `${said}. ${t("copy.placeholders")}` : said;
  setTimeout(() => {
    button.innerHTML = label;
    status.value = "";
  }, COPIED_MS);
}

onMounted(load);
watch(lang, load);
</script>

<template>
  <section>
    <UiPageHeader :title="title || header.fallback" :subtitle="header.subtitle" :action="header.action" @action="emit('login')" />
    <p v-if="loading" class="muted">{{ t("common.loading") }}</p>
    <ErrorBox v-else-if="error" :error="error" />
    <!-- eslint-disable-next-line vue/no-v-html, vuejs-accessibility/click-events-have-key-events, vuejs-accessibility/no-static-element-interactions -- the renderer escapes the markdown first; the click is delegated to the real copy buttons inside, so Enter and Space reach it (pinned by e2e/keyboard.spec.ts); omma:ignore vue-v-html the renderer escapes the markdown first -->
    <article v-else class="guide" @click="onClick" v-html="html"></article>
    <span :class="failed && status ? 'copy-failed' : 'sr-only'" role="status" aria-live="polite">{{ status }}</span>
  </section>
</template>
