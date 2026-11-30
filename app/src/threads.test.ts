// Run with: npm test

import { test } from "node:test";
import assert from "node:assert/strict";
import type { SessionEvent } from "./api";
import { openThreads, repeatedFlags, resolutionOf, rootOf, threadOf, withoutRepeatedFlags } from "./threads.ts";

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
