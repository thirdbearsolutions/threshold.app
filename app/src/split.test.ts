import { test } from "node:test";
import assert from "node:assert/strict";
import { splitRequest } from "./split.ts";

test("the request says what a split is, and asks for a plan before any branches", () => {
  const t = splitRequest("  ");
  assert.match(t, /deployable by itself/);
  assert.match(t, /isn't in this diff/);
  assert.match(t, /rewrite what an earlier one added/);
  assert.match(t, /no branches until we agree/);
  assert.equal(t, t.trim());
});

test("what the reviewer added follows as its own paragraph", () => {
  assert.equal(splitRequest(" backend first\n"), `${splitRequest("")}\n\nbackend first`);
});
