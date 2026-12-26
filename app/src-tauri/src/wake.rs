//! Wake: hand a review back to the agent that stopped listening to it.
//!
//! Threshold never starts an agent on its own. The reviewer can give it one
//! command, in Settings, and press **Wake** on a review nobody is listening
//! to; Threshold then runs that command once, from the folder the agent's
//! session belongs to, with the agent's session and the review's log in its
//! environment. What it starts is the reviewer's choice: `claude --resume`,
//! a new Terminal window, or something that calls a coordinator. The note
//! the agent is woken for is already in the review's log, which stays the
//! only thing between the two.
//!
//! The command lives in a file of its own, `~/.threshold/wake-command`, and
//! is changed only after a native dialog shows it and the reviewer allows
//! it, so nothing inside the app's web view can make Threshold run
//! something the reviewer hasn't seen. The phone never offers it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

/// How long one Wake is waited on before the review says nothing came,
/// and before another may be pressed for the same review.
pub const PENDING_FOR: Duration = Duration::from_secs(60);

/// The most of what the command printed that the review shows.
const OUTPUT_TAIL: u64 = 4000;

/// Reviews woken in the last minute, so one press runs one command.
#[derive(Default)]
pub struct Waking(Mutex<HashMap<PathBuf, Instant>>);

fn threshold_home() -> PathBuf {
    let home = std::env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."));
    home.join(".threshold")
}

fn command_file() -> PathBuf {
    threshold_home().join("wake-command")
}

/// The reviewer's wake command, or None when there isn't one.
pub fn read_command(file: &Path) -> Option<String> {
    let text = std::fs::read_to_string(file).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// The placeholders a command may use, and the variable each stands for.
/// A placeholder becomes a quoted reference to its variable, never the
/// value itself, so a session id or a path can't change what the shell
/// runs.
const PLACEHOLDERS: [(&str, &str); 4] = [
    ("{session}", "THRESHOLD_SESSION"),
    ("{log}", "THRESHOLD_LOG"),
    ("{repo}", "THRESHOLD_REPO"),
    ("{cwd}", "THRESHOLD_CWD"),
];

/// The command as the shell gets it: each placeholder turned into a
/// reference to its variable that is one word wherever it stands. Outside
/// quotes it becomes `"$VAR"`; inside the reviewer's double quotes,
/// `${VAR}` (already quoted there); inside single quotes, where nothing
/// expands, the single quotes are closed around `"$VAR"` and reopened.
pub fn expand(cmd: &str) -> String {
    #[derive(Clone, Copy, PartialEq)]
    enum Q { None, Single, Double }
    let mut out = String::with_capacity(cmd.len() + 32);
    let mut q = Q::None;
    let mut rest = cmd;
    'scan: while let Some(c) = rest.chars().next() {
        for (p, var) in PLACEHOLDERS {
            if rest.starts_with(p) {
                out.push_str(&match q {
                    Q::None => format!("\"${var}\""),
                    Q::Double => format!("${{{var}}}"),
                    Q::Single => format!("'\"${var}\"'"),
                });
                rest = &rest[p.len()..];
                continue 'scan;
            }
        }
        // A backslash outside single quotes keeps the next character as it is.
        if c == '\\' && q != Q::Single {
            let mut it = rest.chars();
            out.push(it.next().unwrap());
            if let Some(n) = it.next() {
                out.push(n);
            }
            rest = it.as_str();
            continue;
        }
        q = match (q, c) {
            (Q::None, '\'') => Q::Single,
            (Q::Single, '\'') => Q::None,
            (Q::None, '"') => Q::Double,
            (Q::Double, '"') => Q::None,
            (q, _) => q,
        };
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// Whether the command needs the agent's session to mean anything.
pub fn needs_session(cmd: &str) -> bool {
    cmd.contains("{session}") || cmd.contains("THRESHOLD_SESSION")
}

/// Where the command runs: the folder the agent's session belongs to, as
/// its wait recorded (Claude Code's project directory), else the
/// review's repository, else home. Only a directory that exists.
pub fn run_dir(agent_cwd: Option<&str>, repo: Option<&str>) -> PathBuf {
    [agent_cwd, repo]
        .into_iter()
        .flatten()
        .map(PathBuf::from)
        .find(|p| p.is_absolute() && p.is_dir())
        .unwrap_or_else(|| std::env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("/")))
}

fn output_file(log: &Path) -> PathBuf {
    threshold_core::watchers::watchers_dir(log).join("wake.out")
}

fn exit_file(log: &Path) -> PathBuf {
    threshold_core::watchers::watchers_dir(log).join("wake.exit")
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// What the review shows about Wake: whether there's a command, and
/// whether it needs a session the review doesn't know.
#[derive(Serialize)]
pub struct WakeSetting {
    command: String,
    needs_session: bool,
}

#[tauri::command]
pub fn wake_setting() -> WakeSetting {
    let command = read_command(&command_file()).unwrap_or_default();
    WakeSetting { needs_session: needs_session(&command), command }
}

/// Change the wake command. Clearing it takes effect at once; anything
/// else is shown in a native dialog first, and kept only if the reviewer
/// allows it. Ok(false) when they didn't.
#[tauri::command]
pub async fn set_wake_command(app: AppHandle, command: String) -> Result<bool, String> {
    let command = command.trim().to_string();
    let file = command_file();
    if command.is_empty() {
        return match std::fs::remove_file(&file) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
            Err(e) => Err(format!("couldn't remove {}: {e}", file.display())),
        };
    }
    if command.contains('\n') || command.contains('\0') {
        return Err("The wake command is one line.".into());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog()
        .message(format!(
            "When you press Wake on a review nobody is listening to, Threshold will run:\n\n{command}\n\nwith your login shell, from the folder the agent's session belongs to. Only allow a command you wrote yourself."
        ))
        .title("Let Threshold run this command?")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom("Allow".into(), "Cancel".into()))
        .show(move |ok| {
            let _ = tx.send(ok);
        });
    if !rx.recv().unwrap_or(false) {
        return Ok(false);
    }
    std::fs::create_dir_all(threshold_home()).map_err(|e| e.to_string())?;
    let tmp = file.with_extension("tmp");
    std::fs::write(&tmp, format!("{command}\n")).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, &file).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Everything Wake needs, worked out from the review alone, so it can be
/// tested without an app around it.
#[derive(Debug, PartialEq)]
pub struct Plan {
    pub shell_command: String,
    pub dir: PathBuf,
    pub env: Vec<(&'static str, String)>,
}

pub fn plan(command: Option<String>, log: &Path, repo: Option<String>, now: SystemTime) -> Result<Plan, String> {
    let command = command.ok_or("There's no wake command yet. Set one in Threshold ▸ Settings….")?;
    if threshold_core::is_deleted(log) || !log.is_file() {
        return Err("This review is gone.".into());
    }
    if threshold_core::presence(log, now).is_some_and(|p| p.listening > 0) {
        return Err("An agent is listening to this review already: your note reaches it without waking anything.".into());
    }
    let last = threshold_core::watchers::last_watcher(log).unwrap_or_default();
    if needs_session(&command) && last.session.is_none() {
        return Err("Threshold doesn't know this agent's session: its agent never waited on this review with a current threshold-review skill. Resume it by hand this once.".into());
    }
    let dir = run_dir(last.cwd.as_deref(), repo.as_deref());
    let env = vec![
        ("THRESHOLD_SESSION", last.session.unwrap_or_default()),
        ("THRESHOLD_LOG", log.display().to_string()),
        ("THRESHOLD_REPO", repo.unwrap_or_default()),
        ("THRESHOLD_CWD", dir.display().to_string()),
    ];
    Ok(Plan { shell_command: expand(&command), dir, env })
}

/// The shell the command runs in: the reviewer's own, as a login shell, so
/// it finds what their Terminal finds. An app opened from the Finder has
/// almost nothing on its PATH.
fn shell() -> String {
    std::env::var("SHELL").ok().filter(|s| s.starts_with('/') && Path::new(s).is_file()).unwrap_or_else(|| "/bin/sh".into())
}

/// Run the wake command once for the open review. Returns when it started
/// (ms), for the review to say what happened within a minute.
#[tauri::command]
pub fn wake_review(app: AppHandle) -> Result<u64, String> {
    let log = crate::session_path_for(&app).ok_or("No review is open.")?;
    let repo = crate::repo_of(&log).or_else(|| crate::multi::parts_of(&log).into_iter().next().map(|p| p.repo));
    let plan = plan(read_command(&command_file()), &log, repo, SystemTime::now())?;
    let state = app.state::<Waking>();
    let mut waking = state.0.lock().unwrap_or_else(|e| e.into_inner());
    // A command that has already failed doesn't hold the next press back:
    // fixing it and pressing again is the point.
    let failed = std::fs::read_to_string(exit_file(&log)).ok().and_then(|t| t.trim().parse::<i32>().ok()).is_some_and(|c| c != 0);
    waking.retain(|l, at| at.elapsed() < PENDING_FOR && !(failed && *l == log));
    if waking.contains_key(&log) {
        return Err("Wake was pressed less than a minute ago. Give it a moment.".into());
    }
    let out_path = output_file(&log);
    std::fs::create_dir_all(out_path.parent().unwrap()).map_err(|e| e.to_string())?;
    let out = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(shell());
    cmd.arg("-l").arg("-c").arg(&plan.shell_command).current_dir(&plan.dir).stdin(Stdio::null()).stdout(out).stderr(err);
    for (k, v) in &plan.env {
        cmd.env(k, v);
    }
    let exit_path = exit_file(&log);
    let _ = std::fs::remove_file(&exit_path);
    let mut child = cmd.spawn().map_err(|e| format!("couldn't start your shell, {}: {e}", shell()))?;
    // Reaped when it ends, however long that is, and how it ended kept for
    // the review: a command that fails at once shouldn't wait a minute to say.
    std::thread::spawn(move || {
        if let Ok(status) = child.wait() {
            let code = status.code().unwrap_or(-1);
            let _ = std::fs::write(&exit_path, format!("{code}\n"));
        }
    });
    waking.insert(log, Instant::now());
    Ok(now_ms())
}

/// What the last wake command for the open review printed (its end), and
/// its exit code once it has ended.
#[derive(Serialize, Default)]
pub struct WakeOutput {
    output: String,
    exit_code: Option<i32>,
}

#[tauri::command]
pub fn wake_output(app: AppHandle) -> WakeOutput {
    let Some(log) = crate::session_path_for(&app) else { return WakeOutput::default() };
    WakeOutput {
        output: tail(&output_file(&log), OUTPUT_TAIL).unwrap_or_default(),
        exit_code: std::fs::read_to_string(exit_file(&log)).ok().and_then(|t| t.trim().parse().ok()),
    }
}

fn tail(path: &Path, max: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len > max {
        f.seek(SeekFrom::Start(len - max)).ok()?;
    }
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn review(dir: &Path) -> PathBuf {
        let log = dir.join("r.jsonl");
        std::fs::write(&log, "{\"seq\":1,\"at_ms\":1,\"from\":\"agent\",\"kind\":\"brief\"}\n").unwrap();
        log
    }

    fn left(log: &Path, body: &str) {
        let d = threshold_core::watchers::watchers_dir(log);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("left"), body).unwrap();
    }

    #[test]
    fn placeholders_become_quoted_variables_never_values() {
        assert_eq!(expand("claude --resume {session}"), "claude --resume \"$THRESHOLD_SESSION\"");
        assert_eq!(expand("cd {cwd} && x {log} {repo}"), "cd \"$THRESHOLD_CWD\" && x \"$THRESHOLD_LOG\" \"$THRESHOLD_REPO\"");
        assert_eq!(expand("x \"in {log}.\""), "x \"in ${THRESHOLD_LOG}.\"");
        assert_eq!(expand("x 'in {log}.'"), "x 'in '\"$THRESHOLD_LOG\"'.'");
        assert_eq!(expand("x \\\"{log}"), "x \\\"\"$THRESHOLD_LOG\"");
        assert!(needs_session("claude --resume {session}"));
        assert!(needs_session("claude --resume \"$THRESHOLD_SESSION\""));
        assert!(!needs_session("open -a Terminal"));
    }

    #[test]
    fn a_placeholder_is_one_argument_in_any_quotes_whatever_its_value() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("decoy"), "").unwrap();
        let val = format!("{}/a b/* $HOME 'q' \"d\"", tmp.path().display());
        for shell in ["/bin/sh", "/bin/bash"].into_iter().filter(|s| Path::new(s).exists()) {
            for (cmd, want) in [
                ("printf '[%s]' {log}", format!("[{val}]")),
                ("printf '[%s]' \"in {log}.\"", format!("[in {val}.]")),
                ("printf '[%s]' 'in {log}.'", format!("[in {val}.]")),
                ("printf '[%s]' x{log}y", format!("[x{val}y]")),
            ] {
                let out = Command::new(shell).arg("-c").arg(expand(cmd)).current_dir(tmp.path()).env("THRESHOLD_LOG", &val).output().unwrap();
                assert_eq!(String::from_utf8_lossy(&out.stdout), want, "{shell}: {cmd} -> {}", expand(cmd));
            }
        }
    }

    #[test]
    fn it_runs_where_the_agent_ran_then_the_repo_then_home() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("agent");
        std::fs::create_dir(&a).unwrap();
        let r = tmp.path().to_str().unwrap();
        assert_eq!(run_dir(Some(a.to_str().unwrap()), Some(r)), a);
        assert_eq!(run_dir(Some("/no/such/dir"), Some(r)), tmp.path());
        assert_eq!(run_dir(Some("relative"), None), PathBuf::from(std::env::var("HOME").unwrap()));
    }

    #[test]
    fn a_plan_hands_the_command_the_session_log_and_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let log = review(tmp.path());
        let work = tmp.path().join("work");
        std::fs::create_dir(&work).unwrap();
        left(&log, &format!("{{\"at_ms\":1000,\"why\":\"stopped\",\"session\":\"sess-1\",\"cwd\":\"{}\"}}\n", work.display()));
        let p = plan(Some("claude --resume {session}".into()), &log, Some("/repo".into()), SystemTime::now()).unwrap();
        assert_eq!(p.shell_command, "claude --resume \"$THRESHOLD_SESSION\"");
        assert_eq!(p.dir, work);
        assert!(p.env.contains(&("THRESHOLD_SESSION", "sess-1".into())));
        assert!(p.env.contains(&("THRESHOLD_LOG", log.display().to_string())));
        assert!(p.env.contains(&("THRESHOLD_REPO", "/repo".into())));
    }

    #[test]
    fn no_command_no_session_or_someone_listening_is_refused_in_words() {
        let tmp = tempfile::tempdir().unwrap();
        let log = review(tmp.path());
        let now = SystemTime::now();
        assert!(plan(None, &log, None, now).unwrap_err().contains("Settings"));
        // Never waited with a session: a command that needs one can't run,
        // one that doesn't can.
        assert!(plan(Some("claude --resume {session}".into()), &log, None, now).unwrap_err().contains("session"));
        assert!(plan(Some("open -a Terminal".into()), &log, None, now).is_ok());
        // Someone listening already.
        let d = threshold_core::watchers::watchers_dir(&log);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("s-1.lock"), "{\"pid\":1,\"host\":\"h\",\"session\":\"s\"}\n").unwrap();
        assert!(plan(Some("open -a Terminal".into()), &log, None, now).unwrap_err().contains("listening"));
    }

    #[test]
    fn the_command_runs_with_its_variables_and_what_it_prints_is_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let log = review(tmp.path());
        // A session id that would be dangerous if it reached the shell as text.
        left(&log, &format!("{{\"at_ms\":1000,\"why\":\"stopped\",\"session\":\"x; touch {}/pwned\",\"cwd\":\"{}\"}}\n", tmp.path().display(), tmp.path().display()));
        let p = plan(Some("printf '%s|%s' {session} \"$PWD\"".into()), &log, None, SystemTime::now()).unwrap();
        let out = Command::new("/bin/sh").arg("-c").arg(&p.shell_command).current_dir(&p.dir).envs(p.env.iter().map(|(k, v)| (*k, v.as_str()))).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.starts_with("x; touch "), "{text}");
        assert!(!tmp.path().join("pwned").exists());
        let f = tmp.path().join("o");
        std::fs::write(&f, "a".repeat(5000) + "end").unwrap();
        let t = tail(&f, 10).unwrap();
        assert_eq!(t, "aaaaaaaend");
    }
}
