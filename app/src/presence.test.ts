import { test } from "node:test";
import assert from "node:assert/strict";
import { presenceLine, sinceText, unheardText } from "./presence.ts";

const now = 10_000_000;

test("no watcher folder: nothing is said", () => {
  assert.equal(presenceLine(null, now), null);
  assert.equal(unheardText(undefined, now), null);
});

test("one or several listening", () => {
  assert.equal(presenceLine({ listening: 1, agents: ["Claude Code"], left_at_ms: null, left_because: null }, now)?.text, "Claude is listening");
  assert.equal(presenceLine({ listening: 2, agents: [], left_at_ms: null, left_because: null }, now)?.text, "2 agents listening");
  assert.equal(unheardText({ listening: 1, agents: [], left_at_ms: null, left_because: null }, now), null);
});

test("stopped, and when", () => {
  const p = { listening: 0, agents: [], left_at_ms: now - 4 * 60_000, left_because: "stopped" as const };
  assert.equal(presenceLine(p, now)?.text, "Claude stopped listening 4 min ago");
  assert.equal(presenceLine(p, now)?.state, "away");
  const u = unheardText(p, now)!;
  assert.ok(u.away);
  assert.match(u.text, /^Nobody is listening: this waits until Claude's session is resumed/);
});

test("stopped to work on what it read is busy, not away", () => {
  const p = { listening: 0, agents: [], left_at_ms: now - 30_000, left_because: "read" as const };
  assert.equal(presenceLine(p, now)?.text, "Claude stopped listening just now to work on what you sent");
  assert.equal(unheardText(p, now)?.away, false);
});

test("since", () => {
  assert.equal(sinceText(now - 90 * 60_000, now), "2 h ago");
  assert.equal(sinceText(now - 26 * 3600_000, now), "1 day ago");
  assert.equal(sinceText(now - 3 * 86400_000, now), "3 days ago");
});

test("busy for a while, then gone", () => {
  const p = { listening: 0, agents: [], left_at_ms: now - 20 * 60_000, left_because: "read" as const };
  assert.equal(presenceLine(p, now)?.state, "away");
  assert.equal(presenceLine(p, now)?.text, "Claude stopped listening 20 min ago");
});

test("an agent that names itself is called that", () => {
  assert.equal(presenceLine({ listening: 1, agents: ["Codex"], left_at_ms: null, left_because: null }, now)?.text, "Codex is listening");
  assert.equal(presenceLine({ listening: 1, agents: ["Claude Code"], left_at_ms: null, left_because: null }, now)?.text, "Claude is listening");
  assert.equal(presenceLine({ listening: 0, agents: ["Codex"], left_at_ms: now - 60_000, left_because: "stopped" }, now)?.text, "Codex stopped listening 1 min ago");
});

test("busy with another part of the group", () => {
  const p = { listening: 0, agents: [], left_at_ms: now - 60_000, left_because: "elsewhere" as const };
  assert.equal(presenceLine(p, now)?.text, "Claude stopped listening 1 min ago to work on another part");
  assert.equal(unheardText(p, now)?.away, false);
});
