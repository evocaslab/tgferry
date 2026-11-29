<script setup lang="ts">
// The status bar at the bottom: the link to Telegram, the account, what runs now, and the button that opens the activity
// panel (with the count of errors not dismissed yet). It announces a new step or a new link state politely and a new
// error at once (its alert region); the newest open error stays on the bar until it is dismissed.
import { UiStatusBar } from "@evocaslab/ui/activity";
import type { StatusBarItem, StatusTone } from "@evocaslab/ui/activity";
import { computed, ref, watch } from "vue";
import type { ConnectionState } from "../api/generated";
import { eventText, type Feed } from "../activityFeed";
import { lang, t } from "../i18n";

const props = defineProps<{ feed: Feed; open: boolean }>();
const emit = defineEmits<{ toggle: [] }>();

const CONNECTION_TONE: Record<ConnectionState, StatusTone> = {
  not_connected: "neutral",
  connecting: "busy",
  connected: "ok",
  waiting: "warning",
  failed: "error",
};

const state = computed(() => props.feed.state);

function clock(ms: number): string {
  return new Intl.DateTimeFormat(lang.value === "ua" ? "uk" : "en", {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hourCycle: "h23",
  }).format(new Date(ms));
}

const connectionText = computed(() => {
  if (state.value.unreachable) return t("activity.bar.unreachable");
  const text = t(`activity.conn.${state.value.connection}`);
  const until = state.value.waitUntil;
  return state.value.connection === "waiting" && until !== null ? `${text}, ${t("activity.bar.wait", clock(until))}` : text;
});

const nowText = computed(() => (state.value.current === null ? t("activity.bar.idle") : eventText(state.value.current)));

const lastOpenError = computed(() => props.feed.log.openErrors.at(-1));

const items = computed<StatusBarItem[]>(() => {
  const current = state.value.current;
  return [
    {
      id: "connection",
      label: t("activity.bar.connection"),
      value: connectionText.value,
      tone: state.value.unreachable ? "error" : CONNECTION_TONE[state.value.connection],
    },
    {
      id: "account",
      label: t("activity.bar.account"),
      value: t(`activity.account.${state.value.login}`),
      tone: state.value.login === "logged_in" ? "ok" : "neutral",
    },
    {
      id: "now",
      label: t("activity.bar.now"),
      value: nowText.value,
      tone: current === null ? "neutral" : current.phase === "retry" ? "warning" : "busy",
    },
    // The newest error not dismissed yet stays on the bar until the user dismisses it in the panel.
    ...(lastOpenError.value === undefined
      ? []
      : [{ id: "error", label: t("activity.bar.error"), value: lastOpenError.value.message, tone: "error" as const }]),
  ];
});

const barLabel = computed(() => t("activity.bar.label"));
const errors = computed(() => props.feed.log.openErrors.length);
const buttonText = computed(() =>
  errors.value === 0 ? t("activity.bar.open") : `${t("activity.bar.open")} (${t("activity.bar.errors", errors.value)})`,
);

// A new step or link state is said once; the moving counter of a transfer is not repeated every second.
const announcement = ref("");
watch(
  () => [state.value.current?.op ?? 0, state.value.current?.phase ?? "", connectionText.value] as const,
  () => {
    announcement.value = state.value.current === null ? connectionText.value : `${nowText.value} ${connectionText.value}`;
  },
);

const button = ref<HTMLButtonElement | null>(null);
defineExpose({ focus: () => button.value?.focus() });
</script>

<template>
  <div class="status-dock" data-testid="status-bar">
    <UiStatusBar :items="items" :announcement="announcement" :alert="state.lastError" :label="barLabel">
      <template #end>
        <button
          ref="button"
          type="button"
          class="activity-toggle"
          :class="{ 'has-errors': errors > 0 }"
          aria-controls="activity-panel"
          :aria-expanded="open"
          data-testid="activity-toggle"
          @click="emit('toggle')"
        >
          {{ buttonText }}
        </button>
      </template>
    </UiStatusBar>
  </div>
</template>
