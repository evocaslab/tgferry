import { describe, expect, it } from "vitest";
import { renderMarkdown } from "../src/markdown";

describe("renderMarkdown", () => {
  it("renders headings, paragraphs and code", () => {
    const html = renderMarkdown("# Title\n\nSome `code` here\nsecond line");
    expect(html).toContain("<h1>Title</h1>");
    expect(html).toContain("<p>Some <code>code</code> here second line</p>");
  });

  it("renders lists with wrapped lines", () => {
    const html = renderMarkdown("1. one\n   more\n2. two\n\n- a\n- b");
    expect(html).toContain("<ol>\n<li>one more</li>\n<li>two</li>\n</ol>");
    expect(html).toContain("<ul>\n<li>a</li>\n<li>b</li>\n</ul>");
  });

  it("renders bold, italic and named links, and leaves code and names with underscores alone", () => {
    expect(renderMarkdown("**x**")).toBe("<p><strong>x</strong></p>");
    expect(renderMarkdown("1. **Два ключі** (`api_id`)")).toContain("<li><strong>Два ключі</strong> (<code>api_id</code>)</li>");
    expect(renderMarkdown("an *important* api_id and 2 * 3 * 4")).toBe("<p>an <em>important</em> api_id and 2 * 3 * 4</p>");
    expect(renderMarkdown("[the *site*](https://my.telegram.org)")).toContain('rel="noopener noreferrer">the <em>site</em></a>');
    expect(renderMarkdown("[bad](javascript:alert(1))")).not.toContain("<a ");
    expect(renderMarkdown("`**x**`")).toBe("<p><code>**x**</code></p>");
  });

  it("keeps bullets under a number inside its item, so the numbering goes on", () => {
    const html = renderMarkdown("1. one\n2. two:\n   - a\n     wrapped\n   - b\n3. three");
    expect(html).toBe("<ol>\n<li>one</li>\n<li>two:\n<ul>\n<li>a wrapped</li>\n<li>b</li>\n</ul></li>\n<li>three</li>\n</ol>");
    expect(renderMarkdown("1. one\n\n```\nx\n```\n\n2. two")).toContain('<ol start="2">');
  });

  it("links https addresses only and escapes markup", () => {
    const html = renderMarkdown("<https://my.telegram.org> and <script>alert(1)</script>");
    expect(html).toContain('<a href="https://my.telegram.org"');
    expect(html).not.toContain("<script>");
  });

  it("puts a copy button after each code value when asked, with the text escaped", () => {
    const html = renderMarkdown("Title: `Media & \"Move\"`", { copyLabel: "Copy" });
    expect(html).toContain("<code>Media &amp; &quot;Move&quot;</code>");
    expect(html).toContain('<button type="button" class="code-copy icon-copy" data-copy="Media &amp; &quot;Move&quot;"');
    expect(html).toContain('aria-label="Copy: Media &amp; &quot;Move&quot;"');
    expect(renderMarkdown("`x`")).not.toContain("button");
  });

  it("marks <placeholder> parts of a code value and flags its button", () => {
    const html = renderMarkdown("Use `--from <id>`", { copyLabel: "Copy" });
    expect(html).toContain('<mark class="placeholder">&lt;id&gt;</mark>');
    expect(html).toContain('data-copy="--from &lt;id&gt;" data-placeholders="1"');
    expect(renderMarkdown("`plain`", { copyLabel: "Copy" })).not.toContain("data-placeholders");
  });

  it("renders a fenced block as one command with one copy button", () => {
    const md = "1. Run:\n\n```bash\ncd rust\ncargo run -- copy --from <id>\n```\n\nAfter.";
    const html = renderMarkdown(md, { copyLabel: "Copy" });
    expect(html).toContain('<div class="code-block"><pre><code>cd rust\ncargo run -- copy --from <mark');
    expect(html).toContain('data-copy="cd rust\ncargo run -- copy --from &lt;id&gt;" data-placeholders="1"');
    expect(html.match(/class="code-copy"/g)).toHaveLength(1);
    expect(html).toContain("<p>After.</p>");
    expect(renderMarkdown("```\n<b>x</b>\n```")).not.toContain("<b>x");
  });

  it("turns a {#id} suffix of a heading into an anchor", () => {
    expect(renderMarkdown("## Step 1 {#keys}")).toBe('<h2 id="keys">Step 1</h2>');
  });
});
