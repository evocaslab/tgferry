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

  it("links https addresses only and escapes markup", () => {
    const html = renderMarkdown("<https://my.telegram.org> and <script>alert(1)</script>");
    expect(html).toContain('<a href="https://my.telegram.org"');
    expect(html).not.toContain("<script>");
  });

  it("puts a copy button after each code value when asked, with the text escaped", () => {
    const html = renderMarkdown("Title: `Media & \"Move\"`", { copyLabel: "Copy" });
    expect(html).toContain("<code>Media &amp; &quot;Move&quot;</code>");
    expect(html).toContain('<button type="button" class="code-copy" data-copy="Media &amp; &quot;Move&quot;"');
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
