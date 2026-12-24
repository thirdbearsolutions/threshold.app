// Who is listening to a review: while an agent's `threshold-log wait`
// runs, it keeps a file beside the review's log, and says when and why it
// stopped. Threshold reads those (see the core's watchers module) and
// says, in words, whether anything will see a note written now.

import type { Presence } from "./api";

/** How long ago, in a few words. */
export function sinceText(ms: number, now: number): string {
  const s = Math.max(0, Math.round((now - ms) / 1000));
  if (s < 60) return "just now";
  const m = Math.round(s / 60);
  if (m < 60) return `${m} min ago`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h} h ago`;
  const d = Math.round(h / 24);
  return `${d} day${d === 1 ? "" : "s"} ago`;
}

export type PresenceState = "listening" | "busy" | "away";

/** How long an agent that went to work on what it read still counts as
 *  busy rather than gone: past this, its session has more likely ended. */
export const BUSY_FOR_MS = 15 * 60_000;

/** Who to call it: the name its wait gave, Claude for Claude Code or none. */
function who(p: Presence): string {
  const names = p.agents.filter((a) => a && a !== "Claude Code");
  return names.length === 1 && p.agents.length === 1 ? names[0] : "Claude";
}

/** The line a review shows about who is listening, or null when no agent
 *  has ever said (an older skill, or no agent at all). */
export function presenceLine(p: Presence | null | undefined, now: number): { text: string; state: PresenceState; title: string } | null {
  if (!p) return null;
  const name = who(p);
  if (p.listening > 0) {
    return {
      text: p.listening === 1 ? `${name} is listening` : `${p.listening} agents listening`,
      state: "listening",
      title: "An agent is waiting on this review now: a note gets to it within seconds.",
    };
  }
  const when = p.left_at_ms ? ` ${sinceText(p.left_at_ms, now)}` : "";
  if ((p.left_because === "read" || p.left_because === "elsewhere") && (!p.left_at_ms || now - p.left_at_ms < BUSY_FOR_MS)) {
    return {
      text: `${name} stopped listening${when} to work on ${p.left_because === "read" ? "what you sent" : "another part"}`,
      state: "busy",
      title: "It reads anything new when it next looks at the review: before it writes here, or when it waits again.",
    };
  }
  return {
    text: `${name} stopped listening${when}`,
    state: "away",
    title: "Nothing is waiting on this review. A note stays here until its session is resumed and told there's a note in Threshold.",
  };
}

/** For a note of the reviewer's that the agent hasn't picked up, when the
 *  review says who is listening: what will happen to it, in a few words
 *  (the line above the message box says the rest). Null when presence
 *  says nothing, or someone is listening and will see it. */
export function unheardText(p: Presence | null | undefined, now: number): { text: string; away: boolean } | null {
  const line = presenceLine(p, now);
  if (!line || line.state === "listening") return null;
  if (line.state === "busy") return { text: "Seen when Claude next checks the review.", away: false };
  return { text: "Nobody is listening: this waits until Claude's session is resumed and told there's a note.", away: true };
}
