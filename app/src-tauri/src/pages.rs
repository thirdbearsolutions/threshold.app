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

use html5ever::tendril::TendrilSink;
use html5ever::{ns, Attribute, ParseOpts, QualName};
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use sha2::{Digest, Sha256};
use std::path::Path;
use tauri::http::{header, Request, Response, StatusCode};
use threshold_core::Event;

pub const SCHEME: &str = "threshold-page";

/// The first part of a host: which review, as something a host can hold.
pub(crate) fn review_key(log: &Path) -> String {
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

/// The attribute as it is served, or none if it has no place there.
fn kept(tag: &str, a: &Attribute) -> Option<(String, String)> {
    let local = &*a.name.local;
    let bare = local.rsplit(':').next().unwrap_or(local).to_ascii_lowercase();
    // A link to a new window connects to its host when clicked, before
    // anything is asked. (`show` is how an SVG says it.)
    if ["target", "ping", "show"].contains(&&*bare) || !is_name(local) {
        return None;
    }
    if tag == "link" && !["rel", "href", "media", "type", "sizes", "title", "disabled"].contains(&local) {
        return None;
    }
    let name = match &a.name.prefix {
        Some(p) if !p.is_empty() => format!("{p}:{local}"),
        _ => local.to_string(),
    };
    let web = (bare == "href" && tag != "link").then(|| web_address(&a.value)).flatten();
    let value = match web {
        Some(url) => {
            let to: String = url.as_str().bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
            format!("?{OUT}{to}")
        }
        None => a.value.to_string(),
    };
    Some((name, value))
}

/// Where a link goes, if it is out of the page's own files.
fn web_address(href: &str) -> Option<tauri::Url> {
    let url = tauri::Url::parse(href).ok().or_else(|| {
        let same = tauri::Url::parse("https://page.invalid/").ok()?;
        same.join(href).ok().filter(|u| u.host_str() != same.host_str())
    })?;
    matches!(url.scheme(), "http" | "https" | "mailto").then_some(url)
}

/// A name that is read as that name wherever a tag is.
fn is_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_' || c == ':' || c == '@')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_:.@".contains(c) || (!c.is_ascii() && !c.is_whitespace() && !c.is_control()))
}

fn escaped(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '\r' => out.push_str("&#13;"),
            c => out.push(c),
        }
    }
}

/// Styles with no `<` that could begin a tag. Nothing in a `<style>` can be
/// written as `&lt;`, so in a string it is written as CSS writes it, and
/// in a comparison (`400px<width`) it is set apart by a space.
fn styles(css: &str, out: &mut String) {
    let mut rest = css;
    let mut quote: Option<char> = None;
    let mut address = false;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        if quote.is_none() && !address && (rest.starts_with("/*") || rest.starts_with("<!--")) {
            // A comment says nothing to a reader of the page, but it isn't
            // a space: `.a/**/.b` is one thing with both classes.
            rest = match rest.starts_with('<') {
                true => &rest[4..],
                false => rest[2..].split_once("*/").map_or("", |(_, r)| r),
            };
            out.push_str("/**/");
            continue;
        }
        match c {
            '\\' => {
                out.push(c);
                // What follows is escaped, unless it is a `<`: see below.
                if let Some(n) = after.chars().next().filter(|n| *n != '<') {
                    out.push(n);
                    rest = &after[n.len_utf8()..];
                    continue;
                }
                // `\<` is a `<`, which is what is written next.
                if after.starts_with('<') {
                    out.push_str("3c ");
                    rest = &after[1..];
                    continue;
                }
            }
            '<' if quote.is_some() || address => out.push_str("\\3c "),
            '<' => out.push_str(if after.starts_with('=') { "<" } else { "< " }),
            _ => {
                match quote {
                    Some(q) if q == c || c == '\n' => quote = None,
                    None if c == '"' || c == '\'' => quote = Some(c),
                    None if c == ')' => address = false,
                    None if c == '(' && out.len() >= 3 && out.as_bytes()[out.len() - 3..].eq_ignore_ascii_case(b"url") => address = true,
                    _ => {}
                }
                out.push(c);
            }
        }
        rest = after;
    }
}

const VOID: &[&str] = &["area", "br", "col", "hr", "img", "input", "link", "meta", "source", "track", "wbr"];

/// The page as it is served: read by the rules a browser reads by, cleaned,
/// and written out again.
///
/// Browsers differ in what they make of odd markup, so this doesn't count
/// on the frame reading a page the way it was read here. It counts on how
/// it is written: every `<` in it begins a tag written below, whatever the
/// text, styles and attributes hold. However those tags are put together,
/// there are no others to find.
fn cleaned(html: &str) -> String {
    enum Step {
        Open(Handle),
        Close(String),
    }
    let dom = parse(html);
    let mut out = String::with_capacity(html.len());
    let below = |node: &Handle| node.children.borrow().iter().rev().cloned().map(Step::Open).collect::<Vec<_>>();
    let mut todo = below(&dom.document);
    while let Some(step) = todo.pop() {
        let node = match step {
            Step::Open(node) => node,
            Step::Close(tag) => {
                out.push_str(&format!("</{tag}>"));
                continue;
            }
        };
        match &node.data {
            // With its ids: an old page is laid out by older rules.
            NodeData::Doctype { name, public_id, system_id } if is_name(name) => {
                out.push_str(&format!("<!DOCTYPE {name}"));
                if !public_id.is_empty() || !system_id.is_empty() {
                    out.push_str(if public_id.is_empty() { " SYSTEM" } else { " PUBLIC" });
                    for id in [public_id, system_id].into_iter().filter(|id| !id.is_empty()) {
                        out.push_str(" \"");
                        out.extend(id.chars().filter(|c| !"\"<>".contains(*c)));
                        out.push('"');
                    }
                }
                out.push('>');
            }
            NodeData::Text { contents } => escaped(&contents.borrow(), &mut out),
            NodeData::Element { name, attrs, template_contents, .. } => {
                if matches!(&*name.local, "script" | "noframes" | "noembed") {
                    continue;
                }
                let Some(tag) = tag(name) else {
                    // Often code left unescaped: in `Map<String,Integer>`
                    // what follows is inside a `<string,integer>`.
                    todo.extend(below(&node));
                    continue;
                };
                let attrs = attrs.borrow();
                if is_dropped(tag, &attrs) {
                    continue;
                }
                out.push_str(&format!("<{tag}"));
                for (name, value) in attrs.iter().filter_map(|a| kept(tag, a)) {
                    out.push_str(&format!(" {name}=\""));
                    escaped(&value, &mut out);
                    out.push('"');
                }
                out.push('>');
                let html = name.ns == ns!(html);
                if html && VOID.contains(&tag) {
                    continue;
                }
                if tag == "style" {
                    let mut css = String::new();
                    for child in node.children.borrow().iter() {
                        if let NodeData::Text { contents } = &child.data {
                            css.push_str(&contents.borrow());
                        }
                    }
                    let mut written = String::with_capacity(css.len());
                    styles(&css, &mut written);
                    // In an SVG, a style is read as any text is.
                    out.push_str(&if html { written } else { written.replace('&', "&amp;") });
                    out.push_str("</style>");
                    continue;
                }
                // The first line break in one of these isn't counted.
                if html && matches!(tag, "pre" | "textarea" | "listing") {
                    out.push('\n');
                }
                todo.push(Step::Close(tag.to_string()));
                todo.extend(below(&node));
                if let Some(inside) = template_contents.borrow().as_ref() {
                    todo.extend(below(inside));
                }
            }
            _ => {}
        }
    }
    out
}

/// The tag an element is written with, or none if its name can't be. Those
/// whose text is never read as markup are written as ones whose text is
/// escaped.
fn tag(name: &QualName) -> Option<&str> {
    match &*name.local {
        "xmp" | "plaintext" => Some("pre"),
        tag => (tag.starts_with(|c: char| c.is_ascii_alphabetic()) && is_name(tag)).then_some(tag),
    }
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

pub(crate) fn is_page(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".html") || lower.ends_with(".htm")
}

/// Only what a page is drawn with is served as itself. The rest is text,
/// or bytes nothing draws.
pub(crate) fn mime(name: &str, bytes: &[u8]) -> &'static str {
    match name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref() {
        // Any other encoding could be read as another page than the one cleaned.
        Some("html" | "htm") if std::str::from_utf8(bytes).is_ok() => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        // Only ever run in a page's own window (lab.rs); a frame runs nothing.
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("json") => "application/json",
        Some("wasm") => "application/wasm",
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
pub(crate) fn decoded(path: &str) -> Option<String> {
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
    match found() {
        Some((name, bytes)) => {
            let kind = mime(&name, &bytes);
            let body = if kind.starts_with("text/html") { cleaned(&String::from_utf8_lossy(&bytes)).into_bytes() } else { bytes };
            respond(request, StatusCode::OK, kind, body, policy(&host))
        }
        None => not_handed_over(request),
    }
}

/// What a frame is told for a file that isn't one of the item's.
pub(crate) fn not_handed_over(request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    respond(request, StatusCode::NOT_FOUND, "text/plain; charset=utf-8", b"This file isn't among the ones Claude handed over.".to_vec(), "sandbox; default-src 'none'".into())
}

/// A file as a page's frame or window is given it: in pieces if asked,
/// never cached, and saying what it may do.
pub(crate) fn respond(request: &Request<Vec<u8>>, mut status: StatusCode, kind: &str, mut body: Vec<u8>, policy: String) -> Response<Vec<u8>> {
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
        assert_eq!(cleaned(page).replace("&gt;", ">"), page);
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
            r#"<a ping="https://x" href="b.html">b</a>"#, r#"<svg><a xlink:show="new" href="https://x">a</a></svg>"#,
            r#"<select><style></select><link rel=preconnect href=//x></style></select>"#, r#"<select><xmp></select><a target=_blank href=//x></xmp></select>"#,
            r#"<style>a::before{content:"</style ><link rel=preconnect>"}</style>"#, "<plaintext><link rel=preconnect>", "<title><link rel=preconnect></title>", "<a<link rel=preconnect>", "<p a<link='1' b>",
        ] {
            let out = cleaned(bad).to_lowercase();
            // Only a letter, `/`, `!` or `?` after a `<` begins a tag.
            let begins = |t: &&str| t.starts_with(|c: char| c.is_ascii_alphabetic() || "/!?".contains(c));
            for tag in out.split('<').skip(1).filter(begins).map(|t| t.split('>').next().unwrap()) {
                for no in ["connect", "dns-", "target=", "//x", "iframe", "ping", "refresh", "show="] {
                    assert!(!tag.contains(no) || tag.contains("title="), "{bad} gave {out}");
                }
            }
        }
    }

    #[test]
    fn what_a_page_shows_survives() {
        for (from, to) in [
            ("<pre>\n\na</pre>", "<pre>\n\na</pre>"),
            ("<xmp><b></xmp>", "<pre>\n&lt;b&gt;</pre>"),
            ("<div><template shadowrootmode=open><b>x</b></template>y</div>", "<div><template shadowrootmode=\"open\"><b>x</b></template>y</div>"),
            ("<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 4.01//EN\">", "<!DOCTYPE html PUBLIC \"-//W3C//DTD HTML 4.01//EN\">"),
            ("<p>Use Map<String,Integer> here</p><p>b</p>", "<p>Use Map here</p><p>b</p>"),
            ("<style>.a/* both */.b{}</style>", "<style>.a/**/.b{}</style>"),
            ("<svg><style>a{b:url('?x&amp;copy=1')}</style></svg>", "<style>a{b:url('?x&amp;copy=1')}</style>"),
            ("<svg><image xlink:href=a.png /></svg>", "<svg><image xlink:href=\"a.png\"></image></svg>"),
            ("<video controls><source src=a.mp4></video>", "<video controls=\"\"><source src=\"a.mp4\"></video>"),
            ("<style>@media (400px<width<=9px){a::before{content:'<b>'}} /* don't */ b{background:url(data:image/svg+xml,<svg>)}</style>", "<style>@media (400px< width<=9px){a::before{content:'\\3c b>'}} /**/ b{background:url(data:image/svg+xml,\\3c svg>)}</style>"),
        ] {
            assert!(cleaned(from).contains(to), "{from} gave {}", cleaned(from));
        }
    }

    #[test]
    fn a_link_to_the_web_is_threshold_s_to_open() {
        let at = u("threshold-page://ab-1/a/index.html");
        for (href, to) in [("https://example.com/a?b=1&amp;c=ü#d", Some("https://example.com/a?b=1&c=%C3%BC#d")), ("mailto:a@example.com", Some("mailto:a@example.com")), ("//example.com/x", Some("https://example.com/x")), ("javascript:alert(1)", None), ("file:///etc/hosts", None), ("b.html?to=x", None)] {
            let html = cleaned(&format!("<a href=\"{href}\">x</a>"));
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
