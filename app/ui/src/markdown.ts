// A tiny markdown renderer for the guide: headings, ordered and bullet lists (with wrapped lines, bullets nested under a
// number), paragraphs, **bold**, *italic*, `code`, <links>, [text](https links), `{#id}` anchors on headings. Output is escaped first, so the guide text can never inject markup.

export function escapeHtml(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

/** `copyLabel` set: every `code` span is followed by an icon button that carries its text in `data-copy` (the caller copies it). */
export interface RenderOptions {
  copyLabel?: string;
}

/** Marks `<placeholder>` parts of an escaped code text, so a copied command is not run with `<your-id>` in it. */
function markPlaceholders(escaped: string): string {
  return escaped.replace(/&lt;([^&\s][^&]*?)&gt;/g, '<mark class="placeholder">&lt;$1&gt;</mark>');
}

function hasPlaceholder(escaped: string): boolean {
  return /&lt;[^&\s][^&]*?&gt;/.test(escaped);
}

/** A fenced block is one command: shown whole, with one copy button; placeholders are marked and flagged. */
function codeBlock(lines: string[], options: RenderOptions): string {
  const escaped = escapeHtml(lines.join("\n"));
  const label = options.copyLabel;
  const flag = hasPlaceholder(escaped) ? ' data-placeholders="1"' : "";
  const button =
    label === undefined
      ? ""
      : `<button type="button" class="code-copy" data-copy="${escaped}"${flag} aria-label="${label}: ${escaped.split("\n")[0] ?? ""}">${label}</button>`;
  return `<div class="code-block"><pre><code>${markPlaceholders(escaped)}</code></pre>${button}</div>`;
}

const COPY_ICON =
  '<svg class="icon" aria-hidden="true" viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2"><rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15V5a2 2 0 0 1 2-2h10"/></svg>';
/** A value up to this long stays on one line with its copy button; a longer one may wrap. */
const NOWRAP_MAX = 20;

/** An escaped `code` value, with a small icon button after it when copying is asked for. */
function codeSpan(code: string, label: string | undefined): string {
  const element = `<code>${markPlaceholders(code)}</code>`;
  if (label === undefined) return element;
  const flag = hasPlaceholder(code) ? ' data-placeholders="1"' : "";
  const button = `<button type="button" class="code-copy icon-copy" data-copy="${code}"${flag} aria-label="${label}: ${code}" title="${label}">${COPY_ICON}</button>`;
  return `<span class="${code.length > NOWRAP_MAX ? "code-value" : "code-value nowrap"}">${element}${button}</span>`;
}

function link(href: string, text: string): string {
  return `<a href="${href}" target="_blank" rel="noopener noreferrer">${text}</a>`;
}

/** Bold, italic and links of an escaped text without code spans. Underscores stay: names like `api_id` use them. */
function emphasis(text: string): string {
  return text
    .replace(/\*\*(?!\s)(.+?)(?<!\s)\*\*/g, "<strong>$1</strong>")
    .replace(/(?<![*\p{L}\p{N}])\*(?![\s*])([^*]+?)(?<!\s)\*(?![*\p{L}\p{N}])/gu, "<em>$1</em>");
}

function inline(raw: string, options: RenderOptions): string {
  // Code spans and links are set aside first, so nothing inside them is read as markdown.
  const kept: string[] = [];
  const keep = (html: string): string => `\u0000${kept.push(html) - 1}\u0000`;
  const text = escapeHtml(raw.replace(/\u0000/g, ""))
    .replace(/`([^`]+)`/g, (_m, code: string) => keep(codeSpan(code, options.copyLabel)))
    .replace(/\[([^\]]+)\]\((https:\/\/[^\s)]+)\)/g, (_m, name: string, href: string) => keep(link(href, emphasis(name))))
    .replace(/&lt;(https:\/\/[^\s&]+)&gt;/g, (_m, href: string) => keep(link(href, href)));
  const put = (s: string): string => s.replace(/\u0000(\d+)\u0000/g, (_m, i: string) => put(kept[Number(i)] ?? ""));
  return put(emphasis(text));
}

interface Item {
  text: string[];
  /** Bullets indented under a numbered item: they stay inside it, so the numbering goes on. */
  sub: string[][];
}

export function renderMarkdown(md: string, options: RenderOptions = {}): string {
  const out: string[] = [];
  let fence: string[] | null = null;
  let list: "ul" | "ol" | null = null;
  let item: Item | null = null;
  let para: string[] = [];
  const closeItem = (): void => {
    if (item) {
      const sub = item.sub.map((s) => `<li>${inline(s.join(" "), options)}</li>`).join("\n");
      const nested = sub === "" ? "" : `\n<ul>\n${sub}\n</ul>`;
      out.push(`<li>${inline(item.text.join(" "), options)}${nested}</li>`);
    }
    item = null;
  };
  const closeList = (): void => {
    closeItem();
    if (list) out.push(`</${list}>`);
    list = null;
  };
  const flushPara = (): void => {
    if (para.length) out.push(`<p>${inline(para.join(" "), options)}</p>`);
    para = [];
  };
  for (const line of md.split("\n")) {
    if (/^\s*```/.test(line)) {
      if (fence === null) {
        flushPara();
        closeList();
        fence = [];
      } else {
        out.push(codeBlock(fence, options));
        fence = null;
      }
      continue;
    }
    if (fence !== null) {
      fence.push(line.trimEnd());
      continue;
    }
    const heading = /^(#{1,6})\s+(.*)$/.exec(line);
    const bullet = /^\s*-\s+(.*)$/.exec(line);
    const ordered = /^\s*(\d+)\.\s+(.*)$/.exec(line);
    const text = bullet?.[1] ?? ordered?.[2];
    const nested = bullet !== null && list === "ol" && item !== null && /^\s{2,}/.test(line);
    if (heading) {
      flushPara();
      closeList();
      const level = (heading[1] ?? "#").length;
      const anchor = /^(.*?)\s*\{#([a-z0-9-]+)\}\s*$/.exec(heading[2] ?? "");
      const id = anchor ? ` id="${anchor[2] ?? ""}"` : "";
      out.push(`<h${level}${id}>${inline(anchor ? (anchor[1] ?? "") : (heading[2] ?? ""), options)}</h${level}>`);
    } else if (nested) {
      item?.sub.push([text ?? ""]);
    } else if (text !== undefined) {
      flushPara();
      closeItem();
      const kind = bullet ? "ul" : "ol";
      if (list !== kind) {
        closeList();
        // A list resumed after a code block keeps its own number.
        const first = ordered && ordered[1] !== "1" ? ` start="${ordered[1] ?? "1"}"` : "";
        out.push(`<${kind}${first}>`);
        list = kind;
      }
      item = { text: [text], sub: [] };
    } else if (item && /^\s+\S/.test(line)) {
      (item.sub.at(-1) ?? item.text).push(line.trim());
    } else if (line.trim() === "") {
      flushPara();
      closeList();
    } else {
      closeList();
      para.push(line.trim());
    }
  }
  if (fence !== null) out.push(codeBlock(fence, options));
  flushPara();
  closeList();
  return out.join("\n");
}
