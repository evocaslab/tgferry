// The query layer: one typed function per backend command. Screens import from here, never from the transport.
import type {
  AboutInfo,
  AccountStatus,
  ActivityPage,
  ChatOverview,
  ChatSearchResult,
  CredentialsInfo,
  ContentType,
  CountStatus,
  DeleteInfo,
  DeleteResult,
  DeleteStatus,
  Lang,
  PlanList,
  PreviewInfo,
  PreviewRequest,
  PreviewWait,
  ReportSaved,
  SavedPosition,
  SettingsInfo,
  TransferRequest,
  TransferStatus,
} from "../generated";
import { call } from "../transport";

export const about = (): Promise<AboutInfo> => call("about");
export const texts = async (lang: Lang): Promise<Record<string, string>> => (await call("texts", { lang })).entries;
export const guide = async (lang: Lang): Promise<string> => (await call("guide", { lang })).markdown;
export const credentials = (): Promise<CredentialsInfo> => call("credentials");
export const saveCredentials = (apiId: number, apiHash: string): Promise<CredentialsInfo> =>
  call("credentials_save", { api_id: apiId, api_hash: apiHash });
export const account = (): Promise<AccountStatus> => call("account");
export const loginPhone = (phone: string): Promise<AccountStatus> => call("login_phone", { phone });
export const loginCode = (secret: string): Promise<AccountStatus> => call("login_code", { secret });
export const loginPassword = (secret: string): Promise<AccountStatus> => call("login_password", { secret });
export const logout = (): Promise<AccountStatus> => call("logout");
export const settings = (): Promise<SettingsInfo> => call("settings");
export const saveSettings = (stayLoggedIn: boolean): Promise<SettingsInfo> =>
  call("settings_save", { stay_logged_in: stayLoggedIn });
/**
 * One picker answer: recent chats for an empty query, else a bounded search (the backend caches and limits it). `all`
 * lists every dialog of the account first (slower, kept a while), so an old chat such as a deleted account is found.
 */
export const chatSearch = (query: string, all = false, starred: number[] = []): Promise<ChatSearchResult> =>
  call("chat_search", { query, ...(all && { all }), ...(starred.length > 0 && { starred }) });
export const deletePreview = (): Promise<DeleteInfo> => call("delete_preview");
export const deleteRun = (confirmCount: number): Promise<DeleteResult> =>
  call("delete_run", { confirm_count: confirmCount });
/** How far a delete check or a deletion is; polled while one is out. */
export const deleteStatus = (): Promise<DeleteStatus> => call("delete_status");
export const deleteCancel = (): Promise<DeleteStatus> => call("delete_cancel");
/**
 * The optional limits of a transfer as the screen's fields give them (all text): the dates `YYYY-MM-DD` (UTC), the
 * most messages and the most megabytes. An empty or invalid field is no limit on that side.
 */
export interface TransferLimits {
  since: string;
  until: string;
  maxMessages?: string;
  maxMegabytes?: string;
  /** Messages per page of a copy by pages (empty: not paged). */
  pageSize?: string;
  /** Text to find in captions (empty: no search); a search copies by pages too. */
  search?: string;
  /** Ignore the saved place of a paged copy. */
  restart?: boolean;
}
const BYTES_PER_MB = 1024 * 1024;
const MAX_MESSAGES = 4_294_967_295;
/** A positive number from field text, or undefined (empty, zero, negative, not a number). */
function positive(text: string | undefined): number | undefined {
  const n = Number((text ?? "").trim());
  return Number.isFinite(n) && n > 0 ? n : undefined;
}
/** The request fields of the limits; exported for its test. */
export function limitFields(l: TransferLimits): Pick<PreviewRequest, "since" | "until" | "max_messages" | "max_bytes"> {
  const messages = positive(l.maxMessages);
  const megabytes = positive(l.maxMegabytes);
  return {
    ...(l.since ? { since: l.since } : {}),
    ...(l.until ? { until: l.until } : {}),
    ...(messages === undefined ? {} : { max_messages: Math.min(Math.floor(messages) || 1, MAX_MESSAGES) }),
    ...(megabytes === undefined ? {} : { max_bytes: Math.max(1, Math.round(megabytes * BYTES_PER_MB)) }),
  };
}
/** The paging fields of a transfer start; exported for its test. */
export function pagingFields(l: TransferLimits): Pick<TransferRequest, "page_size" | "search" | "restart"> {
  return pagedFields(l);
}
const NO_LIMITS: TransferLimits = { since: "", until: "" };
/** The dates of the limits only (the paged mode takes no caps). */
const dateFields = (l: TransferLimits): { since?: string; until?: string } => ({
  ...(l.since ? { since: l.since } : {}),
  ...(l.until ? { until: l.until } : {}),
});
/** The paged-copy fields as the screen gives them (text): the page size, the search text and the restart box. */
export interface PagedFields {
  pageSize?: string;
  search?: string;
  restart?: boolean;
}
/** The request fields of the paged mode; empty fields are absent, a bad page size is dropped. Exported for its test. */
export function pagedFields(p: PagedFields): { page_size?: number; search?: string; restart?: boolean } {
  const size = positive(p.pageSize);
  const search = (p.search ?? "").trim();
  const on = size !== undefined || search !== "";
  return {
    ...(size === undefined ? {} : { page_size: Math.min(Math.floor(size) || 1, MAX_MESSAGES) }),
    ...(search === "" ? {} : { search }),
    ...(on && p.restart ? { restart: true } : {}),
  };
}
/** The destination, once it is picked (the preview then counts the files already there). */
const toField = (to: number | undefined): { to?: number } => (to === undefined ? {} : { to });
/**
 * The dry run of a transfer. A long chat is read for a few seconds only (`complete` false: the counts are a lower
 * bound); `countStart` reads the whole history in the background. A chat read once is not read again.
 */
export const preview = (
  from: number,
  kinds: ContentType[],
  copyWithoutLabel: boolean,
  limits: TransferLimits = NO_LIMITS,
  to?: number,
): Promise<PreviewInfo> =>
  call("preview", {
    from,
    kinds,
    copy_without_label: copyWithoutLabel,
    ...limitFields(limits),
    ...toField(to),
  });
/** Whether a preview sits out a wait Telegram asked for; polled while one is out. */
export const previewWait = (): Promise<PreviewWait> => call("preview_wait");
/** Stop waiting: the waiting preview answers with the wait as its error. */
export const previewCancel = (): Promise<PreviewWait> => call("preview_cancel");
/** Count the whole history of a source chat in the background ("Count all"); poll `countStatus`. */
export const countStart = (chat: number): Promise<CountStatus> => call("count_start", { chat });
/** How far the background count got. */
export const countStatus = (): Promise<CountStatus> => call("count_status");
/** Stop the background count after the current page (what it read is kept). */
export const countCancel = (): Promise<CountStatus> => call("count_cancel");
/** The quick look at a chat: counts and its newest messages, without reading the history. */
export const chatOverview = (chat: number): Promise<ChatOverview> => call("chat_overview", { chat });
/** The plan as one line per unit, for the same selection (and destination) as the preview. */
export const planList = (
  from: number,
  kinds: ContentType[],
  copyWithoutLabel: boolean,
  limits: TransferLimits = NO_LIMITS,
  to?: number,
): Promise<PlanList> =>
  call("plan_list", { from, kinds, copy_without_label: copyWithoutLabel, ...limitFields(limits), ...toField(to) });
/** What is saved for a source and destination, for the same selection as a run. Reads a local file only. */
export const savedPosition = (
  from: number,
  to: number,
  kinds: ContentType[],
  limits: TransferLimits,
  search: string,
): Promise<SavedPosition> =>
  call("saved_position", {
    from,
    to,
    kinds,
    ...dateFields(limits),
    ...(search.trim() === "" ? {} : { search: search.trim() }),
  });
/** Save the report of the last ended transfer as `<fileName>` (.json or .csv) in the app's reports folder. */
export const reportSave = (fileName: string): Promise<ReportSaved> => call("report_save", { file_name: fileName });
export const transferStart = (
  from: number,
  to: number,
  kinds: ContentType[],
  copyWithoutLabel: boolean,
  limits: TransferLimits = NO_LIMITS,
  paged: PagedFields = {},
  autoContinue = true,
): Promise<TransferStatus> => {
  const fields = pagingFields({
    ...limits,
    pageSize: paged.pageSize?.trim() || limits.pageSize || "",
    search: paged.search?.trim() || limits.search || "",
    restart: paged.restart ?? limits.restart ?? false,
  });
  return call("transfer_start", {
    // On by default in the app too; sent only when the user turned it off.
    ...(autoContinue ? {} : { auto_continue: false }),
    from,
    to,
    kinds,
    copy_without_label: copyWithoutLabel,
    // A page size or a search reads the chat by pages; the backend refuses it together with a cap.
    ...(fields.page_size === undefined && fields.search === undefined
      ? limitFields(limits)
      : { ...dateFields(limits), ...fields }),
  });
};
export const transferPause = (): Promise<TransferStatus> => call("transfer_pause");
export const transferResume = (): Promise<TransferStatus> => call("transfer_resume");
/** Give the running or waiting transfer up; what was moved stays moved. */
export const transferCancel = (): Promise<TransferStatus> => call("transfer_cancel");
export const transferReset = (): Promise<TransferStatus> => call("transfer_reset");
export const transferStatus = (): Promise<TransferStatus> => call("transfer_status");
/** The activity events after `since` (0 for all kept), with the link state; the status bar polls it. */
export const activity = (since: number): Promise<ActivityPage> => call("activity", { since });
export { toApiError } from "../transport";
