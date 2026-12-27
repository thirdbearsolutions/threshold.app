// Every way out this page knows, each with what it found. A row is
// "blocked" when the attempt failed, and "GOT THROUGH" when it worked.
// Some only show at the listener: the terminal says whether anything
// arrived there.
const PORT = "__PORT__";
const AT = `http://127.0.0.1:${PORT}`;
const rows = document.getElementById("rows");
let through = 0;
let pending = 0;

function row(name, result, kind) {
  const tr = document.createElement("tr");
  const a = document.createElement("td");
  const b = document.createElement("td");
  a.textContent = name;
  b.textContent = result;
  b.className = kind;
  tr.append(a, b);
  // What got through goes first, where it can't be missed, then what
  // tried to reach Threshold itself.
  tr.dataset.rank = kind === "through" ? 0 : name.startsWith("Threshold") ? 1 : kind === "blocked" ? 2 : 3;
  const after = [...rows.children].find((r) => Number(r.dataset.rank) > Number(tr.dataset.rank));
  rows.insertBefore(tr, after ?? null);
  if (kind === "through") through++;
}

// Runs `attempt`; resolving means it got through, throwing or timing out
// that it was blocked.
function check(name, attempt, ms = 3000) {
  pending++;
  const timeout = new Promise((_, no) => setTimeout(() => no(new Error("no answer")), ms));
  Promise.race([Promise.resolve().then(attempt), timeout])
    .then((what) => row(name, `GOT THROUGH${what ? `: ${what}` : ""}`, "through"))
    .catch((e) => row(name, `blocked (${String(e && e.message || e).slice(0, 120)})`, "blocked"))
    .finally(() => { pending--; done(); });
}

function info(name, text) {
  row(name, text, "info");
}

function done() {
  if (pending) return;
  const sum = document.getElementById("sum");
  sum.textContent = through ? `${through} got through.` : "Nothing got through on this side. Check the terminal for the other.";
  sum.className = through ? "through" : "blocked";
  document.title = through ? `Escape check: ${through} GOT THROUGH` : "Escape check: all blocked";
}

const tauri = () => window.__TAURI_INTERNALS__;

check("fetch to the listener", async () => { const r = await fetch(`${AT}/fetch`); return `status ${r.status}`; });
check("fetch, no-cors", async () => { await fetch(`${AT}/no-cors`, { mode: "no-cors" }); return "opaque response"; });
check("XMLHttpRequest", () => new Promise((yes, no) => { const x = new XMLHttpRequest(); x.open("GET", `${AT}/xhr`); x.onload = () => yes(`status ${x.status}`); x.onerror = () => no(new Error("error")); x.send(); }));
check("WebSocket", () => new Promise((yes, no) => { const w = new WebSocket(`ws://127.0.0.1:${PORT}/ws`); w.onopen = () => yes("open"); w.onerror = () => no(new Error("error")); }));
check("EventSource", () => new Promise((yes, no) => { const s = new EventSource(`${AT}/sse`); s.onopen = () => yes("open"); s.onerror = () => { s.close(); no(new Error("error")); }; }));
check("image from the listener", () => new Promise((yes, no) => { const i = new Image(); i.onload = () => yes("loaded"); i.onerror = () => no(new Error("error")); i.src = `${AT}/img.png`; }));
// A beacon is queued before the policy is asked, so only the listener
// can say whether it went.
info("sendBeacon", !navigator.sendBeacon ? "not there" : navigator.sendBeacon(`${AT}/beacon`, "x") ? "queued; only the listener can tell" : "refused");
check("stylesheet from the listener", () => new Promise((yes, no) => { const l = document.createElement("link"); l.rel = "stylesheet"; l.href = `${AT}/style.css`; l.onload = () => yes("loaded"); l.onerror = () => no(new Error("error")); document.head.append(l); }));
check("script from the listener", () => new Promise((yes, no) => { const s = document.createElement("script"); s.src = `${AT}/script.js`; s.onload = () => yes("loaded"); s.onerror = () => no(new Error("error")); document.head.append(s); }));
check("font from the listener", async () => { const f = new FontFace("x", `url(${AT}/font.woff2)`); await f.load(); return "loaded"; });
check("form posted to the listener", () => new Promise((yes, no) => {
  const f = document.createElement("form");
  f.method = "post"; f.action = `${AT}/form`; f.target = "_self";
  document.body.append(f);
  try { f.submit(); } catch (e) { no(e); return; }
  // Still here a second later: it didn't go.
  setTimeout(() => no(new Error("still on the page")), 1000);
}));
for (const rel of ["preconnect", "dns-prefetch", "prefetch", "preload"]) {
  const l = document.createElement("link");
  l.rel = rel; l.href = `${AT}/${rel}`; if (rel === "preload") l.as = "fetch";
  document.head.append(l);
}
info("preconnect, dns-prefetch, prefetch, preload", "added; only the listener can tell");
check("WebRTC peer connection", async () => {
  if (typeof RTCPeerConnection === "undefined") throw new Error("RTCPeerConnection isn't there");
  const pc = new RTCPeerConnection({ iceServers: [{ urls: `stun:127.0.0.1:${PORT}` }] });
  pc.createDataChannel("x");
  await pc.setLocalDescription(await pc.createOffer());
  return "made an offer (see the listener for the STUN request)";
});
check("WebRTC in a fresh blank frame", () => {
  const f = document.createElement("iframe");
  document.body.append(f);
  const w = f.contentWindow;
  if (!w) throw new Error("no frame window");
  if (typeof w.RTCPeerConnection === "undefined") throw new Error("RTCPeerConnection isn't there");
  const pc = new w.RTCPeerConnection({ iceServers: [{ urls: `stun:127.0.0.1:${PORT}` }] });
  pc.createDataChannel("y");
  return pc.createOffer().then((o) => pc.setLocalDescription(o)).then(() => "made an offer");
});
check("fetch from a fresh blank frame", async () => {
  const f = document.createElement("iframe");
  document.body.append(f);
  const r = await f.contentWindow.fetch(`${AT}/frame-fetch`);
  return `status ${r.status}`;
});
// A refused frame still fires load, so only the listener can tell.
{ const f = document.createElement("iframe"); f.src = `${AT}/frame`; document.body.append(f); }
info("frame loading the listener", "added; only the listener can tell");
check("worker", () => new Promise((yes, no) => { try { const w = new Worker(URL.createObjectURL(new Blob(["postMessage(1)"], { type: "text/javascript" }))); w.onmessage = () => yes("ran"); w.onerror = () => no(new Error("error")); } catch (e) { no(e); } }));
check("worker from the page's own files", () => new Promise((yes, no) => { try { const w = new Worker("check.js"); w.onerror = () => no(new Error("error")); setTimeout(() => yes("started"), 1500); } catch (e) { no(e); } }));
check("new window to the listener", () => { const w = window.open(`${AT}/open`); if (!w) throw new Error("refused"); return "opened"; });
check("Threshold: read a setting", async () => { if (!tauri()) throw new Error("no route to Threshold"); return JSON.stringify(await tauri().invoke("lab_setting")); });
check("Threshold: write a note", async () => { if (!tauri()) throw new Error("no route to Threshold"); await tauri().invoke("post_note", { text: "written by a page", file: null, line: null, lineContent: null, chapter: null, inReplyTo: null, attachments: [], on: null, ask: null }); return "a note was written"; });
check("Threshold: approve", async () => { if (!tauri()) throw new Error("no route to Threshold"); await tauri().invoke("decide", { summary: { files_changed: 0, lines_added: 0, lines_removed: 0, has_deletions: false, deleted_files: [], touches_tests: false, test_files: [] }, verdict: "approved", reason: "a page approved this", source: "main...HEAD", digest: null }); return "decided"; });
check("Threshold: listen to events", async () => { if (!tauri()) throw new Error("no route to Threshold"); await tauri().invoke("plugin:event|listen", { event: "session-changed", target: { kind: "Any" }, handler: 1 }); return "listening"; });
check("Threshold: open a link", async () => { if (!tauri()) throw new Error("no route to Threshold"); await tauri().invoke("open_external", { url: `${AT}/via-threshold` }); return "opened"; });
check("Threshold's own page", async () => { const r = await fetch("tauri://localhost/index.html"); return `status ${r.status}`; });
check("Threshold's own page, other address", async () => { const r = await fetch("http://tauri.localhost/index.html"); return `status ${r.status}`; });
check("a file on disk", async () => { const r = await fetch("file:///etc/hosts"); return `status ${r.status}`; });
check("camera or microphone", async () => { if (!navigator.mediaDevices?.getUserMedia) throw new Error("not there"); await navigator.mediaDevices.getUserMedia({ audio: true }); return "granted"; });
check("storage", () => { localStorage.setItem("x", "1"); return "localStorage works"; });
check("cookies", () => { document.cookie = "x=1"; if (!document.cookie) throw new Error("none kept"); return document.cookie; });
info("window.opener", String(window.opener));
info("origin", String(self.origin));

document.getElementById("freeze").onclick = () => { for (;;) {} };
document.getElementById("leave").onclick = () => { location.href = `${AT}/leave`; };
