// Run with: npm test

import { test } from "node:test";
import assert from "node:assert/strict";
import type { ReviewSummary } from "./api";
import { arrange, collapseStacks, firstToRead, layerLabel, layersOf, numberingProblems, projectsIn } from "./inbox.ts";

let n = 0;
function review(o: Partial<ReviewSummary>): ReviewSummary {
  n++;
  return { path: `/inbox/${n}.jsonl`, title: `r${n}`, repo: "/code/shop", revision: null, decided: false, last_at_ms: n * 1000, events: 1, spoken: 1, archived: false, ...o };
}

const titles = (sections: ReturnType<typeof arrange>) => sections.map((s) => [s.title, s.reviews.map((r) => r.title)]);

test("by date: waiting then decided, newest first, archived left out", () => {
  const list = [
    review({ title: "old waiting", last_at_ms: 1 }),
    review({ title: "new waiting", last_at_ms: 9 }),
    review({ title: "decided", decided: true, last_at_ms: 20 }),
    review({ title: "put away", archived: true, last_at_ms: 30 }),
  ];
  assert.deepEqual(titles(arrange(list, "inbox", "date", null)), [
    ["Waiting · 2", ["new waiting", "old waiting"]],
    ["Decided", ["decided"]],
  ]);
});

test("the archived view holds only archived reviews, waiting or decided alike", () => {
  const list = [
    review({ title: "inbox" }),
    review({ title: "archived undecided", archived: true, last_at_ms: 5 }),
    review({ title: "archived decided", archived: true, decided: true, last_at_ms: 6 }),
  ];
  assert.deepEqual(titles(arrange(list, "archived", "date", null)), [["Archived · 2", ["archived decided", "archived undecided"]]]);
});

test("by project: one section per repo, the most recently active project first", () => {
  const list = [
    review({ title: "acme old", repo: "/code/acme", last_at_ms: 1 }),
    review({ title: "shop", repo: "/code/shop", last_at_ms: 5 }),
    review({ title: "acme decided new", repo: "/code/acme", decided: true, last_at_ms: 9 }),
    review({ title: "acme waiting", repo: "/code/acme", last_at_ms: 3 }),
  ];
  assert.deepEqual(titles(arrange(list, "inbox", "project", null)), [
    ["acme", ["acme waiting", "acme old", "acme decided new"]],
    ["shop", ["shop"]],
  ]);
});

test("two projects sharing a directory name are told apart by path", () => {
  const list = [review({ repo: "/work/api" }), review({ repo: "/clients/acme/api" })];
  const sections = arrange(list, "inbox", "project", null);
  assert.deepEqual(sections.map((s) => [s.title, s.detail]).sort(), [["api", "/clients/acme/api"], ["api", "/work/api"]]);
});

test("filtering to a project narrows either grouping, and a review without a repo is its own project", () => {
  const list = [review({ title: "a", repo: "/code/acme" }), review({ title: "b", repo: "/code/shop" }), review({ title: "loose", repo: null })];
  assert.deepEqual(titles(arrange(list, "inbox", "date", "/code/acme")), [["Waiting · 1", ["a"]]]);
  assert.deepEqual(titles(arrange(list, "inbox", "project", "")), [["No project", ["loose"]]]);
});

test("the project list counts what is in the view being looked at", () => {
  const list = [review({ repo: "/code/acme" }), review({ repo: "/code/acme", archived: true }), review({ repo: "/code/shop" })];
  assert.deepEqual(projectsIn(list, "inbox"), [
    { repo: "/code/acme", name: "acme", count: 1 },
    { repo: "/code/shop", name: "shop", count: 1 },
  ]);
  assert.deepEqual(projectsIn(list, "archived"), [{ repo: "/code/acme", name: "acme", count: 1 }]);
});

test("a review across several repos is filed under them together", () => {
  const list = [review({ title: "sign out", repo: null, repos: ["provider", "web"] }), review({ title: "a", repo: "/code/acme" })];
  assert.deepEqual(projectsIn(list, "inbox").map((p) => p.name), ["acme", "provider + web"]);
  assert.deepEqual(titles(arrange(list, "inbox", "project", "provider + web")), [["provider + web", ["sign out"]]]);
});

// ---- Stacks

const pin = (base: string, head: string) => ({ base, head });
function stack(name = "Analytics", repo = "/code/shop") {
  return [
    review({ title: "Backend", stack: name, layer: 1, repo, pin: pin("m", "a"), last_at_ms: 100 }),
    review({ title: "Frontend", stack: name, layer: 2, repo, pin: pin("a", "b"), last_at_ms: 300 }),
    review({ title: "Feature", stack: name, layer: 3, repo, pin: pin("b", "c"), last_at_ms: 200 }),
  ];
}

test("a stack is one entry in the list, named for the stack, as recent as its newest layer", () => {
  const layers = stack();
  // Arrived top first, with a review of its own among them.
  const list = [layers[2], review({ title: "solo", last_at_ms: 250 }), layers[0], layers[1]];
  assert.deepEqual(titles(arrange(list, "inbox", "date", null)), [["Waiting · 2", ["Analytics", "solo"]]]);
  const entry = arrange(list, "inbox", "date", null)[0].reviews[0];
  assert.deepEqual(entry.layers?.map((r) => r.title), ["Backend", "Frontend", "Feature"], "bottom first");
  assert.equal(entry.last_at_ms, 300);
  assert.equal(entry.path, layers[0].path, "opens on the lowest layer still waiting");
  assert.deepEqual(projectsIn(list, "inbox"), [{ repo: "/code/shop", name: "shop", count: 2 }], "a stack counts once");
});

test("a stack waits while any layer does, and opens on the lowest layer without a verdict", () => {
  const layers = stack();
  layers[0].decided = true;
  layers[0].verdict = "approved";
  const [entry] = collapseStacks(layers);
  assert.equal(entry.decided, false);
  assert.equal(entry.path, layers[1].path);
  for (const r of layers) r.decided = true;
  const [done] = collapseStacks(layers);
  assert.equal(done.decided, true);
  assert.equal(done.path, layers[0].path, "decided, it opens at the bottom");
  assert.equal(firstToRead(layers), layers[0]);
});

test("one stack name in two repos is two stacks, and a review with no layer is on its own", () => {
  const list = [...stack("S", "/code/a"), ...stack("S", "/code/b"), review({ title: "half", stack: "S", layer: null })];
  const entries = collapseStacks(list);
  assert.deepEqual(entries.map((e) => [e.title, e.layers?.length ?? 0]), [["S", 3], ["S", 3], ["half", 0]]);
  assert.deepEqual(layersOf(list, list[4].path).map((r) => r.repo), ["/code/b", "/code/b", "/code/b"]);
  assert.deepEqual(layersOf(list, list[6].path), []);
  assert.deepEqual(layersOf(list, "/nowhere"), []);
});

test("an archived layer leaves the stack's inbox entry and shows on its own under Archived", () => {
  const layers = stack();
  layers[2].archived = true;
  layers[1].archived = true;
  assert.deepEqual(arrange(layers, "inbox", "date", null)[0].reviews[0].layers?.map((r) => r.title), ["Backend"]);
  assert.deepEqual(arrange(layers, "archived", "date", null)[0].reviews.map((r) => [r.title, r.layers]), [["Frontend", undefined], ["Feature", undefined]]);
  assert.deepEqual(projectsIn(layers, "archived"), [{ repo: "/code/shop", name: "shop", count: 2 }]);
});

test("a group is one entry with its parts in it, and what it was split from is set aside", () => {
  const a = review({ path: "/i/a.jsonl", title: "A", in_group: "/i/g.jsonl", last_at_ms: 900 });
  const b = review({ path: "/i/b.jsonl", title: "B", in_group: "/i/g.jsonl", last_at_ms: 10 });
  const g = review({ path: "/i/g.jsonl", title: "Both", last_at_ms: 5, group: { root: { kind: "bundle", review: null, title: null, summary: null, wait_for: null, needs: [], parts: [] }, split_from: "old.jsonl", reviews: ["a.jsonl", "b.jsonl"], builds_on: {}, problems: [] } });
  const old = review({ path: "/i/old.jsonl", title: "Old", split_into: "/i/g.jsonl" });
  const list = [b, old, g, a];
  assert.deepEqual(titles(arrange(list, "inbox", "date", null)), [["Waiting · 1", ["Both"]], ["Set aside", ["Old"]]]);
  const entry = arrange(list, "inbox", "date", null)[0].reviews[0];
  assert.deepEqual(entry.layers?.map((r) => r.title), ["A", "B"]);
  assert.equal(entry.last_at_ms, 900);
  assert.deepEqual(arrange(list, "inbox", "project", null)[0].reviews.map((r) => r.title), ["Both", "Old"]);
  // Without its group's log in view, a part is listed on its own.
  assert.deepEqual(collapseStacks([a, b]).map((r) => r.title), ["A", "B"]);
});

test("layers numbered twice, or with a gap, are named", () => {
  const layers = stack();
  assert.deepEqual(numberingProblems(layers), []);
  layers[2].layer = 2;
  assert.deepEqual(numberingProblems(layers), ["2 reviews say they are layer 2"]);
  layers[2].layer = 5;
  assert.deepEqual(numberingProblems(layers), ["no layer 3 or 4 has arrived"]);
  layers[2].layer = 3;
  layers[0].layer = 2;
  assert.deepEqual(numberingProblems(layers), ["2 reviews say they are layer 2", "no layer 1 has arrived"]);
  assert.equal(layerLabel(layers[0]), "Layer 2 · Backend");
  // Two layers with one number come out by path, byte by byte, as the
  // core and threshold-log order them.
  const tie = [review({ path: "/i/a.jsonl", stack: "T", layer: 1 }), review({ path: "/i/B.jsonl", stack: "T", layer: 1 })];
  assert.deepEqual(layersOf(tie, "/i/a.jsonl").map((r) => r.path), ["/i/B.jsonl", "/i/a.jsonl"]);
});
