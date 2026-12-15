// Commits and pull requests cited in what someone wrote in a review.
//
// An agent backs a claim with "0784f2b20 (#294) added that call". Each
// such citation becomes a link with a preview, but only once it is known
// to be real: a hash git finds in the review's repo, a `#294` in a repo
// that is on GitHub. Finding the candidates is this file's job, and is
// free of the DOM so it is tested on its own.

export interface Cite {
  kind: "commit" | "issue";
  /** Where it sits in the text: [start, end). */
  start: number;
  end: number;
  /** The hash as written, lower-cased, or the issue number. */
  value: string;
}

/** A commit a message names, as the Mac side found it. */
export interface CommitCite {
  oid: string;
  title: string;
  author: string;
  date: string;
  repo: string | null;
  /** 2 or more for a merge, which is shown against its first parent. */
  parents: number;
}

/** A pull request or issue on GitHub. */
export interface IssueCite {
  number: number;
  title: string;
  author: string;
  date: string;
  kind: "pull" | "issue";
  state: string;
  url: string;
}

export interface GithubRepo {
  owner: string;
  name: string;
}

// 7 to 40 hex digits standing alone: not inside a longer word, a path or
// a URL, so `a1b2c3d4e5.png`, `v1.2.3` and `/blob/0784f2b/` are left be.
// Both ends of a range (`25c28d1..fa2fcc9`) count.
const HASH = /(?<![\w/:#@-]|(?<!\.)\.)[0-9a-fA-F]{7,40}(?![\w/@-]|\.\w)/g;
// `#294` standing alone, or as `PR#294`. Not `&#294;`, not a URL's
// `#fragment`, not `abc#294`, not a colour like `#c0ffee`, and not `#0`.
const ISSUE = /(?:(?<![\w&/#])|(?<=(?<!\w)PR))#([1-9]\d{0,6})(?![\w-])/g;

/** Whether `s` is only hex digits that could be a commit id. A word
 *  of hex letters alone is a word (`defaced`, `acceded`), not a hash. A
 *  run of digits can be either, so git decides. */
export function hashLike(s: string): boolean {
  return /^[0-9a-f]{7,40}$/i.test(s) && /\d/.test(s);
}

/** The candidate citations in `text`, in order. */
export function findCites(text: string): Cite[] {
  const out: Cite[] = [];
  for (const m of text.matchAll(HASH)) {
    if (!hashLike(m[0])) continue;
    out.push({ kind: "commit", start: m.index!, end: m.index! + m[0].length, value: m[0].toLowerCase() });
  }
  for (const m of text.matchAll(ISSUE)) {
    out.push({ kind: "issue", start: m.index!, end: m.index! + m[0].length, value: m[1] });
  }
  return out.sort((a, b) => a.start - b.start);
}

/** The whole of `text` as one citation, for inline code that is nothing
 *  else: `` `0784f2b` `` or `` `#294` ``. */
export function wholeCite(text: string): Cite | null {
  const t = text.trim();
  if (hashLike(t)) return { kind: "commit", start: 0, end: text.length, value: t.toLowerCase() };
  const m = /^(?:PR)?#([1-9]\d{0,6})$/.exec(t);
  return m ? { kind: "issue", start: 0, end: text.length, value: m[1] } : null;
}

/** The web address of `#number` in `repo`. GitHub sends an issue's
 *  address on to the pull request when that is what it is. */
export function issueUrl(repo: GithubRepo, number: string | number): string {
  return `https://github.com/${encodeURIComponent(repo.owner)}/${encodeURIComponent(repo.name)}/issues/${number}`;
}

/** A date from git or GitHub as the card shows it: `18 May 2023`. The
 *  day is the one written in the date itself, as `git log` shows it,
 *  not the day it was in another time zone. */
export function citeDate(iso: string): string {
  const day = /^(\d{4}-\d{2}-\d{2})/.exec(iso);
  const d = new Date(day ? `${day[1]}T12:00:00Z` : iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
}

// --- Files and definitions ---------------------------------------------

/** A file path, with the line it points at if one is given. */
export interface PathRef {
  start: number;
  end: number;
  path: string;
  line: number | null;
}

/** Where a name is defined, as the Mac side found it. */
export interface CodePlace {
  file: string;
  line: number;
}

// A path: segments of name characters joined by `/`, ending in a name
// with an extension, then perhaps `:172` (or `:172-180`, `#L172`). Not
// part of a URL, a longer path or a word.
const PATH = /(?<![\p{L}\p{N}_./:@#~\\-])((?:\.?[\p{L}\p{N}_-][\p{L}\p{N}_.-]*\/|\.\/)*\.?[\p{L}\p{N}_-][\p{L}\p{N}_.-]*\.[A-Za-z]\w{0,9})(?:(?::|#L)(\d{1,7})(?:[-–]L?\d{1,7})?)?(?![\p{L}\p{N}_/]|\.\w)/gu;

/** The file paths in running text. Without backticks a path must have a
 *  folder or an extension of two letters or more, so `e.g.` is words. */
export function findPaths(text: string): PathRef[] {
  const out: PathRef[] = [];
  for (const m of text.matchAll(PATH)) {
    const path = m[1];
    if (!path.includes("/") && !/\.[A-Za-z]\w+$/.test(path)) continue;
    out.push({ start: m.index!, end: m.index! + m[0].length, path: path.replace(/^(\.\/)+/, ""), line: m[2] ? Number(m[2]) : null });
  }
  return out;
}

/** What inline code that is nothing else points at: a path (with its
 *  line), or one identifier that may have a definition. A fragment of
 *  code, `exclude = ("x",)` or `only=`, is neither. */
export function codeRef(text: string): { kind: "path"; path: string; line: number | null } | { kind: "name"; name: string } | null {
  const t = text.trim();
  // A call, `render()`, names the same function as `render`.
  const name = /^([A-Za-z_][A-Za-z0-9_]{1,79})(?:\(\))?$/.exec(t);
  if (name) return { kind: "name", name: name[1] };
  const m = /^(?:\.\/)?((?:\.?[\p{L}\p{N}_-][\p{L}\p{N}_.-]*\/)*\.?[\p{L}\p{N}_-][\p{L}\p{N}_.-]*\.[A-Za-z]\w{0,9})(?:(?::|#L)(\d{1,7})(?:[-–]L?\d{1,7}|:\d{1,4})?)?$/u.exec(t);
  return m ? { kind: "path", path: m[1], line: m[2] ? Number(m[2]) : null } : null;
}

/** The lines a preview shows: a few around `line`, or the top of the
 *  file without one. 1-based, inclusive. */
export function excerptRange(total: number, line: number | null, def = false): [number, number] {
  if (total <= 0) return [1, 0];
  if (line === null) return [1, Math.min(total, 8)];
  const at = Math.min(Math.max(1, line), total);
  // A definition reads downward from its first line; a cited line is
  // shown with what's around it.
  const first = def ? at : Math.max(1, at - 3);
  return [first, Math.min(total, first + 7)];
}
