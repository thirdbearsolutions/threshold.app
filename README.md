# Threshold

A desktop inbox where a coding agent hands a human a change to review, and
the two of them talk it through before it lands.

An agent that has finished something risky or wide-reaching usually asks
"shall I proceed?" in a line of chat, which asks the human to approve a
change they cannot see. With Threshold the agent commits the work and
writes a review into an inbox: a brief saying what the change is and what
it implies, the diff arranged into chapters in the order that explains it,
and flags on the few lines that matter. The human reads the real diff,
asks questions on any line, and gets answers and revisions back in the
same place. The review ends with an approval or a rejection, which names
the exact diff it is about.

The same review works for a change the agent didn't write. Point it at a
colleague's pull request and it reads the branch and hands it to you the
same way: a brief, chapters, flags, and what it couldn't work out from
the code. You start the PR with a map instead of a file list.

## How a review works

A review is one append-only JSONL file in `~/.threshold/reviews/`, the
**session log**. The agent writes to it, Threshold writes to it, and both
watch it. There is no socket, server or API between them: an agent that
can append a line to a file and read one back can use Threshold. The app
lists every log in the directory as its inbox, so a review outlives the
window and the agent's session alike.

Every line is one event:

```json
{"seq":1,"at_ms":1757255400000,"from":"agent","revision":"main...HEAD","kind":"brief","repo":"/path/to/repo","title":"Move book covers into storage","summary":"…","implications":["Irreversible: each local cover is deleted once it is uploaded","…"]}
```

`seq` is one greater than the highest in the file. `from` is `agent`,
`human` or `threshold`. `revision` records which version of the change
the event was written against. The kinds:

| kind | from | what it is |
| --- | --- | --- |
| `brief` | agent | What the change is and what it implies. Opens the review and names the repo (or, with `repos`, several repos by name). |
| `group` | agent | In a group's own log: the reviews it is made of, as a stack or a bundle. Sent again to change it. |
| `bundle` | agent | The narrative: chapters of hunks, or parts of hunks, in the order that explains the change. |
| `note` | either | A comment, on a line, a chapter or the whole review. An agent's note with a `flag` marks a line before anyone has read it. |
| `reply` | agent | An answer to a note. |
| `revised` | agent | The code changed; the diff under review moves. With `"restart":true`, the agent re-sent the review in place. |
| `pinned` | threshold | The review's revision resolved to two commits. |
| `diagnostic` | threshold | A problem with what the agent sent. |
| `resolved` | either | A thread is settled. It stays settled until someone says more in it. |
| `question` | agent | A decision the agent needs from the reviewer, numbered Q1, Q2… in log order, with options and a recommendation. |
| `settled` | either | A question is settled: answered by the note it names, or withdrawn. |
| `chaptermark` | human | The reviewer has been through a chapter. Progress, not approval. |
| `ack` | agent | How far the agent has got with the notes it names: `seen`, `working` or `done`. `threshold-log read` sends `seen` by itself. |
| `verdict` | human | `approved` or `rejected`, with a reason and the digest of the diff on screen (for a review across repos, `digests`: one per repo). The last event. |

The agent's side of all this, with every command it needs, is the
[`threshold-review` skill](skills/threshold-review/SKILL.md), with
`threshold-log`, the script it runs to append to a log and read what is
new. The script keeps the agent's read position in a `<log>.cursor` file
beside the log and refuses to append while a line from the reviewer or
Threshold is unread, so a note written while the agent is busy can't be
skipped. Install it for Claude Code, or give both files to any agent that
can run shell commands.

## Reading a review

Open a review from the inbox. The agent's brief comes first, then the
diff:

- **Narrative or files.** The agent's chapters, in its order, or the
  plain per-file view git would give you. Toggle between them. Threshold
  checks that every hunk is in a chapter and shows the count in red when
  one is missing. It will not open on a narrative that leaves something
  out, so you can't approve hunks you weren't shown. When git has put two
  unrelated changes in one hunk, the agent can split it by new-file line
  (`"lines": [first, last]` on the hunk reference) and give each chapter
  its part; every changed line still has to be in some chapter.
- **Generated files.** A file the repo's `.gitattributes` marks
  `linguist-generated`, as GitHub reads it, is folded to its name and
  size in the review's diff, with a button to show it. Shown, it is a
  file like any other: comment on its lines as usual. One with a flag or
  a note on a line starts open. The agent may leave these out of its
  chapters; they are then listed under *Generated files*, after the last
  chapter, and don't count as missing. The attributes are those of the
  commit under review. The verdict still covers these files.
- **Flags.** The agent marks the lines that matter as `attention` (the
  load-bearing line), `caution` (the risky one) or `context` (looks odd,
  is not). A flag whose quoted text no longer matches its line is
  dropped rather than pointed at code the agent never looked at. Flags
  follow their line through a revision when git can, and one the agent
  sends again word for word is shown once.
- **Notes and threads.** Comment on any line, on a chapter, or on the
  review as a whole. The agent replies in a thread, and notes made
  against older code say so rather than silently re-anchoring. A note
  follows its line through an amend when the line is still there. A
  thread with replies you haven't read opens at the first of them,
  under a **New** rule, wherever you last left it.
- **Re-sending.** When the agent starts over, it re-sends the review in
  the same log rather than writing a second one, so the inbox keeps one
  entry and there is one place to write. The conversation starts again
  from the new brief. The old narrative, flags, chapter marks, findings
  and any verdict fold into a collapsed *Before Claude re-sent this
  review* at the top of the conversation. A thread you haven't resolved
  stays in view.
- **Resolving a thread.** When a thread is settled, resolve it: it folds
  to one line beside its code and in the conversation, and the review
  shows how many threads are still open, in the contents list and
  above Approve. The count informs and never blocks: you can approve
  with a question open. The agent can mark a thread resolved too, which
  shows as its claim (dashed, "claude says resolved") and stays on
  your count until you agree.
  Saying more in a resolved thread reopens it.
- **Seen, working on it, done.** On the Mac, each of your notes in a thread shows
  how far the agent has got with it: 👀 picked up once its
  `threshold-log` has read it, ⋯ working on it when it says so, ✓ done
  once it replies in the thread (or says so). A thread waiting on it
  says the same in a line under it. Once an agent has acknowledged
  anything in a review, a note that goes a minute without being picked
  up, while the agent isn't working on another, says so in red: its
  `wait` may have stopped, or its session ended. That is a guess, for
  an agent on an older skill; see *Who is listening*.
- **Who is listening.** While an agent's `threshold-log wait` (or
  `wait-group`) runs on a review, it keeps a file for itself in
  `<log>.watchers/`, touched every two seconds, and on the way out
  writes when and why it stopped. The head of the conversation says
  **Claude is listening** (or **2 agents listening**), or **Claude
  stopped listening 4 min ago**, adding *to work on what you sent* when
  it left to act on a note (for up to 15 minutes), or *to work on another
  part* in a group. Agents are counted by session. An agent that sets
  `THRESHOLD_AGENT` is called by that name. The line sits above the
  box for a message to the whole review. The inbox marks reviews someone is
  listening to, and the phone shows the same line. A note nobody is
  listening for says so at once, instead of after a minute. A file
  untouched for 15 seconds belongs to a wait that was killed, and is
  cleared. Nothing of this is in the log, and an agent on an older
  skill writes no files: then Threshold says nothing about it, and
  guesses as above.
- **The agent answers only while it is running.** Threshold never starts
  an agent by itself. If its session has ended, because it handed the
  review over and stopped there, a note, **Ask for…** or **Ask for a
  split…** waits until you resume that session and tell it there's a
  note in Threshold. It then reads the log and carries on. The dialogs
  say so, and so does a note that has waited a minute, in a review
  where the agent has never said it picked anything up.
- **Wake.** You can give Threshold one command to do that resuming for
  you, in Settings (**Wake command**; empty, and so off, by default).
  Then a review nobody is listening to shows **Wake** beside the line
  that says so (on the desktop, never on the phone). Pressing it runs
  the command once, with your login shell, from the folder the agent's
  session belongs to (Claude Code's project directory, which its wait
  recorded, else where the wait ran). `{session}`, `{log}`, `{repo}`
  and `{cwd}` in it stand for the agent's session (the
  `CLAUDE_CODE_SESSION_ID` its wait recorded), the review's file, its
  repository and that folder, each one word inside quotes or not
  (inside `$( )` or backticks, write `"$THRESHOLD_LOG"` and so on
  instead); they are also in its environment as
  `THRESHOLD_SESSION`, `THRESHOLD_LOG`, `THRESHOLD_REPO` and
  `THRESHOLD_CWD`. For example
  `claude --resume {session} -p "There is a note for you in Threshold,
  in {log}. Read the review and answer it."`. That runs Claude Code
  with no terminal, using only the tools your Claude Code settings
  already allow (it needs `threshold-log`, at least). It reads the
  review, answers, and waits for more as the skill says, until its turn
  ends. The session id comes from Claude Code's `CLAUDE_CODE_SESSION_ID`;
  another agent has one only if it exports that variable itself. A note never wakes
  anything by itself; only the button does, and only one run at a time
  per review: while the command runs, the line offers **Stop it**,
  which ends it and everything it started. A run outlives Threshold if
  you quit. If the command fails, the line says so as soon as it ends,
  with what it printed; if nothing starts listening or writes in the
  review within a minute, it says that, and whether the command is
  still running. A woken agent works with nobody watching, and on a
  colleague's PR it reads text you didn't write: let it do only what
  you'd let it do unattended. The command is kept in
  `~/.threshold/wake-command`, and a new one takes effect only after a
  dialog from the system shows it and you allow it, so the app's page
  decides when it runs, never what. A command that
  uses `{session}` is offered only when the agent's wait recorded one,
  which takes the current threshold-review skill. The login shell runs
  in the agent's folder, so anything your shell does on entering a
  folder (a `.envrc`, say) runs too.
- **Claude's questions.** When the agent needs a decision, it asks it
  as a question rather than burying it in a reply. Questions are
  numbered Q1, Q2… and listed above the conversation: each with where
  it came up, a link to its answer once there is one, and a box to
  answer it there, which settles it. The agent settles a question you
  answered elsewhere by pointing at that note, or withdraws it. A thread
  shows the questions raised in it, and the count of open ones sits
  above Approve. Like threads, they inform and never block.
- **Commits and pull requests in the conversation.** When the agent
  backs a claim with a commit hash or a `#294`, it becomes a link. A
  hash git finds in the review's repo (any of them, across repos) shows
  the commit's title, author and date on hover, and opens its diff,
  read-only, over the review on a click (a merge, against its first
  parent). `#294` or `PR#294` opens that pull request
  or issue on GitHub, in the repo the review's repo is a clone of
  (its `upstream`, else `origin`, else its only GitHub remote; in a
  review across repos, only when they all share one), and on hover shows its title,
  author, date and state. `#294` links whenever the repo is on GitHub;
  whether it exists is only asked on hover. A private repo's preview
  needs the `gh` command-line tool signed in; Threshold uses its token
  only to ask api.github.com. When there's no preview, the card says
  why only as far as the answer shows it: single sign-on only when
  GitHub says so, and an answer from something between Threshold and
  GitHub, such as a proxy, as that. A hash git doesn't know, or one that is ambiguous,
  stays plain text, and so does `#294` in a repo that isn't on GitHub.
- **Files and definitions in the conversation.** A file path the agent
  writes, with or without a line (`api/serializers/utils.py:172`, or
  just `utils.py` when only one file ends that way), links to that file
  at the revision under review. So does a name in backticks with exactly
  one definition there, found with `git grep` (prose files such as
  `.md` are left out). A definition is a line that reads `class`, `def`,
  `function`, `fn`, `func`, `fun`, `struct`, `enum`, `trait`,
  `interface`, `type`, `module` or `object` and the name, after
  modifiers like `export` or `pub(crate)`; a Go method
  (`func (s *Store) Save`); a Kotlin extension (`fun Shelf.reindex`,
  which is `Shelf`'s `reindex`); a top-level `const`, `let`, `var` or `val`
  binding (`export const getProject = …`); or, in JavaScript,
  TypeScript, Java, C#, C, C++, Objective-C, Dart and Groovy, a method
  written `getProject(id) {` with the `{` on the same line (in the C
  family and Java, after a return type or modifier; C++'s
  `void Shelf::reindex(int from) {` counts as `Shelf`'s). A name may be
  qualified by its module or its type, `app.services.handle_changes`,
  `ProjectService.update` or `Store::save`: it links when exactly one
  definition sits at the top level of that module's file
  (`app/services.py`, `app/services/__init__.py`, `index.ts`, `mod.rs`,
  or any file of a Go package's folder) or directly in that type's
  body, or in an object bound at the top of a file
  (`export const http = { get() { … } }` gives `http.get`). A call names its
  function, `render()` and `_gate_expect(project, project_in)` alike.
  Hovering shows a few lines around
  the line, or the definition's first lines. A click goes to the line in
  the diff when the diff shows it, and otherwise opens the file,
  read-only, at that line. A name defined nowhere or more than once, a
  folder such as `frontend/src`, and a fragment like `only=` or
  `print("hi")` stay plain inline code.
- **Images in the conversation.** Drop or paste a screenshot (PNG,
  JPEG, GIF or WebP) into any comment box and it goes with the message:
  saved beside the review's log in `<log>.assets/`, named by its hash,
  with its path on the note so the agent can open it. Images show as
  thumbnails under the message and full size on a click. The agent can
  attach images the same way, and short videos too (WebM or MP4, an
  animated PNG, GIF or WebP plays as it is), each with an optional
  caption and, for a video, a poster still; `threshold-log attach`
  copies a file in. A video's thumbnail is its poster or first frame,
  and full size it plays muted and looping, with controls. ← and →
  step through a message's attachments. Threshold shows only files in
  that folder, whatever path a log names, and a missing one as a tile
  with its path.
- **Markdown in the conversation.** The brief, chapter summaries, notes,
  flags and replies are rendered as Markdown, whoever wrote them: lists,
  code blocks, tables, links. Raw HTML is shown as text. A clipped
  preview shows the words alone.
- **Markdown and images.** A changed Markdown file is rendered, with the
  changed blocks marked (an edited table row is tinted in place), and its
  relative images inline. Inside an edited paragraph, list item or table
  cell, the words that are new are highlighted and the words that went
  are struck through, so a small edit reads as one. Changed images
  are shown, before and after. A web or mail link in a rendered file
  opens in your browser, however you activate it; a path into the repo
  or an anchor does nothing. Threshold's own window never navigates
  anywhere. A right click on a passage of a rendered file is about its
  source line, as in the diff: its first changed line (in a code block,
  of code), else the first the diff shows. **Comment** there opens the file as a diff at that
  line. A passage the diff doesn't show is about the chapter, and the
  menu says so, with **Show as diff**.
- **Finding.** **⌘S** (Edit ▸ Find in Review…) searches the whole
  review: every line of the diff, and what has been said about it (the
  brief, chapter summaries, notes, flags, replies and Claude's
  questions), or either one
  alone. **Whole token** matches an identifier on its own, so
  `product_ids` doesn't find `visible_product_ids`; case counts only
  when you type a capital. Hits are listed under their file or thread
  and marked in the diff and the conversation (not inside a Markdown
  file shown rendered); Enter steps to the next, which opens its line,
  thread or chapter. The count is of lines and messages, not of
  matches within them.
- **The facts.** File and line counts, whether anything is deleted, and
  whether a test file is touched.
- **Mark chapters** as you go, then **Approve** or **Reject**. A
  rejection needs a reason, and the agent treats it as an instruction.
- **Asking for a split.** **Ask for a split…**, under the chapters, asks
  the agent how to break the change into smaller ones. Say what you're
  after if you like: easier to review, the refactor before the feature,
  part of it landed now. It isn't a way of sorting hunks or chapters; a
  later change can rework an earlier one. The agent replies with a plan
  and makes nothing until you agree, then sends the changes back to
  review as [a stack or a bundle](#stacks-and-bundles). The review they
  came from is set aside in the inbox, unchanged, and each links to the
  other. On someone else's pull request it only suggests the split.

- **Asking for something to look at.** **Ask for…**, or a right click on
  a line, a chapter, a message or selected text, asks the agent to
  explain it, show it working or try it out. See
  [Alongside the change](#alongside-the-change).

Reviews can be archived. An archived review that should never have
existed, a test or one sent to the wrong repo, can be deleted for good
from the Archived list: **Delete…** names it and asks first, and warns
when it has no verdict yet. Its log, images, watchers folder and archive line go; an
agent still waiting on it is told the review is gone, once it has the current threshold-review skill. **History** shows
every past verdict and what it was about.

## Alongside the change

An agent can hand over more than the diff: an explanation with
pictures, a recording of the thing running, an experiment with its code
and outputs. Each is a folder of files of any type, listed under
**Alongside it**, below the chapters. It is not part of the change, and
the verdict doesn't cover it.

- **Asking for one.** The menu asks the agent to explain something, show
  it working, try it in a lab, or make something else. You can add a
  note, and see exactly what the agent is told.
- **Reading it.** Text, code, tables, images and video are shown in the
  app. Web pages are drawn in a sealed frame: no scripts, no network,
  and only the files they came with. **Show in Finder**
  opens a copy of the files.
- **Running a page's scripts.** On a Mac (macOS 14 or later) you can
  turn on **Run pages' scripts** in Settings. A page with scripts, such
  as a simulation or a chart you can drag, then has **Run it**, which
  opens it in a window of its own, in its own web process, so a page
  that hangs doesn't hang the review. That window reaches only the
  page's own files: no network (anything a content policy doesn't stop
  goes to a proxy inside Threshold that goes nowhere), no WebRTC, no
  links out, not even to your browser, and none of Threshold's commands.
  It's off until you turn it on. `scripts/lab-check.sh`, run from a
  clone of this repository, puts a page in your inbox that tries the ways
  out it knows, and listens for anything that reaches it. It isn't
  proof: a clean run says only that those ways are closed.
- **Talking about it.** Comment on a line, a table row, a moment in a
  video or the whole thing. It can be marked like a chapter.
- **After a revision**, anything made before it says so, and can be asked
  for again. The new version keeps its place and its conversation.

On the phone they are mentioned in the conversation, and opened on the
Mac.

## Stacks and bundles

A change that lands in several pieces is sent as one review per piece,
in a **group**. A **stack** is read and landed in order, each part
building on the one before. A **bundle** is parts that don't depend on
each other. Either can hold the other: a shared refactor with three
features on top is a stack whose second part is a bundle.

Every part is a whole review, in its own log, with its own brief,
chapters, conversation and verdict, and the every-hunk check runs on
each. The group has a log too, with a brief, a conversation about the
change as a whole and one `group` event holding the shape. It has no
verdict of its own.

- **One entry in the inbox**, with a mark for each part's verdict.
- **An outline** beside the code: the parts in order, a fork where they
  can go in any order, and the open part's chapters inside it.
- **A page for the group**, listing its parts, with **Everything
  together** as one diff.
- **What one part says about another.** Rejecting a part holds back the
  parts built on it, and only those. An approved part says whether it is
  ready to land or what it lands after. A part that doesn't contain the
  pinned commits of what it builds on is called out.
- **Between two stacked parts.** A part stacked on another should start
  exactly where that one ends. When it starts from that part with more
  on top, such as a fix committed on a branch in between, those commits
  are in neither part's diff. The part and the group's page say so,
  **Read it** shows that code, and **Approve all** leaves the part to be
  approved on its own, as for a join below. What the group as a whole
  starts from, such as main merged in (even after the group was sent),
  doesn't count. The reviewer sees this in the older kind of stack too;
  the agent is told only in a group, which has a log to tell it in.
- **Where parts side by side meet.** A part that builds on parts side
  by side starts from a branch that merges them, and that merge is in no
  part's diff. So the skill has the agent check that such parts merge
  by themselves, and that the merge builds and passes its tests, and
  stack them instead when they need any fitting together, so that work
  is in a part you read. Threshold checks it too, whoever made the
  merge: when the commit a part starts from isn't exactly what `git
  merge-tree` makes of the parts it joins (a conflict fitted together by
  hand, an edit in the merge, a commit on top), the group's page and
  that part say some code is in no part, and **Read it** shows that
  code as a read-only diff. **Approve all** won't approve such a part:
  read it, then approve it on its own. A join may also merge in what
  the group as a whole starts from, such as main after a fix there.
  The agent is told as well.
- **A note for another part.** Under a line's comment box and the box for
  the whole part, **For** picks the part a note goes to, or the whole
  group. It says which part it was written on and which line it was
  about.
- **Approve all.** Approves every part still waiting, each with the
  digest of its own pinned diff. It leaves out what a rejection holds
  back, and archived parts.
- **Fixing one part.** `threshold-log regroup` pins again only the parts
  whose commits moved, so the rest keep their verdicts, and
  `threshold-log wait-group` watches every log at once.

A stack can also be sent the older way, with no log of its own: each
layer's brief names the same `stack` and its own `layer`, from 1 at the
bottom. It is shown the same way, without the conversation about the
whole.

An older Threshold shows each part as a review on its own, and the
group's log as a review of everything together.

## One change across several repositories

A change that spans repos, a provider in one and its clients in others,
can be one review. The brief names each repo instead of one `repo`:

```json
{"revision":"main...HEAD","kind":"brief","title":"Sign out everywhere","summary":"…","repos":[{"name":"provider","repo":"/src/provider","revision":"main...HEAD"},{"name":"web","repo":"/src/web","revision":"main...sign-out"}]}
```

Every file is shown, and named, under its repo's name:
`web/src/session.ts`. So a chapter can take hunks from any repo, the
every-hunk check runs across all of them, and search, flags and threads
work as in a one-repo review. A note or a hunk in the log may name its
file as `"file":"web/src/session.ts"` or as
`"repo":"web","file":"src/session.ts"`; Threshold writes a reviewer's line
note the second way.

Each repo is pinned on its own, all or none: one `pinned` event lists
each repo's two commits and digest, and the header reads **pinned in N
repos**. One verdict covers the review. In place of `digest` it carries
`digests`, the SHA-256 of each repo's diff by name, so the agent checks
each with the same one-liner in that repo. Names are unique, up to 40
letters, digits, `.`, `_` or `-`; a bad name, a missing repo, a repo
with no changes or a repo that can't be pinned is reported as a
diagnostic. Notes follow their line
by its text across a revision rather than by git's diff between heads. Such a review can't be
part of a group.

## Someone else's pull request

Ask an agent to read a colleague's PR and hand it to you in Threshold:

```
Read PR 214 (branch feature/cover-storage) and hand it to me in Threshold.
Chapters in the order that explains it, flags on what I should look at,
and tell me what you couldn't work out from the code.
```

The agent fetches the branch and writes the review for a range such as
`main...origin/feature/cover-storage`, which pins to those commits like
any other. You read it, ask about anything, and take what you've learned
back to the PR. The agent didn't write the change, so it can explain it
but not revise it, and its brief is a reading rather than the author's
intent: where it couldn't work out why, that's a question for the author.

Threshold also works without an agent. **File ▸ Open Folder… (⌘O)**
opens any repository as a plain diff of its working tree, its staged
changes, or a revision such as `main...HEAD`. There's no brief, narrative
or conversation there, and a verdict only goes into History.

## The first run

The first time Threshold opens, it asks for a theme and then offers a
tour. **Help ▸ Take the Tour** runs it again. The tour builds a small
sample repo in `~/.threshold/sample/stacks` and a review of it in the
inbox, then points at each part of a real review in turn. Done or
skipped, the sample review is archived, and its verdict never goes into
History.

Until a real review has arrived, the main pane says how to get one.
**Install for Claude Code** copies the skill this build ships, and its
script, into `~/.claude/skills/threshold-review/`. A matching copy is left alone, and
a different one is only replaced when you say so.

## Pinning: the diff does not move while it is read

A revision spec is not a thing, it is a question. `main...HEAD` resolves
differently once the agent commits again or somebody advances `main`, so
a review rendered by re-running `git diff` would show a different change
every time the human came back to it, silently, with the narrative still
reading as authoritative, notes re-anchored to whatever now occupied
their line, and the verdict recorded against the spec rather than the
change.

So Threshold resolves the spec once, when the review lands in the inbox,
to the two commits git would compare (the merge base and the head, for a
`...` range), records them in the log as a `pinned` event, and diffs
*those* from then on. Two object ids name exactly one diff forever. The
verdict carries the SHA-256 of the diff the reviewer had on screen, so
the agent can prove the approval is about what it is about to ship:

```sh
git diff main...HEAD | shasum -a 256   # must equal the verdict's digest
```

Landing, not opening: the commits a review is about are the ones the
agent handed over, not whatever the branch points at by the time someone
gets to it. The same background pass runs the rest of the checks (an
incomplete bundle, hunks the bundle names that do not exist, an empty
diff, a spec git cannot resolve) and writes them into the log as
diagnostics, for the agent that is already watching it. It waits until a
log has been still for a few seconds, so it never reports on a review
that is still being written.

Not every spec can be pinned, and the ones that cannot are said out loud.
`HEAD~3` and a bare `git diff` compare against the **working tree**, so
half of the diff is whatever is on disk when it is rendered. Those reviews
still open, but carry a warning, a `review_unpinned` diagnostic for the
agent, and a background check that says so when the diff moves mid-read.

An amended commit comes in through a `revised` event, which retires the
pin. The spec string is the same across an amend, so the event is the
only thing separating the old commits from the new.

A revision spec is validated before it reaches git. A leading `-` is
rejected, because git would read it as an option (`--output=` writes a
file), and a `--` separator follows it so it cannot be read as a path.
Whether the revision exists is left to git, whose error is passed
straight back.

## Staying current

Once per clone, run `scripts/install-hooks.sh`. After that, every commit,
merge, rebase or checkout in the main checkout rebuilds Threshold in the
background, once `scripts/install.sh` has installed it, if its sources
changed. If Threshold is closed, the new build
is installed straight away. If it's open, the build waits, and the header
shows **Update ready · Restart**. Click it and Threshold comes back on the
new build, where you left it. Quitting Threshold installs the waiting build
too.

The skill keeps up the same way. `scripts/install.sh` installs it into
`~/.claude/skills/threshold-review/` along with the app, as committed at
HEAD. On `main`, the hook replaces the installed copy when it's one the
installer put there and nobody has edited since, or an older version from
main's history. An edited copy, one from another branch and a symlink are
left alone, and `--check` says when a symlink points at a different
version. `scripts/install-skill.sh` does the skill on its own; `--force`
replaces any copy.

`scripts/install.sh --check` says what the installed app was built from,
and whether the installed skill is this checkout's.
The log is `~/Library/Logs/threshold-auto-install.log`.

## Releasing

Releases make themselves. Every night the Release workflow
(`.github/workflows/release.yml`) runs `scripts/release.sh` on a Mac
runner. If anything the app is built from has changed since the newest
release, it runs the tests, builds, and publishes the next version: 0.1.1,
then 0.1.2. The number goes into the app and its release, not into a
commit. Run the workflow by hand from the Actions tab to publish sooner.

To choose the number, for a 0.2.0, set it in
`app/src-tauri/tauri.conf.json`, `app/package.json` and `Cargo.toml` and
merge that to `main`. That publishes it straight away, and the nights
after count on from there.

The website's Download button always fetches the newest release's `.dmg`.
A downloaded Threshold finds new releases by itself
(`app/src-tauri/src/upgrade.rs`), downloads them in the background and
offers **Update ready · Restart**; quitting installs a waiting one too. It
only accepts an update signed with the key whose public half is in
`tauri.conf.json`. The private half is the repository secret
`TAURI_SIGNING_PRIVATE_KEY`. Without it, copies already installed can't be
upgraded, so keep a backup. A fork that publishes its own builds needs its
own key and its own address in `plugins.updater`. Copies built with
`scripts/install.sh` never look at releases.

`scripts/release.sh --next` prints the version that would be published,
`--dry-run` says what publishing would do, `--check` whether the three
files agree and the website links to the right file, and `--published` whether the download works.

## Your phone

Threshold can serve its reviews to your phone over Tailscale, so an agent
waiting on a question isn't stuck until you're back at a desk. From the
phone you can read, ask, answer the agent's questions, mark chapters,
and approve or reject, and it
notifies you when an agent has said something you're waiting on.

On each Mac, from the repo root:

```sh
scripts/install.sh                       # a build that includes the phone app
scripts/threshold-mobile-setup.sh        # Tailscale, a name, a colour
```

The setup script installs Tailscale if needed. It then asks what to call
this Mac. That one name becomes its tailnet address
(`https://<name>.<tailnet>.ts.net`), its home-screen label, and the band
across the top of every phone screen, in the colour you pick. Give each
Mac a different name and colour. Each gets its own home-screen app, with
its own pairing, and nothing is shared between them.

Then open Threshold → **Phone** on the Mac and scan the code with the
phone's camera. Phones paired there can be revoked there.

How it stays safe:

- Threshold listens on 127.0.0.1 only. `tailscale serve` puts it on your
  tailnet over HTTPS, and never on the public internet.
- A verdict from the phone names the diff it read, and is refused if that
  diff has changed since.
- Requests need a device credential from pairing. The QR code works once,
  for one minute.
- A review is named by its file name in the inbox, never by a path, so a
  request can't choose where git runs.
- Every write names the machine it's meant for. If a phone's page has
  ended up talking to a different Mac, the write is refused.
- What the phone writes goes through Threshold's own process, so the
  phone and the desk can't race on a log.
- Notifications are encrypted end to end to the phone (RFC 8291), so the
  push service relays them without being able to read them.

A part of a stack or bundle is listed on the phone as a review of its
own, its title saying what it belongs to.

The phone works only while Threshold is running on that Mac, and it says
so when it isn't. `scripts/threshold-mobile-setup.sh --off` turns it off.

## Design notes

- **A file, not a protocol.** The session log is the whole interface
  between agent and human. It is inspectable with `cat`, survives
  restarts on both sides, and any agent that can run a shell can speak
  it. Each event is one complete line, which is what makes concurrent
  appends safe.
- **The agent's claims and the ground truth look different.** Chapters
  and flags are the agent's reading of the diff. Threshold audits them
  against the real diff (coverage, quoted line text) and says so when
  they disagree, instead of trusting them.
- **A note nobody answered is said out loud.** If the agent sends a
  `revised` or a `bundle` after a reviewer's note and still hasn't
  replied in that thread, Threshold writes a `note_skipped` diagnostic
  naming the note, for the agent and on screen. It clears once the note
  is answered. This works whatever version of the skill the agent
  loaded.
- **Threshold reports, and does not refuse.** A review that cannot be
  pinned, or whose bundle is incomplete, still opens. The problem is
  shown to the reviewer and sent to the agent as a diagnostic, so the
  agent can fix it while the reviewer reads.
- **The diff comes from real `git diff`**, parsed by a unified-diff
  parser (`crates/threshold-core`) that handles the shapes git actually
  produces: modified, added, deleted, renamed (including a pure rename),
  and binary. A path git prints quoted, for a name with an accented
  letter or a tab, is read as the name itself.
- **A permanent decision log**, alongside the per-review logs: every
  verdict, with the revision it was about and its digest. A plain,
  append-only JSON array.

## What's tested, and how

`crates/threshold-core` has unit tests for the diff parser (every file
shape git produces, including that a pure rename has no hunks), the diff
facts (including that the test-file rule catches `tests/`, `__tests__/`,
`test_*.py` and `*.test.ts` but not `latest_report.rs` or
`contest_winner.rs`), the session log and decision log round trips,
revision-spec validation (accepting `main...HEAD`, `HEAD~1`,
`v1.2^{commit}`, `release/2.0` and raw object ids, rejecting a leading
dash, control characters and an over-long spec), bundle coverage, pinning
(that `...` is not mistaken for `..`, that only a full object id counts as
one, that a `revised` event retires the pin even when the spec string is
unchanged), and line anchors against hand-built diffs (insertions,
deletions, a changed line, a rename, the text fallback for an unpinned
review).

A page that runs its scripts is served whole, under a policy tested to
name nothing but its own item's files, with no frames, workers or
connections, and its window is tested to go nowhere but that item.
What a unit test can't reach, the window itself, is what
`scripts/lab-check.sh` is for: run on a Mac, a page tries every way out
it knows (the network, WebRTC, a fresh blank frame, link hints, new
windows, Threshold's commands) while the script listens for anything
that arrives.

The Tauri shell is tested against real repositories. A pinned review
renders the same diff across a new commit on `main`, and in the same
test the unpinned render of the same spec does not, so the test cannot
pass by measuring nothing. A review nobody has opened is pinned and
checked in the background exactly once, while one still being written,
an empty log and a decided review are left alone. A line note follows
its code through a real `git commit --amend`. A review across two real repos is tested end to end: both are
pinned, the narrative's coverage runs across them, the diff stays put
when one repo's branch moves, a file's text comes from its own repo, a
reviewer's note names its repo in the log, and the verdict carries each
repo's own `git diff` digest. Approving several parts at once is tested on
real branches: each verdict carries the digest `git diff` gives for that
part's own range, a part already decided is left alone, what a rejection
holds back is left out, and a part not yet pinned, or one changed and not
merged into what builds on it, stops it before anything is written. A
note sent to another part is tested for where it lands and what it says. The phone server is tested
for pairing, token expiry and revocation, refusing an unpaired caller, a
review name that escapes the inbox and a write meant for another machine,
verdicts that name the diff that was read, and push encryption against
the RFC 8291 test vector. Links are tested for which addresses are
handed to the system (http, https and mailto, never `file:`, another
app's scheme or anything git-option-shaped) and which pages the window
may load (only Threshold's own).

The UI's pure logic (the inbox and the stacks in it, threads and when one is settled, how
far Claude has got with each note,
Claude's questions and where each stands, finding a string or a
whole token, drafts,
Markdown rendering for files and for messages, which words of an edited
passage changed, what a link does, the outline, and the scroll
invariant: a region's position is a function of
its key, and rendering never changes it) is tested with `npm test`.

## Status

In daily use on macOS.
