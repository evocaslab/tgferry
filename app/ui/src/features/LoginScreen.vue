<script setup lang="ts">
import { UiPageHeader } from "@evocaslab/ui/pages";
import { computed, onMounted, ref, watch } from "vue";
import type { AccountStatus, ApiError, CredentialsInfo } from "../api/generated";
import {
  account,
  credentials,
  loginCode,
  loginPassword,
  loginPhone,
  logout,
  saveCredentials,
  saveSettings,
  settings,
  toApiError,
} from "../api/queries";
import { openGuide } from "../guideLink";
import { t } from "../i18n";
import AppIcon from "./AppIcon.vue";
import ErrorBox from "./ErrorBox.vue";

const info = ref<CredentialsInfo | null>(null);
const status = ref<AccountStatus | null>(null);
const loading = ref(true);
const error = ref<ApiError | null>(null);
const apiId = ref("");
const apiHash = ref("");
const phone = ref("");
// One field per step: the login code and the 2FA password never share a field, so a password typed for one step can
// never show up (in clear text) in the code field of the next one.
const code = ref("");
const password = ref("");
const stay = ref(true);
// Masked at first; the reveal button toggles it, and a submit hides it again (form-fields practice).
const showHash = ref(false);
const showSecret = ref(false);
const showPassword = computed(() => t("common.show_password"));
const hidePassword = computed(() => t("common.hide_password"));
const header = computed(() => ({ title: t("login.title"), subtitle: t("login.intro") }));

const state = computed(() => status.value?.state ?? "logged_out");

/** Forget what was typed in the secret fields and mask the password again. */
function clearSecrets(): void {
  code.value = "";
  password.value = "";
  showSecret.value = false;
}
// A step change (code sent, password needed, back to the phone, logged in) starts with empty secret fields.
watch(state, clearSecrets);

// The error box takes focus only for an action the user ran (save, send, sign out), not for the load on open.
const errorByUser = ref(false);
const localOnlyLogout = ref(false);
const errorMessage = computed(() => (localOnlyLogout.value ? t("login.logout.local_only") : undefined));

async function run(action: () => Promise<unknown>, byUser = true): Promise<void> {
  error.value = null;
  localOnlyLogout.value = false;
  try {
    await action();
  } catch (e) {
    error.value = toApiError(e);
    errorByUser.value = byUser;
  }
  status.value = await account().catch(() => status.value);
}

async function refresh(): Promise<void> {
  loading.value = true;
  await run(async () => {
    info.value = await credentials();
    stay.value = (await settings()).stay_logged_in;
  }, false);
  loading.value = false;
}

const saveStay = (): Promise<void> =>
  run(async () => {
    // v-model has flipped the box already: a save that fails puts it back.
    const wanted = stay.value;
    try {
      stay.value = (await saveSettings(wanted)).stay_logged_in;
    } catch (e) {
      stay.value = !wanted;
      throw e;
    }
  });

// Save shows a spinner (aria-busy) while its call is out and ignores a second click or Enter until the answer is in.
const saving = ref(false);
async function save(): Promise<void> {
  if (saving.value) return;
  saving.value = true;
  try {
    await run(async () => {
      showHash.value = false;
      info.value = await saveCredentials(Number(apiId.value), apiHash.value);
      apiHash.value = "";
    });
  } finally {
    saving.value = false;
  }
}

// A second click or Enter while the code is being asked for would make Telegram send two codes.
const sendingPhone = ref(false);
async function sendPhone(): Promise<void> {
  if (sendingPhone.value) return;
  sendingPhone.value = true;
  try {
    await run(async () => {
      clearSecrets();
      await loginPhone(phone.value);
    });
  } finally {
    sendingPhone.value = false;
  }
}
/** Send the code; the field is emptied after every try, so a retry starts from a clean field. */
const sendCode = (): Promise<void> =>
  run(async () => {
    const typed = code.value;
    code.value = "";
    await loginCode(typed);
  });
/** Send the 2FA password; it leaves the field (and memory of the form) at once, whatever the answer. */
const sendPassword = (): Promise<void> =>
  run(async () => {
    showSecret.value = false;
    const typed = password.value;
    password.value = "";
    await loginPassword(typed);
  });
const signOut = async (): Promise<void> => {
  await run(async () => {
    clearSecrets();
    await logout();
  });
  if (
    error.value !== null &&
    status.value?.state === "logged_out" &&
    (error.value.code === "telegram" || error.value.code === "flood_wait")
  ) {
    localOnlyLogout.value = true;
  }
};

onMounted(refresh);
</script>

<template>
  <section>
    <UiPageHeader :title="header.title" :subtitle="header.subtitle" />
    <p><button type="button" @click="openGuide('why-two')">{{ t("login.why") }}</button></p>
    <p v-if="loading" class="muted">{{ t("common.loading") }}</p>
    <ErrorBox v-if="error" :error="error" :focus="errorByUser" :message="errorMessage" />

    <form class="card" @submit.prevent="save">
      <h2>{{ t("login.api.title") }}</h2>
      <p class="muted">{{ t("login.api.help") }}</p>
      <p><button type="button" @click="openGuide('keys')">{{ t("login.api.guide") }}</button></p>
      <p v-if="info?.configured" class="ok">{{ t("login.api.saved", info.api_id ?? 0) }}</p>
      <p v-else>{{ t("login.api.missing") }}</p>
      <label for="api-id">{{ t("login.api.id") }}</label>
      <input id="api-id" v-model="apiId" inputmode="numeric" autocomplete="off" />
      <label for="api-hash">{{ t("login.api.hash") }}</label>
      <span class="reveal-field">
        <input id="api-hash" v-model="apiHash" :type="showHash ? 'text' : 'password'" autocomplete="off" spellcheck="false" />
        <button
          type="button"
          class="icon-button"
          :aria-label="showHash ? hidePassword : showPassword"
          :title="showHash ? hidePassword : showPassword"
          :aria-pressed="showHash"
          aria-controls="api-hash"
          @click="showHash = !showHash"
        >
          <AppIcon :name="showHash ? 'eye-off' : 'eye'" />
        </button>
      </span>
      <p>
<button class="primary" type="submit" :disabled="!apiId || !apiHash" :aria-busy="saving">
          {{ t("login.api.save") }}
        </button>
</p>
    </form>

    <div class="card">
      <h2>{{ t("login.account") }}</h2>
      <p>{{ t(`login.state.${state}`) }}</p>
      <p v-if="state !== 'logged_in'">
        <button type="button" @click="openGuide('login')">{{ t("login.guide") }}</button>
      </p>
      <form v-if="state === 'logged_out'" @submit.prevent="sendPhone">
        <label for="phone">{{ t("login.phone") }}</label>
        <input id="phone" v-model="phone" type="tel" autocomplete="off" />
        <button class="primary" type="submit" :disabled="!phone" :aria-busy="sendingPhone">{{ t("login.phone.send") }}</button>
      </form>
      <form v-else-if="state === 'password_needed'" key="password-step" @submit.prevent="sendPassword">
        <label for="login-password">{{ t("login.password") }}</label>
        <span class="reveal-field">
          <input
            id="login-password"
            key="login-password"
            v-model="password"
            name="password"
            :type="showSecret ? 'text' : 'password'"
            autocomplete="current-password"
            spellcheck="false"
          />
          <button
            type="button"
            class="icon-button"
            :aria-label="showSecret ? hidePassword : showPassword"
            :title="showSecret ? hidePassword : showPassword"
            :aria-pressed="showSecret"
            aria-controls="login-password"
            @click="showSecret = !showSecret"
          >
            <AppIcon :name="showSecret ? 'eye-off' : 'eye'" />
          </button>
        </span>
        <button class="primary" type="submit" :disabled="!password">{{ t("login.password.send") }}</button>
      </form>
      <form v-else-if="state !== 'logged_in'" key="code-step" @submit.prevent="sendCode">
        <label for="login-code">{{ t("login.code") }}</label>
        <input
          id="login-code"
          key="login-code"
          v-model="code"
          name="one-time-code"
          type="text"
          inputmode="numeric"
          autocomplete="one-time-code"
          spellcheck="false"
        />
        <button class="primary" type="submit" :disabled="!code">{{ t("login.code.send") }}</button>
      </form>
      <label class="check">
        <input v-model="stay" type="checkbox" @change="saveStay" />
        {{ t("login.stay") }}
      </label>
      <p class="muted">{{ t("login.stay.help") }}</p>
      <button v-if="state !== 'logged_out'" type="button" @click="signOut">
        {{ t("login.logout") }}
      </button>
    </div>
  </section>
</template>
