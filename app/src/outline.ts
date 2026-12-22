// The shape of a page below the chapter: which files it walks through, and
// the hunks of each.
//
// A chapter lists hunks in the order the agent wants them read, and that
// order crosses files. The outline follows it rather than re-sorting: a
// run is a stretch of consecutive hunks from one file, and a file the
// chapter returns to later is a second run. The navigator and the page
// are then the same sequence, so a row always points at the place that
// sits in that position on the page.
//
// Free of the DOM so it is tested on its own.

import type { DiffFile, Hunk, HunkRef, LineKind } from "./api";

export interface HunkEntry {
  /** Index of the hunk within its file. */
  index: number;
  /** Addresses the hunk on the page: `path#index`. */
  key: string;
  /** Where it is, e.g. "L120–148", or "was L40–52" when it only removes. */
  lines: string;
  /** git's section heading after the `@@`, e.g. "fn render()". */
  context: string;
  added: number;
  removed: number;
  /** Only the changes at these new-file lines: part of a hunk a chapter
   *  split off (see [`hunkRows`]). */
  slice?: [number, number];
}

export interface FileRun {
  path: string;
  file: DiffFile;
  hunks: HunkEntry[];
  added: number;
  removed: number;
}

export function pathOf(file: DiffFile): string {
  return file.new_path ?? file.old_path ?? "";
}

export function hunkKey(path: string, index: number): string {
  return `${path}#${index}`;
}

function range(start: number, count: number): string {
  return count <= 1 ? `L${start}` : `L${start}–${start + count - 1}`;
}

/** A hunk's place in its file and its section heading. */
export function describeHunk(header: string): { lines: string; context: string } {
  // A binary file's one hunk is git's "Binary files … differ" line.
  if (header.startsWith("Binary files ")) return { lines: "binary", context: "" };
  const m = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@ ?(.*)$/.exec(header);
  if (!m) return { lines: "", context: header };
  // git omits a count of one.
  const count = (c: string | undefined) => (c == null ? 1 : Number(c));
  const context = m[5].trim();
  if (count(m[4]) > 0) return { lines: range(Number(m[3]), count(m[4])), context };
  // Nothing left on the new side, so say where it was.
  return { lines: `was ${range(Number(m[1]), count(m[2]))}`, context };
}

/** One line of a hunk as a page draws it. `n` is its new-file line
 *  number (null when removed); `at` is where it sits: `n`, or for a
 *  removed line the new-file line just below it. */
export interface HunkRow { kind: LineKind; content: string; n: number | null; at: number }

/** The new-file line a hunk's first line is at. git's `+N,0` (nothing
 *  left on the new side) names the line above the removal, so the
 *  removed lines sit at N + 1. Matches the core's `first_line`. */
export function firstLine(header: string): number {
  const m = /\+(\d+)(?:,(\d+))?/.exec(header);
  if (!m) return 1;
  return Number(m[1]) + (m[2] === "0" ? 1 : 0);
}

/** Unchanged lines shown around a slice, as git shows around a hunk. */
const SLICE_CONTEXT = 3;

/** The rows of a hunk a page shows, and how many of its lines are left
 *  out above and below. Without a slice, all of it. With one, its changes
 *  at new-file lines [first, last], everything between them, and up to
 *  three unchanged lines either side, stopping at a change the slice
 *  doesn't take: that one belongs to another chapter. Matches where the
 *  core places a removed line, so the page shows what coverage counts. */
export function hunkRows(hunk: Hunk, slice?: [number, number]): { rows: HunkRow[]; above: number; below: number } {
  let n = firstLine(hunk.header);
  const all: HunkRow[] = hunk.lines.map((l) => {
    const row = { kind: l.kind, content: l.content, n: l.kind === "removed" ? null : n, at: n };
    if (l.kind !== "removed") n++;
    return row;
  });
  if (!slice) return { rows: all, above: 0, below: 0 };
  const [a, b] = slice;
  const taken = (r: HunkRow) => r.kind !== "context" && a <= r.at && r.at <= b;
  let first = all.findIndex(taken);
  if (first < 0) return { rows: [], above: all.length, below: 0 };
  let last = all.length - 1;
  while (!taken(all[last])) last--;
  for (let k = 0; k < SLICE_CONTEXT && first > 0 && all[first - 1].kind === "context"; k++) first--;
  for (let k = 0; k < SLICE_CONTEXT && last < all.length - 1 && all[last + 1].kind === "context"; k++) last++;
  return { rows: all.slice(first, last + 1), above: first, below: all.length - 1 - last };
}

export function entryOf(file: DiffFile, index: number, slice?: [number, number]): HunkEntry {
  const hunk = file.hunks[index];
  let added = 0;
  let removed = 0;
  const { rows } = hunkRows(hunk, slice);
  for (const l of rows) {
    if (l.kind === "added") added++;
    else if (l.kind === "removed") removed++;
  }
  const key = hunkKey(pathOf(file), index) + (slice ? `@${slice[0]}-${slice[1]}` : "");
  const where = describeHunk(hunk.header);
  if (!slice) return { index, key, ...where, added, removed };
  const ats = rows.filter((r) => r.kind !== "context").map((r) => r.at);
  const lo = Math.min(...ats);
  const hi = Math.max(...ats);
  return { index, key, lines: lo === hi ? `L${lo}` : `L${lo}–${hi}`, context: where.context, added, removed, slice };
}

function run(file: DiffFile, hunks: HunkEntry[]): FileRun {
  return {
    path: pathOf(file),
    file,
    hunks,
    added: hunks.reduce((n, x) => n + x.added, 0),
    removed: hunks.reduce((n, x) => n + x.removed, 0),
  };
}

/** A chapter's hunks as runs of one file each, in the chapter's order.
 *  A reference to a hunk not in the diff, or a slice with no change of
 *  its hunk in it, is left out, as the page does. */
export function runsOf(refs: HunkRef[], files: DiffFile[]): FileRun[] {
  const out: FileRun[] = [];
  for (const ref of refs) {
    const file = files.find((f) => pathOf(f) === ref.file);
    const i = file ? file.hunks.findIndex((hk) => hk.header === ref.header) : -1;
    if (!file || i < 0) continue;
    if (ref.lines && hunkRows(file.hunks[i], ref.lines).rows.length === 0) continue;
    const entry = entryOf(file, i, ref.lines);
    const last = out[out.length - 1];
    if (last && last.file === file) {
      last.hunks.push(entry);
      last.added += entry.added;
      last.removed += entry.removed;
    } else {
      out.push(run(file, [entry]));
    }
  }
  return out;
}

/** A whole file as one run: the Files view's page. */
export function fileRun(file: DiffFile): FileRun {
  return run(file, file.hunks.map((_, i) => entryOf(file, i)));
}

/** Whether a file is shown as its name and counts alone: a generated one,
 *  unless the reader opened it (`choice`, which wins either way) or
 *  something was said on a line of it, which folding would hide. */
export function isFolded(file: DiffFile, choice: boolean | undefined, noted: boolean): boolean {
  return !!file.generated && !(choice ?? noted);
}

/** How much a list of hunk references covers, in words: "3 hunks",
 *  "1 part of a hunk", "1 hunk, 2 parts". For the section of what no chapter
 *  claims, which after a split can hold parts of a hunk. */
export function countRefs(refs: HunkRef[]): string {
  const parts = refs.filter((r) => r.lines).length;
  const whole = refs.length - parts;
  const say = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
  if (!parts) return say(whole, "hunk", "hunks");
  if (!whole) return say(parts, "part of a hunk", "parts of hunks");
  return `${say(whole, "hunk", "hunks")}, ${say(parts, "part", "parts")}`;
}
