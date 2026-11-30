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
}

/** The changes made by `hunks` of `file`, or all of them. */
export function changesOf(file: DiffFile, hunks?: number[]): Changes {
  const changed = new Set<number>();
  const removedBefore = new Map<number, number>();
  const removedText = new Map<number, string[]>();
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
    for (const line of hunk.lines) {
      if (line.kind === "removed") {
        removed.push(line.content);
        continue;
      }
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
  return { changed, removedBefore, removedText };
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
  const now = t.attrGet("class");
  t.attrSet("class", now ? `${now} ${cls}` : cls);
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
  return md.renderer.render(tokens, md.options, env);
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
