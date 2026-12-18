// Asking the agent to split the change under review into smaller ones.

/** The message sent to the agent. It has to make sense to an agent with
 *  an older skill, which would otherwise deal out the diff's hunks.
 *  `note` is what the reviewer added, if anything. */
export function splitRequest(note: string): string {
  const ask =
    "**Can this be split into smaller changes?** Suggest how you'd break it up, in what order, and why. " +
    "It needn't follow the hunks or the chapters: a later change can rework an earlier one. " +
    "Give me the plan first. Once we agree on it, make the changes and send them to me to review: stacked where one builds on another, side by side where they don't.";
  const said = note.trim();
  return said ? `${ask}\n\n${said}` : ask;
}
