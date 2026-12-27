# Changelog

What changed in Threshold, newest first, for anyone deciding whether to update.

## 2026-12-27

### Added

- On a Mac, a web page Claude made can now run its scripts, such as a simulation you can drag. Turn on **Run pages' scripts** in Settings, then press **Run it** above the page. It opens in its own window, which can't reach the internet, your browser or Threshold. Needs macOS 14.

## 2026-12-26

### Added

- When a review says "Claude stopped listening", a **Wake** button beside it can now resume your agent to answer your note. First save a wake command in Settings, like `claude --resume {session} -p "Answer my note in Threshold"`; Threshold fills in the session. If nothing replies within a minute, it says so. Needs the current threshold-review skill.

## 2026-12-25

### Added

- When a review in a stack starts from the one below plus extra commits, such as a fix on a separate branch between them, Threshold warns you on the upper review: that code is in neither review's diff. **Read it**, in the warning, opens it. **Approve all** skips that review, for you to approve yourself. Reinstall the threshold-review skill.

## 2026-12-24

### Added

- When a change arrives as several reviews, two built separately and a third on a merge of them, you now see code written in that merge, such as a conflict resolved by hand. No review's diff shows it. The third review warns you, and **Read it** shows that code. **Approve all** leaves that review to you.
- Before you write a note, you can now see whether your agent will answer. Above the message box: "Claude is listening" while it waits on the review, or "Claude stopped listening 4 min ago": a note then waits until you resume the agent's session. Reinstall the threshold-review skill in your agent to turn this on.

## 2026-12-23

### Fixed

- When your agent's session has ended, Threshold now says how to get an answer: resume the session and tell it there's a note in Threshold. **Ask for…**, **Ask for a split…** and a note left a minute without a reply say so. Reinstall the threshold-review skill and your agent also says, in its chat, when it stops waiting.
- When a change comes as several reviews side by side, code written to merge them no longer ends up where no review shows it. Your agent keeps them side by side only when git merges them with no edits, and otherwise asks you to stack them, so that code is in one you read. Reinstall the threshold-review skill.
- Right-clicking a passage of a Markdown file shown rendered now asks about, or comments on, its line (the first changed one), as in the diff. Before, it asked about the whole chapter, and you had to switch the file to **Diff** to point at a line.

## 2026-12-22

### Added

- Generated files no longer fill the diff. A file your repo's `.gitattributes` marks `linguist-generated` is folded to its name and size, on the Mac and on your phone. **Show it** opens it, and you can comment on its lines as usual; one that already has a flag or a comment on a line starts open. Your agent can leave these files out of its chapters: they are then listed under **Generated files**, after the last chapter, instead of counting as missing. Reinstall the threshold-review skill so your agent knows.

## 2026-12-21

### Added

- Ask Claude to make something that helps you judge a change: an explainer, a proof that it works, or a lab that tries it out. Right-click a line, a selection or a chapter, or use **Ask for…** under the chapters, and add a note if you like. What Claude makes is listed under the chapters in **Alongside it**, marked as not part of the change. It can be any folder of files: a write-up, a table, pictures, a recording, a web page, or a small program with its output. Comment on any line, table row or moment in a recording. If the code is revised after it was made, it says so, with a button to ask for a new one. Reinstall the threshold-review skill so your agent knows how.
- Web pages Claude makes are shown as pages. They can't run scripts or load anything from the internet, and only show the files they came with. A link to another of its files opens it in Threshold; a link to the web opens in your browser. **Source** shows the page's lines, for comments on them.
- **What's new**, after an upgrade: what changed since the version you had. It's always under Help ▸ What's New in Threshold, and it can be turned off in Settings.

## 2026-12-19

### Fixed

- When you open a conversation that has replies you haven't read, it now scrolls to the first of them, under a line marked **New**, instead of to wherever you had scrolled last time. A new question from Claude opens at its title.
- On a stack's page, the pair of commits it covers no longer runs off the edge of the window. Each commit id shows as its first seven characters; point at it to see the whole range.

## 2026-12-18

### Added

- Stacks and bundles. Your agent can send several reviews as one change: a stack, where each part builds on the one before, or a bundle, where the parts don't depend on each other, and either inside the other. You get one inbox entry, an outline of the parts as they fit together, a page with everything as one diff, and a conversation about the whole. Rejecting a part holds back only what builds on it, and when one part is fixed, the others keep their verdicts. Stacks sent the old way are shown like this too. Reinstall the threshold-review skill so your agent can send them.
- Threshold upgrades itself. A downloaded copy looks for a newer release when it starts and every four hours after, downloads it in the background, and shows **Update ready · Restart**. If you don't click it, the new version is installed when you quit. If you have the 0.1.0 download, get it once more from the website; that version can't upgrade itself. Copies built with `scripts/install.sh` still update from your clone.
- New versions come out nightly, whenever something in the app changed that day.
- **Ask for a split…**, under the chapters, asks your agent how to break the change into smaller ones: the refactor before the feature, say, or the risky part on its own. It replies with a plan, and once you agree, makes the changes and sends them back to review as a stack or a bundle. The review they came from is set aside in the inbox, unchanged. Reinstall the threshold-review skill to get your agent's side of it.

### Changed

- **Update ready** appears as soon as the new version has downloaded, instead of up to half a minute later.

### Removed

- **Cut into branches…** is gone, replaced by Ask for a split…. It made a branch from each chapter, but chapters are an order to read in, not pieces that build or ship. Branches it already made are ordinary branches and stay where they are.

## 2026-12-17

### Fixed

- `scripts/install.sh` no longer reports a good install as failed ("installed binary does not match"). It now reopens Threshold if it was open, and updates the threshold-review skill your agent uses. If you saw that error, your install was fine but the skill wasn't updated: run `scripts/install-skill.sh`, and reopen Threshold.
- Building Threshold from source no longer fails or hangs while downloading git, which the Mac app bundles so it runs without Apple's developer tools. It tries kernel.org's hosts in turn and keeps only a copy matching the checksum in THIRD_PARTY_NOTICES.md. Offline or behind a firewall, put git-2.56.0.tar.xz in a folder and run `THRESHOLD_GIT_MIRRORS=/that/folder scripts/install.sh`.

## 2026-12-16

### Added

- More names your agent writes in backticks now link to where they are defined in the code under review: methods, top-level constants, and calls like `render(x)`. When two classes both have an `update`, a bare `update` stays plain, and `ProjectService.update` links to that class's. Hover for the code; click to open it.

### Fixed

- Hovering a pull request number whose preview can't load no longer blames single sign-on when your network, such as a company proxy, blocked the request. The card now says the network answered instead of GitHub, and mentions single sign-on only when GitHub says it's required.

## 2026-12-15

### Added

- File paths and class or function names your agent mentions, like `api/serializers/utils.py:172`, now link to that code in the change under review. Hover for a few lines; click to go to that line in the diff, or to the file inside Threshold when the diff doesn't show it. A path or name that doesn't exist stays plain text.
- Commit hashes and pull request numbers your agent cites, like "0784f2b20 (#294)", now link. Hover a hash for its message, author and date; click for its diff. `#294` shows its title and state, and opens on GitHub. A hash your local copy doesn't have stays plain text, so check one you haven't fetched before calling it invented.

## 2026-12-13

### Changed

- Your agent now keeps a generated API client or schema file in the same chapter as the API change that produces it, not in a later chapter of its own. So when you use Cut into branches…, each branch's client matches its own API. Reinstall the agent's instructions to get this (user guide, chapter 3).

### Added

- Your agent can now send a change spanning several repositories as one review, with chapters mixing changes from all of them. Files show under the name the agent gives each repository, such as `web/src/session.ts`. One verdict covers them all, and your agent can check each repository is exactly what you approved. Reinstall the agent's instructions first (user guide, chapter 7).

## 2026-12-12

### Fixed

- When you turn a review's chapters into branches, long branch names now end at a whole word: `02-the-rules-where-claims-and-closes-are-re` becomes `02-the-rules-where-claims-and-closes-are`.
- After making those branches, Threshold now points you to a list of parts it couldn't split cleanly between chapters only when a commit message actually has one.

### Changed

- Your agent now puts a generated file, such as a rebuilt bundle, in the same chapter as the code that produces it. When one rebuild serves several chapters, the summary of the chapter holding it says so. Without this, a branch made from an earlier chapter could ship an old bundle. Reinstall the agent's instructions to get this (user guide, chapter 3).

## 2026-12-10

### Added

- Your agent can now send a stack of pull requests, each built on the one below, as one entry: one layer per pull request, bottom first, each with its own verdict. Move between layers, read the whole stack as one diff, comment on another layer, or approve every waiting layer. Reinstall the agent's instructions first (user guide, chapter 3).

## 2026-12-09

### Fixed

- In the Conversation panel, the "1 new" badge that counts your agent's unread replies on a comment thread no longer folds onto two lines when the thread sits on a long file path. It stays one rounded pill at any count, and the path is cut short with "…" instead.

## 2026-12-07

### Added

- You can now turn a review's chapters into a stack of local branches, one per chapter, each on the one before, starting from the review's base. Use Cut into branches… under the chapters. It first lists what it can't split cleanly, such as a lockfile changed in several chapters, and never touches your checkout.
- Beside each of your comments, the Mac app now shows how far your agent has got: 👀 picked up, ⋯ working on it, or ✓ done. If a comment goes a minute without being picked up, Threshold warns that the agent may have stopped listening. Reinstall the agent's instructions (user guide, chapter 3) to get this.

### Fixed

- Files with accented or non-Latin letters in their names, like `café.txt`, now show their real name instead of `"caf\303\251.txt"`, and your agent can name them plainly in chapters and notes. Reviews that used the old spelling keep working. A deleted or renamed file inside a folder called `b` also keeps its folder now.

## 2026-12-05

### Added

- When your agent replies to a comment, it can now attach a short screen recording (up to 20 MB) as well as screenshots. They show as thumbnails under the reply. Click one to see it full size: a video loops, and the arrow keys move between that reply's attachments. Threshold keeps its own copy of each file.
- You can now permanently delete a review that should never have existed, like a test. Archive it, then use Delete… in the Archived list, which names the review and asks first. Its images and videos go too. An agent waiting on it is told it was deleted, unless its Threshold skill is older than today's; then tell it yourself.

## 2026-12-04

### Added

- When your agent needs a decision from you, it now asks it as a numbered question (Q1, Q2…) instead of burying it in a reply. Open questions are listed above the conversation, each with its options, the agent's recommendation, a link to the thread it came from, and a box whose answer goes straight to the agent.
- You can now drop or paste a screenshot (PNG, JPEG, GIF or WebP) into any comment box. It goes with your message, and your agent is told to look at it before answering. Images, yours and the agent's, show as thumbnails in the conversation and open full size on a click.
- You can now search a whole review with ⌘S (Edit ▸ Find in Review): the changed code, the conversation, or both. Hits are listed by file and thread; Enter and Shift+Enter step through them. "Whole token" finds `product_ids` without also matching `visible_product_ids`.

## 2026-12-03

### Added

- When two unrelated changes sit a few lines apart, your agent can now put each in its own chapter, even though git shows them as one hunk. Each chapter shows only its part, with a little surrounding code, and Threshold still checks that every changed line is in some chapter.

### Changed

- The Mac download on the website now comes from Threshold's releases page on GitHub, tagged at the source it was built from, so you can see exactly which version you're getting.

### Fixed

- When a change edits the last line of a file that has no final newline, the lines after git's "No newline at end of file" note are no longer numbered one too high, so notes and flags on them land on the right line.
- The website's download section and user guide now fit a phone screen. Before, the download cards and code samples ran off the right edge.

## 2026-12-01

### Fixed

- When your agent reworks a change and sends the review again, it now stays one review in your inbox instead of a second copy. A line in the conversation marks the re-send, the earlier messages fold into one line you can open, any earlier verdict is cleared, and threads you haven't resolved stay in view.
- If your agent sends a new version after you approve or reject a change, and hasn't replied to one of your comments, Threshold now puts a warning naming that comment in the conversation. Before, your earlier verdict turned this warning off.

## 2026-11-30

### Added

- You can now resolve a thread. It folds to one line beside its code, and the review shows how many threads are still open, including next to Approve. Your agent can mark a thread resolved too: it folds with a dashed "claude says resolved" label and still counts as open until you click Agree. Replying reopens a resolved thread.
- Notes, replies, flags, the brief and chapter summaries now show their Markdown rendered: bold, lists, code blocks, tables and links, instead of asterisks and backticks. This applies to what you write as well as what the agent writes, on the desktop and the phone. Links open in your browser.
- If your agent sends a new version of the change without replying to one of your comments, Threshold now puts a warning in the review's chat naming that comment. The agent sees it too. The warning greys out once the agent replies. Threshold makes this check itself, so it doesn't depend on how the agent was set up.
- If you build Threshold from source, `scripts/install.sh` now also installs the agent's review instructions (the `threshold-review` skill) for Claude Code. If you have also run `scripts/install-hooks.sh`, each `git pull` on main then updates the installed instructions, unless you have edited them. `scripts/install.sh --check` says when the installed instructions are out of date.

### Fixed

- Links in a rendered Markdown file now open in your browser instead of replacing the review inside Threshold's window. This holds for a click, a ⌘-click, a middle click and Enter. A link to another file in the repo or to a heading has nowhere to go inside Threshold, so clicking it does nothing, on purpose.
- A small edit to a paragraph in a Markdown file no longer looks like a whole new paragraph. The words that were added are highlighted and the words that were removed are struck through, in paragraphs, list items and table cells.
- An edited row in a Markdown table now stays lined up with the rest of its table. Before, its cells slid one column to the right. The row is tinted, and a red line shows where rows were removed.
- When your agent flags the same line with the same words after every revision, you now see that flag once instead of a growing stack of copies. Copies you already replied to stay as their own threads.
- Your agent no longer misses a comment you leave while it is busy with an earlier one: it now checks for new comments every time, before it writes a reply or a revision. To get this, reinstall the agent's instructions as chapter 3 of the user guide describes. If you build from source, run `scripts/install.sh` once.
