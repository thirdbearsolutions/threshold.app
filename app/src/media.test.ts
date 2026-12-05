import { test } from "node:test";
import assert from "node:assert/strict";
import { attachmentsLabel, brokenLabel, stepIndex } from "./media.ts";

const a = (media_type: string) => ({ path: "/r.assets/x", media_type });

test("a message's attachments are named by kind and count", () => {
  assert.equal(attachmentsLabel(undefined), "");
  assert.equal(attachmentsLabel([]), "");
  assert.equal(attachmentsLabel([a("image/png")]), "🖼 1 image");
  assert.equal(attachmentsLabel([a("image/png"), a("image/gif")]), "🖼 2 images");
  assert.equal(attachmentsLabel([a("video/mp4")]), "🎞 1 video");
  assert.equal(attachmentsLabel([a("video/webm"), a("image/png"), a("video/mp4")]), "🖼 1 image and 2 videos");
});

test("stepping through attachments wraps at both ends", () => {
  assert.equal(stepIndex(0, 3, 1), 1);
  assert.equal(stepIndex(2, 3, 1), 0);
  assert.equal(stepIndex(0, 3, -1), 2);
  assert.equal(stepIndex(0, 1, 1), 0);
  assert.equal(stepIndex(0, 0, 1), 0);
});

test("a broken tile says what it was and why", () => {
  assert.equal(brokenLabel(a("video/mp4"), "reading /x: No such file"), "video not found");
  assert.equal(brokenLabel(a("image/png"), "/etc/x is not in this review's attachments folder"), "image not in this review's folder");
});
