// Which messages make up a conversation. Shared by the phone and its
// tests; the desktop and the server group threads the same way.

import type { SessionEvent } from "./api";

/** Every message in the thread rooted at `root`, root first.
 *
 *  The whole chain, not only direct answers to the root: Claude often
 *  answers the reviewer's latest message rather than the first one, and a
 *  reply to a reply is still in the conversation. Events are append-only
 *  and a reply follows what it answers, so one forward pass closes it. */
export function threadOf(events: SessionEvent[], root: number): SessionEvent[] {
  const ids = new Set<number>([root]);
  for (const e of events) {
    if ((e.kind === "note" || e.kind === "reply") && e.in_reply_to != null && ids.has(e.in_reply_to)) ids.add(e.seq);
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
