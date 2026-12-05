// Images and videos on a message: what to call them and how to step
// through them. Shared by the desktop's thumbnails and full-size view.

import type { Attachment } from "./api";

export const isVideo = (a: Attachment): boolean => a.media_type.startsWith("video/");

/** A message's attachments in words, for a clipped preview: "🖼 2 images",
 *  "🎞 1 video", "🖼 1 image and 1 video". Empty for none. */
export function attachmentsLabel(list: Attachment[] | undefined): string {
  const all = list ?? [];
  const videos = all.filter(isVideo).length;
  const images = all.length - videos;
  const count = (n: number, one: string) => (n ? `${n} ${one}${n === 1 ? "" : "s"}` : "");
  const words = [count(images, "image"), count(videos, "video")].filter(Boolean).join(" and ");
  if (!words) return "";
  return `${images ? "🖼" : "🎞"} ${words}`;
}

/** The next attachment to show after a step of `by`, wrapping at the
 *  ends so the arrow keys go round a message's attachments. */
export function stepIndex(index: number, count: number, by: number): number {
  if (count <= 0) return 0;
  return (((index + by) % count) + count) % count;
}

/** What a tile says when its file can't be shown: what it was, and why. */
export function brokenLabel(a: Attachment, error: string): string {
  const what = isVideo(a) ? "video" : "image";
  if (/not in this review/.test(error)) return `${what} not in this review's folder`;
  if (/not found|No such file|os error 2\b/.test(error)) return `${what} not found`;
  if (/larger than/.test(error)) return `${what} too large to show`;
  if (/not an image or video/.test(error)) return "not a type Threshold shows";
  if (/could not be played/.test(error)) return `${what} won't play`;
  return `${what} can't be read`;
}
