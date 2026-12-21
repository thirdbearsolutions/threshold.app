// What's new: the changelog, shown once after an upgrade and from
// Help ▸ What's New in Threshold. Pure, so it can be tested on its own.

/** One day's changes in CHANGELOG.md. */
export interface Entry {
  date: string;
  body: string;
}

/** The changelog's days, newest first, as it is written. */
export function entriesOf(changelog: string): Entry[] {
  const out: Entry[] = [];
  for (const part of changelog.split(/^## /m).slice(1)) {
    const [head, ...rest] = part.split("\n");
    const date = head.trim();
    if (/^\d{4}-\d{2}-\d{2}$/.test(date)) out.push({ date, body: rest.join("\n").trim() });
  }
  return out.sort((a, b) => (a.date < b.date ? 1 : a.date > b.date ? -1 : 0));
}

/** What is remembered between launches. */
export interface Seen {
  /** The version that last ran. None on a first launch. */
  version: string | null;
  /** The newest day of the changelog already shown or skipped. */
  through: string | null;
  /** Whether to show what's new by itself after an upgrade. */
  auto: boolean;
}

/** What to show at launch: the days new since `seen`, when this launch is
 *  the first of a newer version, they want to be shown, and there is
 *  something new to say. A first launch has the tour instead. */
export function atLaunch(entries: Entry[], seen: Seen, version: string): Entry[] {
  if (!seen.auto || seen.version == null || seen.version === version) return [];
  return entries.filter((e) => seen.through == null || e.date > seen.through);
}

/** What is remembered once this launch has been dealt with. */
export function after(entries: Entry[], seen: Seen, version: string): Seen {
  const newest = entries[0]?.date ?? null;
  return { ...seen, version, through: newest != null && (seen.through == null || newest > seen.through) ? newest : seen.through };
}

const KEY = "threshold.whats-new";

export function loadSeen(store: Pick<Storage, "getItem"> = localStorage): Seen {
  try {
    const s = JSON.parse(store.getItem(KEY) ?? "null");
    if (s && typeof s === "object") return { version: typeof s.version === "string" ? s.version : null, through: typeof s.through === "string" ? s.through : null, auto: s.auto !== false };
  } catch {
    /* unreadable: start afresh */
  }
  return { version: null, through: null, auto: true };
}

export function saveSeen(seen: Seen, store: Pick<Storage, "setItem"> = localStorage): void {
  try {
    store.setItem(KEY, JSON.stringify(seen));
  } catch {
    /* not saved: at worst it shows again */
  }
}
