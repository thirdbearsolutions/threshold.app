// The Markdown view's marks, tested on rendered HTML without a browser.
//
// Run with: npm test

import { test } from "node:test";
import assert from "node:assert/strict";
import { changesOf, isMarkdown, proseText, renderMarkdown, renderProse, renderProseInline, resolveRepoPath } from "./markdown.ts";
import type { DiffFile } from "./api.ts";

function file(header: string, lines: [" " | "+" | "-", string][]): DiffFile {
  const kind = { " ": "context", "+": "added", "-": "removed" } as const;
  return {
    old_path: "doc.md",
    new_path: "doc.md",
    status: "modified",
    hunks: [{ header, lines: lines.map(([k, content]) => ({ kind: kind[k], content })) }],
    additions: lines.filter(([k]) => k === "+").length,
    deletions: lines.filter(([k]) => k === "-").length,
  };
}

const none = { changed: new Set<number>(), removedBefore: new Map<number, number>() };

test("markdown files are recognised by extension", () => {
  assert.ok(isMarkdown("docs/README.md"));
  assert.ok(isMarkdown("NOTES.markdown"));
  assert.ok(!isMarkdown("src/main.ts"));
  assert.ok(!isMarkdown(null));
});

test("changes are counted in new-side lines, and removals keyed to the line after", () => {
  const f = file("@@ -1,5 +1,4 @@", [[" ", "a"], ["+", "A2"], [" ", "b"], ["-", "c"], ["-", "d"], [" ", "e"]]);
  const c = changesOf(f);
  assert.deepEqual([...c.changed], [2]);
  assert.deepEqual([...c.removedBefore], [[4, 2]]);
});

test("a changed paragraph is marked and an untouched one is not", () => {
  const src = "# Title\n\nFirst para.\n\nSecond para.\n";
  const html = renderMarkdown(src, { changed: new Set([5]), removedBefore: new Map() });
  assert.match(html, /<p class="md-changed">Second para\.<\/p>/);
  assert.match(html, /<p>First para\.<\/p>/);
  assert.match(html, /<h1>Title<\/h1>/);
});

test("a changed item in a tight list marks the item, once", () => {
  const src = "- one\n- two\n- three\n";
  const html = renderMarkdown(src, { changed: new Set([2]), removedBefore: new Map() });
  assert.equal((html.match(/md-changed/g) ?? []).length, 1);
  assert.match(html, /<li class="md-changed">two<\/li>/);
});

test("a changed item in a loose list marks its paragraph, not the item too", () => {
  const src = "- one\n\n- two\n";
  const html = renderMarkdown(src, { changed: new Set([3]), removedBefore: new Map() });
  assert.equal((html.match(/md-changed/g) ?? []).length, 1);
  assert.match(html, /<p class="md-changed">two<\/p>/);
});

test("lines removed between blocks mark the block after, with a count", () => {
  const src = "Kept.\n\nAfter.\n";
  const html = renderMarkdown(src, { changed: new Set(), removedBefore: new Map([[3, 4]]) });
  assert.match(html, /<p class="md-removed" data-removed="4">After\.<\/p>/);
});

test("lines removed from the end of the file mark the last block as followed by a removal", () => {
  const html = renderMarkdown("Only.\n", { changed: new Set(), removedBefore: new Map([[2, 3]]) });
  assert.match(html, /class="md-removed md-removed-after" data-removed="3"/);
});

test("a line removed from inside a paragraph marks the paragraph changed", () => {
  const html = renderMarkdown("one\ntwo\nthree\n", { changed: new Set(), removedBefore: new Map([[2, 1]]) });
  assert.match(html, /<p class="md-changed">/);
});

test("a changed code fence keeps its language class and carries the mark", () => {
  const src = "```rust\nfn main() {}\n```\n";
  const html = renderMarkdown(src, { changed: new Set([2]), removedBefore: new Map() });
  assert.match(html, /<div class="md-changed"><pre><code class="language-rust">/);
});

test("a noted line marks its block with the line to jump to", () => {
  const html = renderMarkdown("a\n\nb\n", none, [3]);
  assert.match(html, /<p class="md-noted" data-note-line="3">b<\/p>/);
});

test("raw HTML is escaped, and images become their alt text", () => {
  const html = renderMarkdown('<script>alert(1)</script>\n\n![a diagram](https://example.com/x.png)\n', none);
  assert.ok(!html.includes("<script>"));
  assert.ok(!html.includes("<img"));
  assert.match(html, /\[image: a diagram\]/);
});

test("a line rewritten in place is a change, not a change plus a removal", () => {
  const f = file("@@ -1,3 +1,3 @@", [[" ", "a"], ["-", "old"], ["+", "new"], [" ", "c"]]);
  const c = changesOf(f);
  assert.deepEqual([...c.changed], [2]);
  assert.equal(c.removedBefore.size, 0);
});

test("a pure removal just before a tight list item marks that item", () => {
  const html = renderMarkdown("Intro.\n\n- one\n- two\n", { changed: new Set(), removedBefore: new Map([[4, 1]]) });
  assert.match(html, /<li class="md-removed" data-removed="1">two<\/li>/);
});

test("an image in the repo is marked for the view to show; one on the web is not", () => {
  const html = renderMarkdown("![overview](world-overview.png)\n\n![remote](https://example.com/x.png)\n", none);
  assert.match(html, /data-local-src="world-overview.png"/);
  assert.equal((html.match(/data-local-src/g) ?? []).length, 1);
});

test("an image path resolves against the document's directory and cannot leave the repo", () => {
  assert.equal(resolveRepoPath("docs/design/README.md", "world-overview.png"), "docs/design/world-overview.png");
  assert.equal(resolveRepoPath("docs/design/README.md", "./example/rooms/cove.png"), "docs/design/example/rooms/cove.png");
  assert.equal(resolveRepoPath("docs/design/README.md", "../img/a%20b.png"), "docs/img/a b.png");
  assert.equal(resolveRepoPath("docs/README.md", "/assets/logo.png"), "assets/logo.png");
  assert.equal(resolveRepoPath("README.md", "../../etc/passwd"), null);
});

test("a message renders emphasis, lists, inline code, fenced code, quotes, tables and links", () => {
  const html = renderProse("**Short answer:** yes.\n\n- one `a.ts`\n- two\n\n```css\n.a { color: red; }\n```\n\n> quoted\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\nSee https://example.com/x and [the PR](https://example.com/pr/1).");
  assert.match(html, /<strong>Short answer:<\/strong> yes\./);
  assert.match(html, /<li>one <code>a\.ts<\/code><\/li>/);
  assert.match(html, /<pre><code class="language-css">\.a \{ color: red; \}\n<\/code><\/pre>/);
  assert.match(html, /<blockquote>\s*<p>quoted<\/p>/);
  assert.match(html, /<table>[\s\S]*<td>1<\/td>/);
  assert.match(html, /<a href="https:\/\/example\.com\/x">https:\/\/example\.com\/x<\/a>/);
  assert.match(html, /<a href="https:\/\/example\.com\/pr\/1">the PR<\/a>/);
});

test("raw HTML in a message is escaped, and a script link is not a link", () => {
  const html = renderProse("<img src=x onerror=alert(1)> <b>bold</b>\n\n[x](javascript:alert(1))");
  assert.doesNotMatch(html, /<img|<b>|<script/);
  assert.match(html, /&lt;img src=x onerror=alert\(1\)&gt;/);
  assert.doesNotMatch(html, /href="javascript:/);
});

test("a line break in a message is kept, as a hand-wrapped message expects", () => {
  assert.match(renderProse("first line\nsecond line"), /first line<br>\s*second line/);
  // A Markdown file keeps Markdown's own rule.
  assert.doesNotMatch(renderMarkdown("first line\nsecond line", none), /<br>/);
});

test("plain text reads as it did before", () => {
  assert.equal(renderProse("Doesn't this ask storage about every book?").trim(), "<p>Doesn't this ask storage about every book?</p>");
});

test("a one-line piece renders inline, with no paragraph around it", () => {
  assert.equal(renderProseInline("Irreversible: `os.remove` runs **once**"), "Irreversible: <code>os.remove</code> runs <strong>once</strong>");
});

test("a clipped preview is the words without the Markdown", () => {
  assert.equal(proseText("**Yes.** Once per `book card`:\n\n- twenty at most\n- [cached](https://example.com)\n\n```py\nx = 1\n```"), "Yes. Once per book card: twenty at most cached x = 1");
  assert.equal(proseText("plain words"), "plain words");
});

test("a clipped preview keeps punctuation against the word before it", () => {
  assert.equal(proseText("**Irreversible**: see [the doc](https://example.com). (Not *this*.)"), "Irreversible: see the doc. (Not this.)");
});

test("a file name is not a web link; an address with its scheme is", () => {
  const html = renderProse("see main.rs, run.sh, README.md and www.example.org, or https://example.com/a and <mailto:a@example.com>");
  assert.equal((html.match(/<a /g) ?? []).length, 2);
  assert.match(html, /href="https:\/\/example\.com\/a"/);
  assert.match(html, /href="mailto:a@example\.com"/);
  assert.doesNotMatch(renderMarkdown("Edit main.rs and README.md.", none), /<a /);
});
