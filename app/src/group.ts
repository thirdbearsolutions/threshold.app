// Several reviews read as one change: the model behind the outline, the
// group's own page and what one part's verdict means for another.
//
// They come two ways. A group has a log of its own, whose shape the
// backend has resolved (threshold-core's group.rs): stacks, read in order,
// and bundles, in any order, one inside another. The older way is a stack
// of layers, each brief naming the same stack; it has no log of its own.
// Both become the same model here, so the screen has one way to show them.
//
// Free of the DOM so it is tested on its own.

import type { GroupNode, ReviewSummary } from "./api";
import { layersOf } from "./inbox.ts";

export interface Node {
  /** Its place: "" for the whole, "1.0" for the first part of the second. */
  id: string;
  kind: "review" | "stack" | "bundle";
  title: string;
  summary: string;
  /** For a review, and only for one. */
  review?: ReviewSummary;
  /** What has to happen before it lands, in the agent's words. */
  waitFor: string | null;
  /** Paths of reviews it was linked to beyond what nesting says. */
  needs: string[];
  parts: Node[];
}

export interface Group {
  title: string;
  /** The group's own log, or null for a stack of layers. */
  own: ReviewSummary | null;
  root: Node;
  /** Every review, in reading order. */
  parts: ReviewSummary[];
  /** By path, the paths of everything a part builds on, in order. */
  on: Map<string, string[]>;
  /** What is wrong with the shape as the agent sent it. */
  problems: string[];
  splitFrom: ReviewSummary | null;
}

const beside = (path: string, name: string) => path.slice(0, path.lastIndexOf("/") + 1) + name;

/** The group `path` is in, or is the log of. Null for a review on its own. */
export function groupFor(reviews: ReviewSummary[], path: string | null): Group | null {
  const me = reviews.find((r) => r.path === path);
  if (!me) return null;
  const own = me.group ? me : me.in_group ? reviews.find((r) => r.path === me.in_group) : undefined;
  if (own?.group) {
    const g = own.group;
    const at = (name: string) => beside(own.path, name);
    const node = (n: GroupNode, id: string): Node | null => {
      const review = n.review ? reviews.find((r) => r.path === at(n.review!)) : undefined;
      // Deleted a moment ago; the next list won't name it.
      if (n.review && !review) return null;
      const parts = n.parts.map((c, i) => node(c, id ? `${id}.${i}` : String(i))).filter((c) => c != null);
      const first = leaves({ parts } as Node)[0];
      return {
        id,
        kind: n.kind,
        title: review?.title ?? (id ? n.title ?? (first ? `From “${first.title}”` : "") : own.title),
        summary: n.summary ?? "",
        review,
        waitFor: n.wait_for || null,
        needs: n.needs.map(at),
        parts,
      };
    };
    const root = node(g.root, "");
    if (!root) return null;
    const parts = leaves(root);
    return {
      title: own.title,
      own,
      root,
      parts,
      on: new Map(parts.map((r) => [r.path, (g.builds_on[r.path.slice(r.path.lastIndexOf("/") + 1)] ?? []).map(at)])),
      problems: g.problems,
      splitFrom: g.split_from ? reviews.find((r) => r.path === at(g.split_from!)) ?? null : null,
    };
  }
  const layers = layersOf(reviews, path);
  if (!layers.length) return null;
  const title = layers[0].stack ?? "Stack";
  return {
    title,
    own: null,
    root: { id: "", kind: "stack", title, summary: "", waitFor: null, needs: [], parts: layers.map((r, i) => ({ id: String(i), kind: "review", title: r.title, summary: "", review: r, waitFor: null, needs: [], parts: [] })) },
    parts: layers,
    on: new Map(layers.map((r, i) => [r.path, layers.slice(0, i).map((l) => l.path)])),
    problems: [],
    splitFrom: null,
  };
}

/** The reviews in a node, in order. */
export function leaves(n: Node): ReviewSummary[] {
  return n.review ? [n.review] : n.parts.flatMap(leaves);
}

/** The way down to the first node that passes: the whole, each stack and
 *  bundle on the way, then it. Empty when none does. */
export function pathTo(n: Node, want: (n: Node) => boolean): Node[] {
  if (want(n)) return [n];
  for (const c of n.parts) {
    const p = pathTo(c, want);
    if (p.length) return [n, ...p];
  }
  return [];
}

/** Parts by name: one or two are named, more are counted. */
export function names(rs: ReviewSummary[]): string {
  return rs.length > 2 ? `${rs.length} parts` : rs.map((r) => `“${r.title}”`).join(" and ");
}

export interface PartState {
  kind: "waiting" | "held" | "rejected" | "approved" | "ready";
  /** Under its title; empty while it only waits to be read. */
  text: string;
}

/** Where a part stands, given the verdicts on what it builds on. */
export function partState(g: Group, r: ReviewSummary): PartState {
  if (r.verdict === "rejected") return { kind: "rejected", text: "Rejected" };
  const on = partsOn(g, r);
  const turned = on.filter((x) => x.verdict === "rejected");
  if (turned.length) return { kind: "held", text: `${r.verdict === "approved" ? "Approved, but held" : "Held"}: builds on ${names(turned)}, rejected` };
  if (r.verdict !== "approved") return { kind: "waiting", text: "" };
  const after = on.filter((x) => x.verdict !== "approved");
  if (after.length) return { kind: "approved", text: `Approved, lands after ${names(after)}` };
  // Whether a condition in words has been met isn't ours to say.
  return conditions(g, r).length ? { kind: "approved", text: "Approved" } : { kind: "ready", text: "Ready to land" };
}

/** What `r` builds on. */
export function partsOn(g: Group, r: ReviewSummary): ReviewSummary[] {
  const on = g.on.get(r.path) ?? [];
  return g.parts.filter((x) => on.includes(x.path));
}

/** What builds on `r`, and so waits with it. */
export function partsAbove(g: Group, r: ReviewSummary): ReviewSummary[] {
  return g.parts.filter((x) => g.on.get(x.path)?.includes(r.path));
}

/** The conditions on a part, its own and those of the stacks and bundles
 *  it is in. */
export function conditions(g: Group, r: ReviewSummary): string[] {
  return pathTo(g.root, (n) => n.review?.path === r.path).flatMap((n) => n.waitFor ?? []);
}

/** What a node was linked to beyond its place in the outline. */
export function links(g: Group, n: Node): ReviewSummary[] {
  return g.parts.filter((r) => n.needs.includes(r.path));
}

/** How far along some of a group's parts are, in a few words. */
export function tally(g: Group, rs: ReviewSummary[]): string {
  const undecided = rs.filter((r) => !r.decided);
  const left = undecided.filter((r) => partState(g, r).kind !== "held").length;
  if (!rs.length) return "Nothing to review";
  if (!left && undecided.length) return `${undecided.length} of ${rs.length} held back`;
  return left ? `${left} of ${rs.length} to review` : rs.length === 1 ? "Decided" : `All ${rs.length} decided`;
}

/** Those with no verdict that can be read now: not put away, and not
 *  waiting on something that was rejected. */
export function readable(g: Group, rs: ReviewSummary[]): ReviewSummary[] {
  return rs.filter((r) => !r.decided && !r.archived && partState(g, r).kind === "waiting");
}

/** The next part to read after `path`, going round to the start. */
export function nextPart(g: Group, path: string | null): ReviewSummary | null {
  const i = g.parts.findIndex((r) => r.path === path);
  const order = [...g.parts.slice(i + 1), ...g.parts.slice(0, i + 1)];
  return readable(g, order).find((r) => r.path !== path) ?? null;
}

/** The outline's lines, as pairs of node ids: down a stack from each part
 *  to the next, and from a bundle out to each of its parts. */
export function edges(root: Node): [string, string][] {
  const out: [string, string][] = [];
  // Returns where a line into the node ends, and where one out of it starts.
  const walk = (n: Node): [string, string] => {
    if (n.kind !== "stack") {
      for (const c of n.parts) out.push([n.id, walk(c)[0]]);
      return [n.id, n.id];
    }
    let from = n.id;
    for (const c of n.parts) {
      const [into, outOf] = walk(c);
      // The whole has a heading and no dot, so its first part has no line in.
      if (from !== "") out.push([from, into]);
      from = outOf;
    }
    return [n.id, from];
  };
  walk(root);
  return out.filter(([a]) => a !== "");
}
