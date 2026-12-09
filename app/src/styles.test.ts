import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const css = readFileSync(new URL("./styles.css", import.meta.url), "utf8");

/** The declarations of the first rule whose selector is exactly `sel`. */
function rule(sel: string): string {
  const at = css.search(new RegExp(`(^|\\n)${sel.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")} \\{`));
  assert.ok(at >= 0, `no rule for ${sel}`);
  return css.slice(css.indexOf("{", at) + 1, css.indexOf("}", at));
}

test("the unread badge stays one pill in a crowded row", () => {
  const badge = rule(".unread-badge");
  assert.match(badge, /white-space: nowrap/);
  assert.match(badge, /flex: 0 0 auto/);
  assert.match(badge, /border-radius: 999px/);
});

test("in a thread card's top row, the anchor gives way and the time stays whole", () => {
  assert.match(rule(".chat-card-top .anchor-chip"), /flex: 0 1 auto/);
  assert.match(rule(".chat-card-top .msg-time"), /white-space: nowrap/);
});
