// What Claude made to go alongside the change and not as part of it: an
// explanation, a recording of it working, an experiment with its outputs.
// Each is a folder of files of any type that opens on the first one; the
// label is Claude's own word for it, and nothing here depends on it.
//
// Also the words that ask for one. Free of the DOM so it is tested on
// its own.

import type { Mark, SessionEvent, Spot } from "./api";
import { isMarkdown } from "./markdown.ts";
import { answersAsk, resolutionOf, rootOf, threadOf } from "./threads.ts";

export interface Item {
  /** Its first version's seq: the name it keeps through every version. */
  id: number;
  /** Every version, oldest first. The last is the one shown. */
  versions: SessionEvent[];
  latest: SessionEvent;
  title: string;
  label: string;
  files: { name: string; size: number }[];
  /** The chapter it is about, by title. */
  chapter: string | null;
  mark: Mark | null;
  /** Whether the change has been revised since it was made. */
  stale: boolean;
  /** The commit it was made for, once known. */
  madeFor: string | null;
}

/** The pin in force for something written at `seq`: what Threshold
 *  resolved between the revision before it and the one after. */
function pinAt(events: SessionEvent[], seq: number): SessionEvent | null {
  const revised = events.filter((e) => e.from === "agent" && e.kind === "revised").map((e) => e.seq);
  const from = Math.max(0, ...revised.filter((s) => s < seq));
  const to = Math.min(Infinity, ...revised.filter((s) => s > seq));
  const pins = events.filter((e) => e.kind === "pinned" && e.seq > from && e.seq < to);
  return pins[pins.length - 1] ?? null;
}

/** Everything Claude has made, in the order each was first sent. Takes
 *  the whole log, what came before a re-send included: which commit an
 *  item was made for and where it was asked for are in there. */
export function itemsOf(events: SessionEvent[]): Item[] {
  const byId = new Map<number, SessionEvent[]>();
  const idOf = new Map<number, number>();
  for (const e of events) {
    if (e.kind !== "item" || e.from !== "agent" || !e.files?.length) continue;
    const id = e.replaces != null ? idOf.get(e.replaces) ?? e.seq : e.seq;
    idOf.set(e.seq, id);
    byId.set(id, [...(byId.get(id) ?? []), e]);
  }
  const bySeq = new Map(events.map((e) => [e.seq, e]));
  const lastRevised = Math.max(0, ...events.filter((e) => e.from === "agent" && e.kind === "revised").map((e) => e.seq));
  const now = pinAt(events, Infinity);
  return [...byId].map(([id, versions]) => {
    const latest = versions[versions.length - 1];
    const pin = pinAt(events, latest.seq);
    const asked = latest.in_reply_to != null ? bySeq.get(rootOf(events, latest.seq)) : undefined;
    const mark = [...events].reverse().find((e) => e.kind === "itemmark" && e.item === latest.seq)?.mark ?? null;
    return {
      id,
      versions,
      latest,
      title: latest.title ?? "",
      label: latest.label?.trim() || "",
      files: latest.files ?? [],
      chapter: [...versions].reverse().find((v) => v.chapter)?.chapter ?? asked?.chapter ?? null,
      mark: mark === "clear" ? null : mark,
      // A revision that left the diff as it was changes nothing here.
      stale: lastRevised > latest.seq && !(pin?.digest && pin.digest === now?.digest),
      madeFor: pin?.head ?? null,
    };
  });
}

/** The item a seq is a version of. */
export function itemOf(items: Item[], seq: number): Item | null {
  return items.find((i) => i.versions.some((v) => v.seq === seq)) ?? null;
}

/** The reviewer's requests for something to be made that nothing has
 *  answered yet. One they settled is not waiting. */
export function pendingAsks(events: SessionEvent[]): SessionEvent[] {
  return events.filter((e) => {
    if (e.kind !== "note" || e.from !== "human" || !e.ask) return false;
    const root = rootOf(events, e.seq);
    return resolutionOf(events, root) !== "human" && !threadOf(events, root).some((m) => m.kind === "item" && m.seq > e.seq && answersAsk(events, m, e.seq));
  });
}

/** The notes that opened a conversation about an item. */
export function notesOn(events: SessionEvent[], item: Item): SessionEvent[] {
  return events.filter((e) => e.kind === "note" && e.in_reply_to == null && e.on != null && item.versions.some((v) => v.seq === e.on!.item));
}

/** The line of the file as it is now that a note is about, or null when
 *  it isn't there any more. `lines` is the file on screen. */
export function lineOf(on: Spot, latest: number, lines: string[]): number | null {
  if (on.line == null) return null;
  if (on.item === latest) return on.line;
  // Written about an earlier version: the nearest line that says the same.
  let best: number | null = null;
  lines.forEach((l, i) => {
    if (l === on.content && (best === null || Math.abs(i + 1 - on.line!) < Math.abs(best - on.line!))) best = i + 1;
  });
  return best;
}

export type FileForm = "doc" | "table" | "image" | "video" | "page" | "text";

/** How a file is shown, going by its name. What it turns out to hold
 *  decides in the end: text, or a picture, or neither. */
export function formOf(name: string): FileForm {
  if (isMarkdown(name)) return "doc";
  if (/\.(csv|tsv)$/i.test(name)) return "table";
  if (/\.(png|apng|jpe?g|gif|webp|svg)$/i.test(name)) return "image";
  if (/\.(webm|mp4)$/i.test(name)) return "video";
  if (/\.html?$/i.test(name)) return "page";
  return "text";
}

/** What an item is made of, in a word or two. */
export function formLabel(files: { name: string }[]): string {
  if (files.length !== 1) return `${files.length} files`;
  return { doc: "text", table: "table", image: "image", video: "video", page: "web page", text: "text" }[formOf(files[0].name)];
}

export interface Row {
  cells: string[];
  /** The line of the file the row starts on. */
  line: number;
}

/** A CSV or TSV file's rows. Quoted cells may hold the separator, a
 *  doubled quote, or a line break. */
export function parseTable(text: string, sep: string): Row[] {
  const rows: Row[] = [];
  let cells: string[] = [];
  let cell = "";
  let quoted = false;
  let line = 1;
  let start = 1;
  let any = false;
  const endRow = () => {
    if (any) rows.push({ cells: [...cells, cell], line: start });
    cells = [];
    cell = "";
    any = false;
  };
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') { cell += '"'; i++; }
      else if (c === '"') quoted = false;
      else cell += c;
      if (c === "\n") line++;
    } else if (c === '"' && cell === "") {
      quoted = true;
      any = true;
    } else if (c === sep) {
      cells.push(cell);
      cell = "";
      any = true;
    } else if (c === "\n") {
      endRow();
      line++;
      start = line;
    } else if (c !== "\r") {
      cell += c;
      any = true;
    }
  }
  endRow();
  return rows;
}

/** "1:05", for a moment in a video. */
export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** Where in an item, in words: the file, and the line or the moment. */
export function spotLabel(on: Spot): string {
  return `${on.file ?? ""}${on.line != null ? `:${on.line}` : ""}${on.at != null ? ` at ${clock(on.at)}` : ""}`.trim();
}

export type AskKind = "explain" | "show" | "try" | "other" | "again";

/** What can be asked for. The first four are the menu; "again" is for
 *  something made before a revision. `label` is what is said while it is
 *  being made. */
export const ASKS: Record<AskKind, { title: string; label: string; text: string }> = {
  explain: { title: "Explain this", label: "Explanation", text: "**Make something that explains this:** a page, a picture, a short video or something to click through, whichever suits it." },
  show: { title: "Show it working", label: "Proof", text: "**Run the real thing and show that this works,** with a recording or captured output. Say what it doesn't show." },
  try: { title: "Try it in a lab", label: "Lab", text: "**Find out by building something separate,** outside the repository: whatever code it takes, with its outputs. Hand over the whole thing." },
  other: { title: "Something else", label: "Request", text: "**Make something for me to look at alongside this change.**" },
  again: { title: "Ask for a new one", label: "New version", text: "**Make this again** for the change as it now stands." },
};
export const ASK_MENU: AskKind[] = ["explain", "show", "try", "other"];

/** What is being asked about. `where` goes to Claude and can be empty
 *  when the note's own anchor says it all. */
export interface Subject {
  /** In the menu and the dialog: "src/a.ts:12", "“Migration”". */
  name: string;
  /** The text the reviewer had selected, if any. */
  quote?: string | null;
  file?: string | null;
  line?: number | null;
  content?: string | null;
  chapter?: string | null;
  /** The last message of the thread it joins, for one about a message. */
  parent?: number | null;
  on?: Spot | null;
}

/** The message Claude gets. It has to make sense to an agent whose skill
 *  is older than this, so it says how to hand the thing over. `note` is
 *  what the reviewer added, if anything. */
export function askRequest(kind: AskKind, about: Subject, note: string, replaces: number | null = null): string {
  const parts = [ASKS[kind].text];
  const quote = about.quote?.trim();
  parts.push(`About: ${about.name}${quote ? `, this part:\n\n${quote.split("\n").map((l) => `> ${l}`).join("\n")}` : ""}`);
  if (note.trim()) parts.push(note.trim());
  parts.push(`Keep it out of the change itself. Hand it over with \`threshold-log add\`, in reply to this note${replaces != null ? `, with \`"replaces":${replaces}\`` : ""}.`);
  return parts.join("\n\n");
}

/** What the reviewer added to a request, out of the words around it, or
 *  "" when they added nothing. */
export function askedFor(text: string): string {
  const parts = text.split("\n\n");
  if (!parts[parts.length - 1].startsWith("Keep it out of the change itself.")) return text;
  let from = parts.findIndex((p) => p.startsWith("About: ")) + 1;
  if (parts[from - 1]?.endsWith(", this part:") && parts[from]?.startsWith("> ")) from++;
  return parts.slice(from, -1).join("\n\n");
}

/** Whether a web page counts on script, which its frame doesn't run. */
export function hasScript(html: string): boolean {
  let at = 0;
  for (;;) {
    const open = html.indexOf("<!--", at);
    if (/<script[\s>]/i.test(html.slice(at, open < 0 ? undefined : open))) return true;
    const close = open < 0 ? -1 : html.indexOf("-->", open + 4);
    if (close < 0) return false;
    at = close + 3;
  }
}
