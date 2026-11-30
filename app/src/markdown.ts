// A Markdown file in a review, rendered as it will read, with what the
// diff changed marked in the margin.
//
// Prose reviewed as source lines is slow to read and says nothing about
// how it renders. So a `.md` file is shown whole, as it stands at the
// review's new side, and the diff is carried as marks rather than as
// inline insertions and deletions: a bar beside every rendered block that
// contains a changed line, and a marker where lines were only removed.
// Rendering deletions inside Markdown would mean rendering two documents
// at once, and the raw diff is one click away for that.
//
// Raw HTML in the source is escaped, never rendered: the file comes from
// the agent's branch. Images are shown as their alt text. A link never
// navigates the app, since that would take it off the review: the view
// hands a web or mail link to the system browser, and leaves every other
// kind where it is (links.ts).
//
// Free of the DOM so it is tested on its own.

import MarkdownIt from "markdown-it";
import type Token from "markdown-it/lib/token.mjs";
import type { DiffFile } from "./api";

/** Where `src`, written in the Markdown file at `doc`, points in the repo:
 *  resolved against the file's directory, or null if it climbs out of the
 *  repo. A leading `/` means the repo root, as GitHub reads it. */
export function resolveRepoPath(doc: string, src: string): string | null {
  const clean = decodeURI(src.split(/[?#]/)[0]);
  const parts = clean.startsWith("/") ? [] : doc.split("/").slice(0, -1);
  for (const seg of clean.split("/")) {
    if (seg === "" || seg === ".") continue;
    if (seg === "..") {
      if (!parts.length) return null;
      parts.pop();
    } else parts.push(seg);
  }
  return parts.length ? parts.join("/") : null;
}

export function isMarkdown(path: string | null | undefined): boolean {
  return !!path && /\.(md|markdown|mdx?)$/i.test(path);
}

/** What a diff did to a file, in new-side line numbers. */
export interface Changes {
  /** Lines added or rewritten. */
  changed: Set<number>;
  /** Removed lines, by the new-side line they sat just before. A removal
   *  at the end of the file is keyed one past its last line. */
  removedBefore: Map<number, number>;
  /** The text of those removed lines, under the same keys. Says whether
   *  what went was rows of a table or something else beside one. */
  removedText?: Map<number, string[]>;
  /** Passages rewritten in place: the new-side lines `from`..`to`, and
   *  the lines they replaced. What the word-level marks are made from. */
  rewrites?: Rewrite[];
}

export interface Rewrite {
  from: number;
  to: number;
  old: string[];
}

/** The changes made by `hunks` of `file`, or all of them. */
export function changesOf(file: DiffFile, hunks?: number[]): Changes {
  const changed = new Set<number>();
  const removedBefore = new Map<number, number>();
  const removedText = new Map<number, string[]>();
  const rewrites: Rewrite[] = [];
  const gone = (n: number, lines: string[]) => {
    removedBefore.set(n, (removedBefore.get(n) ?? 0) + lines.length);
    removedText.set(n, [...(removedText.get(n) ?? []), ...lines]);
  };
  const which = hunks ?? file.hunks.map((_, i) => i);
  for (const i of which) {
    const hunk = file.hunks[i];
    if (!hunk) continue;
    const m = /\+(\d+)/.exec(hunk.header);
    let n = m ? Number(m[1]) : 1;
    let removed: string[] = [];
    // The rewrite the added lines being read belong to, if any.
    let rewriting: Rewrite | null = null;
    for (const line of hunk.lines) {
      if (line.kind === "removed") {
        removed.push(line.content);
        rewriting = null;
        continue;
      }
      if (line.kind === "added" && removed.length) rewrites.push((rewriting = { from: n, to: n, old: removed }));
      else if (line.kind === "added" && rewriting) rewriting.to = n;
      else rewriting = null;
      // Removed lines followed by added ones are those lines rewritten,
      // which the added lines already mark. Only removed lines followed
      // by unchanged ones are gone without replacement.
      if (removed.length && line.kind === "context") gone(n, removed);
      removed = [];
      if (line.kind === "added") changed.add(n);
      n++;
    }
    if (removed.length) gone(n, removed);
  }
  return { changed, removedBefore, removedText, rewrites };
}

/** Block tokens that stand for something a reader sees as one unit. */
const BLOCKS = new Set(["heading_open", "paragraph_open", "fence", "code_block", "hr", "tr_open", "html_block", "list_item_open", "blockquote_open"]);

/** Blocks that contain others: marked only when nothing inside them is,
 *  so a changed sentence in a list item is one bar, not two. */
const CONTAINERS = new Set(["list_item_open", "blockquote_open"]);

interface Block {
  token: Token;
  /** 1-based, inclusive. */
  from: number;
  to: number;
  container: boolean;
}

function blocksOf(tokens: Token[]): Block[] {
  const out: Block[] = [];
  for (const t of tokens) {
    // A tight list hides its paragraphs; they render no element to mark,
    // so the list item stands in for them.
    if (!BLOCKS.has(t.type) || !t.map || (t.type === "paragraph_open" && t.hidden)) continue;
    out.push({ token: t, from: t.map[0] + 1, to: t.map[1], container: CONTAINERS.has(t.type) });
  }
  // A table's header row also stands for the line under it (`| --- |`),
  // which sets the columns' alignment and renders as nothing of its own.
  tokens.forEach((t, i) => {
    if (t.type !== "thead_open") return;
    const head = out.find((b) => b.token === tokens[i + 1]);
    if (head) head.to += 1;
  });
  return out;
}

/** The innermost blocks covering `line`: leaves if any cover it, else
 *  the containers that do. */
function covering(blocks: Block[], line: number): Block[] {
  const hit = blocks.filter((b) => b.from <= line && line <= b.to);
  const leaves = hit.filter((b) => !b.container);
  if (leaves.length) return leaves;
  // The innermost container: the one that starts latest.
  const inner = hit.sort((a, b) => b.from - a.from)[0];
  return inner ? [inner] : [];
}

function addClass(t: Token, cls: string): void {
  const now = (t.attrGet("class") ?? "").split(" ").filter(Boolean);
  for (const c of cls.split(" ")) if (!now.includes(c)) now.push(c);
  t.attrSet("class", now.join(" "));
}

function createRenderer(): MarkdownIt {
  const md = new MarkdownIt({ html: false, linkify: true, typographer: false });
  // A bare address becomes a link only when it says it is one: it has
  // its scheme, or starts with `www.`, as on GitHub. Guessing from any
  // dotted name turns `main.rs`, `run.sh` and `README.md` into web
  // links, since each ends in some country's domain.
  md.core.ruler.after("linkify", "no_guessed_links", (state) => {
    for (const block of state.tokens) {
      const kids = block.children;
      if (block.type !== "inline" || !kids) continue;
      for (let i = kids.length - 3; i >= 0; i--) {
        const [open, text, close] = [kids[i], kids[i + 1], kids[i + 2]];
        if (open.type !== "link_open" || open.markup !== "linkify" || text.type !== "text" || close.type !== "link_close") continue;
        const href = open.attrGet("href") ?? "";
        if (/^(https?:\/\/|mailto:|www\.)/i.test(text.content) || /^mailto:/i.test(href)) continue;
        kids.splice(i, 3, text);
      }
    }
  });
  md.renderer.rules.image = (tokens, idx) => {
    const t = tokens[idx];
    const src = t.attrGet("src") ?? "";
    const alt = md.utils.escapeHtml(t.content || src || "image");
    // A path into the repo is shown from the repo, by the view, at the
    // review's commit. Anything with a scheme stays alt text: a review
    // should not fetch from the network because the document says so.
    const local = src && !/^[a-z][a-z0-9+.-]*:/i.test(src) && !src.startsWith("//") && !src.startsWith("#");
    const data = local ? ` data-local-src="${md.utils.escapeHtml(src)}"` : "";
    return `<span class="md-image" title="${md.utils.escapeHtml(src)}"${data}>[image: ${alt}]</span>`;
  };
  return md;
}

const md = createRenderer();

/** Render `source`, marking the blocks `changes` touched and those with a
 *  note thread on one of their lines.
 *
 *  Marks are classes and data attributes on the rendered blocks:
 *  `md-changed`; `md-removed` with `data-removed` (and `md-removed-after`
 *  when the removal follows the block); `md-noted` with `data-note-line`,
 *  the first noted line, for jumping to it in the diff. */
export function renderMarkdown(source: string, changes: Changes, notedLines: number[] = []): string {
  const env = {};
  const tokens = md.parse(source, env);
  const blocks = blocksOf(tokens);

  for (const n of changes.changed) for (const b of covering(blocks, n)) addClass(b.token, "md-changed");

  for (const [n, count] of changes.removedBefore) {
    // Removed from the middle of a block: that block changed.
    const inside = blocks.filter((b) => b.from < n && n <= b.to && !b.container);
    if (inside.length) {
      for (const b of inside) addClass(b.token, "md-changed");
      continue;
    }
    // The first block from there on; a leaf over a container starting on
    // the same line, but a container when it has no leaf of its own (an
    // item in a tight list).
    const byStart = (a: Block, b: Block) => a.from - b.from || Number(a.container) - Number(b.container);
    const next = blocks.filter((b) => b.from >= n).sort(byStart)[0];
    // Whether what went was rows of a table: every line of it has a
    // cell divider. (Not known for changes built without the text.)
    const text = changes.removedText?.get(n)?.filter((l) => l.trim() !== "");
    const rows = !text || (text.length > 0 && text.every((l) => l.includes("|")));
    const isRow = (b: Block | undefined) => b?.token.type === "tr_open";
    // Rows taken off the end of a table belong to the table, on its last
    // row, not to whatever block happens to follow it.
    const tableEnd = rows && text && !(isRow(next) && next!.from === n) ? blocks.find((b) => isRow(b) && b.to === n - 1) : undefined;
    const target = tableEnd ?? next ?? blocks.filter((b) => !b.container).sort((a, b) => b.to - a.to)[0];
    if (!target) continue;
    addClass(target.token, tableEnd || !next ? "md-removed md-removed-after" : "md-removed");
    // Lines removed just above a table are not rows removed from it.
    if (isRow(target) && !rows) addClass(target.token, "md-removed-text");
    const before = Number(target.token.attrGet("data-removed") ?? 0);
    target.token.attrSet("data-removed", String(before + (isRow(target) && rows && text ? text.length : count)));
  }

  for (const n of [...notedLines].sort((a, b) => a - b)) {
    for (const b of covering(blocks, n)) {
      if (b.token.attrGet("data-note-line")) continue;
      addClass(b.token, "md-noted");
      b.token.attrSet("data-note-line", String(n));
    }
  }

  markRowCells(tokens);
  markWords(tokens, source.split("\n"), changes);
  return md.renderer.render(tokens, md.options, env);
}

/** Inside a block that was edited, mark the words that are new
 *  (`<ins class="md-ins">`) and show the ones that went
 *  (`<del class="md-del">`), so a small edit reads as a small edit and
 *  not as a whole new paragraph.
 *
 *  A block at a time, not a diff hunk at a time. Git reports the lines
 *  of a wrapped paragraph that changed, which is rarely the whole
 *  paragraph, so the block's old text is put back together (its
 *  unchanged lines, and what the changed ones replaced) and compared
 *  with its new text as a whole. A table row is compared cell by cell.
 *
 *  Only where the new text is recognisably the old one edited; a block
 *  that shares little with what it replaced is left as simply changed.
 *  A link's address is not prose and is not compared. Nothing is marked
 *  inside a code block. Wherever no words are marked, the bar beside
 *  the block and the diff still say it changed. */
function markWords(tokens: Token[], lines: string[], changes: Changes): void {
  const rewrites = changes.rewrites ?? [];
  if (!tokens.length || (!rewrites.length && !changes.removedText?.size)) return;
  const Tok = tokens[0].constructor as new (type: string, tag: string, nesting: number) => Token;
  const raw = (html: string) => Object.assign(new Tok("html_inline", "", 0), { content: html });
  const text = (content: string) => Object.assign(new Tok("text", "", 0), { content });
  const del = (gone: string, after = " ") => raw(`<del class="md-del">${md.utils.escapeHtml(gone)}</del>${after}`);

  /** What new-side lines `first`..`last` replaced, or null when the diff
   *  did not touch them, or touched them in a way that cannot be laid
   *  against these lines alone (a rewrite that runs past the block with
   *  a different number of lines on each side). */
  const before = (first: number, last: number): string[] | null => {
    const out: string[] = [];
    let touched = false;
    for (let n = first; n <= last; n++) {
      // Lines removed from inside the block. Ones removed just above it
      // belonged to whatever stood there.
      if (n > first && changes.removedText?.has(n)) { out.push(...changes.removedText.get(n)!); touched = true; }
      const r = rewrites.find((x) => x.from <= n && n <= x.to);
      if (!r) { out.push(lines[n - 1] ?? ""); continue; }
      touched = true;
      if (r.from >= first && r.to <= last) {
        // More or fewer list items, paragraphs or rows on one side than
        // the other: something was added or removed whole beside this
        // block, and its words are not this block's to show.
        if (starts(r.old) !== starts(lines.slice(r.from - 1, r.to))) return null;
        if (n === r.from) out.push(...r.old);
      }
      else if (r.old.length === r.to - r.from + 1) out.push(r.old[n - r.from]);
      else return null;
    }
    return touched ? out : null;
  };

  /** Mark the words of one piece of rendered text (`inline`), given the
   *  source it was written as now and before. */
  const mark = (inline: Token, nowText: string, oldText: string): void => {
    const oldProse = asProse(oldText);
    const was = [...oldProse.matchAll(WORD)];
    const now = wordsOf(asProse(nowText));
    let diff = diffWords(was.map((m) => m[0].toLowerCase()), now.map((w) => w.toLowerCase()));
    if (!diff) return;
    if (!isEdit(diff, was.length, now.length)) {
      // A few words replaced by a few others (a number in a table cell,
      // a one-word list item, a cell emptied): short enough to show
      // whole, old then new. Anything longer is simply a new passage.
      if (Math.max(was.length, now.length) > SHORT || was.length + now.length === 0) return;
      diff = { inserted: now.map(() => true), removed: new Map(was.length ? [[0, was.map((_, i) => i)]] : []), kept: 0 };
    }
    if (!diff.inserted.includes(true) && !diff.removed.size) return;
    const d = diff;

    let next = 0; // the first new word not yet found in the rendered text
    let flushed = 0; // removals before this word index are already shown
    /** What was removed before new word `k`, as it read (each run of
     *  removed words with what stood between them), shown once. */
    const goneBefore = (k: number): string => {
      const out: string[] = [];
      for (; flushed <= k; flushed++) {
        const old = d.removed.get(flushed) ?? [];
        for (let a = 0; a < old.length; ) {
          let b = a;
          while (b + 1 < old.length && old[b + 1] === old[b] + 1) b++;
          const slice = oldProse.slice(was[old[a]].index, was[old[b]].index + was[old[b]][0].length);
          // Its Markdown marks are not part of what it said.
          out.push(slice.replace(/[*`|[\]]/g, "").replace(/\s+/g, " ").trim());
          a = b + 1;
        }
      }
      return out.filter(Boolean).join(" … ");
    };
    /** The index of `word` among the new words, from `next` on. */
    const find = (word: string): number => {
      const w = word.toLowerCase();
      for (let k = next; k < now.length; k++) if (now[k].toLowerCase() === w) return k;
      return -1;
    };

    const out: Token[] = [];
    for (const child of inline.children ?? []) {
      if (child.type === "code_inline") {
        let any = false;
        const gone: string[] = [];
        for (const word of wordsOf(child.content)) {
          const k = find(word);
          if (k < 0) continue;
          const g = goneBefore(k);
          if (g) gone.push(g);
          any ||= d.inserted[k];
          next = k + 1;
        }
        if (gone.length) out.push(del(gone.join(" … ")));
        if (any) addClass(child, "md-ins");
        out.push(child);
        continue;
      }
      if (child.type !== "text") {
        out.push(child);
        continue;
      }
      let cursor = 0;
      let open = false;
      for (const m of child.content.matchAll(WORD)) {
        const k = find(m[0]);
        const gone = k < 0 ? "" : goneBefore(k);
        const isNew = k >= 0 && d.inserted[k];
        if (k >= 0) next = k + 1;
        const between = child.content.slice(cursor, m.index);
        // What lies between two new words is part of the insertion.
        if (open && (!isNew || gone)) { out.push(raw("</ins>")); open = false; }
        if (between) out.push(text(between));
        // Tight against the word it replaced a part of ("1.2.3"), spaced otherwise.
        if (gone) out.push(del(gone, cursor > 0 && !/\s$/.test(between) ? "" : " "));
        if (isNew && !open) { out.push(raw('<ins class="md-ins">')); open = true; }
        out.push(text(m[0]));
        cursor = m.index + m[0].length;
      }
      if (open) out.push(raw("</ins>"));
      if (cursor < child.content.length) out.push(text(child.content.slice(cursor)));
    }
    // Words gone from the end of the block.
    const rest = goneBefore(now.length);
    if (rest) out.push(raw(" "), del(rest, ""));
    inline.children = out;
  };

  // A table row's cells, once it is known what the row replaced.
  let cells: { now: string[]; old: string[]; at: number } | null = null;
  for (const t of tokens) {
    if (t.type === "tr_open" && t.map) {
      const n = t.map[0] + 1;
      const old = before(n, n);
      const [nowCells, oldCells] = [cellsOf(lines[n - 1] ?? ""), old?.length === 1 ? cellsOf(old[0]) : []];
      cells = old && nowCells.length === oldCells.length ? { now: nowCells, old: oldCells, at: 0 } : null;
      continue;
    }
    if (t.type === "tr_close") { cells = null; continue; }
    if (t.type !== "inline" || !t.children) continue;
    if (!t.map || cells) {
      // A table cell: its text carries no line numbers; its row does.
      if (cells && cells.at < cells.now.length) mark(t, cells.now[cells.at], cells.old[cells.at]);
      if (cells) cells.at++;
      continue;
    }
    const [first, last] = [t.map[0] + 1, t.map[1]];
    const old = before(first, last);
    if (old) mark(t, lines.slice(first - 1, last).join("\n"), old.join("\n"));
  }
}

/** How many words a passage may have, on each side, to be shown as
 *  replaced whole when the two sides share nothing. */
const SHORT = 4;

/** The mark that opens a list item, at the start of a line. */
const ITEM = /^\s*(?:[-*+]|\d+[.)])\s+/;

/** How many of `lines` start something of their own: a list item, a
 *  table row, a heading, or the gap between two paragraphs. */
function starts(lines: string[]): number {
  return lines.filter((l) => ITEM.test(l) || /^\s*(?:$|#|\|)/.test(l)).length;
}

/** `text` as the prose a reader sees: without the addresses of its links
 *  and images (`[words](address)` keeps its words), and without the
 *  marks that open its list items, so renumbering a list is not a
 *  change of words. */
function asProse(text: string): string {
  return text
    .split("\n")
    .map((l) => l.replace(ITEM, (m) => " ".repeat(m.length)))
    .join("\n")
    .replace(/\]\([^)]*\)/g, "]");
}

/** The cells of a table row as written, between its dividers. */
function cellsOf(row: string): string[] {
  const inner = row.trim().replace(/^\|/, "").replace(/\|$/, "");
  return inner.split(/(?<!\\)\|/);
}

/** A marked table row carries its marks on its first cell as well
 *  (`md-row-mark`, with the row's `data-removed`), which is where they
 *  are drawn. A noted row names its first cell as where the note's
 *  button goes (`md-note-host`), for the same reason. A row cannot draw them itself: anything a row generates
 *  that is not a cell is laid out as one by WebKit, which pushes the
 *  row's real cells a column to the right. */
function markRowCells(tokens: Token[]): void {
  tokens.forEach((row, i) => {
    if (row.type !== "tr_open" || !/\bmd-(changed|removed|noted)\b/.test(row.attrGet("class") ?? "")) return;
    const cell = tokens.slice(i + 1).find((t) => t.type === "td_open" || t.type === "th_open" || t.type === "tr_close");
    if (!cell || cell.type === "tr_close") return;
    if (row.attrGet("data-note-line")) addClass(cell, "md-note-host");
    if (!/\bmd-(changed|removed)\b/.test(row.attrGet("class") ?? "")) return;
    addClass(cell, "md-row-mark");
    const removed = row.attrGet("data-removed");
    if (removed) cell.attrSet("data-removed", removed);
  });
}

// Code blocks carry their attributes onto the <pre>, which the default
// rules do not do for `code_block` and do only partly for `fence`.
for (const kind of ["fence", "code_block"] as const) {
  const base = md.renderer.rules[kind]!;
  md.renderer.rules[kind] = (tokens, idx, options, env, self) => {
    const t = tokens[idx];
    const cls = t.attrGet("class");
    const attrs = [
      cls ? ` class="${md.utils.escapeHtml(cls)}"` : "",
      ...["data-removed", "data-note-line"].map((a) => (t.attrGet(a) ? ` ${a}="${md.utils.escapeHtml(t.attrGet(a)!)}"` : "")),
    ].join("");
    if (!attrs) return base(tokens, idx, options, env, self);
    // Rendered without the marks, then wrapped, so the language class on
    // the fence's <code> is left as the base rule wrote it.
    const saved = t.attrs;
    t.attrs = null;
    const inner = base(tokens, idx, options, env, self);
    t.attrs = saved;
    return `<div${attrs}>${inner}</div>`;
  };
}

// --- Prose from the log ------------------------------------------------
//
// What either side writes in a review (a note, a reply, the brief, a
// chapter's summary) is Markdown too, and is rendered by the same rules
// as a file: raw HTML escaped, images as their alt text, links never
// navigating the app. One difference: a line break in a message is a
// line break, as it is in a comment on GitHub, since people write
// messages line by line.

const prose = createRenderer();
prose.set({ breaks: true });

/** A message, rendered: paragraphs, lists, code, quotes, tables, links. */
export function renderProse(text: string): string {
  return prose.render(text);
}

/** A one-line piece of prose (an implication, a title), rendered without
 *  a paragraph around it. Block syntax in it stays as written. */
export function renderProseInline(text: string): string {
  return prose.renderInline(text);
}

/** A message as one line of plain words, for a preview that is clipped:
 *  the text without the Markdown around it. */
export function proseText(text: string): string {
  const out: string[] = [];
  const walk = (tokens: Token[]) => {
    for (const t of tokens) {
      if (t.type === "inline" && t.children) walk(t.children);
      else if (t.type === "text" || t.type === "code_inline" || t.type === "fence" || t.type === "code_block") out.push(t.content);
      else if (t.type === "image") out.push(t.content);
      // A space where a line or a block ended, not where bold or a link
      // did: "**Yes**." is "Yes.", not "Yes .".
      else if (t.type === "softbreak" || t.type === "hardbreak" || (t.block && t.nesting === -1)) out.push(" ");
    }
  };
  walk(prose.parse(text, {}));
  return out.join("").replace(/\s+/g, " ").trim();
}

// --- Which words of a rewritten passage are new, and which went ---------
//
// A diff works in lines, so a paragraph with one word changed arrives as
// the whole paragraph removed and the whole paragraph added. Comparing
// the two word by word says what the edit actually was.

/** The words of `text`: runs of letters and digits, with underscores inside. What
 *  is between them (spaces, punctuation, Markdown's own marks) is not
 *  compared, so re-wrapping a paragraph or making a word bold is not a
 *  change of words. */
export function wordsOf(text: string): string[] {
  return text.match(WORD) ?? [];
}

// An underscore counts inside a word (`cover_url`), not around one: there
// it is Markdown's emphasis, and `_not_` is the word "not".
const WORD = /[\p{L}\p{N}]+(?:_+[\p{L}\p{N}]+)*/gu;

export interface WordDiff {
  /** For each new word, whether it is not in the old text. */
  inserted: boolean[];
  /** Old words that are gone, as indexes into the old words, by the
   *  index of the new word they stood just before; `inserted.length`
   *  for words gone from the end. */
  removed: Map<number, number[]>;
  /** How many words the two texts share, in order. */
  kept: number;
}

/** Past this many words on either side the comparison is not made: it
 *  is quadratic, and a passage that long was not lightly edited. */
export const MAX_WORDS = 800;

/** Compare `before` and `after` word by word (longest common
 *  subsequence), or null when either is too long to. */
export function diffWords(before: string[], after: string[]): WordDiff | null {
  const n = before.length;
  const m = after.length;
  if (n > MAX_WORDS || m > MAX_WORDS) return null;
  // lcs[i][j]: the longest common subsequence of before[i..] and after[j..].
  const lcs: Uint16Array[] = Array.from({ length: n + 1 }, () => new Uint16Array(m + 1));
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      lcs[i][j] = before[i] === after[j] ? lcs[i + 1][j + 1] + 1 : Math.max(lcs[i + 1][j], lcs[i][j + 1]);
    }
  }
  const inserted = new Array<boolean>(m).fill(false);
  const removed = new Map<number, number[]>();
  const gone = (at: number, old: number) => removed.set(at, [...(removed.get(at) ?? []), old]);
  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (before[i] === after[j]) { i++; j++; }
    // Removals first, so a replaced word reads "old new", as it is said.
    else if (lcs[i + 1][j] >= lcs[i][j + 1]) gone(j, i++);
    else inserted[j++] = true;
  }
  while (i < n) gone(j, i++);
  while (j < m) inserted[j++] = true;
  return { inserted, removed, kept: lcs[0][0] };
}

/** Whether a rewrite is an edit of the old text and not a replacement
 *  of it: enough of the words survive that marking the others says
 *  something. Below this, the passage is simply new. */
export function isEdit(diff: WordDiff, before: number, after: number): boolean {
  const longer = Math.max(before, after);
  return diff.kept >= 1 && diff.kept / longer >= 0.4;
}
