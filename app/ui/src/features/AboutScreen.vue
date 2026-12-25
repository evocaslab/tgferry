<script setup lang="ts">
import { UiAboutPanel } from "@evocaslab/ui/activity";
import { UiPageHeader } from "@evocaslab/ui/pages";
import { computed, onMounted, ref } from "vue";
import type { AboutInfo, ApiError } from "../api/generated";
import logo from "../assets/logo.svg";
import { about, toApiError } from "../api/queries";
import { buildAboutDetails } from "../copyDetails";
import { t } from "../i18n";
import CopyButton from "./CopyButton.vue";
import ErrorBox from "./ErrorBox.vue";

/** Shown as text with a copy button: the webview has no permission to open links (capabilities/default.json). */
const SOURCE_URL = "https://github.com/evocaslab/tgferry";

const copyAllLabel = t("about.copy_all");
const copyAllWhat = t("about.copy_all_what");
const header = computed(() => ({ title: t("about.title"), subtitle: t("about.subtitle") }));

const info = ref<AboutInfo | null>(null);
const error = ref<ApiError | null>(null);
const page = computed(() =>
  info.value === null ? undefined : { version: info.value.version, build: info.value.commit, date: info.value.build_date },
);

onMounted(async () => {
  try {
    info.value = await about();
  } catch (e) {
    error.value = toApiError(e);
  }
});
</script>

<template>
  <section>
    <UiPageHeader :title="header.title" :subtitle="header.subtitle" />
    <ErrorBox v-if="error" :error="error" />
    <p v-else-if="!info" class="muted">{{ t("common.loading") }}</p>
    <template v-else>
      <UiAboutPanel :brand="{ name: 'tgferry' }" :logo-src="logo" :page="page" detail="basic">
        <template #actions>
          <CopyButton :text="() => buildAboutDetails(info!)" :what="copyAllWhat" :label="copyAllLabel" />
        </template>
      </UiAboutPanel>
    <dl>
      <dt>{{ t("about.config") }}</dt>
      <dd><code>{{ info.config }}</code> <CopyButton :text="info.config" :what="t('about.config')" /></dd>
      <dt>{{ t("about.data") }}</dt>
      <dd><code>{{ info.data }}</code> <CopyButton :text="info.data" :what="t('about.data')" /></dd>
      <dt>{{ t("about.logs") }}</dt>
      <dd><code>{{ info.logs }}</code> <CopyButton :text="info.logs" :what="t('about.logs')" /></dd>
      <dt>{{ t("about.cache") }}</dt>
      <dd><code>{{ info.cache }}</code> <CopyButton :text="info.cache" :what="t('about.cache')" /></dd>
      <dt>{{ t("about.licence") }}</dt>
      <dd data-testid="licence">{{ t("about.licence_value") }}</dd>
      <dt>{{ t("about.source") }}</dt>
      <dd>
        <code>{{ SOURCE_URL }}</code> <CopyButton :text="SOURCE_URL" :what="t('about.source')" />
      </dd>
    </dl>
      <p class="muted" data-testid="disclaimer">{{ t("about.disclaimer") }}</p>
    </template>
  </section>
</template>
