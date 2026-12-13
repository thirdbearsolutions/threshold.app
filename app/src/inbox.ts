// Arranging the review list: which reviews, in what sections.
//
// Three independent choices, each narrowing or regrouping the same list
// rather than hiding anything silently:
//
//   - the view: the inbox, or what has been archived;
//   - a project filter: one repository, or all of them;
//   - the grouping: by date (waiting, then decided, newest first — the
//     default), or by project, each project ordered by its most recent
//     activity so the one being worked on is at the top.
//
// Free of the DOM so it is tested on its own.

import type { ReviewSummary } from "./api";

export type InboxView = "inbox" | "archived";
export type Grouping = "date" | "project";

export interface Section {
  /** Stable key for the section, e.g. the repo path. */
  key: string;
  title: string;
  /** A second line of the title, to tell two same-named projects apart. */
  detail?: string;
  reviews: ReviewSummary[];
}

/** What a review with no repo on its brief is filed under. */
export const NO_PROJECT = "";

/** A review across several repos is filed under all of them together. */
export function projectOf(r: ReviewSummary): string {
  return r.repo ?? (r.repos?.length ? r.repos.join(" + ") : NO_PROJECT);
}

/** A project's short name: the repo directory's own name. */
export function projectName(repo: string): string {
  if (repo === NO_PROJECT) return "No project";
  const parts = repo.split("/").filter(Boolean);
  return parts[parts.length - 1] ?? repo;
}

/** Newest activity first; ties broken by path so the order is stable. */
function newestFirst(a: ReviewSummary, b: ReviewSummary): number {
  return b.last_at_ms - a.last_at_ms || a.path.localeCompare(b.path);
}

function latest(reviews: ReviewSummary[]): number {
  return Math.max(...reviews.map((r) => r.last_at_ms));
}

/** Waiting before decided, then newest first. */
function waitingFirst(a: ReviewSummary, b: ReviewSummary): number {
  return Number(a.decided) - Number(b.decided) || newestFirst(a, b);
}

/** The projects in a view, with how many reviews each has there, by name. */
export function projectsIn(reviews: ReviewSummary[], view: InboxView): { repo: string; name: string; count: number }[] {
  const counts = new Map<string, number>();
  // A stack is one entry in the inbox, so it counts once there.
  const inView = reviews.filter((r) => r.archived === (view === "archived"));
  for (const r of view === "inbox" ? collapseStacks(inView) : inView) {
    if (r.archived !== (view === "archived")) continue;
    counts.set(projectOf(r), (counts.get(projectOf(r)) ?? 0) + 1);
  }
  return [...counts]
    .map(([repo, count]) => ({ repo, name: projectName(repo), count }))
    .sort((a, b) => a.name.localeCompare(b.name) || a.repo.localeCompare(b.repo));
}

export function arrange(reviews: ReviewSummary[], view: InboxView, grouping: Grouping, project: string | null): Section[] {
  // In the inbox each stack is one entry, standing for its layers there.
  // Archived reviews stay one by one: that list is for tidying, and a
  // layer is archived, unarchived and deleted on its own.
  const matching = reviews.filter((r) => r.archived === (view === "archived") && (project == null || projectOf(r) === project));
  const shown = view === "inbox" ? collapseStacks(matching) : matching;

  if (grouping === "project") {
    const byRepo = new Map<string, ReviewSummary[]>();
    for (const r of shown) {
      const list = byRepo.get(projectOf(r)) ?? [];
      list.push(r);
      byRepo.set(projectOf(r), list);
    }
    // Two repos with the same directory name are told apart by their path.
    const nameCounts = new Map<string, number>();
    for (const repo of byRepo.keys()) nameCounts.set(projectName(repo), (nameCounts.get(projectName(repo)) ?? 0) + 1);
    return [...byRepo]
      .map(([repo, list]) => ({
        key: repo,
        title: projectName(repo),
        detail: (nameCounts.get(projectName(repo)) ?? 0) > 1 ? repo : undefined,
        reviews: list.sort(waitingFirst),
      }))
      // By the project's newest activity, not its first listed review: a
      // waiting review listed first can be older than a decision just made.
      .sort((a, b) => latest(b.reviews) - latest(a.reviews) || a.key.localeCompare(b.key));
  }

  if (view === "archived") {
    return shown.length ? [{ key: "archived", title: `Archived · ${shown.length}`, reviews: [...shown].sort(newestFirst) }] : [];
  }
  const waiting = shown.filter((r) => !r.decided).sort(newestFirst);
  const decided = shown.filter((r) => r.decided).sort(newestFirst);
  const out: Section[] = [];
  if (waiting.length) out.push({ key: "waiting", title: `Waiting · ${waiting.length}`, reviews: waiting });
  if (decided.length) out.push({ key: "decided", title: "Decided", reviews: decided });
  return out;
}

// ---- Stacks ---------------------------------------------------------
//
// An agent sending a stack of PRs (each built on the one below) writes one
// review per layer, and each layer's brief names the same `stack` and its
// own `layer`, from 1 at the bottom. Every layer is still a whole review,
// with its own pin, narrative, flags, threads and verdict. What is here is
// what only exists across layers: which reviews make one stack, the one
// entry that stands for it in the list, and what one layer says about
// another (a rejected layer beneath, a layer that no longer sits on the
// one below).

/** One stack is one name in one repo: the same name in two repos is two. */
function stackKey(r: ReviewSummary): string | null {
  return r.stack && r.layer ? `${r.repo ?? ""}\u0000${r.stack}` : null;
}

/** Bottom first; two layers given one number still come out in one order. */
function byLayer(a: ReviewSummary, b: ReviewSummary): number {
  // By bytes, as the core and threshold-log order them, so all three pair
  // the same layers when two share a number.
  return (a.layer ?? 0) - (b.layer ?? 0) || (a.path < b.path ? -1 : a.path > b.path ? 1 : 0);
}

/** The layers of the stack `path` is in, bottom first, or [] when it is a
 *  review on its own. */
export function layersOf(reviews: ReviewSummary[], path: string | null): ReviewSummary[] {
  const me = reviews.find((r) => r.path === path);
  const key = me && stackKey(me);
  if (!key) return [];
  return reviews.filter((r) => stackKey(r) === key).sort(byLayer);
}

/** "Layer 2 · Frontend". */
export function layerLabel(r: ReviewSummary): string {
  return r.layer ? `Layer ${r.layer} · ${r.title}` : r.title;
}

/** The lowest rejected layer under `path`: what the layer on screen is
 *  built on and the reviewer has already turned down. */
export function rejectedBelow(layers: ReviewSummary[], path: string): ReviewSummary | null {
  const i = layers.findIndex((r) => r.path === path);
  return layers.slice(0, Math.max(0, i)).find((r) => r.verdict === "rejected") ?? null;
}

/** Where a layer no longer sits on the one below it: its pinned base is
 *  not the lower layer's pinned head. That is a lower layer changed and
 *  not merged up, so the upper one is being read against old code.
 *  Layers not yet pinned say nothing either way. */
export function apart(layers: ReviewSummary[]): { below: ReviewSummary; above: ReviewSummary }[] {
  const out: { below: ReviewSummary; above: ReviewSummary }[] = [];
  for (let i = 1; i < layers.length; i++) {
    const below = layers[i - 1];
    const above = layers[i];
    if (below.pin && above.pin && above.pin.base !== below.pin.head) out.push({ below, above });
  }
  return out;
}

/** Layer numbers given to more than one review, or missing between 1 and
 *  the top: a stack the agent numbered wrong reads in the wrong order. */
export function numberingProblems(layers: ReviewSummary[]): string[] {
  const out: string[] = [];
  const seen = new Map<number, number>();
  for (const r of layers) if (r.layer) seen.set(r.layer, (seen.get(r.layer) ?? 0) + 1);
  for (const [n, c] of [...seen].sort((a, b) => a[0] - b[0])) if (c > 1) out.push(`${c} reviews say they are layer ${n}`);
  const top = Math.max(0, ...seen.keys());
  const missing = Array.from({ length: top }, (_, i) => i + 1).filter((n) => !seen.has(n));
  const list = missing.length > 1 ? `${missing.slice(0, -1).join(", ")} or ${missing[missing.length - 1]}` : `${missing[0]}`;
  if (missing.length) out.push(`no layer ${list} has arrived`);
  return out;
}

/** The layer a stack opens on: the lowest still waiting for a verdict,
 *  since each layer is read on top of the ones below; the bottom one once
 *  every layer is decided. */
export function firstToRead(layers: ReviewSummary[]): ReviewSummary {
  return layers.find((r) => !r.decided) ?? layers[0];
}

/** The inbox's list with each stack's layers folded into one entry that
 *  stands for the stack: titled with the stack's name, waiting while any
 *  layer is, as recent as its newest layer, and opening on the layer to
 *  read next. Its layers ride along in `layers`. */
export function collapseStacks(reviews: ReviewSummary[]): ReviewSummary[] {
  const groups = new Map<string, ReviewSummary[]>();
  const out: ReviewSummary[] = [];
  for (const r of reviews) {
    const key = stackKey(r);
    if (!key) {
      out.push(r);
      continue;
    }
    const g = groups.get(key);
    if (g) g.push(r);
    else {
      const layers = [r];
      groups.set(key, layers);
      // Holds the stack's place; filled in below, once every layer is in.
      out.push({ ...r, layers });
    }
  }
  return out.map((entry) => {
    if (!entry.layers) return entry;
    const layers = [...entry.layers].sort(byLayer);
    const open = firstToRead(layers);
    return {
      ...open,
      title: open.stack ?? open.title,
      decided: layers.every((r) => r.decided),
      verdict: null,
      last_at_ms: Math.max(...layers.map((r) => r.last_at_ms)),
      events: layers.reduce((n, r) => n + r.events, 0),
      spoken: layers.reduce((n, r) => n + r.spoken, 0),
      archived: layers.every((r) => r.archived),
      layers,
    };
  });
}
