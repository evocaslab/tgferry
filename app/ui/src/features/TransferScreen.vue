<script setup lang="ts">
import { UiPageHeader } from "@evocaslab/ui/pages";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import type {
  ApiError,
  ChatRow,
  ContentType,
  CountStatus,
  DeleteInfo,
  DeleteResult,
  DeleteStatus,
  PlanList,
  PreviewInfo,
  SavedPosition,
  TransferStatus,
} from "../api/generated";
import {
  countCancel,
  countStart,
  countStatus,
  deleteCancel,
  deletePreview,
  deleteRun,
  deleteStatus,
  planList,
  preview,
  reportSave,
  savedPosition,
  toApiError,
  transferCancel,
  transferPause,
  transferReset,
  transferResume,
  transferStart,
  transferStatus,
} from "../api/queries";
import { loadBuildInfo } from "../buildInfo";
import { buildReport, skippedLines } from "../copyDetails";
import { clock, countdown } from "../countdown";
import { t } from "../i18n";
import AppIcon from "./AppIcon.vue";
import ChatOverviewCard from "./ChatOverviewCard.vue";
import ChatPicker from "./ChatPicker.vue";
import CopyButton from "./CopyButton.vue";
import ErrorBox from "./ErrorBox.vue";
import ReadWait from "./ReadWait.vue";
import { lastChat, rememberChat } from "../lastChats";

/** The report text for the copy button: the status as plain lines, plus version and commit. */
async function reportText(): Promise<string> {
  return status.value ? buildReport(status.value, t, await loadBuildInfo()) : "";
}

const header = computed(() => ({ title: t("transfer.title"), subtitle: t("transfer.subtitle") }));
const fromLabel = computed(() => t("transfer.from"));
const toLabel = computed(() => t("transfer.to"));
const reportLabel = computed(() => t("copy.report"));
const byKindLabel = computed(() => t("transfer.by_kind"));
// Three steps: pick the source, pick the destination, then choose what to move (a dry-run preview before Start).
const status = ref<TransferStatus | null>(null);
const info = ref<PreviewInfo | null>(null);
const loadingPreview = ref(false);
// The last preview asked for the current chat failed: the counts on screen are out of date and are not shown.
const previewStale = ref(false);
const error = ref<ApiError | null>(null);
const source = ref<ChatRow | null>(null);
const target = ref<ChatRow | null>(null);
const ticked = ref<ContentType[]>([]);
const lastFrom = lastChat("from");
const lastTo = lastChat("to");
watch(source, (row) => rememberChat("from", row));
watch(target, (row) => rememberChat("to", row));
const copyWithoutLabel = ref(false);
// Optional period (YYYY-MM-DD, as the date inputs give it); an empty field is open on that side.
const since = ref("");
const until = ref("");
const hasRange = computed(() => since.value !== "" || until.value !== "");
// Optional caps. A number input gives a number (or "" when empty); the query layer turns the text into counts and bytes.
const maxMessages = ref<number | string>("");
const maxMegabytes = ref<number | string>("");
// Optional paging for a big chat: messages per page, a caption search, and "ignore the saved place". They reach the
// start request only, never the preview, so they are left out of the object while empty.
const pageSize = ref<number | string>("");
const search = ref("");
const restart = ref(false);
const limits = computed(() => ({
  since: since.value,
  until: until.value,
  maxMessages: String(maxMessages.value),
  maxMegabytes: String(maxMegabytes.value),
  ...(String(pageSize.value).trim() === "" ? {} : { pageSize: String(pageSize.value) }),
  ...(search.value.trim() === "" ? {} : { search: search.value }),
  ...(restart.value ? { restart: true } : {}),
}));
const hasLimits = computed(
  () => hasRange.value || limits.value.maxMessages.trim() !== "" || limits.value.maxMegabytes.trim() !== "",
);
// Big chats: a page size or a search reads the source by pages with a resume cursor (no caps then).
const pageSize = ref<number | string>("");
const searchText = ref("");
const restart = ref(false);
const paged = computed(() => String(pageSize.value).trim() !== "" || searchText.value.trim() !== "");
const pagedState = computed(() => ({
  pageSize: String(pageSize.value),
  search: searchText.value,
  restart: restart.value,
}));
// What is saved for this source and destination; a late answer for an older choice is dropped.
const position = ref<SavedPosition | null>(null);
let positionAsked = 0;
async function loadPosition(): Promise<void> {
  const asked = ++positionAsked;
  const chat = source.value?.id;
  const dest = target.value?.id;
  if (chat === undefined || dest === undefined) {
    position.value = null;
    return;
  }
  try {
    const result = await savedPosition(chat, dest, ticked.value, limits.value, searchText.value);
    if (asked === positionAsked) position.value = result;
  } catch {
    // A bad date or an unreadable file: Start reports it, the line is left out.
    if (asked === positionAsked) position.value = null;
  }
}
const positionText = computed(() => {
  const p = position.value;
  if (p === null) return null;
  const at = p.saved_at_ms === null ? "" : new Date(p.saved_at_ms).toLocaleString();
  if (p.kind === "this_choice") return t("transfer.position.here", p.after ?? 0, at);
  return t(p.kind === "other_choice" ? "transfer.position.other" : "transfer.position.none");
});
// The list view of the plan (one line per unit), closed until asked for.
const showList = ref(false);
const listing = ref<PlanList | null>(null);
const loadingList = ref(false);
let listAsked = 0;
// The report of an ended run: a file name (the app keeps the files in its reports folder), then its full path.
const reportName = ref(`tgferry-report-${new Date().toISOString().slice(0, 10)}.json`);
const reportSaved = ref<string | null>(null);
const reportError = ref<ApiError | null>(null);
const savingReport = ref(false);
let timer: ReturnType<typeof setInterval> | undefined;

const from = computed(() => source.value?.id ?? null);
const to = computed(() => target.value?.id ?? null);
const state = computed(() => status.value?.state ?? "idle");
const ended = computed(() => ["finished", "paused", "flood_wait"].includes(state.value));
// Telegram asked to wait: the transfer is still on (it continues by itself), so the choices stay locked.
const waiting = computed(() => state.value === "waiting");
const running = computed(() => state.value === "running" || waiting.value);
const AUTO_KEY = "tgferry.auto_continue";
const autoContinue = ref(readAutoContinue());
function readAutoContinue(): boolean {
  try {
    return localStorage.getItem(AUTO_KEY) !== "off";
  } catch {
    return true;
  }
}
watch(autoContinue, (on) => {
  try {
    localStorage.setItem(AUTO_KEY, on ? "on" : "off");
  } catch {
    // Not saved; the choice still works for this run.
  }
});
// The countdown of a wait: the clock of this machine, ticked by the status timer.
const now = ref(Date.now());
const waitText = computed(() => {
  const at = status.value?.resume_at_ms ?? null;
  const line = countdown(waiting.value ? "transfer.countdown" : "transfer.countdown_manual", at, now.value);
  if (line !== null || at === null) return line;
  return waiting.value ? null : t("transfer.wait_ended");
});
const waitsText = computed(() => {
  const count = status.value?.waits_last_hour ?? 0;
  return count > 0 ? t("transfer.waits_last_hour", String(count)) : null;
});
const atRisk = computed(() => status.value?.at_risk ?? false);
const canResume = computed(() => ["paused", "flood_wait", "failed"].includes(state.value));
const ready = computed(
  () => from.value !== null && to.value !== null && from.value !== to.value && ticked.value.length > 0,
);

// Who caused the shown error. A user action (start, pause, resume, reset) moves focus to its error; background work
// (the preview while the user picks, the status poll) never does, so a late answer cannot steal the caret.
const errorByUser = ref(false);

/** The user started something new (a button, another chat): the error shown so far is over. */
function clearError(): void {
  error.value = null;
  errorByUser.value = false;
}

/**
 * Run one call. `byUser`: the user pressed a button; its error replaces any other and takes focus. Background work
 * clears only its own errors, and the same error again keeps the shown one (no remount, no new focus). `current`:
 * false once the answer is out of date (a preview for a chat no longer picked), which then touches no error.
 */
async function guard<T>(
  action: () => Promise<T>,
  byUser: boolean,
  current: () => boolean = () => true,
): Promise<T | undefined> {
  if (byUser) clearError();
  try {
    const result = await action();
    if (current() && !byUser && !errorByUser.value) error.value = null;
    return result;
  } catch (e) {
    if (!current()) return undefined;
    const next = toApiError(e);
    const same = error.value?.code === next.code && error.value.message === next.message;
    if (!same && (byUser || !errorByUser.value)) {
      error.value = next;
      errorByUser.value = byUser;
    }
    return undefined;
  }
}

async function run(action: () => Promise<TransferStatus>, byUser = true): Promise<void> {
  status.value = (await guard(action, byUser)) ?? status.value;
}

// Each preview asked gets a number; only the answer to the last one counts (another chat or tick asked since).
let previewAsked = 0;
// A long chat is read for a few seconds only (the counts are "at least"); the user may ask to count it all. The app
// counts in the background (the count grows on screen, Cancel stops it) and keeps what it read for the next preview.
const count = ref<CountStatus | null>(null);
let countTimer: ReturnType<typeof setInterval> | undefined;
const counting = computed(() => count.value?.state === "running");
const partial = computed(() => info.value !== null && !info.value.complete && !previewStale.value);
// A wait Telegram asked for during the count: it goes on by itself.
const countWait = computed(() =>
  counting.value ? countdown("transfer.countdown", count.value?.resume_at_ms ?? null, now.value) : null,
);
// A count being started: the chat is looked up first, and that may have to wait too.
const countStarting = ref(false);
const countText = computed(() => {
  const c = count.value;
  if (c === null) return null;
  if (c.state === "running") {
    return c.expected === null ? t("transfer.counting", c.read) : t("transfer.counting_of", c.read, c.expected);
  }
  if (c.state === "cancelled") return t("transfer.count_cancelled", c.read);
  if (c.state === "failed") return t("transfer.count_failed", c.message ?? "");
  return null;
});

function stopCountPolling(): void {
  clearInterval(countTimer);
  countTimer = undefined;
}

/** Take a count status for the chat shown; once it is no longer running, the preview reads what it counted. */
function takeCount(next: CountStatus | undefined): void {
  if (next === undefined || next.chat !== from.value) return;
  count.value = next;
  if (next.state === "running") return;
  stopCountPolling();
  void loadPreview();
}

async function askCountAll(): Promise<void> {
  if (from.value === null || counting.value) return;
  const chat = from.value;
  countStarting.value = true;
  takeCount(await guard(() => countStart(chat), true));
  countStarting.value = false;
  if (!counting.value || countTimer !== undefined) return;
  countTimer = setInterval(() => {
    void guard(countStatus, false).then(takeCount);
  }, 500);
}

async function cancelCount(): Promise<void> {
  takeCount(await guard(countCancel, true));
}

/**
 * Ask the counts again. The counts shown stay while the answer is out (aria-busy says they are being refreshed), so
 * the checkbox the user just changed keeps its place and focus; only a current answer replaces them. A current answer
 * that fails marks them out of date: the checkboxes stay (focus is kept), their counts and the summary go.
 */
async function loadPreview(): Promise<void> {
  const asked = ++previewAsked;
  if (from.value === null) {
    info.value = null;
    previewStale.value = false;
    loadingPreview.value = false;
    return;
  }
  const chat = from.value;
  const current = (): boolean => asked === previewAsked;
  loadingPreview.value = true;
  // The default is every type ticked; keep the choice while the same chat stays selected.
  const dest = to.value ?? undefined;
  const result = await guard(
    () => preview(chat, ticked.value, copyWithoutLabel.value, limits.value, dest),
    false,
    current,
  );
  if (!current()) return;
  loadingPreview.value = false;
  previewStale.value = result === undefined;
  if (result) info.value = result;
  // The open list follows the selection.
  if (showList.value) void loadList(false);
}

// The list view: one line per unit of the plan, for the selection of the preview. Opened on request.
async function loadList(byUser: boolean): Promise<void> {
  const asked = ++listAsked;
  if (from.value === null) return;
  if (ticked.value.length === 0) {
    // Nothing ticked is nothing to list (the app refuses a plan with no type).
    listing.value = null;
    loadingList.value = false;
    return;
  }
  const chat = from.value;
  const dest = to.value ?? undefined;
  loadingList.value = true;
  const result = await guard(
    () => planList(chat, ticked.value, copyWithoutLabel.value, limits.value, dest),
    byUser,
    () => asked === listAsked,
  );
  if (asked !== listAsked) return;
  loadingList.value = false;
  listing.value = result ?? listing.value;
}

function toggleList(): void {
  showList.value = !showList.value;
  if (showList.value) void loadList(true);
  else listAsked += 1;
}

/** A type's checkbox label: its name, with the count and size while they are current. */
function kindLabel(k: PreviewInfo["kinds"][number]): string {
  const name = t(`content.${k.kind}`);
  if (previewStale.value) return name;
  const size = t("common.bytes", k.bytes);
  return partial.value ? t("transfer.kind_at_least", name, k.count, size) : `${name}: ${k.count} (${size})`;
}

function selectChat(): void {
  // Another chat is the user's new choice: an error about the old one (say, not in your chats) is over.
  clearError();
  // The counts shown belong to the old chat.
  info.value = null;
  listing.value = null;
  previewStale.value = false;
  // A count of the old chat stops (what it read is kept for when the chat is picked again).
  if (counting.value) void guard(countCancel, false);
  stopCountPolling();
  count.value = null;
  // The default is every type (nothing is moved before Start); a saved choice, an empty one too, returns.
  ticked.value = loadTicked();
  void loadPreview();
}

const TICKED_KEY = "tgferry.ticked";
// A Record, so a new content type in the generated union fails the type check until it is listed here.
const ALL_KINDS = Object.keys({
  text: true,
  photo: true,
  video: true,
  document: true,
  voice_note: true,
  audio: true,
  sticker_gif: true,
  link: true,
  poll_or_location: true,
  other: true,
} satisfies Record<ContentType, true>) as ContentType[];

/** The last ticked types, kept in this browser profile (a convenience: no storage gives none). */
function loadTicked(): ContentType[] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(TICKED_KEY) ?? "null");
    return Array.isArray(saved) ? (saved.filter((k) => typeof k === "string") as ContentType[]) : [...ALL_KINDS];
  } catch {
    return [...ALL_KINDS];
  }
}

function setTicked(kinds: ContentType[]): void {
  ticked.value = kinds;
  try {
    localStorage.setItem(TICKED_KEY, JSON.stringify(kinds));
  } catch {
    // Not saved; the choice still works for this run.
  }
  void loadPreview();
}

function toggleKind(kind: ContentType, on: boolean): void {
  setTicked(on ? [...ticked.value, kind] : ticked.value.filter((k) => k !== kind));
}

/** Tick every type that has messages (a type with none stays off), or clear them all. */
function tickAll(on: boolean): void {
  setTicked(on ? (info.value?.kinds ?? []).filter((k) => previewStale.value || k.count > 0).map((k) => k.kind) : []);
}

// Optional deletion: off until the user asks, then an explicit tick with the count shown.
const deleteInfo = ref<DeleteInfo | null>(null);
const deleteResult = ref<DeleteResult | null>(null);
const deleteError = ref<ApiError | null>(null);
const deleteConfirmed = ref(false);
const deleting = ref(false);

// Both steps read the whole source chat: show how far they are while the call is out.
const deleteStep = ref<DeleteStatus | null>(null);
let deleteTimer: ReturnType<typeof setInterval> | undefined;
watch(deleting, (busy) => {
  clearInterval(deleteTimer);
  deleteStep.value = null;
  if (!busy) return;
  deleteTimer = setInterval(() => {
    // A missed poll is no error of the step itself; the next one tries again.
    void deleteStatus().then(
      (s) => {
        if (deleting.value) deleteStep.value = s;
      },
      () => undefined,
    );
  }, 500);
});
onBeforeUnmount(() => clearInterval(deleteTimer));
const deleteWait = computed(() =>
  countdown("transfer.countdown", deleteStep.value?.resume_at_ms ?? null, now.value),
);
const deleteText = computed(() => {
  const s = deleteStep.value;
  if (!s) return null;
  if (s.reading !== null) return t("transfer.delete.reading", s.reading);
  return s.total > 0 ? t("transfer.delete.progress", s.deleted, s.total) : null;
});
async function stopDelete(): Promise<void> {
  try {
    await deleteCancel();
  } catch (e) {
    deleteError.value = toApiError(e);
  }
}

async function checkDelete(): Promise<void> {
  if (deleting.value) return;
  deleteError.value = null;
  deleteResult.value = null;
  deleteConfirmed.value = false;
  deleting.value = true;
  try {
    deleteInfo.value = await deletePreview();
  } catch (e) {
    deleteError.value = toApiError(e);
  } finally {
    deleting.value = false;
  }
}

async function runDelete(): Promise<void> {
  if (!deleteInfo.value || !deleteConfirmed.value || deleting.value) return;
  deleteError.value = null;
  deleting.value = true;
  try {
    deleteResult.value = await deleteRun(deleteInfo.value.count);
    deleteInfo.value = null;
    deleteConfirmed.value = false;
  } catch (e) {
    deleteError.value = toApiError(e);
  } finally {
    deleting.value = false;
  }
}

// Start shows a spinner (aria-busy) while its call is out and ignores a second click or Enter until the answer is in.
const starting = ref(false);
async function start(): Promise<void> {
  if (starting.value) return;
  starting.value = true;
  try {
    reportSaved.value = null;
    reportError.value = null;
    await run(() => transferStart(
      from.value ?? 0,
      to.value ?? 0,
      ticked.value,
      copyWithoutLabel.value,
      limits.value,
      pagedState.value,
      autoContinue.value,
    ));
  } finally {
    starting.value = false;
  }
}

async function saveReport(): Promise<void> {
  if (savingReport.value) return;
  savingReport.value = true;
  reportSaved.value = null;
  reportError.value = null;
  try {
    reportSaved.value = (await reportSave(reportName.value)).path;
  } catch (e) {
    reportError.value = toApiError(e);
  } finally {
    savingReport.value = false;
  }
}
const poll = (): Promise<void> => run(transferStatus, false);

watch([copyWithoutLabel, since, until, maxMessages, maxMegabytes], () => void loadPreview());
watch(from, selectChat);
// A new run (or a reset) makes the old report message and error stale.
watch(ended, (now) => {
  if (!now) {
    reportSaved.value = null;
    reportError.value = null;
  }
});

// The position follows the choice, and what a run that starts, ends or is reset leaves behind.
watch([from, to, ticked, since, until, searchText, state], () => void loadPosition());

// Both chats picked: the user's next step is step 3, so focus moves there (its legend is read out).
const whatStep = ref<HTMLFieldSetElement | null>(null);
watch(to, async (id) => {
  clearError();
  // The files already in the destination change the counts (and the list).
  void loadPreview();
  if (id === null) return;
  await nextTick();
  whatStep.value?.focus();
});

onMounted(() => {
  void poll();
  timer = setInterval(() => {
    now.value = Date.now();
    if (running.value) void poll();
  }, 500);
});
onBeforeUnmount(() => {
  clearInterval(timer);
  stopCountPolling();
});
</script>

<template>
  <section>
    <UiPageHeader :title="header.title" :subtitle="header.subtitle" />
    <ErrorBox v-if="error" :error="error" :focus="errorByUser" />
    <form class="card" @submit.prevent="start">
      <fieldset class="step">
        <legend>{{ t("transfer.step.from") }}</legend>
        <ChatPicker id="from" v-model="source" :label="fromLabel" :exclude="to" :disabled="running" :remembered="lastFrom" autofocus />
        <ChatOverviewCard v-if="from !== null" :chat="from" />
      </fieldset>
      <fieldset v-if="source" class="step">
        <legend>{{ t("transfer.step.to") }}</legend>
        <ChatPicker id="to" v-model="target" :label="toLabel" :exclude="from" :disabled="running" :remembered="lastTo" autofocus destination />
        <p class="muted">{{ t("transfer.to.help") }}</p>
      </fieldset>

      <fieldset v-if="source && target" ref="whatStep" class="step" tabindex="-1">
        <legend>{{ t("transfer.step.what") }}</legend>
        <p class="muted">{{ t("transfer.dry_run") }}</p>
        <p v-if="loadingPreview" class="muted" role="status">{{ t("common.loading") }}</p>
        <ReadWait :active="loadingPreview || loadingList || countStarting" />
        <p v-if="countText" class="muted" :role="countWait ? 'timer' : 'status'">
          {{ countWait ?? countText }}
          <button v-if="counting" type="button" @click="cancelCount">{{ t("transfer.count_cancel") }}</button>
        </p>
        <p v-if="partial && !counting" class="muted">
          {{ t("transfer.partial") }}
          <button type="button" :disabled="running || loadingPreview" @click="askCountAll">
            {{ t("transfer.count_all") }}
          </button>
        </p>
        <div v-if="info" role="group" aria-labelledby="kinds-label" :aria-busy="loadingPreview">
          <p id="kinds-label" class="muted">{{ t("transfer.kinds") }}</p>
          <p>
            <button type="button" :disabled="running" @click="tickAll(true)">{{ t("transfer.kinds_all") }}</button>
            <button type="button" :disabled="running || ticked.length === 0" @click="tickAll(false)">
              {{ t("transfer.kinds_none") }}
            </button>
          </p>
          <p v-if="ticked.length === 0" class="muted" role="status">{{ t("transfer.kinds_pick") }}</p>
          <label v-for="k in info.kinds" :key="k.kind" class="check">
            <input
              type="checkbox"
              :checked="ticked.includes(k.kind)"
              :disabled="running || (!previewStale && k.count === 0)"
              @change="toggleKind(k.kind, ($event.target as HTMLInputElement).checked)"
            />
            {{ kindLabel(k) }}
          </label>
        </div>
        <div role="group" aria-labelledby="range-label" aria-describedby="range-help">
          <p id="range-label" class="muted">{{ t("transfer.range") }}</p>
          <p id="range-help" class="muted">{{ t("transfer.range.help") }}</p>
          <div class="fields">
            <div>
              <label for="since">{{ t("transfer.since") }}</label>
              <input
                id="since"
                v-model="since"
                type="date"
                :class="{ empty: !since }"
                :max="until || undefined"
                :disabled="running"
              />
            </div>
            <div>
              <label for="until">{{ t("transfer.until") }}</label>
              <input
                id="until"
                v-model="until"
                type="date"
                :class="{ empty: !until }"
                :min="since || undefined"
                :disabled="running"
              />
            </div>
          </div>
        </div>
        <div role="group" aria-labelledby="caps-label" aria-describedby="caps-help">
          <p id="caps-label" class="muted">{{ t("transfer.caps") }}</p>
          <p id="caps-help" class="muted">{{ t("transfer.caps.help") }}</p>
          <div class="fields">
            <div>
              <label for="max-messages">{{ t("transfer.max_messages") }}</label>
              <input
                id="max-messages"
                v-model.lazy="maxMessages"
                type="number"
                min="1"
                step="1"
                inputmode="numeric"
                :disabled="running || paged"
              />
            </div>
            <div>
              <label for="max-megabytes">{{ t("transfer.max_megabytes") }}</label>
              <input
                id="max-megabytes"
                v-model.lazy="maxMegabytes"
                type="number"
                min="0"
                step="any"
                inputmode="decimal"
                :disabled="running || paged"
              />
            </div>
          </div>
        </div>
        <div role="group" aria-labelledby="paged-label" aria-describedby="paged-help">
          <p id="paged-label" class="muted">{{ t("transfer.paged") }}</p>
          <p id="paged-help" class="muted">{{ t("transfer.paged.help") }}</p>
          <div class="fields">
            <div>
              <label for="page-size">{{ t("transfer.page_size") }}</label>
              <input
                id="page-size"
                v-model.lazy="pageSize"
                type="number"
                min="20"
                step="1"
                inputmode="numeric"
                :disabled="running"
              />
            </div>
            <div>
              <label for="search-text">{{ t("transfer.search") }}</label>
              <input id="search-text" v-model="searchText" type="search" :disabled="running" />
            </div>
          </div>
          <p id="position-help" class="muted">{{ t("transfer.position.help") }}</p>
          <p v-if="positionText" class="position">{{ positionText }}</p>
          <p v-if="position && position.moved > 0" class="muted">{{ t("transfer.position.moved", position.moved) }}</p>
          <label class="check">
            <input
              v-model="restart"
              type="checkbox"
              :disabled="running || !paged"
              :aria-describedby="paged ? undefined : 'restart-why'"
            />
            {{ t("transfer.restart") }}
          </label>
          <p v-if="!paged" id="restart-why" class="muted">{{ t("transfer.restart.why") }}</p>
        </div>
        <div role="group" aria-labelledby="paging-label" aria-describedby="paging-help">
          <p id="paging-label" class="muted">{{ t("transfer.paging") }}</p>
          <p id="paging-help" class="muted">{{ t("transfer.paging.help") }}</p>
          <label for="page-size">{{ t("transfer.page_size") }}</label>
          <input
            id="page-size"
            v-model.lazy="pageSize"
            type="number"
            min="20"
            step="1"
            inputmode="numeric"
            :disabled="running"
          />
          <label for="search-text">{{ t("transfer.search") }}</label>
          <input id="search-text" v-model.lazy="search" type="search" autocomplete="off" :disabled="running" />
          <label class="check">
            <input id="restart" v-model="restart" type="checkbox" :disabled="running" />
            {{ t("transfer.restart") }}
          </label>
        </div>
        <label class="check">
          <input v-model="copyWithoutLabel" type="checkbox" :disabled="running" />
          {{ t("transfer.copy_without_label") }}
        </label>
      </fieldset>

      <div v-if="info && target && !previewStale" class="card" aria-live="polite">
        <p v-if="info.restricted">
          <strong>{{ t("transfer.mode.copy") }}</strong> - {{ t("transfer.mode.restricted") }}
        </p>
        <p v-else-if="info.mode === 'copy'">
          <strong>{{ t("transfer.mode.copy") }}</strong> - {{ t("transfer.mode.by_choice") }}
        </p>
        <p v-else>
          <strong>{{ t("transfer.mode.forward") }}</strong> - {{ t("transfer.mode.forward_help") }}
        </p>
        <p v-if="info.selected === 0" class="muted">
          {{ hasLimits ? t("transfer.range.nothing") : t("transfer.nothing") }}
        </p>
        <p v-else>{{ t("transfer.selected", info.selected, t("common.bytes", info.selected_bytes)) }}</p>
        <p v-if="info.albums > 0">{{ t("transfer.albums", info.albums, info.album_items) }}</p>
        <p v-if="info.expired > 0 || info.duplicates > 0" class="muted">
          {{ t("transfer.left_out", info.expired, info.duplicates) }}
        </p>
        <p v-if="info.at_destination > 0" class="muted">{{ t("transfer.at_destination", info.at_destination) }}</p>
        <p v-if="info.skipped_by_limit > 0" class="muted">{{ t("transfer.by_limit", info.skipped_by_limit) }}</p>
        <template v-if="info.selected > 0">
          <button type="button" class="with-icon" :aria-expanded="showList" aria-controls="plan-list" @click="toggleList">
            <AppIcon name="book" />
            {{ showList ? t("transfer.list.hide") : t("transfer.list.show") }}
          </button>
          <div v-if="showList" id="plan-list" :aria-busy="loadingList">
            <p v-if="loadingList && !listing" class="muted" role="status">{{ t("common.loading") }}</p>
            <template v-if="listing">
              <p class="muted">{{ t("transfer.list.title", listing.units) }}</p>
              <ul class="plan-list" tabindex="0" :aria-label="t('transfer.list.title', listing.units)">
                <li v-for="(line, i) in listing.lines" :key="i">{{ line }}</li>
              </ul>
              <p v-if="listing.more > 0" class="muted">{{ t("transfer.list.more", listing.more) }}</p>
              <p v-if="!listing.complete" class="muted">{{ t("transfer.list.partial") }}</p>
            </template>
          </div>
        </template>
      </div>

      <label class="check">
        <input v-model="autoContinue" type="checkbox" :disabled="running" />
        {{ t("transfer.auto_continue") }}
      </label>
      <div class="actions">
        <button class="primary with-icon" type="submit" :disabled="running || !ready || canResume" :aria-busy="starting">
          <AppIcon name="play" /> {{ t("transfer.start") }}
        </button>
        <button type="button" class="with-icon" :disabled="!running" @click="run(transferPause)">
          <AppIcon name="pause" /> {{ t("transfer.pause") }}
        </button>
        <button type="button" class="with-icon" :disabled="!canResume" @click="run(transferResume)">
          <AppIcon name="play" /> {{ t("transfer.resume") }}
        </button>
        <button type="button" class="with-icon" :disabled="!running" @click="run(transferCancel)">
          {{ t("transfer.cancel") }}
        </button>
        <button type="button" class="with-icon" :disabled="running" @click="run(transferReset)">
          <AppIcon name="reset" /> {{ t("transfer.reset") }}
        </button>
      </div>
    </form>
    <!-- A timer is not read out every second; the state below says once that it waits. -->
    <p v-if="waitText" class="card" role="timer">{{ waitText }}</p>
    <p v-if="atRisk" class="error with-icon" role="alert"><AppIcon name="alert" /> {{ t("transfer.at_risk") }}</p>
    <p v-if="waitsText" class="muted">{{ waitsText }}</p>
    <div v-if="status" class="card" role="status" :aria-busy="running">
      <p>
        <strong>{{ t(status.reading === null ? `transfer.state.${status.state}` : "transfer.phase.reading") }}</strong>
      </p>
      <!-- While the source is read the total is not known: the bar moves without a value, next to the count. -->
      <template v-if="status.reading !== null">
        <progress aria-labelledby="progress-text"></progress>
        <p id="progress-text">{{ t("transfer.reading", status.reading) }}</p>
      </template>
      <template v-else>
        <progress aria-labelledby="progress-text" :value="status.done" :max="Math.max(status.total, 1)"></progress>
        <p id="progress-text">{{ t("transfer.progress", status.done, status.total) }}</p>
      </template>
      <p v-if="running && status.reading_page !== null" class="muted">
        {{ t("transfer.reading_page", status.reading_page) }}
      </p>
      <p v-if="running && status.reading_destination !== null" class="muted">
        {{ t("transfer.reading_destination", status.reading_destination) }}
      </p>
      <p v-if="status.chunk !== null" class="muted">
        {{
          status.chunks === null
            ? t("transfer.chunk", status.chunk)
            : t("transfer.chunk_of", status.chunk, status.chunks)
        }}
      </p>
      <ul v-if="status.kinds.length > 0" class="muted" :aria-label="byKindLabel">
        <li v-for="k in status.kinds" :key="k.kind">
          {{ t("transfer.kind_progress", t(`content.${k.kind}`), k.done, k.total) }}
        </li>
      </ul>
      <p class="muted">
        {{ t("transfer.forwarded", status.forwarded) }}, {{ t("transfer.reuploaded", status.reuploaded) }},
        {{ t("transfer.failed", status.failed) }}
      </p>
      <p v-if="status.bytes_total > 0" class="muted">
        {{ t("transfer.size", t("common.bytes", status.bytes_done), t("common.bytes", status.bytes_total)) }}
      </p>
      <p v-if="running && (status.file?.total ?? 0) > 0 && status.file" class="muted">
        {{
          t(
            status.file.uploading ? "transfer.file_sending" : "transfer.file_fetching",
            t("common.bytes", status.file.done),
            t("common.bytes", status.file.total),
          )
        }}
      </p>
      <p v-if="running && status.speed_bps > 0" class="muted">
        {{ t("transfer.speed", t("common.speed", status.speed_bps)) }}
        <template v-if="status.eta_seconds !== null">
          - {{ t("transfer.eta", clock(status.eta_seconds)) }}
        </template>
      </p>
      <p v-if="status.elapsed_seconds > 0" class="muted">{{ t("transfer.elapsed", clock(status.elapsed_seconds)) }}</p>
      <p v-for="line in skippedLines(status, t)" :key="line" class="muted">{{ line }}</p>
      <p v-if="status.already_done > 0" class="muted">{{ t("transfer.already", status.already_done) }}</p>
      <p v-if="status.message" class="muted">{{ status.message }}</p>
      <p v-if="status.state !== 'idle'">
        <CopyButton :text="reportText" :label="reportLabel" />
      </p>
    </div>

    <form v-if="ended" class="card" @submit.prevent="saveReport">
      <ErrorBox v-if="reportError" :error="reportError" focus />
      <label for="report-name">{{ t("transfer.report.name") }}</label>
      <input id="report-name" v-model="reportName" type="text" autocomplete="off" spellcheck="false" />
      <p class="muted">{{ t("transfer.report.help") }}</p>
      <button type="submit" class="with-icon" :disabled="savingReport || reportName.trim() === ''" :aria-busy="savingReport">
        <AppIcon name="folder" /> {{ t("transfer.report.save") }}
      </button>
      <p v-if="reportSaved" role="status">{{ t("transfer.report.saved", reportSaved) }}</p>
    </form>

    <form v-if="state === 'finished'" class="card" @submit.prevent="runDelete">
      <h2>{{ t("transfer.delete.title") }}</h2>
      <p class="muted">{{ t("transfer.delete.help") }}</p>
      <ErrorBox v-if="deleteError" :error="deleteError" focus />
      <button type="button" :disabled="deleting" :aria-busy="deleting" @click="checkDelete">
        {{ t("transfer.delete.check") }}
      </button>
      <template v-if="deleting">
        <button type="button" @click="stopDelete">{{ t("transfer.delete.stop") }}</button>
        <p v-if="deleteText" role="status">{{ deleteText }}</p>
        <p v-if="deleteWait" role="timer">{{ deleteWait }}</p>
      </template>
      <template v-if="deleteInfo">
        <p v-if="deleteInfo.count === 0" class="muted">{{ t("transfer.delete.none") }}</p>
        <template v-else>
          <p aria-live="polite">{{ t("transfer.delete.count", deleteInfo.count, deleteInfo.title) }}</p>
          <label class="check">
            <input v-model="deleteConfirmed" type="checkbox" />
            {{ t("transfer.delete.confirm") }}
          </label>
          <button type="submit" class="danger with-icon" :disabled="!deleteConfirmed || deleting" :aria-busy="deleting">
            <AppIcon name="trash" /> {{ t("transfer.delete.run", deleteInfo.count) }}
          </button>
        </template>
      </template>
      <p v-if="deleteResult" aria-live="polite">
        {{ t("transfer.delete.done", deleteResult.deleted, deleteResult.requested) }}
        <span v-if="deleteResult.failed > 0">{{ t("transfer.delete.left", deleteResult.failed) }}</span>
      </p>
    </form>
  </section>
</template>
