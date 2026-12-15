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
const HASH = /(?<![\w./:#@-])[0-9a-fA-F]{7,40}(?![\w/@-]|\.\w)/g;
// `#294` standing alone. Not `&#294;`, not a URL's `#fragment`, not
// `PR#294`'s cousin `abc#294`, and not a colour like `#c0ffee`.
const ISSUE = /(?<![\w&/#])#(\d{1,7})(?![\w-])/g;

/** Whether `s` is only hex digits that could be a commit id. A run of
 *  digits alone is a number, not a hash (`2023051`), and a word of hex
 *  letters alone is a word (`defaced`, `acceded`). */
export function hashLike(s: string): boolean {
  return /^[0-9a-f]{7,40}$/i.test(s) && /[a-f]/i.test(s) && /\d/.test(s);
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
  const m = /^#(\d{1,7})$/.exec(t);
  return m ? { kind: "issue", start: 0, end: text.length, value: m[1] } : null;
}

/** The web address of `#number` in `repo`. GitHub sends an issue's
 *  address on to the pull request when that is what it is. */
export function issueUrl(repo: GithubRepo, number: string | number): string {
  return `https://github.com/${encodeURIComponent(repo.owner)}/${encodeURIComponent(repo.name)}/issues/${number}`;
}

/** A date from git or GitHub as the card shows it: `18 May 2023`. */
export function citeDate(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
}
