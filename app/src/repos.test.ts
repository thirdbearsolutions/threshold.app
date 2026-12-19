import { test } from "node:test";
import assert from "node:assert/strict";
import { pinState, reposLabel, revisionLabel, shortName } from "./repos.ts";

const pin = { base: "a".repeat(40), head: "b".repeat(40) };
const view = (name: string, pinned: boolean) => ({ name, repo: `/src/${name}`, revision: "main...HEAD", pin: pinned ? pin : null, digest: "d" });

test("a review across repos is pinned only when every repo is", () => {
  assert.equal(pinState(pin, []).label, "pinned bbbbbbb");
  const all = pinState(null, [view("api", true), view("web", true)]);
  assert.equal(all.pinned, true);
  assert.equal(all.label, "pinned in 2 repos");
  assert.match(all.title, /^api: aaaaaaa … bbbbbbb \(main\.\.\.HEAD\)\nweb:/);
  assert.equal(pinState(null, [view("api", true), view("web", false)]).pinned, false);
  assert.equal(pinState(null, []).pinned, false);
});

test("the inbox names a review across repos by its repos", () => {
  assert.equal(reposLabel(["api", "web", "ios"]), "api + web + ios");
  assert.equal(reposLabel([]), "");
  assert.equal(reposLabel(undefined), "");
});

test("a short file name says its repo in a review across repos", () => {
  assert.equal(shortName("src/session.ts", false), "session.ts");
  assert.equal(shortName("web/src/session.ts", true), "web · session.ts");
  assert.equal(shortName("api/session.ts", true), "api · session.ts");
});

test("full object ids in a revision are cut the way git abbreviates them", () => {
  const base = "0a1b2c3d4e5f60718293a4b5c6d7e8f901234567";
  const head = "5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b1c2d3e4f";
  // The whole stack's page: two full ids, 82 characters before.
  assert.equal(revisionLabel(`${base}..${head}`), "0a1b2c3..5e6f7a8");
  assert.equal(revisionLabel(`${base}...${head}`), "0a1b2c3...5e6f7a8");
  // What someone typed is left as they wrote it.
  assert.equal(revisionLabel("main...HEAD"), "main...HEAD");
  assert.equal(revisionLabel("3f9e1c2..a71d0b4"), "3f9e1c2..a71d0b4");
  // A branch whose name merely contains 40 hex characters is not an id,
  // and neither is a longer run of hex.
  assert.equal(revisionLabel(`fix-${base}`), `fix-${base}`);
  assert.equal(revisionLabel(`${base}ff`), `${base}ff`);
  // An id with a suffix git reads (`^`, `~2`) is still an id.
  assert.equal(revisionLabel(`${base}^..${head}~2`), "0a1b2c3^..5e6f7a8~2");
  // SHA-256 repositories' ids are 64 characters.
  assert.equal(revisionLabel("c".repeat(64)), "ccccccc");
});
