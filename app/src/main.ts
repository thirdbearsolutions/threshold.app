// Threshold app shell: the inbox of reviews agents have handed over, and
// the review itself (brief, narrative, threads, verdict). Also reviews a
// repo's working tree, staged or revision diff directly. No framework.

import type { BundlePayload, Pairing, PhoneStatus, UiPlace, Update, Chapter, ChapterState, Decision, DiffFile, DiffSize, HunkRef, LineAnchor, Mark, NotificationTarget, Pin, Place, Presence, ReviewSummary, DiffFacts, SessionEvent, Verdict } from "./api";
import { attachmentsLabel, brokenLabel, isVideo, stepIndex } from "./media";
import { pinState, revisionLabel, reposLabel, shortName, type RepoView } from "./repos";
import { activeReview, chapterStates, decide, hasSession, loadPlace, savePlace, initialRepo, initialRevision, lineAnchors, listDecisions, listReviews, fileText, loadBundle, loadDiff, markChapter, nativeNotifications, notify, openReview, phonePairing, phoneRevoke, phoneStatus, pickRepoFolder, postNote, reviewRepo, reviewSizes, sessionEvents, setArchived, deleteReview, fileImage, updateReady, restartForUpdate, approveStack, apartParts, type Apart, hiddenParts, hiddenView, type Hidden, noteToLayer, type About, skillStatus, installSkill, revealSkill, startSample, isSample, openExternal, resolveThread, answerQuestion, saveAttachment, attachmentImage, citeCommits, citeCode, commitView, githubRemote, githubIssue, type CommitView, type Attachment, type SkillStatus, itemContent, markItem, revealItem, type ItemContent, type Spot, wakeSetting, wakeReview, wakeStatus, wakeStop, labSetting, runPage, type LabSetting } from "./api";
import { ASKS, ASK_MENU, askedFor, askRequest, clock, formLabel, formOf, hasScript, itemOf, itemsOf, lineOf, notesOn, parseTable, pendingAsks, spotLabel, type AskKind, type Item, type Subject } from "./alongside";
import { splitRequest } from "./split";
import { listen } from "@tauri-apps/api/event";
import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";
import { gapsAround, layout, open as openGap, sizeOf, spanOf, STEP, type Gap, type Opened } from "./context";
import { DraftMemory } from "./drafts";
import { presenceLine, wakeOffer, WAKE_WAIT_MS, type WakeRun, type WakeSetting } from "./presence";
import { ACK_MARK, ALIVE_ONLY, BRING_BACK, ackOf, pendingShort, firstUnread, openThreads, pendingText, unseenDue, repeatedFlags, resolutionOf, splitAtRestart } from "./threads";
import { arrange, collapseStacks, firstToRead, layerLabel, numberingProblems, projectName, projectsIn, setAside, type InboxView } from "./inbox";
import { conditions, edges, groupFor, leaves, links, names, nextPart, partState, partsAbove, partsOn, pathTo, readable, tally, type Group, type Node as GroupPart } from "./group";
import { countRefs, fileRun, hunkRows, isFolded, pathOf, runsOf, type FileRun, type HunkEntry } from "./outline";
import { ScrollMemory } from "./scroll";
import { changesOf, isMarkdown, proseText, renderMarkdown, renderProse, renderProseInline, resolveRepoPath } from "./markdown";
import { foldUnchanged } from "./mdfold";
import { activates, linkAction, linkTitle, OpenOnce } from "./links";
import { citeDate, codeRefs, excerptRange, findCites, findPaths, issueUrl, wholeCite, type Cite, type CommitCite, type GithubRepo, type IssueCite, type CodePlace } from "./cites";
import { formatTime, h } from "./util";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { initTheme, isDark } from "./theme";
import { openPicker } from "./picker";
import { after, atLaunch, entriesOf, loadSeen, saveSeen, type Entry } from "./whatsnew";
import changelog from "../../CHANGELOG.md?raw";
import { getVersion } from "@tauri-apps/api/app";
import { runTour, tourRunning, type TourStep } from "./tour";
import { isRetired } from "./diagnostics";
import { excerpt, grouped, matchRanges, pieces, search, step as stepHit, type Hit, type Searchable } from "./search";
import { qName, questionsOf, type Question } from "./questions";

/** What the reading pane shows: the files, the narrative, or on a group's
 *  own page its parts. */
type Page = "files" | "narrative" | "parts" | "item";

const state = {
  repoPath: null as string | null,
  staged: false,
  // The revision spec being reviewed, e.g. "main...HEAD". Non-empty means
  // the working-tree/staged toggle does not apply.
  revision: "",
  // What the loaded diff actually came from, as reported by the backend,
  // rather than what the input currently reads — the two differ while a
  // spec is half-typed, and the decision must record the former.
  source: null as string | null,
  // The two commits the diff on screen was actually taken between. null
  // means the working tree is one side of it, and so what is on screen
  // can change while it is being read.
  pin: null as Pin | null,
  /** For a review across several repos, each repo's part of the diff. */
  repos: [] as RepoView[],
  // SHA-256 of the diff on screen, quoted by the verdict so an approval
  // names the change rather than the question that produced it.
  digest: "",
  // Set when the backend reports that an unpinned diff has moved since
  // this one was rendered. Cleared only by reloading, so it cannot be
  // scrolled past.
  drifted: false,
  loading: false,
  error: null as string | null,
  files: [] as DiffFile[],
  summary: null as DiffFacts | null,
  // Whether a long list of deleted files is spelled out. Closed, the
  // count still says what matters; open, the list scrolls in its own box
  // so it cannot push the rest of the rail off screen.
  deletedOpen: false,
  selectedFile: 0,
  reason: "",
  decisions: [] as Decision[],
  view: "diff" as "diff" | "history" | "phone",
  // Phone access on this Mac: which machine it is, and which phones may
  // reach it. null until first asked.
  phone: null as PhoneStatus | null,
  // Whether Claude Code has the review skill; null until asked.
  skill: null as SkillStatus | null,
  skillBusy: false,
  // The QR on screen while the Phone view is open. Replaced before its
  // token expires, so what is on screen always works.
  pairing: null as Pairing | { error: string } | null,
  decided: null as Verdict | null,
  submitting: false,
  // The review conversation. `session` is false when Threshold was opened
  // by hand rather than handed a session by an agent, and the whole thread
  // affordance is hidden.
  session: false,
  events: [] as SessionEvent[],
  // What was said before Claude last re-sent the review: shown on request,
  // counted nowhere. Empty for a review never re-sent.
  history: [] as SessionEvent[],
  // The line the human is annotating, if any.
  composing: null as { file: string; line: number; content: string } | null,
  // The agent's narrative reading of this diff, and how completely it
  // accounts for it. null when it has not sent one for this revision.
  bundle: null as BundlePayload | null,
  // "files" is the ground truth and stays one click away at all times.
  view2: "files" as Page,
  // On a group's own page: which stack or bundle in it, "" for the whole.
  groupNode: "",
  // What Claude made that is open, when the page is "item": which one,
  // and which of its files ("" for the one it opens on).
  item: { id: 0, file: "" },
  // That page with everything around it put away.
  itemFull: false,
  // Markdown files in items being read as their source, by itemFileKey.
  itemSource: new Set<string>(),
  // Where in an item the comment box is open, if it is.
  composingSpot: null as Spot | null,
  // The right-click menu, and what it is about.
  askMenu: null as { x: number; y: number; about: Subject; comment: (() => void) | null; copy: string; aside?: MenuAside } | null,
  // The dialog that asks Claude to make something, and over which review.
  ask: null as { review: string; kind: AskKind; about: Subject; replaces: number | null } | null,
  // Parts of the open group that no longer sit on what they build on.
  apart: [] as Apart[],
  /** Parts of the open group starting from a join with code in no part. */
  hidden: [] as Hidden[],
  // A thread just opened for its new replies: the next render lands its
  // scrolling region on the first of them, once, instead of where it was
  // last left.
  landOn: null as { key: string; seq: number } | null,
  // Where that thread's new replies began, marked with a "New" rule for
  // as long as it stays open, since opening it marks them read.
  newFrom: null as { review: string; root: number; seq: number } | null,
  // The inbox. Present whether or not any agent is running.
  reviews: [] as ReviewSummary[],
  // Diff size of each waiting review, by path. Arrives after the list.
  sizes: {} as Record<string, DiffSize>,
  activeReview: null as string | null,
  // Reading a stack's whole change, first layer's base to last layer's
  // head, from the layer named here; null otherwise. See enterWholeStack.
  wholeStack: null as { back: string } | null,
  // Where each composer's note goes when it isn't the layer on screen:
  // another layer of the same stack, by draft key.
  noteTargets: {} as Record<string, string>,
  // The Approve-all question is open under the action bar.
  confirmApproveAll: false,
  showInbox: true,
  // The inbox, or what has been archived. Not remembered: the archive is
  // somewhere you visit, and reopening on it would hide what is waiting.
  inboxView: "inbox" as InboxView,
  // The archived review whose Delete is asking to be confirmed.
  confirmDelete: null as string | null,
  // Count of waiting reviews at last check, so a genuinely new one can be
  // distinguished from a review merely gaining events.
  waitingSeen: 0,
  seenEvents: new Map<string, number>(),
  toasts: [] as { id: number; text: string; path?: string; thread?: number | null; item?: number }[],
  // Per-chapter mark and outstanding-note counts, folded from the log.
  chapterStates: [] as ChapterState[],
  // Where each line thread sits in the diff on screen, by root seq. Never
  // the line number a note was written with: that is only true of the
  // commits it was written against.
  anchors: new Map<number, LineAnchor>(),
  activeChapter: 0,
  // The chapter whose comment box is open, if any.
  composingChapter: null as string | null,
  // The thread open as a modal over the review pane, by its root seq.
  // Belongs to the review pane: opened from a note where it sits, and it
  // leaves the chat pane exactly as it was.
  openThread: null as number | null,
  // The review the "Ask for a split" dialog is open over, if it is.
  splitAsk: null as string | null,
  // A message's images and videos shown full size, and which of them.
  lightbox: null as { items: Attachment[]; index: number; opener?: string } | null,
  /** A commit cited in the conversation, opened to read: its hash as
   *  written, and once loaded, its message and diff. */
  commitView: null as { hash: string; view?: CommitView; error?: string; opener?: HTMLElement } | null,
  /** A file named in the conversation, opened to read at the review's
   *  revision because it isn't part of the change on screen. */
  codeView: null as { file: string; line: number | null; opener?: HTMLElement; placed?: boolean } | null,
  // The thread open in the chat pane, or null for the channel. Belongs to
  // the chat pane, and nothing the review pane does moves it.
  chatThread: null as number | null,
  // Unchanged code opened around hunks, by diff digest and file, then gap
  // index. Keyed by digest so a revision, whose hunks sit elsewhere, starts
  // closed rather than opening the wrong lines.
  opened: {} as Record<string, Record<number, Opened>>,
  // The new side of each file whose context has been asked for.
  fileText: new Map<string, string[] | "loading" | { error: string }>(),
  // Images from the diff's commits, by digest, side and path.
  images: new Map<string, string | "loading" | { error: string }>(),
  // Rendered Markdown runs the reviewer has unfolded in full, by run.
  mdUnfolded: new Set<string>(),
  // Generated files the reviewer has opened or folded, by contextKey.
  generatedOpen: new Map<string, boolean>(),
  // Whether OS notifications will be shown, and report their clicks.
  native: false,
  // Where the reviewer was, per review and chapter. Persisted so a review
  // read across two sittings does not start over.
  place: { review: null, scroll: {}, chapter: {}, mode: {}, read: {} } as Place,
  // A newer build waiting to be restarted into, if any.
  update: null as Update | null,
};
const app = document.getElementById("app")!;

/** Load the diff for `path`.
 *
 *  `keepPlace` is for reloading the review already being read — a
 *  revision arriving — where the reviewer's file, view and chapter are
 *  theirs, not something the reload gets to choose again. */
async function loadFor(path: string, keepPlace = false): Promise<void> {
  const keepFile = keepPlace ? fileKey(state.files[state.selectedFile]) : null;
  state.repoPath = path;
  state.loading = true;
  state.error = null;
  state.decided = null;
  render();
  try {
    const payload = await loadDiff(path, state.staged, state.revision.trim() || null);
    state.files = payload.files;
    state.summary = payload.summary;
    state.source = payload.source;
    state.pin = payload.pin;
    state.repos = payload.repos ?? [];
    if (payload.digest !== state.digest) {
      state.opened = {};
      state.fileText.clear();
      state.images.clear();
    }
    state.digest = payload.digest;
    state.drifted = false;
    state.selectedFile = Math.max(0, keepFile ? state.files.findIndex((f) => fileKey(f) === keepFile) : 0);
    state.bundle = state.session ? await loadBundle(path, state.staged, state.revision.trim() || null) : null;
    await refreshChapterStates();
    // A narrative that no longer exists for this revision must not leave
    // the reviewer looking at a stale one.
    // Open on the narrative when there is one — it is the better first
    // read — but only when it accounts for the whole diff. A partial
    // narrative must not be the first thing seen.
    if (state.view2 === "parts" || state.view2 === "item") { /* a group opens on its parts, whatever its diff says; and an item isn't part of the diff */ }
    else if (!state.bundle) state.view2 = "files";
    // Only when the reviewer has not already chosen for this review: a
    // saved choice is theirs, and overriding it on every open is why a
    // restart used to put them back on the narrative.
    else if (!keepPlace && !(state.activeReview && state.place.mode[state.activeReview]) && state.bundle.coverage.unbundled.length === 0 && state.bundle.coverage.phantom.length === 0) state.view2 = "narrative";
    if (state.bundle) state.activeChapter = Math.max(0, Math.min(state.activeChapter, lastChapterIndex()));
  } catch (e) {
    state.error = String(e);
    state.files = [];
    state.summary = null;
    state.source = null;
    state.pin = null;
    state.repos = [];
    state.digest = "";
  } finally {
    state.loading = false;
    render();
  }
}

async function refreshEvents(): Promise<void> {
  if (!state.session) return;
  state.events = visibleEvents(await sessionEvents());
  await refreshChapterStates();
  render();
}

/** The log as the reviewer sees it: what has been said since Claude last
 *  re-sent the review, with the rest kept aside as history, and a flag
 *  the agent re-sent word for word shown once (threads.ts). A thread open
 *  on a copy that is now hidden moves to the copy shown in its place, so
 *  it doesn't close under the reviewer. */
function visibleEvents(all: SessionEvent[]): SessionEvent[] {
  const { view: events, history } = splitAtRestart(all);
  state.history = history;
  // A thread carried over from before a re-send moves into the history
  // once it is settled: whatever had it open lets go of it.
  const gone = new Set(history.map((e) => e.seq));
  if (state.openThread != null && gone.has(state.openThread)) state.openThread = null;
  if (state.chatThread != null && gone.has(state.chatThread)) state.chatThread = null;
  const hidden = repeatedFlags(events);
  if (!hidden.size) return events;
  if (state.openThread != null && hidden.has(state.openThread)) state.openThread = hidden.get(state.openThread)!;
  if (state.chatThread != null && hidden.has(state.chatThread)) state.chatThread = hidden.get(state.chatThread)!;
  return events.filter((e) => !hidden.has(e.seq));
}

/** Everything folded from the log and the diff together: chapter tallies,
 *  and where each line thread now sits. Refreshed whenever either moves. */
async function refreshChapterStates(): Promise<void> {
  state.anchors = state.session ? new Map((await lineAnchors().catch(() => [])).map((a) => [a.seq, a])) : new Map();
  const chs = state.bundle?.chapters ?? [];
  // Each chapter's files, so flags can be tallied per chapter: the log
  // knows which file a flag is on and nothing about chapters.
  const files = chs.map((c) => [...new Set(c.hunks.map((hk) => hk.file))]);
  // And their hunks, so a flag in one part of a split hunk counts only
  // for the chapter that shows that part.
  state.chapterStates = chs.length ? await chapterStates(chs.map((c) => c.title), files, chs.map((c) => c.hunks)) : [];
}

// Every composer's unsent text, by key. See drafts.ts for the rule;
// render() is the only thing that applies it.
const drafts = new DraftMemory();
// A render that arrived while an input method was composing, owed once it ends.
let renderWaiting = false;

/** Set once launch has put the saved place back. Until then the screen
 *  is the default one, and saving it would overwrite what was saved. */
let restored = false;
let savedUi = "";

/** Remember how the window looks now, if that changed since it was last
 *  saved. Called after every render, so a toggle is remembered by being
 *  on screen rather than by each toggle remembering to save itself. */
function persistUi(): void {
  if (!restored) return;
  const ui: UiPlace = { ...(state.place.ui ?? {}) };
  ui.view = state.view;
  ui.show_inbox = state.showInbox;
  ui.deleted_open = state.deletedOpen;
  // The page of a stack that has no log of its own isn't a folder: it
  // comes back through one of its layers.
  ui.stack = state.wholeStack?.back ?? null;
  ui.folder = !state.activeReview && !state.wholeStack && state.repoPath ? { repo: state.repoPath, staged: state.staged, revision: state.revision } : null;
  const review = state.activeReview;
  if (review) {
    const file = fileKey(state.files[state.selectedFile]);
    if (file && !state.loading) ui.file = { ...ui.file, [review]: file };
    const thread = { ...ui.thread };
    if (state.chatThread != null) thread[review] = state.chatThread;
    else delete thread[review];
    ui.thread = thread;
    state.place.review = review;
    state.place.chapter[review] = state.activeChapter;
  }
  const text = JSON.stringify([ui, review, state.activeChapter, review ? state.place.mode[review] : null]);
  if (text === savedUi) return;
  savedUi = text;
  state.place.ui = ui;
  void savePlace(state.place);
}

// Every scrolling region's position, by key. See scroll.ts for the rule;
// render() is the only thing that applies it.
const scroll = new ScrollMemory();

/** A scroll key scoped to the review being read, so two reviews' chapter
 *  threes are different places. */
function scrollKey(region: string): string {
  return `${state.activeReview ?? ""}|${region}`;
}

/** The key of the review pane's reading surface at a location. */
function readingKey(loc: { view2: Page; chapter: number; file: number; node?: string; item?: { id: number; file: string } }): string {
  if (loc.view2 === "parts") return scrollKey(`parts:${loc.node ?? state.groupNode}`);
  if (loc.view2 === "item") return scrollKey(`item:${(loc.item ?? state.item).id}:${(loc.item ?? state.item).file}`);
  return scrollKey(loc.view2 === "narrative" ? `narrative:${loc.chapter}` : `files:${fileKey(state.files[loc.file]) ?? ""}`);
}

/** Persist where the reviewer is: review, chapter, view, and every scroll
 *  position in it, so a review read across two sittings does not start
 *  over. */
function rememberPlace(): void {
  const key = state.activeReview;
  if (!key) return;
  state.place.review = key;
  state.place.chapter[key] = state.activeChapter;
  state.place.scroll[key] = scroll.snapshot(`${key}|`);
  void savePlace(state.place);
}

/** What no chapter claims, as the narrative's last pages: what the agent
 *  left out, then generated files. */
function extraPages(): { kind: "unbundled" | "generated"; refs: HunkRef[] }[] {
  const cov = state.bundle?.coverage;
  if (!cov) return [];
  return [
    { kind: "unbundled" as const, refs: cov.unbundled },
    { kind: "generated" as const, refs: cov.generated },
  ].filter((p) => p.refs.length > 0);
}

/** The index of the last page of the narrative, counting those. */
function lastChapterIndex(): number {
  return (state.bundle?.chapters.length ?? 0) + extraPages().length - 1;
}

function fileKey(f: DiffFile | undefined): string | null {
  return f ? f.new_path ?? f.old_path ?? null : null;
}

/** A place in the review pane: enough to put the reader back exactly. */
interface Loc {
  view2: Page;
  chapter: number;
  file: number;
  node: string;
  item: { id: number; file: string };
  scroll: number;
}

// Back and forward for the review pane, like a browser's. Only the review
// pane has history: the chat pane moving is never a reason to lose where
// you were reading, and going back in one must not move the other.
const nav = { back: [] as Loc[], forward: [] as Loc[] };

function here(): Loc {
  const loc = { view2: state.view2, chapter: state.activeChapter, file: state.selectedFile, node: state.groupNode, item: state.item };
  return { ...loc, scroll: scroll.get(readingKey(loc)) };
}

function samePage(a: Loc, b: Loc): boolean {
  return a.view2 === b.view2 && (a.view2 === "parts" ? a.node === b.node : a.view2 === "item" ? a.item.id === b.item.id && a.item.file === b.item.file : a.view2 === "narrative" ? a.chapter === b.chapter : a.file === b.file);
}

/** Record where the reader is before taking them somewhere else. */
function pushNav(): void {
  const at = here();
  const top = nav.back[nav.back.length - 1];
  // Twenty pixels of scrolling on one page is not a place worth a step.
  if (top && samePage(top, at) && Math.abs(top.scroll - at.scroll) < 20) return;
  nav.back.push(at);
  if (nav.back.length > 100) nav.back.shift();
  nav.forward = [];
}

function showLoc(loc: Loc): void {
  state.view2 = loc.view2;
  state.activeChapter = loc.chapter;
  state.selectedFile = loc.file;
  state.groupNode = loc.node;
  state.item = loc.item;
  state.composingSpot = null;
  scroll.land(readingKey(loc), loc.scroll);
  render();
  rememberPlace();
}

function navBack(): void {
  const to = nav.back.pop();
  if (!to) return;
  nav.forward.push(here());
  showLoc(to);
}

function navForward(): void {
  const to = nav.forward.pop();
  if (!to) return;
  nav.back.push(here());
  showLoc(to);
}

/** Show a chapter, restoring where you last were in it.
 *
 *  Its own remembered offset, never the previous chapter's — arriving
 *  mid-chapter at an offset that belonged to something else is the
 *  disorientation that made chapters pages in the first place. A chapter
 *  opened for the first time starts at the top. */
function jumpToChapter(i: number): void {
  const to = Math.max(0, i);
  if (state.view2 === "narrative" && state.activeChapter === to) return;
  pushNav();
  state.activeChapter = to;
  state.view2 = "narrative";
  state.groupNode = "";
  render();
  rememberPlace();
}

function selectFile(i: number): void {
  if (state.view2 === "files" && state.selectedFile === i) return;
  pushNav();
  state.selectedFile = i;
  state.view2 = "files";
  state.groupNode = "";
  render();
  rememberPlace();
}

function setView(v: Page): void {
  if (state.view2 === v) return;
  pushNav();
  state.view2 = v;
  // A group's diff is all of it, so its page is the whole's again.
  state.groupNode = "";
  // Saved only here, where the reviewer chose it. A review with no
  // narrative opens on Files because it has to; saving that as a choice
  // would keep it there after Claude sends one.
  if (state.activeReview && v !== "parts" && v !== "item") state.place.mode[state.activeReview] = v;
  render();
  rememberPlace();
}

function stepChapter(delta: number): void {
  if (!state.bundle?.chapters.length) return;
  jumpToChapter(Math.min(lastChapterIndex(), Math.max(0, state.activeChapter + delta)));
}

async function setMark(chapter: string, mark: Mark, advance = false): Promise<void> {
  state.events = visibleEvents(await markChapter(chapter, mark));
  await refreshChapterStates();
  // Reading and signing off is a sequence, so marking a chapter read
  // carries you to the next one. Flagging a concern does not — you are
  // stopping to say something, not moving on.
  if (advance && state.activeChapter < lastChapterIndex()) jumpToChapter(state.activeChapter + 1);
  else render();
}

/** Post a note and fold the result in, without disturbing either pane. */
/** Who settled a thread, while nobody has said more in it since. */
function settledBy(root: number): "human" | "agent" | null {
  return resolutionOf(state.events, root);
}

/** The reviewer settling a thread: they have what they needed. Appended
 *  to the log like everything else, so the agent sees it too. */
async function resolve(root: number): Promise<void> {
  try {
    // What is on screen is what is being accepted.
    const seen = Math.max(root, ...threadOf(root).map((e) => e.seq));
    state.events = visibleEvents(await resolveThread(root, seen));
    await refreshChapterStates();
  } catch (e) {
    state.error = String(e);
  }
  render();
}

/** The line that says a thread is settled, and by whom. The reviewer's
 *  own resolution is a plain tick. Claude's is its claim to have dealt
 *  with the thread, worded and drawn as a claim until the reviewer
 *  agrees. */
function settledMark(by: "human" | "agent"): HTMLElement {
  return h("span", { class: `settled-mark by-${by}`, text: by === "human" ? "✓ resolved" : "claude says resolved" });
}

async function send(
  draftKey: string,
  at: { file?: string | null; line?: number | null; content?: string | null; chapter?: string | null; parent?: number | null; on?: Spot | null } = {},
): Promise<boolean> {
  // An image still being saved goes with this message, not the next.
  await savingImages.get(imageKey(draftKey));
  const taken = drafts.take(draftKey);
  const text = taken.trim();
  // Taken with the text, so a second Enter has nothing to send again,
  // and an image added meanwhile waits for the next message.
  const k = imageKey(draftKey);
  const images = pendingImages.get(k) ?? [];
  pendingImages.delete(k);
  if (!text && !images.length) {
    drafts.putBack(draftKey, taken);
    return false;
  }
  try {
    state.events = visibleEvents(await postNote(text, at.file ?? null, at.line ?? null, at.content ?? null, at.chapter ?? null, at.parent ?? null, images.map((x) => x.a), at.on ?? null));
    await refreshChapterStates();
  } catch (e) {
    // Put back what didn't go, ahead of anything added since.
    pendingImages.set(k, [...images, ...(pendingImages.get(k) ?? []).filter((x) => !images.some((y) => y.a.path === x.a.path))]);
    // Put it back: a failed send must not cost the reviewer what they wrote.
    drafts.putBack(draftKey, taken);
    state.error = String(e);
  }
  render();
  return true;
}

/** A textarea bound to a named draft. Its text, focus and cursor belong
 *  to drafts.ts, which render() applies; nothing here sets them. */
// ---- Images in a message --------------------------------------------

/** Images dropped or pasted into a composer and not yet sent, by draft
 *  key. Saved into the review's assets as they arrive; the note names
 *  them when it is sent. */
const pendingImages = new Map<string, { a: Attachment; url: string }[]>();
/** Saves still under way, by the same key: a send waits for them. */
const savingImages = new Map<string, Promise<void>>();
/** A composer's key for its images: they belong to one review. */
const imageKey = (key: string) => `${state.activeReview ?? ""}|${key}`;
const IMAGE_TYPES = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/** Save the images among `files` and hold them for the composer `key`. */
function addImages(key: string, files: File[]): Promise<void> {
  const k = imageKey(key);
  const run = (savingImages.get(k) ?? Promise.resolve()).then(() => saveImages(key, k, files));
  const done = run.finally(() => { if (savingImages.get(k) === done) savingImages.delete(k); render(); });
  savingImages.set(k, done);
  render();
  return done;
}

async function saveImages(key: string, k: string, files: File[]): Promise<void> {
  // The review it was dropped into, which the save must still be in.
  const review = state.activeReview;
  const images = files.filter((f) => f.type.startsWith("image/"));
  if (!images.length) state.error = "Only images can go with a message: PNG, JPEG, GIF or WebP.";
  for (const f of images) {
    // Said before it is read and sent, not after.
    if (f.size > 20 * 1024 * 1024) {
      state.error = `${f.name || "That image"} is over 20 MB, the most an attachment can be.`;
      continue;
    }
    if (!IMAGE_TYPES.includes(f.type)) {
      state.error = `${f.name || "That image"} is ${f.type}; only PNG, JPEG, GIF and WebP images can be attached.`;
      continue;
    }
    try {
      const url = await new Promise<string>((ok, fail) => {
        const r = new FileReader();
        r.onload = () => ok(String(r.result));
        r.onerror = () => fail(r.error);
        r.readAsDataURL(f);
      });
      const a = await saveAttachment(url.slice(url.indexOf(",") + 1), f.type, review);
      const list = pendingImages.get(k) ?? [];
      if (!list.some((x) => x.a.path === a.path)) list.push({ a, url });
      pendingImages.set(k, list);
      imageCache.set(a.path, url);
    } catch (e) {
      state.error = String(e);
    }
  }
  drafts.focus(key);
}

/** A textarea bound to a named draft, and the images waiting to go with
 *  it. Its text, focus and cursor belong to drafts.ts, which render()
 *  applies; nothing here sets them. With `images`, an image dropped or
 *  pasted into it goes with the message. */
function composer(key: string, placeholder: string, rows: number, onSubmit: () => void, onCancel: () => void, images = true): HTMLElement {
  // Any file is taken in hand, so the browser doesn't open it; one that
  // isn't an image is refused out loud.
  const take = (e: Event, files: FileList | null | undefined) => {
    const list = [...(files ?? [])];
    if (!list.length) return;
    e.preventDefault();
    void addImages(key, list);
  };
  const field = h("textarea", {
    class: "field composer",
    placeholder,
    // What is sent is shown as Markdown, to the reviewer and in the log
    // the agent reads as written.
    title: images
      ? "Markdown renders once sent: `code` in backticks, a blank line between paragraphs. Drop or paste an image to send it with the message."
      : "Markdown renders once sent: `code` in backticks, a blank line between paragraphs.",
    rows: String(rows),
    "data-draft": key,
    onInput: (e) => drafts.input(key, (e.target as HTMLTextAreaElement).value),
    onCompositionStart: () => drafts.compositionStart(key),
    onCompositionEnd: () => { drafts.compositionEnd(); if (renderWaiting) render(); },
    onKeyDown: (e) => {
      const ev = e as KeyboardEvent;
      if (ev.isComposing) return;
      if (ev.key === "Enter" && !ev.shiftKey) { ev.preventDefault(); onSubmit(); }
      if (ev.key === "Escape") { ev.preventDefault(); ev.stopPropagation(); onCancel(); }
    },
    // Copied text comes with a picture of itself from some apps (cells
    // from a spreadsheet): text on the clipboard is pasted as text.
    onPaste: images ? (e) => { const cb = (e as ClipboardEvent).clipboardData; if (!cb?.getData("text/plain")) take(e, cb?.files); } : undefined,
    onDragOver: images ? (e) => { if ([...((e as DragEvent).dataTransfer?.items ?? [])].some((i) => i.kind === "file")) { e.preventDefault(); field.classList.add("drop-target"); } } : undefined,
    onDragLeave: images ? () => field.classList.remove("drop-target") : undefined,
    onDrop: images ? (e) => { field.classList.remove("drop-target"); take(e, (e as DragEvent).dataTransfer?.files); } : undefined,
  });
  const waiting = images ? pendingImages.get(imageKey(key)) ?? [] : [];
  const saving = images && savingImages.has(imageKey(key));
  if (!waiting.length && !saving) return h("div", { class: "composer-wrap" }, field);
  return h(
    "div",
    { class: "composer-wrap" },
    field,
    h(
      "div",
      { class: "composer-images" },
      ...waiting.map(({ a, url }) =>
        h(
          "span",
          { class: "image-chip", title: a.path },
          h("img", { src: url, alt: "" }),
          h("button", {
            class: "image-chip-x",
            text: "×",
            title: "Don't send this image",
            onClick: () => { pendingImages.set(imageKey(key), waiting.filter((x) => x.a.path !== a.path)); drafts.focus(key); render(); },
          }),
        ),
      ),
      saving ? h("span", { class: "image-chip saving", text: "saving…" }) : "",
    ),
  );
}

/** What a message says, as plain words for a clipped preview. A message
 *  that is only images or videos says so. */
function saysText(e: SessionEvent): string {
  if (e.kind === "item") return `Made “${e.title ?? ""}”`;
  if (e.ask && e.text) {
    const added = proseText(askedFor(e.text));
    return `Asked for: ${e.ask.toLowerCase()}${added ? `. ${added}` : ""}`;
  }
  const words = proseText(e.text ?? "");
  const pics = attachmentsLabel(e.attachments);
  // The count first: a clipped preview would cut it off the end.
  return words && pics ? `${pics} · ${words}` : words || pics;
}

/** Each attachment's data: URL once loaded, by path, or why it couldn't be. */
const imageCache = new Map<string, string | "loading" | { error: string; at: number }>();

/** A file's data: URL, or "loading" while it is fetched, or why it can't
 *  be shown. A failed load is tried again a little later: the agent may
 *  write its reply before it has copied the file in. */
function mediaUrl(path: string): string | "loading" | { error: string; at: number } {
  let got = imageCache.get(path);
  if (typeof got === "object" && Date.now() - got.at > 10_000) {
    imageCache.delete(path);
    got = undefined;
  }
  if (got === undefined) {
    imageCache.set(path, "loading");
    attachmentImage(path)
      .then((url) => imageCache.set(path, url))
      .catch((err) => imageCache.set(path, { error: String(err), at: Date.now() }))
      .finally(render);
    return "loading";
  }
  return got;
}

/** Video elements, kept across renders by key: the DOM is rebuilt on
 *  every render, and a new element would start the video over. */
const videoNodes = new Map<string, HTMLVideoElement>();
/** How many times each message's attachment has been drawn in the render
 *  under way. One message can show in two places at once (beside its line
 *  and in the conversation), and each needs its own element. */
const drawnThisRender = new Map<string, number>();
function occurrence(key: string): string {
  const n = (drawnThisRender.get(key) ?? 0) + 1;
  drawnThisRender.set(key, n);
  return `${key}#${n}`;
}
function videoNode(key: string, src: string, full: boolean, path: string): HTMLVideoElement {
  const have = videoNodes.get(key);
  if (have && have.dataset.src === src) return have;
  const v = h("video", { src, preload: "metadata", playsinline: true, "data-src": src, "aria-label": "attached video" });
  // A file that claims to be a video but won't play becomes a broken
  // tile, not an empty box.
  v.addEventListener("error", () => {
    imageCache.set(path, { error: `${path} could not be played`, at: Date.now() });
    videoNodes.delete(key);
    render();
  });
  // The property, not just the attribute: only a muted video may play
  // on its own.
  v.muted = true;
  if (full) {
    v.autoplay = true;
    v.loop = true;
    v.controls = true;
    v.addEventListener("click", (ev) => ev.stopPropagation());
  } else {
    v.tabIndex = -1;
  }
  videoNodes.set(key, v);
  return v;
}

/** The images and videos on a message, as thumbnails that open full size.
 *  A video shows its poster, or its first frame. */
function renderAttachments(e: SessionEvent): HTMLElement | "" {
  const items = e.attachments ?? [];
  if (!items.length) return "";
  return h(
    "div",
    { class: "msg-images" },
    ...items.map((a, index) => {
      const at = occurrence(`${e.seq}|${index}`);
      const got = mediaUrl(a.path);
      // Shown as what the file is, whatever the event declared.
      const video = typeof got === "string" && got !== "loading" ? got.startsWith("data:video/") : isVideo(a);
      const caption = a.caption ? h("span", { class: "msg-image-caption", text: a.caption }) : "";
      if (typeof got === "string" && got !== "loading") {
        let face: HTMLElement;
        if (!video) face = h("img", { src: got, alt: a.caption || "attached image" });
        else {
          const poster = a.poster ? mediaUrl(a.poster) : null;
          face = typeof poster === "string" && poster !== "loading"
            ? h("img", { src: poster, alt: a.caption || "attached video" })
            : videoNode(`thumb|${at}`, got, false, a.path);
        }
        const open = () => { state.lightbox = { items, index, opener: at }; render(); };
        return h(
          "figure",
          { class: `msg-media${video ? " video" : ""}` },
          h("button", { class: "msg-image", "data-media": at, title: `${a.caption ? `${a.caption}\n` : ""}${a.path}\nOpen full size`, onClick: open }, face, video ? h("span", { class: "msg-play", "aria-hidden": "true", text: "▶" }) : ""),
          caption,
        );
      }
      // Missing or unreadable says so, with where it was meant to be.
      const loading = got === "loading";
      return h(
        "figure",
        { class: "msg-media" },
        h(
          "span",
          { class: `msg-image broken${loading ? " loading" : ""}`, title: typeof got === "object" ? got.error : a.path },
          loading ? "…" : h("span", { class: "broken-what", text: brokenLabel(a, typeof got === "object" ? got.error : "") }),
          loading ? "" : h("span", { class: "broken-path", text: a.path }),
        ),
        caption,
      );
    }),
  );
}

/** Close the full-size view, and give the keyboard back to the
 *  thumbnail it was opened from. */
function closeLightbox(): void {
  const opener = state.lightbox?.opener;
  state.lightbox = null;
  render();
  if (opener) document.querySelector<HTMLElement>(`.msg-image[data-media="${opener}"]`)?.focus();
}

/** Keys for the full-size view, taken before anything else sees them:
 *  a video's own controls keep the focus once clicked, and would
 *  otherwise swallow the arrows and Esc. Tab stays inside the view. */
function lightboxKeys(e: KeyboardEvent): void {
  if (!state.lightbox) return;
  if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    closeLightbox();
  } else if ((e.key === "ArrowLeft" || e.key === "ArrowRight") && state.lightbox.items.length > 1) {
    e.preventDefault();
    e.stopPropagation();
    stepLightbox(e.key === "ArrowLeft" ? -1 : 1);
  } else if (e.key === "Tab") {
    const box = document.querySelector<HTMLElement>(".lightbox");
    const stops = box ? [...box.querySelectorAll<HTMLElement>("button, video")] : [];
    if (!stops.length) return;
    e.preventDefault();
    const at = stops.indexOf(document.activeElement as HTMLElement);
    stops[stepIndex(at < 0 ? (e.shiftKey ? 0 : -1) : at, stops.length, e.shiftKey ? -1 : 1)].focus();
  }
}
window.addEventListener("keydown", lightboxKeys, true);

/** Step the full-size view through the message's attachments. */
function stepLightbox(by: number, fromButton = false): void {
  if (!state.lightbox || state.lightbox.items.length < 2) return;
  state.lightbox = { ...state.lightbox, index: stepIndex(state.lightbox.index, state.lightbox.items.length, by) };
  render();
  // Pressed again, the same button steps again rather than closing.
  if (fromButton) document.querySelector<HTMLElement>(`.lightbox-step.${by < 0 ? "prev" : "next"}`)?.focus();
}

/** An attachment at full size, over everything: an image at its natural
 *  size up to the window, a video playing muted and looping, with
 *  controls. The arrow keys step through the message's others. */
function renderLightbox(): HTMLElement | "" {
  const box = state.lightbox;
  if (!box) {
    for (const [k, v] of videoNodes) if (k.startsWith("full|")) { v.pause(); videoNodes.delete(k); }
    return "";
  }
  const a = box.items[box.index];
  if (!a) return "";
  const close = closeLightbox;
  const got = mediaUrl(a.path);
  const key = `full|${a.path}`;
  // Only the one on screen plays.
  for (const [k, v] of videoNodes) if (k.startsWith("full|") && k !== key) { v.pause(); videoNodes.delete(k); }
  const media =
    typeof got === "string" && got !== "loading"
      ? got.startsWith("data:video/")
        ? videoNode(key, got, true, a.path)
        : h("img", { src: got, alt: a.caption || "attached image" })
      : h("div", { class: "lightbox-missing", text: got === "loading" ? "…" : `${brokenLabel(a, got.error)}: ${a.path}` });
  const many = box.items.length > 1;
  const stop = (f: () => void) => (ev: Event) => { ev.stopPropagation(); f(); };
  return h(
    "div",
    { class: "modal-backdrop lightbox", role: "dialog", "aria-modal": "true", "aria-label": isVideo(a) ? "Attached video" : "Attached image", onClick: close, title: "Close (Esc)" },
    h(
      "figure",
      { class: "lightbox-figure" },
      media,
      a.caption || many
        ? h("figcaption", { class: "lightbox-caption", onClick: (ev) => ev.stopPropagation() }, a.caption ? h("span", { text: a.caption }) : "", many ? h("span", { class: "muted", text: `${box.index + 1} of ${box.items.length}` }) : "")
        : "",
    ),
    many ? h("button", { class: "btn small lightbox-step prev", text: "‹", title: "Previous (←)", "aria-label": "Previous", onClick: stop(() => stepLightbox(-1, true)) }) : "",
    many ? h("button", { class: "btn small lightbox-step next", text: "›", title: "Next (→)", "aria-label": "Next", onClick: stop(() => stepLightbox(1, true)) }) : "",
    h("button", { class: "btn small lightbox-close", text: "Close", "data-autofocus": "1", onClick: close }),
  );
}

/** Reviews waiting on a decision. Archived ones have been put away. */
function waitingCount(): number {
  // A group waiting is one thing waiting, as the list shows it, and what
  // it was split from isn't waiting at all.
  return collapseStacks(state.reviews.filter((r) => !r.archived)).filter((r) => !r.decided && !setAside(r)).length;
}

function titleOf(path: string): string {
  return state.reviews.find((r) => r.path === path)?.title ?? "another review";
}

function currentReviewTitle(): string {
  return state.reviews.find((r) => r.path === state.activeReview)?.title ?? "Review";
}

let toastId = 0;
let notifyAllowed = false;

/** Ask once, at startup, so the first real notification is not also a
 *  permission prompt the user has to dismiss before seeing it. */
async function initNotifications(): Promise<void> {
  try {
    notifyAllowed = await isPermissionGranted();
    if (!notifyAllowed) notifyAllowed = (await requestPermission()) === "granted";
  } catch {
    notifyAllowed = false;
  }
}

/** Tell the user something arrived, and where a click should take them.
 *
 *  Through the OS whenever it can, whether or not Threshold is in front:
 *  the reviewer is reading the diff, not watching the conversation, and a
 *  native banner is the one thing that reaches them without moving
 *  anything on screen. Clicking it comes back as `notification-open`.
 *
 *  Without native notifications — an unbundled dev build, or permission
 *  refused — an in-app toast does the same job, plus the plugin's
 *  notification when the window is behind other work. */
function toast(title: string, body: string, target: NotificationTarget, subtitle: string | null = null): void {
  void (async () => {
    if (state.native) {
      try {
        if (await notify(title, subtitle, body, target.review, target.thread)) return;
      } catch {
        // Fall through: a failed notification must not lose the message.
      }
    }
    const id = ++toastId;
    const text = subtitle ? `${title} · ${subtitle}` : title;
    state.toasts.push({ id, text, path: target.review ?? undefined, thread: target.thread, item: target.item });
    render();
    setTimeout(() => {
      state.toasts = state.toasts.filter((t) => t.id !== id);
      render();
    }, 6000);
    if (notifyAllowed && !document.hasFocus()) {
      try {
        sendNotification({ title: "Threshold", body: `${text}\n${body}` });
      } catch {
        // A failed notification must never take the in-app toast with it.
      }
    }
  })();
}

/** Follow a notification: to its thread, in the chat pane.
 *
 *  The review pane stays where it is. Reviewing chapter four while
 *  answering a question about chapter one is the point of having two
 *  panes; a notification that dragged the diff to chapter one would make
 *  them one pane again. Only a different review moves it, because the
 *  thread cannot be shown without its review. */
async function openTarget(target: NotificationTarget): Promise<void> {
  if (target.review && target.review !== state.activeReview) {
    const r = state.reviews.find((x) => x.path === target.review);
    if (!r) return;
    await selectReview(r);
  }
  if (target.item != null && itemOf(items(), target.item)) openItemPage(target.item);
  else if (target.thread != null) openChatThread(target.thread);
  else render();
}

function renderToasts(): HTMLElement | string {
  if (!state.toasts.length) return "";
  return h(
    "div",
    { class: "toasts" },
    ...state.toasts.map((t) =>
      h(
        "button",
        {
          class: "toast",
          onClick: () => {
            state.toasts = state.toasts.filter((x) => x.id !== t.id);
            void openTarget({ review: t.path ?? null, thread: t.thread ?? null, item: t.item });
          },
        },
        h("span", { class: "toast-dot" }),
        h("span", { text: t.text }),
      ),
    ),
  );
}

async function refreshReviews(): Promise<void> {
  state.reviews = await listReviews();
  render();
  void refreshSizes();
  void refreshApart();
  void syncWholeStack();
}

// One sizing at a time: it runs git once per unpinned review, and the
// inbox can change several times a second while an agent is talking.
// A change arriving mid-run is owed one more run, not one each.
let sizing = false;
let sizingOwed = false;
async function refreshSizes(): Promise<void> {
  if (sizing) { sizingOwed = true; return; }
  sizing = true;
  try {
    do {
      sizingOwed = false;
      state.sizes = await reviewSizes().catch(() => state.sizes);
      render();
    } while (sizingOwed);
  } finally {
    sizing = false;
  }
}

/** "1,240 lines · +1,100 −140": the total first, since it is what time is
 *  budgeted by, then which way it cuts. */
function sizeParts(added: number, removed: number): HTMLElement[] {
  const n = (x: number) => x.toLocaleString();
  return [
    h("span", { class: "size-total", text: `${n(added + removed)} line${added + removed === 1 ? "" : "s"}` }),
    h("span", { class: "file-stat added", text: `+${n(added)}` }),
    h("span", { class: "file-stat removed", text: `−${n(removed)}` }),
  ];
}

/** Ask which parts of the open group have come apart. */
async function refreshApart(): Promise<void> {
  const at = state.wholeStack?.back ?? state.activeReview;
  const [got, hid] = at && openGroup() ? await Promise.all([apartParts(at).catch(() => []), hiddenParts(at).catch(() => [])]) : [[], []];
  // Moved on while git was being asked.
  if (at !== (state.wholeStack?.back ?? state.activeReview) || (JSON.stringify(got) === JSON.stringify(state.apart) && JSON.stringify(hid) === JSON.stringify(state.hidden))) return;
  state.apart = got;
  state.hidden = hid;
  render();
}

/** Read the code a part's starting point holds that no part shows, in
 *  the read-only diff a cited commit opens in. */
async function openHidden(part: string, opener?: HTMLElement): Promise<void> {
  const at = state.wholeStack?.back ?? state.activeReview;
  if (!at) return;
  const key = `no-part:${part}`;
  state.commitView = { hash: key, opener };
  render();
  try {
    const view = await hiddenView(at, part);
    if (state.commitView?.hash === key) state.commitView.view = view;
  } catch (err) {
    if (state.commitView?.hash === key) state.commitView.error = String(err);
  }
  render();
}

/** Switch the whole review context: conversation, repo, revision, diff.
 *  `node` is which stack or bundle to open a group's log on. */
async function selectReview(r: ReviewSummary, node = ""): Promise<void> {
  // The find bar searched the review being left: it closes with it, and
  // puts back the Markdown files it switched there.
  if (find.open) {
    for (const f of find.shownAsDiff) setMdMode(f, "rendered", false);
    find.shownAsDiff.clear();
    find.open = false;
    find.current = -1;
  }
  state.confirmDelete = null;
  state.confirmApproveAll = false;
  state.noteTargets = {};
  rememberPlace();
  state.wholeStack = null;
  state.activeReview = r.path;
  state.commitView = null;
  state.codeView = null;
  // A hash that named nothing may since have been fetched.
  for (const [k, v] of commitCites) if (v === null) commitCites.delete(k);
  scroll.load(`${r.path}|`, state.place.scroll[r.path]);
  // Both panes' positions belong to the review they were in.
  state.chatThread = null;
  state.openThread = null;
  state.newFrom = null;
  state.landOn = null;
  state.splitAsk = null;
  state.ask = null;
  state.askMenu = null;
  state.composingSpot = null;
  state.itemFull = false;
  nav.back = [];
  nav.forward = [];
  state.activeChapter = state.place.chapter[r.path] ?? 0;
  const savedMode = state.place.mode[r.path];
  if (savedMode === "files" || savedMode === "narrative") state.view2 = savedMode;
  if (r.group) state.view2 = "parts";
  else if (state.view2 === "parts" || state.view2 === "item") state.view2 = "files";
  state.groupNode = node;
  state.apart = [];
  state.hidden = [];
  void refreshApart();
  // Reviews navigates between reviews; the contents navigates within one.
  // Both open at once leaves the diff — the evidence — as the narrowest
  // column on screen. Entering a review is going a level down, so the
  // list steps out of the way; the header button brings it back.
  state.showInbox = false;
  state.events = visibleEvents(await openReview(r.path));
  state.session = true;
  state.decided = null;
  state.revision = r.revision ?? [...state.events].reverse().find((e) => e.revision)?.revision ?? "";
  const repo = (await reviewRepo()) ?? r.repo;
  if (repo) await loadFor(repo);
  // Where the reviewer was inside this review: the file they had
  // selected and the thread they had open, when both still exist.
  const ui = state.place.ui;
  const file = ui?.file?.[r.path];
  const f = file ? state.files.findIndex((x) => fileKey(x) === file) : -1;
  if (f >= 0) state.selectedFile = f;
  const thread = ui?.thread?.[r.path];
  if (thread != null && state.events.some((e) => e.seq === thread)) {
    // Back in a review, its open thread may have new replies: land on
    // them, as opening it from the list would.
    landOnUnread(thread, `chat:${thread}`);
    state.chatThread = thread;
  }
  render();
}

async function openFolder(): Promise<void> {
  const folder = await pickRepoFolder();
  if (!folder) return;
  state.wholeStack = null;
  await loadFor(folder);
}

async function toggleStaged(staged: boolean): Promise<void> {
  if (state.staged === staged) return;
  state.staged = staged;
  // Picking working-tree or staged means abandoning a revision: the
  // backend ignores `staged` whenever a revision is set, so leaving the
  // field populated would show a diff the button did not ask for.
  state.revision = "";
  if (state.repoPath) await loadFor(state.repoPath);
}

async function applyRevision(spec: string): Promise<void> {
  if (state.revision === spec) return;
  state.revision = spec;
  if (state.repoPath) await loadFor(state.repoPath);
}

async function refresh(): Promise<void> {
  if (state.repoPath) await loadFor(state.repoPath);
}

async function submitDecision(verdict: Verdict): Promise<void> {
  if (!state.summary) return;
  state.submitting = true;
  state.error = null;
  render();
  try {
    state.decisions = await decide(state.summary, verdict, state.reason.trim() || null, state.source, state.digest || null);
    state.decided = verdict;
    state.reason = "";
  } catch (e) {
    state.error = String(e);
  } finally {
    state.submitting = false;
    render();
  }
}

async function openHistory(): Promise<void> {
  state.decisions = await listDecisions();
  state.view = "history";
  render();
}

let pairingTimer: number | undefined;

async function openPhone(): Promise<void> {
  state.view = "phone";
  window.clearInterval(pairingTimer);
  const tick = async () => {
    // Left the view: stop minting tokens nobody will scan.
    if (state.view !== "phone") return window.clearInterval(pairingTimer);
    state.phone = await phoneStatus();
    state.pairing = state.phone.enabled ? await phonePairing().catch((e) => ({ error: String(e) })) : null;
    render();
  };
  await tick();
  // Refreshed well inside the token's minute, and the device list with
  // it, so a phone that has just paired appears without a click.
  pairingTimer = window.setInterval(() => void tick(), 20_000);
}

async function revokeDevice(id: string): Promise<void> {
  const devices = await phoneRevoke(id);
  if (state.phone) state.phone = { ...state.phone, devices };
  render();
}

/** An SVG produced by the backend, as a node. Parsed rather than set as
 *  HTML, so nothing in it can run. */
function svgNode(svg: string): Node {
  const doc = new DOMParser().parseFromString(svg, "image/svg+xml");
  return document.importNode(doc.documentElement, true);
}

/** The Phone view: which Mac this is, a QR to pair a phone, and the
 *  phones already paired.
 *
 *  The machine's name and colour lead, because they are what the phone
 *  will show on every screen; seeing them here first is how the person
 *  learns which colour means this Mac. */
function renderPhone(): HTMLElement {
  const back = h("button", { class: "btn ghost small back-btn", text: "← Back", onClick: () => { state.view = "diff"; render(); } });
  const st = state.phone;
  if (!st) return h("div", { class: "phone-view" }, back, h("p", { class: "muted", text: "Loading…" }));
  if (!st.enabled || !st.machine) {
    return h(
      "div",
      { class: "phone-view" },
      back,
      h("h2", { text: "Phone access is off" }),
      h("p", { class: "muted", text: "Reach this Mac's reviews from your phone over Tailscale. From the Threshold repo, run:" }),
      h("pre", { class: "phone-cmd", text: "scripts/threshold-mobile-setup.sh" }),
      h("p", { class: "muted", text: "It installs Tailscale if needed, names this Mac, and restarts Threshold." }),
    );
  }
  const m = st.machine;
  const p = state.pairing;
  return h(
    "div",
    { class: "phone-view" },
    back,
    h(
      "div",
      { class: "phone-machine", style: `--machine: ${m.color}` },
      h("span", { class: "phone-swatch" }),
      h("div", {}, h("div", { class: "phone-name", text: m.name }), h("div", { class: "muted phone-url", text: st.url ?? "" })),
    ),
    h("p", { class: "muted", text: `Your phone shows “${m.name}” and this colour on every screen for this Mac.` }),
    h("h3", { text: "Pair a phone" }),
    !p
      ? h("p", { class: "muted", text: "Loading…" })
      : "error" in p
        ? h("div", { class: "error", text: p.error })
        : h(
            "div",
            { class: "phone-pair" },
            h("div", { class: "phone-qr" }, svgNode(p.svg)),
            h(
              "ol",
              { class: "phone-steps" },
              h("li", { text: "Install Tailscale on the phone and log in with the same account." }),
              h("li", { text: "Scan this code with the camera. It works once, and is replaced every 20 seconds." }),
              h("li", { text: `In Chrome: ⋮ → Add to Home screen. The icon is labelled “${m.name}”. (iPhone: Safari → Share → Add to Home Screen.)` }),
            ),
          ),
    h("h3", { text: "Paired phones" }),
    st.devices.length
      ? h(
          "div",
          {},
          ...st.devices.map((d) =>
            h(
              "div",
              { class: "history-row" },
              h("span", { class: "history-reason", text: d.name }),
              h("span", { class: "history-time muted", text: `paired ${formatTime(d.paired_at_ms)}` }),
              h("span", { class: "history-time muted", text: `seen ${ago(d.last_seen_ms)}` }),
              h("button", { class: "btn ghost small", text: "Revoke", onClick: () => void revokeDevice(d.id) }),
            ),
          ),
        )
      : h("p", { class: "muted", text: "None yet." }),
  );
}

/** Past this many deleted files the list folds behind its count. */
const DELETED_INLINE = 3;

/** The diff's facts, rendered at the foot of the rail directly above the
 *  buttons: the last thing read before deciding, not a banner already
 *  scrolled past. */
function renderFacts(summary: DiffFacts): HTMLElement {
  const label = state.revision ? state.revision : state.staged ? "staged" : "working tree";
  const warnings: HTMLElement[] = [];
  if (summary.has_deletions) {
    const n = summary.deleted_files.length;
    const count = `deletes ${n} file${n === 1 ? "" : "s"}`;
    warnings.push(
      n <= DELETED_INLINE
        ? h("div", { class: "facts-warn" }, h("span", { text: "⚠" }), h("span", { text: `${count}: ${summary.deleted_files.join(", ")}` }))
        : h(
            "div",
            { class: "facts-warn" },
            h("span", { text: "⚠" }),
            h(
              "div",
              { class: "facts-deleted" },
              h("button", {
                class: "facts-toggle",
                text: `${count} ${state.deletedOpen ? "▾" : "▸"}`,
                onClick: () => {
                  state.deletedOpen = !state.deletedOpen;
                  render();
                },
              }),
              state.deletedOpen ? h("ul", { class: "facts-files" }, summary.deleted_files.map((f) => h("li", { text: f, title: f }))) : "",
            ),
          ),
    );
  }
  if (summary.touches_tests) {
    warnings.push(h("div", { class: "facts-warn tests" }, h("span", { text: "⚠" }), h("span", { text: `touches ${summary.test_files.length} test file${summary.test_files.length === 1 ? "" : "s"}` })));
  }
  // Whether what is on screen can move is a fact about the change worth
  // as much as how many files it touches, and it belongs in the same
  // place: the last thing read before deciding.
  const pinned = pinState(state.pin, state.repos);
  if (!pinned.pinned && state.session) {
    warnings.push(
      h(
        "div",
        { class: "facts-warn unpinned" },
        h("span", { text: "⚠" }),
        h("span", { text: "not pinned: the working tree is one side of this diff, so it can change while you read it" }),
      ),
    );
  }
  return h(
    "div",
    { class: "facts" },
    h(
      "div",
      { class: "facts-source" },
      // Cut to fit: the whole stack's page diffs two full object ids,
      // and a branch range can be as long as its names. All of it is
      // on hover.
      h("span", { class: "facts-rev", text: revisionLabel(label), title: label }),
      // The commit, abbreviated the way git does. Quiet, because a pinned
      // review is the expected case — it is its absence that needs to
      // shout, and that is the warning above.
      pinned.pinned ? h("span", { class: "facts-pin", title: pinned.title, text: pinned.label }) : "",
    ),
    h(
      "div",
      { class: "facts-counts" },
      h("span", { text: `${summary.files_changed} file${summary.files_changed === 1 ? "" : "s"}` }),
      h("span", { class: "added", text: `+${summary.lines_added}` }),
      h("span", { class: "removed", text: `−${summary.lines_removed}` }),
    ),
    ...warnings,
  );
}

function statusBadge(status: DiffFile["status"]): HTMLElement {
  return h("span", { class: `status-badge status-${status}`, text: status[0].toUpperCase() });
}

/** Take the reading pane to a file run or a hunk on the page already
 *  shown. Recorded in the review pane's history first, like any other
 *  jump, so Back returns to where the reader was. */
function jumpWithin(selector: string): void {
  const el = document.querySelector<HTMLElement>(`.reading ${selector}`);
  if (!el) return;
  pushNav();
  // Instant, for the reason jumpToAnchor gives.
  el.scrollIntoView({ block: "start" });
  const pane = el.closest<HTMLElement>("[data-scroll]");
  if (pane) scroll.record(pane);
  const divider = el.querySelector<HTMLElement>(":scope > .file-band, :scope > .hunk-header");
  if (divider) {
    divider.classList.add("just-jumped");
    setTimeout(() => divider.classList.remove("just-jumped"), 1600);
  }
  spy();
}

/** The page's files and hunks, beneath its row in the navigator: the
 *  third and fourth levels, under the review and the chapter. `files` is
 *  false in the Files view, where the file is the row itself. */
function renderOutline(runs: FileRun[], files: boolean): HTMLElement | string {
  if (!runs.some((r) => r.hunks.length)) return "";
  return h(
    "div",
    { class: `outline${files ? "" : " hunks-only"}` },
    ...runs.flatMap((run, k) => [
      files
        ? h(
            "button",
            { class: "outline-file", "data-nav-run": String(k), title: run.path, onClick: () => jumpWithin(`[data-run="${k}"]`) },
            statusBadge(run.file.status),
            h("span", { class: "outline-name", text: shortName(run.path, state.repos.length > 0) }),
            h("span", { class: "outline-counts" }, ...(run.file.binary ? [h("span", { text: "binary" })] : [h("span", { class: "file-stat added", text: `+${run.added}` }), h("span", { class: "file-stat removed", text: `−${run.removed}` })])),
          )
        : "",
      // A run of one hunk is its file row already; a hunk row under it
      // would only say the same thing twice. A folded file has no hunks
      // on the page to go to.
      ...((files && run.hunks.length === 1) || folded(run.file) ? [] : run.hunks).map((e) =>
        h(
          "button",
          {
            class: "outline-hunk",
            "data-nav-hunk": e.key,
            title: `${run.path} ${e.lines}${e.context ? `  ${e.context}` : ""}`,
            onClick: () => jumpWithin(`[data-hunk="${CSS.escape(e.key)}"]`),
          },
          h("span", { class: "outline-lines", text: e.lines }),
          h("span", { class: "outline-context", text: e.context }),
          h("span", { class: "outline-counts" }, h("span", { class: "file-stat added", text: `+${e.added}` }), h("span", { class: "file-stat removed", text: `−${e.removed}` })),
        ),
      ),
    ]),
  );
}

// What the navigator last marked as on screen, so it is only brought into
// view when that changes.
let spied = "";

/** Mark, in the navigator, the file and hunk the reader is looking at.
 *
 *  The hunk is the last one whose top has passed a line a little below the
 *  top of the pane; at the very bottom, where a short last hunk can never
 *  reach that line, the last one on screen. Done by toggling classes rather
 *  than rendering: it runs on every scroll frame. */
function spy(): void {
  const pane = document.querySelector<HTMLElement>(".reading .diff-view");
  const nav = document.querySelector<HTMLElement>(".main-col > .group-outline, .main-col > .toc, .main-col > .file-list");
  if (!pane || !nav) return;
  const box = pane.getBoundingClientRect();
  const atBottom = pane.scrollTop + pane.clientHeight >= pane.scrollHeight - 2;
  const line = atBottom ? box.bottom - 1 : box.top + Math.min(120, pane.clientHeight / 3);
  let hunk: HTMLElement | null = null;
  for (const el of pane.querySelectorAll<HTMLElement>("[data-hunk]")) {
    if (el.getBoundingClientRect().top <= line) hunk = el;
    else break;
  }
  const run = hunk?.closest<HTMLElement>("[data-run]")?.dataset.run;
  const key = hunk ? `${state.view2}|${state.activeChapter}|${state.selectedFile}|${run}|${hunk.dataset.hunk}` : "";

  for (const el of nav.querySelectorAll(".in-view")) el.classList.remove("in-view");
  if (!hunk) { spied = ""; return; }
  const runRow = nav.querySelector<HTMLElement>(`[data-nav-run="${run}"]`);
  // A chapter can list the same hunk twice; the one between this run's
  // row and the next run's. A run of one hunk has no hunk row at all.
  const nextRun = nav.querySelector<HTMLElement>(`[data-nav-run="${Number(run) + 1}"]`);
  const hunkRow = [...nav.querySelectorAll<HTMLElement>(`[data-nav-hunk="${CSS.escape(hunk.dataset.hunk ?? "")}"]`)].find(
    (r) =>
      (!runRow || r.compareDocumentPosition(runRow) & Node.DOCUMENT_POSITION_PRECEDING) &&
      (!nextRun || r.compareDocumentPosition(nextRun) & Node.DOCUMENT_POSITION_FOLLOWING),
  );
  runRow?.classList.add("in-view");
  hunkRow?.classList.add("in-view");
  // Keep it visible as the reading moves on, but never tug the list while
  // the reader has the pointer in it.
  const shown = hunkRow ?? runRow;
  if (key !== spied && shown && !nav.matches(":hover")) shown.scrollIntoView({ block: "nearest" });
  spied = key;
}

function renderFileList(): HTMLElement {
  return h("div", { class: "file-list", "data-scroll": scrollKey("file-list") }, ...fileRows(), ...alongsideRows(), askFoot());
}

function fileRows(): (HTMLElement | string)[] {
  return state.files.flatMap((f, i) => {
    const path = f.old_path && f.new_path && f.old_path !== f.new_path ? `${f.old_path} → ${f.new_path}` : (f.new_path ?? f.old_path ?? "");
    // Name first, directory demoted beneath: a truncated full path makes
    // two files in the same directory indistinguishable, which is the
    // common case in a real change.
    const cut = path.lastIndexOf("/");
    const base = cut >= 0 ? path.slice(cut + 1) : path;
    const dir = cut >= 0 ? path.slice(0, cut) : "";
    const active = state.selectedFile === i && state.view2 !== "item";
    return [
      h(
        "button",
        {
          class: `file-row${active ? " active" : ""}`,
          "data-about": `file:${path}`,
          title: path,
          // The file already open: back to its top.
          onClick: () => (active && state.view2 === "files" ? jumpWithin(`[data-run="0"]`) : selectFile(i)),
        },
        h("div", { class: "file-name" }, statusBadge(f.status), h("span", { class: "file-base", text: base })),
        dir ? h("div", { class: "file-dir", text: dir }) : "",
        h(
          "div",
          { class: "file-counts" },
          ...(f.binary
            ? [h("span", { class: "file-hunks", text: "binary" })]
            : [h("span", { class: "file-stat added", text: `+${f.additions}` }), h("span", { class: "file-stat removed", text: `−${f.deletions}` })]),
          f.generated
            ? h("span", { class: "file-hunks", text: "generated" })
            : f.hunks.length > 1 ? h("span", { class: "file-hunks", text: `${f.hunks.length} hunks` }) : "",
        ),
      ),
      // The open file's hunks, under it. Only when this is the page being
      // read: a row in the solo layout's list is still the file view.
      active && (state.view2 === "files" || !state.session) ? renderOutline([fileRun(f)], false) : "",
    ];
  });
}

/** A thread where it was written. Compact on purpose — enough to see
 *  that a line was questioned and roughly what about, with the modal for
 *  actually reading and continuing it. */
const FLAG_GLYPH: Record<string, string> = { attention: "◆", caution: "▲", context: "•" };
const FLAG_WORD: Record<string, string> = { attention: "look here", caution: "careful", context: "for context" };

function flagGlyph(f: string): string {
  return FLAG_GLYPH[f] ?? "•";
}

/** Where a line thread is drawn: its resolved anchor, or — before
 *  anchors have loaded — where it was written. */
function placeOf(note: SessionEvent): { file: string; line: number; status: LineAnchor["status"] } | null {
  const a = state.anchors.get(note.seq);
  if (a) return a;
  return note.file && note.line != null ? { file: note.file, line: note.line, status: "current" } : null;
}

/** Links in rendered Markdown: a tooltip saying where each goes, and a
 *  different look for the ones that open in the browser. Following them
 *  is the document's handler (onLinkEvent). */
function dressLinks(root: ParentNode): void {
  for (const a of root.querySelectorAll("a")) {
    const href = a.getAttribute("href");
    a.title = linkTitle(href);
    if (linkAction(href).kind === "open") a.classList.add("ext");
    // A link that goes nowhere has no address for the webview to follow
    // by some route the handler does not see (its tooltip still says
    // where it pointed), and is not a stop on the way through with Tab.
    else a.removeAttribute("href");
  }
}

/** Rendered messages, by their text: the same few are drawn again on
 *  every render, and parsing each one each time adds up in a long
 *  review. */
const proseCache = new Map<string, string>();

/** What someone wrote in the review (a note, a reply, the brief, a
 *  chapter's summary), with its Markdown rendered. `inline` is for a
 *  one-line piece, which gets no paragraph around it. */
function prose(text: string, cls: string, inline = false): HTMLElement {
  const key = `${inline ? "i" : "b"}${text}`;
  let html = proseCache.get(key);
  if (html === undefined) {
    html = inline ? renderProseInline(text) : renderProse(text);
    if (proseCache.size > 2000) proseCache.clear();
    proseCache.set(key, html);
  }
  const el = h("div", { class: `prose ${cls}` });
  // markdown-it with HTML disabled: every tag here is one it wrote.
  el.innerHTML = html;
  dressLinks(el);
  dressCites(el);
  if (findOn("discussion")) markIn(el);
  return el;
}

// --- Commits and pull requests cited in the conversation ----------------
//
// "0784f2b20 (#294) added that call" is evidence, and checking it should
// not mean leaving the review. A hash becomes a link once git has found
// it in the review's repos; `#294` once the repo is known to be on
// GitHub. Until then, and for anything that isn't one, the text stays as
// written: a link that went nowhere would be a false lead.

/** What a hash names, by review and hash: a commit, `null` for nothing,
 *  or "asked" while git is being asked. */
const commitCites = new Map<string, CommitCite | null | "asked">();
let citesAsked = new Set<string>();
let citeTimer = 0;
/** The review's GitHub repo, by review. */
const remotes = new Map<string, GithubRepo | null | "asked">();
/** Pull requests and issues, by `owner/name#number`. */
const issueCites = new Map<string, IssueCite | { error: string } | "asked">();

function knownCommit(hash: string): CommitCite | null {
  const key = `${state.activeReview ?? ""}|${hash}`;
  const known = commitCites.get(key);
  if (known === undefined) {
    commitCites.set(key, "asked");
    citesAsked.add(hash);
    // One question to git for everything on screen, not one per hash.
    if (!citeTimer) citeTimer = window.setTimeout(askCommits, 0);
    return null;
  }
  return known === "asked" ? null : known;
}

async function askCommits(): Promise<void> {
  citeTimer = 0;
  const review = state.activeReview ?? "";
  const hashes = [...citesAsked];
  citesAsked = new Set();
  const found: Record<string, CommitCite> = {};
  // At most 200 to an answer, which is as many as the Mac side looks up.
  for (let i = 0; i < hashes.length; i += 200) {
    try {
      Object.assign(found, await citeCommits(hashes.slice(i, i + 200)));
    } catch {
      // No git, no repo: every hash stays plain text.
    }
  }
  for (const hash of hashes) commitCites.set(`${review}|${hash}`, found[hash] ?? null);
  if (Object.keys(found).length && state.activeReview === review) render();
}

function knownRemote(): GithubRepo | null {
  const review = state.activeReview ?? "";
  const known = remotes.get(review);
  if (known === undefined) {
    remotes.set(review, "asked");
    githubRemote().then(
      (gh) => { remotes.set(review, gh); if (gh && state.activeReview === review) render(); },
      () => remotes.set(review, null),
    );
    return null;
  }
  return known === "asked" ? null : known;
}

/** The link a citation becomes, or null while it isn't known to be one. */
function citeLink(c: Cite, text: string): HTMLElement | null {
  if (c.kind === "commit") {
    const commit = knownCommit(c.value);
    if (!commit) return null;
    return h("a", { class: "cite cite-commit", href: `#commit-${commit.oid}`, "data-cite": "commit", "data-hash": c.value, "aria-label": `Commit ${c.value}: ${commit.title}. Opens its diff.` }, text);
  }
  const gh = knownRemote();
  if (!gh) return null;
  return h("a", { class: "cite cite-issue ext", href: issueUrl(gh, c.value), "data-cite": "issue", "data-number": c.value, "aria-label": `#${c.value} on GitHub` }, text);
}

/** Turn the commits and pull requests cited in rendered prose into
 *  links. Not inside a link or a code block; inline code only when it
 *  is nothing but the citation. */
function dressCites(root: HTMLElement): void {
  for (const code of root.querySelectorAll("code")) {
    if (code.closest("pre, a")) continue;
    const text = code.textContent ?? "";
    const c = wholeCite(text);
    let link = c && citeLink(c, "");
    if (!link) {
      // Each reading is asked about; the first that names something wins.
      for (const ref of codeRefs(text)) {
        link = ref.kind === "path" ? pathLink(ref.path, ref.line, "") : nameLink(ref.name);
        if (link) break;
      }
    }
    if (!link) continue;
    code.replaceWith(link);
    link.append(code);
  }
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
    acceptNode: (n) => (n.parentElement?.closest("a, code, pre") ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT),
  });
  const nodes: Text[] = [];
  while (walker.nextNode()) nodes.push(walker.currentNode as Text);
  for (const t of nodes) {
    const found: { start: number; end: number; link: () => HTMLElement | null }[] = [
      ...findCites(t.data).map((c) => ({ start: c.start, end: c.end, link: () => citeLink(c, t.data.slice(c.start, c.end)) })),
      ...findPaths(t.data).map((p) => ({ start: p.start, end: p.end, link: () => pathLink(p.path, p.line, t.data.slice(p.start, p.end)) })),
    ].sort((a, b) => a.start - b.start);
    if (!found.length) continue;
    const out: (string | HTMLElement)[] = [];
    let at = 0;
    let linked = false;
    for (const c of found) {
      if (c.start < at) continue;
      const link = c.link();
      if (!link) continue;
      out.push(t.data.slice(at, c.start), link);
      at = c.end;
      linked = true;
    }
    if (!linked) continue;
    out.push(t.data.slice(at));
    t.replaceWith(...out.filter((p) => p !== ""));
  }
}

/** What a path or a name points at, by review: the file as the review
 *  shows it (or where a name is defined), `null` for nothing, or "asked"
 *  while git is being asked. */
const pathCites = new Map<string, string | null | "asked">();
const nameCites = new Map<string, CodePlace | null | "asked">();
let pathsAsked = new Set<string>();
let namesAsked = new Set<string>();
let codeTimer = 0;

function askCodeSoon(): void {
  if (!codeTimer) codeTimer = window.setTimeout(askCode, 0);
}

let codeAsking = false;

/** A path or name's key: the review, and the diff on screen, since a
 *  revision can move a file's lines or add a definition. */
function codeKey(what: string): string {
  return `${state.activeReview ?? ""}|${state.digest}|${what}`;
}

async function askCode(): Promise<void> {
  codeTimer = 0;
  // One question at a time; what arrives meanwhile waits for the next.
  if (codeAsking) { askCodeSoon(); return; }
  codeAsking = true;
  const keyOf = codeKey;
  const prefix = keyOf("");
  const paths = [...pathsAsked];
  const names = [...namesAsked];
  pathsAsked = new Set();
  namesAsked = new Set();
  try {
    const found = await citeCode(paths, names);
    for (const p of paths) pathCites.set(prefix + p, found.paths[p] ?? null);
    for (const n of names) nameCites.set(prefix + n, found.names[n] ?? null);
    if ((Object.keys(found.paths).length || Object.keys(found.names).length) && keyOf("") === prefix) render();
  } catch {
    // Not "nothing there": asked again on the next render.
    for (const p of paths) pathCites.delete(prefix + p);
    for (const n of names) nameCites.delete(prefix + n);
  } finally {
    codeAsking = false;
  }
}

function knownPath(path: string): string | null {
  const key = codeKey(path);
  const known = pathCites.get(key);
  if (known === undefined) {
    pathCites.set(key, "asked");
    pathsAsked.add(path);
    askCodeSoon();
    return null;
  }
  return known === "asked" ? null : known;
}

function knownName(name: string): CodePlace | null {
  const key = codeKey(name);
  const known = nameCites.get(key);
  if (known === undefined) {
    nameCites.set(key, "asked");
    namesAsked.add(name);
    askCodeSoon();
    return null;
  }
  return known === "asked" ? null : known;
}

function pathLink(path: string, line: number | null, text: string): HTMLElement | null {
  const file = knownPath(path);
  if (!file) return null;
  return h("a", { class: "cite cite-code", href: "#file", "data-cite": "file", "data-file": file, "data-line": line === null ? undefined : String(line), "aria-label": `${file}${line ? ` line ${line}` : ""}. Opens the file.` }, text);
}

function nameLink(name: string): HTMLElement | null {
  const at = knownName(name);
  if (!at) return null;
  return h("a", { class: "cite cite-code", href: "#def", "data-cite": "def", "data-name": name, "data-file": at.file, "data-line": String(at.line), "aria-label": `${name}, defined at ${at.file} line ${at.line}. Opens it.` });
}

/** A file's text at the review's revision, for a preview: the same
 *  copy the diff's context and Markdown use. Fetched without a render,
 *  so a card open while it loads isn't torn down; `then` runs once it
 *  is in. */
function codeText(file: string, then: () => void): string[] | "loading" | { error: string } {
  const key = contextKey(file);
  const known = state.fileText.get(key);
  if (known !== undefined) return known;
  state.fileText.set(key, "loading");
  fileText(state.repoPath ?? "", state.staged, state.revision.trim() || null, file).then(
    (lines) => { state.fileText.set(key, lines); then(); },
    (e) => { state.fileText.set(key, { error: String(e) }); then(); },
  );
  return "loading";
}

/** The file of the change on screen whose path is `file`, if any. */
function diffFileOf(file: string): DiffFile | undefined {
  return state.files.find((f) => fileKey(f) === file);
}

/** Whether `line` of `file` is a line the diff on screen shows. */
function lineInDiff(file: DiffFile, line: number): boolean {
  return file.hunks.some((hk) => hunkRows(hk).rows.some((r) => r.n === line));
}

/** Where a click on a file or a name takes the reviewer: the line in
 *  the change when the change shows it, else the file opened to read. */
/** The line of the diff a click on `file` (at `line`) goes to: that
 *  line when a hunk shows it, the file's first line in the diff when no
 *  line is given, else null (the file opens to read instead). */
function jumpTarget(file: string, line: number | null): number | null {
  const inDiff = diffFileOf(file);
  if (!inDiff || inDiff.binary) return null;
  if (line !== null) return lineInDiff(inDiff, line) ? line : null;
  for (const hk of inDiff.hunks) {
    const n = hunkRows(hk).rows.find((r) => r.n !== null)?.n;
    if (n != null) return n;
  }
  return null;
}

function openCode(file: string, line: number | null, opener?: HTMLElement): void {
  hideCard();
  // Whatever it was opened from, a commit included, gives way to it.
  state.commitView = null;
  const target = jumpTarget(file, line);
  if (target !== null) {
    // The thread modal sits over the code it would jump to.
    state.openThread = null;
    goToLine(file, target);
    return;
  }
  state.codeView = { file, line, opener };
  render();
}

function closeCode(): void {
  const opener = state.codeView?.opener;
  state.codeView = null;
  render();
  // The link drawn in its place: the same kind, file, line and name.
  const d = opener?.dataset;
  const same = d ? [...document.querySelectorAll<HTMLElement>("a[data-cite]")].find((a) => a.dataset.cite === d.cite && a.dataset.file === d.file && a.dataset.line === d.line && a.dataset.name === d.name) : null;
  (opener?.isConnected ? opener : same)?.focus();
}

let codeBody: { key: string; el: HTMLElement } | null = null;

/** How many lines of a file the reader draws. */
const CODE_LINES = 20000;

function renderCodeView(): HTMLElement | "" {
  const cv = state.codeView;
  if (!cv) return "";
  const text = codeText(cv.file, render);
  const rows = Array.isArray(text) ? text.slice(0, CODE_LINES) : [];
  // Built once per file and line, then moved into each render: a long
  // file isn't redrawn every time anything else changes.
  const bodyKey = `${contextKey(cv.file)}|${cv.line}`;
  if (Array.isArray(text) && codeBody?.key !== bodyKey) {
    codeBody = {
      key: bodyKey,
      el: h(
        "div",
        { class: "commit-file" },
        ...rows.map((l, i) =>
          h(
            "div",
            { class: `diff-line diff-context${i + 1 === cv.line ? " code-cited" : ""}` },
            h("span", { class: "diff-gutter" }, h("span", { class: "gutter-n", text: String(i + 1) })),
            h("span", { class: "diff-text", text: ` ${l}` }),
          ),
        ),
        text.length > CODE_LINES ? h("div", { class: "commit-note muted", text: `The rest of this file (${text.length - CODE_LINES} lines) isn't drawn.` }) : "",
      ),
    };
  }
  return h(
    "div",
    { class: "modal-backdrop commit-backdrop", onClick: (e) => { if (e.target === e.currentTarget) closeCode(); } },
    h(
      "div",
      { class: "modal commit-modal code-modal", role: "dialog", "aria-modal": "true", "aria-label": cv.file },
      h(
        "div",
        { class: "modal-head" },
        h(
          "div",
          { class: "modal-anchor" },
          h("div", { class: "modal-where code-where", text: `${cv.file}${cv.line ? `:${cv.line}` : ""}` }),
          h("div", { class: "commit-meta", text: diffFileOf(cv.file) ? "In this change, but this line isn't in the diff: the file as it is at the revision under review." : "Not part of this change: the file as it is at the revision under review." }),
          Array.isArray(text) && cv.line !== null && cv.line > text.length ? h("div", { class: "commit-meta error-text", text: `There's no line ${cv.line}: the file has ${text.length}.` }) : "",
        ),
        h("button", { class: "btn ghost small commit-close", text: "Close", onClick: closeCode }),
      ),
      h(
        "div",
        { class: "commit-body", "data-scroll": `code:${cv.file}`, tabindex: "0", "aria-label": `${cv.file}, read only` },
        text === "loading"
          ? h("div", { class: "commit-note muted", text: "Loading…" })
          : !Array.isArray(text)
            ? h("div", { class: "commit-note error-text", text: text.error })
            : codeBody!.el,
      ),
      h("div", { class: "commit-foot muted", text: "Read only. Esc closes." }),
    ),
  );
}

// The card a citation shows while hovered or focused. It lives outside
// the app's own tree, which every render replaces.
let card: HTMLElement | null = null;
let cardFor: HTMLElement | null = null;
let cardTimer = 0;

function hideCard(): void {
  clearTimeout(cardTimer);
  // A preview that failed (offline, rate-limited, not signed in) is
  // asked for again next time, not remembered.
  for (const [k, v] of issueCites) if (typeof v === "object" && "error" in v) issueCites.delete(k);
  card?.remove();
  card = null;
  cardFor = null;
}

function excerptCard(a: HTMLElement): HTMLElement[] {
  const file = a.dataset.file ?? "";
  const line = a.dataset.line ? Number(a.dataset.line) : null;
  const def = a.dataset.cite === "def";
  const inDiff = diffFileOf(file);
  const jumps = jumpTarget(file, line) !== null;
  const head = def
    ? [h("div", { class: "cite-card-title code-title", text: a.dataset.name ?? "" }), h("div", { class: "cite-card-meta", text: `defined at ${file}:${line}${inDiff ? " · in this change" : ""}` })]
    : [h("div", { class: "cite-card-title code-title", text: `${file}${line ? `:${line}` : ""}` }), ...(inDiff ? [h("div", { class: "cite-card-meta", text: "in this change" })] : [])];
  const text = codeText(file, () => { if (cardFor === a) showCard(a); });
  let body: HTMLElement;
  if (text === "loading") body = h("div", { class: "cite-card-hint", text: "Loading…" });
  else if (!Array.isArray(text)) body = h("div", { class: "cite-card-hint", text: `No preview: ${text.error}` });
  else {
    if (line !== null && line > text.length) {
      return [...head, h("div", { class: "cite-card-hint", text: `There's no line ${line}: this file has ${text.length} line${text.length === 1 ? "" : "s"} at the revision under review.` })];
    }
    const [first, last] = excerptRange(text.length, line, def);
    const rows = [];
    for (let n = first; n <= last; n++) {
      const l = text[n - 1] ?? "";
      rows.push(h("div", { class: `cite-excerpt-line${n === line ? " cited" : ""}` }, h("span", { class: "cite-excerpt-n", text: String(n) }), h("span", { text: l.length > 120 ? `${l.slice(0, 119)}…` : l || " " })));
    }
    body = h("div", { class: "cite-excerpt" }, ...rows);
  }
  return [...head, body, h("div", { class: "cite-card-hint", text: jumps ? "Click to go to it in the change" : "Click to open the file" })];
}

function cardContent(a: HTMLElement): HTMLElement[] {
  if (a.dataset.cite === "file" || a.dataset.cite === "def") return excerptCard(a);
  if (a.dataset.cite === "commit") {
    const c = knownCommit(a.dataset.hash ?? "");
    if (!c) return [];
    return [
      h("div", { class: "cite-card-title", text: c.title || "(no message)" }),
      h("div", { class: "cite-card-meta" }, h("code", { text: c.oid.slice(0, 10) }), ` · ${c.author} · ${citeDate(c.date)}${c.repo ? ` · in ${c.repo}` : ""}`),
      h("div", { class: "cite-card-hint", text: "Click to see its diff" }),
    ];
  }
  const gh = knownRemote();
  const n = a.dataset.number ?? "";
  if (!gh) return [];
  const key = `${gh.owner}/${gh.name}#${n}`;
  let issue = issueCites.get(key);
  if (issue === undefined) {
    issueCites.set(key, "asked");
    issue = "asked";
    githubIssue(Number(n)).then(
      (i) => { issueCites.set(key, i); if (cardFor === a) showCard(a); },
      (err) => { issueCites.set(key, { error: String(err) }); if (cardFor === a) showCard(a); },
    );
  }
  const where = `${gh.owner}/${gh.name}`;
  if (issue === "asked") return [h("div", { class: "cite-card-meta", text: `#${n} in ${where}` }), h("div", { class: "cite-card-hint", text: "Asking GitHub…" })];
  if ("error" in issue) return [h("div", { class: "cite-card-meta", text: `#${n} in ${where}` }), h("div", { class: "cite-card-hint", text: `No preview: ${issue.error} Click to open it on GitHub.` })];
  return [
    h("div", { class: "cite-card-title", text: issue.title }),
    h("div", { class: "cite-card-meta" }, h("span", { class: `cite-state ${issue.state}`, text: `${issue.kind === "pull" ? "Pull request" : "Issue"} #${issue.number} · ${issue.state}` }), ` · ${issue.author} · ${citeDate(issue.date)}`),
    h("div", { class: "cite-card-hint", text: "Click to open it on GitHub" }),
  ];
}

function showCard(a: HTMLElement): void {
  if (!a.isConnected) return hideCard();
  const content = cardContent(a);
  card?.remove();
  if (!content.length) { card = null; return; }
  card = h("div", { class: "cite-card", role: "tooltip" }, ...content);
  document.body.append(card);
  const r = a.getBoundingClientRect();
  const w = card.offsetWidth;
  const hgt = card.offsetHeight;
  const left = Math.max(8, Math.min(r.left, window.innerWidth - w - 8));
  const below = r.bottom + 6 + hgt <= window.innerHeight - 8;
  card.style.left = `${left}px`;
  card.style.top = `${below ? r.bottom + 6 : Math.max(8, r.top - 6 - hgt)}px`;
}

function citeHover(e: Event): void {
  const a = e.target instanceof Element ? e.target.closest<HTMLElement>("a[data-cite]") : null;
  if (a === cardFor) return;
  hideCard();
  if (!a) return;
  cardFor = a;
  cardTimer = window.setTimeout(() => showCard(a), e.type === "focusin" ? 0 : 250);
}
document.addEventListener("mouseover", citeHover);
document.addEventListener("focusin", citeHover);
document.addEventListener("scroll", hideCard, true);

async function openCommit(hash: string, opener?: HTMLElement): Promise<void> {
  hideCard();
  state.commitView = { hash, opener };
  render();
  try {
    const view = await commitView(hash);
    if (state.commitView?.hash === hash) state.commitView.view = view;
  } catch (err) {
    if (state.commitView?.hash === hash) state.commitView.error = String(err);
  }
  render();
}

function closeCommit(): void {
  const opener = state.commitView?.opener;
  state.commitView = null;
  render();
  // Back to the link that opened it, or the one drawn in its place.
  const hash = opener?.dataset.hash;
  const part = opener?.dataset.noPart;
  const back = opener?.isConnected ? opener
    : hash ? document.querySelector<HTMLElement>(`a[data-cite="commit"][data-hash="${CSS.escape(hash)}"]`)
    : part ? document.querySelector<HTMLElement>(`button[data-no-part="${CSS.escape(part)}"][data-at="${opener?.dataset.at ?? ""}"]`) : null;
  back?.focus();
}

/** How many lines of a commit are drawn before the rest is left to git. */
const COMMIT_LINES = 4000;

/** A cited commit's diff, read-only: it isn't the change under review,
 *  so nothing in it can be commented on. */
function renderCommitFiles(files: DiffFile[]): HTMLElement[] {
  let budget = COMMIT_LINES;
  const out: HTMLElement[] = [];
  for (const f of files) {
    const name = f.status === "renamed" && f.old_path && f.old_path !== f.new_path ? `${f.old_path} → ${f.new_path}` : pathOf(f);
    const head = h(
      "div",
      { class: "commit-file-head" },
      statusBadge(f.status),
      h("span", { class: "commit-file-path", text: name }),
      h("span", { class: "file-stat added", text: `+${f.additions}` }),
      h("span", { class: "file-stat removed", text: `−${f.deletions}` }),
    );
    const hunks: HTMLElement[] = [];
    if (f.binary) hunks.push(h("div", { class: "commit-note muted", text: "A binary file." }));
    else if (budget <= 0) hunks.push(h("div", { class: "commit-note muted", text: "Not drawn: this commit is too long to show in full here." }));
    else {
      for (const hunk of f.hunks) {
        // Checked hunk by hunk, so one huge generated file can't hold
        // the window up while it draws.
        if (budget <= 0) {
          hunks.push(h("div", { class: "commit-note muted", text: "The rest isn't drawn: this commit is too long to show in full here." }));
          break;
        }
        const { rows } = hunkRows(hunk);
        budget -= rows.length;
        hunks.push(
          h(
            "div",
            { class: "hunk" },
            h("div", { class: "hunk-header", title: hunk.header }, h("span", { class: "hunk-lines", text: hunk.header })),
            ...rows.map((r) =>
              h(
                "div",
                { class: `diff-line diff-${r.kind}` },
                h("span", { class: "diff-gutter" }, h("span", { class: "gutter-n", text: r.n === null ? "" : String(r.n) })),
                h("span", { class: "diff-text", text: `${r.kind === "added" ? "+" : r.kind === "removed" ? "-" : " "}${r.content}` }),
              ),
            ),
          ),
        );
      }
    }
    out.push(h("div", { class: "commit-file" }, head, ...hunks));
  }
  return out;
}

function renderCommitView(): HTMLElement | "" {
  const cv = state.commitView;
  if (!cv) return "";
  const v = cv.view;
  // Code in no part: not a commit of its own, but what a merge holds.
  const noPart = cv.hash.startsWith("no-part:");
  const facts = v ? `${v.diff.summary.files_changed} file${v.diff.summary.files_changed === 1 ? "" : "s"}, +${v.diff.summary.lines_added} −${v.diff.summary.lines_removed}` : "";
  return h(
    "div",
    { class: "modal-backdrop commit-backdrop", onClick: (e) => { if (e.target === e.currentTarget) closeCommit(); } },
    h(
      "div",
      { class: "modal commit-modal", role: "dialog", "aria-modal": "true", "aria-label": noPart ? "Code in no part" : `Commit ${cv.hash}` },
      h(
        "div",
        { class: "modal-head" },
        h(
          "div",
          { class: "modal-anchor" },
          h("div", { class: "modal-where", text: v ? v.title || "(no message)" : noPart ? "Code in no part" : `Commit ${cv.hash}` }),
          v && noPart ? h("div", { class: "commit-meta" }, `In ${state.hidden.find((x) => x.part === cv.hash.slice("no-part:".length))?.stacked ? "what" : "the merge"} “${titleOf(cv.hash.slice("no-part:".length))}” starts from, `, h("code", { text: v.oid.slice(0, 10) }), ` · ${facts}`) : "",
          v && !noPart ? h("div", { class: "commit-meta" }, h("code", { text: v.oid.slice(0, 10) }), ` · ${v.author} · ${citeDate(v.date)}${v.repo ? ` · in ${v.repo}` : ""} · ${facts}`) : "",
          v && v.parents > 1 && !noPart ? h("div", { class: "commit-meta", text: "A merge: shown against its first parent, so this is what it brought in." }) : "",
        ),
        h("button", { class: "btn ghost small commit-close", text: "Close", onClick: closeCommit }),
      ),
      h(
        "div",
        // Focusable, so the arrows and Page Down read it from the keyboard.
        { class: "commit-body", "data-scroll": `commit:${cv.hash}`, tabindex: "0", "aria-label": "The commit's message and diff" },
        v?.body ? prose(v.body, "commit-message") : "",
        cv.error
          ? h("div", { class: "commit-note error-text", text: cv.error })
          : !v
            ? h("div", { class: "commit-note muted", text: "Loading…" })
            : v.diff.files.length
              ? h("div", { class: "commit-files" }, ...renderCommitFiles(v.diff.files))
              : h("div", { class: "commit-note muted", text: "This commit changes no files." }),
      ),
      h("div", { class: "commit-foot muted", text: noPart ? "Read only: this code is in no part's diff, so no verdict covers it. Esc closes." : "Read only: this commit isn't part of the change under review. Esc closes." }),
    ),
  );
}

/** The note's own record of the code it was about, for a note whose code
 *  the revision changed. It is still worth reading; it is no longer a
 *  claim about the line it sits beside. */
function renderStaleAnchor(note: SessionEvent): HTMLElement {
  return h(
    "div",
    { class: "note-stale" },
    h("span", { class: "who stale", text: "outdated" }),
    h("span", { text: `written about: ${quoted(note) ?? ""}` }),
  );
}

function renderInlineNote(note: SessionEvent, stale = false): HTMLElement {
  const rest = threadOf(note.seq).slice(1);
  const latest = rest[rest.length - 1];
  const unread = unreadIn(note.seq);
  // Not a <button>: the note's text is rendered Markdown, which may hold
  // a list, a code block or a link, and a button may hold none of them.
  const open = (e: Event) => {
    // A link in the note is followed, and a selection is being copied:
    // neither is a request to open the thread.
    if (e.target instanceof Element && e.target.closest("a[href]")) return;
    // (Only a selection in this note: one left somewhere else on the
    // page must not make the note dead to clicks.)
    const sel = getSelection();
    if (e.type === "click" && sel && !sel.isCollapsed && e.currentTarget instanceof Node && e.currentTarget.contains(sel.anchorNode)) return;
    // Here, over the review pane, rather than in the chat pane: reading
    // a note where it sits is part of reading the code, and the chat
    // pane may be in the middle of a different conversation.
    openThread(note.seq);
  };
  const keys = (e: Event) => {
    const k = e as KeyboardEvent;
    if (k.target !== k.currentTarget || (k.key !== "Enter" && k.key !== " ")) return;
    k.preventDefault();
    open(k);
  };
  // Settled: one line, so the code it sat on is readable again. Opening
  // it shows the whole exchange, and saying more in it reopens it.
  const by = settledBy(note.seq);
  // Claude's claim does not fold away an answer the reviewer has not
  // read: the thread stays open on screen until they have seen it.
  if (by === "human" || (by === "agent" && !unread)) {
    return h(
      "div",
      { "data-root": String(note.seq), class: `inline-note settled by-${by}${stale ? " stale" : ""}${unread ? " unread" : ""}`, role: "button", tabindex: "0", title: stale ? "Written against a different version of this line. Open this thread." : "Open this thread", onClick: open, onKeydown: keys },
      settledMark(by),
      stale ? h("span", { class: "who stale", text: "outdated" }) : "",
      h("span", { class: "settled-text", text: saysText(note) }),
      unread ? h("span", { class: "settled-count" }, h("span", { class: "unread-dot" }), `${unread} new`) : h("span", { class: "settled-count", text: rest.length ? `${rest.length + 1} messages` : "" }),
    );
  }
  return h(
    "div",
    {
      "data-root": String(note.seq),
      class: `inline-note${stale ? " stale" : ""}${unread ? " unread" : ""}`,
      role: "button",
      tabindex: "0",
      title: stale ? "This annotation was written against a different version of this line" : "Open this thread",
      onClick: open,
      onKeydown: keys,
    },
    stale ? renderStaleAnchor(note) : "",
    h(
      "div",
      { class: "note-body" },
      note.flag
        ? h("span", { class: `who flag ${note.flag}`, text: `${flagGlyph(note.flag)} ${FLAG_WORD[note.flag] ?? ""}` })
        : h("span", { class: `who ${note.from === "agent" ? "agent" : "human"}`, text: note.from === "agent" ? "claude" : "you" }),
      messageBody(note, "note-text"),
    ),
    renderAttachments(note),
    latest
      ? h(
          "div",
          { class: "note-body reply" },
          h("span", { class: `who ${latest.from}`, text: latest.from === "agent" ? "claude" : "you" }),
          h("span", { class: "note-latest", text: saysText(latest) }),
        )
      // Only a question is waiting on an answer. A flag is Claude's own
      // pointer, so saying it awaits Claude reads as a stuck thread when
      // nothing is stuck.
      : note.flag || note.from === "agent"
        ? h("div", { class: "note-more", text: "reply" })
        : waitingOnClaude(note.seq) ? pendingNote(note.seq) : h("div", { class: "note-more", text: "reply" }),
    latest && waitingOnClaude(note.seq) ? pendingNote(note.seq) : "",
    rest.length > 1 || unread
      ? h("div", { class: "note-more" }, unread ? h("span", { class: "unread-dot" }) : "", h("span", { text: unread ? `${unread} new — open` : `${rest.length} replies — open` }))
      : "",
  );
}

/** Every event in this thread, root first. */
function threadOf(root: number): SessionEvent[] {
  const ids = new Set<number>([root]);
  for (const e of state.events) {
    if (e.in_reply_to != null && ids.has(e.in_reply_to)) ids.add(e.seq);
  }
  return state.events.filter((e) => ids.has(e.seq));
}

/** The root of the thread an event belongs to. */
function rootOf(e: SessionEvent): number {
  let cur = e;
  const bySeq = new Map(state.events.map((x) => [x.seq, x]));
  for (let guard = 0; cur.in_reply_to != null && guard < 1000; guard++) {
    const parent = bySeq.get(cur.in_reply_to);
    if (!parent) break;
    cur = parent;
  }
  return cur.seq;
}

/** How many of Claude's messages in a thread the reviewer has not seen.
 *
 *  A flag is not counted: it is a pointer written before the review began,
 *  and forty of them reading as forty unread messages would bury the one
 *  reply that matters. */
function unreadIn(root: number): number {
  const key = state.activeReview;
  if (!key) return 0;
  const seen = state.place.read[key]?.[String(root)] ?? 0;
  // Something Claude made has been seen once its own page has been open.
  const looked = (e: SessionEvent) => {
    const made = e.kind === "item" ? itemOf(items(), e.seq) : null;
    return !!made && (state.place.read[key]?.[itemReadKey(made)] ?? 0) >= e.seq;
  };
  return threadOf(root).filter((e) => e.from === "agent" && e.seq > seen && !(e.seq === root && e.flag) && !looked(e)).length;
}

/** Before a thread is opened and marked read: if it has replies the
 *  reviewer hasn't seen, land on the first of them when it is drawn. */
function landOnUnread(root: number, region: string): void {
  const key = state.activeReview;
  if (!key) return;
  const seen = state.place.read[key]?.[String(root)] ?? 0;
  // Settled, a question is old news; only what was said under it since
  // is new, as its unread count has it.
  const settled = viewQuestions().some((q) => q.event.seq === root && q.state !== "open");
  const seq = firstUnread(threadOf(root), seen, settled);
  if (seq != null) {
    state.landOn = { key: scrollKey(region), seq };
    // A thread that is new from its first message needs no rule.
    state.newFrom = seq === root ? null : { review: key, root, seq };
  } else if (state.newFrom?.review === key && state.newFrom.root === root) {
    // Read already in the other pane (the modal's "In chat"): the same
    // replies are still the new ones, so land on them there too.
    state.landOn = { key: scrollKey(region), seq: state.newFrom.seq };
  } else {
    state.landOn = null;
  }
}

/** Where the New rule goes in a thread, if anywhere. */
function newRuleAt(root: number): number | null {
  const n = state.newFrom;
  return n && n.review === state.activeReview && n.root === root ? n.seq : null;
}

/** The rule lasts while its thread is open in either pane. */
function dropNewRule(root: number | null): void {
  if (state.newFrom?.root === root && state.openThread !== root && state.chatThread !== root) state.newFrom = null;
}

function markRead(root: number): void {
  const key = state.activeReview;
  if (!key) return;
  const last = Math.max(...threadOf(root).map((e) => e.seq));
  const read = (state.place.read[key] ??= {});
  if ((read[String(root)] ?? 0) >= last) return;
  read[String(root)] = last;
  void savePlace(state.place);
}

/** The threads being looked at right now, in either pane. */
function visibleThreads(): Set<number> {
  const out = new Set<number>();
  if (state.openThread != null) out.add(state.openThread);
  if (state.chatThread != null) out.add(state.chatThread);
  return out;
}

function openThread(root: number): void {
  landOnUnread(root, `modal:${root}`);
  state.openThread = root;
  drafts.focus(`modal:${root}`);
  markRead(root);
  render();
}

function closeThread(): void {
  const root = state.openThread;
  state.openThread = null;
  dropNewRule(root);
  render();
}

/** Open a thread in the chat pane. Never touches the review pane. */
function openChatThread(root: number): void {
  landOnUnread(root, `chat:${root}`);
  state.chatThread = root;
  drafts.focus(`chat:${root}`);
  markRead(root);
  render();
}

function closeChatThread(): void {
  const root = state.chatThread;
  state.chatThread = null;
  dropNewRule(root);
  render();
}

/** Where a thread is anchored, restated: read outside the diff it would
 *  otherwise lose the context that gives it meaning. */
function threadAnchor(root: SessionEvent): string {
  if (root.on) return anchorLabel(root);
  const at = placeOf(root);
  if (at) return `${at.file}:${at.line}${at.status === "outdated" ? " · outdated" : ""}`;
  if (root.chapter) return root.chapter;
  return "The whole change";
}

/** The text a thread is about, as it was written: a line of the change,
 *  or of something Claude made. */
const quoted = (root: SessionEvent): string | null => root.line_content ?? root.on?.content ?? null;

/** The messages of a thread, and the reply box that continues it. Shared
 *  by the modal and the chat pane so a thread reads the same in both. */
function renderThreadMessages(root: SessionEvent, events: SessionEvent[]): HTMLElement[] {
  const newAt = newRuleAt(root.seq);
  const out: (HTMLElement | "")[] = [
    ...events.flatMap((e): (HTMLElement | "")[] => [
      e.seq === newAt ? h("div", { class: "msg-new", "data-new-at": String(e.seq) }, h("span", { text: "New" })) : "",
      h(
        "div",
        { class: `msg from-${e.from}${e.flag ? " flagged" : ""}`, "data-seq": String(e.seq) },
        h(
          "div",
          { class: "msg-head" },
          e.flag
            ? h("span", { class: `who flag ${e.flag}`, text: `${flagGlyph(e.flag)} claude · ${FLAG_WORD[e.flag] ?? ""}` })
            : h("span", { class: `who ${e.from === "agent" ? "agent" : e.from === "threshold" ? "threshold" : "human"}`, text: e.from === "agent" ? "claude" : e.from === "threshold" ? "threshold" : "you" }),
          h("span", { class: "msg-time", text: ago(e.at_ms) }),
          ackMark(e),
        ),
        e.kind === "item" ? itemCard(itemOf(items(), e.seq)) : messageBody(e, "msg-text"),
        renderAttachments(e),
      ),
    ]),
    // The reviewer's last message already carries its mark; the line
    // under it is for a message with none yet.
    waitingOnClaude(root.seq) && !ackOf(state.events, events[events.length - 1]?.seq ?? 0) ? pendingNote(root.seq) : "",
    settledNote(root),
  ];
  return out.filter((x): x is HTMLElement => x !== "");
}

/** Under a settled thread: who settled it, and what undoes that. */
function settledNote(root: SessionEvent): HTMLElement | "" {
  const by = settledBy(root.seq);
  if (!by) return "";
  return h(
    "div",
    { class: `settled-note by-${by}` },
    settledMark(by),
    h("span", { text: by === "human" ? "You resolved this thread. Saying more in it reopens it." : "Claude marked this thread resolved. It stays on your count of open threads until you click Agree. Reply to keep it open." }),
  );
}

/** The button that settles a thread, where one applies: a conversation
 *  the reviewer has not already resolved. On a thread Claude marked
 *  resolved it reads as agreeing. */
function resolveButton(root: SessionEvent, then: () => void): HTMLElement | "" {
  // A question is settled by answering it, not by resolving it.
  if (root.kind === "question") return "";
  if (!isConversation(root) || settledBy(root.seq) === "human" || state.decided) return "";
  const agreeing = settledBy(root.seq) === "agent";
  return h("button", {
    class: "btn ghost small resolve",
    text: agreeing ? "✓ Agree" : "✓ Resolve",
    title: agreeing ? "Accept that this thread is settled" : "This thread is settled: collapse it to one line",
    onClick: () => { then(); void resolve(root.seq); },
  });
}

function replyComposer(key: string, root: SessionEvent, events: SessionEvent[], placeholder: string, onCancel: () => void): HTMLElement {
  return composer(key, placeholder, 3, () => {
    // Anchored to the same place as the root so the follow-up stays with
    // the code it is about, and chained to the last message so the
    // exchange reads in order.
    const parent = events[events.length - 1].seq;
    void send(key, { file: root.file, line: root.line, content: root.line_content, chapter: root.chapter, parent, on: root.on }).then(() => markRead(root.seq));
  }, onCancel);
}

/** A thread, full size, over the review pane.
 *
 *  Covers the review pane only. The chat pane stays visible and usable
 *  beside it, because opening a note in the code is not a reason to lose
 *  your place in a different conversation. */
function renderThreadModal(): HTMLElement | string {
  if (state.openThread == null) return "";
  const events = threadOf(state.openThread);
  const root = events[0];
  if (!root) return "";

  return h(
    "div",
    { class: "modal-backdrop", onClick: (e) => { if (e.target === e.currentTarget) closeThread(); } },
    h(
      "div",
      { class: "modal", role: "dialog", "aria-modal": "true" },
      h(
        "div",
        { class: "modal-head" },
        h(
          "div",
          { class: "modal-anchor" },
          h("div", { class: "modal-where", text: threadAnchor(root) }),
          quoted(root) ? h("div", { class: "modal-line", text: quoted(root)! }) : "",
        ),
        h("button", {
          class: "btn ghost small",
          text: "In chat",
          title: "Continue this thread in the chat pane",
          onClick: () => { const r = root.seq; state.openThread = null; openChatThread(r); },
        }),
        resolveButton(root, closeThread),
        h("button", { class: "btn ghost small", text: "Close", onClick: closeThread }),
      ),
      h("div", { class: "modal-thread", "data-root": String(root.seq), "data-scroll": scrollKey(`modal:${root.seq}`), "data-stick": "bottom" }, ...renderThreadMessages(root, events), questionLinks(root.seq)),
      h("div", { class: "modal-foot" }, replyComposer(`modal:${root.seq}`, root, events, "Reply. Enter to send, Esc to close.", closeThread)),
    ),
  );
}

function renderComposer(): HTMLElement {
  const at = state.composing!;
  const key = `line:${at.file}#${at.line}`;
  const cancel = () => { state.composing = null; render(); };
  return h(
    "div",
    { class: "composer-row" },
    composer(key, noteTargetFor(key) ? `For ${targetLabel(noteTargetFor(key)!)}: about this line. Enter to send, Esc to cancel.` : "Ask about this line, or say what should change. Enter to send, Esc to cancel.", 2, () => {
      state.composing = null;
      void submitNote(key, { file: at.file, line: at.line, content: at.content });
    }, cancel),
    layerPicker(key),
  );
}

/** How a Markdown file is shown in this review: rendered unless the
 *  reviewer has asked for the diff. */
function mdMode(path: string): "rendered" | "diff" {
  if (!isMarkdown(path)) return "diff";
  return state.place.markdown?.[`${state.activeReview ?? ""}|${path}`] === "diff" ? "diff" : "rendered";
}

function setMdMode(path: string, mode: "rendered" | "diff", draw = true): void {
  state.place.markdown ??= {};
  const key = `${state.activeReview ?? ""}|${path}`;
  if (mode === "rendered") delete state.place.markdown[key];
  else state.place.markdown[key] = "diff";
  void savePlace(state.place);
  if (draw) render();
}

/** The new side of `path`, fetched once per diff. */
async function loadFileText(path: string): Promise<void> {
  const key = contextKey(path);
  if (Array.isArray(state.fileText.get(key)) || state.fileText.get(key) === "loading" || !state.repoPath) return;
  state.fileText.set(key, "loading");
  try {
    state.fileText.set(key, await fileText(state.repoPath, state.staged, state.revision.trim() || null, path));
  } catch (e) {
    state.fileText.set(key, { error: String(e) });
  }
  render();
}

/** Whether a run is shown rendered: a Markdown file with a new side to
 *  render, and the reviewer has not asked for the diff. */
function showsRendered(run: FileRun): boolean {
  return isMarkdown(run.path) && run.file.status !== "deleted" && mdMode(run.path) === "rendered";
}

/** A Markdown file, rendered whole, with the hunks of this run marked in
 *  the margin. The whole file rather than the hunks, since a fragment of
 *  Markdown does not render as the document does. */
function renderMarkdownRun(run: FileRun): HTMLElement {
  const text = state.fileText.get(contextKey(run.path));
  if (!Array.isArray(text)) {
    if (text === undefined) void loadFileText(run.path);
    return h("div", { class: "md-doc muted", text: text && typeof text === "object" ? `Could not read this file: ${text.error}` : "Loading…" });
  }
  const noted = state.events
    .filter((e) => e.kind === "note" && e.in_reply_to == null)
    .map(placeOf)
    .filter((at): at is NonNullable<typeof at> => !!at && at.file === run.path && at.status !== "outdated")
    .map((at) => at.line);
  const html = renderMarkdown(text.join("\n"), changesOf(run.file, run.hunks), noted, true);
  const doc = h("div", {
    class: "md-doc",
    "data-path": run.path,
    onClick: (e) => {
      const target = e.target as HTMLElement;
      const noteBtn = target.closest<HTMLElement>(".md-note-btn");
      if (noteBtn) {
        const line = Number(noteBtn.dataset.line);
        const note = state.events.find((x) => x.kind === "note" && x.in_reply_to == null && placeOf(x)?.file === run.path && placeOf(x)?.line === line);
        if (note) jumpToAnchor(note);
      }
    },
  });
  // markdown-it with HTML disabled: every tag here is one it wrote.
  const tpl = document.createElement("template");
  tpl.innerHTML = html;
  // Links are followed by the handler on the document (onLinkEvent): a
  // web or mail link opens in the browser, anything else stays put.
  dressLinks(tpl.content);
  // Images the document keeps in the repo, from the review's commit.
  for (const span of tpl.content.querySelectorAll<HTMLElement>("[data-local-src]")) {
    const at = resolveRepoPath(run.path, span.dataset.localSrc!);
    if (!at || !isImage(at)) continue;
    const img = imageAt(at, false);
    if (typeof img === "string" && img !== "loading") span.replaceWith(h("img", { class: "md-img", src: img, alt: span.textContent ?? "", title: at }));
    else if (typeof img === "object") span.title = `${at}: ${img.error}`;
  }
  for (const el of tpl.content.querySelectorAll<HTMLElement>("[data-note-line]")) {
    // In a table row the button goes inside a cell, since a row's child
    // that is not a cell would be laid out as one: the first cell, which
    // is in view however wide the table is.
    const into = el.querySelector(":scope > .md-note-host") ?? el;
    into.prepend(h("button", { class: "md-note-btn", "data-line": el.dataset.noteLine!, title: "Show the note in the diff", text: "Note ›" }));
  }
  const runKey = `${contextKey(run.path)}|${run.hunks.map((e) => e.key).join(",")}`;
  doc.append(...foldUnchanged([...tpl.content.children] as HTMLElement[], state.mdUnfolded.has(runKey), () => { state.mdUnfolded.add(runKey); render(); }));
  return doc;
}


/** Whether a generated file is folded on this diff. */
function folded(file: DiffFile): boolean {
  if (!file.generated) return false;
  const path = pathOf(file);
  const noted = state.events.some((e) => {
    if (e.kind !== "note" || e.in_reply_to != null) return false;
    const at = placeOf(e);
    return at?.file === path && at.status !== "outdated";
  });
  return isFolded(file, state.generatedOpen.get(contextKey(path)), noted);
}

/** Open a folded file, to go to a line in it. The caller renders when
 *  this says it did. */
function unfold(path: string): boolean {
  const file = diffFileOf(path);
  if (!file || !folded(file)) return false;
  state.generatedOpen.set(contextKey(path), true);
  return true;
}

/** What stands in for a folded file's lines. Keeps its first hunk's
 *  address, so the navigator can still say this file is on screen. */
function renderFolded(run: FileRun): HTMLElement {
  return h(
    "div",
    { class: "generated-fold muted", "data-hunk": run.hunks[0]?.key },
    h("span", { text: "Generated file, not shown." }),
    h("button", { class: "btn small ghost", text: "Show it", onClick: () => { unfold(run.path); render(); } }),
  );
}

/** Hunks in the order a chapter or section lists them, each with the gaps
 *  around it, a file band opening each file's run of them.
 *
 *  A hunk standing alone can open the code on either side of itself. When
 *  the next hunk listed is the very next one in the same file, the gap
 *  between them is one gap, drawn once and openable from both edges, as
 *  in the file view — not two bars offering the same lines. */
function renderHunkRefs(refs: HunkRef[]): HTMLElement[] {
  return runsOf(refs, state.files).map((run, k) =>
    h(
      "section",
      { class: "file-run", "data-run": String(k) },
      renderFileBand(run),
      ...(folded(run.file) ? [renderFolded(run)] : showsRendered(run) ? [renderMarkdownRun(run)] : run.hunks.map((entry, j) => {
        // A slice of a hunk shows its own few lines of context and opens
        // no gaps: the code beside it is the rest of its hunk.
        if (entry.slice) return h("div", { class: "hunk-block" }, renderHunk(run.file, entry));
        const prev = run.hunks[j - 1];
        const next = run.hunks[j + 1];
        const joinedAbove = !!prev && !prev.slice && prev.index === entry.index - 1;
        const joinedBelow = !!next && !next.slice && next.index === entry.index + 1;
        return h(
          "div",
          { class: "hunk-block" },
          ...(joinedAbove ? [] : renderGap(run.file, entry.index, "above")),
          renderHunk(run.file, entry),
          ...renderGap(run.file, entry.index + 1, joinedBelow ? "full" : "below"),
        );
      })),
    ),
  );
}

/** Where one file's run of hunks begins. Sticky, so a long file is never
 *  scrolled into without saying which file it is, and a chapter that
 *  crosses files says so at every crossing rather than in a header line
 *  that reads like code. */
function renderFileBand(run: FileRun): HTMLElement {
  const cut = run.path.lastIndexOf("/");
  const shown = run.hunks.length;
  const total = run.file.hunks.length;
  return h(
    "div",
    { class: "file-band", title: run.path },
    statusBadge(run.file.status),
    h(
      "span",
      { class: "file-band-path" },
      cut >= 0 ? h("span", { class: "file-band-dir", text: run.path.slice(0, cut + 1) }) : "",
      h("span", { class: "file-band-base", text: cut >= 0 ? run.path.slice(cut + 1) : run.path }),
    ),
    h(
      "span",
      { class: "file-band-meta" },
      // Only worth saying when this page shows part of the file: the rest
      // of it is in another chapter.
      ...(run.file.binary
        ? [h("span", { text: "binary" })]
        : [
            run.hunks.some((e) => e.slice)
              ? h("span", { class: "file-band-part", text: `${countRefs(run.hunks.map((e) => ({ file: run.path, header: "", lines: e.slice })))} of ${total} hunk${total === 1 ? "" : "s"}` })
              : shown < total ? h("span", { class: "file-band-part", text: `${shown} of ${total} hunks` }) : h("span", { text: `${total} hunk${total === 1 ? "" : "s"}` }),
            h("span", { class: "file-stat added", text: `+${run.added}` }),
            h("span", { class: "file-stat removed", text: `−${run.removed}` }),
          ]),
      run.file.generated ? h("span", { text: "generated", title: "Marked linguist-generated in .gitattributes" }) : "",
      run.file.generated && !folded(run.file)
        ? h("button", { class: "btn small ghost", text: "Hide", onClick: () => { state.generatedOpen.set(contextKey(run.path), false); render(); } })
        : "",
      isMarkdown(run.path) && run.file.status !== "deleted" && !folded(run.file)
        ? h(
            "span",
            { class: "toggle-group md-toggle" },
            h("button", { class: `toggle-btn${mdMode(run.path) === "rendered" ? " active" : ""}`, text: "Rendered", onClick: () => setMdMode(run.path, "rendered") }),
            h("button", { class: `toggle-btn${mdMode(run.path) === "diff" ? " active" : ""}`, text: "Diff", onClick: () => setMdMode(run.path, "diff") }),
          )
        : "",
    ),
  );
}

function renderChapterFooter(ch: Chapter, st: ChapterState | undefined): HTMLElement {
  const notes = state.events.filter((e) => e.kind === "note" && e.chapter === ch.title && e.in_reply_to == null);
  const composing = state.composingChapter === ch.title;
  const key = `chapter:${ch.title}`;
  const input = composer(key, `Comment on “${ch.title}”. Enter to send, Esc to cancel.`, 2, () => {
    state.composingChapter = null;
    void send(key, { chapter: ch.title });
  }, () => { state.composingChapter = null; render(); });

  return h(
    "div",
    { class: "chapter-foot" },
    ...notes.map((n) => renderInlineNote(n)),
    composing
      ? h("div", { class: "chapter-composer" }, input)
      : h(
          "div",
          { class: "chapter-actions" },
          h("button", {
            class: `btn small${st?.mark === "ok" ? " marked" : ""}`,
            text: st?.mark === "ok" ? "✓ Looks right" : "Looks right",
            title: "Mark this chapter read. Progress only — it does not approve the change.",
            onClick: () => void setMark(ch.title, st?.mark === "ok" ? "clear" : "ok", st?.mark !== "ok"),
          }),
          h("button", {
            class: `btn small${st?.mark === "concern" ? " flagged" : ""}`,
            text: st?.mark === "concern" ? "! Flagged" : "Flag a concern",
            onClick: () => void setMark(ch.title, st?.mark === "concern" ? "clear" : "concern"),
          }),
          h("button", {
            class: "btn small ghost",
            text: "Comment",
            onClick: () => { state.composingChapter = ch.title; drafts.focus(key); render(); },
          }),
          askButton(() => ({ name: `“${ch.title}”`, chapter: ch.title })),
        ),
  );
}

function renderChapter(ch: Chapter, index: number): HTMLElement {
  const hunks = renderHunkRefs(ch.hunks);
  const st = state.chapterStates[index];
  return h(
    "section",
    { class: `chapter${st?.mark ? ` mark-${st.mark}` : ""}`, id: `chapter-${index}` },
    h(
      "div",
      { class: "chapter-head" },
      h("span", { class: "chapter-n", text: String(index + 1) }),
      h(
        "div",
        {},
        findOn("discussion") ? h("div", { class: "chapter-title" }, ...marked(ch.title)) : h("div", { class: "chapter-title", text: ch.title }),
        ch.summary ? prose(ch.summary, "chapter-summary") : "",
      ),
    ),
    itemCards(items().filter((i) => i.chapter === ch.title)),
    ...(hunks.length ? hunks : [h("div", { class: "chapter-empty muted", text: "No hunks in this chapter." })]),
    renderChapterFooter(ch, st),
  );
}

/** One chapter, filling the pane.
 *
 *  Every chapter in one scroll made the divisions decorative: you could
 *  not reach the top or the bottom of anything, and a chapter's summary
 *  and its sign-off were separated by however much code lay between. A
 *  chapter is a page now — description at the top, its hunks, its
 *  controls at the end — and moving between them replaces the pane
 *  instead of scrolling through everything. */
function renderNarrative(): HTMLElement {
  const b = state.bundle;
  if (!b) return h("div", { class: "diff-empty muted", text: "Claude has not sent a narrative for this revision." });

  const n = b.chapters.length;
  const extra = extraPages()[state.activeChapter - n];

  const body = extra?.kind === "generated"
    ? h(
        "section",
        { class: "chapter generated" },
        h(
          "div",
          { class: "chapter-head" },
          h("span", { class: "chapter-n", text: "–" }),
          h(
            "div",
            {},
            h("div", { class: "chapter-title", text: "Generated files" }),
            h("div", { class: "chapter-summary", text: "This repo's .gitattributes marks these as generated, and no chapter includes them. They are part of the change you are approving." }),
          ),
        ),
        ...renderHunkRefs(extra.refs),
      )
    : extra
    ? h(
        "section",
        { class: "chapter unbundled" },
        h(
          "div",
          { class: "chapter-head" },
          h("span", { class: "chapter-n warn", text: "!" }),
          h(
            "div",
            {},
            h("div", { class: "chapter-title", text: `Not in any chapter — ${countRefs(b.coverage.unbundled)}` }),
            h("div", { class: "chapter-summary", text: "Claude's narrative does not account for these. Read them here, or switch to Files to see the change whole." }),
          ),
        ),
        ...renderHunkRefs(b.coverage.unbundled),
      )
    : renderChapter(b.chapters[state.activeChapter], state.activeChapter);

  return h("div", { class: "diff-view narrative", "data-scroll": readingKey({ view2: "narrative", chapter: state.activeChapter, file: state.selectedFile }) }, body, renderChapterNav());
}

/** Move to the next chapter without going back to the contents list. */
function renderChapterNav(): HTMLElement | string {
  const last = lastChapterIndex();
  if (last <= 0) return "";
  const at = state.activeChapter;
  return h(
    "div",
    { class: "chapter-nav" },
    h("button", {
      class: "btn small ghost",
      text: "← Previous",
      disabled: at <= 0,
      onClick: () => jumpToChapter(at - 1),
    }),
    h("span", { class: "chapter-nav-pos muted", text: `${Math.min(at + 1, last + 1)} of ${last + 1}` }),
    h("button", {
      class: "btn small ghost",
      text: "Next →",
      disabled: at >= last,
      onClick: () => jumpToChapter(at + 1),
    }),
  );
}

function renderDiffView(): HTMLElement {
  const file = state.files[state.selectedFile];
  if (!file) return h("div", { class: "diff-empty muted", text: "No files in this diff." });

  // Every gap, then every hunk: the file reads top to bottom, and each gap
  // opens in place between the hunks it separates.
  const run = fileRun(file);
  if (folded(file) || showsRendered(run)) {
    return h(
      "div",
      { class: "diff-view", "data-scroll": readingKey({ view2: "files", chapter: state.activeChapter, file: state.selectedFile }) },
      h("section", { class: "file-run", "data-run": "0" }, renderFileBand(run), folded(file) ? renderFolded(run) : renderMarkdownRun(run)),
    );
  }
  const parts: HTMLElement[] = [];
  run.hunks.forEach((entry) => parts.push(...renderGap(file, entry.index, "full"), renderHunk(file, entry)));
  if (file.hunks.length) parts.push(...renderGap(file, file.hunks.length, "full"));
  return h(
    "div",
    { class: "diff-view", "data-scroll": readingKey({ view2: "files", chapter: state.activeChapter, file: state.selectedFile }) },
    h("section", { class: "file-run", "data-run": "0" }, renderFileBand(run), ...(parts.length ? parts : [h("p", { class: "empty muted", text: "No content change (pure rename)." })])),
  );
}

/** Thread roots drawn on a line: wherever their anchors put them. Roots
 *  only — a follow-up is part of its thread's summary, not a second
 *  annotation on the same line. */
function rootNotesAt(path: string, line: number): SessionEvent[] {
  return state.events.filter((e) => {
    if (e.kind !== "note" || e.in_reply_to != null) return false;
    const at = placeOf(e);
    return !!at && at.file === path && at.line === line;
  });
}

/** One line of code with its gutter, annotations and composer. Shared by
 *  hunks and expanded context, so a line behaves identically however it
 *  came to be on screen. */
function renderLine(path: string, kind: "added" | "removed" | "context", content: string, n: number | null, extra = "", pos?: { hunk: number; at: number }): HTMLElement[] {
  const prefix = kind === "added" ? "+" : kind === "removed" ? "-" : " ";
  const notes = n === null ? [] : rootNotesAt(path, n);
  // A flag that has drifted off its line is worse than no flag: it
  // points confidently at code Claude never looked at.
  const flag = notes.find((x) => x.flag && placeOf(x)?.status !== "outdated")?.flag ?? undefined;
  const composing = state.composing?.file === path && state.composing?.line === n;
  const row = h(
    "div",
    {
      class: `diff-line diff-${kind}${extra}${state.session && n !== null ? " annotatable" : ""}${composing ? " composing" : ""}${flag ? ` flagged flag-${flag}` : ""}`,
      // Addressable, so a thread listed in the chat pane can scroll to the
      // line it is about.
      "data-line": n === null ? undefined : `${path}#${n}`,
      title: state.session && n !== null ? "Comment on this line" : undefined,
      onClick: state.session && n !== null
        ? () => { state.composing = { file: path, line: n, content }; drafts.focus(`line:${path}#${n}`); render(); }
        : undefined,
    },
    h(
      "span",
      { class: "diff-gutter" },
      // The mark sits in the gutter so a flagged line is findable while
      // scrolling, not only when it happens to be on screen.
      flag ? h("span", { class: `gutter-flag ${flag}`, text: flagGlyph(flag) }) : "",
      h("span", { class: "gutter-n", text: n === null ? "" : String(n) }),
    ),
    findOn("code") ? h("span", { class: "diff-text" }, prefix, ...marked(content)) : h("span", { class: "diff-text", text: `${prefix}${content}` }),
  );
  if (findOn("code") && pos && isCurrentLine(path, kind, content, n, pos)) row.classList.add("find-current");
  const attached = notes.map((note) => renderInlineNote(note, placeOf(note)?.status === "outdated"));
  return [row, ...attached, ...(composing ? [renderComposer()] : [])];
}

/** One hunk with its gutter, annotations and composer. Shared by both
 *  views, so a line behaves identically however it was reached. */
/** An image from the diff's commits, fetched once per diff. */
function imageAt(path: string, old: boolean): string | "loading" | { error: string } {
  const key = `${state.digest}|${old ? "old" : "new"}|${path}`;
  const have = state.images.get(key);
  if (have !== undefined) return have;
  state.images.set(key, "loading");
  if (state.repoPath) {
    void fileImage(state.repoPath, state.staged, state.revision.trim() || null, path, old)
      .then((url) => state.images.set(key, url))
      .catch((e) => state.images.set(key, { error: String(e) }))
      .then(() => render());
  }
  return "loading";
}

/** Whether the webview can show `path` as an image. Matches the list the
 *  backend will serve. */
function isImage(path: string | null): boolean {
  return !!path && /\.(png|jpe?g|gif|webp|avif|bmp|ico|svg)$/i.test(path);
}

function renderImage(path: string, old: boolean, label: string): HTMLElement {
  const img = imageAt(path, old);
  return h(
    "figure",
    { class: `bin-side bin-${old ? "old" : "new"}` },
    h("figcaption", { text: label }),
    typeof img === "string" && img !== "loading"
      ? h("img", { src: img, alt: path })
      : h("div", { class: "bin-placeholder muted", text: img === "loading" ? "Loading…" : img.error }),
  );
}

/** A binary file's one hunk: the image itself, both sides when it
 *  changed, or a line saying there is nothing to read. */
function renderBinary(file: DiffFile, entry: HunkEntry): HTMLElement {
  const sides: HTMLElement[] = [];
  if (isImage(file.old_path ?? file.new_path)) {
    if (file.status !== "added" && file.old_path) sides.push(renderImage(file.old_path, true, file.status === "deleted" ? "Deleted" : "Before"));
    if (file.status !== "deleted" && file.new_path) sides.push(renderImage(file.new_path, false, file.status === "added" ? "Added" : "After"));
  }
  return h(
    "div",
    { class: "hunk binary-hunk", "data-hunk": entry.key },
    sides.length
      ? h("div", { class: "bin-sides" }, ...sides)
      : h("div", { class: "bin-placeholder muted", text: "Binary file, not shown." }),
  );
}

function renderHunk(file: DiffFile, entry: HunkEntry): HTMLElement {
  if (file.binary) return renderBinary(file, entry);
  const path = pathOf(file);
  const hunk = file.hunks[entry.index];
  // Each line with its new-file number, so an annotation refers to a line
  // the agent can actually find. Removed lines have none and are not
  // annotatable. A slice is only its part of the hunk.
  const { rows, above, below } = hunkRows(hunk, entry.slice);
  const elided = (n: number, where: string) =>
    n ? [h("div", { class: "hunk-elided muted", text: `⋯ ${n} more line${n === 1 ? "" : "s"} of this hunk ${where}` })] : [];
  return h(
    "div",
    // Addressable, so the navigator can jump to it and say which one is
    // on screen.
    { class: "hunk", "data-hunk": entry.key },
    // Sticks under the file band. The file is the band's to name; this
    // says where in the file, and which hunk of how many.
    h(
      "div",
      { class: "hunk-header", title: hunk.header },
      h("span", { class: "hunk-lines", text: entry.lines }),
      h("span", { class: "hunk-context", text: entry.context }),
      h(
        "span",
        { class: "hunk-meta" },
        h("span", { class: "file-stat added", text: `+${entry.added}` }),
        h("span", { class: "file-stat removed", text: `−${entry.removed}` }),
        h("span", {
          class: "hunk-pos",
          text: `${entry.index + 1}/${file.hunks.length}${entry.slice ? " · part" : ""}`,
          title: entry.slice ? "Part of a hunk split between chapters" : undefined,
        }),
      ),
    ),
    ...elided(above, "above"),
    ...rows.flatMap((line) => renderLine(path, line.kind, line.content, line.n, "", { hunk: entry.index, at: line.at })),
    ...elided(below, "below"),
  );
}

function contextKey(path: string): string {
  return `${state.digest}|${path}`;
}

function gapsOf(file: DiffFile): Gap[] {
  const text = state.fileText.get(contextKey(file.new_path ?? ""));
  return gapsAround(file.hunks.map((hk) => spanOf(hk.header)), Array.isArray(text) ? text.length : null);
}

/** Open more of a gap, fetching the file the first time. Lines appear
 *  below the bar that was clicked, so nothing above it moves and the
 *  reader's place holds without any scroll correction. */
async function expandGap(file: DiffFile, index: number, edge: "top" | "bottom" | "all", n = STEP): Promise<void> {
  const path = file.new_path;
  if (!path || !state.repoPath) return;
  const key = contextKey(path);
  if (!Array.isArray(state.fileText.get(key))) {
    state.fileText.set(key, "loading");
    render();
    try {
      state.fileText.set(key, await fileText(state.repoPath, state.staged, state.revision.trim() || null, path));
    } catch (e) {
      state.fileText.set(key, { error: String(e) });
      render();
      return;
    }
  }
  const gap = gapsOf(file)[index];
  if (!gap) return;
  const per = (state.opened[key] ??= {});
  per[index] = openGap(gap, per[index] ?? { top: 0, bottom: 0 }, edge, n);
  render();
}

/** The unchanged code in gap `index` of `file`, and the bar that opens it.
 *
 *  `full` is the file view: the whole gap, opened from either edge.
 *  `above` and `below` are the narrative, where a hunk stands alone in its
 *  chapter: only the edge touching that hunk is offered, because the code
 *  at the far edge belongs to a hunk that may be in another chapter. */
function renderGap(file: DiffFile, index: number, mode: "full" | "above" | "below"): HTMLElement[] {
  const path = file.new_path;
  // A deleted file has no new side to show, and an added one is already
  // shown whole.
  // A binary file has no lines, so no gaps between them.
  if (!path || file.status === "deleted" || file.status === "added" || file.binary) return [];
  const gaps = gapsOf(file);
  const gap = gaps[index];
  if (!gap || sizeOf(gap) === 0) return [];
  const key = contextKey(path);
  const text = state.fileText.get(key);
  const lines = Array.isArray(text) ? text : null;
  const opened = state.opened[key]?.[index] ?? { top: 0, bottom: 0 };
  const lay = layout(gap, opened);
  const isFirst = index === 0;
  const isLast = index === gaps.length - 1;

  const rows = (range: [number, number] | null): HTMLElement[] => {
    if (!range || !lines) return [];
    const out: HTMLElement[] = [];
    for (let n = range[0]; n <= range[1] && n <= lines.length; n++) out.push(...renderLine(path, "context", lines[n - 1], n, " expanded"));
    return out;
  };

  const top = mode === "above" ? [] : rows(lay.top);
  const bottom = mode === "below" ? [] : rows(lay.bottom);
  // Lines no edge has opened. Not "lines this view is not showing": in the
  // narrative, lines opened from the far edge sit beside the other hunk,
  // and offering to open them again is a button that does nothing.
  const remaining = lay.hidden;

  const canTop = mode !== "above" && !isFirst;
  const canBottom = mode !== "below" && !isLast;
  // "All" in the narrative opens from the edge this hunk touches, so the
  // lines land beside it rather than beside a hunk in another chapter.
  const allEdge = mode === "full" ? "all" : mode === "above" ? "bottom" : "top";
  const button = (text: string, title: string, edge: "top" | "bottom" | "all", n = STEP) =>
    h("button", { class: "gap-btn", text, title, onClick: (e) => { e.stopPropagation(); void expandGap(file, index, edge, n); } });

  let bar: HTMLElement | null = null;
  if (remaining == null || remaining > 0) {
    const label = remaining == null ? "more lines" : `${remaining} unchanged line${remaining === 1 ? "" : "s"}`;
    const buttons: HTMLElement[] = [];
    if (text === "loading") buttons.push(h("span", { class: "gap-note", text: "Loading…" }));
    else if (text && !Array.isArray(text)) buttons.push(h("span", { class: "gap-note", text: text.error }));
    else if (remaining != null && remaining <= STEP) buttons.push(button(`Show ${label}`, "Show them all", allEdge, remaining));
    else {
      if (canTop) buttons.push(button(`↓ ${STEP} more`, "Show the lines below the code above", "top"));
      if (canBottom) buttons.push(button(`↑ ${STEP} more`, "Show the lines above the code below", "bottom"));
      if (remaining != null) buttons.push(button(`Show all ${remaining}`, "Show the whole gap", allEdge, remaining));
      else buttons.push(h("span", { class: "gap-note", text: "to the end of the file" }));
    }
    bar = h("div", { class: "gap-bar", "data-gap": `${path}#${index}` }, h("span", { class: "gap-gutter", text: "⋯" }), ...buttons);
  }
  return [h("div", { class: "gap" }, ...top, bar, ...bottom)];
}

/** Switch between the agent's reading of the diff and the plain one.
 *
 *  Files is the ground truth and is always one click away — the narrative
 *  is a claim about the change, and a reviewer must never be more than a
 *  moment from the unarguable version. */
function ago(ms: number): string {
  if (!ms) return "";
  const s = Math.max(0, Math.round((Date.now() - ms) / 1000));
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.round(s / 60)}m ago`;
  if (s < 86400) return `${Math.round(s / 3600)}h ago`;
  return `${Math.round(s / 86400)}d ago`;
}

/** In the inbox, on a review someone is listening to (or any part of a
 *  group): a small mark, so you know which ones will answer. */
function listeningMark(...rs: ReviewSummary[]): HTMLElement | "" {
  const r = rs.find((x) => (x.presence?.listening ?? 0) > 0);
  const said = r ? presenceLine(r.presence, Date.now())?.text : undefined;
  if (!said) return "";
  return h("span", { class: "review-listening", title: `${said}: a note gets to it within seconds`, "aria-label": said }, h("i", { class: "presence-dot" }));
}

/** A delete is on its way; a second click waits for it. */
let deleting = false;

/** Put a Delete… question away, and give the keyboard back to its
 *  button. */
function cancelDelete(): void {
  const path = state.confirmDelete;
  state.confirmDelete = null;
  render();
  // The row's own button: Delete… shows only on hover, so can't hold focus.
  const del = path ? [...document.querySelectorAll<HTMLElement>(".review-delete")].find((b) => b.dataset.path === path) : undefined;
  del?.closest(".review-row")?.querySelector<HTMLElement>(".review-open")?.focus();
}

/** The inbox: every review on disk, waiting ones first.
 *
 *  Built from the directory alone, so a review outlives the agent that
 *  wrote it — a crashed or closed session leaves a review you can still
 *  open, read in full, and decide. Or archive, when it does not need a
 *  decision at all. How it is arranged is inbox.ts. */
// ---- Reviews read together ---------------------------------------------
//
// A group of reviews, in stacks and bundles, or a stack of layers; both
// are one model (group.ts). Here: the outline beside the reading pane, the
// group's own page, a note written on one part for another, and approving
// several at once.

/** The group the open review is in, or is. */
function openGroup(): Group | null {
  return groupFor(state.reviews, state.wholeStack?.back ?? state.activeReview);
}

/** Whether the page open is the group's own rather than a part's. */
function onGroupPage(g: Group): boolean {
  return !!state.wholeStack || (!!g.own && g.own.path === state.activeReview);
}

/** The node on screen, under every node it is in. */
function trail(g: Group): GroupPart[] {
  const at = onGroupPage(g) ? (n: GroupPart) => n.id === state.groupNode : (n: GroupPart) => n.review?.path === state.activeReview;
  const p = pathTo(g.root, at);
  return p.length ? p : [g.root];
}

/** The other reviews a note written here can go to, and this one. */
function noteTargets(): ReviewSummary[] {
  const g = openGroup();
  return g ? [...(g.own ? [g.own] : []), ...g.parts] : [];
}

/** How a note's target is named: the group as a whole, or a part. */
function targetLabel(r: ReviewSummary): string {
  return r.group ? `All of “${r.title}”` : layerLabel(r);
}

/** The other part a composer's note goes to, or null for this one. */
function noteTargetFor(key: string): ReviewSummary | null {
  const to = state.noteTargets[key];
  return to && to !== state.activeReview ? noteTargets().find((r) => r.path === to) ?? null : null;
}

/** Under a composer in a group: which part the note is for. */
function layerPicker(key: string): HTMLElement | "" {
  const layers = noteTargets();
  if (layers.length < 2 || !state.activeReview) return "";
  const to = noteTargetFor(key)?.path ?? state.activeReview;
  return h(
    "label",
    { class: "layer-picker", title: "Write this on another part instead. It goes into that part's conversation, saying it was written here and about which line." },
    h("span", { text: "For" }),
    h(
      "select",
      {
        class: "field layer-select",
        onChange: (e) => {
          const v = (e.target as HTMLSelectElement).value;
          if (v === state.activeReview) delete state.noteTargets[key];
          else state.noteTargets[key] = v;
          // Back to the box, with what was typed in it.
          drafts.focus(key);
          render();
        },
      },
      ...layers.map((r) => h("option", { value: r.path, text: r.path === state.activeReview ? `${targetLabel(r)} (this one)` : targetLabel(r), selected: r.path === to })),
    ),
  );
}

/** Send what a composer holds: to this layer as usual, or to the other
 *  layer the reviewer picked for it. */
async function submitNote(key: string, at: { file?: string | null; line?: number | null; content?: string | null; chapter?: string | null } = {}): Promise<void> {
  const to = noteTargetFor(key);
  if (!to) {
    await send(key, at);
    return;
  }
  // Images are saved beside the layer on screen, so they can't go with a
  // note to another layer; never dropped without a word.
  await savingImages.get(imageKey(key));
  if ((pendingImages.get(imageKey(key)) ?? []).length) {
    state.error = "Images stay with the review on screen. Send them here, or remove them to send the note to another part.";
    render();
    return;
  }
  const taken = drafts.take(key);
  const text = taken.trim();
  if (!text) {
    drafts.putBack(key, taken);
    return;
  }
  const about: About | null = at.file && at.line != null ? { file: at.file, line: at.line, content: at.content ?? null } : null;
  try {
    const list = await noteToLayer(to.path, text, about);
    // Said here, so not news when the inbox notices it. Only that layer:
    // anything new elsewhere still is.
    const sent = list.find((r) => r.path === to.path);
    if (sent) state.seenEvents.set(sent.path, sent.spoken);
    state.reviews = list;
    delete state.noteTargets[key];
    notice(`Sent to ${targetLabel(to)}`, to.path);
  } catch (e) {
    drafts.putBack(key, taken);
    state.error = String(e);
  }
  render();
}

/** A short-lived line at the foot of the window, opening `path` on a
 *  click. For something the reviewer just did, so never a notification. */
function notice(text: string, path: string | null = null): void {
  const id = ++toastId;
  state.toasts.push({ id, text, path: path ?? undefined, thread: null });
  setTimeout(() => {
    state.toasts = state.toasts.filter((t) => t.id !== id);
    render();
  }, 5000);
}

/** Open a part, or the group's page on one of its stacks or bundles,
 *  keeping the keyboard in the outline if it was there. */
async function openNode(g: Group, n: GroupPart): Promise<void> {
  const inOutline = !!document.activeElement?.closest(".group-outline");
  if (n.review) await selectReview(n.review);
  else if (!g.own) await enterWholeStack(g);
  else if (g.own.path !== state.activeReview) await selectReview(g.own, n.id);
  else if (state.groupNode !== n.id || state.view2 !== "parts") {
    pushNav();
    state.groupNode = n.id;
    state.view2 = "parts";
    render();
  }
  if (inOutline) document.querySelector<HTMLElement>(".group-row.on")?.focus();
}

/** The page of a stack that has no log of its own: its layers, and once
 *  they are pinned, one diff from the bottom layer's base to the top
 *  layer's head. Verdicts and notes belong to the layers. */
async function enterWholeStack(g: Group): Promise<void> {
  if (state.wholeStack && g.parts.some((r) => r.path === state.wholeStack!.back)) {
    if (state.view2 !== "parts") setView("parts");
    return;
  }
  const back = g.parts.find((r) => r.path === state.activeReview) ?? firstToRead(g.parts);
  if (find.open) closeFind();
  rememberPlace();
  state.wholeStack = { back: back.path };
  state.activeReview = null;
  state.showInbox = false;
  state.session = false;
  state.events = [];
  state.history = [];
  state.bundle = null;
  state.composing = null;
  state.chatThread = null;
  state.openThread = null;
  state.splitAsk = null;
  state.commitView = null;
  state.codeView = null;
  state.confirmApproveAll = false;
  state.decided = null;
  state.view2 = "parts";
  state.groupNode = "";
  state.apart = [];
  state.staged = false;
  state.files = [];
  state.summary = null;
  nav.back = [];
  nav.forward = [];
  void refreshApart();
  const whole = wholeRevision(g);
  if (!whole || !back.repo) {
    render();
    return;
  }
  state.revision = whole;
  await loadFor(back.repo);
}

/** Everything a stack with no log of its own changes, once both its ends
 *  are pinned. Two object ids: the same diff however the branches move. */
function wholeRevision(g: Group): string | null {
  const bottom = g.parts[0].pin;
  const top = g.parts[g.parts.length - 1].pin;
  return bottom && top ? `${bottom.base}..${top.head}` : null;
}

/** Keep that page on what its layers are now: one can be pinned, or
 *  pinned again, while it is open. */
async function syncWholeStack(): Promise<void> {
  const g = state.wholeStack && openGroup();
  if (!g) return;
  const whole = wholeRevision(g);
  const repo = g.parts[0].repo;
  if (!whole || !repo || whole === state.revision) return;
  state.revision = whole;
  state.confirmApproveAll = false;
  await loadFor(repo, true);
}

const DOT: Record<string, string> = { ready: "✓", approved: "✓", rejected: "✗" };
const statusDot = (g: Group, r: ReviewSummary, id?: string) => {
  const st = partState(g, r);
  return h("span", { class: `part-dot big ${st.kind}`, "data-dot": id, text: DOT[st.kind] ?? "" });
};
const toneOf = (kind: string) => (kind === "rejected" || kind === "held" ? " bad" : kind === "ready" ? " ok" : "");

/** The parts in order, drawn as they fit together, with the open part's
 *  chapters or files unfolded inside it. */
function renderGroupOutline(g: Group): HTMLElement {
  const at = trail(g).at(-1)!;
  // What the page on screen holds, under its own row.
  const inside = (depth = 0) => {
    const list = [...(onNarrative() ? [tocHead(), ...tocRows()] : state.view2 === "parts" ? [] : fileRows()), ...alongsideRows()];
    return list.length ? h("div", { class: "group-inside", style: `--depth: ${depth}` }, ...list) : "";
  };
  const row = (n: GroupPart, depth: number, up?: GroupPart): (HTMLElement | string)[] => {
    const on = n === at;
    const st = n.review ? partState(g, n.review) : null;
    // Only the links its own status doesn't already name.
    const also = links(g, n).filter((r) => !st?.text.includes(`“${r.title}”`));
    const status = st?.text || (n.review ? "To review" : "");
    const self = h(
      "button",
      {
        // Said in full, since the lines and the indent can't be heard.
        "aria-label": [n.title, n.kind === "bundle" ? `${n.parts.length} parts in any order` : n.kind === "stack" ? `${n.parts.length} parts in order` : "", up && up !== g.root ? `in ${up.title}` : "", status, also.length ? `also needs ${names(also)}` : "", n.waitFor ?? ""].filter(Boolean).join(". "),
        class: `group-row ${n.kind}${on ? " on" : ""}`,
        style: `--depth: ${depth}`,
        "aria-current": on ? "page" : undefined,
        title: n.kind === "bundle" ? `${n.title}: these don't depend on each other` : undefined,
        onClick: () => { if (on && n.review && state.view2 !== "parts") jumpWithin(state.view2 === "narrative" ? ".chapter-head" : `[data-run="0"]`); else void openNode(g, n); },
      },
      n.review ? statusDot(g, n.review, n.id) : h("span", { class: "part-dot fork", "data-dot": n.id }),
      h(
        "span",
        { class: "group-row-text" },
        h("span", { class: "group-row-title", text: n.kind === "bundle" ? "In any order" : n.title }),
        st?.text ? h("span", { class: `group-row-note${toneOf(st.kind)}`, text: st.text }) : "",
        also.length ? h("span", { class: "group-row-note link", text: `Also needs ${names(also)}` }) : "",
        n.waitFor ? h("span", { class: "group-row-note link", text: n.waitFor }) : "",
      ),
    );
    const deeper = n.kind === "bundle" ? depth + 1 : depth;
    return [self, on && n.review ? inside(depth) : "", ...n.parts.flatMap((c) => row(c, deeper, n))];
  };
  const onRoot = at === g.root;
  return h(
    "nav",
    { class: "group-outline", "aria-label": g.title },
    h(
      "div",
      { class: "group-scroll", "data-scroll": `${g.own?.path ?? g.parts[0].path}|outline` },
      h(
        "button",
        { class: `group-row root${onRoot ? " on" : ""}`, "aria-current": onRoot ? "page" : undefined, onClick: () => void openNode(g, g.root) },
        h("span", { class: "group-row-text" }, h("span", { class: "group-row-title", text: g.title }), h("span", { class: "group-row-note", text: tally(g, g.parts) })),
      ),
      onRoot ? inside() : "",
      h("div", { class: "group-tree" }, ...g.root.parts.flatMap((c) => row(c, 0))),
    ),
    askFoot(),
  );
}

/** Join the outline's dots. Measured from what was just laid out, since a
 *  title can wrap and a part can be unfolded. */
function drawOutlineLines(): void {
  const tree = document.querySelector<HTMLElement>(".group-tree");
  const g = tree && openGroup();
  if (!tree || !g) return;
  tree.querySelector("svg")?.remove();
  const box = tree.getBoundingClientRect();
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("width", String(box.width));
  svg.setAttribute("height", String(box.height));
  svg.setAttribute("aria-hidden", "true");
  const dot = (id: string) => {
    const b = tree.querySelector(`[data-dot="${id}"]`)?.getBoundingClientRect();
    return b && { x: b.x + b.width / 2 - box.x, y: b.y + b.height / 2 - box.y, r: b.height / 2 };
  };
  for (const [from, to] of edges(g.root)) {
    const a = dot(from);
    const b = dot(to);
    if (!a || !b) continue;
    const line = document.createElementNS(ns, "path");
    line.setAttribute("d", Math.abs(a.x - b.x) < 1 ? `M${a.x} ${a.y + a.r}V${b.y - b.r}` : `M${a.x} ${a.y + a.r}V${b.y - 8}Q${a.x} ${b.y} ${a.x + 8} ${b.y}H${b.x - b.r}`);
    svg.append(line);
  }
  tree.prepend(svg);
}

/** Where you are: the group, each stack or bundle on the way, the part. */
function crumbTitle(): HTMLElement[] {
  const g = openGroup();
  if (!g) return [h("span", { class: "crumb-title", text: currentReviewTitle() })];
  const path = trail(g);
  return path.flatMap((n, i) =>
    i === path.length - 1
      ? [h("span", { class: "crumb-title", text: n.title })]
      : [h("button", { class: "crumb-up", text: n.title, onClick: () => void openNode(g, n) }), h("span", { class: "crumb-sep", text: "›" })],
  );
}

/** Over the reading pane: that this review was split, or what is wrong
 *  with the part or the group on screen. */
function renderGroupNotes(g: Group | null): HTMLElement | "" {
  const me = state.reviews.find((r) => r.path === state.activeReview);
  const into = me?.split_into ? state.reviews.find((r) => r.path === me.split_into) : undefined;
  const notes: HTMLElement[] = [];
  if (into) notes.push(h("div", { class: "group-note" }, "Split into ", h("button", { class: "linkish", text: `“${into.title}”`, onClick: () => void selectReview(into) }), ". This review is set aside while you use that one."));
  if (g) {
    const whole = onGroupPage(g);
    for (const a of state.apart) if (whole || a.part === state.activeReview) notes.push(h("div", { class: "group-note warn", text: `${a.text} Claude has to merge it in and send it again.` }));
    // Code in the merge a part starts from, which no part's diff shows:
    // read it here, since approving every part wouldn't.
    for (const x of state.hidden) {
      if (!whole && x.part !== state.activeReview) continue;
      notes.push(h("div", { class: "group-note warn" }, `${x.text} `, h("button", { class: "linkish", text: "Read it", "data-no-part": x.part, "data-at": "note", title: "What this part starts from that no part's diff shows. Read only.", onClick: (e) => void openHidden(x.part, e.currentTarget as HTMLElement) })));
    }
    if (whole) for (const p of g.own ? g.problems : numberingProblems(g.parts)) notes.push(h("div", { class: "group-note warn", text: g.own ? `Sent wrong: ${p}.` : `The layers are numbered oddly: ${p}.` }));
  }
  return notes.length ? h("div", { class: "group-notes" }, ...notes) : "";
}

/** A group's own page, or that of a stack or bundle in it: why it is one,
 *  and its parts. */
function renderGroupPage(g: Group): HTMLElement {
  const n = trail(g).at(-1)!;
  const brief = n === g.root ? state.events.find((e) => e.kind === "brief") : undefined;
  const item = (c: GroupPart): (HTMLElement | string)[] => {
    const st = c.review ? partState(g, c.review) : null;
    const size = c.review && state.sizes[c.review.path];
    return [
      // What stands between the part above and this one.
      c.waitFor ? h("div", { class: "group-between", text: c.waitFor }) : "",
      h(
        "button",
        { class: "group-item", onClick: () => void openNode(g, c) },
        c.review ? statusDot(g, c.review) : h("span", { class: "part-dot fork" }),
        h("span", { class: "group-item-text" }, h("span", { class: "group-item-title", text: c.title }), c.summary ? h("span", { class: "group-item-why", text: c.summary }) : "", size && !c.review!.decided ? h("span", { class: "review-size" }, ...sizeParts(size.added, size.removed)) : ""),
        h("span", { class: `group-item-state${st ? toneOf(st.kind) : ""}`, text: c.review ? st!.text || (c.review.archived ? "Archived" : "To review") : `${leaves(c).length} parts · ${tally(g, leaves(c))}` }),
      ),
    ];
  };
  return h(
    "div",
    { class: "diff-view group-page", "data-scroll": readingKey({ view2: "parts", chapter: 0, file: 0 }) },
    h("h1", { text: n.title }),
    brief?.summary ? prose(brief.summary, "group-why") : n.summary ? prose(n.summary, "group-why") : "",
    n.kind === "bundle" ? h("p", { class: "group-order", text: "These don't depend on each other. Review and land them in any order." }) : "",
    n.waitFor ? h("p", { class: "group-order link", text: `Before this lands: ${n.waitFor}` }) : "",
    h("div", { class: "group-items" }, ...n.parts.flatMap(item)),
    // What was made about this stack or bundle; the whole's page has the
    // rest of it too.
    itemCards(items().filter((i) => (n === g.root ? !pathTo(g.root, (x) => x !== g.root && x.title === i.chapter).length : i.chapter === n.title))),
  );
}

/** Under a part, before its verdict: what it sits on, and what a
 *  rejection would hold back. */
function partRelations(g: Group, me: ReviewSummary): HTMLElement[] {
  const st = partState(g, me);
  const on = partsOn(g, me);
  const above = partsAbove(g, me);
  const out: HTMLElement[] = [];
  if (st.kind === "held") out.push(h("p", { class: "part-note bad", text: `${st.text}. This may change once that is fixed.` }));
  else if (on.length) out.push(h("p", { class: "part-note", text: `Builds on ${names(on)}.` }));
  for (const c of conditions(g, me)) out.push(h("p", { class: "part-note link", text: `Before this lands: ${c}` }));
  if (above.length) out.push(h("p", { class: "part-note", text: `Rejecting this also holds back ${names(above)}.` }));
  return out;
}

function nextButton(g: Group, from: string | null): HTMLElement | "" {
  const next = nextPart(g, from);
  return next ? h("button", { class: "btn", text: `Next: ${next.title}`, onClick: () => void selectReview(next) }) : "";
}

/** Under a part with a verdict: where that leaves it, and what's next. */
function renderPartDecided(g: Group, me: ReviewSummary): HTMLElement {
  const st = partState(g, me);
  const above = partsAbove(g, me);
  return h(
    "div",
    { class: "action-bar" },
    h("p", { class: `part-note strong${toneOf(st.kind)}`, text: `${st.text}.` }),
    ...(st.kind === "rejected" ? [] : conditions(g, me).map((c) => h("p", { class: "part-note link", text: `Before this lands: ${c}` }))),
    st.kind === "rejected" && above.length ? h("p", { class: "part-note", text: `Holds back ${names(above)}.` }) : "",
    nextButton(g, me.path) || h("button", { class: "btn", text: `Back to “${g.title}”`, onClick: () => void openNode(g, g.root) }),
  );
}

/** Under a group's page: start reading, or approve what's left of it,
 *  each part against its own pinned diff, after saying which. */
function renderGroupActions(g: Group): HTMLElement {
  const n = trail(g).at(-1)!;
  const all = leaves(n);
  const open = readable(g, all);
  const ready = all.filter((r) => partState(g, r).kind === "ready").length;
  const held = all.filter((r) => partState(g, r).kind === "held").length;
  if (!open.length) {
    return h(
      "div",
      { class: "action-bar" },
      h("p", { class: `part-note strong${ready === all.length ? " ok" : ""}`, text: `${ready} of ${all.length} ready to land.` }),
      held ? h("p", { class: "part-note bad", text: `${held} held back by a rejection.` }) : "",
      nextButton(g, null),
    );
  }
  // A part over code no part shows is approved on its own, once read.
  const unseen = open.filter((r) => state.hidden.some((x) => x.part === r.path));
  const together = open.filter((r) => !unseen.includes(r));
  const why = !g.own && wholeRevision(g) !== state.revision ? "Still loading these as they stand."
    : state.apart.some((a) => open.some((r) => r.path === a.part)) ? "Some parts no longer fit together."
    : !together.length ? "Some code is in no part: read it on that part's page, then approve that part on its own." : open.some((r) => !r.pin && !r.repos?.length) ? "Still being pinned; a few seconds." : "";
  const cancel = () => { state.confirmApproveAll = false; render(); document.querySelector<HTMLElement>(".approve-all")?.focus(); };
  const label = together.length === 1 ? (unseen.length ? "Approve the other one" : "Approve the last one") : unseen.length ? `Approve the other ${together.length}` : `Approve all ${together.length}`;
  if (state.confirmApproveAll && !why) {
    return h(
      "div",
      { class: "action-bar approve-all-confirm", role: "group", "aria-label": label, onKeyDown: (e) => { if ((e as KeyboardEvent).key === "Escape") { e.preventDefault(); e.stopPropagation(); cancel(); } } },
      h("p", { text: `Approve ${together.length === 1 ? "this" : `these ${together.length}`}, as they stand now?` }),
      h("ul", {}, ...together.map((r) => h("li", { text: layerLabel(r) }))),
      unseen.length ? h("p", { class: "part-note", text: `Not ${unseen.map(layerLabel).join(", ")}: some code it starts from is in no part. Read it on its page and approve it on its own.` }) : "",
      h(
        "div",
        { class: "action-row" },
        h("button", { class: "btn approve-all-cancel", text: "Cancel", onClick: cancel }),
        h("button", { class: "btn primary", text: label, disabled: state.submitting, onClick: () => void approveAll(together) }),
      ),
    );
  }
  return h(
    "div",
    { class: "action-bar" },
    h("p", { class: "part-note", text: `${tally(g, all)}.${held ? ` ${held} held back by a rejection.` : ""}` }),
    why ? h("p", { class: "part-note link", text: !together.length && unseen.length ? why : `${why} Read them one by one, or wait to approve them together.` }) : "",
    !why && unseen.length ? h("p", { class: "part-note link", text: `${unseen.map(layerLabel).join(", ")} starts from code no part shows: approve it on its own, once you've read it.` }) : "",
    h(
      "div",
      { class: "action-row" },
      h("button", { class: "btn", text: "Start", title: `Opens “${open[0].title}”`, onClick: () => void selectReview(open[0]) }),
      h("button", { class: "btn primary approve-all", text: `${label}…`, disabled: state.submitting || !!why, onClick: () => { state.confirmApproveAll = true; render(); document.querySelector<HTMLElement>(".approve-all-cancel")?.focus(); } }),
    ),
  );
}

async function approveAll(parts: ReviewSummary[]): Promise<void> {
  state.submitting = true;
  state.error = null;
  render();
  try {
    const list = await approveStack(state.wholeStack?.back ?? state.activeReview!, parts.map((r) => r.path));
    // The verdicts are news to no one; only the parts just decided.
    for (const r of list) if (r.decided && parts.some((p) => p.path === r.path)) state.seenEvents.set(r.path, r.spoken);
    state.reviews = list;
    state.confirmApproveAll = false;
  } catch (e) {
    state.error = String(e);
  } finally {
    state.submitting = false;
    render();
  }
}

function renderInbox(): HTMLElement {
  const view = state.inboxView;
  const grouping = state.place.inbox_group === "project" ? "project" : "date";
  const projects = projectsIn(state.reviews, view);
  // A remembered filter for a project with nothing in this view would show
  // an empty list with no reason why; it falls back to every project.
  const project = state.place.inbox_project != null && projects.some((p) => p.repo === state.place.inbox_project) ? state.place.inbox_project : null;
  const sections = arrange(state.reviews, view, grouping, project);
  const archivedCount = state.reviews.filter((r) => r.archived).length;

  const archive = async (r: ReviewSummary, archived: boolean) => {
    if (state.confirmDelete === r.path) state.confirmDelete = null;
    try {
      state.reviews = await setArchived(r.path, archived);
    } catch (e) {
      state.error = String(e);
    }
    render();
    // Unarchived, it is waiting again, and sized like the rest.
    if (!archived) void refreshSizes();
  };

  // Deleting is for a review that should never have existed. It is
  // offered only among the archived, so it can't be taken for Archive,
  // and it asks first, naming the review.
  const remove = async (r: ReviewSummary) => {
    // One request per question, however many clicks.
    if (deleting) return;
    deleting = true;
    const wasOpen = state.activeReview === r.path;
    // Nothing of a deleted review is remembered: leave it before opening
    // the next, so its place isn't saved back.
    if (wasOpen) state.activeReview = null;
    const behind = state.wholeStack?.back === r.path;
    const layer = openGroup()?.parts.find((x) => x.path !== r.path);
    try {
      state.reviews = await deleteReview(r.path);
    } catch (e) {
      if (wasOpen) state.activeReview = r.path;
      state.error = String(e);
      render();
      return;
    } finally {
      deleting = false;
    }
    // Forget where you were in it.
    delete state.place.scroll[r.path];
    delete state.place.chapter[r.path];
    delete state.place.read[r.path];
    if (state.place.review === r.path) state.place.review = null;
    void savePlace(state.place);
    state.confirmDelete = null;
    // The page of a stack is held by one of its layers: another will do.
    if (behind && layer) {
      state.wholeStack = { back: layer.path };
      void syncWholeStack();
    } else if (behind) state.wholeStack = null;
    if (wasOpen || (behind && !layer)) {
      // Nothing is left to show; open what is waiting, or start afresh.
      const next = state.reviews.find((x) => !x.archived && !x.decided) ?? state.reviews.find((x) => !x.archived);
      if (next) {
        await selectReview(next);
        // You were tidying the list: it stays open.
        state.showInbox = true;
        render();
      } else location.reload();
      return;
    }
    render();
  };
  const confirmRow = (r: ReviewSummary) =>
    h(
      "div",
      { class: "review-delete-confirm", role: "group", "aria-label": `Delete ${r.title}` },
      h("p", {}, "Delete ", h("b", { text: `“${r.title}”` }), " for good? Its conversation and images go too, and it can't be brought back."),
      // An agent may still be tailing it for a verdict that will now never come.
      !r.decided ? h("p", { class: "review-delete-warn", text: "It has no verdict yet. If Claude is still waiting on it, an up-to-date threshold-review skill tells it the review is gone; an older one keeps waiting, so tell it yourself." }) : "",
      h(
        "div",
        { class: "review-delete-actions" },
        h("button", { class: "btn small danger", text: "Delete", onClick: () => void remove(r) }),
        h("button", { class: "btn small ghost review-delete-cancel", text: "Cancel", onClick: () => cancelDelete() }),
      ),
    );

  // A group or a stack: one row standing for every part, a dot for each,
  // opening on its own page.
  const stackRow = (entry: ReviewSummary) => {
    const layers = entry.layers ?? [];
    const g = groupFor(state.reviews, entry.path);
    const waiting = layers.filter((r) => !r.decided);
    const sized = entry.group && state.sizes[entry.path] ? [state.sizes[entry.path]] : waiting.map((r) => state.sizes[r.path]).filter(Boolean);
    const here = !!g && openGroup()?.root.title === g.title && openGroup()?.parts[0]?.path === g.parts[0]?.path;
    return [
      h(
        "div",
        { class: `review-row stack-entry${here ? " active" : ""}${entry.decided ? " decided" : ""}` },
        h(
          "button",
          { class: "review-open", onClick: () => void (g ? openNode(g, g.root) : selectReview(entry)) },
          h("div", { class: "review-title", text: entry.title }),
          h(
            "div",
            { class: "review-meta" },
            h("span", { class: "review-layers", text: g ? tally(g, layers) : "Nothing to review" }),
            entry.repo && grouping !== "project" ? h("span", { class: "review-repo", text: projectName(entry.repo) }) : "",
            h("span", { class: "review-age", text: ago(entry.last_at_ms) }),
            listeningMark(entry, ...layers),
          ),
          g ? h("div", { class: "part-dots", role: "img", "aria-label": layers.map((r) => `${r.title}: ${partState(g, r).text || "to review"}`).join("; ") }, ...layers.map((r) => h("i", { class: `part-dot ${partState(g, r).kind}`, title: [r.title, partState(g, r).text].filter(Boolean).join(": ") }))) : "",
          !entry.decided && sized.length
            ? h("div", { class: "review-size" }, ...sizeParts(sized.reduce((n, x) => n + x.added, 0), sized.reduce((n, x) => n + x.removed, 0)))
            : "",
        ),
        h("button", {
          class: "review-archive",
          text: "Archive",
          title: "Put every part away without approving or rejecting. It comes back if Claude says anything more.",
          onClick: () => void (async () => { for (const r of entry.group ? [...layers, entry] : layers) await archive(r, true); })(),
        }),
      ),
    ];
  };

  // The row is a container, not a button: opening the review and archiving
  // it are two actions, and a button inside a button is not a thing.
  const row = (r: ReviewSummary): (HTMLElement | string)[] => r.layers ? stackRow(r) : [
    h(
      "div",
      { class: `review-row${state.activeReview === r.path ? " active" : ""}${r.decided || setAside(r) ? " decided" : ""}${r.archived ? " archived" : ""}` },
      h(
        "button",
        { class: "review-open", title: r.path, onClick: () => void selectReview(r) },
        // A part listed on its own (archived) says what it is a part of.
        h("div", { class: "review-title", text: r.in_group ? `${titleOf(r.in_group)} · ${r.title}` : r.stack && r.layer ? `${r.stack} · ${layerLabel(r)}` : r.title }),
        setAside(r) ? h("div", { class: "review-split", text: `Split into “${titleOf(r.split_into!)}”` }) : "",
        h(
          "div",
          { class: "review-meta" },
          // The project is the section heading when grouped by it.
          r.repo && grouping !== "project" ? h("span", { class: "review-repo", text: projectName(r.repo) }) : "",
          reposLabel(r.repos) && grouping !== "project" ? h("span", { class: "review-repo", title: "One review across these repositories", text: reposLabel(r.repos) }) : "",
          r.revision ? h("span", { class: "review-rev", text: r.revision }) : "",
          h("span", { class: "review-age", text: ago(r.last_at_ms) }),
          listeningMark(r),
        ),
        // Only for what is waiting: the size is for budgeting the read.
        !r.decided && !r.archived && state.sizes[r.path]
          ? h(
              "div",
              { class: "review-size", title: `${state.sizes[r.path].files} file${state.sizes[r.path].files === 1 ? "" : "s"} changed` },
              ...sizeParts(state.sizes[r.path].added, state.sizes[r.path].removed),
            )
          : "",
      ),
      h("button", {
        class: "review-archive",
        text: r.archived ? "Unarchive" : "Archive",
        title: r.archived
          ? "Back to the inbox"
          : "Put away without approving or rejecting. It comes back if Claude says anything more.",
        onClick: () => void archive(r, !r.archived),
      }),
      r.archived
        ? h("button", {
            class: "review-archive review-delete",
            text: "Delete…",
            title: "Delete this review for good, for one that should never have existed",
            "data-path": r.path,
            onClick: () => {
              state.confirmDelete = r.path;
              render();
              // The question takes the keyboard, on its safe answer.
              document.querySelector<HTMLElement>(".review-delete-cancel")?.focus();
            },
          })
        : "",
    ),
    state.confirmDelete === r.path && r.archived ? confirmRow(r) : "",
  ];

  const groups: (HTMLElement | string)[] = sections.flatMap((sec) => [
    h(
      "div",
      { class: "inbox-group" },
      h("span", { text: grouping === "project" ? `${sec.title} · ${sec.reviews.length}` : sec.title }),
      sec.detail ? h("span", { class: "inbox-group-detail", text: sec.detail }) : "",
    ),
    ...sec.reviews.flatMap(row),
  ]);
  if (!sections.length) {
    groups.push(
      view === "archived"
        ? h("div", { class: "inbox-empty" }, h("p", { text: project ? "Nothing archived in this project." : "Nothing archived." }))
        : state.reviews.length
          ? h("div", { class: "inbox-empty" }, h("p", { text: "Nothing in the inbox." }), archivedCount ? h("p", { class: "muted", text: `${archivedCount} archived.` }) : "")
          : h("div", { class: "inbox-empty" },
              h("p", { text: "No reviews yet." }),
              h("p", { class: "muted", text: "Claude puts them in ~/.threshold/reviews. Leave Threshold open and they show up here." })),
    );
  }

  const setPlace = (patch: Partial<typeof state.place>) => {
    Object.assign(state.place, patch);
    void savePlace(state.place);
    render();
  };

  return h(
    "aside",
    { class: "inbox" },
    h(
      "div",
      { class: "inbox-head" },
      h(
        "div",
        { class: "toggle-group inbox-views" },
        h("button", { class: `toggle-btn${view === "inbox" ? " active" : ""}`, text: `Inbox${waitingCount() ? ` ${waitingCount()}` : ""}`, onClick: () => { state.inboxView = "inbox"; state.confirmDelete = null; render(); } }),
        h("button", { class: `toggle-btn${view === "archived" ? " active" : ""}`, text: `Archived${archivedCount ? ` ${archivedCount}` : ""}`, onClick: () => { state.inboxView = "archived"; state.confirmDelete = null; render(); } }),
      ),
      h("button", { class: "btn ghost small", text: "↻", title: "Refresh", onClick: () => void refreshReviews() }),
    ),
    h(
      "div",
      { class: "inbox-tools" },
      h(
        "select",
        {
          class: "field inbox-project",
          title: "Show one project",
          onChange: (e) => { const v = (e.target as HTMLSelectElement).value; setPlace({ inbox_project: v === "*" ? null : v }); },
        },
        h("option", { value: "*", text: "All projects", selected: project == null }),
        ...projects.map((p) => h("option", { value: p.repo, text: `${p.name} (${p.count})`, selected: project === p.repo, title: p.repo || undefined })),
      ),
      h(
        "div",
        { class: "toggle-group" },
        h("button", { class: `toggle-btn${grouping === "date" ? " active" : ""}`, text: "Date", title: "Waiting, then decided, newest first", onClick: () => setPlace({ inbox_group: "date" }) }),
        h("button", { class: `toggle-btn${grouping === "project" ? " active" : ""}`, text: "Project", title: "One section per project, the most recently active first", onClick: () => setPlace({ inbox_group: "project" }) }),
      ),
    ),
    h("div", { class: "inbox-list", "data-scroll": `|inbox:${view}` }, ...groups),
  );
}

/** Back and forward, then the view toggle and the narrative's coverage.
 *
 *  Back is how a jump stops being a commitment: follow a thread to its
 *  line in chapter one, then return to the exact spot in chapter four. */
function renderModeBar(): HTMLElement | string {
  const g = openGroup();
  const onGroup = !!g && onGroupPage(g);
  if (!state.session && !onGroup) return "";
  const cov = state.view2 === "parts" || state.view2 === "item" ? undefined : state.bundle?.coverage;
  const complete = !!cov && cov.unbundled.length === 0 && cov.phantom.length === 0;
  return h(
    "div",
    { class: "modebar" },
    h(
      "div",
      { class: "nav-group" },
      h("button", { class: "btn ghost small nav-btn", text: "←", title: "Back (⌘[)", disabled: !nav.back.length, onClick: navBack }),
      h("button", { class: "btn ghost small nav-btn", text: "→", title: "Forward (⌘])", disabled: !nav.forward.length, onClick: navForward }),
    ),
    onGroup
      ? h(
          "div",
          { class: "toggle-group" },
          h("button", { class: `toggle-btn${state.view2 === "parts" ? " active" : ""}`, text: "Parts", onClick: () => setView("parts") }),
          h("button", {
            class: `toggle-btn${state.view2 !== "parts" && state.view2 !== "item" ? " active" : ""}`,
            text: "Everything together",
            title: state.files.length ? "Every part's changes as one diff" : "Ready once the parts are pinned, a few seconds after they arrive",
            disabled: !state.files.length,
            onClick: () => { if (state.view2 === "parts" || state.view2 === "item") setView(state.bundle ? "narrative" : "files"); },
          }),
        )
      : "",
    state.bundle && state.view2 !== "parts"
      ? h(
          "div",
          { class: "toggle-group" },
          h("button", { class: `toggle-btn${state.view2 === "narrative" ? " active" : ""}`, text: "Narrative", onClick: () => setView("narrative") }),
          h("button", { class: `toggle-btn${state.view2 === "files" ? " active" : ""}`, text: "Files", onClick: () => setView("files") }),
        )
      : "",
    cov ? h("span", { class: `coverage${complete ? "" : " warn"}`, text: `${cov.claimed} of ${cov.total} hunks in a chapter` }) : "",
    cov?.generated.length ? h("span", { class: "coverage", text: `· ${countRefs(cov.generated)} generated`, title: "In files .gitattributes marks as generated. Listed after the chapters." }) : "",
    cov?.phantom.length
      ? h("span", { class: "coverage warn", text: `· ${cov.phantom.length} chapter reference${cov.phantom.length === 1 ? "" : "s"} not in this diff` })
      : "",
  );
}

function renderBrief(): HTMLElement | string {
  const brief = state.events.find((e) => e.kind === "brief");
  if (!brief) return "";
  return h(
    "div",
    { class: "brief" },
    findOn("discussion") ? h("div", { class: "brief-title" }, ...marked(brief.title ?? "")) : h("div", { class: "brief-title", text: brief.title ?? "" }),
    prose(brief.summary ?? "", "brief-summary"),
    ...(brief.implications ?? []).map((im) => prose(im, "brief-implication", true)),
  );
}

/** The table of contents: the shape of the review, and where you are in
 *  it. Doubles as progress, which a long narrative otherwise has none of. */
function renderToc(): HTMLElement | string {
  const chapters = state.bundle?.chapters ?? [];
  if (!chapters.length) return "";
  const concerns = state.chapterStates.filter((c) => c.mark === "concern").length;

  return h(
    "nav",
    { class: "toc" },
    tocHead(),
    h("div", { class: "toc-list", "data-scroll": scrollKey("toc-list") }, ...tocRows(), ...alongsideRows()),
    concerns ? h("div", { class: "toc-concerns", text: `${concerns} flagged` }) : "",
    askFoot(),
  );
}

/** How far into the chapters, and what is open. */
function tocHead(): HTMLElement {
  const chapters = state.bundle?.chapters ?? [];
  const read = state.chapterStates.filter((c) => c.mark === "ok").length;
  return h(
      "div",
      { class: "toc-head" },
      h("span", { class: "toc-progress", text: `${read} of ${chapters.length} read` }),
      openCount() ? h("button", { class: "toc-open-count", text: `${openCount()} open`, title: `${openCount()} thread${openCount() === 1 ? "" : "s"} you have not resolved. Opens the first.`, onClick: openFirstOpenThread }) : "",
      h("span", { class: "toc-keys", text: "[ ]" , title: "Step between chapters" }),
  );
}

function tocRows(): (HTMLElement | string)[] {
  const chapters = state.bundle?.chapters ?? [];
  return [
      ...chapters.flatMap((ch, i) => {
        const st = state.chapterStates[i];
        const runs = runsOf(ch.hunks, state.files);
        const active = state.activeChapter === i && state.view2 === "narrative";
        const row = h(
          "button",
          {
            class: `toc-row${active ? " active" : ""}${st?.mark ? ` mark-${st.mark}` : ""}`,
            "data-about": `chapter:${ch.title}`,
            // The chapter already open: back to its top.
            onClick: () => (active ? jumpWithin(".chapter-head") : jumpToChapter(i)),
          },
          // The number never goes away. It is how you navigate, and
          // losing it the moment a chapter is dealt with is exactly
          // backwards — the mark rides alongside instead.
          h("span", { class: "toc-n", text: String(i + 1) }),
          h(
            "span",
            { class: "toc-body" },
            h("span", { class: "toc-label", text: ch.title }),
            h(
              "span",
              { class: "toc-meta" },
              h("span", { text: countRefs(ch.hunks) }),
              h("span", { class: "file-stat added", text: `+${runs.reduce((n, r) => n + r.added, 0)}` }),
              h("span", { class: "file-stat removed", text: `−${runs.reduce((n, r) => n + r.removed, 0)}` }),
              st?.unanswered ? h("span", { class: "toc-open", text: `${st.unanswered} unanswered`, title: "Notes on this chapter with no reply yet" }) : "",
              st?.caution ? h("span", { class: "toc-flag caution", text: `${flagGlyph("caution")}${st.caution}` }) : "",
              st?.attention ? h("span", { class: "toc-flag attention", text: `${flagGlyph("attention")}${st.attention}` }) : "",
            ),
          ),
          st?.mark ? h("span", { class: `toc-mark ${st.mark}`, text: st.mark === "ok" ? "✓" : "!" }) : "",
        );
        // Only the chapter being read opens out: every chapter's files and
        // hunks at once would bury the chapters, which are the way through.
        return [row, active ? renderOutline(runs, true) : ""];
      }),
      ...extraPages().flatMap(({ kind, refs }, k) => {
        const page = chapters.length + k;
        const active = state.activeChapter === page && state.view2 === "narrative";
        return [
          h(
            "button",
            {
              class: `toc-row ${kind}${active ? " active" : ""}`,
              onClick: () => (active ? jumpWithin(".chapter-head") : jumpToChapter(page)),
            },
            h("span", { class: `toc-n${kind === "unbundled" ? " warn" : ""}`, text: kind === "unbundled" ? "!" : "–" }),
            h(
              "span",
              { class: "toc-body" },
              h("span", { class: "toc-label", text: kind === "unbundled" ? "Not in any chapter" : "Generated files" }),
              h("span", { class: "toc-meta" }, h("span", { text: countRefs(refs) })),
            ),
          ),
          active ? renderOutline(runsOf(refs, state.files), true) : "",
        ];
      }),
  ];
}

/** Under the list: what can be asked for about the change as a whole. */
function askFoot(): HTMLElement | "" {
  if (!canAsk()) return "";
  return h(
    "div",
    { class: "toc-foot" },
    askButton(wholeSubject, "Ask Claude to explain this change, show it working, or try something out"),
    canAskSplit() ? h("button", { class: "btn ghost small ask-split", text: "Ask for a split…", title: "Ask Claude how to break this into smaller changes", onClick: openSplit }) : "",
  );
}

/** Keep Tab inside a dialog: from its last control to its first, and
 *  back, and into it from anywhere, such as after a click on its text. */
function trapTab(e: KeyboardEvent, box: HTMLElement): void {
  const all = [...box.querySelectorAll<HTMLElement>("button:not([disabled]), [href], textarea, input, [tabindex]:not([tabindex='-1'])")];
  if (!all.length) return;
  const first = all[0], last = all[all.length - 1];
  if (e.shiftKey && (document.activeElement === first || !box.contains(document.activeElement))) { e.preventDefault(); last.focus(); }
  else if (!e.shiftKey && (document.activeElement === last || !box.contains(document.activeElement))) { e.preventDefault(); first.focus(); }
}

/** The draft of what goes with the request: one per review. */
const splitKey = () => `split|${state.activeReview ?? ""}`;
/** Only where an agent will answer: a verdict ends the review and its
 *  watch, and the tour's sample never had one. The verdict may have been
 *  given before this review was last opened, or on the phone; the inbox
 *  knows of those, and drops one that a revision has reopened. */
function canAsk(): boolean {
  const at = state.activeReview;
  const r = state.reviews.find((x) => x.path === at);
  return !!at && state.session && !isSample(at) && !state.decided && !r?.decided;
}
/** A group is split already; ask on the part that's still too big. */
const canAskSplit = (): boolean => canAsk() && !state.reviews.find((x) => x.path === state.activeReview)?.group;
const splitOpen = () => state.splitAsk != null && state.splitAsk === state.activeReview && canAskSplit();

function openSplit(): void {
  state.splitAsk = state.activeReview;
  drafts.focus(splitKey());
  render();
}

function closeSplit(): void {
  state.splitAsk = null;
  render();
  document.querySelector<HTMLElement>(".ask-split")?.focus();
}

async function sendSplit(): Promise<void> {
  // Closed at once: with no note to take, a second click would otherwise
  // send the whole request again.
  if (!splitOpen()) return;
  const key = splitKey();
  const taken = drafts.take(key);
  state.splitAsk = null;
  render();
  try {
    state.events = visibleEvents(await postNote(splitRequest(taken), null, null, null, null, null, []));
    await refreshChapterStates();
  } catch (e) {
    drafts.putBack(key, taken);
    state.error = String(e);
  }
  render();
}

/** What the request is about: in a group, the part on screen, whatever
 *  the message box's "For" says. */
function splitSubject(): string {
  return openGroup() ? `${currentReviewTitle()} (this part only)` : currentReviewTitle();
}

/** Asking the agent to split the change. Threshold only sends a message:
 *  the plan, the branches and the code between them are the agent's. */
function renderSplitDialog(): HTMLElement | "" {
  if (!splitOpen()) return "";
  return h(
    "div",
    { class: "modal-backdrop", onClick: (e) => { if (e.target === e.currentTarget) closeSplit(); } },
    h(
      "div",
      { class: "modal split-dialog", role: "dialog", "aria-modal": "true", "aria-label": "Ask for a split" },
      h("div", { class: "modal-head" }, h("div", { class: "modal-anchor" }, h("div", { class: "split-heading", text: "Ask for a split" }), h("div", { class: "modal-line", text: splitSubject() }))),
      h(
        "div",
        { class: "modal-thread split-main" },
        h("p", { text: "Claude suggests how to break this into smaller changes, and makes them once you agree." }),
        composer(splitKey(), "What are you after? For example: the refactor first, then the feature. (Optional)", 3, () => void sendSplit(), closeSplit, false),
        h("p", { class: "muted ask-alive", text: `${ALIVE_ONLY} ${BRING_BACK}` }),
      ),
      h(
        "div",
        { class: "modal-foot split-foot" },
        h("button", { class: "btn ghost", text: "Cancel", onClick: closeSplit }),
        h("button", { class: "btn split-send", text: "Ask Claude", onClick: () => void sendSplit() }),
      ),
    ),
  );
}

// ---- Alongside the change --------------------------------------------
//
// What Claude made to go with the change and not as part of it. Listed
// under the chapters, read on a page of its own, talked about and marked
// like a chapter. The verdict is never about it.

/** Everything Claude has made for this review. One pass over the log per
 *  set of events: a render asks many times. */
let itemsMemo: { of: SessionEvent[]; items: Item[] } | null = null;
function items(): Item[] {
  if (itemsMemo?.of !== state.events) itemsMemo = { of: state.events, items: itemsOf([...state.history, ...state.events].sort((a, b) => a.seq - b.seq)) };
  return itemsMemo.items;
}

const madeAs = (seq: number): Item | null => itemOf(items(), seq);
const openItem = (): Item | null => items().find((i) => i.id === state.item.id) ?? null;
/** The file on screen: the one picked, or the one it opens on. */
const openItemFile = (i: Item): string => i.files.find((f) => f.name === state.item.file)?.name ?? i.files[0].name;
/** Whether the column beside the page is the chapters: they stay there
 *  while something Claude made is being read. */
const onNarrative = (): boolean => state.view2 === "narrative" || (state.view2 === "item" && !!state.bundle);

const itemReadKey = (i: Item) => `item:${i.id}`;
const itemIsNew = (i: Item): boolean => !!state.activeReview && (state.place.read[state.activeReview]?.[itemReadKey(i)] ?? 0) < i.latest.seq;

function openItemPage(id: number, file = ""): void {
  if (state.view2 === "item" && state.item.id === id && state.item.file === file) return;
  pushNav();
  state.item = { id, file };
  state.view2 = "item";
  state.composingSpot = null;
  render();
  rememberPlace();
}

/** Seeing the newest version is what makes it not new. */
function markItemRead(i: Item): void {
  const key = state.activeReview;
  if (!key || !itemIsNew(i)) return;
  (state.place.read[key] ??= {})[itemReadKey(i)] = i.latest.seq;
  void savePlace(state.place);
}

const itemKindLine = (i: Item): string => [i.label, formLabel(i.files)].filter(Boolean).join(" · ");

/** The section under the chapters or the files: what has been made, and
 *  what has been asked for. */
function alongsideRows(): HTMLElement[] {
  const waiting = canAsk() ? pendingAsks(state.events) : [];
  if (!items().length && !waiting.length) return [];
  const open = state.view2 === "item" ? openItem() : null;
  return [
    h("div", { class: "alongside-head", title: "Made by Claude to go with the change. Not part of it, and not what you approve." }, "Alongside it"),
    ...items().flatMap((i) => {
      const active = i === open;
      const talk = notesOn(state.events, i).filter((n) => settledBy(n.seq) !== "human").length;
      const row = h(
        "button",
        {
          class: `toc-row item-row${active ? " active" : ""}${i.mark ? ` mark-${i.mark}` : ""}`,
          "data-about": `item:${i.id}`,
          onClick: () => openItemPage(i.id),
        },
        h(
          "span",
          { class: "toc-body" },
          h("span", { class: "toc-label", text: i.title }),
          h(
            "span",
            { class: "toc-meta" },
            h("span", { text: itemKindLine(i) }),
            itemIsNew(i) ? h("span", { class: "item-new", text: i.versions.length > 1 ? "new version" : "new" }) : "",
            talk ? h("span", { class: "toc-open", text: `${talk} open` }) : "",
          ),
          i.stale ? h("span", { class: "item-stale", text: "Made before the latest revision" }) : "",
        ),
        i.mark ? h("span", { class: `toc-mark ${i.mark}`, text: i.mark === "ok" ? "✓" : "!" }) : "",
      );
      if (!active || i.files.length < 2) return [row];
      const at = openItemFile(i);
      return [
        row,
        h(
          "div",
          { class: "item-files" },
          ...i.files.map((f) =>
            h("button", { class: `item-file${f.name === at ? " on" : ""}`, "aria-current": f.name === at ? "page" : undefined, "data-about": `item:${i.id}|${f.name}`, title: f.name, text: f.name, onClick: () => openItemPage(i.id, f.name) }),
          ),
        ),
      ];
    }),
    ...waiting.map((e) => {
      const t = threadOf(rootOf(e));
      const last = t[t.length - 1];
      return h(
        "button",
        { class: "toc-row item-row waiting", title: "Open the conversation where you asked", onClick: () => openChatThread(rootOf(e)) },
        h(
          "span",
          { class: "toc-body" },
          h("span", { class: "toc-label", text: `${e.ask}: ${askedAbout(e)}` }),
          h("span", { class: "toc-meta" }, h("span", { text: last.from === "agent" ? "Claude replied" : pendingShort(pendingText(state.events, e, Date.now(), openPresence())) })),
        ),
      );
    }),
  ];
}

/** What a request was about, from where it was written. */
function askedAbout(e: SessionEvent): string {
  const root = state.events.find((x) => x.seq === rootOf(e)) ?? e;
  return anchorKind(root) === "global" ? (e === root ? "the whole change" : "a message") : anchorLabel(root);
}

/** One thing Claude made, where it bears on something else: at the top of
 *  its chapter, or in the thread that asked for it. */
function itemCard(i: Item | null): HTMLElement {
  if (!i) return h("div", { class: "item-card gone muted", text: "Something Claude made, which can't be shown." });
  return h(
    "button",
    { class: "item-card", "data-about": `item:${i.id}`, onClick: () => openItemPage(i.id) },
    h("span", { class: "item-card-title", text: i.title }),
    h("span", { class: "item-card-kind", text: itemKindLine(i) }),
    itemIsNew(i) ? h("span", { class: "item-new", text: i.versions.length > 1 ? "new version" : "new" }) : "",
    i.stale ? h("span", { class: "item-stale", text: "made before the latest revision" }) : "",
  );
}

const itemCards = (list: Item[]): HTMLElement | "" => (list.length ? h("div", { class: "item-cards" }, ...list.map((i) => itemCard(i))) : "");

/** Each item file's content once loaded, by review, seq and name. */
const itemFiles = new Map<string, ItemContent | "loading" | { error: string }>();
function itemData(seq: number, name: string): ItemContent | "loading" | { error: string } {
  const key = itemFileKey(seq, name);
  const have = itemFiles.get(key);
  if (have !== undefined) return have;
  itemFiles.set(key, "loading");
  itemContent(seq, name)
    .then((c) => itemFiles.set(key, c), (e) => itemFiles.set(key, { error: String(e) }))
    .finally(() => {
      render();
      // Going to a line or a moment had to wait for the file.
      const to = landOn;
      if (!to || to.key !== key) return;
      landOn = null;
      const i = openItem();
      if (state.view2 === "item" && i?.latest.seq === seq && openItemFile(i) === name) jumpToSpot(to.note);
    });
  return "loading";
}
/** The note whose place is to be shown once its file is in. */
let landOn: { key: string; note: SessionEvent } | null = null;
const itemFileKey = (seq: number, name: string) => `${state.activeReview ?? ""}|${seq}|${name}`;

/** What is worked out from a file's text, kept: a render asks again each
 *  time, and these files can be long. */
const derived = new Map<string, unknown>();
function kept<T>(key: string, make: () => T): T {
  if (!derived.has(key)) {
    if (derived.size > 100) derived.clear();
    derived.set(key, make());
  }
  return derived.get(key) as T;
}

/** A file's lines, without the empty one after its last line break. */
const linesOf = (seq: number, name: string, text: string): string[] => kept(`lines|${itemFileKey(seq, name)}`, () => text.replace(/\r\n/g, "\n").replace(/\n$/, "").split("\n"));

function renderItemPage(i: Item): HTMLElement {
  const name = openItemFile(i);
  const seq = i.latest.seq;
  const data = itemData(seq, name);
  const notes = notesOn(state.events, i);
  // The notes drawn on their line, and those whose line is still there.
  const shown = new Set<number>();
  const placed = new Set<number>();
  const body = renderItemFile(i, name, data, notes.filter((n) => n.on!.file === name), shown, placed);
  markItemRead(i);

  // Under the file: what was said about the whole thing, about this file
  // without a line to sit on, and where it was asked for.
  const asked = i.versions.map((v) => (v.in_reply_to != null ? rootOf(v) : null)).filter((s): s is number => s != null);
  const below = [
    ...state.events.filter((e) => asked.includes(e.seq) && e.kind === "note" && !notes.includes(e)),
    ...notes.filter((n) => !shown.has(n.seq) && (!n.on!.file || n.on!.file === name || !i.files.some((f) => f.name === n.on!.file))),
  ];
  // A box for a line that isn't on screen (the file is shown rendered, or
  // a new version came without that line) goes under the file, not away.
  const c = composingOn(i);
  const atWhole = !!c && !body.querySelector(".composer-row");
  const about = (): Subject => itemSubject(i, i.files.length > 1 ? name : null);
  return h(
    "div",
    { class: `diff-view item-page${body.matches(".item-framed") ? " framed" : ""}`, "data-scroll": readingKey({ view2: "item", chapter: 0, file: 0, item: state.item }) },
    h(
      "div",
      { class: "item-band" },
      h("span", { text: "Made by Claude. Not part of the change." }),
      i.madeFor ? h("span", { class: "item-for", text: `Made for ${i.madeFor.slice(0, 9)}` }) : "",
      h("button", { class: "btn ghost small", text: state.itemFull ? "Back to the review" : "Fill the window", title: state.itemFull && !body.matches(".item-framed") ? "Esc" : undefined, onClick: () => { state.itemFull = !state.itemFull; render(); } }),
    ),
    i.stale
      ? h(
          "div",
          { class: "item-old" },
          h("span", { text: "The code has been revised since this was made." }),
          canAsk() ? h("button", { class: "btn small", text: "Ask for a new one", onClick: () => openAsk("again", itemSubject(i, null), seq) }) : "",
        )
      : "",
    h("div", { class: "item-head" }, h("h1", { text: i.title }), h("div", { class: "item-kind", text: itemKindLine(i) })),
    h(
      "div",
      { class: "file-band item-bar" },
      h("span", { class: "item-name", text: name }),
      (formOf(name) === "doc" || pageUrl(data)) && typeof data === "object" && "kind" in data && data.kind === "text"
        ? h(
            "div",
            { class: "toggle-group md-toggle" },
            ...(["Rendered", "Source"] as const).map((w) => {
              const key = itemFileKey(seq, name);
              const on = state.itemSource.has(key) === (w === "Source");
              return h("button", { class: `toggle-btn${on ? " active" : ""}`, text: w, onClick: () => { if (w === "Source") state.itemSource.add(key); else state.itemSource.delete(key); render(); } });
            }),
          )
        : "",
      h("button", { class: "btn ghost small item-finder", text: "Show in Finder", title: i.files.length > 1 ? "Opens a copy of the whole folder" : "Opens a copy of the file", onClick: () => void revealItem(seq, name).catch((e) => { state.error = String(e); render(); }) }),
    ),
    h("div", { class: "item-body", "data-about": i.files.length > 1 ? `item:${i.id}|${name}` : `item:${i.id}` }, body),
    h(
      "div",
      { class: "chapter-foot", "data-scroll": body.matches(".item-framed") ? scrollKey(`item-foot:${itemFileKey(seq, name)}`) : undefined },
      ...below.map((n) => renderInlineNote(n, n.on?.line != null && typeof data === "object" && !placed.has(n.seq))),
      atWhole
        ? h("div", { class: "chapter-composer" }, spotComposer(c!, true))
        : h(
            "div",
            { class: "chapter-actions" },
            h("button", { class: `btn small${i.mark === "ok" ? " marked" : ""}`, text: i.mark === "ok" ? "✓ Looks right" : "Looks right", title: "Mark this read. Progress only: it does not approve the change.", onClick: () => void markOpenItem(i, i.mark === "ok" ? "clear" : "ok") }),
            h("button", { class: `btn small${i.mark === "concern" ? " flagged" : ""}`, text: i.mark === "concern" ? "! Flagged" : "Flag a concern", onClick: () => void markOpenItem(i, i.mark === "concern" ? "clear" : "concern") }),
            h("button", { class: "btn small ghost", text: "Comment", onClick: () => composeSpot({ item: seq, file: i.files.length > 1 ? name : null }) }),
            askButton(about),
          ),
    ),
  );
}

async function markOpenItem(i: Item, mark: Mark): Promise<void> {
  try {
    state.events = visibleEvents(await markItem(i.latest.seq, mark));
  } catch (e) {
    state.error = String(e);
  }
  render();
}

const spotKey = (c: Spot) => `spot:${state.activeReview ?? ""}|${c.item}|${c.file ?? ""}|${c.line ?? ""}|${c.at ?? ""}`;
function composeSpot(c: Spot): void {
  state.composingSpot = c;
  drafts.focus(spotKey(c));
  render();
  // Under a page, the notes scroll by themselves and may be anywhere.
  document.querySelector(".item-page.framed .chapter-composer")?.scrollIntoView({ block: "nearest" });
}

/** The comment being written, if it is about this item. */
function composingOn(i: Item): Spot | null {
  const c = state.composingSpot;
  return c && itemOf(items(), c.item) === i ? c : null;
}

function spotComposer(c: Spot, atFoot = false): HTMLElement {
  const key = spotKey(c);
  const cancel = () => { state.composingSpot = null; render(); };
  const where = c.at != null ? ` at ${clock(c.at)}` : "";
  return h(
    "div",
    {},
    (atFoot || c.line == null) && c.content ? h("div", { class: "note-stale" }, h("span", { text: `About: ${c.content}` })) : "",
    composer(key, `Comment${where}. Enter to send, Esc to cancel.`, 2, () => {
      state.composingSpot = null;
      void send(key, { on: c });
    }, cancel),
  );
}

/** A file of an item, by what it turned out to hold. Notes drawn on a
 *  line of it are added to `shown`, and all whose line is there to
 *  `placed`. */
function renderItemFile(i: Item, name: string, data: ItemContent | "loading" | { error: string }, notes: SessionEvent[], shown: Set<number>, placed: Set<number>): HTMLElement {
  if (data === "loading") return h("div", { class: "commit-note muted", text: "Loading…" });
  if ("error" in data) return h("div", { class: "commit-note error-text", text: data.error });
  const seq = i.latest.seq;
  if (data.kind === "other") return h("div", { class: "commit-note muted", text: "Threshold can't show this kind of file. Show in Finder opens it." });
  if (data.kind === "media") {
    if (!data.url.startsWith("data:video/")) return h("div", { class: "item-media" }, h("img", { src: data.url, alt: name }));
    const key = `item|${state.activeReview ?? ""}|${seq}|${name}`;
    const video = itemVideo(key, data.url);
    const at = h("button", { class: "btn small item-at", text: `Comment at ${clock(video.currentTime)}`, onClick: () => { video.pause(); composeSpot({ item: seq, file: name, at: Math.floor(video.currentTime * 10) / 10 }); } });
    // Kept to the moment on screen without a render.
    video.ontimeupdate = () => { at.textContent = `Comment at ${clock(video.currentTime)}`; };
    const moments = notes.filter((n) => n.on!.at != null).sort((a, b) => a.on!.at! - b.on!.at!);
    return h(
      "div",
      { class: "item-media" },
      video,
      h("div", { class: "item-moments" }, at, ...moments.map((n) => h("button", { class: "anchor-chip", text: `${clock(n.on!.at!)} ${saysText(n)}`, title: "Go to this moment", onClick: () => { video.currentTime = n.on!.at!; } }))),
    );
  }
  const form = formOf(name);
  const lines = linesOf(seq, name, data.text);
  const onLine = new Map<number, SessionEvent[]>();
  for (const n of notes) {
    const l = lineOf(n.on!, seq, lines);
    if (l == null || l > lines.length) continue;
    onLine.set(l, [...(onLine.get(l) ?? []), n]);
    placed.add(n.seq);
  }
  if (form === "doc" && !state.itemSource.has(itemFileKey(seq, name))) return renderItemDoc(i, name, data.text, [...onLine.keys()]);

  const page = pageUrl(data);
  if (page && !state.itemSource.has(itemFileKey(seq, name))) {
    return h(
      "div",
      { class: "item-framed" },
      kept(`script|${itemFileKey(seq, name)}`, () => hasScript(data.text)) ? scriptNote(seq, name) : "",
      h("div", { class: "item-frame", "data-src": page, "data-file": name, "data-plays": kept(`plays|${itemFileKey(seq, name)}`, () => /<(video|audio)\b/i.test(data.text)) ? "1" : undefined, "data-title": `${i.title}, ${name}` }),
    );
  }

  const c = composingOn(i);
  const composeAt = c && c.file === name ? lineOf(c, seq, lines) : null;
  const after = (l: number): HTMLElement[] => {
    const here = onLine.get(l) ?? [];
    for (const n of here) shown.add(n.seq);
    return [...here.map((n) => renderInlineNote(n)), ...(c && composeAt === l ? [h("div", { class: "composer-row" }, spotComposer(c))] : [])];
  };
  const compose = (line: number, content: string) => () => composeSpot({ item: seq, file: name, line, content });
  if (form === "table") {
    const [head, ...rows] = kept(`table|${itemFileKey(seq, name)}`, () => parseTable(data.text, /\.tsv$/i.test(name) ? "\t" : ","));
    if (!head) return h("div", { class: "commit-note muted", text: "This file is empty." });
    const wide = Math.max(head.cells.length, ...rows.slice(0, CODE_LINES).map((x) => x.cells.length));
    return h(
      "div",
      { class: "item-table" },
      h(
        "table",
        {},
        h("thead", {}, h("tr", {}, ...head.cells.map((x) => h("th", { text: x })))),
        h(
          "tbody",
          {},
          ...rows.slice(0, CODE_LINES).flatMap((x) => {
            const said = after(x.line);
            return [
              h("tr", { class: "annotatable", "data-item-line": String(x.line), title: "Comment on this row", onClick: compose(x.line, lines[x.line - 1] ?? "") }, ...x.cells.map((v) => h("td", { class: /^-?[\d,.]+%?$/.test(v.trim()) ? "num" : "", text: v }))),
              ...(said.length ? [h("tr", { class: "said" }, h("td", { colspan: String(wide) }, ...said))] : []),
            ];
          }),
        ),
      ),
      ...after(head.line),
      rows.length > CODE_LINES ? h("div", { class: "commit-note muted", text: `The other ${rows.length - CODE_LINES} rows aren't drawn.` }) : "",
    );
  }
  return h(
    "div",
    { class: "item-code" },
    ...lines.slice(0, CODE_LINES).flatMap((l, at) => {
      const n = at + 1;
      return [
        h(
          "div",
          { class: `diff-line diff-context annotatable${composeAt === n ? " composing" : ""}`, "data-item-line": String(n), title: "Comment on this line", onClick: compose(n, l) },
          h("span", { class: "diff-gutter" }, h("span", { class: "gutter-n", text: String(n) })),
          h("span", { class: "diff-text", text: ` ${l}` }),
        ),
        ...after(n),
      ];
    }),
    lines.length > CODE_LINES ? h("div", { class: "commit-note muted", text: `The rest of this file (${lines.length - CODE_LINES} lines) isn't drawn.` }) : "",
  );
}

/** A Markdown file of an item, with the pictures and the links to its
 *  other files working. */
function renderItemDoc(i: Item, name: string, text: string, noted: number[]): HTMLElement {
  const tpl = document.createElement("template");
  // markdown-it with HTML disabled: every tag here is one it wrote.
  tpl.innerHTML = kept(`doc|${noted.join()}|${itemFileKey(i.latest.seq, name)}`, () => renderMarkdown(text, { changed: new Set(), removedBefore: new Map() }, noted));
  const fileAt = (src: string): string | null => {
    try {
      const at = resolveRepoPath(name, src);
      return at && i.files.some((f) => f.name === at) ? at : null;
    } catch {
      return null;
    }
  };
  for (const a of tpl.content.querySelectorAll("a")) {
    const href = a.getAttribute("href") ?? "";
    const at = /^([a-z][a-z0-9+.-]*:|\/\/|#)/i.test(href) ? null : fileAt(href);
    if (at) a.replaceWith(h("button", { class: "linkish", title: at, onClick: () => openItemPage(i.id, at) }, ...a.childNodes));
  }
  dressLinks(tpl.content);
  for (const span of tpl.content.querySelectorAll<HTMLElement>("[data-local-src]")) {
    const at = fileAt(span.dataset.localSrc!);
    const got = at ? itemData(i.latest.seq, at) : null;
    if (got && typeof got === "object" && "kind" in got && got.kind === "media") {
      const video = got.url.startsWith("data:video/");
      span.replaceWith(video ? itemVideo(`item|${state.activeReview ?? ""}|${i.latest.seq}|${at}|in ${name}`, got.url) : h("img", { class: "md-img", src: got.url, alt: span.textContent ?? "", title: at! }));
    }
  }
  for (const el of tpl.content.querySelectorAll<HTMLElement>("[data-note-line]")) {
    (el.querySelector(":scope > .md-note-host") ?? el).prepend(h("button", { class: "md-note-btn", title: "Show the note on its line of the source", text: "Note ›", onClick: () => showItemLine(i, name, Number(el.dataset.noteLine)) }));
  }
  return h("div", { class: "md-doc" }, ...tpl.content.childNodes);
}

/** A video with its controls, kept across renders so it doesn't start
 *  over. */
function itemVideo(key: string, src: string): HTMLVideoElement {
  const have = videoNodes.get(key);
  if (have && have.dataset.src === src) return have;
  const v = h("video", { src, preload: "metadata", playsinline: true, controls: true, "data-src": src });
  v.muted = true;
  videoNodes.set(key, v);
  return v;
}

/** Whether pages that run scripts can be run here, and are to be. */
let lab: LabSetting = { available: false, on: false };
async function loadLabSetting(): Promise<void> {
  lab = await labSetting().catch(() => ({ available: false, on: false }));
}

/** Over a page whose scripts don't run in the frame: how to run them. */
function scriptNote(seq: number, name: string): HTMLElement {
  if (!lab.on) {
    // Where Threshold can run it, that's the way: a browser keeps the page
    // off nothing.
    const how = lab.available
      ? "To run them in a window of their own, with no internet, turn on Run pages' scripts in Threshold ▸ Settings…."
      : "To run them, use Show in Finder and open it in a browser, where nothing keeps it off the internet.";
    return h("div", { class: "commit-note muted", text: `This page has scripts, which don't run here. ${how}` });
  }
  return h(
    "div",
    { class: "commit-note muted item-runs" },
    h("button", {
      class: "btn small",
      text: "Run it",
      title: "Opens the page in a window of its own, with its scripts running",
      onClick: () => void runPage(seq, name).catch((e) => { state.error = String(e); render(); }),
    }),
    h("span", { text: " This page has scripts, which don't run here. Run it opens it in a window of its own, with no internet and no way into Threshold. It isn't part of the change." }),
  );
}

/** Where a web page's frame loads it from, for a file that is one. */
const pageUrl = (data: ItemContent | "loading" | { error: string }): string | null =>
  typeof data === "object" && "kind" in data && data.kind === "text" ? data.page ?? null : null;

/** The frames web pages are drawn in, by address. They stay in the
 *  document outside what render() rebuilds, since a frame that is moved
 *  loads again, and the one in use is laid over the space the page left
 *  for it. The rest wait unseen, so going back finds each as it was.
 *  Nothing is ever sent to one or read from it. */
const frames = new Map<string, HTMLIFrameElement>();
let framesOf: string | null = null;
/** The part of a page to land on, when a link named one. */
let framePart: { item: number; file: string; part: string } | null = null;
const frameSpace = new ResizeObserver(() => placeFrame());
const dropFrame = (src: string): void => { frames.get(src)?.remove(); frames.delete(src); };
const frameHasFocus = (): boolean => !!document.activeElement?.matches(".page-frame");
function placeFrame(): void {
  if (framesOf !== state.activeReview) {
    for (const src of [...frames.keys()]) dropFrame(src);
    framesOf = state.activeReview;
  }
  const space = document.querySelector<HTMLElement>(".item-frame");
  const src = space?.dataset.src;
  for (const [at, f] of [...frames]) {
    if (at === src) continue;
    // One that plays something would be heard from where it can't be seen.
    if (f.dataset.plays) dropFrame(at);
    else f.style.visibility = "hidden";
  }
  if (!space || !src) return;
  let frame = frames.get(src);
  if (!frame) {
    const part = framePart?.item === state.item.id && framePart.file === space.dataset.file ? framePart.part : "";
    framePart = null;
    // Empty: no script, no forms, no new windows, no origin.
    frame = h("iframe", { class: "page-frame", sandbox: "", referrerpolicy: "no-referrer", src: src + part, "data-plays": space.dataset.plays }) as HTMLIFrameElement;
    document.body.append(frame);
    frames.set(src, frame);
  }
  const box = space.getBoundingClientRect();
  frame.title = space.dataset.title ?? "";
  Object.assign(frame.style, { visibility: "visible", left: `${box.left}px`, top: `${box.top}px`, width: `${box.width}px`, height: `${box.height}px` });
}

/** Open the file a link in the page points at. */
function followPageLink(to: { base: string; name: string; part: string | null }): void {
  const i = state.view2 === "item" ? itemOf(items(), state.item.id) : undefined;
  const from = document.querySelector<HTMLElement>(".item-frame")?.dataset.src;
  if (!i || !from?.startsWith(to.base)) return;
  if (!i.files.some((f) => f.name === to.name)) {
    state.error = `That link goes to ${to.name || "a folder"}, which isn't among this page's files.`;
    return render();
  }
  framePart = to.part ? { item: i.id, file: to.name, part: `#${to.part}` } : null;
  // A link starts its page afresh, as one does anywhere.
  for (const src of [...frames.keys()]) {
    if (src.startsWith(to.base) && src !== from && decodeURIComponent(src.slice(to.base.length).split("?")[0]) === to.name) dropFrame(src);
  }
  if (openItemFile(i) === to.name) { dropFrame(from); render(); }
  else openItemPage(i.id, to.name);
}

/** Bring a line of an item's file into view. */
function showItemLine(i: Item, file: string, line: number): void {
  if (formOf(file) === "doc" || formOf(file) === "page") state.itemSource.add(itemFileKey(i.latest.seq, file));
  if (state.view2 === "item" && state.item.id === i.id && openItemFile(i) === file) render();
  else openItemPage(i.id, file);
  const el = document.querySelector<HTMLElement>(`[data-item-line="${line}"]`);
  if (!el) return;
  el.scrollIntoView({ block: "center" });
  const pane = el.closest<HTMLElement>("[data-scroll]");
  if (pane) scroll.record(pane);
  el.classList.add("just-jumped");
  setTimeout(() => el.classList.remove("just-jumped"), 1600);
}

/** To where in an item a thread is about. */
function jumpToSpot(note: SessionEvent): void {
  const on = note.on!;
  const i = itemOf(items(), on.item);
  if (!i) return;
  const file = on.file && i.files.some((f) => f.name === on.file) ? on.file : "";
  if (!file) return openItemPage(i.id);
  const data = itemData(i.latest.seq, file);
  const lines = typeof data === "object" && "kind" in data && data.kind === "text" ? linesOf(i.latest.seq, file, data.text) : [];
  if (data === "loading") landOn = { key: itemFileKey(i.latest.seq, file), note };
  const line = lineOf(on, i.latest.seq, lines);
  if (line != null) showItemLine(i, file, line);
  else openItemPage(i.id, file);
  const video = on.at != null ? videoNodes.get(`item|${state.activeReview ?? ""}|${i.latest.seq}|${file}`) : null;
  if (video) video.currentTime = on.at!;
}

// ---- Asking for something to be made ---------------------------------

const wholeSubject = (): Subject => {
  const g = openGroup();
  if (g && onGroupPage(g)) {
    const n = trail(g).at(-1)!;
    return { name: `“${n.title}”`, chapter: n === g.root ? null : n.title };
  }
  return { name: g ? `“${currentReviewTitle()}” (this part)` : "the whole change" };
};
const itemSubject = (i: Item, file: string | null, more: Partial<Spot> = {}): Subject => ({
  name: `“${i.title}”${file ? ` › ${spotLabel({ item: 0, file, ...more })}` : ""}`,
  on: { item: i.latest.seq, file, ...more },
});

/** What is under the pointer, for the menu: the most particular thing,
 *  down to the page. With it, how to comment there, where one can. */
function subjectAt(t: HTMLElement): { about: Subject; comment: (() => void) | null; aside?: MenuAside } {
  const line = t.closest<HTMLElement>(".main-col [data-line]");
  if (line?.dataset.line) {
    const cut = line.dataset.line.lastIndexOf("#");
    const file = line.dataset.line.slice(0, cut);
    const n = Number(line.dataset.line.slice(cut + 1));
    const content = (line.querySelector(".diff-text")?.textContent ?? "").slice(1);
    return { about: { name: `${file}:${n}`, file, line: n, content }, comment: () => line.click() };
  }
  // A block of a Markdown file shown rendered: the line it was written
  // on, as the same file shown as a diff would give.
  const block = t.closest<HTMLElement>(".main-col .md-doc[data-path] [data-src]");
  const mdPath = block?.closest<HTMLElement>(".md-doc")?.dataset.path;
  if (block && mdPath) {
    const at = Number(block.dataset.at ?? 0);
    if (at) {
      const text = state.fileText.get(contextKey(mdPath));
      const content = Array.isArray(text) ? text[at - 1] ?? "" : "";
      // A comment needs a review to go into, as on a line of the diff.
      return { about: { name: `${mdPath}:${at}`, file: mdPath, line: at, content }, comment: state.session ? () => commentInDiff(mdPath, at) : null };
    }
  }
  const row = t.closest<HTMLElement>("[data-item-line]");
  const open = state.view2 === "item" ? openItem() : null;
  if (row && open) {
    const file = openItemFile(open);
    const n = Number(row.dataset.itemLine);
    const data = itemData(open.latest.seq, file);
    const content = typeof data === "object" && "kind" in data && data.kind === "text" ? linesOf(open.latest.seq, file, data.text)[n - 1] ?? "" : "";
    return { about: itemSubject(open, file, { line: n, content }), comment: () => composeSpot({ item: open.latest.seq, file, line: n, content }) };
  }
  const said = t.closest<HTMLElement>("[data-root], [data-thread]");
  const root = Number(said?.dataset.root ?? said?.dataset.thread ?? 0);
  const thread = root ? threadOf(root) : [];
  if (thread.length && thread[0].kind !== "question") {
    const words = saysText(thread[0]);
    const r = thread[0];
    return {
      about: { name: `the conversation “${words.length > 60 ? `${words.slice(0, 60).trimEnd()}…` : words}”`, parent: thread[thread.length - 1].seq, file: r.file, line: r.line, content: r.line_content, chapter: r.chapter, on: r.on },
      comment: null,
    };
  }
  const about = t.closest<HTMLElement>("[data-about]")?.dataset.about ?? "";
  const rest = about.slice(about.indexOf(":") + 1);
  const chapter = (title: string) => ({
    about: { name: `“${title}”`, chapter: title },
    comment: () => {
      const i = state.bundle?.chapters.findIndex((c) => c.title === title) ?? -1;
      if (i < 0) return;
      jumpToChapter(i);
      state.composingChapter = title;
      drafts.focus(`chapter:${title}`);
      render();
    },
  });
  if (about.startsWith("chapter:")) return chapter(rest);
  if (about.startsWith("file:")) return { about: { name: rest }, comment: null };
  if (about.startsWith("item:")) {
    const cut = rest.indexOf("|");
    const i = items().find((x) => x.id === Number(cut < 0 ? rest : rest.slice(0, cut)));
    const file = cut < 0 ? null : rest.slice(cut + 1);
    if (i) return { about: itemSubject(i, file), comment: () => { openItemPage(i.id, file ?? ""); composeSpot({ item: i.latest.seq, file }); } };
  }
  if (block && mdPath) {
    const inner = subjectAt(block.closest<HTMLElement>(".md-doc")!.parentElement ?? t.closest<HTMLElement>(".reading") ?? t);
    return { ...inner, aside: { text: `The diff doesn't show this passage's lines, so this asks about ${inner.about.name}.`, label: "Show as diff", act: () => setMdMode(mdPath, "diff") } };
  }
  if (t.closest(".reading")) {
    if (open) return { about: itemSubject(open, null), comment: () => composeSpot({ item: open.latest.seq }) };
    const ch = state.view2 === "narrative" ? state.bundle?.chapters[state.activeChapter] : undefined;
    if (ch) return chapter(ch.title);
    const file = t.closest<HTMLElement>("[data-run]") && state.view2 === "files" ? fileKey(state.files[state.selectedFile]) : null;
    if (file) return { about: { name: file }, comment: null };
  }
  return { about: wholeSubject(), comment: null };
}

/** A word in the menu about what it is asking about, with a way to
 *  something more particular. */
interface MenuAside { text: string; label: string; act: () => void }

/** Comment on a line of a Markdown file shown rendered: the file is
 *  shown as a diff, and that line's comment box opened, as a click on
 *  it would. */
function commentInDiff(path: string, line: number): void {
  setMdMode(path, "diff");
  const row = document.querySelector<HTMLElement>(`.main-col [data-line="${CSS.escape(`${path}#${line}`)}"]`);
  if (!row) return;
  row.scrollIntoView({ block: "center" });
  row.click();
}

/** What was selected, and where on screen. */
interface Selected { text: string; rects: DOMRect[] }
function selectionNow(): Selected | null {
  const sel = getSelection();
  return sel && !sel.isCollapsed && sel.rangeCount ? { text: sel.toString(), rects: [...sel.getRangeAt(0).getClientRects()] } : null;
}
/** The selection as it was when the mouse button went down. WebKit
 *  selects the word under a right click before it asks for the menu, and
 *  that word isn't something the reviewer chose. */
let pressed: Selected | null = null;

/** The menu on a right click, anywhere in the review. */
function onContextMenu(e: MouseEvent): void {
  const t = e.target instanceof HTMLElement ? e.target : e.target instanceof Element ? (e.target.closest("div, button, span") as HTMLElement | null) : null;
  if (!t || !canAsk() || !t.closest(".main-col, .rail") || t.closest("input, textarea, select, a[href], .split-dialog, .action-bar")) return;
  e.preventDefault();
  // Opened from the keyboard, there was no press to look before.
  const sel = pressed ?? selectionNow();
  pressed = null;
  const inside = sel && (e.detail === 0 && !e.clientX ? true : sel.rects.some((r) => e.clientX >= r.left - 2 && e.clientX <= r.right + 2 && e.clientY >= r.top - 2 && e.clientY <= r.bottom + 2));
  const copy = sel && inside ? sel.text : "";
  if (!copy) getSelection()?.removeAllRanges();
  const { about, comment, aside } = subjectAt(t);
  const quote = copy.trim();
  if (quote) about.quote = quote;
  // A passage of something Claude made can be commented on as itself.
  const on = about.on;
  const onPassage = quote && on && about.parent == null && on.line == null ? () => composeSpot({ ...on, content: quote }) : comment;
  state.askMenu = { x: e.clientX, y: e.clientY, about, comment: onPassage, copy, aside };
  render();
  document.querySelector<HTMLElement>(".ask-menu button")?.focus();
}

/** "Ask for…", opening the same menu under itself. */
function askButton(about: () => Subject, title?: string): HTMLElement | "" {
  if (!canAsk()) return "";
  return h("button", {
    class: "btn small ghost ask-for",
    text: "Ask for…",
    title,
    "aria-haspopup": "menu",
    onClick: (e) => {
      const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
      state.askMenu = { x: r.left, y: r.bottom + 4, about: about(), comment: null, copy: "" };
      render();
      document.querySelector<HTMLElement>(".ask-menu button")?.focus();
    },
  });
}

function closeAskMenu(): void {
  state.askMenu = null;
  render();
}

function renderAskMenu(): HTMLElement | "" {
  const m = state.askMenu;
  if (!m || !canAsk()) return "";
  const row = (text: string, act: () => void) => h("button", { role: "menuitem", text, onClick: () => { state.askMenu = null; act(); } });
  return h(
    "div",
    { class: "ask-menu", role: "menu", "aria-label": `About ${m.about.name}` },
    h("div", { class: "ask-menu-head" }, m.about.quote ? "About the selected text in " : "About ", h("span", { text: m.about.name })),
    m.aside ? h("div", { class: "ask-menu-aside", text: m.aside.text }) : "",
    m.aside ? row(m.aside.label, m.aside.act) : "",
    m.copy ? row("Copy", () => { void navigator.clipboard.writeText(m.copy); render(); }) : "",
    m.comment ? row("Comment", m.comment) : "",
    m.copy || m.comment || m.aside ? h("div", { class: "ask-menu-rule" }) : "",
    ...ASK_MENU.map((k) => row(`${ASKS[k].title}…`, () => openAsk(k, m.about))),
  );
}

/** Where it was opened, moved only as far as keeps it in the window. */
function placeAskMenu(): void {
  const el = document.querySelector<HTMLElement>(".ask-menu");
  const m = state.askMenu;
  if (!el || !m) return;
  const box = el.getBoundingClientRect();
  if (!el.contains(document.activeElement)) el.querySelector("button")?.focus();
  el.style.left = `${Math.max(8, Math.min(m.x, window.innerWidth - box.width - 8))}px`;
  el.style.top = `${Math.max(8, Math.min(m.y, window.innerHeight - box.height - 8))}px`;
}

/** The menu's keys. True when the key was its own. */
function askMenuKeys(e: KeyboardEvent): boolean {
  if (e.key === "Escape" || e.key === "Tab") {
    e.preventDefault();
    closeAskMenu();
    return true;
  }
  const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
  if (!step) return false;
  e.preventDefault();
  const all = [...document.querySelectorAll<HTMLElement>(".ask-menu button")];
  const at = all.indexOf(document.activeElement as HTMLElement);
  all[(at + step + all.length) % all.length]?.focus();
  return true;
}

/** A draft belongs to what it is about, whichever way it is asked. */
const askKey = () => `ask|${state.ask?.review ?? ""}|${state.ask?.about.name ?? ""}`;
const askOpen = () => state.ask != null && state.ask.review === state.activeReview && canAsk();

function openAsk(kind: AskKind, about: Subject, replaces: number | null = null): void {
  if (!state.activeReview) return;
  state.ask = { review: state.activeReview, kind, about, replaces };
  drafts.focus(askKey());
  render();
}

function closeAsk(): void {
  state.ask = null;
  render();
}

async function sendAsk(): Promise<void> {
  const a = state.ask;
  if (!a || !askOpen()) return;
  const key = askKey();
  const taken = drafts.take(key);
  if (a.kind === "other" && !taken.trim()) {
    drafts.putBack(key, taken);
    drafts.focus(key);
    render();
    return;
  }
  // Closed before it goes, so a second click sends nothing.
  state.ask = null;
  render();
  try {
    const { file, line, content, chapter, parent, on } = a.about;
    state.events = visibleEvents(await postNote(askRequest(a.kind, a.about, taken, a.replaces), file ?? null, line ?? null, content ?? null, chapter ?? null, parent ?? null, [], on ?? null, ASKS[a.kind].label));
    await refreshChapterStates();
    notice("Asked. It will show up under “Alongside it”.");
  } catch (e) {
    drafts.putBack(key, taken);
    state.error = String(e);
  }
  render();
}

function renderAskDialog(): HTMLElement | "" {
  const a = state.ask;
  if (!a || !askOpen()) return "";
  return h(
    "div",
    { class: "modal-backdrop", onClick: (e) => { if (e.target === e.currentTarget) closeAsk(); } },
    h(
      "div",
      { class: "modal split-dialog ask-dialog", role: "dialog", "aria-modal": "true", "aria-label": ASKS[a.kind].title },
      h("div", { class: "modal-head" }, h("div", { class: "modal-anchor" }, h("div", { class: "split-heading", text: ASKS[a.kind].title }), h("div", { class: "modal-line", text: a.about.name }))),
      h(
        "div",
        { class: "modal-thread split-main" },
        a.about.quote ? h("pre", { class: "chat-code", text: a.about.quote }) : "",
        composer(askKey(), a.kind === "other" ? "What would help?" : "Anything in particular? (Optional)", 3, () => void sendAsk(), closeAsk, false),
        h("p", { class: "muted ask-alive", text: `${ALIVE_ONLY} ${BRING_BACK}` }),
        h("details", { class: "ask-told" }, h("summary", { text: "What Claude is told" }), prose(askRequest(a.kind, a.about, "", a.replaces), "ask-told-text")),
      ),
      h(
        "div",
        { class: "modal-foot split-foot" },
        h("button", { class: "btn ghost", text: "Cancel", onClick: closeAsk }),
        h("button", { class: "btn split-send", text: "Ask Claude", onClick: () => void sendAsk() }),
      ),
    ),
  );
}

/** A message's words. A request shows what the reviewer added, with the
 *  rest of what Claude was told folded under it. */
function messageBody(e: SessionEvent, cls: string): HTMLElement {
  if (!e.ask || !e.text) return prose(e.text ?? "", cls);
  const added = askedFor(e.text);
  return h(
    "div",
    { class: "asked" },
    h("div", { class: "asked-what", text: `Asked for: ${e.ask.toLowerCase()}` }),
    added ? prose(added, cls) : "",
    h("details", { class: "ask-told", onClick: (ev) => ev.stopPropagation() }, h("summary", { text: "What Claude was told" }), prose(e.text, "ask-told-text")),
  );
}

/** Threshold's own findings about what the agent pushed.
 *
 *  Rendered apart from both voices: this is the tool reporting a fact,
 *  not a participant in the conversation. It sits above the thread
 *  because it usually explains something odd the reviewer is already
 *  looking at. */
/** What is on screen is no longer what is on disk.
 *
 *  Sits directly above the diff rather than in the rail with the other
 *  diagnostics, because it is not a remark about the review — it is a
 *  statement that the thing being read is out of date, and a reviewer
 *  who scrolls past it may approve a change that no longer exists.
 *
 *  Reloading is offered, never done: the diff moving is not a reason to
 *  throw away where they had read to. */
function renderDrift(): HTMLElement | string {
  if (!state.drifted) return "";
  return h(
    "div",
    { class: "drift" },
    h("span", { class: "drift-mark", text: "⚠" }),
    h("span", { class: "drift-text", text: "The code changed since this diff was loaded. What you are reading is no longer what is on disk." }),
    h("button", {
      class: "btn small",
      text: "Reload",
      onClick: () => { if (state.repoPath) void loadFor(state.repoPath); },
    }),
  );
}

/** One of Threshold's findings, where it happened in the channel. Folded
 *  to its message: the detail is for the agent, and a list of forty hunk
 *  headers would push every conversation off the pane. */
function renderDiagnostic(d: SessionEvent): HTMLElement {
  const detail = d.detail ?? [];
  // Kept where it happened, but marked: a finding about a bundle or
  // revision the agent has since replaced is history, not a warning.
  const retired = isRetired(state.events, d);
  return h(
    "details",
    { class: `diagnostic chat-diagnostic${retired ? " retired" : ""}` },
    h(
      "summary",
      {},
      h("span", { class: "diag-code", text: d.code ?? "" }),
      h("span", { class: "diag-message", text: d.message ?? "" }),
      retired ? h("span", { class: "diag-retired", text: d.code === "note_skipped" ? "answered since" : "fixed since" }) : "",
    ),
    ...detail.slice(0, 20).map((line) => h("div", { class: "diag-detail", text: line })),
    detail.length > 20 ? h("div", { class: "diag-detail", text: `… and ${detail.length - 20} more` }) : "",
  );
}

/** Notes not tied to a line, plus revisions, in order. */
/** Which chapter holds a file, by the hunks it covers. */
/** The chapter that draws `line` of `file`: the one whose hunk, or part
 *  of a hunk, shows it; else the first that names the file at all. */
function chapterOfFile(file: string, line?: number | null): number {
  const chs = state.bundle?.chapters ?? [];
  if (line != null) {
    const i = chs.findIndex((c) => runsOf(c.hunks, state.files).some((run) => run.path === file && run.hunks.some((e) => {
      const hunk = run.file.hunks[e.index];
      return !!hunk && hunkRows(hunk, e.slice).rows.some((r) => r.n === line);
    })));
    if (i >= 0) return i;
  }
  return chs.findIndex((c) => c.hunks.some((hk) => hk.file === file));
}

/** Take the review pane to where a thread is anchored.
 *
 *  Only ever on an explicit click — "Show in review" — and recorded in
 *  the review pane's history first, so Back returns the reader to exactly
 *  where they were. */
function jumpToAnchor(note: SessionEvent): void {
  const before = nav.back.length;
  if (note.on) return jumpToSpot(note);
  if (note.chapter) {
    const i = (state.bundle?.chapters ?? []).findIndex((c) => c.title === note.chapter);
    if (i >= 0) return jumpToChapter(i);
    // On a group, a note about one stack or bundle in it.
    const g = openGroup();
    const node = g && pathTo(g.root, (n) => !n.review && n.title === note.chapter).pop();
    if (g && node) void openNode(g, node);
    return;
  }
  const at = placeOf(note);
  if (!at) return;
  goToLine(at.file, at.line, before);
}

/** Take the review pane to a line of a file, as `jumpToAnchor` does for
 *  a thread. `before` is the history's length before any move this
 *  action made, so the whole jump is one step back. */
function goToLine(file: string, line: number, before = nav.back.length): void {
  const at = { file, line };
  // A line is a source line, which only the diff has.
  if (mdMode(at.file) === "rendered") setMdMode(at.file, "diff");
  if (unfold(at.file)) render();
  let i = chapterOfFile(at.file, at.line);
  if (i < 0) {
    const k = extraPages().findIndex((p) => p.refs.some((r) => r.file === at.file));
    if (k >= 0) i = (state.bundle?.chapters.length ?? 0) + k;
  }
  if (state.view2 === "narrative" && i >= 0) jumpToChapter(i);
  else {
    const f = state.files.findIndex((x) => fileKey(x) === at.file);
    if (f >= 0) selectFile(f);
  }
  // Already on the right page: scrolling to the line is still a move
  // worth being able to undo.
  if (nav.back.length === before) pushNav();
  // render() is synchronous, so the row already exists. Instant rather
  // than smooth: an animation still running when the next render lands is
  // cut off halfway, and the reader is left at neither place.
  // A line removed at the very end of a hunk sits one past its last
  // line, so the line above stands in for it.
  const row = (n: number) => document.querySelector<HTMLElement>(`[data-line="${CSS.escape(`${at.file}#${n}`)}"]`);
  const el = row(at.line) ?? row(at.line - 1);
  if (!el) return;
  el.scrollIntoView({ block: "center" });
  const pane = el.closest<HTMLElement>("[data-scroll]");
  if (pane) scroll.record(pane);
  el.classList.add("just-jumped");
  setTimeout(() => el.classList.remove("just-jumped"), 1600);
}

/** How a thread's anchor reads in the list. */
function anchorLabel(note: SessionEvent): string {
  if (note.on) {
    const item = itemOf(items(), note.on.item);
    const at = spotLabel(note.on);
    return `${item?.title ?? "Something Claude made"}${at && (item?.files.length ?? 0) > 1 ? ` › ${at}` : note.on.line != null || note.on.at != null ? ` › ${at.slice((note.on.file ?? "").length).replace(/^:/, "line ").trim()}` : ""}`;
  }
  const at = placeOf(note);
  if (at) return `${shortName(at.file, state.repos.length > 0)}:${at.line}${at.status === "outdated" ? " (outdated)" : ""}`;
  if (note.chapter) return note.chapter;
  return "whole change";
}

function anchorKind(note: SessionEvent): "line" | "chapter" | "global" | "item" {
  return note.on ? "item" : note.file ? "line" : note.chapter ? "chapter" : "global";
}

/** Beside one of the reviewer's notes: how far Claude has got with it. */
function ackMark(e: SessionEvent): HTMLElement | "" {
  if (e.from !== "human" || e.kind !== "note") return "";
  const st = ackOf(state.events, e.seq);
  if (!st) return "";
  const m = ACK_MARK[st];
  return h("span", { class: `ack-mark ${st}`, title: `Claude: ${m.word}`, text: `${m.glyph} ${m.word}` });
}

/** Who is listening to the open review, as its watchers' files say:
 *  null when no agent's wait has ever said. */
function openPresence(): Presence | null {
  return state.reviews.find((r) => r.path === state.activeReview)?.presence ?? null;
}

/** Whether anyone is listening to the open review, for the head of its
 *  conversation: the thing to know before writing a note. */
function presencePill(): HTMLElement | "" {
  const now = Date.now();
  const p = openPresence();
  const line = presenceLine(p, now);
  if (!line) return "";
  const path = state.activeReview ?? "";
  const offer = wakeOffer(p, wake.setting, wake.at.get(path), agentSaidAt(), now, wake.run.get(path) ?? null);
  const err = wake.error.get(path);
  const output = wake.output.get(path);
  const printed = h("button", { class: "linkish", text: output == null ? "What it printed" : "Hide what it printed", onClick: () => void toggleWakeOutput(path) });
  const stop = h("button", { class: "linkish", text: "Stop it", title: "End the wake command and everything it started", onClick: () => void stopWake(path) });
  const code = offer?.kind === "failed" ? offer.code : 0;
  return h(
    "div",
    { class: "presence-wrap" },
    h(
      "div",
      { class: `presence presence-${line.state}`, title: line.title },
      h("i", { class: "presence-dot" }),
      line.text,
      offer?.kind === "button" || offer?.kind === "nothing" || offer?.kind === "failed"
        ? h("button", { class: "btn small wake-btn", text: offer.kind === "button" ? "Wake" : "Wake again", title: `Run your wake command (Settings): ${wake.setting?.command ?? ""}`, onClick: () => void pressWake(path) })
        : "",
    ),
    offer?.kind === "waking"
      ? h("div", { class: "wake-state" }, "Waking: ran your command. Waiting for something to start listening… ", offer.running ? stop : "")
      : "",
    offer?.kind === "still"
      ? h("div", { class: "wake-state wake-nothing" }, "Your wake command is still running, but nothing has started listening or written here. ", printed, " · ", stop)
      : "",
    offer?.kind === "failed"
      ? h(
          "div",
          { class: "wake-state wake-nothing" },
          code < 0
            ? "Your wake command was stopped. "
            : `Your wake command stopped with exit code ${code}${code === 127 ? ": your login shell couldn't find a program it names. A full path may help" : ""}. `,
          printed,
        )
      : "",
    offer?.kind === "nothing" ? h("div", { class: "wake-state wake-nothing" }, "Your wake command ended, and nothing started listening or wrote here within a minute. ", printed) : "",
    err ? h("div", { class: "wake-error", text: err }) : "",
    output != null ? h("pre", { class: "wake-output", text: output.trim() || "(it printed nothing)" }) : "",
  );
}

/** Wake: the reviewer's command (Settings), whether and when it was run
 *  for each review in this sitting, and what came of it. */
const wake: { setting: WakeSetting | null; at: Map<string, number>; run: Map<string, WakeRun>; error: Map<string, string>; output: Map<string, string> } = {
  setting: null,
  at: new Map(),
  run: new Map(),
  error: new Map(),
  output: new Map(),
};

async function loadWakeSetting(): Promise<void> {
  try {
    wake.setting = await wakeSetting();
  } catch {
    wake.setting = null;
  }
}

/** When the agent last wrote in the open review. */
function agentSaidAt(): number | null {
  let at: number | null = null;
  for (const e of state.events) if (e.from === "agent" && (at == null || e.at_ms > at)) at = e.at_ms;
  return at;
}

async function pressWake(path: string): Promise<void> {
  wake.error.delete(path);
  wake.output.delete(path);
  wake.run.delete(path);
  try {
    const at = await wakeReview();
    wake.at.set(path, at);
    wake.run.set(path, { running: true, exit_code: null });
    void watchWake(path, at);
  } catch (e) {
    wake.error.set(path, String(e));
  }
  render();
}

async function stopWake(path: string): Promise<void> {
  await wakeStop(path).catch((e) => wake.error.set(path, String(e)));
  render();
}

/** Until the command ends, look at how it stands: every two seconds for
 *  the first minute, so one that fails at once says so then, and every
 *  ten after. Whichever review is open. */
async function watchWake(path: string, at: number): Promise<void> {
  while (wake.at.get(path) === at) {
    await new Promise((r) => setTimeout(r, Date.now() - at < WAKE_WAIT_MS ? 2000 : 10_000));
    const o = await wakeStatus(path).catch(() => null);
    if (!o || wake.at.get(path) !== at) continue;
    wake.run.set(path, { running: o.running, exit_code: o.exit_code });
    if (!o.running) {
      if (o.exit_code != null && o.exit_code !== 0) wake.output.set(path, o.output);
      if (state.activeReview === path) render();
      return;
    }
  }
}

async function toggleWakeOutput(path: string): Promise<void> {
  if (wake.output.has(path)) wake.output.delete(path);
  else wake.output.set(path, (await wakeStatus(path).catch(() => null))?.output ?? "");
  render();
}

/** Under a thread that is waiting on Claude: whether Claude has seen the
 *  reviewer's latest message, is working on it, or hasn't picked it up. */
function pendingNote(root: number, tag: "div" | "span" = "div"): HTMLElement {
  const t = threadOf(root);
  const p = pendingText(state.events, t[t.length - 1], Date.now(), openPresence());
  return h(tag, { class: `note-pending${p.state ? ` ack-${p.state}` : ""}`, text: p.text, title: p.state === null || p.state === "seen" || p.state === "working" ? `${ALIVE_ONLY} ${BRING_BACK}` : undefined });
}

/** Waiting on Claude: the last word in the thread is the reviewer's. */
function waitingOnClaude(root: number): boolean {
  const t = threadOf(root);
  const last = t[t.length - 1];
  // A thread the reviewer settled is waiting on nobody.
  return !!last && last.from === "human" && settledBy(root) !== "human";
}

/** A thread is a conversation once someone has spoken in it. A flag
 *  nobody has answered is a pointer, and is listed apart. */
function isConversation(root: SessionEvent): boolean {
  return !root.flag || threadOf(root.seq).length > 1;
}

/** The chat pane: every conversation about this review, in one channel.
 *
 *  Deliberately a second place with its own position, not a view of the
 *  review pane. Opening a thread here, replying, or following a
 *  notification never moves the diff; the only way from here to the code
 *  is "Show in review", which the review pane's Back undoes.
 *
 *  Threads keep the position their first message gave them, as in a chat
 *  channel. Re-sorting by activity would move the row under the pointer
 *  every time Claude answered anything. What is new is marked instead. */
/** How many conversations on this review nobody has settled. */
function openCount(): number {
  // A decided review has nothing left to settle.
  return state.decided ? 0 : openThreads(state.events).length;
}

/** Take the chat pane to the first thread that is still open. */
function openFirstOpenThread(): void {
  const first = openThreads(state.events)[0];
  if (first) openChatThread(first.seq);
}

// ---- Finding in the review -------------------------------------------

/** What a hit leads to: a line of the diff, a thread, a chapter of the
 *  narrative, or the brief. */
type FindTarget =
  | { kind: "item"; id: number }
  | { kind: "line"; file: string; hunk: number; line: number; n: number | null; content: string; removed: boolean }
  | { kind: "thread"; root: number }
  | { kind: "chapter"; index: number }
  | { kind: "brief" };

/** The find bar. Its text is a draft ("find"), so it survives renders
 *  with its cursor, like every other field. */
const find = { open: false, scope: "both" as "code" | "discussion" | "both", token: false, current: -1, list: true, shownAsDiff: new Set<string>() };

function findQuery(): string {
  return find.open ? drafts.get("find") : "";
}

/** Whether the find bar is open with something in it, searching `what`. */
function findOn(what: "code" | "discussion"): boolean {
  return !!findQuery().trim() && (find.scope === "both" || find.scope === what);
}

/** Text with each match of the find bar's query in a mark. */
function marked(text: string): (string | HTMLElement)[] {
  return pieces(text, matchRanges(text, findQuery(), find.token)).map((p) => (p.hit ? h("mark", { class: "find-mark", text: p.text }) : p.text));
}

/** Mark the query's matches in rendered Markdown, text node by text
 *  node, so no tag markdown-it wrote is touched. */
function markIn(el: HTMLElement): void {
  const q = findQuery();
  const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
  const nodes: Text[] = [];
  while (walker.nextNode()) nodes.push(walker.currentNode as Text);
  for (const t of nodes) {
    const r = matchRanges(t.data, q, find.token);
    if (!r.length) continue;
    t.replaceWith(...pieces(t.data, r).map((p) => (p.hit ? h("mark", { class: "find-mark", text: p.text }) : p.text)));
  }
}

/** Everything the find bar looks through, in the order next steps
 *  through it: the diff file by file, then the conversation. */
function searchables(): Searchable<FindTarget>[] {
  const out: Searchable<FindTarget>[] = [];
  if (find.scope !== "discussion") {
    // In the order the reader meets them: the narrative's, when that is
    // what is on screen, then anything it leaves out; else file order.
    // Row by row, so a hunk split between chapters is met part by part.
    const seen = new Set<string>();
    const take = (f: DiffFile, i: number, slice?: [number, number]) => {
      const path = fileKey(f);
      if (!path || f.binary) return;
      for (const r of hunkRows(f.hunks[i], slice).rows) {
        const k = `${path}#${i}#${r.kind}#${r.at}#${r.n}#${r.content}`;
        if (seen.has(k)) continue;
        seen.add(k);
        out.push({ text: r.content, group: path, target: { kind: "line", file: path, hunk: i, line: r.n ?? r.at, n: r.n, content: r.content, removed: r.kind === "removed" } });
      }
    };
    if (state.view2 === "narrative" && state.bundle) {
      for (const refs of [...state.bundle.chapters.map((c) => c.hunks), ...extraPages().map((p) => p.refs)]) {
        for (const run of runsOf(refs, state.files)) for (const e of run.hunks) take(run.file, e.index, e.slice);
      }
    }
    for (const f of state.files) f.hunks.forEach((_, i) => take(f, i));
  }
  if (find.scope !== "code" && state.session) {
    const brief = [...state.events].reverse().find((e) => e.kind === "brief");
    if (brief) {
      for (const t of [brief.title ?? "", brief.summary ?? "", ...(brief.implications ?? [])]) {
        if (t) out.push({ text: proseText(t), group: "The brief", target: { kind: "brief" } });
      }
    }
    (state.bundle?.chapters ?? []).forEach((c, i) => {
      for (const t of [c.title, c.summary]) if (t) out.push({ text: proseText(t), group: `Chapter ${i + 1} · ${c.title}`, target: { kind: "chapter", index: i } });
    });
    // Claude's questions, and what was said under them, under the name
    // either side uses for one.
    const questions = viewQuestions();
    const qGroup = (seq: number) => {
      const q = questions.find((x) => x.event.seq === seq);
      return q ? `${qName(q)} · ${q.event.title ?? ""}` : null;
    };
    for (const q of questions) {
      const e = q.event;
      for (const t of [e.title ?? "", e.text ?? "", ...(e.options ?? []), e.recommendation ?? ""]) {
        if (t) out.push({ text: proseText(t), group: qGroup(e.seq)!, target: { kind: "thread", root: e.seq } });
      }
    }
    for (const i of items()) out.push({ text: i.title, group: "Alongside it", target: { kind: "item", id: i.id } });
    for (const e of state.events) {
      if ((e.kind !== "note" && e.kind !== "reply") || !e.text) continue;
      const root = state.events.find((x) => x.seq === rootOf(e)) ?? e;
      const asked = root.kind === "question" ? qGroup(root.seq) : null;
      if (asked) {
        out.push({ text: proseText(e.text), group: asked, target: { kind: "thread", root: root.seq } });
        continue;
      }
      const where = anchorKind(root) === "global" ? "the whole change" : anchorLabel(root);
      const opening = proseText(root.text ?? "");
      out.push({ text: proseText(e.text), group: `Thread · ${where} · ${opening.length > 40 ? `${opening.slice(0, 40).replace(/\s+\S*$/, "")}…` : opening}`, target: { kind: "thread", root: root.seq } });
    }
  }
  return out;
}

/** The hits for what is on screen now. Kept between calls, since every
 *  row of the diff asks whether it is the current one. */
let findMemo: { key: unknown[]; hits: Hit<FindTarget>[] } | null = null;
function findHits(): Hit<FindTarget>[] {
  const key = [findQuery(), find.scope, find.token, state.files, state.events, state.history, state.bundle, state.session, state.view2];
  if (findMemo && findMemo.key.length === key.length && findMemo.key.every((k, i) => k === key[i])) return findMemo.hits;
  const before = findMemo?.hits[find.current];
  const hits = search(searchables(), findQuery(), find.token);
  // The hit the bar is on stays the one it is on, wherever it now sits.
  if (before) {
    const id = JSON.stringify(before.target) + before.text;
    find.current = hits.findIndex((h) => JSON.stringify(h.target) + h.text === id);
  }
  findMemo = { key, hits };
  return hits;
}

/** Whether a row of the diff is the hit the find bar is on. */
function isCurrentLine(path: string, kind: "added" | "removed" | "context", content: string, n: number | null, pos: { hunk: number; at: number }): boolean {
  const hit = findHits()[find.current];
  if (!hit || hit.target.kind !== "line") return false;
  const t = hit.target;
  // By hunk and place, so a line removed twice in one file is two hits.
  return t.file === path && t.hunk === pos.hunk && t.content === content && t.removed === (kind === "removed") && (kind === "removed" ? t.line === pos.at : t.n === n);
}

function openFind(): void {
  if (!state.repoPath || drafts.composing) return;
  // It searches the review, so the review is what should be in view.
  if (state.activeReview) state.showInbox = false;
  find.open = true;
  find.list = true;
  drafts.focus("find");
  render();
  // Select what is there, so typing replaces the last search.
  document.querySelector<HTMLInputElement>("input[data-draft=find]")?.select();
}

function closeFind(): void {
  find.open = false;
  find.current = -1;
  // A rendered Markdown file the search switched to its source goes back.
  for (const f of find.shownAsDiff) setMdMode(f, "rendered", false);
  find.shownAsDiff.clear();
  render();
}

/** The page of the narrative that shows a line hit: the chapter whose
 *  part of the hunk holds that very row, or one of the
 *  pages after the last chapter. -1 if no page does. */
function pageShowing(t: Extract<FindTarget, { kind: "line" }>): number {
  const b = state.bundle;
  if (!b) return -1;
  const pages = [...b.chapters.map((c) => c.hunks), ...extraPages().map((p) => p.refs)];
  return pages.findIndex((refs) =>
    runsOf(refs, state.files).some((run) =>
      fileKey(run.file) === t.file &&
      run.hunks.some((e) => e.index === t.hunk && hunkRows(run.file.hunks[e.index], e.slice).rows.some((r) => r.content === t.content && (t.removed ? r.kind === "removed" && r.at === t.line : r.kind !== "removed" && r.n === t.n))),
    ),
  );
}

/** Go to the hit at `index`: its line, its thread, its chapter. */
function goToHit(index: number): void {
  const hits = findHits();
  const hit = hits[index];
  if (!hit) return;
  find.current = index;
  // The list would cover the line it leads to. "List" brings it back.
  find.list = false;
  const t = hit.target;
  // The box keeps the keyboard, so Enter goes on to the next one.
  drafts.focus("find");
  if (t.kind === "line") {
    const before = nav.back.length;
    // A line is a source line, which only the diff shows.
    if (mdMode(t.file) === "rendered") {
      setMdMode(t.file, "diff", false);
      find.shownAsDiff.add(t.file);
    }
    unfold(t.file);
    const page = state.view2 === "narrative" ? pageShowing(t) : -1;
    if (page >= 0) jumpToChapter(page);
    else {
      const f = state.files.findIndex((x) => fileKey(x) === t.file);
      if (f >= 0) selectFile(f);
    }
    if (nav.back.length === before) pushNav();
    render();
    // The hit's own row, removed lines included, else the line it is at.
    const el = document.querySelector<HTMLElement>(".diff-line.find-current") ?? document.querySelector<HTMLElement>(`[data-line="${CSS.escape(`${t.file}#${t.line}`)}"]`);
    if (el) {
      el.scrollIntoView({ block: "center" });
      const pane = el.closest<HTMLElement>("[data-scroll]");
      if (pane) scroll.record(pane);
      el.classList.add("just-jumped");
      setTimeout(() => el.classList.remove("just-jumped"), 1600);
    }
  } else if (t.kind === "thread") {
    openChatThread(t.root);
    drafts.focus("find");
    render();
  } else if (t.kind === "item") {
    openItemPage(t.id);
  } else if (t.kind === "chapter") {
    jumpToChapter(t.index);
    render();
  } else {
    state.chatThread = null;
    render();
    document.querySelector<HTMLElement>(".chat-brief")?.scrollIntoView({ block: "start" });
  }
}

function stepFind(by: 1 | -1): void {
  goToHit(stepHit(find.current, findHits().length, by));
}

/** The find bar: a search across the review's code and its discussion,
 *  with the hits listed under their file or thread. */
function renderFind(): HTMLElement | "" {
  if (!find.open) return "";
  const q = findQuery();
  const hits = q.trim() ? findHits() : [];
  const scopeBtn = (s: typeof find.scope, label: string, title: string) =>
    h("button", { class: `toggle-btn${find.scope === s ? " active" : ""}`, text: label, title, onClick: () => { find.scope = s; find.current = -1; drafts.focus("find"); render(); } });
  const groups = grouped(hits);
  return h(
    "div",
    { class: "find-bar", role: "search" },
    h(
      "div",
      { class: "find-row" },
      h("input", {
        class: "field find-field",
        "data-draft": "find",
        placeholder: state.session ? "Find in code and discussion" : "Find in the diff",
        title: "Case is ignored unless you type a capital. Enter for the next match, Shift+Enter for the one before, Esc to close.",
        spellcheck: "false",
        onInput: (e) => { drafts.input("find", (e.target as HTMLInputElement).value); find.current = -1; find.list = true; render(); },
        onKeyDown: (e) => {
          const ev = e as KeyboardEvent;
          if (ev.isComposing) return;
          if (ev.key === "Enter") { ev.preventDefault(); stepFind(ev.shiftKey ? -1 : 1); }
          if (ev.key === "Escape") { ev.preventDefault(); ev.stopPropagation(); closeFind(); }
        },
      }),
      h("span", { class: "find-count", text: !q.trim() ? "" : hits.length ? `${find.current >= 0 ? find.current + 1 : "–"} of ${hits.length}` : "no matches" }),
      h("button", { class: "btn ghost small", text: "↑", title: "Previous match (Shift+Enter)", disabled: !hits.length, onClick: () => stepFind(-1) }),
      h("button", { class: "btn ghost small", text: "↓", title: "Next match (Enter)", disabled: !hits.length, onClick: () => stepFind(1) }),
      state.session
        ? h(
            "div",
            { class: "toggle-group find-scope" },
            scopeBtn("code", "Code", "Only the diff"),
            scopeBtn("discussion", "Discussion", "Only the brief, chapters, notes, flags and replies"),
            scopeBtn("both", "Both", "The diff and the discussion"),
          )
        : "",
      h(
        "label",
        { class: "find-token", title: "Match a whole identifier only: product_ids won't match inside visible_product_ids" },
        h("input", { type: "checkbox", checked: find.token, onChange: (e) => { find.token = (e.target as HTMLInputElement).checked; find.current = -1; drafts.focus("find"); render(); } }),
        "Whole token",
      ),
      hits.length ? h("button", { class: "btn ghost small", text: find.list ? "Hide list" : "List", onClick: () => { find.list = !find.list; drafts.focus("find"); render(); } }) : "",
      h("button", { class: "btn ghost small", text: "×", title: "Close (Esc)", onClick: closeFind }),
    ),
    hits.length && find.list
      ? h(
          "div",
          { class: "find-results", "data-scroll": scrollKey("find") },
          ...groups.map((g) =>
            h(
              "div",
              { class: "find-group" },
              h("div", { class: "find-group-head", text: `${g.group} · ${g.hits.length}` }),
              ...g.hits.map(({ hit, index }) => {
                const ex = excerpt(hit.text, hit.ranges);
                const t = hit.target;
                return h(
                  "button",
                  { class: `find-hit${index === find.current ? " current" : ""}`, onClick: () => goToHit(index) },
                  t.kind === "line" ? h("span", { class: `find-line${t.removed ? " removed" : ""}`, text: t.removed ? "−" : String(t.line) }) : "",
                  h("span", { class: "find-text" }, ...pieces(ex.text, ex.ranges).map((p) => (p.hit ? h("mark", { class: "find-mark", text: p.text }) : p.text))),
                );
              }),
            ),
          ),
        )
      : "",
  );
}

// ---- Claude's questions ----------------------------------------------

/** The panel's open answer box: a question seq, in one review. */
let answeringIn: { review: string | null; seq: number } | null = null;
const answeringNow = () => (answeringIn && answeringIn.review === state.activeReview ? answeringIn.seq : null);
/** The reviews whose list of questions the reviewer folded, or whose
 *  settled ones they opened. Kept here because every render rebuilds
 *  the pane. */
const questionsFoldedIn = new Set<string | null>();
const settledShownIn = new Set<string | null>();

/** Claude's questions in the review as it stands, numbered over the
 *  whole log, so Q2 is still Q2 after a re-send. */
function viewQuestions(): Question[] {
  const all = [...state.history, ...state.events].sort((a, b) => a.seq - b.seq);
  const inView = new Set(state.events.map((e) => e.seq));
  return questionsOf(all).filter((q) => inView.has(q.event.seq));
}

/** The questions still waiting on the reviewer. None once decided. */
function openQuestionList(): Question[] {
  return state.decided ? [] : viewQuestions().filter((q) => q.state === "open");
}

/** Send the answer in a composer, which settles the question. */
async function answer(q: Question, key: string): Promise<void> {
  await savingImages.get(imageKey(key));
  const taken = drafts.take(key);
  const text = taken.trim();
  const k = imageKey(key);
  const images = pendingImages.get(k) ?? [];
  pendingImages.delete(k);
  if (!text && !images.length) {
    drafts.putBack(key, taken);
    return;
  }
  try {
    // What is on screen is what is being answered.
    const seen = Math.max(q.event.seq, ...threadOf(q.event.seq).map((e) => e.seq));
    state.events = visibleEvents(await answerQuestion(q.event.seq, text, seen, images.map((x) => x.a)));
    if (answeringNow() === q.event.seq) answeringIn = null;
    markRead(q.event.seq);
    await refreshChapterStates();
  } catch (e) {
    pendingImages.set(k, [...images, ...(pendingImages.get(k) ?? [])]);
    drafts.putBack(key, taken);
    state.error = String(e);
  }
  render();
}

/** Claude's messages in an open question the reviewer hasn't seen. A
 *  settled one isn't waiting on anyone, so it never reads as new. */
function questionUnread(q: Question): number {
  if (q.state === "open") return unreadIn(q.event.seq);
  // Settled, the question itself is old news; what Claude said under it
  // since is not.
  const seen = state.place.read[state.activeReview ?? ""]?.[String(q.event.seq)] ?? 0;
  return threadOf(q.event.seq).filter((e) => e.from === "agent" && e.seq > seen && e.seq !== q.event.seq).length;
}

/** Where a question stands, in a few words. */
function questionStatus(q: Question): string {
  if (q.state === "withdrawn") return "withdrawn";
  if (q.state === "answered") return q.settledBy === "human" ? "answered" : "claude says answered";
  return "waiting on you";
}

/** The thread a message is in, opened in the chat pane. */
function openMessage(e: SessionEvent): void {
  openChatThread(rootOf(e));
}

/** A button to the thread a question came up in. */
function sourceLink(q: Question): HTMLElement | "" {
  if (q.source == null) return h("span", { class: "q-where muted", text: "about the whole change" });
  const root = state.events.find((e) => e.seq === q.source);
  // A thread settled before the review was re-sent is in the history.
  if (!root) {
    const old = state.history.find((e) => e.seq === q.source);
    return h("span", { class: "q-where muted", text: old ? `asked in ${anchorLabel(old)}, before the re-send` : "asked in a thread no longer shown" });
  }
  return h("button", { class: "q-link", text: `asked in ${anchorLabel(root)}`, title: "Open the thread this question came up in", onClick: () => openChatThread(root.seq) });
}

/** A button to the note that answered a question, wherever it is. */
function answerLink(q: Question): HTMLElement | "" {
  const a = q.answer;
  if (!a || !state.events.some((e) => e.seq === a.seq)) return "";
  const inOwnThread = rootOf(a) === q.event.seq;
  return h("button", {
    class: "q-link",
    text: `answer: “${proseText(a.text ?? "").slice(0, 60)}${proseText(a.text ?? "").length > 60 ? "…" : ""}”${inOwnThread ? "" : ` · in ${anchorLabel(state.events.find((e) => e.seq === rootOf(a)) ?? a)}`}`,
    title: "Open the answer",
    onClick: () => openMessage(a),
  });
}

/** The list of Claude's questions, pinned above the conversation: what
 *  it is waiting on you to decide, each with where it came up, and an
 *  answer box. Settled ones fold below. */
function renderQuestionsPanel(): HTMLElement | "" {
  const qs = viewQuestions();
  if (!qs.length) return "";
  const open = state.decided ? [] : qs.filter((q) => q.state === "open");
  const settled = qs.filter((q) => !open.includes(q));
  // An open question gets where it came up and an answer box. A settled
  // one is a single line; opening it shows the answer.
  const row = (q: Question) => {
    const seq = q.event.seq;
    const key = `answer:${seq}`;
    const isOpen = q.state === "open" && !state.decided;
    return h(
      "div",
      { class: `question-row ${q.state}`, "data-question": String(seq) },
      h(
        "div",
        { class: "question-row-top" },
        h("button", { class: "q-name", text: qName(q), title: "Open this question", onClick: () => openChatThread(seq) }),
        h("button", { class: "q-title", text: q.event.title ?? "", title: q.event.title ?? "Open this question", onClick: () => openChatThread(seq) }),
        questionUnread(q) ? h("span", { class: "unread-dot" }) : "",
        isOpen ? "" : h("span", { class: `q-state ${q.state}`, text: questionStatus(q) }),
      ),
      isOpen
        ? h(
            "div",
            { class: "question-row-meta" },
            sourceLink(q),
            // Answer here only what is all on screen here: once Claude has
            // said more under the question, that has to be read first.
            threadOf(seq).length > 1
              ? h("button", { class: "btn ghost small", text: `Read ${threadOf(seq).length - 1} more and answer`, title: "Open the question and what was said under it", onClick: () => openChatThread(seq) })
              : answeringNow() !== seq ? h("button", { class: "btn ghost small", text: "Answer", title: `Answer ${qName(q)} here, which settles it`, onClick: () => { answeringIn = { review: state.activeReview, seq }; drafts.focus(key); render(); } }) : "",
          )
        : "",
      isOpen && answeringNow() === seq && threadOf(seq).length === 1
        ? composer(key, `Answer ${qName(q)}. Enter sends it and settles the question; Esc to cancel.`, 2, () => void answer(q, key), () => { answeringIn = null; render(); })
        : "",
    );
  };
  return h(
    "details",
    { class: "questions", open: !questionsFoldedIn.has(state.activeReview), onToggle: (e) => { if ((e.target as HTMLDetailsElement).open) questionsFoldedIn.delete(state.activeReview); else questionsFoldedIn.add(state.activeReview); } },
    h(
      "summary",
      {},
      h("span", { class: "questions-title", text: open.length ? `Claude's questions · ${open.length} open` : "Claude's questions · all settled" }),
    ),
    h(
      "div",
      { class: "questions-list" },
      ...open.map(row),
      settled.length
        ? h(
            "details",
            { class: "questions-settled", open: settledShownIn.has(state.activeReview), onToggle: (e) => { if ((e.target as HTMLDetailsElement).open) settledShownIn.add(state.activeReview); else settledShownIn.delete(state.activeReview); } },
            h("summary", { text: `Settled · ${settled.length}` }),
            ...settled.map(row),
          )
        : "",
    ),
  );
}

/** A question where it was asked, in the channel's flow. */
function questionCard(q: Question): HTMLElement {
  const unread = questionUnread(q);
  return h(
    "button",
    { class: `chat-card question-card ${q.state}${unread ? " unread" : ""}`, "data-thread": String(q.event.seq), title: "Open this question", onClick: () => openChatThread(q.event.seq) },
    h("span", { class: "q-name", text: qName(q) }),
    h("span", { class: "q-title", text: q.event.title ?? "" }),
    unread ? h("span", { class: "unread-badge", text: `${unread} new` }) : h("span", { class: `q-state ${q.state}`, text: questionStatus(q) }),
  );
}

/** The questions a thread is linked to: raised in it, or answered in it. */
function questionLinks(root: number): HTMLElement | "" {
  const qs = viewQuestions();
  const raised = qs.filter((q) => q.source === root);
  const answered = qs.filter((q) => q.answer && q.event.seq !== root && state.events.some((e) => e.seq === q.answer!.seq) && rootOf(q.answer) === root);
  if (!raised.length && !answered.length) return "";
  const chip = (q: Question, how: string) =>
    h("button", { class: `q-chip ${q.state}`, title: "Open this question", onClick: () => openChatThread(q.event.seq) }, h("span", { class: "q-name", text: qName(q) }), h("span", { text: `${how} · ${q.event.title ?? ""} · ${questionStatus(q)}` }));
  return h("div", { class: "question-links" }, ...raised.map((q) => chip(q, "raised here")), ...answered.filter((q) => !raised.includes(q)).map((q) => chip(q, "answered here")));
}

/** A question of Claude's, opened: what it asks, the options and what
 *  Claude recommends, then what has been said, and an answer box. */
function renderQuestionThread(q: Question): HTMLElement {
  const root = q.event;
  const events = threadOf(root.seq);
  const rest = events.slice(1);
  markRead(root.seq);
  const key = `chat:${root.seq}`;
  const status =
    q.state === "open"
      ? h("div", { class: "note-pending", text: state.decided ? "The review was decided with this question open." : "Waiting on your answer." })
      : q.state === "withdrawn"
        ? h("div", { class: "settled-note by-agent" }, h("span", { text: "Claude withdrew this question." }))
        : h(
            "div",
            { class: `settled-note by-${q.settledBy}` },
            h("span", { class: `settled-mark by-${q.settledBy}`, text: q.settledBy === "human" ? "✓ answered" : "claude says answered" }),
            // An answer given right here needs no link to itself.
            q.answer && rootOf(q.answer) === root.seq ? h("span", { text: q.settledBy === "human" ? "Your answer above settled it." : "Claude counts the answer above as settling it." }) : answerLink(q),
          );
  return h(
    "div",
    { class: "chat" },
    h(
      "div",
      { class: "chat-head thread" },
      h("button", { class: "btn ghost small", text: "← All", title: "Back to every conversation (Esc in the reply box)", onClick: closeChatThread }),
      h("span", { class: "chat-thread-where", text: qName(q), title: q.event.title ?? "" }),
      sourceLink(q),
    ),
    h(
      "div",
      { class: "chat-scroll", "data-scroll": scrollKey(`chat:${root.seq}`), "data-stick": "bottom" },
      h(
        "div",
        { class: "msg from-agent question-body", "data-seq": String(root.seq) },
        h("div", { class: "msg-head" }, h("span", { class: "who agent", text: `claude · asks ${qName(q)}` }), h("span", { class: "msg-time", text: ago(root.at_ms) })),
        findOn("discussion") ? h("div", { class: "question-title" }, ...marked(root.title ?? "")) : h("div", { class: "question-title", text: root.title ?? "" }),
        root.text ? prose(root.text, "msg-text") : "",
        root.options?.length ? h("ol", { class: "question-options" }, ...root.options.map((o) => h("li", {}, prose(o, "msg-text", true)))) : "",
        root.recommendation ? h("div", { class: "question-recommendation" }, h("span", { class: "label", text: "Claude recommends " }), prose(root.recommendation, "msg-text", true)) : "",
      ),
      ...renderThreadMessages(root, rest),
      status,
    ),
    h(
      "div",
      { class: "chat-foot" },
      q.state === "open" && !state.decided
        ? composer(key, `Answer ${qName(q)}. Enter sends it and settles the question.`, 3, () => void answer(q, key), closeChatThread)
        : replyComposer(key, root, events, "Reply. Enter to send, Esc for all threads.", closeChatThread),
      // To ask something back before deciding, without settling it.
      q.state === "open" && !state.decided
        ? h("button", {
            class: "btn ghost small q-ask-back",
            text: "Send as a reply instead (doesn't settle it)",
            onClick: () => void send(key, { parent: events[events.length - 1].seq }).then(() => markRead(root.seq)),
          })
        : "",
    ),
  );
}

function renderChat(): HTMLElement {
  if (state.chatThread != null && threadOf(state.chatThread)[0]) {
    const q = viewQuestions().find((x) => x.event.seq === state.chatThread);
    return q ? renderQuestionThread(q) : renderChatThread(state.chatThread);
  }
  return renderChannel();
}

function renderChannel(): HTMLElement {
  const roots = state.events.filter((e) => e.kind === "note" && e.in_reply_to == null);
  const conversations = roots.filter(isConversation);
  const pointers = roots.filter((r) => !isConversation(r));
  // Claude's open questions are unread until opened, like its replies.
  const asked = viewQuestions().filter((q) => questionUnread(q) > 0).map((q) => q.event);
  const unreadRoots = [...conversations.filter((r) => unreadIn(r.seq) > 0), ...asked].sort((a, b) => a.seq - b.seq);
  const waiting = conversations.filter((r) => waitingOnClaude(r.seq));

  const card = (e: SessionEvent) => {
    const rest = threadOf(e.seq).slice(1);
    const latest = rest[rest.length - 1];
    const unread = unreadIn(e.seq);
    const kind = anchorKind(e);
    const by = settledBy(e.seq);
    // Settled: one line. It keeps its place in the channel, since moving
    // it would move every row below it. Claude's claim does not fold
    // away an answer the reviewer has not read.
    if (by === "human" || (by === "agent" && !unread)) {
      return h(
        "button",
        { class: `chat-card settled by-${by}${unread ? " unread" : ""}`, "data-thread": String(e.seq), title: "Open this thread", onClick: () => openChatThread(e.seq) },
        settledMark(by),
        h("span", { class: "settled-text", text: saysText(e) }),
        unread ? h("span", { class: "unread-badge", text: `${unread} new` }) : h("span", { class: "settled-count", text: kind === "global" ? "" : anchorLabel(e) }),
      );
    }
    return h(
      "div",
      { class: `chat-card${unread ? " unread" : ""}${waitingOnClaude(e.seq) ? " waiting" : ""}`, "data-thread": String(e.seq) },
      h(
        "div",
        { class: "chat-card-top" },
        h("button", {
          class: `anchor-chip ${kind}`,
          text: kind === "line" ? `↳ ${anchorLabel(e)}` : kind === "chapter" ? `§ ${anchorLabel(e)}` : kind === "item" ? `✦ ${anchorLabel(e)}` : "◎ whole change",
          title: kind === "global" ? "About the change as a whole" : "Show in review",
          disabled: kind === "global",
          onClick: () => jumpToAnchor(e),
        }),
        unread ? h("span", { class: "unread-badge", text: `${unread} new` }) : "",
        h("span", { class: "msg-time", text: ago((latest ?? e).at_ms) }),
      ),
      h(
        "button",
        { class: "chat-card-body", title: "Open this thread", onClick: () => openChatThread(e.seq) },
        h(
          "div",
          { class: "thread-line" },
          e.flag
            ? h("span", { class: `who flag ${e.flag}`, text: flagGlyph(e.flag) })
            : h("span", { class: `who ${e.from === "agent" ? "agent" : "human"}`, text: e.from === "agent" ? "claude" : "you" }),
          h("span", { class: "chat-root-text", text: saysText(e) }),
        ),
        latest
          ? h(
              "div",
              { class: "thread-line latest" },
              h("span", { class: `who ${latest.from === "agent" ? "agent" : "human"}`, text: latest.from === "agent" ? "claude" : "you" }),
              h("span", { class: "note-latest", text: saysText(latest) }),
            )
          : "",
        h(
          "div",
          { class: "chat-card-foot" },
          rest.length ? h("span", { text: `${rest.length} repl${rest.length === 1 ? "y" : "ies"}` }) : "",
          waitingOnClaude(e.seq) ? pendingNote(e.seq, "span") : "",
        ),
      ),
    );
  };

  // The channel in log order: the brief opens it, revisions and
  // Threshold's findings sit where they happened, and every thread where
  // it began.
  const items: HTMLElement[] = [];
  let pointersShown = false;
  const questions = viewQuestions();
  for (const e of state.events) {
    if (e.kind === "question") {
      const q = questions.find((x) => x.event.seq === e.seq);
      if (q) items.push(questionCard(q));
    } else if (e.kind === "brief") {
      items.push(h("div", { class: "chat-brief" }, renderBrief()));
    } else if (e.kind === "revised") {
      const what = e.restart ? "Claude re-sent this review" : `Claude revised → ${e.to ?? ""}`;
      const said = `${what}${e.note ? ` · ${e.note}` : ""}`;
      items.push(h("div", { class: `chat-divider${e.restart ? " restart" : ""}` }, h("span", { text: said, title: said })));
    } else if (e.kind === "item" && e.in_reply_to == null) {
      // One made in answer to a note is in that thread.
      const made = madeAs(e.seq);
      if (made) items.push(h("div", { class: "chat-made" }, itemCard(made)));
    } else if (e.kind === "diagnostic") {
      items.push(renderDiagnostic(e));
    } else if (e.kind === "note" && e.in_reply_to == null) {
      if (isConversation(e)) items.push(card(e));
      else if (!pointersShown && pointers.length) {
        pointersShown = true;
        items.push(renderPointers(pointers));
      }
    }
  }

  const g = openGroup();
  const inside = g && onGroupPage(g) && state.view2 === "parts" && state.groupNode ? trail(g).at(-1)!.title : null;
  const about = noteTargetFor("global") ? targetLabel(noteTargetFor("global")!) : inside ? `“${inside}”` : !g ? "the whole change" : onGroupPage(g) ? `“${g.title}”` : "this part";
  const nextUnread = () => {
    const first = unreadRoots[0];
    if (first) openChatThread(first.seq);
  };

  return h(
    "div",
    { class: "chat" },
    h(
      "div",
      { class: "chat-head" },
      h("span", { class: "thread-title", text: !g ? "Conversation" : onGroupPage(g) ? `Conversation about “${g.title}”` : "Conversation about this part" }),
      h(
        "span",
        { class: "chat-head-meta" },
        waiting.length ? h("span", { class: "thread-count waiting", text: `${waiting.length} waiting on Claude` }) : "",
        unreadRoots.length ? h("button", { class: "unread-badge button", text: `${unreadRoots.length} unread ↓`, title: "Open the first thread with new replies", onClick: nextUnread }) : "",
      ),
    ),
    renderQuestionsPanel(),
    h(
      "div",
      { class: "chat-scroll", "data-scroll": scrollKey("channel"), "data-stick": "bottom" },
      state.history.length ? renderEarlier(state.history) : "",
      g?.splitFrom && onGroupPage(g)
        ? h("div", { class: "split-from" }, "Split from ", h("button", { class: "linkish", text: `“${g.splitFrom.title}”`, onClick: () => void selectReview(g.splitFrom!) }), ". That review is set aside while you use this one.")
        : "",
      ...items,
      conversations.length ? "" : h("div", { class: "thread-empty", text: "No conversations yet. Click a line or a chapter's Comment to start one, or write below about the change as a whole." }),
    ),
    h(
      "div",
      { class: "chat-foot" },
      presencePill(),
      composer("global", `Message Claude about ${about}…`, 2, () => void submitNote("global", inside ? { chapter: inside } : {}), () => (document.activeElement as HTMLElement | null)?.blur()),
      layerPicker("global"),
    ),
  );
}

/** What was said before Claude last re-sent the review, folded into one
 *  row at the top of the channel. Read-only: a thread that still needed
 *  you was carried into the review as it stands, so nothing in here is
 *  waiting on anyone. */
function renderEarlier(history: SessionEvent[]): HTMLElement {
  const said = history.filter((e) => e.kind === "brief" || e.kind === "note" || e.kind === "reply" || e.kind === "revised" || e.kind === "verdict");
  const who = (e: SessionEvent) => (e.from === "agent" ? "claude" : e.from === "human" ? "you" : "threshold");
  const line = (e: SessionEvent): string => {
    switch (e.kind) {
      case "brief":
        return `Sent the review: ${e.title ?? ""}`;
      case "revised":
        return e.restart ? `Re-sent the review${e.note ? ` · ${e.note}` : ""}` : `Revised → ${e.to ?? ""}${e.note ? ` · ${e.note}` : ""}`;
      case "verdict":
        return `${e.verdict === "approved" ? "Approved" : "Rejected"}${e.reason ? `: ${proseText(e.reason)}` : ""}`;
      default:
        return `${e.flag ? `${flagGlyph(e.flag)} ` : ""}${e.in_reply_to != null ? "↳ " : ""}${saysText(e)}`;
    }
  };
  return h(
    "details",
    { class: "chat-pointers chat-history" },
    h("summary", { text: `Before Claude re-sent this review · ${said.length} message${said.length === 1 ? "" : "s"}` }),
    ...said.map((e) =>
      h(
        "div",
        { class: "history-row" },
        h("span", { class: `who ${e.from === "agent" ? "agent" : "human"}`, text: who(e) }),
        h("span", { class: "history-text", text: line(e) }),
        h("span", { class: "msg-time", text: ago(e.at_ms) }),
      ),
    ),
  );
}

/** Claude's flags that nobody has answered, folded into one row. They are
 *  pointers into the code, and forty of them as cards would bury every
 *  actual conversation. Answering one turns it into a card. */
function renderPointers(pointers: SessionEvent[]): HTMLElement {
  return h(
    "details",
    { class: "chat-pointers" },
    h("summary", { text: `Claude flagged ${pointers.length} line${pointers.length === 1 ? "" : "s"}` }),
    ...pointers.map((p) =>
      h(
        "div",
        { class: "pointer-row" },
        h("button", { class: `anchor-chip line`, text: `${flagGlyph(p.flag ?? "context")} ${anchorLabel(p)}`, title: "Show in review", onClick: () => jumpToAnchor(p) }),
        h("button", { class: "pointer-text", text: saysText(p), title: "Open this thread", onClick: () => openChatThread(p.seq) }),
      ),
    ),
  );
}

function renderChatThread(rootSeq: number): HTMLElement {
  const events = threadOf(rootSeq);
  const root = events[0];
  const kind = anchorKind(root);
  // Seeing it is reading it, including a reply that arrives while it is open.
  markRead(rootSeq);
  return h(
    "div",
    { class: "chat" },
    h(
      "div",
      { class: "chat-head thread" },
      h("button", { class: "btn ghost small", text: "← All", title: "Back to every conversation (Esc in the reply box)", onClick: closeChatThread }),
      h("span", { class: "chat-thread-where", text: threadAnchor(root) }),
      kind === "global" ? "" : h("button", { class: "btn ghost small", text: "Show in review", title: "Take the review pane there. Back (⌘[) returns.", onClick: () => jumpToAnchor(root) }),
      resolveButton(root, closeChatThread),
    ),
    h(
      "div",
      { class: "chat-scroll", "data-root": String(rootSeq), "data-scroll": scrollKey(`chat:${rootSeq}`), "data-stick": "bottom" },
      quoted(root) ? h("pre", { class: "chat-code", text: quoted(root)! }) : "",
      ...renderThreadMessages(root, events),
      questionLinks(root.seq),
    ),
    h("div", { class: "chat-foot" }, replyComposer(`chat:${rootSeq}`, root, events, "Reply. Enter to send, Esc for all threads.", closeChatThread)),
  );
}

function renderActionBar(): HTMLElement {
  const g = openGroup();
  if (g && onGroupPage(g)) return renderGroupActions(g);
  // A stack's page has no verdict of its own, whatever became of the stack.
  if (state.wholeStack) return h("div", { class: "action-bar" });
  const me = g?.parts.find((r) => r.path === state.activeReview);
  if (state.decided) {
    // The verdict just given, before the list has caught up with it.
    const now = g && me ? groupFor(state.reviews.map((r) => (r.path === me.path ? { ...r, decided: true, verdict: state.decided } : r)), me.path) : null;
    if (now && me) return renderPartDecided(now, now.parts.find((r) => r.path === me.path)!);
    return h("div", { class: `decided decided-${state.decided}`, text: state.decided === "approved" ? "Approved" : "Rejected" });
  }
  return h(
    "div",
    { class: "action-bar" },
    state.view2 === "item" ? h("div", { class: "item-verdict", text: "Your verdict is on the code only." }) : "",
    // Beside the verdict too: the note over the diff scrolls away.
    ...state.hidden.filter((x) => x.part === state.activeReview).map((x) => h("p", { class: "part-note bad" }, "This part starts from code no part shows. ", h("button", { class: "linkish", text: "Read it", "data-no-part": x.part, "data-at": "verdict", onClick: (e) => void openHidden(x.part, e.currentTarget as HTMLElement) }))),
    ...(g && me ? partRelations(g, me) : []),
    // Counted, not enforced: approving with a question left open is the
    // reviewer's call, and they should make it knowing the number.
    openQuestionList().length
      ? h("button", {
          class: "open-threads open-questions",
          text: `${openQuestionList().length} question${openQuestionList().length === 1 ? " is" : "s are"} waiting on your answer`,
          title: "Claude's questions you have not answered. Opens the first. You can decide without answering them.",
          onClick: () => openChatThread(openQuestionList()[0].event.seq),
        })
      : "",
    openCount()
      ? h("button", { class: "open-threads", text: `${openCount()} thread${openCount() === 1 ? " is" : "s are"} still open`, title: "Threads you have not resolved, including any Claude marked resolved. Opens the first. You can approve with threads open.", onClick: openFirstOpenThread })
      : "",
    h("input", { class: "field", placeholder: "Reason — required to reject", value: state.reason, onInput: (e) => { state.reason = (e.target as HTMLInputElement).value; } }),
    h(
      "div",
      { class: "action-row" },
      h("button", { class: "btn danger", text: "Reject", disabled: state.submitting, onClick: () => { if (state.reason.trim()) void submitDecision("rejected"); else { state.error = "A rejection needs a reason."; render(); } } }),
      h("button", { class: "btn primary", text: "Approve", disabled: state.submitting, onClick: () => void submitDecision("approved") }),
    ),
  );
}

function renderHistory(): HTMLElement {
  const rows = state.decisions
    .slice()
    .reverse()
    .map((d) =>
      h(
        "div",
        { class: "history-row" },
        h("span", { class: `verdict-badge verdict-${d.verdict}`, text: d.verdict }),
        h("span", { class: "history-time muted", text: formatTime(d.decided_at_ms) }),
        h("span", { class: "history-stats muted", text: `${d.summary.files_changed} files, +${d.summary.lines_added}/-${d.summary.lines_removed}` }),
        // Absent on entries logged before revisions were supported.
        d.source ? h("span", { class: "history-source", text: d.source === "--cached" ? "staged" : d.source }) : "",
        d.reason ? h("span", { class: "history-reason", text: d.reason }) : "",
      ),
    );
  return h(
    "div",
    { class: "history" },
    h("button", { class: "btn ghost small back-btn", text: "← Back to diff", onClick: () => { state.view = "diff"; render(); } }),
    ...(rows.length ? rows : [h("p", { class: "empty muted", text: "No decisions recorded yet." })]),
  );
}

/** The size of the diff on screen, beside what it is. */
function crumbSize(): HTMLElement | string {
  const s = state.summary;
  if (!s || state.loading) return "";
  return h(
    "span",
    { class: "crumb-size", title: `${s.files_changed} file${s.files_changed === 1 ? "" : "s"} changed` },
    ...sizeParts(s.lines_added, s.lines_removed),
  );
}

/** What a new user sees: how a review gets here, and the tour. */
function renderGettingStarted(): HTMLElement {
  const install = async (replace: boolean) => {
    state.skillBusy = true;
    state.error = null;
    render();
    try {
      state.skill = await installSkill(replace);
    } catch (e) {
      state.error = String(e);
    } finally {
      state.skillBusy = false;
      render();
    }
  };
  const skill =
    state.skill === "installed"
      ? h("p", { class: "gs-done", text: "✓ Installed in ~/.claude/skills/threshold-review" })
      : state.skill === "different"
        ? h(
            "div",
            {},
            h("p", { class: "gs-warn", text: "A different copy is already in ~/.claude/skills/threshold-review, usually an older version." }),
            h("button", { class: "btn small", text: state.skillBusy ? "Replacing…" : "Replace it with this version", disabled: state.skillBusy, onClick: () => void install(true) }),
          )
        : h("button", { class: "btn small", text: state.skillBusy ? "Installing…" : "Install for Claude Code", disabled: state.skillBusy, onClick: () => void install(false) });
  return h(
    "div",
    { class: "empty-state" },
    h(
      "div",
      { class: "getting-started" },
      h("h2", { text: "Welcome to Threshold" }),
      h("p", { class: "gs-lede", text: "Your coding agent writes a review here when it has a change for you: a brief, the diff in chapters, and flags on the lines that matter. You read it, ask about any line, and approve or reject." }),
      h(
        "ol",
        { class: "gs-steps" },
        h(
          "li",
          {},
          h("b", { text: "Give your agent the skill" }),
          h("span", { class: "gs-m", text: "Claude Code picks it up from ~/.claude/skills." }),
          skill,
          h("span", { class: "gs-alt" }, "Another agent, or rather do it yourself? ", h("button", { class: "link", text: "Show the skill files", onClick: () => void revealSkill().catch((e) => { state.error = String(e); render(); }) })),
        ),
        h("li", {}, h("b", { text: "Ask for a review" }), h("span", { class: "gs-m", text: "Say “review this in Threshold” after a change, or ask it to walk you through a colleague's PR." })),
        h("li", {}, h("b", { text: "Leave Threshold open" }), h("span", { class: "gs-m", text: "Reviews show up in the list on the left, with a notification." })),
      ),
      h("div", { class: "gs-tour" }, h("button", { class: "btn primary", text: "Take the tour", onClick: () => void startTour() }), h("span", { class: "gs-m", text: "Two minutes, on a sample review." })),
      h("p", { class: "gs-aside" }, "Just want to read a diff yourself? ", h("button", { class: "link", text: "File ▸ Open Folder… (⌘O)", onClick: () => void openFolder() })),
    ),
  );
}

/** What's new: after an upgrade, the days of the changelog not seen yet;
 *  from the Help menu, all of it. */
let whatsNewOpen: HTMLElement | null = null;
function openWhatsNew(entries: Entry[], version: string): void {
  if (whatsNewOpen || !entries.length) return;
  const close = () => {
    whatsNewOpen?.remove();
    whatsNewOpen = null;
    document.removeEventListener("keydown", onKey, true);
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); close(); }
  };
  const day = (d: string) => new Date(`${d}T12:00:00`).toLocaleDateString(undefined, { day: "numeric", month: "long", year: "numeric" });
  const auto = loadSeen().auto;
  whatsNewOpen = h(
    "div",
    { class: "modal-backdrop", onClick: (e: Event) => { if (e.target === whatsNewOpen) close(); } },
    h(
      "div",
      { class: "modal whats-new", role: "dialog", "aria-modal": "true", "aria-labelledby": "whats-new-title" },
      h("div", { class: "whats-new-head" }, h("h1", { id: "whats-new-title", text: "What's new in Threshold" }), h("span", { class: "whats-new-version", text: version })),
      h("div", { class: "whats-new-body" }, ...entries.map((e) => h("section", {}, h("h2", { text: day(e.date) }), prose(e.body, "whats-new-day")))),
      h(
        "div",
        { class: "whats-new-foot" },
        h("button", {
          class: "link",
          text: auto ? "Want to stop seeing this on every upgrade? Click here" : "Want to see this after every upgrade? Click here",
          onClick: () => { close(); openPicker(false, undefined, "whats-new"); },
        }),
        h("button", { class: "btn primary", text: "Done", onClick: close }),
      ),
    ),
  );
  document.body.append(whatsNewOpen);
  document.addEventListener("keydown", onKey, true);
  whatsNewOpen.querySelector<HTMLElement>(".btn.primary")?.focus();
}

const changes = entriesOf(changelog);
const version = getVersion().catch(() => "");

/** After an upgrade, once, unless turned off. Remembers this launch. */
async function whatsNewAtLaunch(): Promise<void> {
  const v = await version;
  if (!v) return;
  const seen = loadSeen();
  const show = atLaunch(changes, seen, v);
  saveSeen(after(changes, seen, v));
  openWhatsNew(show, v);
}

/** The tour, over a real review of the sample repo. */
async function startTour(): Promise<void> {
  if (tourRunning()) return;
  let path: string;
  try {
    path = await startSample();
  } catch (e) {
    state.error = `The sample review could not be set up: ${e}`;
    render();
    return;
  }
  await refreshReviews();
  state.view = "diff";
  const open = async () => {
    if (state.activeReview !== path) {
      const r = state.reviews.find((x) => x.path === path);
      if (r) await selectReview(r);
    }
    if (state.bundle) state.view2 = "narrative";
  };
  const toChapter = async (i: number) => {
    await open();
    state.activeChapter = i;
    render();
  };
  // The chapter holding the line flagged `flag`.
  const chapterOf = (flag: string) => {
    const note = state.events.find((e) => e.kind === "note" && e.flag === flag);
    return Math.max(0, state.bundle?.chapters.findIndex((c) => c.hunks.some((x) => x.file === note?.file)) ?? 0);
  };
  // The chapter holding the sample's answered thread.
  const threadChapter = () => {
    const note = state.events.find((e) => e.kind === "note" && e.from === "human" && e.file);
    return Math.max(0, state.bundle?.chapters.findIndex((c) => c.hunks.some((x) => x.file === note?.file)) ?? 0);
  };
  const q = (sel: string) => () => document.querySelector(sel);
  const steps: TourStep[] = [
    {
      title: "A review arrives",
      text: "This is what your agent sends you when it has a change: it shows up here, with a notification. This one is a sample, so try anything.",
      before: () => { state.showInbox = true; render(); },
      target: () => document.querySelector(`.review-open[title="${CSS.escape(path)}"]`)?.closest(".review-row") ?? null,
    },
    {
      title: "The brief",
      text: "Before any code: what the change is, what it implies, and what the agent is unsure about.",
      before: () => toChapter(0),
      target: q(".brief"),
    },
    {
      title: "Chapters, not files",
      text: "The agent cut the diff into chapters, in the order that explains it, instead of git's alphabetical order. Click one, or press ] for the next.",
      before: () => toChapter(0),
      target: q(".toc"),
    },
    {
      title: "Flags on the lines that matter",
      text: "Out of every changed line, the agent marks the few that could bite. This one can't be undone.",
      before: () => toChapter(chapterOf("caution")),
      target: q(".diff-line.flag-caution"),
    },
    {
      title: "Ask about any line",
      text: "Click any line to ask about it, and your agent answers in a thread like this one. It can revise the change while you read, too.",
      before: () => toChapter(threadChapter()),
      target: () => {
        const asked = state.events.find((e) => e.kind === "note" && e.from === "human" && e.file)?.text ?? "";
        // Compared as words: the note on screen is its Markdown rendered.
        const words = (t: string) => t.replace(/\s+/g, "");
        return [...document.querySelectorAll(".inline-note")].find((n) => !!asked && words(n.textContent ?? "").includes(words(proseText(asked)))) ?? document.querySelector(".diff-line.annotatable");
      },
    },
    {
      title: "Every hunk accounted for",
      text: "Threshold checks that every hunk is in a chapter. If the agent leaves something out, this turns red and the missing hunks get a section of their own.",
      target: q(".coverage"),
    },
    {
      title: "Your verdict",
      text: "Approve, or reject with a reason. The verdict names the exact diff you read, so the agent can tell if the code has moved since.",
      target: q(".action-bar"),
    },
  ];
  runTour(steps, async () => {
    // Done or skipped, the sample leaves the inbox: it was never waiting.
    state.reviews = await setArchived(path, true).catch(() => state.reviews);
    render();
  });
}

/** A thread can turn "not picked up" with nothing new in the log, just
 *  time passing: render again when the next one is due. */
let unseenTimer: ReturnType<typeof setTimeout> | null = null;
function scheduleUnseen(): void {
  if (unseenTimer) clearTimeout(unseenTimer);
  unseenTimer = null;
  const now = Date.now();
  const presence = openPresence();
  // "Stopped listening 4 min ago" counts up by itself.
  let due = presence && !presence.listening && presence.left_at_ms ? now + 60_000 : unseenDue(state.events, now, presence);
  // A Wake turns to "nothing started listening" after a minute.
  const woke = state.activeReview ? wake.at.get(state.activeReview) : undefined;
  if (woke != null && now - woke < WAKE_WAIT_MS) due = Math.min(due ?? Infinity, woke + WAKE_WAIT_MS);
  if (due != null) unseenTimer = setTimeout(() => { unseenTimer = null; render(); }, Math.max(250, due - now + 50));
}

function render(): void {
  drawnThisRender.clear();
  // It is how one page is being read, and ends with it.
  if (state.view2 !== "item") state.itemFull = false;
  const header = h(
    "header",
    { class: "bar" },
    h("div", { class: "brand" }, h("span", { class: "brand-mark" }), h("span", { class: "brand-name", text: "Threshold" })),
    state.activeReview || state.wholeStack
      ? h(
          "div",
          { class: "crumb" },
          ...crumbTitle(),
          state.repoPath ? h("span", { class: "crumb-repo", text: state.repos.length ? reposLabel(state.repos.map((r) => r.name)) : state.repoPath.split("/").pop() ?? "" }) : "",
          crumbSize(),
        )
      : state.repoPath
        ? h("div", { class: "crumb" }, h("div", { class: "repo-path muted", text: state.repoPath }), crumbSize())
        : "",
    // Working tree, staged and the revision field are for reading a repo
    // yourself (File ▸ Open Folder…). Inside an agent's review they would
    // only swap out the diff the review is about.
    state.repoPath && !state.activeReview && !state.wholeStack
      ? h(
          "div",
          { class: "toggle-group" },
          h("button", { class: `toggle-btn${!state.staged && !state.revision ? " active" : ""}`, text: "Working tree", onClick: () => void toggleStaged(false) }),
          h("button", { class: `toggle-btn${state.staged && !state.revision ? " active" : ""}`, text: "Staged", onClick: () => void toggleStaged(true) }),
        )
      : "",
    state.repoPath && !state.activeReview && !state.wholeStack
      ? h("input", {
          class: `field rev-field${state.revision ? " active" : ""}`,
          placeholder: "revision, e.g. main...HEAD",
          title: "Diff a revision instead of the working tree — a branch, a range, or a commit",
          value: state.revision,
          // Applied on Enter or blur rather than on every keystroke: a
          // half-typed spec is a git error, and running one per character
          // would fill the error banner while the user is still typing.
          onKeyDown: (e) => {
            if ((e as KeyboardEvent).key === "Enter") void applyRevision((e.target as HTMLInputElement).value.trim());
          },
          onBlur: (e) => void applyRevision((e.target as HTMLInputElement).value.trim()),
        })
      : "",
    state.repoPath ? h("button", { class: "btn ghost small", text: "↻", title: "Refresh", onClick: refresh }) : "",
    // The way back. Collapsing the inbox on entering a review reclaimed
    // the width the diff needed, but left no visible exit — so this reads
    // as a back control while inside a review, not just a toggle.
    h("button", {
      class: `btn ghost small${state.showInbox ? " on" : ""}`,
      text: `${state.activeReview && !state.showInbox ? "← " : ""}Reviews${waitingCount() ? ` ${waitingCount()}` : ""}`,
      title: state.activeReview && !state.showInbox ? "Back to all reviews (Esc)" : "Show or hide the review inbox",
      onClick: () => { state.showInbox = !state.showInbox; render(); },
    }),
    // Only when there is one. Everything comes back where it was, so the
    // restart costs a second, and not taking it leaves an old build running.
    state.update
      ? h("button", {
          class: "btn small update-btn",
          text: "Update ready · Restart",
          title: `${state.update.commit} ${state.update.subject}\nRestarts Threshold into the new build. Everything comes back where it was.`,
          onClick: () => void restartForUpdate().catch((e) => { state.error = String(e); render(); }),
        })
      : "",
    h("button", { class: "btn ghost small", text: "History", onClick: openHistory }),
    // Named, when phone access is on, so the name the phone will show is
    // on the desk too.
    h(
      "button",
      { class: `btn ghost small phone-btn${state.view === "phone" ? " on" : ""}`, title: "Reach this Mac's reviews from your phone", onClick: () => void openPhone() },
      state.phone?.machine && state.phone.enabled ? h("span", { class: "phone-dot", style: `background: ${state.phone.machine.color}` }) : "",
      state.phone?.machine && state.phone.enabled ? `Phone · ${state.phone.machine.name}` : "Phone",
    ),
  );

  let body: HTMLElement;
  const group = openGroup();
  const partsPage = !!group && onGroupPage(group) && state.view2 === "parts";
  const made = state.view2 === "item" ? openItem() : null;
  // Pages that aren't the diff, so need none.
  const ownPage = partsPage || !!made;
  if (state.view === "history") {
    body = renderHistory();
  } else if (state.view === "phone") {
    body = renderPhone();
  } else if (!state.repoPath && !ownPage) {
    // An empty screen is a place to say what to do next. Which thing to
    // say depends on whether anything is actually waiting.
    // Until a real review has ever arrived, that is how to get one.
    const waiting = waitingCount();
    body = !waiting && !state.reviews.some((r) => !isSample(r.path))
      ? renderGettingStarted()
      : h(
          "div",
          { class: "empty-state muted" },
          waiting
            ? h("div", {}, h("p", { text: `${waiting} review${waiting === 1 ? "" : "s"} waiting on you.` }), h("p", { class: "muted", text: "Pick one on the left." }))
            : h("div", {}, h("p", { text: "Nothing waiting." }), h("p", { class: "muted", text: "Your agent puts reviews in ~/.threshold/reviews." })),
        );
  } else if ((!state.summary || state.files.length === 0) && !ownPage) {
    const what = state.revision ? `changes in ${state.revision}` : state.staged ? "staged changes" : "working-tree changes";
    body = h("div", { class: "empty-state muted", text: state.loading ? "Loading…" : `No ${what}.` });
  } else {
    body = h(
      "div",
      { class: "shell" },
      // Evidence left, argument right. The rail carries the agent's case,
      // the conversation, and — pinned at its foot — the facts and
      // the decision, so those two are read together.
      //
      // Without a session there is no argument and no conversation, so the
      // rail would be 340px of empty column. It is dropped entirely and
      // the same two things become a footer under the diff, which is the
      // shape this screen had before an agent was ever involved.
      state.session || group
        ? h(
            "div",
            { class: `layout${made && state.itemFull ? " item-full" : ""}` },
            h(
              "div",
              { class: "main-col" },
              renderFind(),
              // The navigator swaps with the view: files have a file
              // list, the narrative has a table of contents. Same slot,
              // same job — know where you are, jump somewhere else.
              // In a group, both unfold inside its outline.
              group ? renderGroupOutline(group) : onNarrative() ? renderToc() : renderFileList(),
              h("div", { class: "reading" }, renderGroupNotes(group), renderDrift(), renderModeBar(), partsPage ? renderGroupPage(group) : made ? renderItemPage(made) : state.view2 === "narrative" ? renderNarrative() : renderDiffView()),
              // Inside the review pane, so it covers the code and not the
              // conversation beside it.
              renderThreadModal(),
              renderSplitDialog(),
              renderAskDialog(),
            ),
            h(
              "div",
              { class: "rail" },
              state.session ? renderChat() : h("div", { class: "chat" }, h("div", { class: "chat-scroll" }, h("div", { class: "thread-empty", text: "Each part has its own conversation. Open one to write to Claude about it." }))),
              // Of everything together, so only while that is on screen.
              state.summary && !partsPage ? renderFacts(state.summary) : "",
              renderActionBar(),
            ),
          )
        : h(
            "div",
            { class: "solo" },
            h("div", { class: "main-col" }, renderFind(), renderFileList(), h("div", { class: "reading" }, renderDrift(), renderDiffView())),
            h("div", { class: "footer" }, state.summary ? renderFacts(state.summary) : "", renderActionBar()),
          ),
    );
  }

  // Replacing a textarea mid-composition cancels it and drops what was
  // being entered, so a render waits for the input method to finish.
  if (drafts.composing) {
    renderWaiting = true;
    return;
  }
  renderWaiting = false;
  // The only place the DOM is replaced, so the only place anything has to
  // be carried across it: scroll by key (scroll.ts) and unsent text with
  // its cursor (drafts.ts).
  const regions = () => document.querySelectorAll<HTMLElement>("[data-scroll]");
  const fields = () => document.querySelectorAll<HTMLTextAreaElement>("[data-draft]");
  scroll.capture(regions());
  const active = document.activeElement as HTMLTextAreaElement | null;
  drafts.capture(fields(), active?.dataset?.draft ? active : null);
  app.replaceChildren(
    header,
    state.error ? h("div", { class: "error", text: state.error }) : "",
    // The inbox sits outside the review, because it outlives any one of
    // them and must be reachable whatever is on screen.
    h("div", { class: "workspace" }, state.showInbox ? renderInbox() : "", h("div", { class: "workspace-main" }, body)),
    renderToasts(),
    renderCommitView(),
    renderCodeView(),
    renderLightbox(),
    renderAskMenu(),
  );
  // A file opened at a line opens with that line in view, once.
  if (state.codeView && !state.codeView.placed) {
    const cited = document.querySelector<HTMLElement>(".code-modal .code-cited");
    if (cited || (state.codeView.line === null && Array.isArray(state.fileText.get(contextKey(state.codeView.file))))) {
      state.codeView.placed = true;
      cited?.scrollIntoView({ block: "center" });
      const pane = cited?.closest<HTMLElement>("[data-scroll]");
      if (pane) scroll.record(pane);
    }
  }
  drawOutlineLines();
  placeAskMenu();
  frameSpace.disconnect();
  const space = document.querySelector(".item-frame");
  if (space) frameSpace.observe(space);
  placeFrame();
  if (cardFor && !cardFor.isConnected) hideCard();
  scroll.restore(regions());
  landUnread();
  drafts.restore(fields());
  // A full-size image takes the keyboard, so Tab doesn't wander behind it.
  if (state.lightbox && !document.activeElement?.closest(".lightbox")) document.querySelector<HTMLElement>(".lightbox-close")?.focus();
  else if ((state.commitView || state.codeView) && !document.activeElement?.closest(".commit-modal")) document.querySelector<HTMLElement>(".commit-close")?.focus();
  spy();
  persistUi();
  scheduleUnseen();
}

/** A thread opened for its new replies starts at the "New" rule above
 *  the first of them, the end of the message before it showing above,
 *  so the reader sees where they left off. Remembered like any scroll, so it stays put. */
function landUnread(): void {
  const to = state.landOn;
  if (!to) return;
  state.landOn = null;
  const pane = [...document.querySelectorAll<HTMLElement>("[data-scroll]")].find((el) => el.dataset.scroll === to.key);
  const at = pane?.querySelector<HTMLElement>(`.msg-new[data-new-at="${to.seq}"]`) ?? pane?.querySelector<HTMLElement>(`.msg[data-seq="${to.seq}"]`);
  if (!pane || !at) return;
  // The whole thread is new, a question included: from its top.
  const align = () => {
    if (pane.querySelector(".msg") === at) pane.scrollTop = 0;
    else pane.scrollTop += at.getBoundingClientRect().top - pane.getBoundingClientRect().top - 48;
    scroll.record(pane);
    return pane.scrollTop;
  };
  const landed = align();
  // An image above it that hasn't loaded yet would push it down when it
  // does. Align again then, unless the reader has scrolled since.
  for (const img of pane.querySelectorAll<HTMLImageElement>("img")) {
    if (img.complete) continue;
    img.addEventListener("load", () => { if (at.isConnected && Math.abs(pane.scrollTop - landed) < 2) align(); }, { once: true });
  }
}

async function init(): Promise<void> {
  // The title bar follows the theme's light or dark appearance, not
  // macOS's, so a Light window on a dark Mac does not wear a dark frame.
  const themeChosen = initTheme((t) => {
    try { void getCurrentWindow().setTheme(isDark(t) ? "dark" : "light").catch(() => {}); } catch { /* no native window */ }
  });
  await listen("open-settings", () => openPicker(false));
  await listen<{ base: string; name: string; part: string | null }>("page-link", (e) => followPageLink(e.payload));
  await listen("open-folder", () => void openFolder());
  await listen("find", () => openFind());
  await listen("start-tour", () => void startTour());
  await listen("whats-new", () => void version.then((v) => openWhatsNew(changes, v)));
  window.addEventListener("threshold:tour", () => void startTour());
  state.skill = await skillStatus().catch(() => null);
  render();
  // The window starts hidden so it never shows before the theme is on.
  try { void getCurrentWindow().show().catch(() => {}); } catch { /* no native window */ }
  state.phone = await phoneStatus().catch(() => null);
  // Asked now and every half minute: a build lands after a commit, and
  // the app is meant to be left open.
  const checkUpdate = async () => {
    const u = await updateReady().catch(() => null);
    if ((u?.commit ?? null) !== (state.update?.commit ?? null)) { state.update = u; render(); }
  };
  void checkUpdate();
  setInterval(() => void checkUpdate(), 30_000);
  void listen("update-ready", () => void checkUpdate());
  state.place = await loadPlace();
  state.place.read ??= {};
  await initNotifications();
  // Asked after the plugin's own prompt; the answer can arrive a moment
  // later, so it is asked again the first time it matters.
  state.native = await nativeNotifications().catch(() => false);
  await refreshReviews();
  state.waitingSeen = waitingCount();
  // Per-review event counts, so an update to a review you are not
  // reading can be told apart from one you are. Only what the agent and
  // the reviewer wrote: Threshold checks reviews in the background, and
  // its pin and diagnostics are for the agent, not news for you.
  state.seenEvents = new Map(state.reviews.map((r) => [r.path, r.spoken]));

  // Both listeners are registered unconditionally, before anything else.
  // They used to be set up only when the app was launched with --session,
  // so a review opened from the inbox never received updates at all — the
  // view just sat there while the agent wrote to the file.
  await listen<number>("inbox-changed", () => {
    void (async () => {
      const seen = state.seenEvents;
      const knew = new Set(seen.keys());
      await refreshReviews();

      for (const r of state.reviews) {
        const before = seen.get(r.path);
        if (!knew.has(r.path)) {
          // Brand new, provided it is not simply the first time we have
          // looked: an empty log gets a title once its brief lands.
          // A group says so once, for all its parts.
          if (r.spoken > 0 && !(r.in_group && !knew.has(r.in_group))) toast("New review", r.group ? `${r.title} (${r.group.reviews.length} parts)` : r.title, { review: r.path, thread: null });
        } else if (before != null && r.spoken > before && r.path !== state.activeReview) {
          // Updated while you were elsewhere. The open review is covered
          // by session-changed, which can say what actually arrived.
          toast("Review updated", r.title, { review: r.path, thread: null });
        }
        seen.set(r.path, r.spoken);
      }
      for (const p of knew) if (!state.reviews.some((r) => r.path === p)) seen.delete(p);

      state.waitingSeen = waitingCount();
    })();
  });

  // Only an unpinned review can drift, and only it emits this.
  await listen<string>("diff-drifted", (e) => {
    // Compared against what is actually on screen rather than trusted
    // outright: the backend reports every change it sees, including ones
    // this window has already reloaded past.
    if (e.payload !== state.digest) {
      state.drifted = true;
      render();
    }
  });

  // A notification clicked, native or in-app.
  await listen<NotificationTarget>("notification-open", (e) => void openTarget(e.payload));

  await listen<number>("session-changed", () => {
    void (async () => {
      const lastSeen = state.events.reduce((m, e) => Math.max(m, e.seq), 0);
      const review = state.activeReview;
      await refreshEvents();
      const fresh = state.events.filter((e) => e.seq > lastSeen);
      if (!fresh.length) return;
      if (!state.native) state.native = await nativeNotifications().catch(() => false);

      // One notification per thread Claude spoke in, saying what it said
      // and where, so the banner alone is enough to decide whether to look.
      // Deliberately not diagnostics: those are Threshold talking to the
      // agent, and notifying on everything makes an app worth muting.
      const spoken = fresh.filter((e) => e.from === "agent" && (e.kind === "reply" || (e.kind === "note" && !e.flag)));
      const byThread = new Map<number, SessionEvent>();
      for (const e of spoken) byThread.set(rootOf(e), e);
      const looking = document.hasFocus() ? visibleThreads() : new Set<number>();
      const threads = [...byThread].filter(([root]) => !looking.has(root));
      for (const [root, e] of threads.slice(0, 3)) {
        const r = state.events.find((x) => x.seq === root);
        toast("Claude replied", saysText(e).slice(0, 240), { review, thread: root }, r ? threadAnchor(r) : null);
      }
      if (threads.length > 3) {
        toast(`Claude replied in ${threads.length - 3} more threads`, "Open the conversation to read them.", { review, thread: null });
      }

      // So is something it made, in a thread or not.
      for (const e of fresh.filter((x) => x.from === "agent" && x.kind === "item").slice(0, 3)) {
        const made = itemOf(items(), e.seq);
        if (made && !(document.hasFocus() && state.view2 === "item" && state.item.id === made.id)) toast(`Claude made “${made.title}”`, itemKindLine(made), { review, thread: rootOf(e) === e.seq ? null : rootOf(e), item: made.id });
      }

      // A new question is news of its own, named the way the reviewer
      // will see it in the list.
      const asked = fresh.filter((e) => e.from === "agent" && e.kind === "question" && !looking.has(e.seq));
      const numbered = viewQuestions();
      for (const e of asked.slice(0, 3)) {
        const q = numbered.find((x) => x.event.seq === e.seq);
        toast(`Claude asks ${q ? qName(q) : "a question"}`, e.title ?? "", { review, thread: e.seq });
      }

      const revised = fresh.find((e) => e.kind === "revised");
      if (revised) toast(revised.restart ? "Claude re-sent the review" : "Claude revised the change", revised.note ?? revised.to ?? "", { review, thread: null });
      if (revised?.to) {
        state.revision = revised.to;
        // Reloaded under the reader, not over them: same file, same view,
        // same chapter, and each pane's scroll kept where the page still
        // exists.
        if (state.repoPath) await loadFor(state.repoPath, true);
      } else if (fresh.some((e) => e.kind === "bundle" && e.from === "agent") && state.repoPath) {
        // A corrected narrative at the same revision. Without a reload the
        // reader keeps the old bundle's chapters and coverage, so a fixed
        // bundle still reads as incomplete.
        await loadFor(state.repoPath, true);
      }
    })();
  });

  const [argRepo, revision, session] = await Promise.all([initialRepo(), initialRevision(), hasSession()]);
  state.session = session;
  if (session) {
    state.events = visibleEvents(await sessionEvents());
    // A review launched with --session is as open as one picked from the
    // list; without this it had no title in the header and no way back.
    state.activeReview = await activeReview();
  }

  // Revision, like repo, belongs to the review rather than to argv. The
  // backend already derives it; the frontend was still reading the
  // command line and so diffed the working tree instead of the revision
  // the review is actually about.
  const fromLog = [...state.events].reverse().find((e) => e.revision)?.revision ?? null;
  const chosen = revision ?? fromLog;
  if (chosen) state.revision = chosen;

  // A review's repo belongs to the review. Falling back to argv left a
  // directly launched review with nothing to diff, so it opened on the
  // inbox as though no review had been named at all.
  const repo = argRepo ?? (session ? await reviewRepo() : null);
  // Launched straight into a review: same reasoning as selecting one.
  if (session) state.showInbox = false;

  await loadWakeSetting();
  await loadLabSetting();
  window.addEventListener("threshold:lab-setting", () => void loadLabSetting().then(render));
  window.addEventListener("threshold:wake-setting", () => void loadWakeSetting().then(render));
  await reopen(session, repo);
  // Then the screen and panes as they were left. After the review, since
  // selecting one tucks the list away.
  const ui = state.place.ui ?? {};
  if (!session && ui.show_inbox != null) state.showInbox = ui.show_inbox;
  state.deletedOpen = !!ui.deleted_open;
  restored = true;
  if (ui.view === "history") await openHistory();
  else if (ui.view === "phone") await openPhone();
  else render();
  // First open: ask, over the app as it now looks.
  if (!themeChosen) openPicker(true, (tour) => { if (tour) void startTour(); });
  // A first launch has the picker and the tour; this only remembers it.
  void whatsNewAtLaunch();
}

/** Put back whatever was being read: the review named at launch, else a
 *  folder opened by hand if that was last, else the last review. */
async function reopen(session: boolean, repo: string | null): Promise<void> {
  const layer = state.reviews.find((r) => r.path === state.place.ui?.stack);
  const stack = layer && groupFor(state.reviews, layer.path);
  if (!session && !repo && stack && !stack.own) {
    await enterWholeStack(stack);
    return;
  }
  const folder = state.place.ui?.folder;
  if (!session && !repo && folder?.repo) {
    state.staged = folder.staged;
    state.revision = folder.revision;
    await loadFor(folder.repo);
    return;
  }
  if (!session && state.place.review) {
    const last = state.reviews.find((r) => r.path === state.place.review);
    if (last) { await selectReview(last); return; }
  }
  if (state.activeReview) {
    scroll.load(`${state.activeReview}|`, state.place.scroll[state.activeReview]);
    state.activeChapter = state.place.chapter[state.activeReview] ?? 0;
    const m = state.place.mode[state.activeReview];
    if (m === "files" || m === "narrative") state.view2 = m;
    const g = openGroup();
    if (g && onGroupPage(g)) state.view2 = "parts";
    void refreshApart();
  }
  if (repo) await loadFor(repo);
}

let spyFrame = 0;
window.addEventListener("resize", () => drawOutlineLines());

// Scrolling is continuous; writing on every pixel is not. Persist once
// things have settled instead.
let scrollTimer: number | undefined;
document.addEventListener(
  "scroll",
  (e) => {
    const el = e.target as HTMLElement | null;
    if (!el?.dataset?.scroll) return;
    // Remembered at once, so a render a moment later restores this and
    // not the position before it; persisted once scrolling settles.
    scroll.record(el);
    clearTimeout(scrollTimer);
    scrollTimer = window.setTimeout(() => rememberPlace(), 400);
    // Once a frame at most, however many scroll events arrive in it.
    if (el.classList.contains("diff-view") && !spyFrame) {
      spyFrame = requestAnimationFrame(() => { spyFrame = 0; spy(); });
    }
  },
  true,
);

// Chapter navigation from the keyboard: a review is a sequential read,
// and reaching for the mouse between every chapter is friction.
/** Every link in the app, however it is activated: a click, a click
 *  with a key held, Enter (which arrives as a click) or a middle click.
 *  None of them may navigate the window, since that would replace
 *  Threshold itself with the link's page. A web or mail link goes to the
 *  system browser instead. The native side refuses the navigation too
 *  (src-tauri/src/links.rs), for whatever gets past this. */
const opened = new OpenOnce();
function onLinkEvent(e: MouseEvent): void {
  const a = e.target instanceof Element ? e.target.closest<HTMLElement>("a[href]") : null;
  if (!a) return;
  e.preventDefault();
  if (!activates(e)) return;
  // A cited commit opens here, over the review.
  if (a.dataset.cite === "commit") {
    void openCommit(a.dataset.hash ?? "", a);
    return;
  }
  // A file or a definition: its line in the change, or the file to read.
  if (a.dataset.cite === "file" || a.dataset.cite === "def") {
    openCode(a.dataset.file ?? "", a.dataset.line ? Number(a.dataset.line) : null, a);
    return;
  }
  const act = linkAction(a.getAttribute("href"));
  if (act.kind !== "open" || !opened.allow(act.url, performance.now())) return;
  void openExternal(act.url).catch((err) => { state.error = String(err); render(); });
}
document.addEventListener("click", onLinkEvent);
document.addEventListener("auxclick", onLinkEvent);

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && state.confirmDelete) {
    e.preventDefault();
    cancelDelete();
    return;
  }
  // The full-size view's keys are lightboxKeys, which runs first.
  if (state.lightbox) return;
  if (state.commitView || state.codeView) {
    if (e.key === "Escape") {
      e.preventDefault();
      if (state.codeView) closeCode();
      else closeCommit();
    } else if (e.key === "Tab") {
      const box = document.querySelector<HTMLElement>(".commit-modal");
      if (box) trapTab(e, box);
    }
    return;
  }
  // ⌘S finds in the review. The menu item has the same shortcut, which
  // the Mac app gets first; this is for wherever it doesn't.
  if ((e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && !e.isComposing && e.key.toLowerCase() === "s") {
    e.preventDefault();
    openFind();
    return;
  }
  if (state.askMenu && askMenuKeys(e)) return;
  if (askOpen()) {
    const box = document.querySelector<HTMLElement>(".ask-dialog");
    if (e.key === "Escape") { e.preventDefault(); closeAsk(); return; }
    if (e.key === "Tab" && box) { trapTab(e, box); return; }
  }
  if (e.key === "Escape" && splitOpen()) {
    e.preventDefault();
    closeSplit();
    return;
  }
  const splitBox = splitOpen() ? document.querySelector<HTMLElement>(".split-dialog") : null;
  if (e.key === "Tab" && splitBox) {
    trapTab(e, splitBox);
    return;
  }
  if (e.key === "Escape" && state.openThread != null) {
    e.preventDefault();
    closeThread();
    return;
  }
  if (e.key === "Escape" && state.itemFull) {
    e.preventDefault();
    state.itemFull = false;
    render();
    return;
  }
  // Back and forward in the review pane, as in a browser or an editor.
  if ((e.metaKey || e.ctrlKey) && (e.key === "[" || e.key === "]")) {
    e.preventDefault();
    if (e.key === "[") navBack();
    else navForward();
    return;
  }
  const inField = (e.target as HTMLElement | null)?.tagName?.match(/INPUT|TEXTAREA/);
  if (inField) return;
  if (e.key === "Escape" && state.activeReview && !state.showInbox) {
    e.preventDefault();
    state.showInbox = true;
    render();
    return;
  }
  if (e.key === "]") { e.preventDefault(); stepChapter(1); }
  if (!state.bundle) return;
  if (e.key === "[") { e.preventDefault(); stepChapter(-1); }
});

// The mouse's own back and forward buttons, over the review pane only: the
// chat pane has no history for them to undo.
window.addEventListener("mouseup", (e) => {
  if (e.button !== 3 && e.button !== 4) return;
  if (!(e.target as HTMLElement | null)?.closest?.(".main-col")) return;
  e.preventDefault();
  if (e.button === 3) navBack();
  else navForward();
});

addEventListener("resize", placeFrame);
// A click in a page's frame is never seen here, only that focus went.
addEventListener("blur", () => {
  if (state.askMenu && frameHasFocus()) closeAskMenu();
});
document.addEventListener("contextmenu", onContextMenu);
document.addEventListener("mousedown", () => { pressed = selectionNow() ?? { text: "", rects: [] }; }, true);
document.addEventListener("keydown", () => { pressed = null; }, true);
document.addEventListener("mousedown", (e) => {
  if (!state.askMenu || (e.target as HTMLElement | null)?.closest?.(".ask-menu")) return;
  state.askMenu = null;
  document.querySelector(".ask-menu")?.remove();
});

void init();
