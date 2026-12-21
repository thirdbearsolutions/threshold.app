import { test } from "node:test";
import assert from "node:assert/strict";
import type { SessionEvent } from "./api.ts";
import { askedFor, askRequest, clock, formLabel, hasScript, itemOf, itemsOf, lineOf, notesOn, parseTable, pendingAsks, spotLabel } from "./alongside.ts";

const ev = (seq: number, from: string, kind: string, more: object = {}) => ({ seq, at_ms: seq, from, revision: null, kind, ...more }) as unknown as SessionEvent;
const item = (seq: number, title: string, more: object = {}) => ev(seq, "agent", "item", { title, files: [{ name: "a.md", path: "/x", size: 1 }], ...more });
import { ackOf, splitAtRestart } from "./threads.ts";

test("versions of one thing are one item, under its first name, and a new version starts unmarked", () => {
  const events = [
    item(1, "How it fits", { label: "Explainer", chapter: "One" }),
    ev(2, "human", "itemmark", { item: 1, mark: "ok" }),
    item(3, "Timing"),
    item(4, "How it fits now", { replaces: 1 }),
    item(5, "Not a version", { replaces: 99 }),
    ev(6, "human", "itemmark", { item: 3, mark: "concern" }),
    ev(7, "agent", "item", { title: "Empty", files: [] }),
  ];
  const items = itemsOf(events);
  assert.deepEqual(items.map((i) => [i.id, i.title, i.mark, i.chapter]), [[1, "How it fits now", null, "One"], [3, "Timing", "concern", null], [5, "Not a version", null, null]]);
  assert.equal(itemOf(items, 4)?.id, 1);
  assert.equal(itemOf(items, 2), null);
});

test("an item is out of date once the change it was made for has been revised", () => {
  const pin = (seq: number, digest: string) => ev(seq, "threshold", "pinned", { head: `head-${digest}`, digest });
  const before = [ev(1, "agent", "brief"), item(2, "A"), pin(3, "d1")];
  assert.deepEqual([itemsOf(before)[0].stale, itemsOf(before)[0].madeFor], [false, "head-d1"], "pinned a moment after it was sent");
  const revised = [...before, ev(4, "agent", "revised", { to: "main...HEAD" })];
  assert.equal(itemsOf(revised)[0].stale, true);
  assert.equal(itemsOf([...revised, pin(5, "d2")])[0].stale, true);
  assert.equal(itemsOf([...revised, pin(5, "d1")])[0].stale, false, "the same diff again");
  const after = itemsOf([...revised, pin(5, "d2"), item(6, "B")]);
  assert.deepEqual([after[1].stale, after[1].madeFor], [false, "head-d2"]);
});

test("a re-send loses nothing about what was made before it", () => {
  const pin = (seq: number) => ev(seq, "threshold", "pinned", { head: "h1", digest: "d1" });
  const all = [ev(1, "agent", "brief"), pin(2), ev(3, "human", "note", { text: "Make…", ask: "Lab", chapter: "One" }), item(4, "A", { in_reply_to: 3 }), ev(5, "human", "resolved", { thread: 3 }), ev(6, "agent", "revised", { to: "x", restart: true }), ev(7, "agent", "brief"), pin(8)];
  const { view, history } = splitAtRestart(all);
  assert.ok(history.length, "the note that asked is history");
  const [it] = itemsOf([...history, ...view].sort((a, b) => a.seq - b.seq));
  assert.deepEqual([it.chapter, it.madeFor, it.stale], ["One", "h1", false]);
});

test("a request is waiting until something made answers it or the reviewer settles it", () => {
  const ask = ev(1, "human", "note", { text: "Make…", ask: "Lab" });
  assert.deepEqual(pendingAsks([ask]).map((e) => e.seq), [1]);
  const said = [ask, ev(2, "agent", "reply", { text: "On it", in_reply_to: 1 })];
  assert.deepEqual(pendingAsks(said).map((e) => e.seq), [1], "saying so isn't making it");
  assert.deepEqual(pendingAsks([...said, item(3, "It", { in_reply_to: 2 })]), []);
  assert.deepEqual(pendingAsks([ask, ev(2, "human", "resolved", { thread: 1 })]), []);
  const again = [ask, item(2, "It", { in_reply_to: 1 }), ev(3, "human", "note", { text: "Again", ask: "New version", in_reply_to: 2 })];
  assert.deepEqual(pendingAsks(again).map((e) => e.seq), [3], "a second request in the same thread");
  const two = [ask, ev(2, "human", "note", { text: "And…", ask: "Proof", in_reply_to: 1 }), item(3, "It", { in_reply_to: 1 })];
  assert.deepEqual(pendingAsks(two).map((e) => e.seq), [2], "one made for the first doesn't answer the second");
  assert.deepEqual([ackOf(two, 1), ackOf(two, 2)], ["done", null]);
  assert.deepEqual(pendingAsks([...two, item(4, "That", { in_reply_to: 2 })]), []);
});

test("a note on an item follows its line into the next version, or is said to be gone", () => {
  const events = [item(1, "A"), ev(2, "human", "note", { text: "?", on: { item: 1, file: "a.md", line: 2, content: "two" } }), item(3, "A", { replaces: 1 }), ev(4, "human", "note", { text: "elsewhere" })];
  const it = itemsOf(events)[0];
  const notes = notesOn(events, it);
  assert.deepEqual(notes.map((n) => n.seq), [2]);
  assert.equal(lineOf(notes[0].on!, 3, ["zero", "one", "two"]), 3);
  assert.equal(lineOf(notes[0].on!, 3, ["one"]), null);
  assert.equal(lineOf(notes[0].on!, 1, ["changed"]), 2, "on the version it was written about, the line it names");
});

test("a table's rows keep the line they start on", () => {
  assert.deepEqual(parseTable('a,b\r\n"x, ""y""","two\nlines"\n\n1,\n', ","), [
    { cells: ["a", "b"], line: 1 },
    { cells: ['x, "y"', "two\nlines"], line: 2 },
    { cells: ["1", ""], line: 5 },
  ]);
  assert.deepEqual(parseTable("a\tb", "\t"), [{ cells: ["a", "b"], line: 1 }]);
  assert.deepEqual(parseTable("", ","), []);
});

test("a page with script in it is told from one without", () => {
  assert.equal(hasScript('<p>x</p><SCRIPT src="a.js"></SCRIPT>'), true);
  assert.equal(hasScript("<!-- <script>no</script> --><p>a scripted thing</p>"), false);
});

test("what it is made of, and where in it, in words", () => {
  assert.equal(formLabel([{ name: "run.webm" }]), "video");
  assert.equal(formLabel([{ name: "a" }, { name: "b" }]), "2 files");
  assert.equal(clock(65.9), "1:05");
  assert.equal(spotLabel({ item: 1, file: "run.webm", at: 5 }), "run.webm at 0:05");
  assert.equal(spotLabel({ item: 1, file: "t.csv", line: 3 }), "t.csv:3");
});

test("the request says what it is about, what was added, and how to hand it over", () => {
  const t = askRequest("explain", { name: "src/a.ts:12", quote: "one\ntwo" }, "  for someone new \n");
  assert.match(t, /^\*\*Make something that explains this/);
  assert.match(t, /About: src\/a\.ts:12, this part:\n\n> one\n> two\n\nfor someone new\n\nKeep it out of the change itself\. Hand it over with `threshold-log add`, in reply to this note\.$/);
  assert.equal(askedFor(t), "for someone new");
  assert.equal(askedFor(askRequest("try", { name: "a" }, "one\n\n> two", 3)), "one\n\n> two");
  assert.equal(askedFor(askRequest("show", { name: "a", quote: "x" }, "")), "");
  assert.equal(askedFor("Something else entirely"), "Something else entirely");
  assert.match(askRequest("again", { name: "“A”" }, "", 7), /with `"replaces":7`\.$/);
  assert.doesNotMatch(askRequest("show", { name: "the change" }, ""), /\n\n\n/);
});
