import { test } from "node:test";
import assert from "node:assert/strict";
import { splitRequest } from "./split.ts";

test("the request asks for a plan before anything is made, and not for sorted hunks", () => {
  const t = splitRequest("  ");
  assert.match(t, /needn't follow the hunks or the chapters/);
  assert.match(t, /rework an earlier one/);
  assert.match(t, /plan first\. Once we agree on it, make the changes and send them to me to review: stacked where one builds on another, side by side/);
  assert.equal(t, t.trim());
});

test("what the reviewer added follows as its own paragraph", () => {
  assert.equal(splitRequest(" backend first\n"), `${splitRequest("")}\n\nbackend first`);
});
