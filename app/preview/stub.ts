// Stands in for the Tauri backend so the desktop UI can be opened in a
// browser (npm run dev:preview), against preview/fixture.ts. For design work:
// nothing is written anywhere, and every command answers from the fixture.

import { chapters, citesParam, DOC, DOC_PATH, events, files, PREVIEW_IMAGES, REPO, REPOS, REVIEW, reviews, reposParam, splitParam, stackParam, unreadParam, UNREAD_SEEN } from "./fixture";
import { restartedAt, splitAtRestart } from "../src/threads";

const path = (f: { new_path: string | null; old_path: string | null }) => f.new_path ?? f.old_path ?? "";
const allHunks = files.flatMap((f) => f.hunks.map((h) => ({ file: path(f), header: h.header })));
// ?generated: the files no chapter includes.
const generated = files.filter((f) => f.generated).flatMap((f) => f.hunks.map((h) => ({ file: path(f), header: h.header })));
const summary = {
  files_changed: files.length,
  lines_added: files.reduce((n, f) => n + f.additions, 0),
  lines_removed: files.reduce((n, f) => n + f.deletions, 0),
  has_deletions: false, deleted_files: [],
  touches_tests: true, test_files: ["tests/test_covers.py"],
};
// Only what is in view since a re-send counts (?resent), as in the app.
const notes = splitAtRestart(events).view.filter((e) => e.kind === "note" && e.file);
const resent = restartedAt(events) > 0;
// Attached images, by path, as data: URLs.
export const images = new Map<string, string>(Object.entries(PREVIEW_IMAGES));
// ?empty answers as a fresh install would: no reviews, nothing open,
// nowhere saved. Add ?theme=first to see the picker over it.
const empty = new URLSearchParams(location.search).has("empty");
const fresh: Record<string, (a: any) => unknown> = {
  has_session: () => false,
  active_review: () => null,
  session_events: () => [],
  review_repo: () => null,
  list_reviews: () => [],
  review_sizes: () => ({}),
  load_place: () => ({ review: null, scroll: {}, chapter: {}, mode: {}, read: {}, ui: {} }),
};
let skillState = "missing";
// ?wake: a wake command is set (Settings). ?wake=fail: running it fails;
// ?wake=nothing: it ran a minute ago and nothing came; ?wake=exit: it
// stops at once with code 127; ?wake=still: it's still running a minute on.
const wakeParam = new URLSearchParams(location.search).get("wake");
let wakeCommand = wakeParam !== null ? 'claude --resume {session} -p "There is a note for you in Threshold, in {log}. Read the review and answer it."' : "";
// ?lab: the review has an item, a web page with scripts. ?lab=on: this
// is a Mac and Run pages' scripts is on; ?lab=off: a Mac, and it's off;
// ?lab=none: not a Mac, so it isn't offered.
const labParam = new URLSearchParams(location.search).get("lab");
let labOn = labParam === "on";
const LAB_PAGE = '<!DOCTYPE html><title>Retry timing</title><h1>Retry timing</h1><p>Retries wait 1 s, 2 s, 4 s and 8 s, then give up.</p><p id="drag" hidden>Drag to change the first wait: <input type="range"></p><script>document.getElementById("drag").hidden = false;</script>';
if (labParam !== null) events.push({ seq: events.length + 1, at_ms: Date.now() - 60_000, from: "agent", revision: "main...HEAD", kind: "item", title: "How retries space out", label: "Lab", files: [{ name: "index.html", path: "/Users/you/.threshold/reviews/x.assets/1", size: LAB_PAGE.length }] } as any);
// Once the tour has made its sample, the inbox is no longer empty.
let sampled = false;
const handlers: Record<string, (a: any) => unknown> = {
  has_session: () => true,
  active_review: () => REVIEW,
  session_events: () => events,
  open_review: () => events,
  review_repo: () => REPO,
  initial_repo: () => null,
  initial_revision: () => null,
  list_reviews: () => reviews,
  review_sizes: () => Object.fromEntries(reviews.filter((r) => !r.decided).map((r) => [r.path, { files: 5, added: summary.lines_added, removed: summary.lines_removed }])),
  // ?unread: the long thread has been read up to its last two replies.
  load_place: () => ({ review: REVIEW, scroll: {}, chapter: {}, mode: {}, read: unreadParam ? { [REVIEW]: { "7": UNREAD_SEEN } } : {}, ui: {} }),
  save_place: () => null,
  load_diff: () => reposParam
    ? { files, summary, source: "main...HEAD", pin: null, digest: "9c1d",
        repos: REPOS.map((r, i) => ({ ...r, pin: { base: ["3f9e1c2b7a", "77c0de11aa"][i], head: ["a71d0b4e19", "b0b5e2f001"][i] }, digest: ["9c1d", "e4f0"][i] })) }
    : { files, summary, source: "main...HEAD", pin: { base: "3f9e1c2b7a", head: "a71d0b4e19" }, digest: "9c1d", repos: [] },
  // ?split=gap: the imports part of covers.py's hunk is in no chapter.
  load_bundle: () => splitParam === "gap"
    ? { chapters, coverage: { claimed: allHunks.length - 1, total: allHunks.length, unbundled: [{ ...chapters[0].hunks[0], lines: [1, 3] }], generated: [], phantom: [] } }
    : { chapters, coverage: { claimed: allHunks.length - generated.length, total: allHunks.length - generated.length, unbundled: [], generated, phantom: [] } },
  chapter_states: (a) => (a.chapters as string[]).map((_, i) => {
    const fs = new Set(chapters[i]?.hunks.map((h) => h.file));
    // As the app does: a flag in a part of a split hunk counts only for
    // the chapter showing that part (the fixture splits only covers.py).
    const parts = (chapters[i]?.hunks ?? []).filter((h: any) => h.lines) as any[];
    const elsewhere = (n: any) => parts.length > 0 && parts.every((h) => h.file === n.file) && !parts.some((h) => h.lines[0] - 3 <= n.line && n.line <= h.lines[1] + 3);
    const on = notes.filter((n) => fs.has(n.file) && !elsewhere(n));
    return { mark: i === 0 && !resent ? "ok" : null, notes: on.filter((n) => !n.flag).length, unanswered: 0,
      attention: on.filter((n) => n.flag === "attention").length, caution: on.filter((n) => n.flag === "caution").length, context: on.filter((n) => n.flag === "context").length };
  }),
  line_anchors: () => notes.map((n) => ({ seq: n.seq, file: n.file, line: n.line, status: "current", in_diff: true })),
  list_decisions: () => [],
  wake_setting: () => ({ command: wakeCommand, needs_session: wakeCommand.includes("{session}") }),
  set_wake_command: (a) => { if (String(a.command).trim() && !confirm(`Let Threshold run this command?\n\n${a.command}`)) return false; wakeCommand = String(a.command).trim(); return true; },
  wake_review: () => {
    if (wakeParam === "fail") throw "couldn't run the wake command: No such file or directory (os error 2)";
    return wakeParam === "nothing" || wakeParam === "still" ? Date.now() - 61_000 : Date.now();
  },
  wake_status: () => ({ running: wakeParam === "still", exit_code: wakeParam === "exit" ? 127 : wakeParam === "still" ? null : 0, output: "zsh:1: command not found: claude\n" }),
  wake_stop: () => null,
  lab_setting: () => ({ available: labParam !== "none", on: labParam !== "none" && labOn }),
  set_lab_setting: (a) => { if (labParam === "none") throw "Pages that run scripts are only run on a Mac."; labOn = !!a.on; return null; },
  run_page: (a) => { if (!labOn) throw "Turn on Run pages' scripts in Threshold ▸ Settings… first."; (window as any).__ranPage = `${a.item}/${a.name}`; return null; },
  item_content: () => ({ kind: "text", text: LAB_PAGE, page: "data:text/html," + encodeURIComponent(LAB_PAGE.replace(/<script>.*<\/script>/, "")) }),
  mark_item: () => events,
  reveal_item: () => null,
  // Writes land in the fixture's own list, for as long as the page is open.
  post_note: (a) => {
    if (!String(a.text ?? "").trim() && !a.attachments?.length) throw "a note needs some text";
    for (const x of a.attachments ?? []) if (!images.has(x.path)) throw `${x.path} is not in this review's attachments folder`;
    events.push({ seq: events.length + 1, at_ms: Date.now(), from: "human", revision: "main...HEAD", kind: "note", text: a.text, file: a.file ?? null, line: a.line ?? null, line_content: a.lineContent ?? null, chapter: a.chapter ?? null, in_reply_to: a.inReplyTo ?? null, ...(a.attachments?.length ? { attachments: a.attachments } : {}) });
    return events;
  },
  // Attachments live in memory, by a made-up path like the real one.
  save_attachment: (a) => {
    if (!["image/png", "image/jpeg", "image/gif", "image/webp"].includes(a.mediaType)) throw `only PNG, JPEG, GIF and WebP images can be attached, not ${a.mediaType}`;
    const path = `/Users/you/.threshold/reviews/${REVIEW.replace(/\.jsonl$/, "")}.assets/${images.size + 1}.${a.mediaType.split("/")[1]}`;
    images.set(path, `data:${a.mediaType};base64,${a.data}`);
    return { path, media_type: a.mediaType };
  },
  attachment_image: async (a) => {
    const url = images.get(a.path);
    if (!url && String(a.path).startsWith(`/Users/you/.threshold/reviews/${REVIEW.replace(/\.jsonl$/, "")}.assets/`)) throw `${a.path} was not found`;
    if (!url) throw `${a.path} is not in this review's attachments folder`;
    // ?images' videos are recorded in the browser on first view, so the
    // fixture carries no video file.
    if (url.startsWith("record:")) {
      const got = await recordVideo(url.slice("record:".length));
      images.set(a.path, got);
      return got;
    }
    return url;
  },
  resolve_thread: (a) => {
    if (typeof a.seen !== "number") throw "resolve_thread needs the last message seen";
    events.push({ seq: events.length + 1, at_ms: Date.now(), from: "human", revision: "main...HEAD", kind: "resolved", thread: a.thread });
    return events;
  },
  answer_question: (a) => {
    if (!events.some((e) => e.seq === a.question && e.kind === "question")) throw "there is no such question in this review";
    if (!String(a.text ?? "").trim() && !a.attachments?.length) throw "an answer needs some text";
    if (typeof a.seen !== "number") throw "answer_question needs the last message seen";
    const note = events.length + 1;
    events.push({ seq: note, at_ms: Date.now(), from: "human", revision: "main...HEAD", kind: "note", text: a.text, in_reply_to: a.question, ...(a.attachments?.length ? { attachments: a.attachments } : {}) });
    events.push({ seq: note + 1, at_ms: Date.now(), from: "human", revision: "main...HEAD", kind: "settled", question: a.question, resolved_by: note });
    return events;
  },
  file_image: () => { throw "The preview has no images."; },
  file_text: (a) => {
    if (a.file === DOC_PATH) return DOC.trimEnd().split("\n");
    // ?cites: a file outside the change, and the new side of one in it.
    if (a.file === "stacks/storage.py") return STORAGE_PY;
    if (a.file === "stacks/covers.py") return COVERS_PY;
    return "";
  },
  // Nothing leaves the preview: what would have opened is listed on
  // window.__opened, for whoever is driving it.
  open_external: (a) => {
    if (!/^(https?:\/\/|mailto:)/i.test(a.url)) throw `Threshold only opens http, https and mailto links, not ${a.url}`;
    ((window as any).__opened ??= []).push(a.url);
    return null;
  },
  update_ready: () => null,
  phone_status: () => ({ enabled: false, machine: null, url: null, devices: [] }),
  native_notifications: () => false,
  // First run: the sample is the fixture's review, and nothing is installed.
  skill_status: () => skillState,
  install_skill: () => (skillState = "installed"),
  reveal_skill: () => null,
  start_sample: () => { sampled = true; return REVIEW; },
  set_archived: (a) => {
    const r = reviews.find((x) => x.path === a.path);
    if (r) r.archived = !!a.archived;
    return reviews;
  },
  // ?stack: every layer still waiting is approved, unless one was
  // rejected; a note for another layer is kept on window.__toLayer.
  approve_stack: () => {
    const layers = reviews.filter((r: any) => r.stack);
    const no = layers.find((r: any) => r.verdict === "rejected") as any;
    if (no) throw `Layer ${no.layer} (${no.title}) was rejected, so the stack can't be approved as a whole. Approve the other layers one by one if you mean to.`;
    for (const r of layers as any[]) if (!r.decided) { r.decided = true; r.verdict = "approved"; r.spoken++; }
    if ((reviews[0] as any).verdict === "approved") events.push({ seq: events.length + 1, at_ms: Date.now(), from: "human", revision: "main...HEAD", kind: "verdict", verdict: "approved", reason: "Approved with the whole stack (3 layers).", digest: "9c1d" });
    return reviews;
  },
  // ?stack=apart: the bottom layer was fixed and not merged up, so the
  // middle layer no longer sits on it.
  apart_parts: () => stackParam === "apart"
    ? [{ part: reviews[0].path, text: "This part no longer sits on “Add a storage client”." }]
    : [],
  // ?stack=hidden: the middle part starts from a merge with code in it
  // that no part's diff shows (the shape is a group's; the fixture's
  // stack stands in for one).
  // ?stack=between: the middle layer starts from the one below with a
  // commit on top that neither layer's diff shows.
  hidden_parts: () => stackParam === "hidden"
    ? [{ part: reviews[0].path, text: "“Move book covers into storage” starts from a merge of “Add a storage client” and “Add a placeholder cover” that isn't what git makes of them by itself. What it adds or takes away is in no part's diff.", conflicted: false }]
    : stackParam === "between"
    ? [{ part: reviews[0].path, text: "Layer 2 (Move book covers into storage) doesn't start where Layer 1 (Add a storage client) ends: a commit in between is in neither part's diff.", conflicted: false, stacked: true }]
    : [],
  hidden_view: async () => {
    await new Promise((r) => setTimeout(r, 200));
    const f = files.slice(0, 1);
    return { oid: "3f9e1c2b7a5d4c3b2a19087f6e5d4c3b2a190876", title: "Code in no part", author: "", date: "", repo: null, parents: 2,
      body: `${stackParam === "between" ? "In between: 9c1d2e3 Retry a failed upload once. " : ""}This is what the starting point has that ${stackParam === "between" ? "the part below by itself" : "merging the parts by themselves"} doesn't.`,
      diff: { files: f, summary: { ...summary, files_changed: f.length, lines_added: f.reduce((n, x) => n + x.additions, 0), lines_removed: f.reduce((n, x) => n + x.deletions, 0) }, source: null, pin: null, digest: "c1", repos: [] } };
  },
  note_to_layer: (a) => {
    const to = reviews.find((r: any) => r.path === a.to) as any;
    if (!to || !to.stack) throw "that review is not a layer of this stack";
    if (!String(a.text ?? "").trim()) throw "a note needs some text";
    ((window as any).__toLayer ??= []).push({ to: a.to, text: a.text, about: a.about });
    to.spoken++;
    return reviews;
  },
  // ?cites: the commits and pull requests Claude cites.
  cite_commits: (a) => {
    const known: Record<string, any> = {
      "0784f2b20": { oid: "0784f2b20e1d4c6a9b8f7e6d5c4b3a2918273645", title: "Business layer first pass", author: "Ada Lovelace", date: "2023-05-18T14:02:00+01:00", repo: null, parents: 1 },
      "504e57fc5": { oid: "504e57fc5a6b7c8d9e0f1a2b3c4d5e6f7a8b9c0d", title: "Move cover reads behind storage", author: "Grace Hopper", date: "2024-02-03T09:30:00Z", repo: null, parents: 2 },
      "aebfb4f74": { oid: "aebfb4f74c3d2e1f0a9b8c7d6e5f4a3b2c1d0e9f", title: "Drop the upload retry; storage retries itself", author: "You", date: "2025-11-20T16:45:00Z", repo: null, parents: 1 },
    };
    const out: Record<string, any> = {};
    for (const h of a.hashes ?? []) if (known[h]) out[h] = known[h];
    return out;
  },
  commit_view: async (a) => {
    await new Promise((r) => setTimeout(r, 200));
    const c = (handlers.cite_commits({ hashes: [a.hash] }) as Record<string, any>)[a.hash];
    if (!c) throw `${a.hash} isn't a commit in this review's repository.`;
    const f = files.slice(0, 2);
    return { ...c, body: "Covers were read straight from disk in three places. This puts them behind one function, so the storage move is one change later.\n\nSee #294 for the discussion.", diff: { files: f, summary: { ...summary, files_changed: f.length, lines_added: f.reduce((n, x) => n + x.additions, 0), lines_removed: f.reduce((n, x) => n + x.deletions, 0) }, source: null, pin: null, digest: "c0", repos: [] } };
  },
  cite_code: (a) => {
    const files: Record<string, string> = { "stacks/covers.py": "stacks/covers.py", "covers.py": "stacks/covers.py", "stacks/storage.py": "stacks/storage.py", "storage.py": "stacks/storage.py" };
    const defs: Record<string, any> = { cover_url: { file: "stacks/covers.py", line: 8 }, cover_key: { file: "stacks/covers.py", line: 4 }, Storage: { file: "stacks/storage.py", line: 4 }, "Storage.exists": { file: "stacks/storage.py", line: 11 }, "storage.Storage.url": { file: "stacks/storage.py", line: 8 }, "covers.cover_key": { file: "stacks/covers.py", line: 4 } };
    const paths: Record<string, string> = {};
    const names: Record<string, any> = {};
    for (const p of a.paths ?? []) if (files[p]) paths[p] = files[p];
    for (const n of a.names ?? []) if (defs[n]) names[n] = defs[n];
    return { paths, names };
  },
  github_remote: () => (citesParam === "nogithub" ? null : { owner: "acme", name: "stacks" }),
  github_issue: async (a) => {
    await new Promise((r) => setTimeout(r, 300));
    if (a.number === 294) return { number: 294, title: "Business layer first pass", author: "ada", date: "2023-05-18T10:00:00Z", kind: "pull", state: "merged", url: "https://github.com/acme/stacks/pull/294" };
    if (a.number === 320) return { number: 320, title: "Covers load slowly on the shelf page", author: "grace", date: "2024-01-29T08:00:00Z", kind: "issue", state: "open", url: "https://github.com/acme/stacks/issues/320" };
    throw "The network answered 403 before GitHub did, perhaps a proxy or firewall.";
  },
  delete_review: (a) => {
    const i = reviews.findIndex((x) => x.path === a.path);
    if (i < 0) throw "only a review in the inbox can be deleted";
    reviews.splice(i, 1);
    return reviews;
  },
};

const COVERS_PY = ["from stacks import storage", "", "", "def cover_key(book):", "    return f\"covers/{book.isbn}.jpg\"", "", "", "def cover_url(book):", "    return storage.url(cover_key(book))"];
const STORAGE_PY = ["\"\"\"The storage service the covers live in.\"\"\"", "import boto3", "", "class Storage:", "    def __init__(self, bucket):", "        self.bucket = bucket", "", "    def url(self, key):", "        return f\"https://{self.bucket}.example.com/{key}\"", "", "    def exists(self, key):", "        return key in self._index", "", "", "storage = Storage(\"stacks-covers\")"];

let nextId = 1;
// Listeners the app registered, by event name, so a preview can play a
// backend event: window.__emit("session-changed").
const callbacks = new Map<number, (e: unknown) => void>();
const listeners = new Map<string, number[]>();
(window as any).__emit = (event: string, payload: unknown = null) => {
  for (const id of listeners.get(event) ?? []) callbacks.get(id)?.({ event, id, payload });
};
(window as any).__TAURI_INTERNALS__ = {
  transformCallback: (cb?: (e: unknown) => void) => { const id = nextId++; if (cb) callbacks.set(id, cb); return id; },
  unregisterCallback: () => {},
  convertFileSrc: (p: string) => p,
  metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
  invoke: async (cmd: string, args: any) => {
    if (cmd === "plugin:event|listen") { listeners.set(args.event, [...(listeners.get(args.event) ?? []), args.handler]); return args.handler; }
    if (cmd.startsWith("plugin:")) return cmd.endsWith("is_permission_granted") ? true : null;
    const h = (empty && !sampled && fresh[cmd]) || handlers[cmd];
    if (!h) { console.warn("preview: no stub for", cmd, args); return null; }
    return structuredClone(await h(args ?? {}));
  },
};
(window as any).__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };

/** A two-second WebM of a colour fading across a card, recorded from a
 *  canvas: a stand-in for an agent's screen recording. */
async function recordVideo(colour: string): Promise<string> {
  const c = document.createElement("canvas");
  c.width = 480; c.height = 300;
  const g = c.getContext("2d")!;
  const rec = new MediaRecorder(c.captureStream(30), { mimeType: "video/webm" });
  const parts: Blob[] = [];
  rec.ondataavailable = (e) => parts.push(e.data);
  const done = new Promise<void>((r) => (rec.onstop = () => r()));
  rec.start();
  const t0 = performance.now();
  await new Promise<void>((resolve) => {
    const frame = () => {
      const t = Math.min(1, (performance.now() - t0) / 2000);
      g.fillStyle = "#222"; g.fillRect(0, 0, 480, 300);
      g.globalAlpha = t; g.fillStyle = colour; g.fillRect(40, 60, 400, 180); g.globalAlpha = 1;
      g.fillStyle = "#fff"; g.font = "28px sans-serif"; g.fillText(`credits fade ${Math.round(t * 100)}%`, 60, 160);
      if (t < 1) requestAnimationFrame(frame); else resolve();
    };
    frame();
  });
  rec.stop();
  await done;
  const blob = new Blob(parts, { type: "video/webm" });
  return await new Promise((r) => { const f = new FileReader(); f.onload = () => r(String(f.result)); f.readAsDataURL(blob); });
}
