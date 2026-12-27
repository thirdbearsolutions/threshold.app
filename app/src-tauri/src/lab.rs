//! Pages Claude made that run scripts, each run in a window of its own.
//!
//! A page in the review's frame can do nothing but be looked at (see
//! `pages`). A page that needs its scripts, a simulation or a chart you can
//! drag, gets a window instead: its own web process, so a page stuck in a
//! loop can't freeze the review, and on a Mac with WebRTC turned off, which
//! a content policy doesn't govern. Its scripts have:
//!
//! - no network: the policy below allows nothing but the item's own files,
//!   and the window goes nowhere else, not even to the browser, since a
//!   script could send the reviewer's browser anywhere. What a policy
//!   doesn't govern, such as a `preconnect` a script adds, goes through a
//!   proxy that is a dead end inside Threshold (`dead_end`);
//! - no route to the app: the window has no capabilities, and every one of
//!   Threshold's commands refuses a call from it (`refuses`);
//! - no storage shared with anything: each window's data store is its own
//!   and forgotten when it closes, and the page's origin is opaque.
//!
//! It is off until the reviewer turns it on in Settings, and only offered
//! on a Mac, the one place it is checked (`scripts/lab-check.sh`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::http::{Request, Response, StatusCode};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder};
use threshold_core::Body;

use crate::pages;

pub const SCHEME: &str = "threshold-lab";

/// What a window's label starts with when it shows a page that runs.
const LABEL: &str = "lab-";

/// Which review each open window's page comes from, by the window's host.
/// A window keeps showing its page while the review around it changes.
#[derive(Default)]
pub struct Labs(Mutex<HashMap<String, PathBuf>>);

/// Whether a window or webview is one of these.
pub fn is_lab(label: &str) -> bool {
    label.starts_with(LABEL)
}

/// Whether this build may run a page's scripts at all. Only on a Mac, or
/// in a build from source told to for a trial of it.
pub fn available() -> bool {
    cfg!(target_os = "macos") || (cfg!(debug_assertions) && std::env::var_os("THRESHOLD_LAB_TRIAL").is_some())
}

fn setting_file() -> PathBuf {
    let home = std::env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."));
    home.join(".threshold").join("run-page-scripts")
}

/// Whether the reviewer has turned it on.
pub fn is_on() -> bool {
    available() && setting_file().is_file()
}

/// What a page that runs may do. Its own item is named by host, so one
/// item can't draw on another, and nothing else is named at all: no
/// `connect-src`, no frames, no workers.
pub fn policy(host: &str) -> String {
    let own = format!("{SCHEME}://{host}");
    format!(
        "sandbox allow-scripts; default-src 'none'; script-src {own} 'unsafe-inline' 'unsafe-eval'; style-src {own} 'unsafe-inline'; img-src {own} data: blob:; media-src {own} data: blob:; font-src {own} data:; connect-src 'none'; frame-src 'none'; child-src 'none'; worker-src 'none'; manifest-src 'none'; base-uri 'none'; form-action 'none'"
    )
}

/// The window's host for an item: which review, and which item in it.
fn host(log: &Path, item: u64) -> String {
    format!("{}-{item}", pages::review_key(log))
}

/// A file's address in its window. Names are written as `pages` writes them.
fn address(host: &str, name: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~/".contains(&b);
    let path: String = name.bytes().map(|b| if plain(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("{SCHEME}://{host}/{path}")
}

/// Where a window may go: its own item's files, and nowhere else.
pub fn may_open(own_host: Option<&str>, url: &Url) -> bool {
    url.scheme() == SCHEME && own_host.is_some() && url.host_str() == own_host
}

/// The host a window was opened on, from its label.
pub fn host_of(label: &str) -> Option<&str> {
    label.strip_prefix(LABEL)
}

/// Answer one request from a window. A page is served as it was written,
/// scripts and all: what keeps it in is the policy and the window, not the
/// markup.
pub fn serve(labs: &Labs, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let host = request.uri().host().unwrap_or_default().to_string();
    let ours = request.uri().scheme_str() == Some(SCHEME);
    let log = labs.0.lock().unwrap_or_else(|e| e.into_inner()).get(&host).cloned().filter(|_| ours);
    // Before the page itself: the window is opened on nothing while it is
    // made safe, then sent to the page.
    if log.is_some() && request.uri().path() == "/" {
        return pages::respond(request, StatusCode::OK, "text/html; charset=utf-8", b"<!DOCTYPE html><title></title>".to_vec(), policy(&host));
    }
    let found = || -> Option<(String, Vec<u8>)> {
        let log = log.as_deref()?;
        let item = host.rsplit_once('-')?.1.parse().ok()?;
        let name = pages::decoded(request.uri().path())?;
        let bytes = pages::item_bytes(log, &threshold_core::read_session(log), item, &name).ok()?;
        Some((name, bytes))
    };
    match found() {
        Some((name, bytes)) => {
            let kind = pages::mime(&name, &bytes);
            pages::respond(request, StatusCode::OK, kind, bytes, policy(&host))
        }
        None => pages::not_handed_over(request),
    }
}

/// What every command says to a call from one of these windows.
pub const REFUSED: &str = "A page that runs its scripts can't reach Threshold.";

#[derive(serde::Serialize)]
pub struct LabSetting {
    available: bool,
    on: bool,
}

#[tauri::command]
pub fn lab_setting() -> LabSetting {
    LabSetting { available: available(), on: is_on() }
}

#[tauri::command]
pub fn set_lab_setting(on: bool) -> Result<(), String> {
    if !available() {
        return Err("Pages that run scripts are only run on a Mac.".into());
    }
    let file = setting_file();
    if on {
        std::fs::create_dir_all(file.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?;
        std::fs::write(&file, "on\n").map_err(|e| e.to_string())
    } else {
        match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}

/// Open a page of an item of the review on screen in a window of its own,
/// with its scripts running. A window already open on that item comes to
/// the front on this page.
#[tauri::command]
pub async fn run_page(app: AppHandle, item: u64, name: String) -> Result<(), String> {
    if !is_on() {
        return Err(match available() {
            true => "Turn on Run pages' scripts in Threshold ▸ Settings… first.".into(),
            false => "Pages that run scripts are only run on a Mac.".into(),
        });
    }
    let log = crate::session_path_for(&app).ok_or("this review has no session log")?;
    let events = threshold_core::read_session(&log);
    if !pages::is_page(&name) {
        return Err(format!("{name} isn't a web page"));
    }
    pages::item_bytes(&log, &events, item, &name)?;
    let title = events
        .iter()
        .find_map(|e| match &e.body {
            Body::Item { title, .. } if e.seq == item => Some(title.clone()),
            _ => None,
        })
        .unwrap_or_default();
    let host = host(&log, item);
    let label = format!("{LABEL}{host}");
    let page = Url::parse(&address(&host, &name)).map_err(|e| e.to_string())?;
    if let Some(open) = app.get_webview_window(&label) {
        open.navigate(page).map_err(|e| e.to_string())?;
        return open.set_focus().map_err(|e| e.to_string());
    }
    // One window per item: a second press while the first is being made
    // waits for that one rather than making, or unmaking, another.
    if app.state::<Labs>().0.lock().unwrap_or_else(|e| e.into_inner()).insert(host.clone(), log.clone()).is_some() {
        return Ok(());
    }
    let start = Url::parse(&format!("{SCHEME}://{host}/")).map_err(|e| e.to_string())?;
    let proxy = match dead_end() {
        Some(port) => port,
        None => {
            forget(&app, &host);
            return Err("Threshold couldn't make its dead end for a page's network, so the page isn't run.".into());
        }
    };
    let builder = WebviewWindowBuilder::new(&app, &label, WebviewUrl::CustomProtocol(start))
        .title(format!("{title} · {name} · running on its own, not part of the change"))
        .inner_size(1000.0, 760.0)
        // A data store of its own, forgotten when it closes. (WebKitGTK's
        // throwaway context has none of Threshold's schemes, so a trial
        // there shares the app's; the page's origin is opaque either way.)
        .incognito(cfg!(target_os = "macos"))
        // Nothing it asks for leaves the window: a new window, a download,
        // or a link to the web would each reach the network.
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .on_download(|_, _| false);
    // On a Mac the proxy is put on the window's own data store by `sealed`,
    // so that an older macOS refuses the page rather than failing to start
    // Threshold. Elsewhere (a trial) Tauri puts it on.
    #[cfg(not(target_os = "macos"))]
    let builder = builder.proxy_url(Url::parse(&format!("http://127.0.0.1:{proxy}")).map_err(|e| e.to_string())?);
    let built = builder.build();
    let window = match built {
        Ok(w) => w,
        Err(e) => {
            forget(&app, &host);
            return Err(e.to_string());
        }
    };
    let gone = app.clone();
    let closed = host.clone();
    window.on_window_event(move |e| {
        if let tauri::WindowEvent::Destroyed = e {
            forget(&gone, &closed);
        }
    });
    let (tx, rx) = std::sync::mpsc::channel();
    let asked = window.with_webview(move |w| {
        let _ = tx.send(sealed(w, proxy));
    });
    let ready = asked.map_err(|e| e.to_string()).and_then(|_| rx.recv_timeout(Duration::from_secs(5)).map_err(|_| "the page's window didn't answer".to_string())?);
    if let Err(e) = ready {
        let _ = window.destroy();
        return Err(e);
    }
    window.navigate(page).map_err(|e| e.to_string())
}

/// For a trial of this away from a Mac (a debug build with
/// THRESHOLD_LAB_TRIAL), `THRESHOLD_LAB_TRIAL_OPEN=<item>:<file>` runs that
/// page of the review Threshold opened with, as Run it would.
pub fn trial(app: &AppHandle) {
    if !cfg!(debug_assertions) || std::env::var_os("THRESHOLD_LAB_TRIAL").is_none() {
        return;
    }
    let Some((item, name)) = std::env::var("THRESHOLD_LAB_TRIAL_OPEN").ok().and_then(|s| s.split_once(':').and_then(|(i, n)| Some((i.parse().ok()?, n.to_string())))) else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(4)).await;
        if let Err(e) = run_page(app, item, name).await {
            eprintln!("threshold: trial: {e}");
        }
    });
}

/// A proxy that goes nowhere: a port of this machine that Threshold holds,
/// and closes every connection to at once. A window's network requests
/// all go to it, so whatever a page asks for, nothing leaves.
fn dead_end() -> Option<u16> {
    static PORT: std::sync::OnceLock<Option<u16>> = std::sync::OnceLock::new();
    let port = PORT.get_or_init(|| {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").ok()?;
        let port = listener.local_addr().ok()?.port();
        std::thread::spawn(move || {
            for c in listener.incoming().flatten() {
                drop(c);
                if cfg!(debug_assertions) {
                    eprintln!("threshold: a page's window tried the network, and got nowhere");
                }
            }
        });
        Some(port)
    });
    *port
}

fn forget(app: &AppHandle, host: &str) {
    app.state::<Labs>().0.lock().unwrap_or_else(|e| e.into_inner()).remove(host);
}

/// Close the gaps the policy leaves, before the page is loaded: on a Mac,
/// WebRTC, whose connections neither a content policy nor a proxy governs,
/// and check that the proxy took. If that can't be done and seen to be
/// done, the page isn't run.
#[cfg(target_os = "macos")]
mod mac {
    use objc2::runtime::AnyObject;
    use std::ffi::{c_char, c_void};
    pub const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;
    #[link(name = "Network", kind = "framework")]
    extern "C" {
        // Since macOS 10.14.
        pub fn nw_endpoint_create_host(host: *const c_char, port: *const c_char) -> *mut AnyObject;
    }
    extern "C" {
        pub fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }
}

#[cfg(target_os = "macos")]
fn sealed(webview: tauri::webview::PlatformWebview, proxy: u16) -> Result<(), String> {
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{msg_send, sel};
    let refused = || "This Mac's WebKit can't turn WebRTC off for one window, so Threshold won't run the page's scripts.".to_string();
    // SAFETY: `inner` is the window's WKWebView, alive for this call, which
    // is on the main thread. Every message is checked for first.
    unsafe {
        let view = webview.inner() as *mut AnyObject;
        let peer = |view: *mut AnyObject| -> Option<*mut AnyObject> {
            let config: *mut AnyObject = msg_send![view, configuration];
            let prefs: *mut AnyObject = if config.is_null() { std::ptr::null_mut() } else { msg_send![config, preferences] };
            (!prefs.is_null()).then_some(prefs)
        };
        let prefs = peer(view).ok_or_else(refused)?;
        let can_set: Bool = msg_send![prefs, respondsToSelector: sel!(_setPeerConnectionEnabled:)];
        let can_read: Bool = msg_send![prefs, respondsToSelector: sel!(_peerConnectionEnabled)];
        if !can_set.as_bool() || !can_read.as_bool() {
            return Err(refused());
        }
        let _: () = msg_send![prefs, _setPeerConnectionEnabled: Bool::NO];
        // Read back from the view itself, not from what was just changed.
        let now = peer(view).ok_or_else(refused)?;
        let on: Bool = msg_send![now, _peerConnectionEnabled];
        if on.as_bool() {
            return Err(refused());
        }
        // Every connection the window makes goes to the dead end. The
        // functions for that came with macOS 14, so they are looked up now,
        // not linked: on an older Mac the page isn't run, and Threshold
        // still starts.
        let no_proxy = || "Pages that run scripts need macOS 14 or later, to keep their window off the network.".to_string();
        let config: *mut AnyObject = msg_send![view, configuration];
        let store: *mut AnyObject = if config.is_null() { std::ptr::null_mut() } else { msg_send![config, websiteDataStore] };
        if store.is_null() {
            return Err(no_proxy());
        }
        let can_set: Bool = msg_send![store, respondsToSelector: sel!(setProxyConfigurations:)];
        let can_read: Bool = msg_send![store, respondsToSelector: sel!(proxyConfigurations)];
        let make = mac::dlsym(mac::RTLD_DEFAULT, c"nw_proxy_config_create_http_connect".as_ptr());
        if !can_set.as_bool() || !can_read.as_bool() || make.is_null() {
            return Err(no_proxy());
        }
        let make: extern "C" fn(*mut AnyObject, *mut AnyObject) -> *mut AnyObject = std::mem::transmute(make);
        let port = std::ffi::CString::new(proxy.to_string()).map_err(|_| no_proxy())?;
        let at = mac::nw_endpoint_create_host(c"127.0.0.1".as_ptr(), port.as_ptr());
        let proxy_config = if at.is_null() { std::ptr::null_mut() } else { make(at, std::ptr::null_mut()) };
        if proxy_config.is_null() {
            return Err(no_proxy());
        }
        let list: *mut AnyObject = msg_send![objc2::class!(NSArray), arrayWithObject: proxy_config];
        let _: () = msg_send![store, setProxyConfigurations: list];
        let config: *mut AnyObject = msg_send![view, configuration];
        let store: *mut AnyObject = msg_send![config, websiteDataStore];
        let proxies: *mut AnyObject = if store.is_null() { std::ptr::null_mut() } else { msg_send![store, proxyConfigurations] };
        let count: usize = if proxies.is_null() { 0 } else { msg_send![proxies, count] };
        if count == 0 {
            return Err(no_proxy());
        }
    }
    Ok(())
}

/// Elsewhere this only runs in a trial, where the check script says what
/// got through.
#[cfg(not(target_os = "macos"))]
fn sealed(_webview: tauri::webview::PlatformWebview, _proxy: u16) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn review(dir: &Path) -> PathBuf {
        let log = dir.join("a.jsonl");
        let assets = threshold_core::assets_dir(&log);
        std::fs::create_dir_all(&assets).unwrap();
        let page: &[u8] = b"<script>document.title='ran'</script><p>hi";
        let path = assets.join(format!("{:x}", Sha256::digest(page)));
        std::fs::write(&path, page).unwrap();
        let item = serde_json::json!({"seq": 1, "at_ms": 1, "from": "agent", "kind": "item", "title": "T", "files": [{"name": "lab/index.html", "path": path, "size": page.len()}]});
        std::fs::write(&log, format!("{item}\n")).unwrap();
        log
    }
    fn get(labs: &Labs, url: &str) -> Response<Vec<u8>> {
        serve(labs, &Request::builder().uri(url).body(vec![]).unwrap())
    }

    #[test]
    fn a_page_that_runs_is_served_whole_and_may_reach_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let log = review(dir.path());
        let labs = Labs::default();
        let at = host(&log, 1);
        let url = address(&at, "lab/index.html");
        // Not before its window is opened.
        assert_eq!(get(&labs, &url).status().as_u16(), 404);
        labs.0.lock().unwrap().insert(at.clone(), log.clone());
        let r = get(&labs, &url);
        assert_eq!(r.status().as_u16(), 200);
        assert!(r.body().starts_with(b"<script>"), "served as written");
        let csp = r.headers()["content-security-policy"].to_str().unwrap();
        assert!(csp.starts_with("sandbox allow-scripts; default-src 'none'; "), "{csp}");
        for no in ["connect-src 'none'", "frame-src 'none'", "child-src 'none'", "worker-src 'none'", "form-action 'none'"] {
            assert!(csp.contains(no), "{no} in {csp}");
        }
        assert!(!csp.contains("http") && !csp.contains('*') && !csp.contains("allow-same-origin") && !csp.contains("allow-popups") && !csp.contains("allow-top"), "{csp}");
        for part in csp.split("; ").filter(|p| p.contains("://")) {
            assert!(part.split(' ').skip(1).all(|s| s == format!("{SCHEME}://{at}") || s.starts_with('\'') || s.ends_with(':')), "{part}");
        }
        // The window's blank start is its own too.
        assert_eq!(get(&labs, &format!("{SCHEME}://{at}/")).headers()["content-security-policy"].to_str().unwrap(), csp);
        // Nothing of another item, review or folder.
        for bad in [format!("{SCHEME}://{}/lab/index.html", host(&log, 2)), format!("{SCHEME}://{at}/../a.jsonl"), format!("{SCHEME}://{at}/lab/%2e%2e/x"), format!("{}://{}/lab/index.html", pages::SCHEME, at)] {
            assert_eq!(get(&labs, &bad).status().as_u16(), 404, "{bad}");
        }
    }

    #[test]
    fn a_window_goes_only_to_its_own_item() {
        let at = "abc-3";
        let own = Url::parse(&address(at, "a b/index.html")).unwrap();
        assert!(may_open(Some(at), &own));
        assert!(may_open(Some(at), &own.join("other.html#x").unwrap()));
        for no in [
            "threshold-lab://abc-4/index.html",
            "threshold-page://abc-3/index.html",
            "https://example.com/",
            "about:blank",
            "tauri://localhost/index.html",
            "http://tauri.localhost/",
            "data:text/html,x",
            "blob:threshold-lab://abc-3/1",
            "file:///etc/hosts",
        ] {
            assert!(!may_open(Some(at), &Url::parse(no).unwrap()), "{no}");
        }
        assert!(!may_open(None, &own), "a window that isn't one of these");
        assert_eq!(host_of("lab-abc-3"), Some(at));
        assert!(is_lab("lab-abc-3") && !is_lab("main"));
    }

    #[test]
    fn it_is_off_until_turned_on() {
        // In a test build without the trial variable, and not on a Mac,
        // nothing can turn it on.
        if !cfg!(target_os = "macos") && std::env::var_os("THRESHOLD_LAB_TRIAL").is_none() {
            assert!(!available() && !is_on());
            assert!(set_lab_setting(true).is_err());
        }
    }
}
