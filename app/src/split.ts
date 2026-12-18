// Asking the agent to split the change under review into steps.

/** The message sent to the agent. It says what a split is in full,
 *  because an agent with an older skill has only this to go on, and
 *  would otherwise deal out the diff's hunks. `note` is what the
 *  reviewer added, if anything. */
export function splitRequest(note: string): string {
  const ask =
    "**Can this be split into steps?** Propose a sequence of steps, each deployable by itself, the last one ending at exactly this change. " +
    "Don't sort the hunks or chapters into piles: a step can need code that isn't in this diff, and a later step can rewrite what an earlier one added. " +
    "Reply with the plan first, and make no branches until we agree on it.";
  const said = note.trim();
  return said ? `${ask}\n\n${said}` : ask;
}
