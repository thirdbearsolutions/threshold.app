// Which of Threshold's findings still stand. Shared by the desktop and
// the phone; the core's `diagnose` keys its de-duplication the same way.

import type { SessionEvent } from "./api";

/** Whether a diagnostic is about something the agent has since replaced.
 *
 *  A later `revised` replaces the code, so every finding before it is
 *  about commits nobody is reviewing any more. A later `bundle` replaces
 *  the narrative, so a `bundle_*` finding before it is about a bundle
 *  nobody is reading, as a later `group` replaces its shape. Either way Threshold checks the replacement, and
 *  writes a new finding if the problem is still there: a retired one is
 *  history, and showing it as current tells the reviewer a fixed bundle
 *  is still broken. */
export function isRetired(events: SessionEvent[], d: SessionEvent): boolean {
  // About notes, not code: only an answer retires it, never a revision.
  if (d.code === "note_skipped") return skippedNotesAnswered(events, d);
  const bundleFinding = (d.code ?? "").startsWith("bundle_");
  return events.some(
    (e) => e.seq > d.seq && e.from === "agent" && (e.kind === "revised" || (bundleFinding && e.kind === "bundle") || (d.code === "group_broken" && e.kind === "group")),
  );
}

/** The diagnostics that still stand, in log order. */
export function currentDiagnostics(events: SessionEvent[]): SessionEvent[] {
  return events.filter((e) => e.kind === "diagnostic" && !isRetired(events, e));
}

/** Whether every note a `note_skipped` finding names has since been
 *  answered in its thread. The finding lists them as `seq N: …`; once
 *  the agent has replied to each, the finding is history. */
function skippedNotesAnswered(events: SessionEvent[], d: SessionEvent): boolean {
  const seqs = (d.detail ?? []).map((line) => /^seq (\d+):/.exec(line)?.[1]).filter((x): x is string => !!x).map(Number);
  if (!seqs.length) return false;
  const parent = new Map(events.map((e) => [e.seq, e.in_reply_to ?? null]));
  const rootOf = (seq: number) => {
    let s = seq;
    for (let p = parent.get(s); p != null && p < s; p = parent.get(s)) s = p;
    return s;
  };
  return seqs.every((n) => {
    const root = rootOf(n);
    return events.some(
      (e) =>
        e.from === "agent" && e.seq > n &&
        ((e.in_reply_to != null && rootOf(e.in_reply_to) === root) || (e.kind === "ack" && e.state === "done" && (e.of ?? []).includes(n))),
    );
  });
}
