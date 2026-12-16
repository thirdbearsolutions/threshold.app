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

import { codeRef, codeRefs, excerptRange, findPaths } from "./cites.ts";

const paths = (text: string) => findPaths(text).map((p) => `${p.path}${p.line ? `:${p.line}` : ""}`);

test("the paths in an agent's reply are found, with their lines", () => {
  const reply = "It inherits from DynamicFieldsModelSerializer (api/serializers/utils.py:172), and api/serializers/product_variant.py sets it; see views.py#L12 and app.ts:3-9.";
  assert.deepEqual(paths(reply), ["api/serializers/utils.py:172", "api/serializers/product_variant.py", "views.py:12", "app.ts:3"]);
  const r = findPaths("(utils.py:172)")[0];
  assert.equal("(utils.py:172)".slice(r.start, r.end), "utils.py:172");
});

test("dot files and ./ paths are paths, and a column is allowed", () => {
  assert.deepEqual(paths("see .github/workflows/ci.yml, .eslintrc.js and ./src/x.ts:4"), [".github/workflows/ci.yml", ".eslintrc.js", "src/x.ts:4"]);
  assert.deepEqual(codeRef(".env.example"), { kind: "path", path: ".env.example", line: null });
  assert.deepEqual(codeRef("foo.py:12:5"), { kind: "path", path: "foo.py", line: 12 });
  assert.deepEqual(paths("e.g. and i.e. stay words"), []);
});

test("a path may have accented letters in it", () => {
  assert.deepEqual(paths("see docs/naïve-café.py:2 and résumé.py"), ["docs/naïve-café.py:2", "résumé.py"]);
});

test("words, versions, URLs and domains-in-URLs are not paths", () => {
  assert.deepEqual(paths("e.g. this, i.e. that, v1.2.3, 3.14 and https://example.com/a/b.py or ~/x/y.py"), []);
});

test("inline code is a path, one identifier, or only code", () => {
  assert.deepEqual(codeRef("ProductVariantSerializer"), { kind: "name", name: "ProductVariantSerializer" });
  assert.deepEqual(codeRef("api/serializers/utils.py:172"), { kind: "path", path: "api/serializers/utils.py", line: 172 });
  assert.deepEqual(codeRef("./src/x.ts"), { kind: "path", path: "src/x.ts", line: null });
  assert.equal(codeRef('exclude = ("shopify_variants",)'), null);
  assert.equal(codeRef("only="), null);
  assert.equal(codeRef("x"), null);
  assert.deepEqual(codeRef("Foo.bar()"), { kind: "name", name: "Foo.bar" });
  assert.deepEqual(codeRef("render()"), { kind: "name", name: "render" });
  assert.deepEqual(codeRef("docs/résumé.py:3"), { kind: "path", path: "docs/résumé.py", line: 3 });
});

test("qualified names, calls with arguments, and what could be a file or a name", () => {
  assert.deepEqual(codeRefs("app.services.handle_changes"), [{ kind: "name", name: "app.services.handle_changes" }]);
  assert.deepEqual(codeRefs("Store::save"), [{ kind: "name", name: "Store::save" }]);
  assert.deepEqual(codeRefs("_gate_expect(project, project_in)"), [{ kind: "name", name: "_gate_expect" }]);
  assert.deepEqual(codeRefs("ProjectService.update(id)"), [{ kind: "name", name: "ProjectService.update" }]);
  // A dotted word may be a file: the path is tried first.
  assert.deepEqual(codeRefs("ProjectService.update"), [
    { kind: "path", path: "ProjectService.update", line: null },
    { kind: "name", name: "ProjectService.update" },
  ]);
  assert.deepEqual(codeRefs("utils.py:3")[0], { kind: "path", path: "utils.py", line: 3 });
  assert.deepEqual(codeRefs("export.csv"), [{ kind: "path", path: "export.csv", line: null }]);
  for (const t of ["Response.json", "logger.log", "mutex.lock"]) assert.equal(codeRefs(t).at(-1)?.kind, "name", t);
  assert.deepEqual(codeRefs("getProject"), [{ kind: "name", name: "getProject" }]);
  // Code, not a reference.
  for (const t of ['print("hi")', "f(g(x))", "a.b = c", "foo(x) + bar(y)", "only=", "frontend/src"]) {
    assert.deepEqual(codeRefs(t), [], t);
  }
});

test("a preview shows lines around the cited one, or the top of the file", () => {
  assert.deepEqual(excerptRange(300, 172), [169, 176]);
  assert.deepEqual(excerptRange(300, 2), [1, 8]);
  assert.deepEqual(excerptRange(300, 172, true), [172, 179]);
  assert.deepEqual(excerptRange(5, null), [1, 5]);
  assert.deepEqual(excerptRange(10, 99), [7, 10]);
});
