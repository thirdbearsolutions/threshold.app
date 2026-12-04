// Run with: npm test

import { test } from "node:test";
import assert from "node:assert/strict";
import { excerpt, grouped, matchRanges, pieces, search, step } from "./search.ts";

test("a plain search ignores case unless the query has a capital", () => {
  assert.deepEqual(matchRanges("Cover cover COVER", "cover", false), [[0, 5], [6, 11], [12, 17]]);
  assert.deepEqual(matchRanges("Cover cover COVER", "Cover", false), [[0, 5]]);
  assert.deepEqual(matchRanges("aaaa", "aa", false), [[0, 2], [2, 4]], "matches never overlap");
  assert.deepEqual(matchRanges("anything", "", false), []);
});

test("a token search matches a whole identifier only", () => {
  const line = "visible_shopify_product_ids = shopify_product_ids.filter(x)";
  assert.deepEqual(matchRanges(line, "shopify_product_ids", false).length, 2);
  assert.deepEqual(matchRanges(line, "shopify_product_ids", true), [[30, 49]]);
  assert.deepEqual(matchRanges("$id id_x xid id", "id", true), [[13, 15]], "$ and _ are part of an identifier");
  // A query that starts or ends with punctuation needs no boundary there.
  assert.deepEqual(matchRanges("headers['x-ts-type']", "x-ts-type", true), [[9, 18]]);
  assert.deepEqual(matchRanges("a.contractPathFor(b)", ".contractPathFor", true), [[1, 17]]);
  assert.deepEqual(matchRanges("contractPathFor", "contractPath", true), []);
});

test("offsets stay true when a letter's lower case is longer, and letters beyond ASCII count", () => {
  assert.deepEqual(matchRanges("İstanbul foo", "foo", false), [[9, 12]]);
  assert.deepEqual(matchRanges("x İd id", "id", true), [[5, 7]]);
  assert.deepEqual(matchRanges("café caf", "caf", true), [[5, 8]], "é is part of a word");
  assert.deepEqual(matchRanges("éclair Éclair", "Éclair", false), [[7, 13]], "a capital beyond ASCII turns case on");
});

test("pieces cut text around its matches", () => {
  assert.deepEqual(pieces("a cover b", [[2, 7]]), [{ text: "a ", hit: false }, { text: "cover", hit: true }, { text: " b", hit: false }]);
  assert.deepEqual(pieces("cover", [[0, 5]]), [{ text: "cover", hit: true }]);
});

test("an excerpt keeps the first match in view, whole", () => {
  const long = `${"x ".repeat(100)}needle${" y".repeat(100)}`;
  const r = matchRanges(long, "needle", false);
  const e = excerpt(long, r, 40);
  assert.ok(e.text.startsWith("…") && e.text.endsWith("…"));
  assert.equal(e.text.slice(e.ranges[0][0], e.ranges[0][1]), "needle");
  const short = excerpt("line\twith  tabs", [[0, 4]], 90);
  assert.equal(short.text, "line with  tabs", "whitespace reads as spaces");
  const huge = "n".repeat(200);
  const h = excerpt(huge, [[0, 200]], 40);
  assert.equal(h.text, huge, "a match longer than the window is shown whole");
});

test("hits keep the order given, grouped by heading, and step wraps", () => {
  const items = [
    { text: "cover_url(book)", target: 1, group: "a.py" },
    { text: "nothing", target: 2, group: "a.py" },
    { text: "the cover", target: 3, group: "thread" },
    { text: "cover again", target: 4, group: "a.py" },
  ];
  const hits = search(items, "cover", false);
  assert.deepEqual(hits.map((h) => h.target), [1, 3, 4]);
  assert.deepEqual(grouped(hits).map((g) => [g.group, g.hits.map((x) => x.index)]), [["a.py", [0, 2]], ["thread", [1]]]);
  assert.deepEqual(search(items, "   ", false), []);
  assert.equal(step(-1, 3, 1), 0);
  assert.equal(step(-1, 3, -1), 2);
  assert.equal(step(2, 3, 1), 0);
  assert.equal(step(0, 3, -1), 2);
  assert.equal(step(0, 0, 1), -1);
});
