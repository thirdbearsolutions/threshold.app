// Run with: npm test

import { test } from "node:test";
import assert from "node:assert/strict";
import type { DiffFile, DiffLine } from "./api.ts";
import { countRefs, describeHunk, fileRun, firstLine, hunkRows, isFolded, runsOf } from "./outline.ts";

const lines = (added: number, removed: number, context = 1): DiffLine[] => [
  ...Array.from({ length: context }, () => ({ kind: "context" as const, content: "" })),
  ...Array.from({ length: removed }, () => ({ kind: "removed" as const, content: "" })),
  ...Array.from({ length: added }, () => ({ kind: "added" as const, content: "" })),
];

function file(path: string, ...hunks: [string, number, number][]): DiffFile {
  return {
    old_path: path,
    new_path: path,
    status: "modified",
    hunks: hunks.map(([header, a, r]) => ({ header, lines: lines(a, r) })),
    additions: hunks.reduce((n, [, a]) => n + a, 0),
    deletions: hunks.reduce((n, [, , r]) => n + r, 0),
  };
}

const a = file("src/a.rs", ["@@ -1,3 +1,4 @@", 1, 0], ["@@ -40,5 +41,9 @@ fn render()", 5, 1], ["@@ -90,2 +95,2 @@", 1, 1]);
const b = file("src/b.ts", ["@@ -10,4 +10,6 @@ export function go", 2, 0]);

test("a hunk is labelled by its new-side lines and git's section heading", () => {
  assert.deepEqual(describeHunk("@@ -40,5 +41,9 @@ fn render()"), { lines: "L41–49", context: "fn render()" });
  assert.deepEqual(describeHunk("@@ -4 +4 @@"), { lines: "L4", context: "" });
});

test("a hunk that only removes says where it was", () => {
  assert.deepEqual(describeHunk("@@ -12,4 +11,0 @@ impl Foo"), { lines: "was L12–15", context: "impl Foo" });
});

test("consecutive hunks of one file are one run, in the chapter's order", () => {
  const runs = runsOf(
    [
      { file: "src/a.rs", header: "@@ -40,5 +41,9 @@ fn render()" },
      { file: "src/a.rs", header: "@@ -1,3 +1,4 @@" },
      { file: "src/b.ts", header: "@@ -10,4 +10,6 @@ export function go" },
    ],
    [a, b],
  );
  assert.deepEqual(runs.map((r) => [r.path, r.hunks.map((x) => x.index)]), [["src/a.rs", [1, 0]], ["src/b.ts", [0]]]);
  assert.deepEqual(runs.map((r) => [r.added, r.removed]), [[6, 1], [2, 0]]);
  assert.equal(runs[0].hunks[0].key, "src/a.rs#1");
});

test("a file the chapter returns to is a second run, not merged into the first", () => {
  const runs = runsOf(
    [
      { file: "src/a.rs", header: "@@ -1,3 +1,4 @@" },
      { file: "src/b.ts", header: "@@ -10,4 +10,6 @@ export function go" },
      { file: "src/a.rs", header: "@@ -90,2 +95,2 @@" },
    ],
    [a, b],
  );
  assert.deepEqual(runs.map((r) => r.path), ["src/a.rs", "src/b.ts", "src/a.rs"]);
});

test("a reference to a hunk that is not in the diff is left out", () => {
  const runs = runsOf([{ file: "src/a.rs", header: "@@ -7,7 +7,7 @@ gone" }, { file: "nope.rs", header: "@@ -1 +1 @@" }], [a, b]);
  assert.deepEqual(runs, []);
});

test("a whole file is one run of every hunk", () => {
  const r = fileRun(a);
  assert.deepEqual(r.hunks.map((x) => x.lines), ["L1–4", "L41–49", "L95–96"]);
  assert.deepEqual([r.added, r.removed], [7, 2]);
});

// Two unrelated changes git put in one hunk: an addition at new line 2 and
// a rewrite at new lines 6–7. The core's coverage test uses the same hunk.
const adjacent: DiffFile = {
  old_path: "m.rs",
  new_path: "m.rs",
  status: "modified",
  hunks: [{
    header: "@@ -1,6 +1,8 @@ mod m",
    lines: [
      { kind: "context", content: "one" },
      { kind: "added", content: "amount" },
      { kind: "context", content: "three" },
      { kind: "context", content: "four" },
      { kind: "context", content: "five" },
      { kind: "removed", content: "old state" },
      { kind: "added", content: "state a" },
      { kind: "added", content: "state b" },
      { kind: "context", content: "seven" },
    ],
  }],
  additions: 3,
  deletions: 1,
};

test("a slice shows its changes with up to three unchanged lines around them", () => {
  const states = hunkRows(adjacent.hunks[0], [6, 7]);
  assert.deepEqual(states.rows.map((r) => r.content), ["three", "four", "five", "old state", "state a", "state b", "seven"]);
  assert.deepEqual(states.rows.map((r) => r.n), [3, 4, 5, null, 6, 7, 8]);
  assert.deepEqual([states.above, states.below], [2, 0]);
  // Context stops at a change the slice doesn't take.
  const amount = hunkRows(adjacent.hunks[0], [2, 2]);
  assert.deepEqual(amount.rows.map((r) => r.content), ["one", "amount", "three", "four", "five"]);
  assert.deepEqual([amount.above, amount.below], [0, 4]);
});

test("a hunk without a slice is all of it", () => {
  const all = hunkRows(adjacent.hunks[0]);
  assert.equal(all.rows.length, 9);
  assert.deepEqual([all.above, all.below], [0, 0]);
});

test("slices of one hunk land in their chapters, counted and labelled as parts", () => {
  const header = "@@ -1,6 +1,8 @@ mod m";
  const [amounts] = runsOf([{ file: "m.rs", header, lines: [1, 3] }], [adjacent]);
  const [states] = runsOf([{ file: "m.rs", header, lines: [6, 7] }], [adjacent]);
  assert.deepEqual([amounts.added, amounts.removed, amounts.hunks[0].lines], [1, 0, "L2"]);
  assert.deepEqual([states.added, states.removed, states.hunks[0].lines], [2, 1, "L6–7"]);
  assert.notEqual(amounts.hunks[0].key, states.hunks[0].key, "each part is its own place on the page");
  assert.deepEqual(states.hunks[0].slice, [6, 7]);
});

test("a slice with no change in it is left out, like a missing hunk", () => {
  assert.deepEqual(runsOf([{ file: "m.rs", header: "@@ -1,6 +1,8 @@ mod m", lines: [3, 5] }], [adjacent]), []);
});

test("what no chapter claims is counted in hunks and parts of hunks", () => {
  const h = { file: "m.rs", header: "@@ -1 +1 @@" };
  assert.equal(countRefs([h, h]), "2 hunks");
  assert.equal(countRefs([{ ...h, lines: [6, 7] }]), "1 part of a hunk");
  assert.equal(countRefs([h, { ...h, lines: [6, 7] }, { ...h, lines: [9, 9] }]), "1 hunk, 2 parts");
});

test("a generated file is folded until it is opened or something is said in it", () => {
  const gen = { ...adjacent, generated: true };
  assert.equal(isFolded(gen, undefined, false), true);
  assert.equal(isFolded(gen, true, false), false);
  assert.equal(isFolded(gen, undefined, true), false, "a flag in it is not hidden");
  assert.equal(isFolded(gen, false, true), true, "unless the reader folds it");
  assert.equal(isFolded(adjacent, undefined, false), false);
  assert.equal(isFolded(adjacent, false, false), false, "only a generated file folds");
});

test("a removal with nothing left on the new side sits below the line git names", () => {
  assert.equal(firstLine("@@ -5,2 +4,0 @@"), 5);
  assert.equal(firstLine("@@ -0,0 +1,3 @@"), 1);
  assert.equal(firstLine("@@ -1,3 +0,0 @@"), 1);
  assert.equal(firstLine("@@ -7 +7 @@"), 7);
});
