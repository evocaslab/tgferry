// Texts that leave the app through a copy button: the error details and the transfer report.
// The rule: only fields that are named here are copied (never "the whole object"), and the free text is scrubbed of
// anything that looks like a phone number or an api hash, so a secret that slipped into a message does not travel
// to a chat, a ticket or a clipboard manager. The backend already keeps secrets out of `ApiError.message`; this is
// the second wall.
import type { ApiError, TransferStatus } from "./api/generated";

/** The build, as the About line shows it. */
export interface BuildInfo {
  version: string;
  commit: string;
  build_date?: string;
}

/** A `+` number, or digits grouped by spaces, dashes or brackets (nine digits or more). Chat ids stay readable. */
const PHONE = /\+\d[\d\s().-]{6,}\d|\d[\d\s().-]{7,}\d(?=[\s.,;:)]|$)/g;
/** An ungrouped phone: 11 or 12 digits, or 10 starting with 0. Telegram ids are at most 10 digits or 13 (`-100...`). */
const PLAIN_PHONE = /(?<![\d-])(?:0\d{9}|\d{11,12})(?!\d)/g;
/** A 32 character hex run: the shape of an api hash. */
const HASH = /\b[0-9a-fA-F]{32,}\b/g;
/** `api_hash=...`, `password: ...`, `code=...`: a named secret and its value. */
const NAMED = /\b(api[_-]?hash|api[_-]?id|password|passwd|2fa|secret|session|phone|code)\b\s*[:=]\s*\S+/gi;

/** `text` without anything that looks like a phone number, an api hash or a named secret. */
export function scrub(text: string): string {
  return text
    .replace(NAMED, (_m, name: string) => `${name}=[hidden]`)
    .replace(HASH, "[hidden]")
    .replace(PHONE, (m) => (m.startsWith("+") || (/\D/.test(m) && m.replace(/\D/g, "").length >= 9) ? "[hidden]" : m))
    .replace(PLAIN_PHONE, "[hidden]");
}

/** The text behind "Copy details" of an error: code, message, version and commit. Nothing else. */
export function buildErrorDetails(error: Pick<ApiError, "code" | "message">, build: BuildInfo | null): string {
  const lines = [`error: ${scrub(error.code)}`, `message: ${scrub(error.message)}`];
  if (build) {
    lines.push(`version: ${build.version}`, `commit: ${build.commit}`);
    if (build.build_date) lines.push(`build date: ${build.build_date}`);
  }
  return lines.join("\n");
}

/** The text behind "Copy details" of the About tab: version, commit, build date and the mode. No folders (they hold
 * the user name) and nothing else. */
export function buildAboutDetails(info: {
  version: string;
  commit: string;
  build_date: string;
  demo: boolean;
  real_client: boolean;
}): string {
  return [
    `version: ${info.version}`,
    `commit: ${info.commit}`,
    `build date: ${info.build_date}`,
    `real client: ${info.real_client ? "yes" : "no"}`,
    `demo account: ${info.demo ? "yes" : "no"}`,
  ].join("\n");
}

/** What the plan left out: one line for each reason that has a count. */
export function skippedLines(
  status: TransferStatus,
  t: (key: string, ...args: (string | number)[]) => string,
): string[] {
  const reasons = [
    ["transfer.skipped_repeated", status.skipped_repeated],
    ["transfer.skipped_expired", status.skipped_expired],
    ["transfer.skipped_present", status.skipped_present],
  ] as const;
  return reasons.filter(([, count]) => count > 0).map(([key, count]) => t(key, count));
}

/** The final report of a transfer as plain text, in the language of `t`. */
export function buildReport(
  status: TransferStatus,
  t: (key: string, ...args: (string | number)[]) => string,
  build: BuildInfo | null,
): string {
  const lines = [
    t(`transfer.state.${status.state}`),
    t("transfer.progress", status.done, status.total),
    `${t("transfer.forwarded", status.forwarded)}, ${t("transfer.reuploaded", status.reuploaded)}, ${t("transfer.failed", status.failed)}`,
  ];
  lines.push(...skippedLines(status, t));
  if (status.already_done > 0) lines.push(t("transfer.already", status.already_done));
  if (status.message) lines.push(scrub(status.message));
  if (build) lines.push(`${build.version} (${build.commit})`);
  return lines.join("\n");
}
