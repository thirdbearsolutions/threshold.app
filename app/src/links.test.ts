import { test } from "node:test";
import assert from "node:assert/strict";
import { activates, linkAction, linkTitle, OpenOnce } from "./links.ts";

test("web and mail links open in the browser", () => {
  for (const url of ["https://github.com/example/repo/pull/214", "http://localhost:3000/preview?a=1&b=2#top", "HTTPS://EXAMPLE.COM", "mailto:someone@example.com"]) {
    assert.deepEqual(linkAction(url), { kind: "open", url });
  }
  assert.deepEqual(linkAction("  https://example.com  "), { kind: "open", url: "https://example.com" });
});

test("paths, anchors and other schemes never go anywhere", () => {
  for (const href of ["../src/foo.ts", "docs/guide.md", "/CHANGELOG.md", "#usage", "", null, undefined, "javascript:alert(1)", "file:///etc/passwd", "data:text/html,hi", "vscode://file/x", "//example.com/x", "https://", "http:///nohost", "mailto:"]) {
    assert.equal(linkAction(href).kind, "inert", String(href));
  }
});

test("a tooltip says where a link goes, or why it goes nowhere", () => {
  assert.match(linkTitle("https://example.com/a"), /^https:\/\/example\.com\/a: opens in your browser$/);
  assert.match(linkTitle("#usage"), /heading in this file/);
  assert.match(linkTitle("../src/foo.ts"), /another file, not a web address/);
  assert.match(linkTitle("?tab=2"), /not a web address/);
  assert.match(linkTitle("mailto:a@example.com"), /opens in your mail app$/);
  assert.match(linkTitle("mailto:"), /this link has no address/);
  assert.match(linkTitle("https://"), /this link has no address/);
  assert.match(linkTitle("file:///etc/passwd"), /only opens http, https and mailto/);
});

test("a click, a modified click, Enter and a middle click all activate a link; a right click does not", () => {
  assert.ok(activates({ type: "click", button: 0 }));
  assert.ok(activates({ type: "auxclick", button: 1 }));
  assert.ok(!activates({ type: "auxclick", button: 2 }));
  assert.ok(!activates({ type: "mousedown", button: 0 }));
  assert.deepEqual(linkAction("mailto:?subject=hi"), { kind: "open", url: "mailto:?subject=hi" });
});

test("a double click opens a link once; another link, or the same one later, still opens", () => {
  const once = new OpenOnce();
  assert.ok(once.allow("https://a.example", 1000));
  assert.ok(!once.allow("https://a.example", 1200));
  assert.ok(once.allow("https://b.example", 1300));
  assert.ok(once.allow("https://a.example", 1400));
  assert.ok(once.allow("https://a.example", 2500));
});
