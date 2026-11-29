<script setup lang="ts">
// The activity panel: every step the app took, newest first, with a level filter, the technical text under "details",
// and Copy log for a bug report. An error stays open until the user dismisses it. Focus moves to the heading when the
// panel opens; Esc or Close hand it back to the status bar's button (the parent does that).
import { UiActivityLog } from "@evocaslab/ui/activity";
import type { ActivityLogLabels } from "@evocaslab/ui/activity";
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import type { Feed } from "../activityFeed";
import { lang, t } from "../i18n";

const props = defineProps<{ feed: Feed }>();
const emit = defineEmits<{ close: [] }>();

const labels = computed<Partial<ActivityLogLabels>>(() => ({
  region: t("activity.panel.title"),
  filterLegend: t("activity.panel.filter"),
  filterAll: `${t("activity.panel.all")} ({n})`,
  filterErrors: `${t("activity.panel.errors")} ({n})`,
  filterWarnings: `${t("activity.panel.warnings")} ({n})`,
  filterInfo: `${t("activity.panel.info")} ({n})`,
  levelInfo: t("activity.level.info"),
  levelSuccess: t("activity.level.success"),
  levelWarning: t("activity.level.warning"),
  levelError: t("activity.level.error"),
  details: t("activity.panel.details"),
  dismiss: `${t("activity.panel.dismiss")}: {n}`,
  dismissAll: t("activity.panel.dismiss_all"),
  copy: t("activity.panel.copy"),
  copied: t("activity.panel.copied"),
  copyFailed: t("activity.panel.copy_failed"),
  empty: t("activity.panel.empty"),
  noMatch: t("activity.panel.no_match"),
}));

const heading = ref<HTMLHeadingElement | null>(null);
const panel = ref<HTMLElement | null>(null);
/** Esc while the focus is in the panel closes it. */
function onKey(e: KeyboardEvent): void {
  if (e.key !== "Escape" || !panel.value?.contains(e.target as Node | null)) return;
  e.preventDefault();
  emit("close");
}
onMounted(() => {
  heading.value?.focus();
  document.addEventListener("keydown", onKey);
});
onBeforeUnmount(() => document.removeEventListener("keydown", onKey));
</script>

<template>
  <!-- Not a landmark of its own: the log inside is the "Activity" region. -->
  <div id="activity-panel" ref="panel" class="activity-panel" data-testid="activity-panel">
    <div class="activity-panel-head">
      <h2 id="activity-panel-title" ref="heading" tabindex="-1">{{ t("activity.panel.title") }}</h2>
      <button type="button" data-testid="activity-close" @click="emit('close')">{{ t("activity.panel.close") }}</button>
    </div>
    <p v-if="props.feed.state.dropped" class="muted">{{ t("activity.panel.dropped") }}</p>
    <UiActivityLog
      :entries="props.feed.log.entries"
      :labels="labels"
      :locale="lang === 'ua' ? 'uk' : 'en'"
      @dismiss="props.feed.log.dismiss"
      @dismiss-all="props.feed.log.dismissAll()"
    />
  </div>
</template>
