---
name: threshold-review
description: Hand a committed change to the human for review in Threshold, a desktop review inbox, and stay with it until they decide — a brief and a narrative of the diff, flags on the lines that matter, answers to their notes, revisions, then acting on their verdict. Use before finalizing anything destructive or wide-reaching — a mass rename, a schema migration, a bulk delete, a dependency bump across many files, a force-push, a large refactor — and whenever the user asks to "review this in Threshold", "let me approve this first", or "show me the diff before you continue". Shows them the real diff instead of asking for permission in a line of chat.
---

# Reviewing a risky change in Threshold

Asking "shall I proceed?" in chat asks the user to approve a change they
cannot see. Threshold shows them the actual diff — every file, every hunk
— and writes their verdict to a file this session waits on.

## When to use this

Reach for it when a change is hard to reverse or too large to judge from a
sentence:

- a mass rename, a codemod, a bulk delete
- a schema migration, especially one dropping or rewriting columns
- a dependency bump touching many files
- deleting or rewriting files the user did not explicitly name
- anything the user has said they want to see before it lands

Do **not** use it for ordinary edits. A two-line fix reviewed through a
desktop app is friction, not safety. And it is not a substitute for the
normal confirmation rules: it replaces "approve this blind", not "ask
before doing something destructive".

## The flow

A review is a **conversation**, not a prompt. The transport is one
append-only JSONL file — the session log — that both you and Threshold
append to and watch. A verdict is the terminal event, not the only thing
the human can say.

**Every write and read goes through `threshold-log`**, the script beside
this file. Claude Code's copy is
`~/.claude/skills/threshold-review/threshold-log`; if this skill was
loaded from somewhere else, the script is in the same folder as this
file. It does the three things that are easy to get wrong by hand:

- `append` fills in `seq`, `at_ms` and `"from":"agent"`, so you write
  only the rest of the event.
- `read` prints every line from the reviewer or Threshold that you have
  not seen, numbered, and remembers how far you have read (the
  **cursor**, kept in `<log>.cursor`). Writing never moves it.
- `append` **refuses**, exit 3, while a line you have not read is
  waiting. A reviewer note that lands while you are busy can't be
  stepped over by your next batch of writes: read it, deal with it, then
  write. This can happen at any step, including your opening writes:
  Threshold adds its own line a few seconds after the log goes quiet.

**Commit to a branch first and hand over a two-commit range.** Threshold
renders a review by running `git diff` at the moment the human looks at
it, so a `revision` naming only one commit — `HEAD~3`, or nothing at all
— is compared against the working tree and moves every time anything on
disk does. A range like `main...HEAD` names two commits, and Threshold
**pins** the review to them as soon as it lands in the inbox — a few
seconds after your last write, whether or not anyone has opened it: from
then on it diffs those object ids, so the diff cannot change under the
reviewer however the branch moves afterwards.

A review it cannot pin still opens, with a warning across the diff and a
`review_unpinned` diagnostic in the log addressed to you. Fix it by
committing and sending a `revised` event with a two-commit range, not by
asking the human to read faster.

### 1. Write the brief and push it into the inbox

The brief is the point. The human is about to read a diff you already
understand; tell them what it is, what it implies, and what you are unsure
about. A review with no brief is the old two-button prompt again.

Threshold is an app the user leaves open. You do **not** launch it and do
not own its lifetime — you write a session log into the inbox and it
appears in their list:

```bash
SESSION=~/.threshold/reviews/$(date +%Y-%m-%d-%H%M%S)-$(basename "$PWD").jsonl
echo "$SESSION"     # remember it; every later step needs this literal path

~/.claude/skills/threshold-review/threshold-log append "$SESSION" '{"revision":"main...HEAD","kind":"brief","repo":"/absolute/path/to/repo","title":"Move book covers into storage","summary":"Covers move from a folder on the server into a storage service, and a one-off command moves the existing files. Pages show a placeholder when a cover is missing.","implications":["Irreversible: the command deletes each local cover once it is uploaded","Pages now depend on storage being reachable","I have not run the command against a full set of covers, which is worth a second look"]}'
```

The event is one line of JSON in single quotes. Leave out `seq`,
`at_ms` and `from`; the script refuses an event that has them.

**What you write for the reviewer is rendered as Markdown**: the brief's
`summary` and `implications`, a chapter's `summary`, and the `text` of a
note, flag or reply. Write the way you would in a pull request comment:
`code` in backticks, a fenced block for a snippet, a list for a list,
`**bold**` for the one thing not to miss, a full `https://` link for
anything the reviewer should open (it opens in their browser). Don't
wrap lines or draw lists by hand.

- Inside the JSON string a line break is `\n`, and the event is still
  one line. A line break in your text is kept as a line break.
- Put every identifier, file name and expression in backticks. Outside
  them, Markdown reads `__init__` as bold and `a*b*c` as italics.
- Cite a commit by its hash (7 or more characters, like `0784f2b20`)
  and a pull request or issue by its number (`#294`), bare or alone in
  backticks. Threshold links a hash git finds in the review's repo to
  that commit's diff, and `#294` to the repo's GitHub page, each with a
  preview on hover, so the reviewer can check your evidence in place.
  Write 9 or more characters of a hash: a prefix git finds ambiguous,
  one git doesn't have locally, a hash inside a path or a URL, and a
  hash of letters only stay plain text. Write `#294` or `PR#294`, not
  `acme/shop#294`.
- Point at code by its path from the repo's root, with a line where it
  helps: `api/serializers/utils.py:172`. Put a class, function or
  method name in backticks on its own (`DynamicFieldsModelSerializer`),
  and qualify one defined in several places by its module or type
  (`app.services.handle_changes`, `ProjectService.update`). A call,
  `render()` or `_gate_expect(project, project_in)`, counts as its
  function's name. Threshold links a path that names one file, and a
  name with exactly one definition, to the code, with a preview on
  hover. `module.name` means a function at the top of that module;
  `Type.name` a method in that type's body. If a qualified name could
  still be two definitions, give its path and line as well
  (`app/services/__init__.py:12`), which always links. A folder, a
  field or keyword argument such as `DynamicFieldsModelSerializer.only`
  (unless `only` is a method defined there), and any other piece of
  code stay plain.
- Each of the `implications` is one line: emphasis, code and links
  render in it, a list or a code block does not.
- Raw HTML is shown as text, and a task list (`- [ ]`) as plain
  bullets. A `title` and a `revised` event's `note` are plain text.
- Where a message is shown clipped (a list of threads, a notification)
  only its words are shown, so open with a sentence rather than a
  heading or a code block.

Text with a `'` or a backtick in it is awkward inside single quotes,
and double quotes make the shell run what is between backticks. Pass
the event through a quoted heredoc instead, which takes it as written:

```bash
~/.claude/skills/threshold-review/threshold-log append ~/.threshold/reviews/2026-09-10-143005-shop.jsonl "$(cat <<'EVENT'
{"kind":"reply","in_reply_to":2,"text":"It doesn't. `cover_url` asks once per card:\n\n```py\ncover = covers.cover_url(book)\n```"}
EVENT
)"
```

`repo` is required and must be absolute. The log has to be
self-describing: the user may open this review tomorrow, in an app you
never launched, long after your session has ended.

Name the file so it reads well in a list — a date and the repo, as above.
It is a heading, not an id.

**One review, one new file, never a path you have used before.** (Starting
the same review over is the exception: re-send it in its own log, as
*Re-sending a review* below describes.) Several
Claude sessions run on one machine, and a shared path cross-wires them:
both sessions wake on whichever event lands first, so one reads the
human's decision about the other's diff as approval of its own. That is a
fabricated approval and neither side can detect it. The timestamp in the
name is what keeps them apart, so let it be the current time rather than
copying a path from an earlier review or from this page.

`$SESSION` lives only inside the command that sets it — later steps run
as separate commands, where it is empty. Echo it, and carry the literal
path forward. Every snippet below shows one, and yours will differ.

Then **say in chat that a review is waiting**, and name it. The app shows
a count, but they may not be looking at it. They open it from the list,
so the name you gave the file is how they find it.

If Threshold is not running, say so rather than launching it. It is their
app, and a window appearing unbidden is worse than a sentence:

```bash
pgrep -f 'Threshold.app' >/dev/null || echo "Threshold isn't running — the review is waiting in ~/.threshold/reviews"
```

### 1b. Rebundle the diff into a narrative

For anything beyond a few hunks, follow the brief with a `bundle`:
chapters of hunks in the order that explains the change, rather than the
path order git happens to emit. The reviewer toggles between your reading
and the plain file view.

```bash
~/.claude/skills/threshold-review/threshold-log append ~/.threshold/reviews/2026-09-10-143005-shop.jsonl '{"revision":"main...HEAD","kind":"bundle","chapters":[{"title":"The new column and its constraint","summary":"The actual idea. Everything else follows from this shape.","hunks":[{"file":"migrations/003.sql","header":"@@ -0,0 +1,40 @@"}]},{"title":"Mechanical: 22 call sites","summary":"Rename only. Skim or skip.","hunks":[{"file":"src/db.rs","header":"@@ -14,7 +14,7 @@"}]}]}'
```

Get the hunk headers from `git diff <rev>` — the `@@ …` lines, verbatim,
paired with the file each belongs to. Verbatim means the whole line,
including any text git prints after the second `@@` (often the enclosing
function, as in `@@ -6,3 +6,8 @@ def load(path):`). Threshold compares
the whole string, and a header missing that text names a hunk that does
not exist.

**Binary files are welcome, and images are shown.** If a picture explains
the change better than prose (a rendered diagram, a screenshot, a
before/after), commit it and put it in the review. Threshold shows images
(PNG, JPEG, GIF, WebP, AVIF, SVG, BMP, ICO) from the review's own commits:
an added one on its own, and a changed one as before and after, side by
side. A Markdown file's relative images (`![overview](overview.png)`)
render inline, so a design doc and its figures read together. Other
binaries are listed but not shown.

**Links in a Markdown file open in the reviewer's browser.** A committed
write-up is the place for the preview URL, the pull request and the
ticket. A full `https://` or `mailto:` link opens when clicked, and so
does a bare URL that starts with its scheme or with `www.` (a bare
`example.com/docs` is not a link, and neither is `main.rs`). A relative link (`../src/foo.ts`) or an
anchor (`#usage`) is fine to keep, since it works wherever else the
file is read, but it does nothing in Threshold: when the reviewer needs
to find a file, say its path in words too. The same goes for links in
a brief, note or reply.

A binary file has no `@@` lines. Its one hunk is the line git prints for
it instead, verbatim:

```json
{"file":"docs/design/overview.png","header":"Binary files /dev/null and b/docs/design/overview.png differ"}
```

It counts toward coverage like any other hunk, so put each image in the
chapter it illustrates.

**Name every file by its real path**, even where `git diff` prints it in
quotes with octal escapes (`"b/caf\303\251.txt"`, for a name with an
accent or a tab): `"file":"café.txt"`. A header is copied as git prints
it, quotes and all. (A name whose bytes aren't UTF-8 has no plain
spelling; use it exactly as `git diff` prints it, without the `a/` or
`b/` inside the quotes.)

**Every hunk must be in a chapter** (marked generated files aside, see
below). Threshold audits this and shows the reviewer "10 of 13 hunks in
a chapter" in red, lists whatever you left out as its own section, and refuses to open on your narrative at all when
it is incomplete. That is deliberate: a tidy story about nine hunks that
wins approval for ten is the worst thing this tool could do. Account for
everything, including the boring parts — a chapter that says "mechanical,
skim this" is a real chapter and does that job honestly.

Chapters may overlap when a hunk genuinely serves two purposes.

**Generated files** (a built bundle, an API client made from a schema,
snapshots) go wherever they read best: beside the change that makes them
when they help explain it, otherwise in a chapter that says what
generated them and that they can be skimmed. Those the repo's
`.gitattributes` marks `linguist-generated` (check with
`git check-attr linguist-generated -- <path>`) are folded for the
reviewer, and are the one thing you may leave out of the chapters:
Threshold lists them after the last one, and doesn't count them as
missing. Still put one in a chapter when it helps explain the change, and
flag any line in it that matters: a flagged file starts open.

**Chapters are an order to read in, nothing more.** They aren't units to
build, merge or deploy, so arrange them only for the reader. Breaking the
change into smaller ones is a separate question: see *Splitting a
change*.

**Split a hunk when it holds two unrelated changes.** git joins changes
that sit within a few lines of each other into one hunk, so a new helper
and an unrelated table above it can come out as a single `@@`. Don't move
code to make git split it: give each chapter its part with `lines`, the
new-file line numbers of the changes that part takes, first and last,
inclusive.

```json
{"file":"src/amounts.py","header":"@@ -1,6 +1,40 @@","lines":[2,18]}
{"file":"src/amounts.py","header":"@@ -1,6 +1,40 @@","lines":[24,40]}
```

To number the lines, start from the `+N` in the hunk's header and count
down the hunk: an unchanged (space) or `+` line takes the next number, a
`-` line takes none. A removed line counts as being at the number of the
next line that isn't removed (the line the reader sees it next to), so a
part that takes `24` also takes lines removed just above new line 24. A
removal at the very end of the hunk counts one past the hunk's last line,
and when the header reads `+N,0` (nothing left on the new side, as with
`-U0`), git's `N` is the line above, so its removals count at `N + 1`.
A range may include unchanged lines, and parts may overlap; only the
changes in it matter.

One chapter can take several parts of the same hunk, when the lines
between them belong elsewhere.

The reviewer sees each part with a few unchanged lines around it, marked
as part of a hunk. Coverage counts changed lines for a split hunk: a
change no part takes is listed as "not in any chapter", and a part whose
range holds no change is reported like a hunk that isn't in the diff.
`threshold-log` refuses a `lines` that isn't two whole numbers, first no
greater than last.

A bundle is tied to its revision. **After a `revised` event, send a new
one**, or the reviewer is reading a narrative about code that has
changed. Flags mostly carry over (see 1c).

### 1c. Mark the lines that actually matter

Out of four hundred changed lines there are usually three that could
bite. You know which. Flag them when you push, so they are marked before
the reviewer has read anything — otherwise the only way to say it is
prose they read before they have seen any code.

```bash
~/.claude/skills/threshold-review/threshold-log append ~/.threshold/reviews/2026-09-10-143005-shop.jsonl '{"revision":"main...HEAD","kind":"note","file":"src/db.rs","line":142,"line_content":"    conn.execute(\"DROP TABLE ...\")?;","flag":"caution","text":"This is the irreversible one. Everything else in the change is additive."}'
```

`file` and `line` are the new-file path and line number, and
`line_content` is that line's text — the same anchoring as any note.

Copy `line_content` **verbatim** from the diff. Threshold compares it
against the line the flag lands on and drops the flag when they differ,
because a mark pointing confidently at code you never looked at is worse
than no mark. Get it wrong and your flag silently does not appear.

Three kinds, and no more:

| flag | means | use it for |
| --- | --- | --- |
| `attention` | the load-bearing line | the decision everything else follows from |
| `caution` | the risky one | irreversible, or the thing most likely to be wrong |
| `context` | looks odd, is not | the line that will otherwise cost a question |

**`context` is the one to reach for most.** It spends a sentence to save
the reviewer asking, and unlike the other two it does not cry wolf. Use
`caution` sparingly — flag five things as risky and none of them reads as
risky.

**Flags carry across revisions when git can follow the line.** After a
`revised` event, Threshold carries each flag to where git's diff says its
line went. A line that moved elsewhere or was rewritten can't be
followed, and its flag shows as made on older code. So after a revision,
flag again any line you still want marked, with the same words. A flag
sent again word for word (same file, `line_content`, kind and text)
shows once, so re-sending is harmless. Any other wording is a second
flag beside the first, and so is the same words on two identical lines
of one file: word those apart. A flag can't be withdrawn; if one is now
wrong, say so in a reply to it.

A flag is a pointer, not a question, so nothing is waiting on you after
you write one. The reviewer can reply to it, and it becomes an ordinary
thread.

### 1d. Read what Threshold says about it

Threshold checks a review once its log has been still for a few seconds,
without waiting for anyone to open it, and writes what it finds back
into the log as `"from": "threshold"`. Give it a moment, then read:

```bash
sleep 6; ~/.claude/skills/threshold-review/threshold-log read ~/.threshold/reviews/2026-09-10-143005-shop.jsonl
```

A `pinned` line is the review settling onto its commits and needs
nothing from you. A `diagnostic` does: fix it now, while the reviewer
may not have started, rather than after they have read a narrative that
leaves hunks out. If `read` finds nothing new after a few seconds,
Threshold is not running.

Threshold's lines take `seq` numbers too, which is why `append` counts
the lines in the file rather than assuming the next number is yours. If
the reviewer has already written something, `read` shows that too: deal
with it as in step 3.

### 2. Wait for them to say something

```bash
~/.claude/skills/threshold-review/threshold-log wait ~/.threshold/reviews/2026-09-10-143005-shop.jsonl
```

Run it in the background, with your own path. It returns when there is a
line past your cursor that is not yours (usually the reviewer, sometimes
Threshold reporting on a revision you pushed), and prints it the way
`read` does. A line that arrived before the wait started counts, so it
returns at once. Your own writes never wake it.

**Threshold shows that you're listening.** While `wait` (or
`wait-group`) runs, it keeps a file for you in `<log>.watchers/` beside
the log, and the reviewer sees "Claude is listening". When it returns,
it removes the file and records why: to read something new, or because
its time limit ran out. If it is killed, the file goes stale within 15
seconds. So the reviewer sees "Claude stopped listening" whenever no
`wait` is running: between dealing with a note and the next `wait`,
that is true, and it is why you start the next one promptly. With
`CLAUDE_CODE_SESSION_ID` set, the file is named by your session;
otherwise by host and process. Set `THRESHOLD_AGENT` to name yourself
there if you aren't Claude Code. The file also records your session and
the directory you run from, so that once you've stopped, the reviewer's
**Wake** can resume this same session. You don't manage these files.

**If you won't be waiting**, because the user said not to or your
session is ending, say so in chat before you stop: see *Say when you
stop watching* under Gotchas.

**Run one wait per log.** `wait` counts lines as read as soon as it
prints them, so its output is the only place they appear. When a
background wait finishes, read its output; that is what arrived.

**If the wait is killed**, by a time limit on background commands or
anything else, nothing it had not printed is lost: the cursor is in a
file, not in the command. Read whatever output it left, run `read` to
see whether anything else arrived, deal with it, then start `wait`
again. `wait <log> <seconds>` gives up by itself after that
long, with exit code 124, if you would rather choose the limit.

**If the review is deleted.** The reviewer can delete a review that
should never have existed (a test, the wrong repo). From then on
`wait`, `read` and `append` exit with code 5 and say the log is gone;
`append` won't write it back into being.
No verdict will come: stop waiting, tell the person you're working for
that the review was deleted, and don't push it again unless they ask.
If they do, start a new review with a new log name, as in step 1; the
deleted log's name stays refused.

### 3. Read what arrived, and respond in kind

`wait` has already printed what arrived, numbered by line. At any other
time, `read` prints whatever is unread:

```bash
~/.claude/skills/threshold-review/threshold-log read ~/.threshold/reviews/2026-09-10-143005-shop.jsonl
```

Deal with **every** line it printed, not just the newest. A reviewer
working through the diff often leaves several notes in one burst, and
each is its own thread.

**Say how far you've got.** `read` (and `wait`, which reads) tells the
reviewer by itself that you've picked up the notes it printed: it
appends one `{"kind":"ack","state":"seen","of":[<seqs>]}` line of yours
and says so, which is why your next `seq` skips one. Their notes show
👀 picked up. When a note will take more than a minute before you can
answer it (a code change, a search through the repo), say you're on it:

```bash
~/.claude/skills/threshold-review/threshold-log append ~/.threshold/reviews/2026-09-10-143005-shop.jsonl '{"kind":"ack","state":"working","of":[12]}'
```

A reply in the note's thread marks it ✓ done by itself, so if you reply
first ("good catch, fixing it") and then make the change, send
`"working"` for the note after the reply. If you dealt with a note
without replying (a revision covers it), send `"state":"done"` for it;
Threshold then counts it as answered and won't report it as skipped.
`of` lists the notes' `seq` numbers.

Once you have sent any ack in a review, a note of the reviewer's that
goes a minute unacknowledged tells them your `wait` may have stopped,
unless you have a note marked working. So start the next `wait` in the
background before long work, not after it.

- **`kind: "note"`** — a question or an annotation. `file`, `line` and
  `line_content` are set when it is attached to a line; `line_content` is
  how you find the code, since line numbers shift once you revise.
- **`attachments`** on a note (an answer to a question included) — images the reviewer dropped or pasted
  in, `[{"path":"/…/<log>.assets/<hash>.png","media_type":"image/png"}]`.
  Your own replies can carry images and videos the same way (see
  "Showing a picture or a recording" below).
  The path is absolute: **Read each image before you answer**, since it
  is often the whole point of the note (a screenshot of what they see).
- **`kind: "resolved"`** — the reviewer has settled the thread that
  `thread` names. Nothing to answer.
- **`kind: "settled"`** — the reviewer answered one of your questions
  (see *Asking the reviewer to decide*): the note just before it, which
  `resolved_by` names, is the answer. Act on it, and reply to that note
  saying what you will do.
- **`kind: "verdict"`** — the review is over. `verdict` is `approved` or
  `rejected`, `reason` is what they said, and `digest` is the SHA-256 of
  the diff they read.

Each line carries its `seq`, the value `in_reply_to` takes. Answer a note by appending a reply, quoting its `seq`:

```bash
~/.claude/skills/threshold-review/threshold-log append ~/.threshold/reviews/2026-09-10-143005-shop.jsonl '{"kind":"reply","in_reply_to":2,"text":"..."}'
```

If `append` refuses because something new arrived while you were
writing, `read`, answer that as well, and carry on. Never write the line
with `echo >>` to get around it: that is exactly the note that would
then sit unanswered.

If the right answer is a code change, **reply first**, saying what you
are about to change, **then make it** — amend the commit or add one, then announce
the new revision so the diff reloads under them. The reviewer sees the
answer straight away instead of a silent wait, and Threshold reports a
note left unanswered when a revision lands after it (`note_skipped`). The `revised`
event is what retires the pin, so send one even when the spec string is
unchanged: `main...HEAD` still reads `main...HEAD` after an amend, and
without the event Threshold goes on rendering the commit you replaced.

```bash
~/.claude/skills/threshold-review/threshold-log append ~/.threshold/reviews/2026-09-10-143005-shop.jsonl '{"kind":"revised","to":"main...HEAD","note":"dropped the cascade"}'
```

**Showing a picture or a recording in a reply.** When the answer is
about something on screen, show it: a screenshot, or a few seconds of
video from Playwright or shot-scraper, beats a paragraph describing
the screen. Copy each file in beside the log with `threshold-log
attach`, which prints what to list on your reply or note:

```bash
~/.claude/skills/threshold-review/threshold-log attach ~/.threshold/reviews/2026-09-10-143005-shop.jsonl /tmp/after.png
# {"path":"/Users/you/.threshold/reviews/2026-09-10-143005-shop.assets/3f9e…c2.png","media_type":"image/png"}
~/.claude/skills/threshold-review/threshold-log append ~/.threshold/reviews/2026-09-10-143005-shop.jsonl '{"kind":"reply","in_reply_to":2,"text":"Here it is after the fix.","attachments":[{"path":"/Users/you/.threshold/reviews/2026-09-10-143005-shop.assets/3f9e…c2.png","media_type":"image/png","caption":"the card at 1440px"}]}'
```

- **Types:** PNG, JPEG, GIF and WebP images (an animated one plays as
  it is), and WebM and MP4 videos, up to 20 MB each. `attach` reads the
  type from the file's first bytes and refuses anything else. Keep a
  video to a few seconds.
- **`caption`**, optional: one line shown under the thumbnail and the
  full-size view.
- **`poster`**, optional, for a video: a still image, attached the same
  way, shown as its thumbnail. Without one the thumbnail is its first
  frame. Full size, a video plays muted and looping, with controls.
- `attach` names the copy by its content and writes it under a hidden
  name first, so Threshold never shows half a file, and the copy lasts
  as long as the review even when `/tmp` is cleared. Attach before you
  append the event that names it.

`path` and `poster` must be absolute (no `~`) and inside that log's
own `<log without .jsonl>.assets/` folder; Threshold shows nothing from
anywhere else, and says so, and `threshold-log` refuses them. A file
that has gone missing shows as a tile with its path.

**Resolving a thread.** A thread that is settled can be folded away,
by either side:

```bash
~/.claude/skills/threshold-review/threshold-log append ~/.threshold/reviews/2026-09-10-143005-shop.jsonl '{"kind":"resolved","thread":2}'
```

`thread` is the `seq` of the note that opened the thread, or of any
message in it. Use it when you have done what the note asked: reply
saying what you did, send the `revised` event, then resolve. Never
resolve instead of replying, and don't resolve a question you only
answered: whether an answer settles it is the reviewer's call. Yours
shows to the reviewer as a claim ("claude says resolved") that they
confirm or reopen by replying, and the thread stays on their count of
open threads until they confirm. It only takes effect when yours is
the last message in a thread the reviewer has written in: you can't
resolve a note you haven't answered, or one of your own flags.

A `resolved` line from the reviewer (`"from":"human"`) means they are
satisfied with that thread and nothing more is needed there. Its
`thread` may be the `seq` of any message in the thread, not only the
first. Don't answer it: anything either side writes in a resolved
thread afterwards reopens it, a "thanks" included. Open
threads do not block a verdict: the reviewer may approve with a
question still open, so read every thread's last word before acting on
an approval.

**Asking the reviewer to decide.** When you need a decision from the
reviewer (how far to take a change, which of two designs, whether to
do something now or later), ask it as a `question` rather than inside
a reply, where it scrolls away and you are left pointing back at it by
`seq`. Threshold numbers questions Q1, Q2… in the order they appear in
the log, lists the open ones above the conversation, and counts them
above Approve.

```bash
~/.claude/skills/threshold-review/threshold-log append ~/.threshold/reviews/2026-09-10-143005-shop.jsonl '{"kind":"question","title":"Delete the local covers now, or in a follow-up?","text":"The upload has not run against a full set of covers.","options":["Now, as written","Keep them a week, delete in a follow-up"],"recommendation":"Keep them a week.","thread":7}'
```

- `title` is required: one line of plain text, the question itself.
- `options` (a list), `text` and `recommendation` are optional
  Markdown. Give a recommendation whenever you have one.
- `thread` is the `seq` of a message in the thread the question came
  up in, so each links to the other. Leave it out for a question about
  the review as a whole.
- Ask each decision once. Questions are for what blocks you or changes
  the work; a question you can answer by reading the code isn't one.

**Refer to a question by its number**, "Q2" or "Q2 (delete the covers
now?)", never by `seq`. `append` prints it when you ask one
(`wrote seq 12, question Q2`). It is the question's place among all the
`question` lines in the log, counting from 1, and it doesn't change
when the review is re-sent.

The reviewer answers a question in one of two ways:

- **In the question's own thread** (from the list): a `note` with
  `in_reply_to` set to the question's `seq`, followed by a `settled`
  event from them naming that note. The question is closed; act on
  the answer and reply to it.
- **Anywhere else**, in a note on another thread. Then it is yours to
  close: when a note answers an open question, settle it by pointing
  at that note:

```bash
~/.claude/skills/threshold-review/threshold-log append ~/.threshold/reviews/2026-09-10-143005-shop.jsonl '{"kind":"settled","question":12,"resolved_by":15}'
```

`question` is the question's `seq`, `resolved_by` the `seq` of the
reviewer's note that answered it, and then reply to that note saying
what you will do. Only a note from the reviewer can answer a question:
a `settled` that points at anything else (your own reply, a line that
isn't there) is ignored and the question stays open. If a question no
longer matters (you found the answer in the code, or the change no
longer needs it), withdraw it with
`{"kind":"settled","question":12,"withdrawn":true}`, and say why in a
reply to the question. Only settle a question by a note that really
answers it; when in doubt, ask in the question's thread. The reviewer
can also write in that thread without settling it, to ask you
something back: answer them there. The latest `settled`
line for a question is the one that counts. A question still open when
the review is re-sent stays in view, as an open thread does.

Each event must be a single complete line of JSON. That is what makes
concurrent appends safe, and what makes the line count equal the highest
`seq`; `append` refuses anything with a line break in it.

Then wait again. Loop until a verdict arrives.

### Making something to go alongside

Sometimes the reviewer needs more than the diff and your words: an
explanation they can look at, the thing running, the answer to "what
would happen if". Make it, and hand it over **alongside** the change. It
is listed under the chapters, has its own page and conversation, and is
never part of the diff or of what they approve.

It can be anything: a page of Markdown with pictures, a recording, a
table of timings, a script with what it printed, a whole small program
built to find something out. One file or a folder, in any layout. Pick
the form that shows it best and do no more than that.

Make one when they ask, or when you'd otherwise write three paragraphs
about something they could see. Most changes need none.

**Build it outside the repository**, in a scratch folder, so nothing of
it lands in the change. Then hand over the file or the folder:

```bash
~/.claude/skills/threshold-review/threshold-log add ~/.threshold/reviews/2026-09-10-143005-shop.jsonl /path/to/folder '{"title":"What happens when two uploads race","label":"Lab","chapter":"Uploading"}'
```

- `title` says what it shows, in plain words. `label` is your own word
  or two for what it is (Explainer, Proof, Lab, anything), or leave it
  out. `chapter` is the title of the chapter it is about, if it is about
  one.
- A folder opens on its README or index; name another file after the
  JSON to open on that. Markdown can show the folder's own images and
  videos, and link to its other files, by relative path. A web
  page is drawn in a frame with no scripts and no network: give it plain
  HTML and CSS, and put its styles, images and fonts in the folder and
  link to them by relative path. Draw a chart as SVG in the page.
  A link to the web opens in the reader's browser.
- A page that needs its scripts (a simulation, something to drag) can
  have them. Say in it which code it models, since it is your own model
  of the change, not the change itself. On a Mac the reviewer can
  choose **Run it**, which opens it
  in a window of its own. There it still has no network, no storage and
  no links out, and it can't fetch anything, not even its own files: put
  every script in the folder and load it with a `<script src>` by
  relative path, and put its data in a script too, not in a file it
  fetches. Make it read well
  without its scripts as well, since that is how it is shown until the
  reviewer runs it: put the answer for the default values in the page
  itself (a table, an SVG), and start the controls `hidden`, for the
  script to show.
- Every file in the folder goes, except `.DS_Store`. Leave out what can be rebuilt (`node_modules`, build output,
  caches) and anything secret. A file can be up to 20 MB.
- Say in it what it doesn't show. A recording of the one path that
  works is not proof of the others.

**When they ask for one**, the request is a `note` with `ask` on it, the
label for what they want, and its text says what it is about. Mark it
`working` before anything else, a revision included, make the thing, and `add` it with `"in_reply_to":<seq>`; that
answers the note. If you can't make it, or a sentence answers it better,
reply and say so.

**To replace one** you made, after a revision say, `add` the new version
with `"replaces":<seq of the one before>`. It keeps its place and its
conversation. Threshold marks anything made before the latest revision;
renew what would now mislead, asked or not, and leave the rest. One you
renew unasked needs no `in_reply_to`.

**A note with `on`** is about something you made: `item` is its `seq`,
and `file`, `line`, `content` or `at` (seconds into a video) say where.
Answer it like any note. An `itemmark` line is the reviewer marking one
read or flagging it. Nothing to answer.

### Re-sending a review

Sometimes a review has to start over: you reworked the change, or the
log has built up stale bundles and findings, and the reviewer would be
better served by a fresh read. **Re-send it in the same log, never as a
new file.** A new file is a second review: the reviewer sees two near
identical entries, a note left on the old one reaches nobody, and a
verdict can land on the copy you stopped watching.

Append a `revised` event with `"restart":true` (a JSON boolean; `append`
refuses anything else), then send the review again as in steps 1 to 1c:
a brief, a bundle and your flags.

Use a plain `revised` when you changed the code in answer to the
conversation and the reviewer should carry on reading where they are.
Use `"restart":true` when the review itself is starting over, and the
old narrative, flags and marks would only mislead.

```bash
~/.claude/skills/threshold-review/threshold-log append ~/.threshold/reviews/2026-09-10-143005-shop.jsonl '{"kind":"revised","to":"main...HEAD","restart":true,"note":"reworked: covers now upload in batches"}'
~/.claude/skills/threshold-review/threshold-log append ~/.threshold/reviews/2026-09-10-143005-shop.jsonl '{"revision":"main...HEAD","kind":"brief","repo":"/absolute/path/to/repo","title":"Move book covers into storage, in batches","summary":"…","implications":["…"]}'
```

From that line on, Threshold shows the review as it now stands. The
old brief, bundle, flags, chapter marks and findings fold into a
collapsed section the reviewer can open, and a verdict from before no
longer counts, as after any revision. A thread the reviewer has not
resolved stays in view, because their question still stands: answer it,
or Threshold reports it as `note_skipped`. Without a new brief, the last
one stands, and until your new bundle arrives the reviewer reads the
plain file view: the old narrative is not offered. Keep watching the same log; there is only one.

After a rejection, a re-send is for a change you reworked to meet the
reason, and only once the user has asked for the rework (the rejection
reason itself can be that). Never re-send the same diff.

### Sending a stack or a bundle

Several reviews that belong to one change go as a **group**. There are
two kinds, and either can hold the other:

- a **stack** is read and landed in order, each part building on the one
  before: a backend PR, then the frontend on top of it;
- a **bundle** is parts that don't depend on each other, in any order.

So a shared refactor with three features on top is a stack whose second
part is a bundle. If one of those features takes two steps, it is a
stack in that bundle. Use the shape the work has; don't force unrelated
parts into a line, and don't add levels it doesn't have. Keep it small
enough to take in at a glance. If it isn't, suggest landing some first.

**Send one review per part**, each in its own log with its own brief,
chapters and flags. A part's revision shows only its own change: from
what it builds on to itself. One that comes after a bundle starts from
a branch with the bundle's parts merged.

A stacked part starts exactly at the head of the part below. A commit
between the two (a fix on a branch in between) is in neither diff, so
Threshold shows it to the reviewer as code in no part, and tells you on
the group's log, naming the commits. Main merged in on the way doesn't
count. Move such a commit into a part: merge it into the part below
and `regroup`, or send the upper part again from the lower part's head,
as *Re-sending a review* says (`revised` with `"restart":true` and the
new range in `to`).

| Part | Builds on | Revision |
|---|---|---|
| Refactor | `main` | `main...refactor` |
| Passkeys | Refactor | `refactor...passkeys` |
| Remember me | Refactor | `refactor...remember-me` |
| Clean-up | both features | `features-merged...clean-up` |

**Then send the group, in a log of its own, last**, once every part's
brief is written (send the parts right after one another, since each is
listed by itself until the group arrives). It has a brief, whose
revision is everything together (here `main...clean-up`; for a bundle,
a branch with every part merged), then one `group` event naming the
parts' log files, which must be in the same folder:

```bash
L=~/.claude/skills/threshold-review/threshold-log; R=~/.threshold/reviews
$L append $R/2026-09-10-143010-signin.jsonl '{"revision":"main...clean-up","kind":"brief","repo":"/absolute/path/to/repo","title":"New sign-in","summary":"One shared refactor, two independent features, then a clean-up that needs both."}'
$L append $R/2026-09-10-143010-signin.jsonl '{"kind":"group","stack":["2026-09-10-143005-refactor.jsonl",{"title":"Features","bundle":["2026-09-10-143006-passkeys.jsonl","2026-09-10-143007-remember-me.jsonl"]},{"review":"2026-09-10-143008-clean-up.jsonl","wait_for":"30 days after the features ship, when old cookies have expired"}]}'
```

- The event has `stack` or `bundle`, a list of parts. A part is a log's
  file name, or an object: `{"review":"…"}` for a review with more to
  say, or `{"title":"…","summary":"…","stack":[…]}` (or `bundle`) for a
  group inside this one.
- `wait_for`, on a part: something other than the parts before it that
  has to happen first, in a few words. The reviewer sees it between the
  parts. Threshold can't tell when it has happened; you check that.
- `needs`, on a part: a list of file names elsewhere in the group that
  this also builds on, for the odd link the nesting doesn't show.
- To change the shape, append another `group` event with all of it.

The reviewer gets one entry in the inbox, an outline of the parts as
they fit together, and a page for the group with everything together as
one diff. The group's log has its own conversation, about the change as
a whole, and can have chapters and flags of its own.

**Watch every log at once.** In place of `wait`, run `wait-group` on any
of them. It reads each one with something new, under a `== <log>` line,
so you know which to answer in:

```bash
~/.claude/skills/threshold-review/threshold-log wait-group ~/.threshold/reviews/2026-09-10-143010-signin.jsonl
```

- **A note from another part.** Reading one part, the reviewer can write
  a note for another, or for the whole group. It arrives in that log as
  a note on the review as a whole, opening with a bold line naming the
  part it was written on and, if it was about a line, its `path:line`
  and a copy of that line. Fix it in the part it was sent to, and reply
  there.
- **Changing a part** changes what the parts built on it stand on. Merge
  the fix into those branches, and any branch that joins them, and no
  others. A join that then conflicts, or needs an edit, can't be settled
  there: see *Parts side by side must merge without your help*, below. Then send one command, which re-pins the parts whose commits
  moved, and the group:

  ```bash
  ~/.claude/skills/threshold-review/threshold-log regroup ~/.threshold/reviews/2026-09-10-143010-signin.jsonl "fixed the column name in the refactor, merged it up"
  ```

  Parts that didn't move keep their verdicts, so leave the branches of
  parts beside the fix alone. It writes nothing if any log has a line
  from the reviewer you haven't read; read that first. Until you
  regroup, Threshold tells the reviewer which part doesn't include the
  latest version of what it builds on. Then send new chapters for each
  review it revised, as after any `revised`.
- **Reworking a rejected part.** Change it, merge it up, and start that
  part over as *Re-sending a review* says: `revised` with
  `"restart":true`, a brief, chapters and flags. Then `regroup`, which
  takes care of the others and skips the one you just sent.
- **Parts side by side must merge without your help.** The branch that
  joins them (`features-merged` above) is in no part's diff: each part's
  diff stops before it, and the next one's starts after it. So whatever
  you write there, the reviewer never reads. It may hold only what git
  merges by itself, and that has to build and pass its tests as it is.
  Before sending the group, check three things. For two parts:

  ```bash
  git merge-tree --write-tree --name-only passkeys remember-me
  git rev-parse features-merged^{tree}
  ```

  `merge-tree` (git 2.38 or later) prints the merged tree's id and exits
  0 when they merge cleanly; it exits 1 when they conflict, listing the
  conflicted files after that id. The joining branch's tree must be that
  same id: if it isn't, something was written on the join by hand. Then
  build and run the tests on the joining branch: a clean merge can still
  break, say when one part renames a function the other calls. For three
  or more parts, make the joining branch with one `git merge` of each in
  turn, which must stop on no conflict, and check that no commit on it is
  your own (`git log --no-merges <base>..features-merged` lists only the
  parts' commits). Threshold makes the same check once the parts are
  pinned: a join that holds anything else is shown to the reviewer as
  code in no part, and reported to you on the group's log.

  If they conflict, or the merge needs any edit to build or pass (a
  regenerated file counts), they aren't independent: stack one on the
  other, rebasing the upper one onto the lower and fitting them together
  in its commits, so its diff holds that work. Which goes at the bottom
  depends on why the change was split: the part that can land sooner, or
  is less risky. If the reviewer agreed to them side by side, ask before
  restacking, as a `question` (see *Asking the reviewer to decide*):
  stacked, a rejection of the lower part holds back the upper one, which
  side by side it wouldn't.
- **When a fix stops parts merging cleanly** after you sent the group,
  ask the same question, then restack them the same way. A part whose
  base moved this way now stands on a different branch, so its range
  changes: send it again as *Re-sending a review* says (`revised` with
  `"restart":true` and the new range in `to`, then a brief, chapters and
  flags), likewise any part whose range named the old joining branch,
  then send the group's new shape and `regroup`. `regroup` alone keeps
  each part's old range.
- **Each part has its own verdict, and the group has none.** Check each
  digest against that part's own range, as in step 4. Approving several
  at once writes one verdict for each, with its own digest and the
  reason "Approved together with the rest (N at once).".
- **A rejection holds back what builds on it**, approved or not, and
  nothing else: don't ship those until it is reworked and approved. The
  parts beside it can still land. An approved part is ready once
  everything it builds on is approved and its `wait_for` has happened.
- **Land when the user has said to**, or once every part is decided.
  Merging one part into `main` early can change what the open reviews
  beside it show.
- **You're done watching** when every part has its verdict and no note is
  waiting for an answer, in the group's log or the review it was split
  from either. Those two get no verdict of their own.

You may meet an older kind of stack, with no group log: each layer's
brief has the same `"stack"` name and its own `"layer"` number from 1.
Threshold still shows those, and `wait-group` and `regroup` work on them.
Send new ones as a group.

### Splitting a change

The reviewer can ask you to break the change up. **Ask for a split…**
sends a note that opens "**Can this be split into smaller changes?**",
with anything they added under it; they may also just ask in a thread.

**Start from why they want it split.** The reason decides what the parts
are, and there are many:

- it's too much to read at once, or holds two ideas;
- a refactor or a rename hides the change that matters;
- one part is risky, or undecided, and the rest could land now;
- different people should review, or own, different parts;
- it has to go out in stages, with old and new running side by side.

If they said why, plan for that. If not, go by what makes this change
hard to take as one, and say what you assumed.

**Think in changes, not in pieces of the diff.** Ask how you would have
built this as a series. Don't start from the hunks, the files or the
chapters. The diff shows only where the code ended up; a good series may
pass through code it never shows:

- a first change that only reshapes the old code, so the next is small;
- a plain version first, which a later change rewrites half of;
- a stopgap that keeps things working until a later change removes it.

Normally the series ends at the change under review. If part of it should
be dropped, or done differently, propose that too.

**Parts needn't be in a line.** Some build on each other: a refactor,
then the feature on top. Some don't touch each other: three fixes that
happen to share a branch. Often it's both, one part first and the rest
fanning out from it. Say which in the plan, and don't invent an order for
parts that have none: independent parts can be reviewed and landed in any
order.

**First, reply with a plan, in the thread, and make no branches.** Trying
things out in a scratch folder is fine. Give the changes in order: what
each one is, why it stands on its own, and anything the reviewer needs to
know to choose, such as code that is only there for now, or what must
happen before the next can ship. Keep it as short as the change allows.
If it's better left whole, say that and why; don't invent parts to have
something to show.

Then ask whether to go ahead, as a `question` (see *Asking the reviewer
to decide*) whose `thread` is their request: its answer is the go-ahead.
Agreeing to one point in the thread isn't. If planning shows the change
itself should be different, ask that as its own question, and settle it
first. Start building only when both are answered.

**Once they agree, build it with your own git:**

1. Take the review's two commits from its log: `base` and `head` on the
   latest `"kind":"pinned"` line (per repo, under `repos`, when there are
   several). Don't use `HEAD` for either; where you are about to work it
   names something else. With no `pinned` line, resolve the review's own
   branch names to commits.
   Leave the reviewed branch and the checkout alone: work in a separate
   `git worktree`. Start each branch at the part it
   builds on, or at `base` if it builds on none.
2. Write each change and commit it, with the tests that belong to it.
   Build it and run the tests on its branch before starting the next. If
   one isn't meant to pass on its own, the plan should have said so.
3. Check that the parts together end where you agreed. With independent
   parts, merge them all into a scratch branch first, and run the tests
   there. That merge must need nothing from you: if it stops on a
   conflict, or needs an edit to build or pass, those parts aren't
   independent. Stack them instead (see *Sending a stack or a bundle*).
   If the plan you agreed had them side by side, ask the reviewer before
   you send the reviews, saying what changed and why. If they should add
   up to the change under review, this must print nothing and exit 0:

   ```bash
   git diff --exit-code <head from the pinned line> <last or merged branch>
   ```

4. Send one review per part, in new logs, and group them (see *Sending a
   stack or a bundle*): a stack where they build on each other, a bundle
   where they don't, one inside the other where it's both. On the
   `group` event, put `"split_from"` with the file name of the review you
   split. Threshold then sets that one aside in the inbox and links the
   two. If the parts add up to it, the group's revision can be its own.
   Every review's `repo` is the main checkout, not your worktree, and its
   revision names branches, not `HEAD`, so the reviews outlive the
   worktree. Each is a review of its own diff, with its own brief,
   chapters and flags. Say in its summary if some of it is only there for
   now, and which later change replaces it; otherwise the reviewer spends
   their time on code that is meant to go.
5. Reply in the thread that asked: name the group, and say what you
   built and tested, and how.

Don't push, open pull requests or deploy any of it on the strength of
the plan; the new reviews' verdicts decide that. Keep watching the first
review, with a `wait`, as well as the new ones, with a `wait-group`. (If
the first review is itself part of a group, also run `wait-group` on
that group.) From then on the change ships as the split or as the first
review, never both. If it ships as the split, the first review needs no
verdict. If the verdicts don't make clear which, ask.

If a note on one part changes where they end up, together they no
longer match the first review. Say so there, and what differs.

- **Someone else's PR.** Suggest the split, for the reviewer to take
  back to its author. Build nothing: it isn't your change to rewrite.
- **Part of a group.** Split that part only, and say in the plan how the
  parts built on it will move. Then send the group's shape again with the
  new parts where the old one was, instead of a new group.
- **A review across several repos.** A part is in one repo, so keep each
  part in one repo, send one group per repo, and say the order across
  them.

### One change across several repos

When one change spans repositories (a provider and its clients, say),
send **one review**, not one per repo, so a chapter can be one idea
across them. In the brief, put `repos` in place of `repo`: each repo's
`name` (unique, up to 40 letters, digits, `.`, `_` or `-`), its
absolute `repo` path and its own two-commit `revision`. Leave out the
brief's own `repo`; `threshold-log` refuses both. Set the event's
`revision` to one label for the whole review, used on every event as
usual; `main...HEAD` is fine when the repos share it.

```bash
~/.claude/skills/threshold-review/threshold-log append ~/.threshold/reviews/2026-09-10-143005-sign-out.jsonl '{"revision":"main...HEAD","kind":"brief","title":"Sign out everywhere","summary":"…","implications":["…"],"repos":[{"name":"provider","repo":"/abs/provider","revision":"main...HEAD"},{"name":"web","repo":"/abs/web","revision":"main...sign-out"}]}'
```

Every file in the review is under its repo's name. In a bundle, a hunk
names its repo and the file as `git diff` prints it in that repo, or
the joined path; both are the same hunk. With `repo`, `file` is the path
inside that repo, never the joined one (that names `web/web/…`, which
isn't in the diff). Everything else is as in that repo's own `git diff`:
a rename's new path, a deleted file's old path, and a binary file's
header copied verbatim (`Binary files /dev/null and b/docs/x.png differ`).

```json
{"repo":"web","file":"src/session.ts","header":"@@ -10,6 +10,9 @@"}
{"file":"web/src/session.ts","header":"@@ -10,6 +10,9 @@"}
```

Flags take the same `repo` and `file`; `repo` is always one of the
brief's names (it means nothing in a review of one repo). A reviewer's note on a line
arrives with `"repo"` and the file inside that repo. Every hunk of every
repo must be in a chapter, as usual. Threshold pins each repo; a
`revised` re-pins them all from the brief's revisions, so after amending
in any repo send one `revised` with the same label; every repo picks up
whatever its revision names by then. A `revised` doesn't change the
list: to change a repo's revision or the set of repos, re-send the
review with a new brief. A repo with no changes at its revision is
reported as `repo_diff_empty`.

**The verdict carries `digests`, not `digest`**: each repo's SHA-256 by
name. Check every one in its own repo before acting on an approval:

```bash
git -C /abs/provider diff main...HEAD | shasum -a 256   # must equal digests.provider
git -C /abs/web diff main...sign-out | shasum -a 256    # must equal digests.web
```

(`sha256sum` on Linux.) Its `digest` is null; that's expected here.

A repo missing from `digests`, or one that doesn't match, means the
approval isn't about what you would ship there: don't proceed; re-push.
A review across repos can't be part of a group.

### 4. The verdict

On **approved**, proceed, saying what you are proceeding with. On
**rejected**, stop and treat the reason as the instruction it is; a
`reply` to the verdict's `seq` can say what you'll do about it. Never
re-submit the same diff hoping for a different answer, and never work
around a rejection.

**Check the verdict's `digest` before treating it as authoritative.** It
is the SHA-256 of the diff the human actually had on screen. Checking
`revision` instead proves nothing — it is the same `main...HEAD` you sent,
whatever it now resolves to:

```bash
git diff main...HEAD | shasum -a 256   # must equal the verdict's digest
```

(`sha256sum` on Linux.) For a review across several repos, check each
of `digests` instead, as *One change across several repos* says. A mismatch means the code moved between the render they judged and now,
so the approval is not about what is in the tree. Re-push rather than
proceed. A verdict with no `digest` at all came from a review that could
not be pinned; treat it as covering only what the log says was reviewed
(a verdict with `digests` is a review across repos: check those).

## Gotchas

- **This skill can go stale.** `scripts/install.sh --check` in the
  Threshold repo also says whether `~/.claude/skills/threshold-review` is
  the repo's current skill; `scripts/install-skill.sh` updates it.
- **The app must be installed.** If
  `/Applications/Threshold.app` is missing or out of date
  (`scripts/install.sh --check` in the Threshold repo), install it with
  `scripts/install.sh`. This builds from HEAD and
  replaces the copy in `/Applications`; `npm run app:build` alone only
  writes to the workspace's `target/`.
- **Closing the window does not cancel a review.** The list is built from
  the inbox directory, so a review outlives both the window and you. If
  your session ends mid-review the user can still open it, read the whole
  conversation and decide — they simply get no further replies from you.
- **Say when you stop watching.** If you end before the verdict (the
  user said not to wait, or your session is ending), tell them in chat
  that notes, **Ask for…** and **Ask for a split…** in Threshold wait
  until they resume this session and tell you there's a note. Say how to
  resume it if you know (for example, your session's name or id), and
  give the log's path in case the session has lost track of it. When they
  do, run `read` on the log and deal with what arrived, as in step 3,
  then `wait` again. The reviewer may also have set Threshold to resume
  you itself, with **Wake**: you are then started with a short prompt
  naming the log, perhaps with no terminal attached. Do the same: `read`,
  answer in the review, then `wait`.
- **Answer promptly.** An unanswered annotation shows as "waiting for
  Claude…" in the UI. If you are going to be a while, say so in a reply.
- **A narrative is not a substitute for the brief.** The brief says what
  the change is and what it implies; chapters say how to read it.
- **A rejection is still logged.** Every decision is appended to
  Threshold's permanent log with its `source` and `digest`.
- **Threshold talks back in the log.** Besides `bundle_incomplete` and
  `bundle_phantom_hunks`, watch for `review_unpinned` (the diff can move
  while it is read — hand over a two-commit range), `pin_failed` (git
  could not resolve the spec), `pin_unreachable` (the pinned commits are
  gone, usually an amend without a `revised` event), `diff_drifted`
  (an unpinned diff changed mid-read), `repos_invalid` (a brief's
  `repos` has a bad or repeated name, a relative path or a bad
  revision: its `detail` says which) and `note_skipped` (you sent a
  revision or bundle past a reviewer note you never answered: its
  `detail` names the note's `seq`; answer it).
- **Empty diff, no review.** If the revision has no changes there is
  nothing to approve; check the diff is non-empty before you push, so the
  user is not handed an empty review. Threshold says so too, as
  `diff_empty`, but by then the review is already in their list.
