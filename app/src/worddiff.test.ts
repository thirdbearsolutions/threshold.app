import { test } from "node:test";
import assert from "node:assert/strict";
import { diffWords, isEdit, MAX_WORDS, wordsOf } from "./markdown.ts";

test("words are letters and digits, with underscores inside; marks and spacing are not compared", () => {
  assert.deepEqual(wordsOf("The **quick** `cover_url` fox,\n  re-wrapped (2x)."), ["The", "quick", "cover_url", "fox", "re", "wrapped", "2x"]);
  // Underscores around a word are emphasis, not part of it.
  assert.deepEqual(wordsOf("is _not_ a __dunder__ or snake_case_name"), ["is", "not", "a", "dunder", "or", "snake_case_name"]);
  assert.deepEqual(wordsOf("naïve café 東京"), ["naïve", "café", "東京"]);
  assert.deepEqual(wordsOf("- | --- |"), []);
});

test("one word replaced is one word in and one word out, at that place", () => {
  const d = diffWords(wordsOf("Covers are kept on the local disk for now."), wordsOf("Covers are kept in a storage bucket for now."))!;
  assert.deepEqual(d.inserted, [false, false, false, true, true, true, true, false, false]);
  assert.deepEqual([...d.removed], [[3, [3, 4, 5, 6]]]);
  assert.equal(d.kept, 5);
});

test("words added at the end and removed from the end", () => {
  assert.deepEqual(diffWords(["a", "b"], ["a", "b", "c"])!.inserted, [false, false, true]);
  const d = diffWords(["a", "b", "c"], ["a", "b"])!;
  assert.deepEqual(d.inserted, [false, false]);
  assert.deepEqual([...d.removed], [[2, [2]]]);
});

test("re-wrapping or emphasising a paragraph changes no words", () => {
  const d = diffWords(wordsOf("one two three\nfour five"), wordsOf("one **two**\nthree four five"))!;
  assert.ok(d.inserted.every((x) => !x));
  assert.equal(d.removed.size, 0);
});

test("a passage that shares little with what it replaced is new, not edited", () => {
  const a = wordsOf("Covers are kept on the local disk.");
  const b = wordsOf("Run the migration before deploying anything.");
  const d = diffWords(a, b)!;
  assert.equal(isEdit(d, a.length, b.length), false);
  const c = wordsOf("Covers are kept on a local disk.");
  assert.equal(isEdit(diffWords(a, c)!, a.length, c.length), true);
  assert.equal(isEdit(diffWords([], [])!, 0, 0), false);
});

test("a very long passage is not compared", () => {
  const long = new Array(MAX_WORDS + 1).fill("w");
  assert.equal(diffWords(long, ["w"]), null);
});
