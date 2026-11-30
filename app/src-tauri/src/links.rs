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
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Runtime, Url};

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
        // `mailto:?subject=…` is a real link: a message with no recipient yet.
        "mailto" if !url.path().is_empty() || url.query().is_some_and(|q| !q.is_empty()) => Ok(url),
        "http" | "https" | "mailto" => Err("That link has no address.".into()),
        other => Err(format!("Threshold only opens http, https and mailto links, not {other}:")),
    }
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

/// Whether `url` is one of Threshold's own pages: the bundled frontend
/// (`tauri://localhost` on macOS and Linux, `http(s)://tauri.localhost`
/// on Windows), the dev server in a debug build, or a blank page.
pub fn is_own_page(url: &Url, dev: bool) -> bool {
    match (url.scheme(), url.host_str()) {
        ("tauri", Some("localhost")) => true,
        ("about", _) => url.as_str() == "about:blank",
        ("http" | "https", Some("tauri.localhost")) => url.port().is_none() && url.username().is_empty(),
        // The dev server's own port, not whatever else runs on this
        // machine: a write-up's link to a local preview is still a link.
        ("http", Some("localhost")) => dev && url.port() == Some(DEV_PORT),
        _ => false,
    }
}

/// Refuses every navigation away from Threshold's own pages, and opens
/// the refused address in the browser when it is a link that may be.
pub fn guard<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("links")
        .on_navigation(|_webview, url| {
            if is_own_page(url, cfg!(debug_assertions)) {
                return true;
            }
            let _ = open(url.as_str());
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
    fn only_thresholds_own_pages_may_load_in_the_window() {
        let u = |s: &str| Url::parse(s).unwrap();
        assert!(is_own_page(&u("tauri://localhost/index.html"), false));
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
            "http://127.0.0.1:1500/",
        ] {
            assert!(!is_own_page(&u(away), true), "{away}");
        }
    }
}
