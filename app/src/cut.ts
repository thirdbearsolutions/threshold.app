// Cutting a review's chapters into a stack of branches: the parts of it
// that are plain logic, kept out of main.ts so they can be tested.

import type { CutBranch, CutPreview } from "./api";

/** Whether the contents list offers the cut, and what its button says
 *  when it can't be used yet. Threshold's backend checks all of this
 *  again; this only spares the reviewer a dialog that can only refuse. */
export function cutOffer(chapters: number, unbundled: number, pinned: boolean, acrossRepos = false): { show: boolean; enabled: boolean; why: string } {
  if (chapters === 0) return { show: false, enabled: false, why: "" };
  if (acrossRepos) return { show: true, enabled: false, why: "Only a review of one repository can be cut into branches; this one spans several." };
  if (!pinned) return { show: true, enabled: false, why: "Only a review pinned to two commits can be cut into branches." };
  if (unbundled > 0) return { show: true, enabled: false, why: "Some changes are in no chapter, so no branch would hold them." };
  return { show: true, enabled: true, why: "Make a branch for each chapter, each on the one before. Asks first." };
}

/** What "Copy" puts on the clipboard: one branch per line, in stack
 *  order, ready to paste to an agent or a terminal. */
export function branchList(made: CutBranch[]): string {
  return [...made].sort((a, b) => a.chapter - b.chapter).map((b) => b.name).join("\n");
}

/** What the "Made N branches" line says about the commit messages. It
 *  mentions a "Not cut cleanly" section only when some commit has one. */
export function madeNote(p: Pick<CutPreview, "problems">): string {
  return p.problems.length
    ? "Each commit message names its chapter, and any with something not cut cleanly says what."
    : "Each commit message names its chapter.";
}

/** `s` as one word for a POSIX shell, for a command the reviewer copies. */
export function shellWord(s: string): string {
  return /^[A-Za-z0-9/._+:@-]+$/.test(s) ? s : `'${s.replace(/'/g, `'\\''`)}'`;
}
