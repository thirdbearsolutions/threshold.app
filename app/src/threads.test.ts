// Run with: npm test

import { test } from "node:test";
import assert from "node:assert/strict";
import type { SessionEvent } from "./api";
import { ackOf, acksInUse, firstUnread, pendingText, unseenDue, UNSEEN_AFTER_MS, openThreads, repeatedFlags, resolutionOf, restartedAt, rootOf, splitAtRestart, threadOf, withoutRepeatedFlags } from "./threads.ts";

function ev(seq: number, o: Partial<SessionEvent>): SessionEvent {
  return { seq, at_ms: seq, from: "agent", revision: null, kind: "note", ...o };
}

test("a reply to a reply is in the thread", () => {
  const events = [
    ev(1, { kind: "brief" }),
    ev(2, { from: "human", text: "why?" }),
    ev(3, { kind: "reply", in_reply_to: 2, text: "because" }),
    ev(4, { kind: "note", from: "human", in_reply_to: 3, text: "and then?" }),
    // Claude answering the reviewer's latest message, not the root.
    ev(5, { kind: "reply", in_reply_to: 4, text: "then this" }),
    ev(6, { from: "human", text: "another thread" }),
    ev(7, { kind: "reply", in_reply_to: 6, text: "elsewhere" }),
  ];
  assert.deepEqual(threadOf(events, 2).map((e) => e.seq), [2, 3, 4, 5]);
  assert.deepEqual(threadOf(events, 6).map((e) => e.seq), [6, 7]);
});

test("a mark or verdict pointing nowhere joins nothing", () => {
  const events = [ev(2, { from: "human", text: "q" }), ev(3, { kind: "verdict", in_reply_to: 2 })];
  assert.deepEqual(threadOf(events, 2).map((e) => e.seq), [2]);
});

test("a flag re-sent with each revision shows once, as its newest copy", () => {
  const flag = { file: "pay.py", line_content: "return normalize_amount(amount), currency", flag: "attention" as const, text: "look here" };
  const events = [
    ev(1, { kind: "brief" }),
    ev(3, { ...flag, line: 40 }),
    ev(10, { kind: "revised" }),
    ev(14, { ...flag, line: 44 }),
    ev(20, { kind: "revised" }),
    ev(23, { ...flag, line: 47 }),
    // Same line, different words: a different flag.
    ev(24, { ...flag, text: "and this" }),
  ];
  assert.deepEqual([...repeatedFlags(events).keys()].sort((a, b) => a - b), [3, 14]);
  assert.equal(repeatedFlags(events).get(3), 23, "shown in its place: the newest copy");
  assert.deepEqual(withoutRepeatedFlags(events).map((e) => e.seq), [1, 10, 20, 23, 24]);
});

test("an answered copy from this revision stands in for the bare copies", () => {
  const flag = { file: "a.ts", line_content: "x()", flag: "caution" as const, text: "risky" };
  const events = [ev(2, flag), ev(3, { from: "human", in_reply_to: 2, text: "why?" }), ev(5, flag), ev(6, { ...flag, line_content: "  x()  " })];
  assert.deepEqual([...repeatedFlags(events).entries()].sort(), [[5, 2], [6, 2]]);
});

test("after a revision the newest copy stays beside an answered older one", () => {
  // The older copy may be outdated once the code moved; the newest was
  // written against the code on screen, so the line keeps its flag.
  const flag = { file: "a.ts", line_content: "x()", flag: "caution" as const, text: "risky" };
  const events = [ev(2, flag), ev(3, { from: "human", in_reply_to: 2, text: "why?" }), ev(4, { kind: "revised" }), ev(5, flag), ev(6, { kind: "revised" }), ev(7, flag)];
  assert.deepEqual([...repeatedFlags(events).entries()], [[5, 7]]);
});

test("the reviewer's notes are never folded, however alike", () => {
  const events = [ev(2, { from: "human", file: "a.ts", line_content: "x()", text: "?" }), ev(3, { from: "human", file: "a.ts", line_content: "x()", text: "?" })];
  assert.equal(repeatedFlags(events).size, 0);
});

test("a thread is settled by whoever resolved it, until someone says more", () => {
  const events: SessionEvent[] = [
    ev(1, { flag: "caution", text: "look" }), // a pointer, not a conversation
    ev(2, { from: "human", text: "why?" }),
    ev(3, { kind: "reply", in_reply_to: 2, text: "because" }),
    ev(4, { from: "human", text: "and this?" }),
  ];
  const open = () => openThreads(events).map((e) => e.seq);
  assert.deepEqual(open(), [2, 4]);
  assert.equal(resolutionOf(events, 2), null);

  // Claude says it has dealt with it, naming its reply rather than the root.
  events.push(ev(5, { kind: "resolved", thread: 3 }));
  assert.equal(rootOf(events, 3), 2);
  assert.equal(resolutionOf(events, 2), "agent");
  // Claude's claim does not take a thread off the reviewer's count.
  assert.deepEqual(open(), [2, 4]);

  // The reviewer has more to say: live again.
  events.push(ev(6, { from: "human", in_reply_to: 3, text: "not quite" }));
  assert.equal(resolutionOf(events, 2), null);
  assert.deepEqual(open(), [2, 4]);

  // The latest resolution is the one that counts.
  events.push(ev(7, { kind: "reply", in_reply_to: 6, text: "fixed" }));
  events.push(ev(8, { kind: "resolved", thread: 2 }));
  events.push(ev(9, { kind: "resolved", from: "human", thread: 2 }));
  assert.equal(resolutionOf(events, 2), "human");
  // Claude resolving it again afterwards does not displace the reviewer's.
  events.push(ev(109, { kind: "resolved", thread: 2 }));
  assert.equal(resolutionOf(events, 2), "human");
  events.pop();

  // An answered flag is a conversation and can be settled like one.
  events.push(ev(10, { from: "human", in_reply_to: 1, text: "noted" }));
  assert.deepEqual(open(), [1, 4]);
  events.push(ev(11, { kind: "resolved", from: "human", thread: 1 }));
  assert.deepEqual(open(), [4]);

  // Resolving something that is not in the log settles nothing.
  events.push(ev(12, { kind: "resolved", thread: 99 }));
  assert.deepEqual(open(), [4]);
  assert.equal(resolutionOf(events, 99), null);

  // Claude cannot fold away a note it has not answered, nor its own flag.
  events.push(ev(13, { kind: "resolved", thread: 4 }));
  assert.equal(resolutionOf(events, 4), null);
  events.push(ev(14, { flag: "context", text: "odd, but fine" }));
  events.push(ev(15, { kind: "resolved", thread: 14 }));
  assert.equal(resolutionOf(events, 14), null);
});

test("a re-send starts a fresh view and keeps what the reviewer is still waiting on", () => {
  const events = [
    ev(1, { kind: "brief", title: "First go" }),
    ev(2, { kind: "bundle" }),
    ev(3, { flag: "caution", file: "a.rs", line_content: "x", text: "old flag" }),
    ev(4, { from: "human", text: "settled question" }),
    ev(5, { kind: "reply", in_reply_to: 4, text: "answer" }),
    ev(6, { kind: "resolved", from: "human", thread: 4 }),
    ev(7, { from: "human", file: "a.rs", text: "still open" }),
    ev(8, { kind: "verdict", from: "human", verdict: "rejected" }),
  ];
  assert.equal(restartedAt(events), 0);
  assert.deepEqual(splitAtRestart(events), { view: events, history: [] });

  // A plain revision is not a re-send.
  events.push(ev(9, { kind: "revised", to: "main...HEAD" }));
  assert.equal(restartedAt(events), 0);

  events.push(ev(10, { kind: "revised", to: "main...HEAD", restart: true }));
  let { view, history } = splitAtRestart(events);
  // No new brief yet: the last one stands, so the review still says what it is.
  assert.deepEqual(view.map((e) => e.seq), [1, 7, 10]);
  assert.deepEqual(history.map((e) => e.seq), [2, 3, 4, 5, 6, 8, 9]);

  events.push(ev(11, { kind: "brief", title: "Second go" }));
  ({ view, history } = splitAtRestart(events));
  assert.deepEqual(view.map((e) => e.seq), [7, 10, 11]);
  assert.ok(history.some((e) => e.seq === 1));

  // Once the reviewer settles the carried-over thread, it joins the history
  // with its resolution.
  events.push(ev(12, { kind: "reply", in_reply_to: 7, text: "fixed in the re-send" }));
  events.push(ev(13, { kind: "resolved", from: "human", thread: 7 }));
  ({ view } = splitAtRestart(events));
  assert.ok(!view.some((e) => e.seq === 7));
});

test("a note shows the latest of Claude's acks and its replies, and only for the reviewer's notes", () => {
  const ev = (seq: number, from: "human" | "agent", kind: string, more: object = {}) => ({ seq, at_ms: seq * 1000, from, revision: null, kind, ...more }) as any;
  const events = [
    ev(1, "human", "note", { text: "why?" }),
    ev(2, "human", "note", { text: "and this?" }),
    ev(3, "agent", "ack", { state: "seen", of: [1, 2] }),
    ev(4, "agent", "ack", { state: "working", of: [1] }),
    ev(5, "agent", "reply", { in_reply_to: 1, text: "because" }),
    ev(6, "human", "note", { in_reply_to: 5, text: "ok, and?" }),
    ev(7, "agent", "ack", { state: "pondering", of: [2] }),
  ];
  assert.equal(ackOf(events, 1), "done", "a reply in its thread after it");
  assert.equal(ackOf(events, 2), "seen", "an unknown state changes nothing");
  assert.equal(ackOf(events, 6), null, "the follow-up hasn't been seen");
  assert.equal(ackOf(events, 5), null, "Claude's own message carries no mark");
  const later = [...events, ev(8, "agent", "ack", { state: "working", of: [6] })];
  assert.equal(ackOf(later, 6), "working");
  // An ack that comes before the note doesn't count for it.
  assert.equal(ackOf([ev(1, "agent", "ack", { state: "seen", of: [2] }), ev(2, "human", "note")], 2), null);
});

test("a thread waiting on Claude says where it stands, and calls a note unseen only once Claude is known to ack", () => {
  // Written after Claude's first ack, so it can be called unseen.
  const note = { seq: 5, at_ms: 0, from: "human", revision: null, kind: "note", text: "?" } as any;
  const late = UNSEEN_AFTER_MS + 1;
  assert.equal(pendingText([note], note, 10).text, "waiting for Claude…", "an older skill never acks");
  assert.match(pendingText([note], note, late).text, /^waiting for Claude… Claude answers only while its session is running\. If its session has ended, resume it/, "after a minute, says how to reach it");
  assert.equal(pendingText([note], note, late).state, null, "but not as a warning: it may be an older skill");
  const elsewhere = { seq: 2, at_ms: 0, from: "agent", revision: null, kind: "ack", state: "seen", of: [99] } as any;
  assert.equal(acksInUse([note, elsewhere]), true);
  assert.equal(pendingText([elsewhere, note], note, 10).state, null, "not yet");
  assert.equal(pendingText([elsewhere, note], note, late).state, "unseen");
  assert.match(pendingText([elsewhere, note], note, late).text, /ask it in its session to keep waiting on the review; if the session has ended, resume it/, "says how to bring Claude back");
  const working = { ...elsewhere, seq: 6, state: "working", of: [5] };
  assert.match(pendingText([elsewhere, note, working], note, late).text, /working on it/);
});

test("a busy Claude isn't called unwatched, and the moment a note will be is known", () => {
  const other = { seq: 2, at_ms: 0, from: "human", revision: null, kind: "note", text: "!" } as any;
  const working = { seq: 3, at_ms: 0, from: "agent", revision: null, kind: "ack", state: "working", of: [2] } as any;
  const note = { seq: 4, at_ms: 0, from: "human", revision: null, kind: "note", text: "?" } as any;
  const late = UNSEEN_AFTER_MS + 5;
  assert.equal(pendingText([other, working, note], note, late).state, null, "working on another note");
  const seenOther = { seq: 3, at_ms: 0, from: "agent", revision: null, kind: "ack", state: "seen", of: [2] } as any;
  assert.equal(pendingText([other, seenOther, note], note, late).state, "unseen");
  assert.equal(unseenDue([other, seenOther, note], 10), UNSEEN_AFTER_MS + 1);
  assert.equal(unseenDue([other, seenOther, note], late), null, "already due");
  assert.equal(unseenDue([note], 10), UNSEEN_AFTER_MS + 1, "Claude never acks here: look again when the hint is due");
  assert.equal(unseenDue([note], late), null, "already shown");
  const answered = { seq: 6, at_ms: 0, from: "agent", revision: null, kind: "reply", in_reply_to: 4, text: "!" } as any;
  assert.equal(unseenDue([note, answered], 10), null, "Claude has spoken since: nothing to look again for");
});

test("a leftover working ack stops holding back the warning once Claude revises, and older notes aren't flagged", () => {
  const ev = (seq: number, from: "human" | "agent", kind: string, more: object = {}) => ({ seq, at_ms: 0, from, revision: null, kind, ...more }) as any;
  const late = UNSEEN_AFTER_MS + 5;
  // Note 1 was read by an older skill that never acked.
  const events = [ev(1, "human", "note"), ev(2, "human", "note"), ev(3, "agent", "ack", { state: "working", of: [2] }), ev(4, "human", "note")];
  assert.equal(pendingText(events, events[3], late).state, null, "busy on note 2");
  const revised = [...events, ev(5, "agent", "revised", { to: "x" })];
  assert.equal(pendingText(revised, events[3], late).state, "unseen", "the revision ended the work");
  assert.equal(pendingText(revised, events[0], late).state, null, "from before the first ack");
});

test("a big log is quick to ask about", () => {
  const events: any[] = [];
  for (let i = 1; i <= 3000; i += 3) {
    events.push({ seq: i, at_ms: 0, from: "human", revision: null, kind: "note", text: "?" });
    events.push({ seq: i + 1, at_ms: 0, from: "agent", revision: null, kind: "ack", state: "seen", of: [i] });
    events.push({ seq: i + 2, at_ms: 0, from: "agent", revision: null, kind: "reply", in_reply_to: i, text: "!" });
  }
  const t = performance.now();
  for (const e of events) ackOf(events, e.seq);
  unseenDue(events, 0);
  assert.ok(performance.now() - t < 500, "linear, not quadratic");
});

test("after a re-send, a carried-over note keeps the ack it had", () => {
  const ev = (seq: number, from: "human" | "agent", kind: string, more: object = {}) => ({ seq, at_ms: 0, from, revision: null, kind, ...more }) as any;
  const events = [ev(1, "agent", "brief"), ev(2, "human", "note"), ev(3, "agent", "ack", { state: "working", of: [2] }), ev(4, "agent", "revised", { to: "x", restart: true }), ev(5, "agent", "brief")];
  const { view } = splitAtRestart(events);
  assert.equal(ackOf(view, 2), "working");
});

test("a thread opened for its new replies lands on the first one", () => {
  const thread = [
    ev(2, { from: "human", text: "why?" }),
    ev(3, { kind: "reply", in_reply_to: 2, text: "because" }),
    ev(4, { kind: "note", from: "human", in_reply_to: 3, text: "and then?" }),
    ev(5, { kind: "reply", in_reply_to: 4, text: "then this" }),
    ev(6, { kind: "reply", in_reply_to: 4, text: "and also" }),
  ];
  // Read up to Claude's first answer: the next answer is the new one.
  assert.equal(firstUnread(thread, 3), 5);
  // Never opened: Claude's first message.
  assert.equal(firstUnread(thread, 0), 3);
  // All read: nowhere to land, so the thread stays where it was.
  assert.equal(firstUnread(thread, 6), null);
  // The reviewer's own messages are never unread.
  assert.equal(firstUnread(thread.slice(0, 1), 0), null);
});

test("a flag that starts a thread is not where its new reply is", () => {
  const thread = [
    ev(2, { flag: "caution", text: "irreversible" }),
    ev(3, { from: "human", kind: "note", in_reply_to: 2, text: "what if it fails?" }),
    ev(4, { kind: "reply", in_reply_to: 3, text: "it stops" }),
  ];
  assert.equal(firstUnread(thread, 0), 4);
});

test("a settled question's new comment is where it lands, not its title", () => {
  const thread = [
    ev(2, { kind: "question", text: "per page or per book?" }),
    ev(3, { kind: "reply", in_reply_to: 2, text: "withdrawn: the code decided it" }),
  ];
  assert.equal(firstUnread(thread, 0), 2);
  assert.equal(firstUnread(thread, 0, true), 3);
});

test("with presence known, a note nobody is listening for says so at once", () => {
  const events = [ev(1, { kind: "brief" }), ev(2, { from: "human", kind: "note", text: "why?", at_ms: 1000 })];
  const away = { listening: 0, agents: [], left_at_ms: 0 + 1, left_because: "stopped" as const };
  const p = pendingText(events, events[1], 2000, away);
  assert.equal(p.state, "unseen");
  assert.match(p.text, /^Nobody will see this yet/);
  const here = { listening: 1, agents: [], left_at_ms: null, left_because: null };
  // Listening: no guess, however long it has been.
  assert.deepEqual(pendingText(events, events[1], 1000 + 10 * UNSEEN_AFTER_MS, here), { text: "waiting for Claude…", state: null });
  assert.equal(unseenDue(events, 1500, here), null);
  // Picked up: that wins over who is listening.
  const acked = [...events, ev(3, { kind: "ack", state: "seen", of: [2] })];
  assert.equal(pendingText(acked, events[1], 2000, away).state, "seen");
});
