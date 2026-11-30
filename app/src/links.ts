// What activating a link in rendered Markdown does.
//
// The document comes from an agent's branch, and its links are the point
// of it: the preview, the pull request, the ticket. Following one inside
// the window would take Threshold itself off the review, so a web or mail
// link is handed to the system browser, and everything else stays put.
//
// Free of the DOM so it is tested on its own.

export type LinkAction =
  /** Hand `url` to the system: the default browser, or the mail client. */
  | { kind: "open"; url: string }
  /** Do nothing. `why` is shown as the link's tooltip. */
  | { kind: "inert"; why: string };

/** What a link written as `href` does. Only a full http, https or mailto
 *  address opens. A path into the repo (`../src/foo.ts`), an anchor
 *  (`#usage`) and any other scheme do nothing: there is no page in the
 *  app for them to go to, and they must never navigate it. */
export function linkAction(href: string | null | undefined): LinkAction {
  const raw = (href ?? "").trim();
  if (!raw) return { kind: "inert", why: "This link has no address." };
  if (/^https?:\/\/[^/?#\s]/i.test(raw) || /^mailto:[^\s]/i.test(raw)) return { kind: "open", url: raw };
  if (/^(https?|mailto):/i.test(raw)) return { kind: "inert", why: `${raw}: this link has no address.` };
  if (raw.startsWith("#")) return { kind: "inert", why: `${raw}: a link to a heading in this file. It doesn't go anywhere in Threshold.` };
  if (/^[a-z][a-z0-9+.-]*:/i.test(raw) || raw.startsWith("//")) return { kind: "inert", why: `${raw}: Threshold only opens http, https and mailto links.` };
  return { kind: "inert", why: `${raw}: a link to another file, not a web address. It doesn't go anywhere in Threshold.` };
}

/** The tooltip for a link: where it goes, or why it goes nowhere. */
export function linkTitle(href: string | null | undefined): string {
  const act = linkAction(href);
  if (act.kind !== "open") return act.why;
  return /^mailto:/i.test(act.url) ? `${act.url}: opens in your mail app` : `${act.url}: opens in your browser`;
}

/** The parts of a pointer event that decide whether it activates a link. */
export interface Activation {
  type: string;
  button: number;
}

/** Whether `e` on a link activates it. A click does, whatever keys are
 *  held and including the one the keyboard makes for Enter, and so does
 *  a middle click. A right click (an `auxclick` with another button)
 *  opens nothing. */
export function activates(e: Activation): boolean {
  if (e.type === "click") return true;
  return e.type === "auxclick" && e.button === 1;
}

/** Opens a link once for a double click: the same address again within
 *  half a second is the second click of one, not a second request. A
 *  different link, or the same one a moment later, opens as usual. */
export class OpenOnce {
  private url = "";
  private at = -Infinity;
  allow(url: string, now: number): boolean {
    const again = url === this.url && now - this.at < 500;
    this.url = url;
    this.at = now;
    return !again;
  }
}
