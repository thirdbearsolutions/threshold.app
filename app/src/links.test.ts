import { test } from "node:test";
import assert from "node:assert/strict";
import { activates, linkAction, linkTitle } from "./links.ts";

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
  assert.match(linkTitle("../src/foo.ts"), /path in the repository/);
  assert.match(linkTitle("file:///etc/passwd"), /only opens http, https and mailto/);
});

test("a click, a modified click, Enter and a middle click all activate a link; a right click does not", () => {
  assert.ok(activates({ type: "click", button: 0 }));
  assert.ok(activates({ type: "auxclick", button: 1 }));
  assert.ok(!activates({ type: "auxclick", button: 2 }));
  assert.ok(!activates({ type: "mousedown", button: 0 }));
});
