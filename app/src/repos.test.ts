import { test } from "node:test";
import assert from "node:assert/strict";
import { pinState, reposLabel, shortName } from "./repos.ts";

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
