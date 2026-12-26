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

import { wakeOffer, WAKE_WAIT_MS } from "./presence.ts";

test("wake: offered only when nobody is listening, a command is set, and it can run", () => {
  const set = { command: "claude --resume {session}", needs_session: true };
  const away = { listening: 0, agents: [], left_at_ms: now - 5 * 60_000, left_because: "stopped" as const, session: "s1" };
  assert.deepEqual(wakeOffer(away, set, undefined, null, now), { kind: "button" });
  assert.equal(wakeOffer(away, { command: "", needs_session: false }, undefined, null, now), null, "no command");
  assert.equal(wakeOffer(away, null, undefined, null, now), null, "setting not loaded");
  assert.equal(wakeOffer({ ...away, listening: 1, left_at_ms: null, left_because: null }, set, undefined, null, now), null, "listening");
  assert.equal(wakeOffer({ ...away, left_at_ms: now - 30_000, left_because: "read" }, set, undefined, null, now), null, "busy with what it read");
  assert.equal(wakeOffer(null, set, undefined, null, now), null, "no presence at all");
  assert.equal(wakeOffer({ ...away, session: undefined }, set, undefined, null, now), null, "needs a session it doesn't know");
  assert.deepEqual(wakeOffer({ ...away, session: undefined }, { command: "open -a Terminal", needs_session: false }, undefined, null, now), { kind: "button" });
});

test("wake: waking for a minute, then says nothing came, unless the agent showed up", () => {
  const set = { command: "x {session}", needs_session: true };
  const away = { listening: 0, agents: [], left_at_ms: now - 5 * 60_000, left_because: "stopped" as const, session: "s1" };
  const woke = now - 10_000;
  assert.deepEqual(wakeOffer(away, set, woke, null, now), { kind: "waking", running: false });
  assert.deepEqual(wakeOffer(away, set, woke, null, woke + WAKE_WAIT_MS + 1), { kind: "nothing" });
  // It came and is listening: the line says so, nothing else.
  assert.equal(wakeOffer({ ...away, listening: 1, left_at_ms: null, left_because: null }, set, woke, null, now), null);
  // It came, answered and left again: back to the plain button.
  assert.deepEqual(wakeOffer({ ...away, left_at_ms: now - 1000 }, set, woke, null, now + WAKE_WAIT_MS), { kind: "button" });
  // It answered without waiting (read, replied): not "nothing came".
  assert.deepEqual(wakeOffer(away, set, woke, now - 2000, woke + WAKE_WAIT_MS + 1), { kind: "button" });
});

test("wake: a command that fails says so at once", () => {
  const set = { command: "x {session}", needs_session: true };
  const away = { listening: 0, agents: [], left_at_ms: now - 5 * 60_000, left_because: "stopped" as const, session: "s1" };
  const woke = now - 3000;
  assert.deepEqual(wakeOffer(away, set, woke, null, now, { running: false, exit_code: 127 }), { kind: "failed", code: 127 });
  assert.deepEqual(wakeOffer(away, set, woke, null, now, { running: false, exit_code: 0 }), { kind: "waking", running: false }, "ended well: wait for the agent");
  assert.deepEqual(wakeOffer(away, set, woke, now - 1000, now, { running: false, exit_code: 1 }), { kind: "button" }, "it answered anyway");
});

test("wake: a command still running a minute on is still running, not 'nothing came'", () => {
  const set = { command: "x {session}", needs_session: true };
  const away = { listening: 0, agents: [], left_at_ms: now - 5 * 60_000, left_because: "stopped" as const, session: "s1" };
  const woke = now - 3000;
  const run = { running: true, exit_code: null };
  assert.deepEqual(wakeOffer(away, set, woke, null, now, run), { kind: "waking", running: true });
  assert.deepEqual(wakeOffer(away, set, woke, null, woke + WAKE_WAIT_MS + 1, run), { kind: "still" });
  assert.deepEqual(wakeOffer(away, set, woke, null, now, { running: false, exit_code: -15 }), { kind: "failed", code: -15 }, "stopped by a signal");
});
