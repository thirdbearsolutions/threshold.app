//! How a downloaded Threshold moves to a newer release.
//!
//! Only builds made by scripts/release.sh do this (it sets
//! THRESHOLD_RELEASE at compile time). One built from a checkout is kept
//! current by scripts/auto-install.sh instead, and never asks GitHub.
//!
//! A release build looks at the newest GitHub release shortly after it
//! starts and every few hours after, and downloads a newer one in the
//! background. The updater checks the download against the public key in
//! tauri.conf.json before handing it over. It is put in place when the
//! person clicks "Update ready · Restart", or else when they quit.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

const FIRST_CHECK: Duration = Duration::from_secs(10);
const CHECK_EVERY: Duration = Duration::from_secs(4 * 60 * 60);

/// Whether this is a published build, and so updates from releases.
pub(crate) fn is_release() -> bool {
    option_env!("THRESHOLD_RELEASE").is_some()
}

/// The release downloaded and waiting, if there is one.
#[derive(Default)]
pub(crate) struct Waiting(Mutex<Option<(Update, Vec<u8>)>>);

/// The .app a running binary is in.
fn bundle_of(exe: &Path) -> Option<PathBuf> {
    exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf)
}

/// Whether the copy at `bundle` can be replaced at all. One opened from
/// the disk image, or that macOS is running from a read-only stand-in
/// because it was never moved out of Downloads, can't be.
fn replaceable(bundle: &Path) -> bool {
    !bundle.starts_with("/Volumes") && !bundle.components().any(|c| c.as_os_str() == "AppTranslocation")
}

/// Whether replacing it needs no password: quitting must never ask for
/// one. Moving the .app aside takes write access to its folder and to the
/// .app itself, which another account may have installed.
fn writable(bundle: &Path) -> bool {
    let can_write = |p: &Path| std::process::Command::new("/bin/test").arg("-w").arg(p).status().is_ok_and(|s| s.success());
    bundle.parent().is_some_and(can_write) && can_write(bundle)
}

fn bundle() -> Option<PathBuf> {
    bundle_of(&std::env::current_exe().ok()?)
}

/// Start looking for newer releases.
pub(crate) fn start(app: &AppHandle) {
    if !is_release() || !bundle().is_some_and(|b| replaceable(&b)) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            // Offline, or GitHub is down: the next round tries again.
            if let Err(e) = fetch(&app).await {
                eprintln!("looking for a newer Threshold: {e}");
            }
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

async fn fetch(app: &AppHandle) -> tauri_plugin_updater::Result<()> {
    let Some(update) = app.updater()?.check().await? else {
        // Nothing newer than this build, so a release downloaded earlier
        // has been withdrawn.
        app.state::<Waiting>().0.lock().unwrap().take();
        return Ok(());
    };
    if version(app).as_ref() == Some(&update.version) {
        return Ok(());
    }
    let bytes = update.download(|_, _| {}, || {}).await?;
    *app.state::<Waiting>().0.lock().unwrap() = Some((update, bytes));
    // Offered at once, not on the window's next look.
    let _ = app.emit("update-ready", ());
    Ok(())
}

/// The version waiting to be installed.
pub(crate) fn version(app: &AppHandle) -> Option<String> {
    app.state::<Waiting>().0.lock().unwrap().as_ref().map(|(u, _)| u.version.clone())
}

/// Put the waiting release in place and reopen into it.
pub(crate) fn restart(app: &AppHandle) -> Result<(), String> {
    let (update, bytes) = app.state::<Waiting>().0.lock().unwrap().take().ok_or("no update is waiting")?;
    if let Err(e) = update.install(&bytes) {
        // Still downloaded, so the button can be tried again.
        *app.state::<Waiting>().0.lock().unwrap() = Some((update, bytes));
        return Err(format!("couldn't install the update: {e}"));
    }
    // Not `restart`, which skips the exit event that the window's size and
    // position are saved on. Nothing is waiting by then, so on_quit is idle.
    app.request_restart();
    Ok(())
}

/// Put the waiting release in place on the way out, for the next launch.
pub(crate) fn on_quit(app: &AppHandle) {
    if !bundle().is_some_and(|b| writable(&b)) {
        return;
    }
    let waiting = app.state::<Waiting>().0.lock().unwrap().take();
    if let Some((update, bytes)) = waiting {
        if let Err(e) = update.install(&bytes) {
            eprintln!("installing the update: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_copy_somebody_installed_is_replaced() {
        let at = |p: &str| bundle_of(Path::new(p)).map(|b| replaceable(&b));
        assert_eq!(at("/Applications/Threshold.app/Contents/MacOS/threshold-desktop"), Some(true));
        assert_eq!(at("/Volumes/Threshold/Threshold.app/Contents/MacOS/threshold-desktop"), Some(false));
        assert_eq!(at("/private/var/folders/x/T/AppTranslocation/1/d/Threshold.app/Contents/MacOS/threshold-desktop"), Some(false));
        assert_eq!(at("/src/target/debug/threshold-desktop"), None, "not in a bundle");
    }

    #[test]
    fn an_app_or_folder_we_cannot_write_to_is_noticed() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join("Threshold.app");
        std::fs::create_dir(&app).unwrap();
        let mode = |p: &Path, m| std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
        assert!(writable(&app));
        mode(&app, 0o555);
        assert!(!writable(&app), "the app itself");
        mode(&app, 0o755);
        mode(tmp.path(), 0o555);
        assert!(!writable(&app), "its folder");
        mode(tmp.path(), 0o755);
    }

    #[test]
    fn a_build_from_a_checkout_is_not_a_release() {
        assert!(!is_release());
    }
}
