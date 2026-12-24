// Which messages make up a conversation. Shared by the phone and its
// tests; the desktop and the server group threads the same way.

import type { AckState, Presence, SessionEvent } from "./api";
import { unheardText } from "./presence.ts";

/** Every message in the thread rooted at `root`, root first.
 *
 *  The whole chain, not only direct answers to the root: Claude often
 *  answers the reviewer's latest message rather than the first one, and a
 *  reply to a reply is still in the conversation. Events are append-only
 *  and a reply follows what it answers, so one forward pass closes it. */
export function threadOf(events: SessionEvent[], root: number): SessionEvent[] {
  const ids = new Set<number>([root]);
  for (const e of events) {
    if ((e.kind === "note" || e.kind === "reply" || e.kind === "item") && e.in_reply_to != null && ids.has(e.in_reply_to)) ids.add(e.seq);
  }
  return events.filter((e) => ids.has(e.seq));
}

/** Claude's flags that repeat another flag word for word, each mapped to
 *  the copy that is shown in its place.
 *
 *  An agent that sends the same flag again after a `revised` event has
 *  said nothing new, and without this the line shows one mark per
 *  revision. Same file, line text (ignoring surrounding whitespace), kind
 *  and words make a copy. A copy someone has answered is a conversation
 *  and always stays. The newest copy stays too, since it was written
 *  against the code on screen, unless an answered copy was also written
 *  after the last revision. Every other copy is hidden. */
export function repeatedFlags(events: SessionEvent[]): Map<number, number> {
  const groups = new Map<string, SessionEvent[]>();
  for (const e of events) {
    if (e.kind !== "note" || e.from !== "agent" || !e.flag || e.in_reply_to != null) continue;
    const key = JSON.stringify([e.file ?? null, (e.line_content ?? "").trim(), e.flag, e.text ?? ""]);
    groups.set(key, [...(groups.get(key) ?? []), e]);
  }
  const lastRevised = Math.max(0, ...events.filter((e) => e.from === "agent" && e.kind === "revised").map((e) => e.seq));
  const hidden = new Map<number, number>();
  for (const copies of groups.values()) {
    if (copies.length < 2) continue;
    const answered = copies.filter((c) => threadOf(events, c.seq).length > 1);
    const current = answered.filter((c) => c.seq > lastRevised);
    const newest = copies[copies.length - 1];
    const shown = current.length ? current[current.length - 1] : newest;
    for (const c of copies) if (c !== shown && !answered.includes(c)) hidden.set(c.seq, shown.seq);
  }
  return hidden;
}

/** The log as the reviewer should see it: without repeated flags. */
export function withoutRepeatedFlags(events: SessionEvent[]): SessionEvent[] {
  const hidden = repeatedFlags(events);
  return hidden.size ? events.filter((e) => !hidden.has(e.seq)) : events;
}

/** The note that opened the thread `e` belongs to. */
export function rootOf(events: SessionEvent[], seq: number): number {
  const bySeq = new Map(events.map((x) => [x.seq, x]));
  let cur = seq;
  for (let guard = 0; guard < 1000; guard++) {
    const parent = bySeq.get(cur)?.in_reply_to;
    // A parent always comes first; anything else is a malformed log.
    if (parent == null || parent >= cur || !bySeq.has(parent)) break;
    cur = parent;
  }
  return cur;
}

/** Who settled the thread rooted at `root`, if it is settled now.
 *
 *  A thread is settled by its latest `resolved` event, and only while
 *  that is the last word in it: a note or reply written afterwards means
 *  someone had more to say, and the thread is live again. The reviewer
 *  resolving a thread accepts the answer. Claude resolving one is its
 *  claim to have dealt with it, which is shown differently. */
export function resolutionOf(events: SessionEvent[], root: number): "human" | "agent" | null {
  const members = threadOf(events, root);
  if (!members.length) return null;
  const last = members[members.length - 1];
  // Every resolution of this thread that still stands: written after
  // the last thing said in it.
  const standing = events.filter((e) => e.kind === "resolved" && e.seq > last.seq && e.thread != null && rootOf(events, e.thread) === root).map((e) => e.from);
  // The reviewer's stands whatever Claude appends after it: only saying
  // more reopens a thread.
  if (standing.includes("human")) return "human";
  // Claude's counts only as the answer to a conversation: the reviewer
  // has spoken in the thread and Claude's is the last message in it.
  // It cannot fold away its own flag, nor a note it has not answered.
  return standing.includes("agent") && last.from === "agent" && members.some((m) => m.from === "human") ? "agent" : null;
}

/** A thread is a conversation once someone has spoken in it. A flag
 *  nobody has answered is a pointer into the code, and is not one. */
export function isConversation(events: SessionEvent[], root: SessionEvent): boolean {
  return !root.flag || threadOf(events, root.seq).length > 1;
}

/** The notes that opened a conversation the reviewer has not settled,
 *  in order: what is still open on the review. A thread Claude marked
 *  resolved is still open until the reviewer agrees, so the count is
 *  the reviewer's and Claude cannot empty it. */
export function openThreads(events: SessionEvent[]): SessionEvent[] {
  return withoutRepeatedFlags(events).filter(
    (e) => e.kind === "note" && e.in_reply_to == null && isConversation(events, e) && resolutionOf(events, e.seq) !== "human",
  );
}

/** The `seq` of Claude's latest re-send (a `revised` event with
 *  `restart`), or 0 when the review has never been re-sent. */
export function restartedAt(events: SessionEvent[]): number {
  return Math.max(0, ...events.filter((e) => e.from === "agent" && e.kind === "revised" && e.restart).map((e) => e.seq));
}

/** The review as it stands since Claude last re-sent it, and what came
 *  before, which the reviewer can still open as history.
 *
 *  The view is everything from the re-send on, plus every thread from
 *  before it the reviewer hasn't settled: a question about the old
 *  version is still a question. With no re-send of its own brief, the
 *  last brief stands. Mirrors `current_view` in the core crate. */
export function splitAtRestart(events: SessionEvent[]): { view: SessionEvent[]; history: SessionEvent[] } {
  const since = restartedAt(events);
  if (!since) return { view: events, history: [] };
  const kept = new Set<number>();
  for (const root of openThreads(events)) {
    if (root.seq < since) for (const e of threadOf(events, root.seq)) kept.add(e.seq);
  }
  // So is a question of Claude's that was still open at the re-send,
  // with its thread, answered since or not. A settled event only counts
  // when it withdraws the question or names a note from the reviewer,
  // as in questions.ts and the core crate.
  const bySeq = new Map(events.map((e) => [e.seq, e]));
  const counts = (e: SessionEvent) => e.withdrawn || (e.resolved_by != null && bySeq.get(e.resolved_by)?.from === "human" && bySeq.get(e.resolved_by)?.kind === "note");
  for (const q of events) {
    if (q.kind !== "question" || q.seq >= since) continue;
    const settled = [...events].reverse().find((e) => e.kind === "settled" && e.question === q.seq && e.seq > q.seq && counts(e));
    if (settled && settled.seq < since) continue;
    for (const e of threadOf(events, q.seq)) kept.add(e.seq);
  }
  if (!events.some((e) => e.seq >= since && e.kind === "brief")) {
    const brief = [...events].reverse().find((e) => e.kind === "brief");
    if (brief) kept.add(brief.seq);
  }
  const inView = (e: SessionEvent) =>
    // What Claude made to go alongside is still there to look at.
    e.seq >= since || e.kind === "item" || e.kind === "itemmark" || kept.has(e.seq) || (e.kind === "resolved" && e.thread != null && kept.has(rootOf(events, e.thread))) ||
    // An ack goes with the notes it names.
    (e.kind === "ack" && (e.of ?? []).some((n) => kept.has(n)));
  return { view: events.filter(inView), history: events.filter((e) => !inView(e)) };
}

interface Acks {
  /** Each of the reviewer's notes Claude has acknowledged, by seq: its
   *  state, and the seq of the event that set it. */
  state: Map<number, { state: AckState; at: number }>;
  /** The seq of Claude's first ack in the review, or 0 for none. */
  first: number;
  /** The last `revised` from Claude, or 0. */
  revised: number;
}

/** Whether something Claude said or made in a thread answers the note `n`
 *  before it. One made for one request doesn't answer another request in
 *  the same thread; anything else answers all that came before. */
export function answersAsk(events: SessionEvent[], by: SessionEvent, n: number): boolean {
  if (by.kind !== "item" || by.in_reply_to == null || by.in_reply_to === n) return true;
  const note = (seq: number) => events.find((e) => e.seq === seq);
  return !note(n)?.ask || !note(by.in_reply_to)?.ask;
}

/** One pass over the log, kept per events array: a render asks about
 *  every note, and walking the log for each would be quadratic. */
const ackCache = new WeakMap<SessionEvent[], Acks>();
function acks(events: SessionEvent[]): Acks {
  const hit = ackCache.get(events);
  if (hit) return hit;
  const root = new Map<number, number>();
  const notesIn = new Map<number, number[]>();
  const out: Acks = { state: new Map(), first: 0, revised: 0 };
  for (const e of events) {
    // A reply always follows what it answers, so its root is known.
    const r = e.in_reply_to != null && root.has(e.in_reply_to) && e.in_reply_to < e.seq ? root.get(e.in_reply_to)! : e.seq;
    if (e.kind === "note" || e.kind === "reply" || e.kind === "item") root.set(e.seq, r);
    if (e.from === "human" && e.kind === "note") {
      notesIn.set(r, [...(notesIn.get(r) ?? []), e.seq]);
    } else if (e.from === "agent" && e.kind === "ack" && e.state && e.state in ACK_MARK) {
      out.first ||= e.seq;
      for (const n of e.of ?? []) if (n < e.seq && notesIn.get(root.get(n) ?? -1)?.includes(n)) out.state.set(n, { state: e.state, at: e.seq });
    } else if (e.from === "agent" && (e.kind === "reply" || e.kind === "note" || e.kind === "item") && e.in_reply_to != null) {
      // Saying something in a thread, or making what was asked for in
      // it, answers every note of the reviewer's in it so far.
      for (const n of notesIn.get(r) ?? []) if (answersAsk(events, e, n)) out.state.set(n, { state: "done", at: e.seq });
    } else if (e.from === "agent" && e.kind === "revised") {
      out.revised = e.seq;
    }
  }
  ackCache.set(events, out);
  return out;
}

/** Where Claude has got to with the reviewer's note `seq`: the latest
 *  `ack` naming it, or done once Claude has said something in its thread
 *  after it, whichever came last. Null for anything that isn't the
 *  reviewer's note, and for one Claude hasn't acknowledged at all. */
export function ackOf(events: SessionEvent[], seq: number): AckState | null {
  return acks(events).state.get(seq)?.state ?? null;
}

/** Whether Claude acknowledges notes in this review at all. Only then is
 *  a note it hasn't acknowledged a sign that nobody is reading: an agent
 *  on an older skill never sends one. */
export function acksInUse(events: SessionEvent[]): boolean {
  return acks(events).first > 0;
}

/** How long a note can go unacknowledged before Threshold wonders aloud
 *  whether anything is watching the review. `threshold-log wait` looks
 *  every two seconds, so a minute is generous. */
export const UNSEEN_AFTER_MS = 60_000;

/** How to reach an agent that isn't there to answer: it answers only
 *  while its session runs, and nothing in the review can start one. */
export const ALIVE_ONLY = "Claude answers only while its session is running.";
export const BRING_BACK = "If its session has ended, resume it and tell it there's a note in Threshold.";
/** For a note gone a minute without a word: the agent's wait may have
 *  stopped while its session runs, or the session may have ended. */
const STOPPED = "If its wait stopped, ask it in its session to keep waiting on the review; if the session has ended, resume it and tell it there's a note in Threshold.";

/** The same, in a few words, for a row of a list. */
export function pendingShort(p: { text: string; state: AckState | "unseen" | null }): string {
  if (p.state === "unseen") return "not picked up yet";
  return p.state === null ? "waiting for Claude…" : p.text;
}

/** What to say under a thread that is waiting on Claude, from where
 *  Claude has got with the reviewer's latest message in it, and, when the
 *  review says, whether anyone is listening for it. */
export function pendingText(events: SessionEvent[], last: SessionEvent | undefined, now: number, presence?: Presence | null): { text: string; state: AckState | "unseen" | null } {
  const state = last ? ackOf(events, last.seq) : null;
  if (state === "working") return { text: "⋯ Claude is working on it", state };
  if (state === "seen") return { text: "👀 Claude has picked this up", state };
  if (state === "done") return { text: "✓ Claude says it has dealt with this", state };
  // Known rather than guessed: nobody is waiting on the review, so say at
  // once that the note waits, instead of after a minute.
  const unheard = last && last.from === "human" && last.kind === "note" ? unheardText(presence, now) : null;
  if (unheard) return { text: unheard.text, state: unheard.away ? "unseen" : null };
  // Someone is listening: it will see the note within seconds.
  if (presence && presence.listening > 0) return { text: "waiting for Claude…", state: null };
  if (last && looksUnwatched(events, last, now)) return { text: `Claude hasn't picked this up in over a minute. ${STOPPED}`, state: "unseen" };
  // Claude never acks here, so nothing says whether it read the note: an
  // older skill, or an agent that handed the review over and stopped.
  if (last && quietTooLong(events, last, now)) return { text: `waiting for Claude… ${ALIVE_ONLY} ${BRING_BACK}`, state: null };
  return { text: "waiting for Claude…", state: null };
}

/** Whether a note of the reviewer's could be called unwatched at all:
 *  written after Claude's first ack (one from before may have been read
 *  by an older skill that never acked), and not acknowledged since. */
function candidate(events: SessionEvent[], e: SessionEvent): boolean {
  const a = acks(events);
  return e.from === "human" && e.kind === "note" && a.first > 0 && e.seq > a.first && !a.state.has(e.seq);
}

/** Whether the reviewer's note `last` has gone unacknowledged long enough
 *  to say so, and Claude isn't busy on another note (it may simply not
 *  be waiting while it works). */
function looksUnwatched(events: SessionEvent[], last: SessionEvent, now: number): boolean {
  return candidate(events, last) && now - last.at_ms > UNSEEN_AFTER_MS && !busy(events);
}

/** Whether Claude has said it is working on a note and not finished: no
 *  reply, done, or revision since. */
function busy(events: SessionEvent[]): boolean {
  const a = acks(events);
  for (const s of a.state.values()) if (s.state === "working" && s.at > a.revised) return true;
  return false;
}

/** In a review where Claude never acks: whether the reviewer's note
 *  `last` has waited a minute, long enough to say how to reach Claude. */
function quietTooLong(events: SessionEvent[], last: SessionEvent, now: number): boolean {
  return !acksInUse(events) && last.from === "human" && last.kind === "note" && now - last.at_ms > UNSEEN_AFTER_MS;
}

/** When the next of the reviewer's notes will look unwatched, or (where
 *  Claude never acks) will have waited a minute, if one will: the moment
 *  to look again. */
export function unseenDue(events: SessionEvent[], now: number, presence?: Presence | null): number | null {
  // Who is listening is known: nothing turns with time but the wording,
  // and a change in who is listening arrives on its own.
  if (presence) return null;
  const acking = acksInUse(events);
  if (acking && busy(events)) return null;
  let due: number | null = null;
  for (const e of events) {
    // Where Claude never acks, a note it has said anything since needs no hint.
    if (acking ? !candidate(events, e) : !(e.from === "human" && e.kind === "note") || events.some((x) => x.seq > e.seq && x.from === "agent")) continue;
    const at = e.at_ms + UNSEEN_AFTER_MS + 1;
    if (at > now && (due == null || at < due)) due = at;
  }
  return due;
}

/** The mark beside one of the reviewer's messages: glyph and word. */
export const ACK_MARK: Record<AckState, { glyph: string; word: string }> = {
  seen: { glyph: "👀", word: "picked up" },
  working: { glyph: "⋯", word: "working on it" },
  done: { glyph: "✓", word: "done" },
};

/** The first of Claude's messages in a thread that the reviewer has not
 *  seen, given the last seq they had seen in it: where a thread opened
 *  for its new replies should land. Counted as the unread badge counts,
 *  so a flag that roots the thread is not a new reply, and neither is
 *  a settled question (`skipRoot`), only what was said under it since. */
export function firstUnread(thread: SessionEvent[], seen: number, skipRoot = false): number | null {
  const root = thread[0]?.seq;
  const e = thread.find((x) => x.from === "agent" && x.seq > seen && !(x.seq === root && (x.flag || skipRoot)));
  return e ? e.seq : null;
}
