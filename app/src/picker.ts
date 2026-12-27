// The theme picker: a sheet the first time Threshold opens, and the same
// sheet from Threshold ▸ Settings… (⌘,) afterwards.
//
// Each card's preview is drawn by the real stylesheet: it carries
// `data-theme`, so the theme's tokens apply inside it whatever is on
// screen around it. Picking a card puts that theme on the app behind the
// sheet at once, so the choice is made looking at the real thing.

import { CHOICES, choose, currentChoice, type Choice } from "./theme";
import { h } from "./util";
import { loadSeen, saveSeen } from "./whatsnew";
import { labSetting, setLabSetting, setWakeCommand, wakeSetting } from "./api";

let open: HTMLElement | null = null;

/** A few lines of a review, in whatever theme encloses it. */
function sample(theme: string): HTMLElement {
  return h(
    "div",
    { class: "picker-sample", "data-theme": theme, "aria-hidden": "true" },
    h("div", { class: "picker-sample-bar" }, h("span", { class: "brand-mark" }), h("span", { text: "Move book covers…" })),
    h("div", { class: "picker-sample-line" }, " def cover_url(book):"),
    h("div", { class: "picker-sample-line add" }, "+    key = cover_key(book)"),
    h("div", { class: "picker-sample-line add" }, "+    return storage.url(key)"),
    h("div", { class: "picker-sample-line del" }, "-    return local_path(book)"),
    h("div", { class: "picker-sample-foot" }, h("span", { class: "picker-sample-approve", text: "Approve" })),
  );
}

/** Show the picker. `first` is the first open: there is no earlier choice
 *  to go back to, so leaving the sheet any way keeps what is selected, and
 *  `then` hears whether to go on into the tour. */
export function openPicker(first: boolean, then?: (tour: boolean) => void, focus?: "whats-new"): void {
  if (open) return;
  const before = currentChoice();
  let selected: Choice = before;

  const cards = CHOICES.map((c) =>
    h(
      "button",
      {
        class: `picker-card${c.id === selected ? " on" : ""}`,
        "aria-pressed": c.id === selected ? "true" : "false",
        "data-choice": c.id,
        onClick: () => pick(c.id),
      },
      c.id === "system"
        ? h("div", { class: "picker-frame split" }, sample("light"), sample("dark"))
        : h("div", { class: "picker-frame" }, sample(c.id)),
      h(
        "div",
        { class: "picker-card-text" },
        h("div", { class: "picker-name" }, c.name, c.id === "system" ? h("span", { class: "picker-rec", text: "Recommended" }) : ""),
        h("div", { class: "picker-note", text: c.note }),
      ),
    ),
  );

  function pick(id: Choice): void {
    selected = id;
    for (const card of cards) {
      const on = card.dataset.choice === id;
      card.classList.toggle("on", on);
      card.setAttribute("aria-pressed", on ? "true" : "false");
    }
    choose(id, false);
  }

  function close(keep: boolean, tour = false): void {
    pendingWake = null;
    choose(keep ? selected : before, true);
    open?.remove();
    open = null;
    document.removeEventListener("keydown", onKey, true);
    if (first) then?.(tour);
  }

  function onKey(e: KeyboardEvent): void {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      close(first);
    }
  }

  open = h(
    "div",
    { class: "modal-backdrop picker-backdrop", onClick: (e: Event) => { if (e.target === open) close(first); } },
    h(
      "div",
      { class: "picker", role: "dialog", "aria-modal": "true", "aria-labelledby": "picker-title" },
      h("h1", { class: "picker-title", id: "picker-title", text: first ? "Choose a look" : "Settings" }),
      h("p", { class: "picker-lede", text: first ? "You can change it any time from Threshold ▸ Settings… (⌘,)." : "How Threshold looks, what it shows you, and what it may run." }),
      h("div", { class: "picker-cards" }, ...cards),
      first ? "" : upgrades(focus === "whats-new"),
      first ? "" : wakePref(),
      first ? "" : labPref(),
      first
        ? h(
            "div",
            { class: "picker-actions" },
            h("span", { class: "picker-next", text: "Next: a two-minute tour, on a sample review." }),
            h("button", { class: "btn", text: "Not now", onClick: () => close(true) }),
            h("button", { class: "btn primary", text: "Continue", onClick: () => close(true, true) }),
          )
        : h(
            "div",
            { class: "picker-actions" },
            // The tour's way back in that doesn't depend on the menu bar.
            h("button", { class: "link picker-next", text: "Take the tour again", onClick: () => { close(true); window.dispatchEvent(new Event("threshold:tour")); } }),
            // Done saves a wake command typed and not saved yet; if the
            // system's dialog isn't allowed, the sheet stays open to say so.
            h("button", { class: "btn primary", text: "Done", onClick: async () => { if (!pendingWake || (await pendingWake())) close(true); } }),
          ),
    ),
  );
  document.body.append(open);
  document.addEventListener("keydown", onKey, true);
  if (focus === "whats-new") open.querySelector<HTMLElement>("#whats-new-auto")?.focus();
  else cards.find((c) => c.dataset.choice === selected)?.focus();
}

/** Whether what's new shows by itself after an upgrade. */
function upgrades(lit: boolean): HTMLElement {
  const box = h("input", { type: "checkbox", id: "whats-new-auto" }) as HTMLInputElement;
  box.checked = loadSeen().auto;
  box.addEventListener("change", () => saveSeen({ ...loadSeen(), auto: box.checked }));
  return h(
    "div",
    { class: `picker-pref${lit ? " lit" : ""}` },
    box,
    h("label", { for: "whats-new-auto" }, h("b", { text: "Show what's new after each upgrade" }), h("span", { class: "picker-note", text: "It's always in Help ▸ What's New in Threshold." })),
  );
}

/** An example wake command: Claude Code resumes the session headless,
 *  reads the review and answers in it. */
export const WAKE_EXAMPLE = 'claude --resume {session} -p "There is a note for you in Threshold, in {log}. Read the review and answer it."';

/** The command Wake runs, for a review nobody is listening to. Saving
 *  anything but nothing shows it in a dialog from the system first. */
function wakePref(): HTMLElement {
  const input = h("input", { type: "text", id: "wake-command", class: "wake-input", spellcheck: "false", autocomplete: "off", placeholder: "Off" }) as HTMLInputElement;
  const said = h("span", { class: "picker-note wake-said" });
  let saved = "";
  void wakeSetting().then((w) => { input.value = saved = w.command; }).catch(() => {});
  const save = async (value: string): Promise<boolean> => {
    said.textContent = "";
    try {
      const kept = await setWakeCommand(value);
      if (kept) input.value = saved = value.trim();
      said.textContent = !kept ? "Not changed: the command wasn't allowed." : value.trim() ? "Saved." : "Wake is off.";
      window.dispatchEvent(new Event("threshold:wake-setting"));
      return kept;
    } catch (e) {
      said.textContent = String(e);
      return false;
    }
  };
  input.addEventListener("input", () => { said.textContent = input.value.trim() !== saved ? "Not saved yet." : ""; });
  input.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); void save(input.value); } });
  pendingWake = () => (input.value.trim() !== saved ? save(input.value) : Promise.resolve(true));
  return h(
    "div",
    { class: "picker-pref wake-pref" },
    h(
      "div",
      { class: "wake-pref-body" },
      h("label", { for: "wake-command" }, h("b", { text: "Wake command" })),
      h("span", {
        class: "picker-note",
        text: "When nobody is listening to a review, Wake runs this once, with your login shell, from the folder the agent's session belongs to. {session}, {log}, {repo} and {cwd} stand for the agent's session, the review's file, its repository and that folder. Empty: no Wake button.",
      }),
      input,
      h("span", { class: "picker-note", text: "For example (Use the example puts it in the box):" }),
      h("code", { class: "wake-example", text: WAKE_EXAMPLE }),
      h("span", { class: "picker-note", text: "That runs Claude Code with no terminal, with only the tools your Claude Code settings already allow (threshold-log, at least). It answers, and waits for more until its turn ends; Stop it ends it sooner." }),
      h(
        "div",
        { class: "wake-pref-actions" },
        h("button", { class: "btn small", text: "Save", onClick: () => void save(input.value) }),
        h("button", { class: "btn small", text: "Use the example", onClick: () => { input.value = WAKE_EXAMPLE; said.textContent = "Not saved yet."; input.focus(); } }),
        h("button", { class: "btn small", text: "Turn off", onClick: () => void save("") }),
        said,
      ),
    ),
  );
}

/** Whether a page Claude made that runs scripts can be run, in a window
 *  of its own. Only on a Mac; off until turned on. */
function labPref(): HTMLElement {
  const box = h("input", { type: "checkbox", id: "lab-on" }) as HTMLInputElement;
  const said = h("span", { class: "picker-note" });
  const row = h(
    "div",
    { class: "picker-pref" },
    box,
    h(
      "label",
      { for: "lab-on" },
      h("b", { text: "Run pages' scripts, in a window of their own" }),
      h("span", {
        class: "picker-note",
        text: "A web page Claude made that runs scripts, such as a simulation or a chart you can drag, gets Run it. It opens in its own window, which can't reach the internet, Threshold, your files or other pages. Off: such pages are shown without their scripts.",
      }),
      said,
    ),
  );
  // The row's own display would show it through `hidden`, so it is set here.
  row.style.display = "none";
  void labSetting().then((l) => { row.style.display = l.available ? "" : "none"; box.checked = l.on; }).catch(() => {});
  box.addEventListener("change", () => {
    said.textContent = "";
    setLabSetting(box.checked)
      .then(() => window.dispatchEvent(new Event("threshold:lab-setting")))
      .catch((e) => { box.checked = !box.checked; said.textContent = String(e); });
  });
  return row;
}

/** Saves a wake command typed but not saved, when Done is pressed; false
 *  when the reviewer didn't allow it. Escape leaves it unsaved. */
let pendingWake: (() => Promise<boolean>) | null = null;
