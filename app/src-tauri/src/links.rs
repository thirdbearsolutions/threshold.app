//! Links leave the app; the app never leaves the review.
//!
//! A rendered Markdown file is full of links to the things a review is
//! about: the preview, the pull request, the ticket. Following one inside
//! the webview would replace Threshold's own page with the link's, so a
//! link is handed to the system instead, which opens it in the default
//! browser (or mail client, for `mailto:`).
//!
//! Two layers. The UI catches every way of activating a link and calls
//! `open_external`. Under it, `guard` refuses any navigation of the
//! webview away from Threshold's own pages and forwards what it refused,
//! so a rendering path that forgets the first layer still cannot take the
//! window off the review.

use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Emitter, Runtime, Url};

/// Longer than any real link, short enough to be an argument.
const MAX_LEN: usize = 4096;

/// The dev server's port (`devUrl` in tauri.conf.json).
const DEV_PORT: u16 = 1500;

/// The address to hand to the system for `raw`, or why not.
///
/// Only `http`, `https` and `mailto`: the text comes from an agent's
/// branch, and the system opener would as happily launch a `file:` path
/// or another app's URL scheme. Parsing first means what is passed on is
/// the normalised address, which cannot start with a dash or carry a
/// control character.
pub fn external_url(raw: &str) -> Result<Url, String> {
    if raw.len() > MAX_LEN {
        return Err("That link is too long to open.".into());
    }
    let url = Url::parse(raw.trim()).map_err(|_| "That link is not a full address.".to_string())?;
    match url.scheme() {
        "http" | "https" if url.host_str().is_some_and(|h| !h.is_empty()) => Ok(url),
        "mailto" => mail_link(url),
        "http" | "https" => Err("That link has no address.".into()),
        other => Err(format!("Threshold only opens http, https and mailto links, not {other}:")),
    }
}

/// The parts of a `mailto:` link a write-up has a use for.
const MAIL_FIELDS: [&str; 5] = ["to", "cc", "bcc", "subject", "body"];

/// A `mailto:` link with only its addresses, subject and body kept. Mail
/// apps take other fields too, and some have attached a local file named
/// by one: a link from an agent's branch does not get to say that.
fn mail_link(mut url: Url) -> Result<Url, String> {
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| MAIL_FIELDS.contains(&k.to_ascii_lowercase().as_str()))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if kept.is_empty() {
        url.set_query(None);
    } else {
        url.query_pairs_mut().clear().extend_pairs(kept);
    }
    // `mailto:?subject=…` is a real link: a message with no recipient yet.
    if url.path().is_empty() && url.query().is_none() {
        return Err("That link has no address.".into());
    }
    Ok(url)
}

/// The command that opens `url` with the system's default handler.
fn opener(url: &Url) -> Command {
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("/usr/bin/open");
    #[cfg(target_os = "windows")]
    let mut cmd = {
        // Not `cmd /c start`, which would read `&` in a query string as
        // the end of the command.
        let mut c = Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut cmd = Command::new("xdg-open");
    cmd.arg(url.as_str());
    cmd
}

/// Hand `raw` to the system, if it is a link Threshold opens.
pub fn open(raw: &str) -> Result<(), String> {
    let url = external_url(raw)?;
    let mut child = opener(&url).spawn().map_err(|e| format!("Could not open the link: {e}"))?;
    // Reaped off the calling thread, so the opener never lingers as a
    // zombie and a slow one never holds up the UI.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[tauri::command]
pub fn open_external(url: String) -> Result<(), String> {
    open(&url)
}

/// Whether `url` is Threshold's own page: the bundled frontend
/// (`tauri://localhost` on macOS and Linux, `http(s)://tauri.localhost`
/// on Windows), the dev server in a debug build, or a blank page.
///
/// The page, not the origin. Threshold is one page and never moves to
/// another, and a relative link in a document (`../src/foo.ts`) resolves
/// to a path on this same origin: letting it load would reload the app
/// over the review.
pub fn is_own_page(url: &Url, dev: bool) -> bool {
    let entry = matches!(url.path(), "" | "/" | "/index.html");
    match (url.scheme(), url.host_str()) {
        ("tauri", Some("localhost")) => entry,
        ("about", _) => url.as_str() == "about:blank",
        ("http" | "https", Some("tauri.localhost")) => entry && url.port().is_none() && url.username().is_empty(),
        // The dev server's own port, not whatever else runs on this
        // machine: a write-up's link to a local preview is still a link.
        ("http", Some("localhost")) => dev && entry && url.port() == Some(DEV_PORT),
        _ => false,
    }
}

/// Whether `url` is on the origin Threshold is served from, whatever
/// the path.
fn is_own_origin(url: &Url, dev: bool) -> bool {
    let mut root = url.clone();
    root.set_path("/");
    root.set_query(None);
    root.set_fragment(None);
    is_own_page(&root, dev)
}

/// No more than one forwarded address in this long. A person does not
/// follow links faster, and a page that somehow asks to navigate over
/// and over must not turn into a stream of browser tabs.
const FORWARD_EVERY: Duration = Duration::from_secs(1);

/// Whether a forward at `now` is allowed, given when the last one was.
fn may_forward(last: &mut Option<Instant>, now: Instant) -> bool {
    if last.is_some_and(|t| now.duration_since(t) < FORWARD_EVERY) {
        return false;
    }
    *last = Some(now);
    true
}

/// Send an address the window refused to the browser, if it is a link
/// to somewhere else. A path on Threshold's own origin is a relative
/// link from a document, and goes nowhere.
pub fn forward(url: &Url) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    if is_own_origin(url, cfg!(debug_assertions)) {
        return;
    }
    if !may_forward(&mut LAST.lock().unwrap_or_else(|e| e.into_inner()), Instant::now()) {
        return;
    }
    if let Err(e) = open(url.as_str()) {
        eprintln!("threshold: a link was not opened: {e}");
    }
}

/// Refuses every navigation away from Threshold's own page, and sends
/// the refused address to the browser when it is a link that may go.
pub fn guard<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("links")
        .on_navigation(|webview, url| {
            // A window running a page's scripts stays on that page's files,
            // and sends nothing to the browser: a script could send it
            // anywhere.
            if crate::lab::is_lab(webview.label()) {
                return crate::lab::may_open(crate::lab::host_of(webview.label()), url);
            }
            // A page Claude made, in its frame. Every frame is asked about
            // here, so this is also what keeps that frame where it is.
            if is_own_page(url, cfg!(debug_assertions)) || crate::pages::may_open(url) {
                return true;
            }
            // A link in that page to somewhere on the web.
            if let Some(to) = crate::pages::out(url) {
                forward(&to);
                return false;
            }
            // A link in that page to another of its files is opened by
            // Threshold, so what it says is on screen is.
            if let Some(link) = crate::pages::link(url) {
                let _ = webview.emit("page-link", link);
                return false;
            }
            forward(url);
            false
        })
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_and_mail_links_are_opened() {
        for ok in [
            "https://github.com/example/repo/pull/214",
            "http://localhost:3000/preview?a=1&b=2#top",
            "mailto:someone@example.com?subject=The%20review",
            "mailto:?subject=No%20recipient%20yet",
            "  https://example.com/padded  ",
        ] {
            assert!(external_url(ok).is_ok(), "{ok}");
        }
    }

    #[test]
    fn everything_else_is_refused() {
        for bad in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "x-apple.systempreferences:com.apple.preference.security",
            "vscode://file/etc/passwd",
            "tauri://localhost/index.html",
            "../src/foo.ts",
            "#anchor",
            "/absolute/path",
            "--help",
            "-a Calculator",
            "https://",
            "mailto:",
            "",
        ] {
            assert!(external_url(bad).is_err(), "{bad}");
        }
        assert!(external_url(&format!("https://example.com/{}", "a".repeat(MAX_LEN))).is_err());
    }

    #[test]
    fn what_is_handed_over_cannot_be_read_as_an_option_or_a_second_argument() {
        let url = external_url("https://example.com/a b\tc?q=\"x\" y").unwrap();
        let s = url.as_str();
        assert!(s.starts_with("https://"));
        assert!(!s.contains(' ') && !s.contains('\t') && !s.contains('"'), "{s}");
        let cmd = opener(&url);
        assert_eq!(cmd.get_args().last().unwrap().to_str().unwrap(), s);
    }

    #[test]
    fn a_mail_link_keeps_only_its_addresses_subject_and_body() {
        let url = external_url("mailto:a@example.com?subject=Hi&attach=/etc/passwd&Body=x&attachment=~/.ssh/id_rsa&cc=b@example.com").unwrap();
        assert_eq!(url.as_str(), "mailto:a@example.com?subject=Hi&Body=x&cc=b%40example.com");
        assert!(external_url("mailto:?attach=/etc/passwd").is_err());
        assert_eq!(external_url("mailto:a@example.com?attach=/etc/passwd").unwrap().as_str(), "mailto:a@example.com");
    }

    #[test]
    fn a_refused_path_on_the_apps_own_origin_is_not_sent_to_the_browser() {
        let u = |s: &str| Url::parse(s).unwrap();
        assert!(is_own_origin(&u("tauri://localhost/src/foo.ts"), false));
        assert!(is_own_origin(&u("http://tauri.localhost/a/b?c#d"), false));
        assert!(!is_own_origin(&u("https://example.com/"), false));
    }

    #[test]
    fn forwarding_is_limited_to_one_address_a_second() {
        let start = Instant::now();
        let mut last = None;
        assert!(may_forward(&mut last, start));
        assert!(!may_forward(&mut last, start + Duration::from_millis(200)));
        assert!(may_forward(&mut last, start + Duration::from_millis(1200)));
    }

    #[test]
    fn only_thresholds_own_pages_may_load_in_the_window() {
        let u = |s: &str| Url::parse(s).unwrap();
        assert!(is_own_page(&u("tauri://localhost/index.html"), false));
        assert!(is_own_page(&u("tauri://localhost"), false));
        assert!(is_own_page(&u("tauri://localhost/?x=1#y"), false));
        assert!(is_own_page(&u("http://tauri.localhost/"), false));
        assert!(is_own_page(&u("https://tauri.localhost/"), false));
        assert!(is_own_page(&u("about:blank"), false));
        // The dev server, in a debug build only.
        assert!(is_own_page(&u("http://localhost:1500/"), true));
        assert!(!is_own_page(&u("http://localhost:1500/"), false));
        for away in [
            "https://github.com/",
            "http://tauri.localhost.example.com/",
            "file:///etc/passwd",
            "mailto:a@example.com",
            "tauri://elsewhere.example/x",
            "about:srcdoc",
            "http://tauri.localhost:8080/",
            "http://user@tauri.localhost/",
            "http://localhost:3000/preview",
            // A relative link in a document resolves onto the app's origin.
            "tauri://localhost/src/foo.ts",
            "tauri://localhost/docs/guide.md?tab=2",
            "http://tauri.localhost/src/foo.ts",
            "http://localhost:1500/src/main.ts",
            "http://127.0.0.1:1500/",
        ] {
            assert!(!is_own_page(&u(away), true), "{away}");
        }
    }
}
