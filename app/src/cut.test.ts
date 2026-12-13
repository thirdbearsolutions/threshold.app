import { test } from "node:test";
import assert from "node:assert/strict";
import { branchList, cutOffer, madeNote, shellWord } from "./cut.ts";

test("the cut is offered only on a narrative, and enabled only when it can work", () => {
  assert.equal(cutOffer(0, 0, true).show, false);
  assert.deepEqual(cutOffer(3, 0, true).enabled, true);
  const loose = cutOffer(3, 0, false);
  assert.equal(loose.show && !loose.enabled, true);
  assert.match(loose.why, /pinned/);
  const gap = cutOffer(3, 2, true);
  assert.equal(gap.enabled, false);
  assert.match(gap.why, /no chapter/);
  const across = cutOffer(3, 0, false, true);
  assert.equal(across.show && !across.enabled, true);
  assert.match(across.why, /spans several/);
});

test("the copied list is the branch names in stack order", () => {
  const b = (chapter: number) => ({ chapter, title: `t${chapter}`, name: `threshold/r/0${chapter}-t`, commit: "c" });
  assert.equal(branchList([b(2), b(1), b(3)]), "threshold/r/01-t\nthreshold/r/02-t\nthreshold/r/03-t");
});

test("a copied command quotes what a shell would split", () => {
  assert.equal(shellWord("threshold/r/01-a"), "threshold/r/01-a");
  assert.equal(shellWord("/my repo"), "'/my repo'");
  assert.equal(shellWord("it's"), "'it'\\''s'");
});

test("the made line mentions what wasn't cut cleanly only when something wasn't", () => {
  assert.equal(madeNote({ problems: [] }), "Each commit message names its chapter.");
  assert.doesNotMatch(madeNote({ problems: [] }), /cut cleanly/);
  assert.match(madeNote({ problems: ["a lockfile is spread across chapters 2 and 3."] }), /not cut cleanly/);
});
