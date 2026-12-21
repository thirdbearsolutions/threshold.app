import { test } from "node:test";
import assert from "node:assert/strict";
import { after, atLaunch, entriesOf, loadSeen, saveSeen, type Seen } from "./whatsnew.ts";

const LOG = `# Changelog

What changed, newest first.

## 2026-12-19

### Fixed

- One.

## 2026-12-21

### Added

- Two.

## Unreleased notes

- not a day
`;

test("the changelog is read as days, newest first", () => {
  const e = entriesOf(LOG);
  assert.deepEqual(e.map((x) => x.date), ["2026-12-21", "2026-12-19"]);
  assert.equal(e[1].body, "### Fixed\n\n- One.");
});

test("it shows after an upgrade, only what is new, and only if wanted", () => {
  const e = entriesOf(LOG);
  const was: Seen = { version: "0.1.3", through: "2026-12-19", auto: true };
  assert.deepEqual(atLaunch(e, was, "0.1.4").map((x) => x.date), ["2026-12-21"]);
  assert.deepEqual(atLaunch(e, was, "0.1.3"), [], "a restart without an upgrade");
  assert.deepEqual(atLaunch(e, { ...was, auto: false }, "0.1.4"), [], "turned off");
  assert.deepEqual(atLaunch(e, { version: null, through: null, auto: true }, "0.1.4"), [], "a first launch has the tour");
  assert.deepEqual(atLaunch(e, { ...was, through: "2026-12-21" }, "0.1.5"), [], "an upgrade with nothing new to say");
  assert.deepEqual(atLaunch(e, { ...was, through: null }, "0.1.4").length, 2, "before anything was remembered");
});

test("what was shown is remembered, and the choice to stop kept", () => {
  const e = entriesOf(LOG);
  const now = after(e, { version: "0.1.3", through: "2026-12-19", auto: false }, "0.1.4");
  assert.deepEqual(now, { version: "0.1.4", through: "2026-12-21", auto: false });
  assert.equal(after([], now, "0.1.5").through, "2026-12-21");
  const store = new Map<string, string>();
  const s = { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v) };
  assert.deepEqual(loadSeen(s), { version: null, through: null, auto: true });
  saveSeen(now, s);
  assert.deepEqual(loadSeen(s), now);
  store.set("threshold.whats-new", "{oops");
  assert.equal(loadSeen(s).auto, true);
});
