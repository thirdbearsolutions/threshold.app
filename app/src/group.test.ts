// Run with: npm test

import { test } from "node:test";
import assert from "node:assert/strict";
import type { GroupNode, ReviewSummary } from "./api";
import { conditions, edges, groupFor, leaves, links, names, nextPart, partState, partsAbove, partsOn, pathTo, readable, tally, type Group } from "./group.ts";

const review = (name: string, o: Partial<ReviewSummary> = {}): ReviewSummary => ({ path: `/i/${name}.jsonl`, title: name, repo: "/r", revision: null, decided: false, last_at_ms: 1, events: 1, spoken: 1, archived: false, ...o });
const leaf = (name: string, o: Partial<GroupNode> = {}): GroupNode => ({ kind: "review", review: `${name}.jsonl`, title: null, summary: null, wait_for: null, needs: [], parts: [], ...o });
const of = (kind: "stack" | "bundle", title: string | null, parts: GroupNode[]): GroupNode => ({ kind, review: null, title, summary: null, wait_for: null, needs: [], parts });

/** one, then passkeys (k1, k2) beside dev, then old after a wait. */
function sample(verdicts: Record<string, "approved" | "rejected"> = {}): { g: Group; at: (n: string) => ReviewSummary } {
  const on: Record<string, string[]> = { one: [], k1: ["one"], k2: ["one", "k1"], dev: ["one"], old: ["one", "k1", "k2", "dev"] };
  const j = (n: string) => `${n}.jsonl`;
  const parts = Object.keys(on).map((n) => review(n, { in_group: "/i/g.jsonl", verdict: verdicts[n] ?? null, decided: n in verdicts }));
  const own = review("g", {
    title: "New sign-in",
    group: {
      root: of("stack", null, [leaf("one"), of("bundle", "Features", [of("stack", "Passkeys", [leaf("k1"), leaf("k2")]), leaf("dev")]), leaf("old", { wait_for: "Wait 30 days first" })]),
      split_from: "was.jsonl",
      reviews: Object.keys(on).map(j),
      builds_on: Object.fromEntries(Object.entries(on).map(([k, v]) => [j(k), v.map(j)])),
      problems: [],
    },
  });
  const g = groupFor([...parts, own, review("was", { split_into: own.path })], parts[2].path)!;
  return { g, at: (n) => g.parts.find((r) => r.title === n)! };
}

test("a group is found from its log or any part, with the review it was split from", () => {
  const { g } = sample();
  assert.equal(g.title, "New sign-in");
  assert.deepEqual(g.parts.map((r) => r.title), ["one", "k1", "k2", "dev", "old"]);
  assert.equal(g.splitFrom?.title, "was");
  assert.deepEqual(pathTo(g.root, (n) => n.review?.title === "k2").map((n) => [n.id, n.title]), [["", "New sign-in"], ["1", "Features"], ["1.0", "Passkeys"], ["1.0.1", "k2"]]);
  assert.equal(groupFor([review("alone")], "/i/alone.jsonl"), null);
});

test("what one verdict means for the others", () => {
  let { g, at } = sample();
  assert.equal(partState(g, at("k1")).kind, "waiting");
  assert.deepEqual(partsOn(g, at("k2")).map((r) => r.title), ["one", "k1"]);
  assert.deepEqual(partsAbove(g, at("k1")).map((r) => r.title), ["k2", "old"], "not dev, beside it");

  ({ g, at } = sample({ k1: "approved", one: "approved", dev: "approved" }));
  assert.deepEqual(partState(g, at("k1")), { kind: "ready", text: "Ready to land" });

  ({ g, at } = sample({ k2: "approved" }));
  assert.equal(partState(g, at("k2")).text, "Approved, lands after “one” and “k1”");

  ({ g, at } = sample({ k1: "rejected", k2: "approved", one: "approved" }));
  assert.equal(partState(g, at("k2")).text, "Approved, but held: builds on “k1”, rejected");
  assert.equal(partState(g, at("old")).text, "Held: builds on “k1”, rejected");
  assert.equal(partState(g, at("dev")).kind, "waiting");
  assert.deepEqual(readable(g, g.parts).map((r) => r.title), ["dev"], "a held part isn't next to read");
  assert.equal(tally(g, g.parts), "1 of 5 to review", "nor counted as to review");
});

test("a condition in words is never called met", () => {
  const { g, at } = sample({ one: "approved", k1: "approved", k2: "approved", dev: "approved", old: "approved" });
  assert.equal(partState(g, at("old")).text, "Approved");
  assert.deepEqual(conditions(g, at("old")), ["Wait 30 days first"]);
  assert.equal(nextPart(g, null), null);
  assert.equal(tally(g, g.parts), "All 5 decided");
});

test("next goes forward, then round to what was skipped", () => {
  const { g, at } = sample({ dev: "approved" });
  assert.equal(nextPart(g, at("k2").path)?.title, "old");
  assert.equal(nextPart(g, at("old").path)?.title, "one");
  assert.equal(nextPart(g, null)?.title, "one");
});

test("the outline's lines: down a stack, out from a bundle, and on past it", () => {
  const { g } = sample();
  assert.deepEqual(edges(g.root).map((e) => e.join(">")).sort(), ["0>1", "1.0.0>1.0.1", "1.0>1.0.0", "1>1.0", "1>1.1", "1>2"]);
  const bundle = { ...g.root, kind: "bundle" as const };
  assert.ok(!edges(bundle).some(([a]) => a === ""), "nothing hangs off the heading");
});

test("a stack of layers is the same thing without a log of its own", () => {
  const layers = [1, 2, 3].map((n) => review(`l${n}`, { stack: "S", layer: n, verdict: n === 1 ? "rejected" : null, decided: n === 1 }));
  const g = groupFor(layers, layers[1].path)!;
  assert.equal(g.own, null);
  assert.equal(g.title, "S");
  assert.equal(partState(g, layers[2]).kind, "held");
  assert.equal(leaves(g.root).length, 3);
});

test("names and links", () => {
  const { g } = sample();
  assert.equal(names(g.parts), "5 parts");
  assert.deepEqual(links(g, { ...g.root, needs: ["/i/dev.jsonl"] }).map((r) => r.title), ["dev"]);
});
