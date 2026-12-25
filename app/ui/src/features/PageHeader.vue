<script setup lang="ts">
// The top of a screen in the shared kit's page layout: the `h1`, what the screen is for and at most one main action.
// Plain markup over `@evocaslab/ui/static/pages.css` (the classes of the kit's `UiPageHeader`): the Vue template is only
// exported from the kit's main entry, which needs Vuetify and vue-router.
defineProps<{ title: string; subtitle: string; action?: string | undefined }>();
const emit = defineEmits<{ action: [] }>();
</script>

<template>
  <header class="ui-page__header">
    <div class="ui-page__titlebar">
      <div class="ui-page__heading">
        <h1 class="ui-page__title">{{ title }}</h1>
        <p class="ui-page__subtitle">{{ subtitle }}</p>
      </div>
      <div v-if="action !== undefined" class="ui-page__actions">
        <button type="button" class="ui-action ui-action--primary ui-page__mainaction" @click="emit('action')">{{ action }}</button>
      </div>
    </div>
  </header>
</template>
