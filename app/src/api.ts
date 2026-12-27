import { invoke } from "@tauri-apps/api/core";
import type { CodePlace, CommitCite, GithubRepo, IssueCite } from "./cites";

export type LineKind = "context" | "added" | "removed";
export type FileStatus = "added" | "deleted" | "modified" | "renamed";
export type Verdict = "approved" | "rejected";

export interface DiffLine {
  kind: LineKind;
  content: string;
}

export interface Hunk {
  header: string;
  lines: DiffLine[];
}

export interface DiffFile {
  old_path: string | null;
  new_path: string | null;
  status: FileStatus;
  hunks: Hunk[];
  additions: number;
  deletions: number;
  /** Binary: no lines, and one hunk whose header is git's "Binary files
   *  … differ" line, so a chapter can still place it. */
  binary?: boolean;
  /** The repo's .gitattributes marks it linguist-generated. */
  generated?: boolean;
}

export interface DiffFacts {
  files_changed: number;
  lines_added: number;
  lines_removed: number;
  has_deletions: boolean;
  deleted_files: string[];
  touches_tests: boolean;
  test_files: string[];
}

/** The two commits a review is pinned to. */
import type { RepoView } from "./repos";
export type { RepoView };

export interface Pin {
  base: string;
  head: string;
}

export interface DiffPayload {
  files: DiffFile[];
  summary: DiffFacts;
  /** null = working tree, "--cached" = index, else the revision spec. */
  source: string | null;
  /** The commits this diff was taken between. null means the working tree
   *  is one side of it, so what is on screen can change while it is read. */
  pin: Pin | null;
  /** SHA-256 of the diff text on screen; quoted by the verdict. For a
   *  review across several repos, the combined one. */
  digest: string;
  /** For a review across several repos, each repo's part; `pin` is then
   *  null. Empty for a review of one repo. */
  repos: RepoView[];
}

export interface Decision {
  summary: DiffFacts;
  verdict: Verdict;
  reason: string | null;
  decided_at_ms: number;
  /** What was reviewed. Absent on decisions logged before revisions existed. */
  source?: string | null;
  /** SHA-256 of the diff that was read. Absent before pinning existed. */
  digest?: string | null;
  /** For a review across several repos: each repo's digest, by name. */
  digests?: Record<string, string>;
}

export type Author = "agent" | "human" | "threshold";

/** One entry in the review conversation. `kind` tags the variant. */
/** Where Claude has got to with one of the reviewer's notes. */
export type AckState = "seen" | "working" | "done";

export interface SessionEvent {
  seq: number;
  at_ms: number;
  from: Author;
  revision: string | null;
  kind: "brief" | "note" | "reply" | "revised" | "verdict" | "bundle" | "group" | "diagnostic" | "pinned" | "resolved" | "question" | "settled" | "ack" | "item" | "itemmark";
  // ack: how far Claude has got with the reviewer's notes named in `of`
  state?: AckState;
  of?: number[];
  // brief
  title?: string;
  summary?: string;
  implications?: string[];
  // note / reply
  text?: string;
  file?: string | null;
  line?: number | null;
  line_content?: string | null;
  in_reply_to?: number | null;
  chapter?: string | null;
  mark?: Mark;
  /** Set when Claude flagged this line while pushing the review. */
  flag?: Flag | null;
  // resolved: the note that opened the settled thread, or any message in it.
  // question: a message in the thread the question came up in.
  thread?: number | null;
  // question
  options?: string[];
  recommendation?: string | null;
  // settled: the question, and the reviewer's note that answered it
  question?: number;
  resolved_by?: number | null;
  withdrawn?: boolean;
  // revised
  to?: string;
  note?: string | null;
  /** On a `revised` event: Claude re-sent the review in place, and what
   *  came before is history. */
  restart?: boolean;
  // pinned
  base?: string;
  head?: string;
  /** On a `pinned` event, the diff it produced; on a `verdict`, the diff
   *  the human actually read. */
  digest?: string | null;
  // diagnostic
  code?: string;
  message?: string;
  detail?: string[];
  /** Images and videos that go with a note or reply. */
  attachments?: Attachment[];
  // item: something made to go alongside the change (see alongside.ts);
  // its `title`, `chapter` and `in_reply_to` are above
  label?: string | null;
  files?: ItemFile[];
  replaces?: number | null;
  // itemmark: the seq of the version marked
  item?: number;
  /** On a note about an item: where in it, in place of `file` and `line`. */
  on?: Spot | null;
  /** On a note asking Claude to make something: what, in a word or two. */
  ask?: string | null;
  // verdict
  verdict?: Verdict;
  reason?: string | null;
}

/** One file of an item: its path inside the item's folder, and the copy. */
export interface ItemFile { name: string; path: string; size: number }
/** Where in an item a note was written. */
export interface Spot {
  /** The seq of the version on screen. */
  item: number;
  file?: string | null;
  line?: number | null;
  content?: string | null;
  /** For a video, how many seconds in. */
  at?: number | null;
}
/** A file of an item as it can be shown. */
export type ItemContent = { kind: "text"; text: string; /** Where a web page's frame loads it from. */ page?: string } | { kind: "media"; url: string } | { kind: "other" };
export const wakeSetting = () => invoke<import("./presence").WakeSetting>("wake_setting");
/** Resolves false when the reviewer didn't allow the command in the dialog. */
export const setWakeCommand = (command: string) => invoke<boolean>("set_wake_command", { command });
/** When the command started, in ms. Rejects with a sentence to show. */
export const wakeReview = () => invoke<number>("wake_review");
export const wakeStatus = (path: string) => invoke<{ running: boolean; exit_code: number | null; output: string }>("wake_status", { path });
export const wakeStop = (path: string) => invoke<void>("wake_stop", { path });
/** Whether pages that run scripts can be run here, in a window of their
 *  own (only on a Mac), and whether the reviewer has turned that on. */
export type LabSetting = { available: boolean; on: boolean };
export const labSetting = () => invoke<LabSetting>("lab_setting");
export const setLabSetting = (on: boolean) => invoke<void>("set_lab_setting", { on });
/** Open a web page of an item in a window of its own, scripts running.
 *  Rejects with a sentence to show. */
export const runPage = (item: number, name: string) => invoke<void>("run_page", { item, name });
export const itemContent = (item: number, name: string) => invoke<ItemContent>("item_content", { item, name });
/** Put an item's files in a folder under their own names, and show one
 *  in Finder. */
export const revealItem = (item: number, name: string) => invoke<void>("reveal_item", { item, name });
export const markItem = (item: number, mark: Mark) => invoke<SessionEvent[]>("mark_item", { item, mark });

/** A hunk, or with `lines` only its changes at new-file lines
 *  [first, last]: a slice, so one hunk can sit in several chapters. */
export interface HunkRef { file: string; header: string; lines?: [number, number] }
export interface Chapter { title: string; summary: string; hunks: HunkRef[] }
export interface Coverage {
  claimed: number;
  /** The hunks chapters have to account for: all but `generated`. */
  total: number;
  /** In the diff, claimed by no chapter. Must be shown, never hidden. */
  unbundled: HunkRef[];
  /** Claimed by no chapter, but in a generated file: shown in a section
   *  of its own, and not a gap in the narrative. */
  generated: HunkRef[];
  /** Claimed but absent — the narrative describes another revision. */
  phantom: HunkRef[];
}
export interface BundlePayload { chapters: Chapter[]; coverage: Coverage }

export const loadBundle = (path: string, staged: boolean, revision: string | null) =>
  invoke<BundlePayload | null>("load_bundle", { path, staged, revision });

/** A part of a group as the backend resolved it; file names, not paths. */
export interface GroupNode {
  kind: "review" | "stack" | "bundle";
  review: string | null;
  title: string | null;
  summary: string | null;
  wait_for: string | null;
  needs: string[];
  parts: GroupNode[];
}
export interface GroupShape {
  root: GroupNode;
  split_from: string | null;
  reviews: string[];
  builds_on: Record<string, string[]>;
  problems: string[];
}

/** Who is listening to a review: agents' waits keep a file beside the log
 *  while they run. See presence.ts. */
export interface Presence {
  /** Waits running now. 0 when nobody is listening. */
  listening: number;
  /** The names they gave, once each. */
  agents: string[];
  /** With nobody listening: when the last one stopped, and why. */
  left_at_ms: number | null;
  left_because: "read" | "elsewhere" | "timeout" | "stopped" | null;
  /** The session of the agent that watched last, when its wait said:
   *  what Wake hands the reviewer's command. */
  session?: string;
}

export interface ReviewSummary {
  path: string;
  title: string;
  repo: string | null;
  revision: string | null;
  decided: boolean;
  last_at_ms: number;
  events: number;
  /** Events from the agent or the human; Threshold's own are left out. */
  spoken: number;
  /** Put away without a verdict; back in the inbox once anything new is said. */
  archived: boolean;
  /** The stack this review is a layer of, and which layer, from 1 at the
   *  bottom; both null for a review on its own. */
  stack?: string | null;
  layer?: number | null;
  /** The verdict on the current revision, if any. */
  verdict?: Verdict | null;
  /** The two commits the current revision is pinned to, once it is. */
  pin?: Pin | null;
  /** For a review across several repos, their names; `repo` is then null. */
  repos?: string[];
  /** For a group's own log, its shape: see group.ts. */
  group?: GroupShape | null;
  /** The log of the group this review is a part of. */
  in_group?: string | null;
  /** The log of the group this review was split into. */
  split_into?: string | null;
  /** Who is listening to it now, or when the last of them stopped; null
   *  when no agent's wait has ever said (an older skill, or no agent). */
  presence?: Presence | null;
  /** Filled in by the inbox for the one entry that stands for a stack:
   *  its layers, bottom first. Never sent by the backend. */
  layers?: ReviewSummary[];
}

/** Reviews on disk. Independent of whether the agent that wrote them is
 *  still running — the list comes from the inbox directory, nothing else. */
export interface Place {
  review: string | null;
  scroll: Record<string, Record<string, number>>;
  chapter: Record<string, number>;
  mode: Record<string, string>;
  /** Per review, per thread root seq: the highest seq the reviewer has seen. */
  read: Record<string, Record<string, number>>;
  /** How the review list is arranged. */
  inbox_group?: "date" | "project" | null;
  /** The one project (repo path) the list is narrowed to, if any. */
  inbox_project?: string | null;
  /** Markdown files shown as a diff rather than rendered, by
   *  `review|path`. Absent means rendered. */
  markdown?: Record<string, "diff">;
  /** How the window was left, beyond the fields above. See UiPlace. */
  ui?: UiPlace;
}
/** Which screen, panes and toggles were showing when the app last drew.
 *  Saved whenever one changes and put back on launch. */
export interface UiPlace {
  view?: "diff" | "history" | "phone";
  /** The review list beside the review. */
  show_inbox?: boolean;
  deleted_open?: boolean;
  /** A repo opened by hand rather than a review, with how it was diffed. */
  /** A layer of the stack whose page was open, when the stack has no log
   *  of its own to reopen. */
  stack?: string | null;
  folder?: { repo: string; staged: boolean; revision: string } | null;
  /** Per review: the file selected in the files view, by path. */
  file?: Record<string, string>;
  /** Per review: the thread open in the chat pane, by root seq. */
  thread?: Record<string, number>;
}
export const loadPlace = () => invoke<Place>("load_place");
export const savePlace = (place: Place) => invoke<void>("save_place", { place });

/** Where a line thread sits in the diff on screen, carried from the
 *  commits it was written against. */
export interface LineAnchor {
  seq: number;
  file: string;
  line: number;
  status: "current" | "moved" | "outdated";
  in_diff: boolean;
}
export const lineAnchors = () => invoke<LineAnchor[]>("line_anchors");

/** Where a click on a notification leads. */
export interface NotificationTarget {
  review: string | null;
  thread: number | null;
  /** Something Claude made, to open instead of a thread. */
  item?: number;
}
export const nativeNotifications = () => invoke<boolean>("native_notifications");
/** False when native notifications are unavailable (an unbundled dev
 *  build, or permission denied), so the caller can say it another way. */
export const notify = (title: string, subtitle: string | null, body: string, review: string | null, thread: number | null) =>
  invoke<boolean>("notify", { title, subtitle, body, review, thread });

export const listReviews = () => invoke<ReviewSummary[]>("list_reviews");
/** How big a diff is: what a reviewer budgets time by. */
export interface DiffSize { files: number; added: number; removed: number }
/** Sizes of the reviews still waiting, by path. Slower than the list, so
 *  fetched after it. */
export const reviewSizes = () => invoke<Record<string, DiffSize>>("review_sizes");
/** Approve every layer of the open review's stack that has no verdict
 *  yet, each with its own pinned diff's digest. Returns the list. */
export const approveStack = (review: string, only: string[]) => invoke<ReviewSummary[]>("approve_stack", { review, only });
/** A part that no longer starts from something it builds on, and why. */
export interface Apart { part: string; text: string }
export const apartParts = (review: string) => invoke<Apart[]>("apart_parts", { review });
/** A part whose starting point holds code no part's diff shows: more
 *  than the part below it (`stacked`), or than merging the parts beside
 *  each other that it joins. */
export interface Hidden { part: string; text: string; conflicted: boolean; stacked?: boolean }
export const hiddenParts = (review: string) => invoke<Hidden[]>("hidden_parts", { review });
/** That code, as a diff to read: the part's starting point against the
 *  part below, or git's own merge of the parts it joins. */
export const hiddenView = (review: string, part: string) => invoke<CommitView>("hidden_view", { review, part });
/** Where a note written on one layer of a stack is about, when it is
 *  about a line. */
export interface About { file: string; line: number; content: string | null }
/** Send a note to another layer of the open review's stack. Returns the list. */
export const noteToLayer = (to: string, text: string, about: About | null) => invoke<ReviewSummary[]>("note_to_layer", { to, text, about });
/** Archive a review without deciding it, or bring it back. Returns the list. */
export const setArchived = (path: string, archived: boolean) => invoke<ReviewSummary[]>("set_archived", { path, archived });
/** Delete a review for good: its log, images and archive line. */
export const deleteReview = (path: string) => invoke<ReviewSummary[]>("delete_review", { path });

export const openReview = (path: string) => invoke<SessionEvent[]>("open_review", { path });
export const reviewRepo = () => invoke<string | null>("review_repo");

export type Mark = "ok" | "concern" | "clear";
export type Flag = "attention" | "caution" | "context";
export interface ChapterState {
  mark: Mark | null;
  notes: number;
  unanswered: number;
  attention: number;
  caution: number;
  context: number;
}

export const markChapter = (chapter: string, mark: Mark) =>
  invoke<SessionEvent[]>("mark_chapter", { chapter, mark });
export const chapterStates = (chapters: string[], files: string[][], hunks: HunkRef[][]) =>
  invoke<ChapterState[]>("chapter_states", { chapters, files, hunks });

export const sessionEvents = () => invoke<SessionEvent[]>("session_events");
export const hasSession = () => invoke<boolean>("has_session");
export const activeReview = () => invoke<string | null>("active_review");
export const postNote = (
  text: string,
  file: string | null,
  line: number | null,
  lineContent: string | null,
  chapter: string | null = null,
  inReplyTo: number | null = null,
  attachments: Attachment[] = [],
  on: Spot | null = null,
  ask: string | null = null,
) => invoke<SessionEvent[]>("post_note", { text, file, line, lineContent, chapter, inReplyTo, attachments, on, ask });

/** An image or a short video that goes with a message, saved in the
 *  review's assets. A video may name a still `poster` for its thumbnail,
 *  and either may carry a one-line `caption`. */
export interface Attachment { path: string; media_type: string; caption?: string | null; poster?: string | null }
/** Save a dropped or pasted image (base64) into the review's assets. */
export const saveAttachment = (data: string, mediaType: string, review: string | null) => invoke<Attachment>("save_attachment", { data, mediaType, review });
/** One of the review's attachments (or a video's poster), as a data: URL. */
export const attachmentImage = (path: string) => invoke<string>("attachment_image", { path });

export const initialRepo = () => invoke<string | null>("initial_repo");
export const initialRevision = () => invoke<string | null>("initial_revision");
export const pickRepoFolder = () => invoke<string | null>("pick_repo_folder");
export const loadDiff = (path: string, staged: boolean, revision: string | null) => invoke<DiffPayload>("load_diff", { path, staged, revision });
export const listDecisions = () => invoke<Decision[]>("list_decisions");
/** The new side of a file as the diff on screen sees it, one entry per line. */
export const fileText = (path: string, staged: boolean, revision: string | null, file: string) =>
  invoke<string[]>("file_text", { path, staged, revision, file });
export const decide = (summary: DiffFacts, verdict: Verdict, reason: string | null, source: string | null, digest: string | null) =>
  invoke<Decision[]>("decide", { summary, verdict, reason, source, digest });

/** Which Mac this is, as every phone screen shows it. */
export interface Machine { id: string; name: string; color: string }
export interface PairedDevice { id: string; name: string; paired_at_ms: number; last_seen_ms: number }
export interface PhoneStatus { enabled: boolean; machine: Machine | null; url: string | null; devices: PairedDevice[] }
export interface Pairing { url: string; svg: string; expires_in_ms: number }
export const phoneStatus = () => invoke<PhoneStatus>("phone_status");
export const phonePairing = () => invoke<Pairing>("phone_pairing");
export const phoneRevoke = (id: string) => invoke<PairedDevice[]>("phone_revoke", { id });

/** An image from one side of the diff on screen, as a data: URL. */
export const fileImage = (path: string, staged: boolean, revision: string | null, file: string, old: boolean) =>
  invoke<string>("file_image", { path, staged, revision, file, old });

/** A newer build waiting beside this one: scripts/auto-install.sh's for a
 *  checkout, or a downloaded release, whose `commit` is its version. */
export interface Update { commit: string; subject: string }
export const updateReady = () => invoke<Update | null>("update_ready");
export const restartForUpdate = () => invoke<void>("restart_for_update");

/** Whether Claude Code has the review skill this build ships. */
export type SkillStatus = "missing" | "installed" | "different";
export const skillStatus = () => invoke<SkillStatus>("skill_status");
/** Copy the skill into ~/.claude/skills. A different copy already there
 *  is only replaced when `replace` is set. */
export const installSkill = (replace: boolean) => invoke<SkillStatus>("install_skill", { replace });
/** Show the skill files in Finder. */
export const revealSkill = () => invoke<void>("reveal_skill");
/** Build the tour's sample review; returns its path in the inbox. */
export const startSample = () => invoke<string>("start_sample");
/** The tour's sample review, by its file name. */
export const isSample = (path: string | null | undefined) => !!path && path.endsWith("-sample-tour.jsonl");

/** Open a web or mail link with the system's default handler. Refused
 *  for anything but http, https and mailto. */
export const openExternal = (url: string) => invoke<void>("open_external", { url });

/** Settle a thread as the reviewer: the answer is accepted. `seen` is
 *  the last message of it on screen; refused if more has been said. */
export const resolveThread = (thread: number, seen: number) => invoke<SessionEvent[]>("resolve_thread", { thread, seen });
export const answerQuestion = (question: number, text: string, seen: number, attachments: Attachment[] = []) => invoke<SessionEvent[]>("answer_question", { question, text, seen, attachments });

/** The commits each of `hashes` names in the open review's repos. A hash
 *  left out of the answer isn't a commit there. */
export const citeCommits = (hashes: string[]) => invoke<Record<string, CommitCite>>("cite_commits", { hashes });
/** A cited commit: its message and its diff against its first parent. */
export interface CommitView extends CommitCite {
  body: string;
  diff: DiffPayload;
}
export const commitView = (hash: string) => invoke<CommitView>("commit_view", { hash });
/** The GitHub repo `#123` refers to in the open review, if there is one. */
export const githubRemote = () => invoke<GithubRepo | null>("github_remote");
/** A pull request or issue's title, author and date, from GitHub. */
export const githubIssue = (number: number) => invoke<IssueCite>("github_issue", { number });
/** The file each path names, and where each name is defined, in the
 *  open review's repos at the revision under review. */
export const citeCode = (paths: string[], names: string[]) => invoke<{ paths: Record<string, string>; names: Record<string, CodePlace> }>("cite_code", { paths, names });
