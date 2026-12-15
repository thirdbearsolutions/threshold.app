import { test } from "node:test";
import assert from "node:assert/strict";
import { citeDate, findCites, hashLike, issueUrl, wholeCite } from "./cites.ts";

const values = (text: string) => findCites(text).map((c) => `${c.kind}:${c.value}`);

test("the hashes and numbers in an agent's reply are all found, in order", () => {
  const reply = "Only three commits: 0784f2b20 (2023-05-18, 'Business layer first pass', #294) … 504e57fc5 (#320) … 051dde87d (#508).";
  assert.deepEqual(values(reply), ["commit:0784f2b20", "issue:294", "commit:504e57fc5", "issue:320", "commit:051dde87d", "issue:508"]);
});

test("a citation's place in the text is exact, so it can be cut out", () => {
  const text = "your own aebfb4f74 (#2377) removed that call";
  for (const c of findCites(text)) {
    assert.equal(text.slice(c.start, c.end), c.kind === "commit" ? c.value : `#${c.value}`);
  }
});

test("hex inside a path, a file name, a URL or a longer word is not a hash", () => {
  assert.deepEqual(values("see https://github.com/acme/shop/commit/0784f2b20 and img/a1b2c3d4e5.png"), []);
  assert.deepEqual(values("x0784f2b20 0784f2b20x 0784f2b20-old ref/0784f2b20"), []);
});

test("a hex-letter word is not a hash; a run of digits is left to git", () => {
  assert.deepEqual(values("it was defaced, then acceded"), []);
  assert.deepEqual(values("commit 549019306 did it"), ["commit:549019306"]);
  assert.deepEqual(values("2023-05-18 and v1.2.3"), []);
  assert.ok(hashLike("0784f2b"));
  assert.ok(hashLike("1234567"));
  assert.ok(!hashLike("deadbee"));
  assert.ok(!hashLike("0784f2"));
});

test("a hash at the end of a sentence or in brackets is still one", () => {
  assert.deepEqual(values("It was 0784f2b20. Then (504e57fc5), then 051dde87d: done"), ["commit:0784f2b20", "commit:504e57fc5", "commit:051dde87d"]);
});

test("an entity, a fragment, a colour, #0 or a word glued to # is not an issue", () => {
  assert.deepEqual(values("&#294; page#294 #c0ffee #294abc ##12 /pulls/#3 #0 #007 xPR#5"), []);
  assert.deepEqual(values("Fixed in #294, see #12 and PR#7."), ["issue:294", "issue:12", "issue:7"]);
});

test("both ends of a range are hashes", () => {
  assert.deepEqual(values("see 25c28d1..fa2fcc9 and 25c28d1...fa2fcc9"), ["commit:25c28d1", "commit:fa2fcc9", "commit:25c28d1", "commit:fa2fcc9"]);
});

test("inline code that is only a hash or a number is a citation", () => {
  assert.deepEqual(wholeCite("0784f2b20"), { kind: "commit", start: 0, end: 9, value: "0784f2b20" });
  assert.deepEqual(wholeCite("#294"), { kind: "issue", start: 0, end: 4, value: "294" });
  assert.deepEqual(wholeCite("PR#294")?.value, "294");
  assert.equal(wholeCite("git show 0784f2b20"), null);
  assert.equal(wholeCite("ProductVariantSerializer"), null);
});

test("an issue's address is on GitHub, under its repo", () => {
  assert.equal(issueUrl({ owner: "acme", name: "shop" }, 294), "https://github.com/acme/shop/issues/294");
});

test("dates read the same wherever the reviewer is", () => {
  assert.equal(citeDate("2023-05-18T23:30:00Z"), "18 May 2023");
  // git's author date keeps the author's own day.
  assert.equal(citeDate("2024-03-01T23:30:00-08:00"), "1 Mar 2024");
  assert.equal(citeDate("not a date"), "not a date");
});
