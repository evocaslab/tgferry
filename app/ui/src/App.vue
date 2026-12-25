<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { feed } from "./activityFeed";
import { about } from "./api/queries";
import logo from "./assets/logo.svg";
import AboutScreen from "./features/AboutScreen.vue";
import ActivityBar from "./features/ActivityBar.vue";
import ActivityPanel from "./features/ActivityPanel.vue";
import AppIcon, { type IconName } from "./features/AppIcon.vue";
import GuideScreen from "./features/GuideScreen.vue";
import LoginScreen from "./features/LoginScreen.vue";
import TransferScreen from "./features/TransferScreen.vue";
import { guideTarget } from "./guideLink";
import { lang, setLang, t } from "./i18n";

const tabs = ["guide", "login", "transfer", "about"] as const;
type Tab = (typeof tabs)[number];
const TAB_ICONS: Record<Tab, IconName> = { guide: "book", login: "user", transfer: "swap", about: "info" };
const tab = ref<Tab>("guide");
const demo = ref<boolean | null>(null);
const realClient = ref(false);
const versionLine = ref("");

onMounted(async () => {
  const info = await about().catch(() => null);
  demo.value = info?.demo ?? false;
  realClient.value = info?.real_client ?? false;
  versionLine.value = info?.version_line ?? "";
});

// The status bar and the activity panel: what the backend is doing, its errors and waits (R-2611291501-efba).
const activityOpen = ref(false);
const activityBar = ref<InstanceType<typeof ActivityBar> | null>(null);
async function closeActivity(): Promise<void> {
  activityOpen.value = false;
  await nextTick();
  activityBar.value?.focus();
}
function toggleActivity(): void {
  if (activityOpen.value) void closeActivity();
  else activityOpen.value = true;
}
onMounted(() => feed.start());
onBeforeUnmount(() => feed.stop());

watch(guideTarget, (section) => {
  if (section) tab.value = "guide";
});

/** The guide's main action: open the login screen; its button is gone then, so the focus goes to the tab. */
async function openLogin(): Promise<void> {
  tab.value = "login";
  await nextTick();
  document.getElementById("tab-login")?.focus();
}

/** Arrow keys, Home and End move between the tabs; focus follows the selected tab (WAI-ARIA tabs pattern). */
async function onKey(e: KeyboardEvent, i: number): Promise<void> {
  const last = tabs.length - 1;
  const at =
    e.key === "ArrowRight" ? (i + 1) % tabs.length
    : e.key === "ArrowLeft" ? (i + last) % tabs.length
    : e.key === "Home" ? 0
    : e.key === "End" ? last
    : -1;
  const next = tabs[at];
  if (!next) return;
  e.preventDefault();
  tab.value = next;
  await nextTick();
  // By id, not a v-for ref array: Vue does not promise that array's order.
  document.getElementById(`tab-${next}`)?.focus();
}

/** "/" puts the caret in the first search field of the screen, unless the user is typing somewhere. */
function onSlash(e: KeyboardEvent): void {
  if (e.key !== "/" || e.ctrlKey || e.metaKey || e.altKey) return;
  const target = e.target as HTMLElement | null;
  if (target?.closest("input, textarea, select, [contenteditable='true']")) return;
  const field = document.querySelector<HTMLInputElement>("main input[type='search']:not(:disabled)");
  if (!field) return;
  e.preventDefault();
  field.focus();
}

// The bar sticks to the top unless it is a big part of the window (200 % text, a phone on its side): then it scrolls
// away with the page. --bar-h tells the CSS how much the sticky bar covers, so a focused control is scrolled clear of it.
const bar = ref<HTMLElement | null>(null);
const tall = ref(false);
function measureBar(): void {
  const height = bar.value?.offsetHeight ?? 0;
  tall.value = height > window.innerHeight * 0.4;
  document.documentElement.style.setProperty("--bar-h", tall.value ? "0px" : `${height}px`);
}
let barObserver: ResizeObserver | undefined;

onMounted(() => {
  document.addEventListener("keydown", onSlash);
  measureBar();
  window.addEventListener("resize", measureBar);
  if (bar.value && typeof ResizeObserver !== "undefined") {
    barObserver = new ResizeObserver(measureBar);
    barObserver.observe(bar.value);
  }
});
onBeforeUnmount(() => {
  document.removeEventListener("keydown", onSlash);
  window.removeEventListener("resize", measureBar);
  barObserver?.disconnect();
});
</script>

<template>
  <!-- The title, language and tabs stay at the top while the screen scrolls (R-2611211209-3cc1). -->
  <a class="skip" href="#main">{{ t("app.skip") }}</a>
  <header ref="bar" class="bar" :class="{ tall }">
    <div class="top">
      <p class="brand">
        <!-- Decorative: the title beside it names the app. The mark is a placeholder (assets/logo.svg). -->
        <img :src="logo" alt="" width="28" height="28" />
        {{ t("app.title") }}
      </p>
      <div>
        <label for="lang" class="muted">{{ t("app.lang") }}</label>
        <select id="lang" :value="lang" @change="setLang(($event.target as HTMLSelectElement).value === 'en' ? 'en' : 'ua')">
          <option value="ua">{{ t("lang.ua") }}</option>
          <option value="en">{{ t("lang.en") }}</option>
        </select>
      </div>
    </div>
    <nav role="tablist">
      <button
        v-for="(name, i) in tabs"
        :id="`tab-${name}`"
        :key="name"
        role="tab"
        aria-controls="panel"
        type="button"
        class="with-icon"
        :aria-selected="tab === name"
        :tabindex="tab === name ? 0 : -1"
        @click="tab = name"
        @keydown="onKey($event, i)"
      >
        <AppIcon :name="TAB_ICONS[name]" />
        {{ t(`tab.${name}`) }}
      </button>
    </nav>
    <ActivityBar ref="activityBar" :feed="feed" :open="activityOpen" @toggle="toggleActivity" />
  </header>
  <main id="main" tabindex="-1">
    <p v-if="demo === true" class="banner">{{ t("app.demo") }}</p>
    <p v-else-if="demo === false && !realClient" class="banner" role="status">{{ t("app.not_built") }}</p>
    <div id="panel" role="tabpanel" :aria-labelledby="`tab-${tab}`">
      <GuideScreen v-if="tab === 'guide'" @login="openLogin" />
      <LoginScreen v-else-if="tab === 'login'" />
      <TransferScreen v-else-if="tab === 'transfer'" />
      <AboutScreen v-else />
    </div>
    <ActivityPanel v-if="activityOpen" :feed="feed" @close="closeActivity" />
  </main>
  <footer v-if="versionLine" class="muted app-footer" data-testid="footer-version">
    {{ t("app.title") }} {{ versionLine }}
  </footer>
</template>
