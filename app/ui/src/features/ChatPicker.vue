<script setup lang="ts">
// One chat picker: recent chats on open, a server search as you type (debounced, minimum length, cached in the
// backend), one chat selected. It lists every dialog of the account only when the user asks ("search all my chats"):
// the way to an old chat the server search cannot find, such as a deleted account.
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { ApiError, ChatRow, ChatSearchResult } from "../api/generated";
import { chatSearch, toApiError } from "../api/queries";
import { t } from "../i18n";
import AppIcon, { type IconName } from "./AppIcon.vue";
import CopyButton from "./CopyButton.vue";
import ErrorBox from "./ErrorBox.vue";
import ReadWait from "./ReadWait.vue";
import { isStarred, pinnedThenStarred, starred, toggleStar } from "../pins";

/** Wait this long after the last keystroke before asking the backend (FloodWait: no request per keystroke). */
const DEBOUNCE_MS = 400;

const props = defineProps<{
  id: string;
  label: string;
  modelValue: ChatRow | null;
  /** A chat that cannot be picked here (the other end of the transfer). */
  exclude?: number | null;
  disabled?: boolean;
  /** Put the caret in the search field when the picker opens (the step the user is on). */
  autofocus?: boolean;
  /** This picker chooses where to send: a deleted account (nothing can be sent to it) is shown but not picked. */
  destination?: boolean;
  /** The chat picked last time: selected again if the first (recent) list holds it. */
  remembered?: number | null;
}>();
const emit = defineEmits<{ "update:modelValue": [row: ChatRow | null] }>();

const query = ref("");
const result = ref<ChatSearchResult | null>(null);
const loading = ref(false);
const error = ref<ApiError | null>(null);
const input = ref<HTMLInputElement | null>(null);
const list = ref<HTMLUListElement | null>(null);
const changeButton = ref<HTMLButtonElement | null>(null);
let timer: ReturnType<typeof setTimeout> | undefined;
let asked: string | null = null;
let sequence = 0;

const hint = computed(() => t("picker.search"));
const idLabel = computed(() => t("copy.chat_id"));
const linkLabel = computed(() => t("copy.chat_link"));
const shown = computed(() => pinnedThenStarred((result.value?.chats ?? []).filter((c) => c.id !== props.exclude)));
const heading = computed(() => {
  switch (result.value?.found_by) {
    case "recent":
      return t("picker.recent");
    case "too_short":
      return result.value.every_dialog ? t("picker.results_all") : t("picker.too_short", result.value.min_query);
    default:
      return result.value?.every_dialog ? t("picker.results_all") : t("picker.results");
  }
});
/** Offer to list every dialog while only the recent ones (and the server search) were searched. */
const offerAll = computed(() => result.value !== null && !result.value.every_dialog && !loading.value);

async function search(text: string, all = false): Promise<void> {
  const q = text.trim();
  if (q === asked && !all) return;
  asked = q;
  const mine = ++sequence;
  loading.value = true;
  error.value = null;
  try {
    const answer = await chatSearch(q, all, starred.value);
    if (mine !== sequence) return;
    result.value = answer;
    // A starred chat older than the recent list: list every chat once, so it is here to click.
    if (answer.starred_missing && !all) void search(text, true);
  } catch (e) {
    if (mine === sequence) {
      error.value = toApiError(e);
      asked = null;
    }
  } finally {
    if (mine === sequence) loading.value = false;
  }
}

function now(): void {
  clearTimeout(timer);
  void search(query.value);
}

/** "Search all my chats": the backend lists every dialog once and keeps it, so later typing searches all of them. */
function searchAll(): void {
  clearTimeout(timer);
  void search(query.value, true);
}

/**
 * A row that can be picked: not a secret chat, and a chat the account is in. A global search result (a stranger, a
 * public channel never joined) is shown marked, never picked; the backend refuses it too. A deleted account is a
 * source (its history is still there), never a destination.
 */
const pickable = (c: ChatRow): boolean => c.kind !== "secret" && c.member && !(props.destination && c.deleted);
const strangers = computed(() => shown.value.some((c) => !c.member));

async function pick(row: ChatRow): Promise<void> {
  if (!pickable(row)) return;
  emit("update:modelValue", row);
  await nextTick();
  // The clicked row is gone: keep focus in this picker unless the next step already took it.
  const active = document.activeElement;
  if (active === null || active === document.body) changeButton.value?.focus();
}

/** The enabled result buttons, in order (the pin stars are reached with Tab). */
function rows(): HTMLButtonElement[] {
  return [...(list.value?.querySelectorAll<HTMLButtonElement>("button:not(:disabled):not(.pin)") ?? [])];
}

/** Arrow keys: from the field into the list, up and down the list, back to the field above the first row. */
function onFieldKey(e: KeyboardEvent): void {
  if (e.key === "ArrowDown") {
    const first = rows()[0];
    if (first) {
      e.preventDefault();
      first.focus();
    }
  } else if (e.key === "Escape" && query.value !== "") {
    e.preventDefault();
    query.value = "";
  }
}

function onListKey(e: KeyboardEvent): void {
  const all = rows();
  const at = all.indexOf(e.target as HTMLButtonElement);
  if (at < 0) return;
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    const next = at + (e.key === "ArrowDown" ? 1 : -1);
    if (next < 0) input.value?.focus();
    else all[Math.min(next, all.length - 1)]?.focus();
  } else if (e.key === "Home" || e.key === "End") {
    e.preventDefault();
    all[e.key === "Home" ? 0 : all.length - 1]?.focus();
  } else if (e.key === "Escape") {
    e.preventDefault();
    input.value?.focus();
  }
}

async function change(): Promise<void> {
  emit("update:modelValue", null);
  await nextTick();
  input.value?.focus();
  if (!result.value) now();
}

const KIND_ICONS: Record<string, IconName> = { private: "user", group: "users", channel: "megaphone", secret: "lock" };
const kindIcon = (kind: string): IconName => KIND_ICONS[kind] ?? "users";

const starLabel = (c: ChatRow): string => (isStarred(c.id) ? t("picker.unpin", rowText(c)) : t("picker.pin", rowText(c)));

function rowText(c: ChatRow): string {
  const title = c.title || (c.deleted ? t("chats.deleted_title") : String(c.id));
  return c.username ? `${title} (@${c.username})` : title;
}

// Only the first answer counts, and only from the recent list: no extra request is made for a remembered chat.
const stopRemembering = watch(result, (found) => {
  if (!found) return;
  void nextTick(() => stopRemembering());
  if (props.modelValue !== null || query.value !== "") return;
  const row = found.chats.find((c) => c.id === props.remembered && c.id !== props.exclude);
  if (row && pickable(row)) emit("update:modelValue", row);
});

watch(query, (text) => {
  clearTimeout(timer);
  timer = setTimeout(() => void search(text), DEBOUNCE_MS);
});

onMounted(() => {
  if (props.modelValue !== null) return;
  now();
  if (props.autofocus) input.value?.focus();
});
onBeforeUnmount(() => clearTimeout(timer));
</script>

<template>
  <div class="picker">
    <div v-if="modelValue" class="picked">
      <AppIcon name="check" class="ok" />
      <span :id="`${id}-label`" class="muted">{{ label }}:</span>
      <strong>{{ rowText(modelValue) }}</strong>
      <span class="muted"> - {{ t(`chats.kind.${modelValue.kind}`) }}</span>
      <span v-if="modelValue.protected" class="muted"> ({{ t("chats.protected") }})</span>
      <span v-if="modelValue.deleted" class="muted"> ({{ t("chats.deleted", modelValue.id) }})</span>
      <code class="chat-id" :title="idLabel">{{ modelValue.id }}</code>
      <button
        ref="changeButton"
        type="button"
        class="with-icon"
        :disabled="disabled"
        :aria-describedby="`${id}-label`"
        @click="change"
      >
        <AppIcon name="swap" /> {{ t("picker.change") }}
      </button>
      <CopyButton :text="String(modelValue.id)" :what="idLabel" />
      <CopyButton v-if="modelValue.username" :text="`https://t.me/${modelValue.username}`" :what="linkLabel" />
    </div>
    <template v-else>
      <label :for="`${id}-search`">{{ label }}</label>
      <span class="search-field">
        <AppIcon name="search" />
        <input
          :id="`${id}-search`"
          ref="input"
          v-model="query"
          type="search"
          autocomplete="off"
          spellcheck="false"
          :placeholder="hint"
          :disabled="disabled"
          :aria-describedby="`${id}-heading`"
          :aria-controls="`${id}-results`"
          @keydown.enter.prevent="now"
          @keydown="onFieldKey"
        />
      </span>
      <p :id="`${id}-heading`" class="muted picker-heading" role="status">
        {{ loading ? t("picker.searching") : heading }}
      </p>
      <ReadWait :active="loading" />
      <ErrorBox v-if="error" :error="error" />
      <p v-else-if="result && shown.length === 0 && !loading" class="muted">{{ t("picker.empty") }}</p>
      <!-- eslint-disable-next-line vuejs-accessibility/no-static-element-interactions -- one delegated arrow-key handler for the buttons inside; the list is not itself a control. Pinned by tests/chatPicker.test.ts and e2e/keyboard.spec.ts -->
      <ul
        v-if="shown.length > 0"
        :id="`${id}-results`"
        ref="list"
        class="results"
        :aria-label="label"
        :aria-busy="loading"
        @keydown="onListKey"
      >
        <li v-for="c in shown" :key="c.id">
          <button
            type="button"
            :disabled="disabled || !pickable(c)"
            :aria-describedby="c.member ? undefined : `${id}-strangers`"
            @click="pick(c)"
          >
            <AppIcon :name="kindIcon(c.kind)" />
            <span class="row-text">
              {{ rowText(c) }}
              <span class="muted"> - {{ t(`chats.kind.${c.kind}`) }}</span>
              <span v-if="c.pinned" class="muted telegram-pinned"> ({{ t("picker.telegram_pinned") }})</span>
              <span v-if="c.protected" class="muted"> ({{ t("chats.protected") }})</span>
              <span v-if="c.kind === 'secret'" class="muted"> ({{ t("chats.secret") }})</span>
              <span v-if="c.deleted" class="muted deleted"> ({{ t("chats.deleted", c.id) }})</span>
              <span v-if="!c.member" class="muted not-member"> ({{ t("picker.not_member") }})</span>
            </span>
          </button>
          <button
            type="button"
            class="pin"
            :class="{ on: isStarred(c.id) }"
            :aria-pressed="isStarred(c.id)"
            :aria-label="starLabel(c)"
            :title="starLabel(c)"
            @click="toggleStar(c.id)"
          >
            <AppIcon name="star" />
          </button>
        </li>
      </ul>
      <p v-if="strangers" :id="`${id}-strangers`" class="muted">{{ t("picker.not_member_help") }}</p>
      <p v-if="destination && shown.some((c) => c.deleted)" class="muted">{{ t("picker.deleted_help") }}</p>
      <p v-if="offerAll" class="search-all">
        <button type="button" class="with-icon" :disabled="disabled" :aria-describedby="`${id}-all-help`" @click="searchAll">
          <AppIcon name="search" /> {{ t("picker.all") }}
        </button>
        <span :id="`${id}-all-help`" class="muted"> {{ t("picker.all_help") }}</span>
      </p>
    </template>
  </div>
</template>
