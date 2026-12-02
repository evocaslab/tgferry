<script setup lang="ts">
import { onMounted, ref } from "vue";
import type { AboutInfo, ApiError } from "../api/generated";
import { about, toApiError } from "../api/queries";
import { buildAboutDetails } from "../copyDetails";
import { t } from "../i18n";
import CopyButton from "./CopyButton.vue";
import ErrorBox from "./ErrorBox.vue";

/** Shown as text with a copy button: the webview has no permission to open links (capabilities/default.json). */
const SOURCE_URL = "https://github.com/evocaslab/tgferry";

const copyAllLabel = t("about.copy_all");
const copyAllWhat = t("about.copy_all_what");

const info = ref<AboutInfo | null>(null);
const error = ref<ApiError | null>(null);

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
    <h2>{{ t("about.title") }}</h2>
    <ErrorBox v-if="error" :error="error" />
    <p v-else-if="!info" class="muted">{{ t("common.loading") }}</p>
    <dl v-else>
      <dt>{{ t("about.version") }}</dt>
      <dd>
        <span data-testid="version-line">{{ info.version_line }}</span>
        <CopyButton :text="info.version_line" :what="t('about.version')" />
      </dd>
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
    <p v-if="info" class="muted" data-testid="disclaimer">{{ t("about.disclaimer") }}</p>
    <p v-if="info">
      <CopyButton :text="() => buildAboutDetails(info!)" :what="copyAllWhat" :label="copyAllLabel" />
    </p>
  </section>
</template>
