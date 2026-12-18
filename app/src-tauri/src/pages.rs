//! Web pages Claude made to go alongside a change, drawn without trusting
//! them.
//!
//! A page is the agent's, shown inside the reviewer's app. It gets a frame
//! of its own with nothing in reach: no script, no network, no forms, no
//! way to the app around it. It can draw on the files it was handed over
//! with and on nothing else, so what is on screen is what is in the log.
//!
//! The frame's `sandbox` attribute says the same as the headers here. Each
//! holds without the other.
//!
//! An address names one item of one review, `threshold-page://<review>-<seq>/`,
//! and the path is the file's name in the item, so relative links work as
//! they did in the agent's folder. Only the review that is open is served.

use html5ever::serialize::{SerializeOpts, TraversalScope};
use html5ever::tendril::TendrilSink;
use html5ever::{Attribute, ParseOpts};
use markup5ever_rcdom::{NodeData, RcDom, SerializableHandle};
use sha2::{Digest, Sha256};
use std::path::Path;
use tauri::http::{header, Request, Response, StatusCode};
use threshold_core::Event;

pub const SCHEME: &str = "threshold-page";

/// The first part of a host: which review, as something a host can hold.
fn review_key(log: &Path) -> String {
    let name = log.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    format!("{:x}", Sha256::digest(name.as_bytes()))[..16].to_string()
}

/// The address of a web page in an item, or none for any other file.
pub fn address(log: &Path, item: u64, name: &str) -> Option<String> {
    if !is_page(name) {
        return None;
    }
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~/".contains(&b);
    let path: String = name.bytes().map(|b| if plain(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    Some(format!("{}{path}?{}", base(log, item), opener()))
}

/// What an address Threshold made ends in. A page can't know it, so a
/// navigation without it is a link in the page.
fn opener() -> &'static str {
    static KEY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    KEY.get_or_init(|| crate::mobile::random_hex(16))
}

/// The address of an item's folder.
fn base(log: &Path, item: u64) -> String {
    format!("{SCHEME}://{}-{item}/", review_key(log))
}

/// What a page may do. Its own item is named by host, so one item can't
/// draw on another.
fn policy(host: &str) -> String {
    let own = format!("{SCHEME}://{host}");
    format!(
        "sandbox; default-src 'none'; style-src {own} 'unsafe-inline'; img-src {own} data:; media-src {own} data:; font-src {own} data:; base-uri 'none'; form-action 'none'"
    )
}

/// Links to the web are written as this query and the address, so that they
/// are ours to open: the frame itself never holds one.
const OUT: &str = "to=";

fn parse(html: &str) -> RcDom {
    let mut opts = ParseOpts::default();
    // As the frame reads it: `<noscript>` holds ordinary elements there.
    opts.tree_builder.scripting_enabled = false;
    html5ever::parse_document(RcDom::default(), opts).one(html)
}

/// Whether an element has no place in the frame. Frames of its own and a
/// page that moves by itself would be stopped anyway.
fn is_dropped(tag: &str, attrs: &[Attribute]) -> bool {
    let value = |name: &str| attrs.iter().find(|a| (*a.name.local).eq_ignore_ascii_case(name)).map(|a| a.value.trim().to_ascii_lowercase());
    match tag {
        "base" | "iframe" | "frame" | "object" | "embed" => true,
        // `preconnect` and `dns-prefetch` open a connection whatever the
        // policy says, and that alone tells someone the page was looked at.
        "link" => !matches!(value("rel").as_deref(), Some("stylesheet" | "icon" | "shortcut icon")),
        "meta" => value("http-equiv").is_some_and(|v| v == "refresh"),
        // These could put back what is taken out below.
        "set" | "animate" => value("attributeName").is_some_and(|v| matches!(v.rsplit(':').next(), Some("href" | "target"))),
        _ => false,
    }
}

/// Take out of a page what could open a connection or lead out of the
/// frame. True if anything had to go.
fn clean(dom: &RcDom) -> bool {
    let mut changed = false;
    let mut todo = vec![dom.document.clone()];
    while let Some(node) = todo.pop() {
        node.children.borrow_mut().retain(|child| {
            let NodeData::Element { name, attrs, .. } = &child.data else { return true };
            let keep = !is_dropped(&name.local, &attrs.borrow());
            changed |= !keep;
            keep
        });
        if let NodeData::Element { name, attrs, template_contents, .. } = &node.data {
            let mut attrs = attrs.borrow_mut();
            let before = attrs.len();
            attrs.retain(|a| match &*name.local {
                "link" => ["rel", "href", "media", "type", "sizes"].contains(&&*a.name.local),
                // A link to a new window connects to its host when clicked,
                // before anything is asked.
                _ => !["target", "ping"].contains(&&*a.name.local),
            });
            changed |= attrs.len() != before;
            if matches!(&*name.local, "a" | "area") {
                for a in attrs.iter_mut().filter(|a| matches!(&*a.name.local, "href" | "xlink:href")) {
                    let Ok(url) = tauri::Url::parse(&a.value) else { continue };
                    if matches!(url.scheme(), "http" | "https" | "mailto") {
                        let to: String = url.as_str().bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
                        a.value = format!("?{OUT}{to}").into();
                        changed = true;
                    }
                }
            }
            todo.extend(template_contents.borrow().iter().cloned());
        }
        todo.extend(node.children.borrow().iter().cloned());
    }
    changed
}

/// The page as it is served. Read by the rules a browser reads by, cleaned
/// and written out, then read once more: if what was written could be read
/// as something else, it isn't shown.
fn cleaned(html: &str) -> Option<String> {
    let dom = parse(html);
    clean(&dom);
    let mut out = Vec::new();
    let opts = SerializeOpts { scripting_enabled: false, traversal_scope: TraversalScope::ChildrenOnly(None), ..Default::default() };
    html5ever::serialize(&mut out, &SerializableHandle::from(dom.document.clone()), opts).ok()?;
    let out = String::from_utf8(out).ok()?;
    (!clean(&parse(&out))).then_some(out)
}

/// Whether the frame may go to `url`: only where Threshold sent it, or to
/// another part of the same page.
pub fn may_open(url: &tauri::Url) -> bool {
    url.scheme() == SCHEME && url.query() == Some(opener()) && is_page(url.path())
}

/// A link in a page to another of its files, for Threshold to open.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Link {
    /// The item's folder, as its pages' addresses start.
    base: String,
    name: String,
    /// The part of the page it points at, if any.
    part: Option<String>,
}

/// The web address a link in a page stands for.
pub fn out(url: &tauri::Url) -> Option<tauri::Url> {
    let to = (url.scheme() == SCHEME).then(|| url.query()?.strip_prefix(OUT))??;
    crate::links::external_url(&decoded(&format!("/{to}"))?).ok()
}

pub fn link(url: &tauri::Url) -> Option<Link> {
    if url.scheme() != SCHEME {
        return None;
    }
    Some(Link { base: format!("{SCHEME}://{}/", url.host_str()?), name: decoded(url.path())?, part: url.fragment().map(Into::into) })
}

fn is_page(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".html") || lower.ends_with(".htm")
}

/// Only what a page is drawn with is served as itself. The rest is text,
/// or bytes nothing draws.
fn mime(name: &str, bytes: &[u8]) -> &'static str {
    match name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref() {
        // Any other encoding could be read as another page than the one cleaned.
        Some("html" | "htm") if std::str::from_utf8(bytes).is_ok() => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png" | "apng") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("mp4" | "m4v") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mp3") => "audio/mpeg",
        Some("m4a") => "audio/mp4",
        Some("wav") => "audio/wav",
        _ if std::str::from_utf8(bytes).is_ok_and(|t| !t.contains('\0')) => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// `bytes=a-b`, within `len`. A video asks for its file in pieces.
fn range(asked: &str, len: usize) -> Option<(usize, usize)> {
    let (a, b) = asked.strip_prefix("bytes=")?.split_once('-')?;
    let last = len.checked_sub(1)?;
    let (from, to) = match (a.is_empty(), b.is_empty()) {
        (true, true) => return None,
        (true, false) => (len.saturating_sub(b.parse().ok()?), last),
        (false, true) => (a.parse().ok()?, last),
        (false, false) => (a.parse().ok()?, b.parse::<usize>().ok()?.min(last)),
    };
    (from <= to).then_some((from, to))
}

/// The name a path stands for: `%` escapes undone.
fn decoded(path: &str) -> Option<String> {
    let raw = path.strip_prefix('/')?.as_bytes();
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' {
            let hex = std::str::from_utf8(raw.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// A file of an item, or why not. Stored under the hash of what it held
/// when it was handed over; one changed since is not what was handed over.
pub fn item_bytes(log: &Path, events: &[Event], item: u64, name: &str) -> Result<Vec<u8>, String> {
    let path = threshold_core::item_file(log, events, item, name)?;
    let bytes = std::fs::read(&path).map_err(|e| format!("reading {name}: {e}"))?;
    let stored = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if stored.len() == 64 && stored.bytes().all(|b| b.is_ascii_hexdigit()) && stored != format!("{:x}", Sha256::digest(&bytes)) {
        return Err(format!("{name} has been changed since Claude handed it over, so it isn't shown"));
    }
    Ok(bytes)
}

/// Answer one request from a page's frame. `log` is the review on screen.
pub fn serve(log: Option<&Path>, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let host = request.uri().host().unwrap_or_default().to_string();
    let found = || -> Option<(String, Vec<u8>)> {
        let log = log?;
        let (key, item) = host.split_once('-')?;
        if key != review_key(log) {
            return None;
        }
        let name = decoded(request.uri().path())?;
        let bytes = item_bytes(log, &threshold_core::read_session(log), item.parse().ok()?, &name).ok()?;
        Some((name, bytes))
    };
    // The host goes into a header, and is only ever one of ours there.
    let (mut status, kind, mut body, policy) = match found() {
        Some((name, bytes)) => {
            let kind = mime(&name, &bytes);
            if !kind.starts_with("text/html") {
                (StatusCode::OK, kind, bytes, policy(&host))
            } else if let Some(html) = std::str::from_utf8(&bytes).ok().and_then(cleaned) {
                (StatusCode::OK, kind, html.into_bytes(), policy(&host))
            } else {
                (StatusCode::UNPROCESSABLE_ENTITY, "text/plain; charset=utf-8", b"This page can't be shown safely. Its source can be read under Source.".to_vec(), policy(&host))
            }
        }
        None => (StatusCode::NOT_FOUND, "text/plain; charset=utf-8", b"This file isn't among the ones Claude handed over.".to_vec(), "sandbox; default-src 'none'".into()),
    };
    let mut out = Response::builder();
    let len = body.len();
    let part = request.headers().get(header::RANGE).and_then(|r| r.to_str().ok()).and_then(|r| range(r, len));
    if let (StatusCode::OK, Some((from, to))) = (status, part) {
        status = StatusCode::PARTIAL_CONTENT;
        body = body[from..=to].to_vec();
        out = out.header(header::CONTENT_RANGE, format!("bytes {from}-{to}/{len}"));
    }
    out.status(status)
        .header(header::CONTENT_TYPE, kind)
        .header(header::CONTENT_SECURITY_POLICY, policy)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::REFERRER_POLICY, "no-referrer")
        .header("X-DNS-Prefetch-Control", "off")
        .header(header::ACCEPT_RANGES, "bytes")
        // A font is fetched as from another site, the page having no
        // origin of its own.
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(header::CACHE_CONTROL, "no-store")
        .body(body)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> tauri::Url {
        tauri::Url::parse(s).unwrap()
    }
    fn review(dir: &Path, name: &str, files: &[(&str, &[u8])]) -> std::path::PathBuf {
        let log = dir.join(name);
        let assets = threshold_core::assets_dir(&log);
        std::fs::create_dir_all(&assets).unwrap();
        let listed: Vec<_> = files
            .iter()
            .map(|(n, b)| {
                let path = assets.join(format!("{:x}", Sha256::digest(b)));
                std::fs::write(&path, b).unwrap();
                serde_json::json!({"name": n, "path": path, "size": b.len()})
            })
            .collect();
        let item = serde_json::json!({"seq": 1, "at_ms": 1, "from": "agent", "kind": "item", "title": "T", "files": listed});
        std::fs::write(&log, format!("{item}\n")).unwrap();
        log
    }
    fn get(log: &Path, url: &str, range: Option<&str>) -> Response<Vec<u8>> {
        let mut r = Request::builder().uri(url);
        if let Some(v) = range {
            r = r.header("range", v);
        }
        serve(Some(log), &r.body(vec![]).unwrap())
    }

    #[test]
    fn a_page_is_served_with_its_own_files_and_nothing_else_allowed() {
        let dir = tempfile::tempdir().unwrap();
        const PAGE: &[u8] = b"<html><head></head><body><h1>hi</h1></body></html>";
        let log = review(dir.path(), "a.jsonl", &[("index.html", PAGE), ("img/a b.png", b"\x89PNG"), ("notes", b"text")]);
        let at = base(&log, 1);
        let r = get(&log, &format!("{at}index.html?x#y"), None);
        assert_eq!((r.status().as_u16(), r.body().as_slice()), (200, PAGE));
        let csp = r.headers()["content-security-policy"].to_str().unwrap();
        assert!(csp.starts_with("sandbox; default-src 'none'; ") && !csp.contains("script") && !csp.contains("allow-") && !csp.contains("http") && !csp.contains('*'), "{csp}");
        assert!(csp.contains(&format!("img-src {} data:", at.trim_end_matches('/'))), "{csp}");
        assert_eq!(get(&log, &format!("{at}img/a%20b.png"), None).headers()["content-type"], "image/png");
        let odd = review(dir.path(), "c.jsonl", &[("a b/ü#?.HTML", b"odd")]);
        assert_eq!(get(&odd, &address(&odd, 1, "a b/ü#?.HTML").unwrap(), None).body(), b"<html><head></head><body>odd</body></html>");
        assert_eq!(address(&odd, 1, "page.html.txt"), None);
        assert_eq!(get(&log, &format!("{at}notes"), None).headers()["content-type"], "text/plain; charset=utf-8");
    }

    #[test]
    fn only_the_open_reviews_own_items_are_served_as_they_were_handed_over() {
        let dir = tempfile::tempdir().unwrap();
        let log = review(dir.path(), "a.jsonl", &[("index.html", b"one")]);
        let other = review(dir.path(), "b.jsonl", &[("index.html", b"two")]);
        let at = base(&log, 1);
        for bad in [format!("{}index.html", base(&other, 1)), format!("{at}../a.jsonl"), format!("{at}%2e%2e/a.jsonl"), format!("{at}%2Fetc/hosts"), format!("{at}%zz"), at.clone(), format!("{}index.html", base(&log, 2)), format!("{SCHEME}://x/index.html")] {
            let r = get(&log, &bad, None);
            assert_eq!(r.status().as_u16(), 404, "{bad}");
            assert_eq!(r.headers()["content-security-policy"], "sandbox; default-src 'none'", "{bad}");
        }
        assert_eq!(serve(None, &Request::builder().uri(format!("{at}index.html")).body(vec![]).unwrap()).status().as_u16(), 404);
        let stored = threshold_core::assets_dir(&log).join(format!("{:x}", Sha256::digest(b"one")));
        std::fs::write(stored, "changed").unwrap();
        assert_eq!(get(&log, &format!("{at}index.html"), None).status().as_u16(), 404);
    }

    #[test]
    fn an_ordinary_page_is_served_as_it_was_written() {
        let page = "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><link rel=\"stylesheet\" href=\"style.css\" media=\"(min-width: 3px)\"><style>a > b { color: red }</style></head><body><p>ünï &amp; <a href=\"details.html#top\">x</a></p><svg viewBox=\"0 0 1 1\"><rect width=\"1\"></rect></svg></body></html>";
        assert_eq!(cleaned(page).unwrap(), page);
    }

    #[test]
    fn nothing_that_connects_or_leaves_the_frame_is_served() {
        for bad in [
            r#"<link rel="preconnect" href="https://x">"#, r#"<link rel="stylesheet preconnect" href="https://x">"#, r#"<link rel="pre&#99;onnect" href="https://x">"#,
            r#"<link x= y=" rel=preconnect href=http://x/ " rel=stylesheet>"#, r#"<link/rel=dns-prefetch href=//x>"#, "<LiNk\tReL = PreConnect href=//x>",
            r#"<noscript><link rel=preconnect href=//x></noscript>"#, r#"<template shadowrootmode=open><link rel=preconnect href=//x></template>"#, r#"<svg><foreignObject><link rel=preconnect href=//x></foreignObject></svg>"#,
            r#"<a title="<link rel=stylesheet title='"><link rel=preconnect href=//x>'>"#, "<!--><link rel=preconnect href=//x>-->", "<svg><style><link rel=preconnect href=//x></style></svg>",
            r#"<base target=_blank href="https://x">"#, r#"<a target=_blank href="https://x">a</a>"#, r#"<svg><a target=_blank xlink:href="https://x">a</a></svg>"#, r#"<area TARGET=x href=" ht
tps://x">"#,
            r#"<svg><a><set attributeName=" target" to=_blank /><animate attributeName="xlink:href" to="https://x" /></a></svg>"#, r#"<iframe src="?to=https://x"></iframe>"#, r#"<meta http-equiv=" Refresh" content="0;url=?to=https%3A%2F%2Fx">"#,
            r#"<a ping="https://x" href="b.html">b</a>"#,
        ] {
            let out = cleaned(bad).unwrap_or_default().to_lowercase();
            for no in ["connect", "dns-", "target", "https://x", "//x", "iframe", "ping", "refresh"] {
                // What is only text in the page is written with `&lt;`.
                assert!(!out.contains(no) || out.contains("&lt;link") || out.contains("title=\"<link"), "{bad} gave {out}");
            }
        }
    }

    #[test]
    fn a_link_to_the_web_is_threshold_s_to_open() {
        let at = u("threshold-page://ab-1/a/index.html");
        for (href, to) in [("https://example.com/a?b=1&amp;c=ü#d", Some("https://example.com/a?b=1&c=%C3%BC#d")), ("mailto:a@example.com", Some("mailto:a@example.com")), ("javascript:alert(1)", None), ("file:///etc/hosts", None), ("b.html?to=x", None)] {
            let html = cleaned(&format!("<a href=\"{href}\">x</a>")).unwrap();
            let written = html.split("href=\"").nth(1).unwrap().split('"').next().unwrap().replace("&amp;", "&");
            let url = at.join(&written).unwrap();
            assert!(!may_open(&url), "{href}");
            assert_eq!(out(&url).map(String::from).as_deref(), to, "{href}");
        }
    }

    #[test]
    fn a_long_or_deep_page_is_read_in_good_time() {
        for html in ["<link ".repeat(20_000), "<!--".repeat(20_000), "<p>a</p>".repeat(20_000), "<div>".repeat(2_000)] {
            let start = std::time::Instant::now();
            cleaned(&html);
            println!("{} {:?}", &html[..5], start.elapsed());
            assert!(start.elapsed().as_secs() < 20, "{}", &html[..5]);
        }
    }

    #[test]
    fn the_frame_goes_only_where_threshold_sent_it() {
        let own = u(&address(Path::new("a.jsonl"), 1, "a/index.html").unwrap());
        assert!(may_open(&own) && may_open(&own.join("#end").unwrap()));
        let to = own.join("../b%20c.html#top").unwrap();
        assert!(!may_open(&to));
        assert_eq!(link(&to), Some(Link { base: base(Path::new("a.jsonl"), 1), name: "b c.html".into(), part: Some("top".into()) }));
        assert_eq!(link(&u("https://example.com/a.html")), None);
        for no in ["threshold-page://ab-1/a.html", "threshold-page://ab-1/a.html?x", "threshold-page://ab-1/a.svg", "threshold-page://ab-1/a.svg?.html", "https://example.com/a.html", "file:///a.html", "data:text/html,x.html"] {
            assert!(!may_open(&u(no)), "{no}");
        }
    }

    #[test]
    fn a_video_can_be_asked_for_in_pieces() {
        let dir = tempfile::tempdir().unwrap();
        let log = review(dir.path(), "a.jsonl", &[("v.mp4", b"0123456789")]);
        let url = format!("{}v.mp4", base(&log, 1));
        for (asked, body, says) in [("bytes=0-1", "01", "bytes 0-1/10"), ("bytes=8-", "89", "bytes 8-9/10"), ("bytes=-3", "789", "bytes 7-9/10"), ("bytes=5-99", "56789", "bytes 5-9/10")] {
            let r = get(&log, &url, Some(asked));
            assert_eq!((r.status().as_u16(), r.body().as_slice(), r.headers()["content-range"].to_str().unwrap()), (206, body.as_bytes(), says));
        }
        for whole in ["bytes=10-", "bytes=5-2", "lines=1-2", "bytes=-"] {
            assert_eq!(get(&log, &url, Some(whole)).status().as_u16(), 200, "{whole}");
        }
    }
}
