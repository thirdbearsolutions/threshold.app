// Run with: npm test

import { test } from "node:test";
import assert from "node:assert/strict";
import type { SessionEvent } from "./api";
import { openQuestions, qName, questionsAnsweredBy, questionsOf, questionsRaisedIn } from "./questions.ts";
import { splitAtRestart } from "./threads.ts";

function ev(seq: number, o: Partial<SessionEvent>): SessionEvent {
  return { seq, at_ms: seq, from: "agent", revision: null, kind: "note", ...o };
}

const log = [
  ev(1, { kind: "brief", title: "t" }),
  ev(2, { from: "human", text: "how far do we type the client?" }),
  ev(3, { kind: "reply", in_reply_to: 2, text: "two ways to go" }),
  ev(4, { kind: "question", title: "Type the client?", options: ["all of it", "ids only"], recommendation: "ids only", thread: 3 }),
  ev(5, { kind: "question", title: "Where do refusals land?" }),
  ev(6, { from: "human", text: "ids only", in_reply_to: 4 }),
  ev(7, { from: "human", kind: "settled", question: 4, resolved_by: 6 }),
  ev(8, { from: "human", text: "on another line: refusals go to the log", file: "a.ts", line: 3 }),
  ev(9, { kind: "question", title: "Admin?" }),
  ev(10, { kind: "settled", question: 9, withdrawn: true }),
  // Names a note, not a question: changes nothing.
  ev(11, { kind: "settled", question: 2, withdrawn: true }),
];

test("questions are numbered in log order and say where they stand", () => {
  const qs = questionsOf(log);
  assert.deepEqual(qs.map((q) => [qName(q), q.event.seq, q.state]), [["Q1", 4, "answered"], ["Q2", 5, "open"], ["Q3", 9, "withdrawn"]]);
  assert.equal(qs[0].answer?.seq, 6);
  assert.equal(qs[0].settledBy, "human");
  assert.equal(qs[2].settledBy, "agent");
  assert.deepEqual(openQuestions(log).map((q) => q.number), [2]);
});

test("a question links to the thread it came from, and the thread to it", () => {
  // Asked from seq 3, a reply in the thread rooted at 2.
  assert.equal(questionsOf(log)[0].source, 2);
  assert.equal(questionsOf(log)[1].source, null);
  assert.deepEqual(questionsRaisedIn(log, 2).map((q) => q.number), [1]);
  assert.deepEqual(questionsRaisedIn(log, 8).map((q) => q.number), []);
});

test("Claude can settle a question by an answer given somewhere else", () => {
  const events = [...log, ev(12, { kind: "settled", question: 5, resolved_by: 8 })];
  const q2 = questionsOf(events)[1];
  assert.equal(q2.state, "answered");
  assert.equal(q2.answer?.seq, 8);
  assert.equal(q2.settledBy, "agent");
  assert.deepEqual(questionsAnsweredBy(events, 8).map((q) => q.number), [2]);
  assert.deepEqual(openQuestions(events), []);
});

test("the latest settled event counts, and one before the question does not", () => {
  const events = [ev(1, { kind: "settled", question: 2, withdrawn: true }), ev(2, { kind: "question", title: "q" })];
  assert.equal(questionsOf(events)[0].state, "open");
  const more = [...events, ev(3, { kind: "settled", question: 2, withdrawn: true }), ev(4, { from: "human", text: "yes" }), ev(5, { from: "human", kind: "settled", question: 2, resolved_by: 4 })];
  assert.equal(questionsOf(more)[0].state, "answered");
  assert.equal(questionsOf(more)[0].answer?.seq, 4);
});

test("only a note from the reviewer answers a question", () => {
  const events = [ev(1, { kind: "question", title: "q" }), ev(2, { kind: "reply", text: "I'll pick" }), ev(3, { kind: "settled", question: 1, resolved_by: 2 }), ev(4, { kind: "settled", question: 1, resolved_by: 99 })];
  assert.equal(questionsOf(events)[0].state, "open");
});

test("an open question survives a re-send, a settled one goes to history", () => {
  const events = [...log, ev(12, { kind: "revised", to: "main...HEAD", restart: true }), ev(13, { kind: "brief", title: "again" })];
  const { view, history } = splitAtRestart(events);
  assert.ok(view.some((e) => e.seq === 5), "Q2 is still open");
  assert.ok(history.some((e) => e.seq === 4) && history.some((e) => e.seq === 9), "settled ones are history");
  // Numbering stays the log's, so Q2 is still Q2 in the view.
  assert.equal(openQuestions(events)[0].number, 2);
});

test("a question answered after a re-send stays in view with its answer", () => {
  const events = [ev(1, { kind: "brief" }), ev(2, { kind: "question", title: "q" }), ev(3, { kind: "revised", to: "x", restart: true }), ev(4, { from: "human", text: "yes", in_reply_to: 2 }), ev(5, { from: "human", kind: "settled", question: 2, resolved_by: 4 })];
  assert.deepEqual(splitAtRestart(events).view.map((e) => e.seq), [1, 2, 3, 4, 5]);
  // A settled event that doesn't count leaves it open, and in view.
  const bogus = [ev(1, { kind: "brief" }), ev(2, { kind: "question", title: "q" }), ev(3, { kind: "reply", text: "mine" }), ev(4, { kind: "settled", question: 2, resolved_by: 3 }), ev(5, { kind: "revised", to: "x", restart: true })];
  assert.ok(splitAtRestart(bogus).view.some((e) => e.seq === 2));
});
