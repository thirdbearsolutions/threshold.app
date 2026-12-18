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

/// Whether the `<link` tag `tag` starts with, up to its `>`, is plainly a
/// stylesheet or an icon: attributes in the ordinary forms, one `rel`, and
/// no second `<` that could be a tag of its own.
fn is_plain_link(tag: &str) -> bool {
    let Some((inside, _)) = tag["<link".len()..].split_once('>') else { return false };
    if inside.contains('<') {
        return false;
    }
    let mut rest = inside.trim_end().trim_end_matches('/');
    let mut rels = 0;
    loop {
        let next = rest.trim_start_matches(|c: char| c.is_ascii_whitespace());
        if next.is_empty() {
            return rels == 1;
        }
        // Attributes are set apart by a space.
        if next.len() == rest.len() {
            return false;
        }
        let n = next.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).unwrap_or(next.len());
        let (name, after) = next.split_at(n);
        if name.is_empty() {
            return false;
        }
        let value;
        (value, rest) = match after.strip_prefix('=') {
            None => ("", after),
            Some(v) => match v.chars().next() {
                Some(q @ ('"' | '\'')) => match v[1..].split_once(q) {
                    Some(found) => found,
                    None => return false,
                },
                _ => v.split_at(v.find(|c: char| c.is_ascii_whitespace()).unwrap_or(v.len())),
            },
        };
        if name.eq_ignore_ascii_case("rel") {
            rels += 1;
            if !["stylesheet", "icon", "shortcut icon"].contains(&value.to_ascii_lowercase().as_str()) {
                return false;
            }
        }
    }
}

/// The page with every other `<link>` made into a tag that means nothing.
/// `preconnect` and `dns-prefetch` open a connection whatever the policy
/// says, and that alone tells someone the page was looked at.
fn without_hints(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut done = 0;
    for (at, _) in lower.match_indices("<link") {
        out.push_str(&html[done..at]);
        out.push_str(if is_plain_link(&html[at..]) { "<" } else { "<x-" });
        done = at + 1;
    }
    out.push_str(&html[done..]);
    out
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
        // Any other encoding could hide a tag from `without_hints`.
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
            let bytes = match String::from_utf8(bytes) {
                Ok(html) if kind.starts_with("text/html") => without_hints(&html).into_bytes(),
                Ok(text) => text.into_bytes(),
                Err(e) => e.into_bytes(),
            };
            (StatusCode::OK, kind, bytes, policy(&host))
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
        let log = review(dir.path(), "a.jsonl", &[("index.html", b"<h1>hi</h1>"), ("img/a b.png", b"\x89PNG"), ("notes", b"text")]);
        let at = base(&log, 1);
        let r = get(&log, &format!("{at}index.html?x#y"), None);
        assert_eq!((r.status().as_u16(), r.body().as_slice()), (200, b"<h1>hi</h1>".as_slice()));
        let csp = r.headers()["content-security-policy"].to_str().unwrap();
        assert!(csp.starts_with("sandbox; default-src 'none'; ") && !csp.contains("script") && !csp.contains("allow-") && !csp.contains("http") && !csp.contains('*'), "{csp}");
        assert!(csp.contains(&format!("img-src {} data:", at.trim_end_matches('/'))), "{csp}");
        assert_eq!(get(&log, &format!("{at}img/a%20b.png"), None).headers()["content-type"], "image/png");
        let odd = review(dir.path(), "c.jsonl", &[("a b/ü#?.HTML", b"odd")]);
        assert_eq!(get(&odd, &address(&odd, 1, "a b/ü#?.HTML").unwrap(), None).body(), b"odd");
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
    fn a_link_that_is_not_plainly_a_stylesheet_means_nothing() {
        for kept in [
            r#"<link rel="stylesheet" href="style.css">"#, "<LINK REL=stylesheet href=a/b.css />", r#"<link href='a.css' rel='StyleSheet' media="(min-width: 3px)">"#,
            r#"<link rel="icon" href="i.png">"#, "<p>ünï</p><link\n  rel=\"stylesheet\"\n  href=\"s.css\"\n>",
        ] {
            assert_eq!(without_hints(kept), kept);
        }
        for gone in [
            r#"<link rel="preconnect" href="https://x">"#, r#"<link rel="stylesheet preconnect" href="https://x">"#, r#"<link rel="pre&#99;onnect" href="https://x">"#,
            r#"<link rel=preconnect rel=stylesheet href=https://x>"#, r#"<link rel=stylesheet rel=preconnect>"#, r#"<link/rel=dns-prefetch href=//x>"#, r#"<link rel = preconnect href=//x>"#,
            r#"<link rel="stylesheet"rel="preconnect">"#, "<link rel=preconnect", "<LiNk\tReL=PreConnect href=//x>", "<link>",
        ] {
            assert!(without_hints(gone).to_lowercase().starts_with("<x-link"), "{gone}");
        }
        // One inside what looks like an attribute of another is found too.
        let both = r#"<a title="<link rel=stylesheet title='"><link rel=preconnect href=//x>'>"#;
        assert_eq!(without_hints(both).matches("<x-link").count(), 2);
    }

    #[test]
    fn the_frame_goes_only_where_threshold_sent_it() {
        let u = |s: &str| tauri::Url::parse(s).unwrap();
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
