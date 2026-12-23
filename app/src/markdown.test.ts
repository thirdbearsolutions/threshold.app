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

test("a slice of a hunk marks only its own changes", () => {
  const f = file("@@ -1,5 +1,5 @@", [[" ", "a"], ["+", "A2"], [" ", "b"], ["-", "c"], ["+", "C"], [" ", "e"]]);
  const first = changesOf(f, [{ index: 0, slice: [1, 2] }]);
  assert.deepEqual([...first.changed], [2]);
  assert.deepEqual([...first.removedBefore], []);
  assert.deepEqual(first.rewrites, []);
  const second = changesOf(f, [{ index: 0, slice: [4, 4] }]);
  assert.deepEqual([...second.changed], [4]);
  assert.deepEqual(second.rewrites.map((r) => [r.from, r.to, r.old]), [[4, 4, ["c"]]]);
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

const TABLE = "| field | default |\n| --- | --- |\n| one | 1 |\n| two | 2 |\n| three | 3 |\n";

test("an edited table row is marked on its first cell, and gains no cell", () => {
  const html = renderMarkdown(TABLE, { changed: new Set([4]), removedBefore: new Map() });
  assert.match(html, /<tr class="md-changed">\s*<td class="md-row-mark">two<\/td>\s*<td>2<\/td>\s*<\/tr>/);
  assert.equal((html.match(/md-row-mark/g) ?? []).length, 1);
  // Every row still has exactly two cells.
  for (const row of html.match(/<tr[\s\S]*?<\/tr>/g) ?? []) assert.equal((row.match(/<t[dh][ >]/g) ?? []).length, 2, row);
});

test("a row removed from a table is counted on the first cell of the row after it", () => {
  const html = renderMarkdown(TABLE, { changed: new Set(), removedBefore: new Map([[5, 2]]) });
  assert.match(html, /<tr class="md-removed" data-removed="2">\s*<td class="md-row-mark" data-removed="2">three<\/td>/);
});

test("an edited header row is marked on its first header cell", () => {
  const html = renderMarkdown(TABLE, { changed: new Set([1]), removedBefore: new Map() });
  assert.match(html, /<tr class="md-changed">\s*<th class="md-row-mark">field<\/th>/);
});

const AFTER = "| f | d |\n| --- | --- |\n| one | 1 |\n| two | 2 |\n\n## Next\n";

test("rows taken off the end of a table are marked on the table, not on what follows it", () => {
  const f = file("@@ -3,5 +3,4 @@", [[" ", "| one | 1 |"], [" ", "| two | 2 |"], ["-", "| three | 3 |"], [" ", ""], [" ", "## Next"]]);
  const html = renderMarkdown(AFTER, changesOf(f));
  assert.match(html, /<tr class="md-removed md-removed-after" data-removed="1">\s*<td class="md-row-mark" data-removed="1">two<\/td>/);
  assert.match(html, /<h2>Next<\/h2>/);
});

test("a paragraph removed after a table is still counted on the block that follows", () => {
  const f = file("@@ -3,6 +3,4 @@", [[" ", "| one | 1 |"], [" ", "| two | 2 |"], ["-", ""], ["-", "A paragraph."], [" ", ""], [" ", "## Next"]]);
  const html = renderMarkdown(AFTER, changesOf(f));
  assert.doesNotMatch(html, /<tr class/);
  assert.match(html, /<h2 class="md-removed" data-removed="2">Next<\/h2>/);
});

test("lines removed above a table are not shown as rows removed from it", () => {
  const f = file("@@ -1,5 +1,3 @@", [["-", "Gone."], ["-", ""], [" ", "| f | d |"], [" ", "| --- | --- |"], [" ", "| one | 1 |"]]);
  const html = renderMarkdown(AFTER, changesOf(f));
  assert.match(html, /<tr class="md-removed md-removed-text" data-removed="2">\s*<th class="md-row-mark" data-removed="2">f<\/th>/);
});

test("rows removed from the middle of a table are counted in rows", () => {
  const f = file("@@ -3,4 +3,2 @@", [[" ", "| one | 1 |"], ["-", "| gone | 0 |"], ["-", "| gone too | 0 |"], [" ", "| two | 2 |"]]);
  const html = renderMarkdown(AFTER, changesOf(f));
  assert.match(html, /<tr class="md-removed" data-removed="2">\s*<td class="md-row-mark" data-removed="2">two<\/td>/);
});

test("a change to the line that aligns a table's columns marks its header row", () => {
  const html = renderMarkdown("| f | d |\n| :---: | --- |\n| one | 1 |\n", { changed: new Set([2]), removedBefore: new Map() }, [2]);
  assert.match(html, /<tr class="md-changed md-noted" data-note-line="2">\s*<th style="text-align:center" class="md-note-host md-row-mark">f<\/th>/);
});

test("a noted row names the cell its note button goes in, and a noted paragraph names none", () => {
  const html = renderMarkdown(TABLE + "\nAfter.\n", none, [4, 7]);
  assert.match(html, /<tr class="md-noted" data-note-line="4">\s*<td class="md-note-host">two<\/td>/);
  assert.equal((html.match(/md-note-host/g) ?? []).length, 1);
  assert.match(html, /<p class="md-noted" data-note-line="7">After\.<\/p>/);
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

test("a file name is not a web link; an address that says it is one is", () => {
  const html = renderProse("see main.rs, run.sh, README.md, docs.example.com/setup, or https://example.com/a, www.example.org/b, <mailto:a@example.com> and someone@example.com");
  assert.equal((html.match(/<a /g) ?? []).length, 4);
  assert.match(html, /href="https:\/\/example\.com\/a"/);
  assert.match(html, /href="http:\/\/www\.example\.org\/b"/);
  assert.match(html, /href="mailto:a@example\.com"/);
  assert.match(html, /href="mailto:someone@example\.com"/);
  // The same in a Markdown file.
  assert.doesNotMatch(renderMarkdown("Edit main.rs and README.md.", none), /<a /);
  assert.match(renderMarkdown("See www.example.com/docs.", none), /<a href="http:\/\/www\.example\.com\/docs">/);
});

test("an edited paragraph marks the words that changed, not the whole paragraph", () => {
  const f = file("@@ -1,3 +1,3 @@", [[" ", "Intro."], [" ", ""], ["-", "Covers are kept on the local disk for now."], ["+", "Covers are kept in a **storage bucket** for now."]]);
  const html = renderMarkdown("Intro.\n\nCovers are kept in a **storage bucket** for now.\n", changesOf(f));
  assert.match(html, /<p class="md-changed">Covers are kept <del class="md-del">on the local disk<\/del> <ins class="md-ins">in a<\/ins> <strong><ins class="md-ins">storage bucket<\/ins><\/strong> for now\.<\/p>/);
});

test("a paragraph replaced by a different one gets no word marks", () => {
  const f = file("@@ -1 +1 @@", [["-", "Covers are kept on the local disk."], ["+", "Run the migration before deploying anything at all."]]);
  const html = renderMarkdown("Run the migration before deploying anything at all.\n", changesOf(f));
  assert.doesNotMatch(html, /md-ins|md-del/);
  assert.match(html, /<p class="md-changed">/);
});

test("a paragraph that is wholly new gets no word marks", () => {
  const f = file("@@ -1 +1,3 @@", [[" ", "Intro."], ["+", ""], ["+", "A new paragraph."]]);
  assert.doesNotMatch(renderMarkdown("Intro.\n\nA new paragraph.\n", changesOf(f)), /md-ins|md-del/);
});

test("an edited table cell and an edited list item mark their words", () => {
  const f = file("@@ -1,6 +1,6 @@", [
    [" ", "| setting | value |"], [" ", "| --- | --- |"],
    ["-", "| `COVERS_BUCKET` | the old covers bucket |"], ["+", "| `COVERS_BUCKET` | the new covers bucket |"],
    [" ", ""],
    ["-", "- run the one-off command twice"], ["+", "- run the one-off command once"],
  ]);
  const html = renderMarkdown("| setting | value |\n| --- | --- |\n| `COVERS_BUCKET` | the new covers bucket |\n\n- run the one-off command once\n", changesOf(f));
  assert.match(html, /<td>the <del class="md-del">old<\/del> <ins class="md-ins">new<\/ins> covers bucket<\/td>/);
  assert.match(html, /<code>COVERS_BUCKET<\/code>/);
  assert.match(html, /run the one-off command <del class="md-del">twice<\/del> <ins class="md-ins">once<\/ins>/);
});

test("a changed word in inline code marks the code; words dropped from the end are shown at the end", () => {
  const f = file("@@ -1 +1 @@", [["-", "Call `cover_path` for every book on the page today."], ["+", "Call `cover_key` for every book on the page."]]);
  const html = renderMarkdown("Call `cover_key` for every book on the page.\n", changesOf(f));
  assert.match(html, /<del class="md-del">cover_path<\/del> <code class="md-ins">cover_key<\/code>/);
  assert.match(html, /page\. <del class="md-del">today<\/del><\/p>/);
});

test("removed words are escaped, and re-wrapping a paragraph marks nothing", () => {
  const f = file("@@ -1 +1 @@", [["-", "Keep the b<script> tag out of every single page."], ["+", "Keep the tag out of every single page."]]);
  const html = renderMarkdown("Keep the tag out of every single page.\n", changesOf(f));
  assert.match(html, /<del class="md-del">b&lt;script<\/del>/);
  const wrap = file("@@ -1,2 +1,2 @@", [["-", "one two three four"], ["-", "five six"], ["+", "one two three"], ["+", "four five six"]]);
  assert.doesNotMatch(renderMarkdown("one two three\nfour five six\n", changesOf(wrap)), /md-ins|md-del/);
});

test("a wrapped paragraph with one line changed marks the words on that line, not the same words elsewhere", () => {
  const f = file("@@ -1,2 +1,2 @@", [[" ", "The store is on the local disk and it is slow."], ["-", "We hold forty files and more."], ["+", "We hold sixty files and more."]]);
  const html = renderMarkdown("The store is on the local disk and it is slow.\nWe hold sixty files and more.\n", changesOf(f));
  assert.match(html, /The store is on the local disk and it is slow\.\nWe hold <del class="md-del">forty<\/del> <ins class="md-ins">sixty<\/ins> files and more\./);
});

test("a sentence added to a paragraph marks that sentence, and no word it shares with the lines above", () => {
  const f = file("@@ -1,2 +1,3 @@", [[" ", "Covers live in the store, which is"], ["-", "fast enough for now."], ["+", "fast enough for now. Reads keep working"], ["+", "when the store is down."]]);
  const html = renderMarkdown("Covers live in the store, which is\nfast enough for now. Reads keep working\nwhen the store is down.\n", changesOf(f));
  assert.match(html, /Covers live in the store, which is\nfast enough for now\. <ins class="md-ins">Reads keep working<\/ins>\n<ins class="md-ins">when the store is down<\/ins>\./);
});

test("a word removed from the end of one list item stays in that item", () => {
  const f = file("@@ -1,2 +1,2 @@", [["-", "- alpha beta gamma delta"], ["-", "- one two three four"], ["+", "- alpha beta gamma"], ["+", "- one two three five"]]);
  const html = renderMarkdown("- alpha beta gamma\n- one two three five\n", changesOf(f));
  assert.match(html, /<li class="md-changed">alpha beta gamma <del class="md-del">delta<\/del><\/li>/);
  assert.match(html, /<li class="md-changed">one two three <del class="md-del">four<\/del> <ins class="md-ins">five<\/ins><\/li>/);
});

test("words removed from table cells are shown in the cells they were in, without the row's dividers", () => {
  const f = file("@@ -1,3 +1,3 @@", [[" ", "| a | b | c |"], [" ", "| - | - | - |"], ["-", "| keep one two | three four here | five six |"], ["+", "| keep one | three here | five six |"]]);
  const html = renderMarkdown("| a | b | c |\n| - | - | - |\n| keep one | three here | five six |\n", changesOf(f));
  assert.match(html, /<td class="md-row-mark">keep one <del class="md-del">two<\/del><\/td>\s*<td>three <del class="md-del">four<\/del> here<\/td>\s*<td>five six<\/td>/);
});

test("a change to a link's address alone marks no words; a change to its text marks the text", () => {
  const url = file("@@ -1 +1 @@", [["-", "See the [guide](https://example.com/docs/storage-v1) for the limits."], ["+", "See the [guide](https://example.com/docs/storage-v2) for the limits."]]);
  const a = renderMarkdown("See the [guide](https://example.com/docs/storage-v2) for the limits.\n", changesOf(url));
  assert.doesNotMatch(a, /md-ins|md-del/);
  assert.match(a, /<p class="md-changed">/);
  const words = file("@@ -1,2 +1,2 @@", [[" ", "When an upload fails, read the"], ["-", "[runbook](https://example.com/r) before retrying it."], ["+", "[upload runbook](https://example.com/r) before retrying it."]]);
  const b = renderMarkdown("When an upload fails, read the\n[upload runbook](https://example.com/r) before retrying it.\n", changesOf(words));
  assert.match(b, /When an upload fails, read the\n<a href="https:\/\/example\.com\/r"><ins class="md-ins">upload<\/ins> runbook<\/a>/);
});

test("a change of capital letter alone is not a change of words, and a block is marked changed once", () => {
  const f = file("@@ -1,2 +1,2 @@", [["-", "we keep the covers and"], ["-", "we keep the thumbnails too."], ["+", "We keep the covers and"], ["+", "We keep the thumbnails too."]]);
  const html = renderMarkdown("We keep the covers and\nWe keep the thumbnails too.\n", changesOf(f));
  assert.doesNotMatch(html, /md-ins|md-del/);
  assert.match(html, /<p class="md-changed">/);
});

test("a line removed from the middle of a paragraph is shown where it was", () => {
  const f = file("@@ -1,3 +1,2 @@", [[" ", "First line stays here."], ["-", "This sentence goes away."], [" ", "Last line stays too."]]);
  const html = renderMarkdown("First line stays here.\nLast line stays too.\n", changesOf(f));
  assert.match(html, /First line stays here\.\n<del class="md-del">This sentence goes away<\/del> Last line stays too\./);
});

test("a part of a dotted number that changed sits tight against it", () => {
  const f = file("@@ -1 +1 @@", [["-", "We ship version 1.2.3 of the tool today."], ["+", "We ship version 1.2.4 of the tool today."]]);
  assert.match(renderMarkdown("We ship version 1.2.4 of the tool today.\n", changesOf(f)), /1\.2\.<del class="md-del">3<\/del><ins class="md-ins">4<\/ins> of/);
});

test("underscore emphasis added to a word marks nothing, and does not misplace a later mark", () => {
  const a = file("@@ -1 +1 @@", [["-", "The tests for it are not optional, and that is final."], ["+", "The tests for it are _not_ optional, and that is final."]]);
  assert.doesNotMatch(renderMarkdown("The tests for it are _not_ optional, and that is final.\n", changesOf(a)), /md-ins|md-del/);
  const b = file("@@ -1 +1 @@", [["-", "It is _not_ fine to skip the slow tests, and not the fast ones either."], ["+", "It is _not_ fine to skip the heavy tests, and not the fast ones either."]]);
  assert.match(renderMarkdown("It is _not_ fine to skip the heavy tests, and not the fast ones either.\n", changesOf(b)), /skip the <del class="md-del">slow<\/del> <ins class="md-ins">heavy<\/ins> tests/);
});

test("a list item removed beside an edited one is not shown as words cut from it", () => {
  const f = file("@@ -1,3 +1,2 @@", [[" ", "- Replay overwritten changes."], ["-", "- Send the whole queue."], ["-", "- Detect conflicts at read time, always."], ["+", "- Detect conflicts at write time, always."]]);
  const html = renderMarkdown("- Replay overwritten changes.\n- Detect conflicts at write time, always.\n", changesOf(f));
  assert.doesNotMatch(html, /Send the whole queue/);
  assert.match(html, /<li class="md-changed">Detect conflicts at <del class="md-del">read<\/del> <ins class="md-ins">write<\/ins> time, always\.<\/li>/);
});

test("renumbering a list item is not a change of words", () => {
  const f = file("@@ -1,3 +1,4 @@", [[" ", "1. Write the change."], ["-", "2. Notify the other clients that are"], ["-", "   connected to the account."], ["+", "2. Update the counter."], ["+", "3. Notify the other clients that are"], ["+", "   connected to the account."]]);
  const html = renderMarkdown("1. Write the change.\n2. Update the counter.\n3. Notify the other clients that are\n   connected to the account.\n", changesOf(f));
  assert.doesNotMatch(html, /<del/);
});

test("a short cell or item replaced outright shows old then new; an emptied cell shows what it held", () => {
  const f = file("@@ -1,5 +1,5 @@", [
    [" ", "| key | value |"], [" ", "| --- | --- |"],
    ["-", "| timeout | 30 |"], ["+", "| timeout | 45 |"],
    ["-", "| retention | Then moved away |"], ["+", "| retention | |"],
    [" ", ""],
    ["-", "- green"], ["+", "- yellow"],
  ]);
  const html = renderMarkdown("| key | value |\n| --- | --- |\n| timeout | 45 |\n| retention | |\n\n- yellow\n", changesOf(f));
  assert.match(html, /<td class="md-row-mark">timeout<\/td>\s*<td><del class="md-del">30<\/del> <ins class="md-ins">45<\/ins><\/td>/);
  assert.match(html, /<td class="md-row-mark">retention<\/td>\s*<td> ?<del class="md-del">Then moved away<\/del><\/td>/);
  assert.match(html, /<li class="md-changed"><del class="md-del">green<\/del> <ins class="md-ins">yellow<\/ins><\/li>/);
});

test("a sentence deleted on its own line beside an edit is shown struck, not lost", () => {
  const f = file("@@ -1,4 +1,4 @@", [["-", "The cache is cleared hourly."], ["-", "Never delete the audit log by hand."], ["+", "The cache is cleared daily."], ["+", ""], [" ", "Deploys run on Tuesday."], ["+", "Rollbacks are manual."]]);
  const html = renderMarkdown("The cache is cleared daily.\n\nDeploys run on Tuesday.\nRollbacks are manual.\n", changesOf(f));
  assert.match(html, /cleared <del class="md-del">hourly\. Never delete the audit log by hand<\/del> <ins class="md-ins">daily<\/ins>\./);
  assert.match(html, /Deploys run on Tuesday\.\n<ins class="md-ins">Rollbacks are manual<\/ins>\./);
});

test("rows and items are compared with the ones they were, not the ones at the same position", () => {
  const rows = file("@@ -1,4 +1,4 @@", [[" ", "| k | v |"], [" ", "| - | - |"], ["-", "| retries | 3 |"], ["-", "| timeout | 30 |"], ["+", "| timeout | 60 |"], ["+", "| workers | 4 |"]]);
  const table = renderMarkdown("| k | v |\n| - | - |\n| timeout | 60 |\n| workers | 4 |\n", changesOf(rows));
  assert.match(table, /<td class="md-row-mark">timeout<\/td>\s*<td><del class="md-del">30<\/del> <ins class="md-ins">60<\/ins><\/td>/);
  assert.match(table, /<td class="md-row-mark">workers<\/td>\s*<td>4<\/td>/);
  assert.doesNotMatch(table, /retries/);

  const items = file("@@ -1,3 +1,3 @@", [["-", "- Install node"], ["-", "- Run npm install"], ["-", "- Start the server"], ["+", "- Run npm ci"], ["+", "- Start the dev server"], ["+", "- Open the browser"]]);
  const list = renderMarkdown("- Run npm ci\n- Start the dev server\n- Open the browser\n", changesOf(items));
  assert.match(list, /Run npm <del class="md-del">install<\/del> <ins class="md-ins">ci<\/ins>/);
  assert.match(list, /Start the <ins class="md-ins">dev<\/ins> server/);
  assert.match(list, /<li class="md-changed">Open the browser<\/li>/);
  assert.doesNotMatch(list, /Install node/);
});

test("a short passage keeps the words it kept", () => {
  const f = file("@@ -1 +1 @@", [["-", "- max retry count"], ["+", "- max worker threads"]]);
  assert.match(renderMarkdown("- max worker threads\n", changesOf(f)), /<li class="md-changed">max <del class="md-del">retry count<\/del> <ins class="md-ins">worker threads<\/ins><\/li>/);
});

test("an edit followed by something added still marks its words", () => {
  const para = file("@@ -1 +1,3 @@", [["-", "Covers are kept on the local disk for now."], ["+", "Covers are kept in a bucket for now."], ["+", ""], ["+", "A brand new paragraph follows here."]]);
  const a = renderMarkdown("Covers are kept in a bucket for now.\n\nA brand new paragraph follows here.\n", changesOf(para));
  assert.match(a, /kept <del class="md-del">on the local disk<\/del> <ins class="md-ins">in a bucket<\/ins> for now/);
  assert.match(a, /<p class="md-changed">A brand new paragraph follows here\.<\/p>/);
  const item = file("@@ -1 +1,2 @@", [["-", "- run the one-off command twice"], ["+", "- run the one-off command once"], ["+", "- then restart"]]);
  const b = renderMarkdown("- run the one-off command once\n- then restart\n", changesOf(item));
  assert.match(b, /command <del class="md-del">twice<\/del> <ins class="md-ins">once<\/ins>/);
  assert.match(b, /<li class="md-changed">then restart<\/li>/);
});

test("a sentence added to a short paragraph is marked as the addition it is", () => {
  const f = file("@@ -1 +1 @@", [["-", "Covers are kept on disk."], ["+", "Covers are kept on disk. They are copied to the bucket every night by a job that also prunes anything older than a month."]]);
  const html = renderMarkdown("Covers are kept on disk. They are copied to the bucket every night by a job that also prunes anything older than a month.\n", changesOf(f));
  assert.match(html, /Covers are kept on disk\. <ins class="md-ins">They are copied[^<]*older than a month<\/ins>\./);
});

test("an image's alt text, an address with brackets in it and an escaped underscore leave no stray mark", () => {
  const img = file("@@ -1 +1 @@", [["-", "See ![old diagram](a.png) for the flow of data."], ["+", "See ![new diagram](a.png) for the flow of data."]]);
  assert.doesNotMatch(renderMarkdown("See ![new diagram](a.png) for the flow of data.\n", changesOf(img)), /md-ins|md-del/);
  const url = file("@@ -1 +1 @@", [["-", "See [the notes](https://x.example/a_(b)/old-notes) for the full list of changes."], ["+", "See [the notes](https://x.example/a_(b)/new-notes) for the full list of changes."]]);
  assert.doesNotMatch(renderMarkdown("See [the notes](https://x.example/a_(b)/new-notes) for the full list of changes.\n", changesOf(url)), /md-ins|md-del/);
  const esc = file("@@ -1 +1 @@", [["-", "Set snake\\_case to true and run the job again today."], ["+", "Set camel\\_case to true and run the job again today."]]);
  assert.match(renderMarkdown("Set camel\\_case to true and run the job again today.\n", changesOf(esc)), /Set <del class="md-del">snake_case<\/del> <ins class="md-ins">camel_case<\/ins> to true/);
});

test("a wrapped line that begins with a number and a full stop is prose, not a list item", () => {
  const f = file("@@ -1,2 +1,2 @@", [[" ", "Open issues at the close of"], ["-", "2024. were 12 in March and in 2024 overall dropped by half."], ["+", "2024. were 15 in March and in 2024 overall rose by half."]]);
  const html = renderMarkdown("Open issues at the close of\n2024. were 15 in March and in 2024 overall rose by half.\n", changesOf(f));
  assert.match(html, /2024\. were <del class="md-del">12<\/del> <ins class="md-ins">15<\/ins> in March and in 2024 overall <del class="md-del">dropped<\/del> <ins class="md-ins">rose<\/ins> by half/);
});

test("a file edited on thousands of lines still renders promptly", () => {
  const n = 9000;
  const now = Array.from({ length: n }, (_, i) => `| key${i} | ${i % 3 ? "same" : "new"} value here |`);
  const lines: [" " | "+" | "-", string][] = [[" ", "| k | v |"], [" ", "| - | - |"]];
  now.forEach((l, i) => { if (i % 3) lines.push([" ", l]); else lines.push(["-", `| key${i} | old value here |`], ["+", l]); });
  const f = file(`@@ -1,${n + 2} +1,${n + 2} @@`, lines);
  const t = Date.now();
  const html = renderMarkdown(["| k | v |", "| - | - |", ...now].join("\n") + "\n", changesOf(f));
  assert.ok(Date.now() - t < 3000, `took ${Date.now() - t} ms`);
  assert.match(html, /<del class="md-del">old<\/del> <ins class="md-ins">new<\/ins> value here/);
});

test("with sources, each block names its lines and the line to ask about", () => {
  const src = "# Title\n\nFirst para.\n\n- one\n- two\n  still two\n";
  const file = { old_path: "a.md", new_path: "a.md", status: "modified", hunks: [{ header: "@@ -5,2 +5,3 @@", lines: [{ kind: "context", content: "- one" }, { kind: "removed", content: "- 2" }, { kind: "added", content: "- two" }, { kind: "added", content: "  still two" }] }] } as any;
  const changes = changesOf(file);
  assert.deepEqual([...changes.shown!], [5, 6, 7]);
  const html = renderMarkdown(src, changes, [], true);
  // A changed item asks about its first changed line, an unchanged one
  // the diff shows about itself.
  assert.match(html, /<li class="md-changed" data-src="6-7" data-at="6">/);
  assert.match(html, /<li data-src="5-5" data-at="5"/);
  // A passage the diff doesn't show has nowhere to sit.
  assert.match(html, /<p data-src="3-3">First para\.<\/p>/);
  assert.match(html, /<h1 data-src="1-1">Title<\/h1>/);
  // Off by default: the phone and older callers get the same HTML.
  assert.doesNotMatch(renderMarkdown(src, changes), /data-src/);
});

test("a code fence carries its source lines on its wrapper", () => {
  const src = "Text.\n\n```ts\nconst a = 1;\n```\n";
  const html = renderMarkdown(src, { changed: new Set([4]), removedBefore: new Map(), shown: new Set([4]) }, [], true);
  assert.match(html, /<div class="md-changed" data-src="3-5" data-at="4"><pre>/);
  // A new fence asks about its first line of code, not the fence itself.
  const added = renderMarkdown(src, { changed: new Set([3, 4, 5]), removedBefore: new Map(), shown: new Set([3, 4, 5]) }, [], true);
  assert.match(added, /data-src="3-5" data-at="4"/);
});

test("a parent item asks about its own line, not its child's", () => {
  const src = "- parent\n  - child\n  - kid2\n";
  const html = renderMarkdown(src, { changed: new Set([3]), removedBefore: new Map(), shown: new Set([2, 3]) }, [], true);
  assert.match(html, /<li data-src="1-3">parent/, "its own line isn't in the diff: no line to ask about");
  assert.match(html, /<li class="md-changed" data-src="3-3" data-at="3">kid2/);
  const shownParent = renderMarkdown(src, { changed: new Set([3]), removedBefore: new Map(), shown: new Set([1, 2, 3]) }, [], true);
  assert.match(shownParent, /<li data-src="1-3" data-at="1">parent/);
});

test("a part of a split hunk shows its changes with the context the diff draws", () => {
  const file = { old_path: "a.md", new_path: "a.md", status: "modified", hunks: [{ header: "@@ -1,9 +1,9 @@", lines: [
    ...["a", "b", "c", "d"].map((c) => ({ kind: "context", content: c })),
    { kind: "removed", content: "e" }, { kind: "added", content: "E" },
    ...["f", "g", "h", "i"].map((c) => ({ kind: "context", content: c })),
  ] }] } as any;
  const part = changesOf(file, [{ index: 0, slice: [5, 5] }]);
  assert.deepEqual([...part.shown!].sort((x, y) => x - y), [2, 3, 4, 5, 6, 7, 8]);
});
