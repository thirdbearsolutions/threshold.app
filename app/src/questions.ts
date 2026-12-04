// Claude's open questions: the decisions it needs from the reviewer,
// numbered Q1, Q2… so either side can name one without a log seq.
// Mirrors `questions` in the core crate.

import type { SessionEvent } from "./api";

export interface Question {
  /** 1 for Q1: its place among the log's questions. */
  number: number;
  event: SessionEvent;
  state: "open" | "answered" | "withdrawn";
  /** The reviewer's note that answered it, once one has. */
  answer: SessionEvent | null;
  /** Who settled it. */
  settledBy: "human" | "agent" | null;
  /** The thread it came up in, by its root, if it came up in one. */
  source: number | null;
}

/** Every question in the log, in order. The latest `settled` event for a
 *  question is the one that counts; one naming anything but a question,
 *  or answered by anything but a note from the reviewer, is ignored. */
export function questionsOf(events: SessionEvent[]): Question[] {
  const bySeq = new Map(events.map((e) => [e.seq, e]));
  return events
    .filter((e) => e.kind === "question")
    .map((q, i) => {
      // Only the reviewer answers a question: a settled event naming
      // anything but one of their notes doesn't count.
      const answers = (seq: number | null | undefined) => seq != null && bySeq.get(seq)?.from === "human" && bySeq.get(seq)?.kind === "note";
      const settled = [...events].reverse().find((e) => e.kind === "settled" && e.question === q.seq && e.seq > q.seq && (e.withdrawn || answers(e.resolved_by)));
      const answer = settled?.resolved_by != null ? bySeq.get(settled.resolved_by) ?? null : null;
      const source = q.thread != null && bySeq.has(q.thread) ? rootIn(bySeq, q.thread) : null;
      return {
        number: i + 1,
        event: q,
        state: !settled ? "open" : settled.withdrawn ? "withdrawn" : "answered",
        answer,
        settledBy: settled ? (settled.from === "human" ? "human" : "agent") : null,
        source,
      };
    });
}

/** The note that opened the thread `seq` is in. As `rootOf` in
 *  threads.ts, kept here so this module stands alone in tests. */
function rootIn(bySeq: Map<number, SessionEvent>, seq: number): number {
  let cur = seq;
  for (let guard = 0; guard < 1000; guard++) {
    const parent = bySeq.get(cur)?.in_reply_to;
    if (parent == null || parent >= cur || !bySeq.has(parent)) break;
    cur = parent;
  }
  return cur;
}

/** The questions nobody has settled, in order. */
export function openQuestions(events: SessionEvent[]): Question[] {
  return questionsOf(events).filter((q) => q.state === "open");
}

/** The questions raised in the thread rooted at `root`. */
export function questionsRaisedIn(events: SessionEvent[], root: number): Question[] {
  return questionsOf(events).filter((q) => q.source === root);
}

/** The questions a message answered. */
export function questionsAnsweredBy(events: SessionEvent[], seq: number): Question[] {
  return questionsOf(events).filter((q) => q.answer?.seq === seq);
}

/** "Q3", the name either side uses for a question. */
export function qName(q: Question): string {
  return `Q${q.number}`;
}
