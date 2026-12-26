// A made-up review for previewing the UI in a browser: one repo, one
// change, a brief, a narrative, flags and a thread. Nothing here is read
// from disk. The change is the tour's sample (src-tauri/src/sample.rs).

const DIFF = `diff --git a/stacks/commands/move_covers.py b/stacks/commands/move_covers.py
new file mode 100644
index 0000000..b698c80
--- /dev/null
+++ b/stacks/commands/move_covers.py
@@ -0,0 +1,12 @@
+"""Copy every cover into storage, then delete the local file."""
+
+import os
+
+from stacks import settings, storage
+
+
+def run():
+    for name in sorted(os.listdir(settings.COVERS_DIR)):
+        path = os.path.join(settings.COVERS_DIR, name)
+        storage.put(f"covers/{name}", path)
+        os.remove(path)
diff --git a/stacks/covers.py b/stacks/covers.py
index 534e645..5346d21 100644
--- a/stacks/covers.py
+++ b/stacks/covers.py
@@ -1,11 +1,9 @@
-import os
+from stacks import storage
 
-from stacks import settings
 
-
-def cover_path(book):
-    return os.path.join(settings.COVERS_DIR, f"{book.isbn}.jpg")
+def cover_key(book):
+    return f"covers/{book.isbn}.jpg"
 
 
 def cover_url(book):
-    return f"/covers/{book.isbn}.jpg"
+    return storage.url(cover_key(book))
diff --git a/stacks/settings.py b/stacks/settings.py
index 8c09fbe..5c1bde6 100644
--- a/stacks/settings.py
+++ b/stacks/settings.py
@@ -1 +1,2 @@
 COVERS_DIR = "/var/stacks/covers"
+COVERS_BUCKET = "stacks-covers"
diff --git a/stacks/views.py b/stacks/views.py
index a766029..cb61ec3 100644
--- a/stacks/views.py
+++ b/stacks/views.py
@@ -1,5 +1,7 @@
-from stacks import covers
+from stacks import covers, storage
 
 
 def book_card(book):
-    return {"title": book.title, "cover": covers.cover_url(book)}
+    key = covers.cover_key(book)
+    cover = covers.cover_url(book) if storage.exists(key) else "/static/no-cover.svg"
+    return {"title": book.title, "cover": cover}
diff --git a/tests/test_covers.py b/tests/test_covers.py
index 845d6d4..7ee131f 100644
--- a/tests/test_covers.py
+++ b/tests/test_covers.py
@@ -1,5 +1,9 @@
-from stacks import covers
+from stacks import covers, views
 
 
 def test_cover_url_uses_the_isbn(book):
     assert covers.cover_url(book).endswith(f"{book.isbn}.jpg")
+
+
+def test_a_missing_cover_shows_the_placeholder(book_without_cover):
+    assert views.book_card(book_without_cover)["cover"] == "/static/no-cover.svg"
`;

// ?docs adds a Markdown file to the change, to see one rendered: links
// of every kind, a table and a code block.
export const DOC_PATH = "docs/covers.md";
export const DOC = `# Covers in storage

Book covers now live in a storage bucket. The [preview deployment](https://stacks-preview.example.com/books) shows
the placeholder on a book with no cover, and the change is [pull request 214](https://github.com/example/stacks/pull/214).

Questions go to <mailto:covers@example.com>, or see https://example.com/storage-runbook for the runbook.

## Where things are

- The key for a cover: [stacks/covers.py](../stacks/covers.py)
- The one-off command: see [Moving the files](#moving-the-files)

| setting | value |
| --- | --- |
| \`COVERS_DIR\` | \`/var/stacks/covers\` |
| \`COVERS_BUCKET\` | \`stacks-covers\` |
| \`COVERS_TIMEOUT\` | \`30\` |

## Moving the files

\`\`\`sh
python -m stacks.commands.move_covers
\`\`\`
`;
const DOC_DIFF = `diff --git a/${DOC_PATH} b/${DOC_PATH}
new file mode 100644
index 0000000..5d1c2aa
--- /dev/null
+++ b/${DOC_PATH}
@@ -0,0 +1,${DOC.trimEnd().split("\n").length} @@
${DOC.trimEnd().split("\n").map((l) => "+" + l).join("\n")}
`;
// ?docs=edited makes the file one that was already there, with one row
// of its table edited, one removed above the last, a few words of its
// opening paragraph changed, and the rest unchanged.
const DOC_LINES = DOC.trimEnd().split("\n");
const ROW = DOC_LINES.findIndex((l) => l.includes("COVERS_BUCKET"));
const DOC_EDIT_DIFF = `diff --git a/${DOC_PATH} b/${DOC_PATH}
index 5d1c2aa..7be0c11 100644
--- a/${DOC_PATH}
+++ b/${DOC_PATH}
@@ -3,2 +3,2 @@
-Book covers are kept on the server's own disk. The [preview deployment](https://stacks-preview.example.com/books) shows
-a broken image on a book with no cover, and the change is [pull request 214](https://github.com/example/stacks/pull/214).
+${DOC_LINES[2]}
+${DOC_LINES[3]}
@@ -${ROW - 2},6 +${ROW - 2},5 @@
 ${DOC_LINES[ROW - 3]}
 ${DOC_LINES[ROW - 2]}
 ${DOC_LINES[ROW - 1]}
-| \`COVERS_BUCKET\` | \`covers\` |
+${DOC_LINES[ROW]}
-| \`COVERS_REGION\` | \`eu-west-1\` |
 ${DOC_LINES[ROW + 1]}
`;
const docsParam = typeof location !== "undefined" ? new URLSearchParams(location.search).get("docs") : null;
const withDocs = typeof location !== "undefined" && new URLSearchParams(location.search).has("docs");

type Line = { kind: "context" | "added" | "removed"; content: string };
type File = { old_path: string | null; new_path: string | null; status: string; hunks: { header: string; lines: Line[] }[]; additions: number; deletions: number; generated?: boolean };

export function parse(diff: string): File[] {
  const files: File[] = [];
  let f: File | null = null;
  for (const raw of diff.split("\n")) {
    if (raw.startsWith("diff --git")) {
      f = { old_path: null, new_path: null, status: "modified", hunks: [], additions: 0, deletions: 0 };
      files.push(f);
    } else if (!f) continue;
    else if (raw.startsWith("new file")) f.status = "added";
    else if (raw.startsWith("--- ")) f.old_path = raw === "--- /dev/null" ? null : raw.slice(6);
    else if (raw.startsWith("+++ ")) f.new_path = raw.slice(6);
    else if (raw.startsWith("@@")) f.hunks.push({ header: raw.replace(/^(@@[^@]*@@).*$/, "$1"), lines: [] });
    else if (f.hunks.length && raw !== "" || (f.hunks.length && raw === "")) {
      const h = f.hunks[f.hunks.length - 1];
      if (raw.startsWith("+")) { h.lines.push({ kind: "added", content: raw.slice(1) }); f.additions++; }
      else if (raw.startsWith("-")) { h.lines.push({ kind: "removed", content: raw.slice(1) }); f.deletions++; }
      else if (raw.startsWith(" ")) h.lines.push({ kind: "context", content: raw.slice(1) });
    }
  }
  return files;
}

export const REPO = "/Users/you/code/stacks";
export const REVIEW = "2026-10-28-101500-stacks.jsonl";
export const files = parse(withDocs ? DIFF + (docsParam === "edited" ? DOC_EDIT_DIFF : DOC_DIFF) : DIFF);
// ?generated adds a lock file and an API client that .gitattributes marks
// as generated, in no chapter.
if (typeof location !== "undefined" && new URLSearchParams(location.search).has("generated")) {
  const lines = (n: number, of: (i: number) => string) => Array.from({ length: n }, (_, i) => `+${of(i)}`).join("\n");
  files.push(...parse(`diff --git a/client/api.gen.ts b/client/api.gen.ts
new file mode 100644
--- /dev/null
+++ b/client/api.gen.ts
@@ -0,0 +1,80 @@
${lines(80, (i) => `export const endpoint${i} = "/api/${i}";`)}
diff --git a/poetry.lock b/poetry.lock
--- a/poetry.lock
+++ b/poetry.lock
@@ -10,1 +10,2 @@
 [[package]]
+name = "boto3"
@@ -90,1 +91,2 @@
 [[package]]
+name = "s3transfer"
`).map((f) => ({ ...f, generated: true })));
}
const path = (f: File) => f.new_path ?? f.old_path ?? "";
const hunk = (file: string, i = 0) => ({ file, header: files.find((f) => path(f) === file)!.hunks[i].header });

export const chapters = [
  { title: "Covers come from storage", summary: "The idea: a cover is a key in storage, not a file on this server.", hunks: [hunk("stacks/covers.py"), hunk("stacks/settings.py")] },
  { title: "Pages cope with a missing cover", summary: "A placeholder instead of a broken image, and a test for it.", hunks: [hunk("stacks/views.py"), hunk("tests/test_covers.py")] },
  { title: "Moving the files", summary: "A one-off command, and the irreversible part.", hunks: [hunk("stacks/commands/move_covers.py")] },
  ...(withDocs ? [{ title: "The write-up", summary: "Where the preview and the pull request are.", hunks: files.find((f) => path(f) === DOC_PATH)!.hunks.map((_, i) => hunk(DOC_PATH, i)) }] : []),
];

const rev = "main...HEAD";
let t = Date.parse("2026-10-28T10:15:00Z");
const at = () => (t += 60_000);
export const events: any[] = [
  { seq: 1, at_ms: at(), from: "agent", revision: rev, kind: "brief", repo: REPO, title: "Move book covers into storage",
    summary: "Book covers move from a folder on the server into a storage service. Pages show a placeholder when a cover is missing, and a one-off command moves the existing files.",
    implications: ["Irreversible: the command deletes each local cover once it is uploaded", "Pages now depend on storage being reachable", "I have not run the command against a full set of covers, which is worth a second look"] },
  { seq: 2, at_ms: at(), from: "agent", revision: rev, kind: "bundle", chapters },
  { seq: 3, at_ms: at(), from: "threshold", revision: rev, kind: "pinned", base: "3f9e1c2b7a", head: "a71d0b4e19", digest: "9c1d…" },
  { seq: 4, at_ms: at(), from: "agent", revision: rev, kind: "note", file: "stacks/commands/move_covers.py", line: 12, line_content: "        os.remove(path)", flag: "caution", text: "This is the irreversible one: each local cover is deleted once it is uploaded." },
  { seq: 5, at_ms: at(), from: "agent", revision: rev, kind: "note", file: "stacks/covers.py", line: 9, line_content: "    return storage.url(cover_key(book))", flag: "attention", text: "Every cover URL now comes from here." },
  { seq: 6, at_ms: at(), from: "agent", revision: rev, kind: "note", file: "stacks/settings.py", line: 2, line_content: "COVERS_BUCKET = \"stacks-covers\"", flag: "context", text: "Read once at startup, like COVERS_DIR above it." },
  { seq: 7, at_ms: at(), from: "human", revision: rev, kind: "note", file: "stacks/views.py", line: 6, line_content: "    cover = covers.cover_url(book) if storage.exists(key) else \"/static/no-cover.svg\"", text: "Doesn't this ask storage about every book on every page?" },
  { seq: 8, at_ms: at(), from: "agent", revision: rev, kind: "reply", in_reply_to: 7, text: "Once per book card, yes. A page shows twenty at most and `storage.exists` is a cached lookup, so it costs a few milliseconds." },
  { seq: 9, at_ms: at(), from: "human", revision: rev, kind: "note", text: "What happens to a cover uploaded while the command runs?" },
];

// ?acks: Claude says how far it has got with the reviewer's notes. A
// follow-up it is working on, the general question seen; ?acks=unseen
// has the follow-up picked up and the general question left long enough
// to look unwatched.
const acksParam = typeof location !== "undefined" ? new URLSearchParams(location.search).get("acks") : null;
if (acksParam !== null) {
  events.push({ seq: 10, at_ms: at(), from: "human", revision: rev, kind: "note", in_reply_to: 8, text: "And when storage is down?" });
  events.push({ seq: 11, at_ms: at(), from: "agent", revision: rev, kind: "ack", state: "seen", of: [10] });
  // Unseen: nothing is being worked on, so a note written after Claude
  // started acking, and left alone, goes red.
  if (acksParam === "unseen") events.push({ seq: 12, at_ms: at(), from: "human", revision: rev, kind: "note", text: "And the covers already in the bucket?" });
  if (acksParam !== "unseen") {
    events.push({ seq: 12, at_ms: at(), from: "agent", revision: rev, kind: "ack", state: "working", of: [10] });
    events.push({ seq: 13, at_ms: at(), from: "agent", revision: rev, kind: "ack", state: "seen", of: [9] });
  }
}

// ?prose rewrites the conversation the way agents and reviewers really
// write it: Markdown in the brief, a chapter summary, a flag, a note and
// a reply, to see each surface render it.
if (typeof location !== "undefined" && new URLSearchParams(location.search).has("prose")) {
  const brief = events[0];
  brief.summary = "Book covers move from a folder on the server into a **storage service**. Pages show a placeholder when a cover is missing, and a one-off command (`stacks.commands.move_covers`) moves the existing files.\n\nPreview: https://stacks-preview.example.com/books";
  brief.implications = ["**Irreversible:** `os.remove(path)` runs once each cover is uploaded", "Pages now depend on storage being reachable ([runbook](https://example.com/storage-runbook))", "I have *not* run the command against a full set of covers"];
  chapters[0].summary = "The idea: a cover is a **key** in storage (`covers/<isbn>.jpg`), not a file on this server.\n\n- `cover_key` names it\n- `cover_url` asks storage for its address";
  events[3].text = "This is the **irreversible** one. Each local cover is deleted once it is uploaded:\n\n```py\nstorage.put(f\"covers/{name}\", path)\nos.remove(path)  # no undo\n```";
  events[6].text = "Doesn't this ask storage about *every* book on every page?\n\nI'd expect something like:\n\n```py\ncover = covers.cover_url(book) or PLACEHOLDER\n```";
  events[7].text = "**Once per book card, yes.** Two things keep it cheap:\n\n1. A page shows twenty cards at most.\n2. `storage.exists` is a cached lookup, see [the storage docs](https://example.com/storage#exists) or `../stacks/storage.py`.\n\n| call | cost |\n| --- | --- |\n| `exists` (cached) | ~0.1 ms |\n| `exists` (cold) | ~4 ms |\n\n> So a cold page costs about 80 ms, once.\n\nA long line that must scroll, not wrap:\n\n```sh\npython -m stacks.commands.move_covers --source /var/stacks/covers --bucket stacks-covers --concurrency 8 --dry-run --verbose\n```\n\n<b>Raw HTML</b> stays as text.";
  events[8].text = "What happens to a cover uploaded *while* the command runs?\nSecond line, written on its own line.";
}

// ?unread: the thread on views.py:6 is long, and read up to UNREAD_SEEN,
// so its last two replies are new. window.__arrive() adds two more and
// tells the app, as a reply landing while you read would.
export const unreadParam = typeof location !== "undefined" && new URLSearchParams(location.search).has("unread");
export let UNREAD_SEEN = 0;
if (unreadParam) {
  const said = [
    ["human", "How is the lookup cached? Per process, or shared between workers?"],
    ["agent", "Per process. Each worker keeps its own index of keys, filled on first use and refreshed every five minutes. With four workers that is four copies of a few thousand short strings, well under a megabyte."],
    ["human", "And a cover uploaded in between? Does a page show the placeholder for up to five minutes?"],
    ["agent", "It would, on the workers that haven't refreshed yet. The upload path adds the key to the index of the worker that handled it, so the uploader sees it at once; the others catch up within five minutes. For covers that seemed acceptable, but I can make the miss path ask storage directly before falling back."],
    ["human", "Do that, but only on a miss, so the common case stays cheap."],
    ["agent", "Done in the revision: a miss asks storage once, and adds the key if it is there. A real miss still costs one request per card, so a page full of books with no covers would make twenty. I've added a test for both paths."],
    ["human", "Twenty requests for a shelf with no covers is fine. What about the shelf page itself, which shows a hundred?"],
    ["agent", "The shelf page uses the same card, so a hundred misses would be a hundred requests. Two options: cap the direct asks per page, or remember misses for a minute. I lean towards remembering misses: it bounds the cost without a page-shaped rule in the storage layer."],
    ["human", "Remember misses for a minute, then."],
    ["agent", "Will do. One question before I change it: should a remembered miss be cleared when that cover is uploaded, or is a minute's wait acceptable for a cover someone has just added?"],
    ["agent", "Thinking about it more: the upload path already writes to the worker's index, so clearing the remembered miss there costs nothing. I'll do that unless you'd rather not."],
  ];
  let after = 8;
  for (const [from, text] of said) {
    const seq = events.length + 1;
    events.push({ seq, at_ms: at(), from, revision: rev, kind: from === "agent" ? "reply" : "note", in_reply_to: after, text });
    after = seq;
  }
  // Everything up to the reviewer's last message has been read.
  UNREAD_SEEN = events.length - 2;
  (globalThis as any).__arrive = () => {
    for (const text of ["Pushed the change: a remembered miss is cleared by the upload that fills it, and expires after a minute otherwise.", "Tests for both are in `tests/test_covers.py`."]) {
      const seq = events.length + 1;
      events.push({ seq, at_ms: Date.now(), from: "agent", revision: rev, kind: "reply", in_reply_to: seq - 1, text });
    }
    (globalThis as any).__emit?.("session-changed", 0);
  };
}

// ?resolved: Claude has marked the answered thread resolved, and the
// reviewer has resolved their own general question.
if (typeof location !== "undefined" && new URLSearchParams(location.search).has("resolved")) {
  events.push({ seq: 10, at_ms: at(), from: "agent", revision: rev, kind: "resolved", thread: 7 });
  events.push({ seq: 11, at_ms: at(), from: "human", revision: rev, kind: "resolved", thread: 9 });
}

// ?questions: Claude raised three decisions it needs. Q1 came up in the
// thread about storage lookups, Q2 is about the whole change, and Q3 it
// withdrew. The reviewer answered nothing yet.
if (typeof location !== "undefined" && new URLSearchParams(location.search).has("questions")) {
  const n = () => events.length + 1;
  events.push({ seq: n(), at_ms: at(), from: "agent", revision: rev, kind: "question", thread: 8, title: "Cache the cover URL per page, or per book?",
    text: "Both stay well under the page budget. They differ in what happens when a cover is replaced.",
    options: ["**Per page:** one `storage.exists` per card, a replaced cover shows at once", "**Per book, for an hour:** fewer lookups, a replaced cover can take an hour to show"],
    recommendation: "Per page. It is what the code does now, and nothing reported slow pages." });
  events.push({ seq: n(), at_ms: at(), from: "agent", revision: rev, kind: "question", title: "Delete the local covers in this change, or a later one?",
    options: ["In this change, as written", "Keep them for a week, then delete in a follow-up"], recommendation: "Keep them for a week. The upload can't be checked against a full set of covers before it runs." });
  events.push({ seq: n(), at_ms: at(), from: "agent", revision: rev, kind: "question", title: "Rename COVERS_DIR while we're here?" });
  events.push({ seq: n(), at_ms: at(), from: "agent", revision: rev, kind: "settled", question: events.length, withdrawn: true });
}

// ?images: the reviewer sent a screenshot with a question, and Claude
// answered with one of its own. The preview's stub holds the pictures.
export const PREVIEW_IMAGES: Record<string, string> = {};
if (typeof location !== "undefined" && new URLSearchParams(location.search).has("images")) {
  const dot = (c: string) => `data:image/svg+xml;base64,${btoa(`<svg xmlns="http://www.w3.org/2000/svg" width="320" height="200"><rect width="320" height="200" fill="${c}"/><text x="20" y="110" font-size="28" fill="#fff">screenshot</text></svg>`)}`;
  const dir = `/Users/you/.threshold/reviews/${REVIEW.replace(/\.jsonl$/, "")}.assets`;
  PREVIEW_IMAGES[`${dir}/a1.png`] = dot("#3367d6");
  PREVIEW_IMAGES[`${dir}/b2.png`] = dot("#2e7d32");
  const n = () => events.length + 1;
  events.push({ seq: n(), at_ms: at(), from: "human", revision: rev, kind: "note", text: "The placeholder renders like this on the book page. Is that the intended size?", in_reply_to: null, attachments: [{ path: `${dir}/a1.png`, media_type: "image/png" }] });
  events.push({ seq: n(), at_ms: at(), from: "agent", revision: rev, kind: "reply", text: "No, it should fill the card. Here it is after the fix:", in_reply_to: events.length, attachments: [{ path: `${dir}/b2.png`, media_type: "image/png" }, { path: `${dir}/missing.png`, media_type: "image/png" }] });
  // Claude shows a scroll effect as a short recording: one video with a
  // poster, one with only its first frame, and a captioned still.
  PREVIEW_IMAGES[`${dir}/c3.webm`] = "record:#d97706";
  PREVIEW_IMAGES[`${dir}/d4.webm`] = "record:#7c3aed";
  PREVIEW_IMAGES[`${dir}/c3-poster.png`] = dot("#92400e");
  events.push({ seq: n(), at_ms: at(), from: "human", revision: rev, kind: "note", text: "Does the credits block still fade in when you scroll to it?", in_reply_to: null });
  events.push({ seq: n(), at_ms: at(), from: "agent", revision: rev, kind: "reply", text: "Yes. Recorded in the browser after the change, at 1440 and at phone width:", in_reply_to: events.length, attachments: [
    { path: `${dir}/c3.webm`, media_type: "video/webm", caption: "1440px: fades in over 2s", poster: `${dir}/c3-poster.png` },
    { path: `${dir}/d4.webm`, media_type: "video/webm", caption: "390px: same fade" },
    { path: `${dir}/b2.png`, media_type: "image/png", caption: "where it settles" },
    { path: `${dir}/e5.mp4`, media_type: "video/mp4", caption: "deleted since" },
  ] });
}

// ?cites: Claude backs a claim with commits and pull requests. Two of
// the hashes are in the repo, one isn't; #294 is a merged pull request,
// #320 an open issue, and #508 has no preview (the network, not GitHub,
// refused it). A third reply cites qualified names and a call. ?cites=nogithub: the repo
// isn't on GitHub, so no number links.
export const citesParam = typeof location !== "undefined" ? new URLSearchParams(location.search).get("cites") : null;
if (citesParam !== null) {
  const n = () => events.length + 1;
  events.push({ seq: n(), at_ms: at(), from: "agent", revision: rev, kind: "reply", in_reply_to: 9, text: "Only three commits in history touch the upload path: 0784f2b20 (2023-05-18, 'Business layer first pass', #294) added it, 504e57fc5 (#320) moved it behind `storage`, and 051dde87d (#508) is the one I can't find locally. Your own `aebfb4f74` removed the retry. Not a hash: 20230518, defaced, img/a1b2c3d4e5.png, #c0ffee." });
  events.push({ seq: n(), at_ms: at(), from: "agent", revision: rev, kind: "reply", in_reply_to: 9, text: "The lookup goes through `cover_url` (stacks/covers.py:9), which calls `cover_key`. Whether a cover exists is asked of `Storage` in stacks/storage.py:11, which this change doesn't touch. `ModelSerializer` isn't defined here, and `exclude = (\"covers\",)` and `only=` are just code; e.g. nothing else." });
  events.push({ seq: n(), at_ms: at(), from: "agent", revision: rev, kind: "reply", in_reply_to: 9, text: "Qualified: `Storage.exists` and `storage.Storage.url` are methods of the class; `covers.cover_key(book)` is the call that builds the key. `Missing.url` is defined nowhere, and the folder `stacks/` and `print(\"hi\")` stay code." });
}

export const reviews = [
  { path: REVIEW, title: "Move book covers into storage", repo: REPO, revision: rev, decided: false, last_at_ms: t, events: 9, spoken: 8, archived: false },
  { path: "2026-10-28-091200-stacks.jsonl", title: "Rename Member.email_address to email", repo: REPO, revision: rev, decided: false, last_at_ms: t - 3_600_000, events: 4, spoken: 3, archived: false },
  { path: "2026-10-27-162000-docs.jsonl", title: "Rewrite the onboarding guide", repo: "/Users/you/code/docs", revision: rev, decided: false, last_at_ms: t - 70_000_000, events: 6, spoken: 6, archived: false },
  { path: "2026-10-27-110500-stacks.jsonl", title: "Bump Django to 5.2", repo: REPO, revision: rev, decided: true, last_at_ms: t - 90_000_000, events: 5, spoken: 4, archived: false },
];

// ?presence=listening|two|busy|away: who is listening to the review, as
// its agents' waits say. The second review always has someone listening,
// to see the inbox's mark beside one that doesn't.
const presenceParam = typeof location !== "undefined" ? new URLSearchParams(location.search).get("presence") : null;
if (presenceParam !== null) {
  const left = (why: string, ago: number) => ({ listening: 0, agents: [], left_at_ms: Date.now() - ago, left_because: why, session: "8f3c2a1e-preview" });
  Object.assign(reviews[0], {
    presence:
      presenceParam === "two" ? { listening: 2, agents: ["Claude Code"], left_at_ms: null, left_because: null }
      : presenceParam === "busy" ? left("read", 40_000)
      : presenceParam === "away" ? left("stopped", 4 * 60_000)
      : { listening: 1, agents: ["Claude Code"], left_at_ms: null, left_because: null },
  });
  Object.assign(reviews[1], { presence: { listening: 1, agents: ["Claude Code"], left_at_ms: null, left_because: null } });
}

// ?resent: the reviewer rejected the first version, and Claude reworked
// it and re-sent the review in place. The settled thread and the old
// flags go into the history; the unanswered question (9) stays in view.
if (typeof location !== "undefined" && new URLSearchParams(location.search).has("resent")) {
  const n = () => events.length + 1;
  events.push({ seq: n(), at_ms: at(), from: "human", revision: rev, kind: "resolved", thread: 7 });
  events.push({ seq: n(), at_ms: at(), from: "human", revision: rev, kind: "verdict", verdict: "rejected", reason: "Upload in batches, and keep the local file until the batch is confirmed." });
  events.push({ seq: n(), at_ms: at(), from: "agent", revision: rev, kind: "revised", to: rev, restart: true, note: "reworked: uploads in batches" });
  events.push({ ...events[0], seq: n(), at_ms: at(), title: "Move book covers into storage, in batches", summary: "Covers now upload in batches of fifty, and a local file is deleted only once its batch is confirmed.",
    implications: ["Irreversible once a batch is confirmed: its local covers are deleted", "Pages now depend on storage being reachable"] });
  reviews[0].title = "Move book covers into storage, in batches";
  events.push({ ...events[1], seq: n(), at_ms: at() });
  events.push({ ...events[3], seq: n(), at_ms: at(), text: "Still the irreversible one, but it now runs only after the batch is confirmed." });
}

// ?split: git put the covers.py import tidy-up and the key rename in one
// hunk, and the narrative splits it, putting each part in the chapter it
// belongs to. ?split=gap leaves the imports out, to see a part of a hunk
// that no chapter claims.
export const splitParam = typeof location !== "undefined" ? new URLSearchParams(location.search).get("split") : null;
if (splitParam != null) {
  chapters[0].hunks[0] = { ...hunk("stacks/covers.py"), lines: [4, 9] } as any;
  if (splitParam !== "gap") {
    chapters.push({ title: "Tidying the imports", summary: "`os` and `settings` are no longer used here; `storage` is.", hunks: [{ ...hunk("stacks/covers.py"), lines: [1, 3] } as any] });
  }
}

// ?stack: the review is the middle layer of a three-layer stack, each
// layer pinned on the head of the one below. ?stack=rejected has the
// bottom layer rejected; ?stack=apart has it fixed and not merged up, so
// the middle layer no longer sits on it; ?stack=approved has it approved.
export const stackParam = typeof location !== "undefined" ? new URLSearchParams(location.search).get("stack") : null;
if (stackParam != null) {
  const name = "Covers into storage";
  const bottom = { path: "2026-10-28-100000-storage-client.jsonl", title: "Add a storage client", repo: REPO, revision: "main...storage-client", decided: false, last_at_ms: t - 600_000, events: 6, spoken: 5, archived: false,
    stack: name, layer: 1, verdict: null as string | null, pin: { base: "0a1b2c3d4e", head: stackParam === "apart" ? "3f9e1c2b7b" : "3f9e1c2b7a" } };
  if (stackParam === "rejected" || stackParam === "approved") { bottom.decided = true; bottom.verdict = stackParam; }
  Object.assign(reviews[0], { stack: name, layer: 2, revision: "storage-client...move-covers", pin: { base: "3f9e1c2b7a", head: "a71d0b4e19" } });
  const top = { path: "2026-10-28-103000-drop-covers-dir.jsonl", title: "Drop the covers folder setting", repo: REPO, revision: "move-covers...drop-covers-dir", decided: false, last_at_ms: t - 120_000, events: 4, spoken: 3, archived: false,
    stack: name, layer: 3, verdict: null, pin: { base: "a71d0b4e19", head: "5e6f7a8b9c" } };
  reviews.splice(1, 0, bottom as any, top as any);
}

// ?repos: one review across two repositories. The server's files are under
// `server/`, and a web client's change under `web/`; the second chapter
// takes a hunk from each. Each repo is pinned on its own.
export const reposParam = typeof location !== "undefined" && new URLSearchParams(location.search).has("repos");
export const REPOS = [
  { name: "server", repo: REPO, revision: rev },
  { name: "web", repo: "/Users/you/code/stacks-web", revision: rev },
];
if (reposParam) {
  const WEB_DIFF = `diff --git a/src/BookCard.tsx b/src/BookCard.tsx
index 1c2d3e4..5f6a7b8 100644
--- a/src/BookCard.tsx
+++ b/src/BookCard.tsx
@@ -4,7 +4,8 @@ export function BookCard({ book }: Props) {
   return (
     <div className="book-card">
-      <img src={book.coverUrl} alt="" />
+      {/* The server sends a placeholder when the cover is missing. */}
+      <img src={book.coverUrl} alt="" loading="lazy" />
       <h3>{book.title}</h3>
     </div>
   );
`;
  for (const f of files) {
    if (f.old_path) f.old_path = `server/${f.old_path}`;
    if (f.new_path) f.new_path = `server/${f.new_path}`;
  }
  const web = parse(WEB_DIFF).map((f) => ({ ...f, old_path: `web/${f.old_path}`, new_path: `web/${f.new_path}` }));
  files.push(...web);
  for (const c of chapters) for (const h of c.hunks) h.file = `server/${h.file}`;
  chapters[1].hunks.push({ file: "web/src/BookCard.tsx", header: web[0].hunks[0].header });
  for (const e of events) {
    if (e.kind === "note" && e.file) e.file = `server/${e.file}`;
    if (e.kind === "pinned") { delete e.base; delete e.head; }
  }
  events[0] = { ...events[0], repo: undefined, repos: REPOS, title: "Covers from storage, server and web" };
  Object.assign(reviews[0], { title: "Covers from storage, server and web", repo: null, repos: REPOS.map((r) => r.name) });
}
