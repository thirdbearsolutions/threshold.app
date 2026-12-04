// Finding a string or a token across a review: the code in its diff and
// what has been said about it. Free of the DOM so it is tested on its own.

/** Characters an identifier is made of. A token match may not have one
 *  directly before or after it, so `product_ids` does not match inside
 *  `visible_product_ids`. */
const IDENT = /[\p{L}\p{N}_$]/u;

/** Lower case, one UTF-16 unit for one, so offsets into the result are
 *  offsets into the text: a letter whose lower case is longer (İ) is
 *  left as it is. */
function fold(s: string): string {
  let out = "";
  for (const c of s) {
    const l = c.toLowerCase();
    out += l.length === c.length ? l : c;
  }
  return out;
}

/** Where `query` occurs in `text`, as [start, end) offsets, in order and
 *  never overlapping.
 *
 *  Case is ignored unless the query has a capital letter in it, as in
 *  most editors' smart case: `cover` finds `Cover`, `Cover` finds only
 *  `Cover`. With `token`, a match must stand alone as a word: no
 *  identifier character directly before it (when the query starts with
 *  one) or after it (when it ends with one). */
export function matchRanges(text: string, query: string, token: boolean): [number, number][] {
  if (!query) return [];
  const exact = fold(query) !== query;
  const hay = exact ? text : fold(text);
  const needle = exact ? query : fold(query);
  const out: [number, number][] = [];
  const chars = [...query];
  const startsIdent = IDENT.test(chars[0]);
  const endsIdent = IDENT.test(chars[chars.length - 1]);
  const before = (i: number) => [...text.slice(0, i)].pop() ?? "";
  const after = (i: number) => [...text.slice(i, i + 2)][0] ?? "";
  let from = 0;
  for (;;) {
    const i = hay.indexOf(needle, from);
    if (i < 0) break;
    const end = i + needle.length;
    const alone = !token || ((!startsIdent || !IDENT.test(before(i))) && (!endsIdent || !IDENT.test(after(end))));
    if (alone) {
      out.push([i, end]);
      from = end;
    } else {
      from = i + 1;
    }
  }
  return out;
}

/** `text` cut into plain and matched pieces, for drawing with marks. */
export function pieces(text: string, ranges: [number, number][]): { text: string; hit: boolean }[] {
  const out: { text: string; hit: boolean }[] = [];
  let at = 0;
  for (const [a, b] of ranges) {
    if (a > at) out.push({ text: text.slice(at, a), hit: false });
    out.push({ text: text.slice(a, b), hit: true });
    at = b;
  }
  if (at < text.length) out.push({ text: text.slice(at), hit: false });
  return out;
}

/** A short excerpt around the first match, on one line, for a list of
 *  results. Offsets are shifted to match the excerpt. */
export function excerpt(text: string, ranges: [number, number][], width = 90): { text: string; ranges: [number, number][] } {
  const flat = text.replace(/\s/g, " ");
  if (!ranges.length || flat.length <= width) return { text: flat, ranges };
  const [a, b] = ranges[0];
  const start = Math.max(0, Math.min(a - Math.floor(width / 3), flat.length - width));
  // The first match is always shown whole, even when longer than the window.
  const end = Math.min(flat.length, Math.max(start + width, b));
  const lead = start > 0 ? "…" : "";
  const shift = lead.length - start;
  return {
    text: lead + flat.slice(start, end) + (end < flat.length ? "…" : ""),
    ranges: ranges.filter(([x, y]) => x >= start && y <= end).map(([x, y]) => [x + shift, y + shift] as [number, number]),
  };
}

/** One searchable piece of the review, and where a hit in it leads. */
export interface Searchable<T> {
  text: string;
  /** What a hit here opens: a line, a thread, a chapter. */
  target: T;
  /** The heading it is listed under: a file, a thread. */
  group: string;
}

export interface Hit<T> {
  group: string;
  target: T;
  text: string;
  ranges: [number, number][];
}

/** Every piece with the query in it, in the order given, which is the
 *  order next and previous step through. */
export function search<T>(items: Searchable<T>[], query: string, token: boolean): Hit<T>[] {
  const out: Hit<T>[] = [];
  if (!query.trim()) return out;
  for (const it of items) {
    const ranges = matchRanges(it.text, query, token);
    if (ranges.length) out.push({ group: it.group, target: it.target, text: it.text, ranges });
  }
  return out;
}

/** Hits gathered under their headings, in first-seen order, each hit
 *  keeping its place in the whole list. */
export function grouped<T>(hits: Hit<T>[]): { group: string; hits: { hit: Hit<T>; index: number }[] }[] {
  const out: { group: string; hits: { hit: Hit<T>; index: number }[] }[] = [];
  hits.forEach((hit, index) => {
    let g = out.find((x) => x.group === hit.group);
    if (!g) out.push((g = { group: hit.group, hits: [] }));
    g.hits.push({ hit, index });
  });
  return out;
}

/** The next hit from `current`, by `step`, wrapping round. */
export function step(current: number, count: number, by: 1 | -1): number {
  if (!count) return -1;
  if (current < 0) return by === 1 ? 0 : count - 1;
  return (current + by + count) % count;
}
