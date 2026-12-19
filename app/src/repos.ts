// A review that spans several repositories: what the UI says about it.
import type { Pin } from "./api";

/** One repo's part of the diff on screen, as `load_diff` sends it. */
export interface RepoView {
  name: string;
  repo: string;
  revision: string;
  /** null until the review is pinned; then every repo is. */
  pin: Pin | null;
  /** SHA-256 of this repo's own diff: what the verdict carries for it. */
  digest: string;
}

/** Whether the diff on screen is pinned, and how the facts line says so:
 *  one repo's head, or that every repo of a review across several is. */
export function pinState(pin: Pin | null, repos: RepoView[]): { pinned: boolean; label: string; title: string } {
  if (pin) return { pinned: true, label: `pinned ${pin.head.slice(0, 7)}`, title: `pinned to ${pin.base} … ${pin.head}` };
  if (repos.length && repos.every((r) => r.pin)) {
    return {
      pinned: true,
      label: `pinned in ${repos.length} repos`,
      title: repos.map((r) => `${r.name}: ${r.pin!.base.slice(0, 7)} … ${r.pin!.head.slice(0, 7)} (${r.revision})`).join("\n"),
    };
  }
  return { pinned: false, label: "", title: "" };
}

/** A revision as the footer shows it: full object ids cut to seven
 *  characters, as `pinned …` beside it already is (the full spec is on
 *  hover, so a short prefix that's ambiguous in a big repo misleads
 *  nobody), and everything else as
 *  written. The whole stack's page diffs `<40 hex>..<40 hex>`, which is
 *  82 characters of monospace and ran past the edge of the window. */
export function revisionLabel(spec: string): string {
  return spec.replace(/(?<![\w/-])([0-9a-fA-F]{40}|[0-9a-fA-F]{64})(?![\w/-])/g, (oid) => oid.slice(0, 7));
}

/** The inbox's word for where a review is: its repos, for one across several. */
export function reposLabel(repos: string[] | undefined): string {
  return repos && repos.length ? repos.join(" + ") : "";
}

/** A file's short name where space is tight: its own name, and in a
 *  review across several repos its repo too, since two repos can each
 *  have a `src/session.ts`. */
export function shortName(path: string, acrossRepos: boolean): string {
  const base = path.slice(path.lastIndexOf("/") + 1);
  if (!acrossRepos) return base;
  const repo = path.slice(0, path.indexOf("/"));
  return repo && repo !== path ? `${repo} · ${base}` : base;
}
