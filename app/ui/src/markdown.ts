// A tiny markdown renderer for the guide: headings, ordered and bullet lists (with wrapped lines), paragraphs,
// `code`, <links>, `{#id}` anchors on headings. Output is escaped first, so the guide text can never inject markup.

export function escapeHtml(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

/** `copyLabel` set: every `code` span is followed by a button that carries its text in `data-copy` (the caller copies it). */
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

function inline(raw: string, options: RenderOptions): string {
  const label = options.copyLabel;
  return escapeHtml(raw)
    .replace(/`([^`]+)`/g, (_m, code: string) =>
      label === undefined
        ? `<code>${markPlaceholders(code)}</code>`
        : `<code>${markPlaceholders(code)}</code><button type="button" class="code-copy" data-copy="${code}"${hasPlaceholder(code) ? ' data-placeholders="1"' : ""} aria-label="${label}: ${code}">${label}</button>`,
    )
    .replace(/&lt;(https:\/\/[^\s&]+)&gt;/g, '<a href="$1" target="_blank" rel="noopener noreferrer">$1</a>');
}

export function renderMarkdown(md: string, options: RenderOptions = {}): string {
  const out: string[] = [];
  let fence: string[] | null = null;
  let list: "ul" | "ol" | null = null;
  let item: string[] | null = null;
  let para: string[] = [];
  const closeItem = (): void => {
    if (item) out.push(`<li>${inline(item.join(" "), options)}</li>`);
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
    const ordered = /^\s*\d+\.\s+(.*)$/.exec(line);
    const text = (bullet ?? ordered)?.[1];
    if (heading) {
      flushPara();
      closeList();
      const level = (heading[1] ?? "#").length;
      const anchor = /^(.*?)\s*\{#([a-z0-9-]+)\}\s*$/.exec(heading[2] ?? "");
      const id = anchor ? ` id="${anchor[2] ?? ""}"` : "";
      out.push(`<h${level}${id}>${inline(anchor ? (anchor[1] ?? "") : (heading[2] ?? ""), options)}</h${level}>`);
    } else if (text !== undefined) {
      flushPara();
      closeItem();
      const kind = bullet ? "ul" : "ol";
      if (list !== kind) {
        closeList();
        out.push(`<${kind}>`);
        list = kind;
      }
      item = [text];
    } else if (item && /^\s+\S/.test(line)) {
      item.push(line.trim());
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
