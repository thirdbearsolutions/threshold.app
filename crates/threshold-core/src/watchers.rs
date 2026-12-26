//! Who is listening to a review.
//!
//! While an agent's `threshold-log wait` or `wait-group` runs on a log, it
//! keeps one file for itself in a folder beside that log,
//! `<log>.watchers/<id>.lock`, and touches it every time it looks for
//! something new (every two seconds). Two agents on one review keep two
//! files; one agent waiting on five reviews keeps five. When the wait
//! ends, it removes its file and writes `<log>.watchers/left`: when it
//! left, and why. Each file also says which session the agent was
//! running in and the directory it ran from, when it knows, so a review
//! whose agent has stopped can be handed back to that same session.
//!
//! Nothing here is in the log. The log is the conversation, and who
//! happens to be reading it is not something anyone said. An agent on an
//! older skill writes no folder at all, and then this has nothing to say:
//! Threshold falls back to guessing from how long a note has gone
//! unacknowledged.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A watcher whose file hasn't been touched for this long has stopped,
/// however it ended. `wait` touches it every two seconds, so this leaves
/// room for a slow disk or a busy machine.
pub const LIVE_FOR: Duration = Duration::from_secs(15);

/// The folder beside a log that its watchers keep their files in.
pub fn watchers_dir(log: &Path) -> PathBuf {
    let mut p = log.as_os_str().to_owned();
    p.push(".watchers");
    PathBuf::from(p)
}

/// What one watcher says about itself, in its file. Every field is
/// optional: a file someone else wrote is read as far as it can be.
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize)]
struct Lock {
    #[serde(default)]
    agent: Option<String>,
    #[serde(default)]
    session: Option<String>,
    #[serde(default)]
    cwd: Option<String>,
}

/// What the last watcher to leave wrote.
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize)]
struct Left {
    #[serde(default)]
    at_ms: u64,
    #[serde(default)]
    why: Option<String>,
    #[serde(default)]
    agent: Option<String>,
    #[serde(default)]
    session: Option<String>,
    #[serde(default)]
    cwd: Option<String>,
}

/// Why the last watcher went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LeftBecause {
    /// Something new arrived, and it went to read it and act on it. It
    /// sees anything more when it next reads or writes the review.
    Read,
    /// It watched a group, and went to act on a note in another part of
    /// it: busy with the group, and back here when it waits again.
    Elsewhere,
    /// Its time limit ran out. The skill has it start the next wait at
    /// once, so for a few seconds this still counts as listening.
    Timeout,
    /// It was stopped, or its file went stale without a word: killed,
    /// the session ended, the machine slept.
    Stopped,
}

/// Who is listening to a review now, or when the last of them stopped.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Presence {
    /// Agents listening now: their sessions, once each, however many
    /// waits each runs (a wait with no session counts alone). 0 when
    /// nobody is listening.
    pub listening: usize,
    /// The names they gave, once each, when they gave one.
    pub agents: Vec<String>,
    /// With nobody listening: when the last watcher stopped, if anyone
    /// ever was.
    pub left_at_ms: Option<u64>,
    /// And why.
    pub left_because: Option<LeftBecause>,
    /// The session of the agent that watched last, listening now or not,
    /// when its wait said (Claude Code's session id). What **Wake** hands
    /// the reviewer's command.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
}

/// The agent that watched a review last: which session it ran in, and
/// from which directory, as far as its wait said.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LastWatcher {
    pub session: Option<String>,
    pub cwd: Option<String>,
}

fn nonempty(s: Option<String>) -> Option<String> {
    s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn read_lock(path: &Path) -> Lock {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(t.trim()).ok()).unwrap_or_default()
}

/// Which session watched `log` last, and from where: a wait running now
/// (the most recently touched), or else whichever stopped last, said
/// goodbye or went quiet. `None` when no wait has ever said.
pub fn last_watcher(log: &Path) -> Option<LastWatcher> {
    let dir = watchers_dir(log);
    let mut all = locks(&dir);
    all.sort_by_key(|(_, m)| std::cmp::Reverse(*m));
    let newest_lock = all.first().map(|(p, m)| (read_lock(p), ms(*m)));
    let left = read_left(&dir);
    let from_lock = |l: Lock| LastWatcher { session: nonempty(l.session), cwd: nonempty(l.cwd) };
    let from_left = |l: Left| LastWatcher { session: nonempty(l.session), cwd: nonempty(l.cwd) };
    let w = match (newest_lock, left) {
        (Some((lock, at)), Some(left)) if at > left.at_ms => from_lock(lock),
        (_, Some(left)) => from_left(left),
        (Some((lock, _)), None) => from_lock(lock),
        (None, None) => return None,
    };
    (w.session.is_some() || w.cwd.is_some()).then_some(w)
}

fn ms(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Touched within [`LIVE_FOR`]. A time a little ahead of ours is fresh
/// (a clock a second off); one far ahead is a clock that is wrong, and
/// would otherwise say "listening" for ever.
fn is_fresh(modified: SystemTime, now: SystemTime) -> bool {
    match now.duration_since(modified) {
        Ok(age) => age < LIVE_FOR,
        Err(e) => e.duration() < LIVE_FOR,
    }
}

fn locks(dir: &Path) -> Vec<(PathBuf, SystemTime)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return vec![] };
    entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "lock"))
        .filter_map(|p| {
            let m = std::fs::symlink_metadata(&p).ok().filter(|m| m.is_file())?;
            Some((p, m.modified().ok()?))
        })
        .collect()
}

fn read_left(dir: &Path) -> Option<Left> {
    let text = std::fs::read_to_string(dir.join("left")).ok()?;
    serde_json::from_str(text.trim()).ok()
}

/// Who is listening to `log` at `now`. `None` when no watcher has ever
/// kept a file for it: an older skill, or no agent at all.
pub fn presence(log: &Path, now: SystemTime) -> Option<Presence> {
    let dir = watchers_dir(log);
    if !std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
        return None;
    }
    let mut live: Vec<Option<String>> = vec![];
    let mut sessions: Vec<String> = vec![];
    let mut lone = 0;
    // The newest file that went stale: a watcher that was killed, or
    // whose machine slept, stopped about when it last touched it.
    let mut stale_at: Option<u64> = None;
    for (path, modified) in locks(&dir) {
        let fresh = is_fresh(modified, now);
        if fresh {
            let lock = read_lock(&path);
            live.push(lock.agent.filter(|a| !a.trim().is_empty()));
            match lock.session.filter(|s| !s.is_empty()) {
                Some(s) if !sessions.contains(&s) => sessions.push(s),
                Some(_) => {}
                None => lone += 1,
            }
        } else {
            stale_at = stale_at.max(Some(ms(modified)));
        }
    }
    let left = read_left(&dir);
    if live.is_empty() {
        // A wait that ran out of time is followed at once by the next:
        // between the two, it is still listening.
        if let Some(l) = left.as_ref().filter(|l| l.why.as_deref() == Some("timeout") && stale_at.is_none_or(|s| s <= l.at_ms)) {
            if ms(now).saturating_sub(l.at_ms) < LIVE_FOR.as_millis() as u64 {
                live.push(l.agent.clone());
                lone += 1;
            }
        }
    }
    let mut agents: Vec<String> = live.iter().flatten().cloned().collect();
    agents.sort();
    agents.dedup();
    if !live.is_empty() {
        let session = last_watcher(log).and_then(|w| w.session);
        return Some(Presence { listening: sessions.len() + lone, agents, left_at_ms: None, left_because: None, session });
    }
    let said = left.as_ref().filter(|l| l.at_ms > 0).map(|l| {
        let why = match l.why.as_deref() {
            Some("read") => LeftBecause::Read,
            Some("elsewhere") => LeftBecause::Elsewhere,
            Some("timeout") => LeftBecause::Timeout,
            _ => LeftBecause::Stopped,
        };
        (l.at_ms, why)
    });
    // Whichever happened last: a watcher that said goodbye, or one that
    // went quiet. One that went quiet after its time limit ran out was
    // never followed by another wait.
    let (left_at_ms, left_because) = match (said, stale_at) {
        (Some((at, why)), Some(s)) if at >= s => (Some(at), Some(if why == LeftBecause::Timeout { LeftBecause::Stopped } else { why })),
        (_, Some(s)) => (Some(s), Some(LeftBecause::Stopped)),
        (Some((at, why)), None) => (Some(at), Some(if why == LeftBecause::Timeout { LeftBecause::Stopped } else { why })),
        (None, None) => (None, None),
    };
    // Named as the last to say goodbye named itself, when it was the last.
    let agents = match (&left, said, stale_at) {
        (Some(l), Some((at, _)), s) if s.is_none_or(|s| at >= s) => l.agent.iter().filter(|a| !a.trim().is_empty()).cloned().collect(),
        _ => agents,
    };
    let session = last_watcher(log).and_then(|w| w.session);
    Some(Presence { listening: 0, agents, left_at_ms, left_because, session })
}

/// Remove the files of watchers that have stopped without removing them,
/// so the folder doesn't fill with every wait that was ever killed. The
/// time the newest of them went quiet is kept in `left`, so the review
/// can still say when its watcher stopped.
pub fn sweep(log: &Path, now: SystemTime) {
    let dir = watchers_dir(log);
    let stale: Vec<(PathBuf, SystemTime)> = locks(&dir).into_iter().filter(|(_, m)| !is_fresh(*m, now)).collect();
    let Some(newest) = stale.iter().map(|(_, m)| ms(*m)).max() else { return };
    let left = read_left(&dir).unwrap_or_default();
    if newest > left.at_ms {
        // Which session it was, so the review can still be handed back to it.
        let last = stale.iter().max_by_key(|(_, m)| *m).map(|(p, _)| read_lock(p)).unwrap_or_default();
        let mut line = serde_json::json!({ "at_ms": newest, "why": "stopped" });
        if let Some(a) = nonempty(last.agent) { line["agent"] = a.into(); }
        if let Some(s) = nonempty(last.session) { line["session"] = s.into(); }
        if let Some(c) = nonempty(last.cwd) { line["cwd"] = c.into(); }
        let line = line.to_string();
        let tmp = dir.join("left.sweep");
        if std::fs::write(&tmp, format!("{line}\n")).and_then(|_| std::fs::rename(&tmp, dir.join("left"))).is_err() {
            // Without the time kept, removing them would lose it.
            return;
        }
    }
    for (p, _) in stale {
        let _ = std::fs::remove_file(p);
    }
}

/// Remove a review's watchers folder, when the review itself is deleted.
/// Only a real folder is removed; a link there is unlinked, not followed.
pub fn remove(log: &Path) -> std::io::Result<()> {
    let dir = watchers_dir(log);
    match std::fs::symlink_metadata(&dir) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(&dir),
        Ok(_) => std::fs::remove_file(&dir),
        Err(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn lock(dir: &Path, id: &str, agent: Option<&str>, touched: SystemTime) {
        std::fs::create_dir_all(dir).unwrap();
        let p = dir.join(format!("{id}.lock"));
        let body = match agent {
            Some(a) => format!("{{\"pid\":1,\"host\":\"h\",\"agent\":\"{a}\",\"started_at_ms\":0,\"command\":\"wait\"}}\n"),
            None => "{\"pid\":1,\"host\":\"h\",\"started_at_ms\":0,\"command\":\"wait\"}\n".into(),
        };
        std::fs::write(&p, body).unwrap();
        std::fs::File::options().write(true).open(&p).unwrap().set_modified(touched).unwrap();
    }

    fn left(dir: &Path, at_ms: u64, why: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("left"), format!("{{\"at_ms\":{at_ms},\"why\":\"{why}\",\"agent\":\"Claude Code\"}}\n")).unwrap();
    }

    #[test]
    fn a_review_nobody_ever_watched_says_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("r.jsonl");
        assert_eq!(presence(&log, at(1000)), None);
    }

    #[test]
    fn two_agents_on_one_review_are_two_listeners() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("r.jsonl");
        let dir = watchers_dir(&log);
        lock(&dir, "a", Some("Claude Code"), at(1000));
        lock(&dir, "b", Some("Claude Code"), at(995));
        let p = presence(&log, at(1001)).unwrap();
        assert_eq!(p.listening, 2);
        assert_eq!(p.agents, vec!["Claude Code".to_string()], "one name, however many of it");
        assert_eq!(p.left_at_ms, None);
    }

    #[test]
    fn a_file_untouched_for_fifteen_seconds_has_stopped() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("r.jsonl");
        let dir = watchers_dir(&log);
        lock(&dir, "a", None, at(1000));
        assert_eq!(presence(&log, at(1014)).unwrap().listening, 1);
        let p = presence(&log, at(1015)).unwrap();
        assert_eq!(p.listening, 0);
        assert_eq!(p.left_at_ms, Some(1_000_000));
        assert_eq!(p.left_because, Some(LeftBecause::Stopped));
    }

    #[test]
    fn a_watcher_that_left_to_read_says_so() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("r.jsonl");
        left(&watchers_dir(&log), 1_000_000, "read");
        let p = presence(&log, at(1300)).unwrap();
        assert_eq!((p.listening, p.left_at_ms, p.left_because), (0, Some(1_000_000), Some(LeftBecause::Read)));
    }

    #[test]
    fn between_one_timed_out_wait_and_the_next_it_is_still_listening() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("r.jsonl");
        left(&watchers_dir(&log), 1_000_000, "timeout");
        let p = presence(&log, at(1005)).unwrap();
        assert_eq!(p.listening, 1);
        assert_eq!(p.agents, vec!["Claude Code".to_string()]);
        // No next wait came: it stopped when the last one ran out.
        let p = presence(&log, at(1100)).unwrap();
        assert_eq!((p.listening, p.left_at_ms, p.left_because), (0, Some(1_000_000), Some(LeftBecause::Stopped)));
    }

    #[test]
    fn a_stale_file_newer_than_the_last_goodbye_wins() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("r.jsonl");
        let dir = watchers_dir(&log);
        left(&dir, 900_000, "read");
        lock(&dir, "killed", None, at(1000));
        let p = presence(&log, at(2000)).unwrap();
        assert_eq!((p.left_at_ms, p.left_because), (Some(1_000_000), Some(LeftBecause::Stopped)));
    }

    #[test]
    fn sweeping_removes_stale_files_and_keeps_when_they_stopped() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("r.jsonl");
        let dir = watchers_dir(&log);
        lock(&dir, "killed", None, at(1000));
        lock(&dir, "alive", None, at(1990));
        sweep(&log, at(2000));
        assert!(!dir.join("killed.lock").exists());
        assert!(dir.join("alive.lock").exists());
        let p = presence(&log, at(2000)).unwrap();
        assert_eq!(p.listening, 1);
        // Once the live one goes stale too, the newer time is the one kept.
        let p = presence(&log, at(2100)).unwrap();
        assert_eq!(p.left_at_ms, Some(1_990_000));
        sweep(&log, at(2100));
        assert_eq!(presence(&log, at(2100)).unwrap().left_at_ms, Some(1_990_000));
    }

    #[test]
    fn one_session_waiting_twice_is_one_agent() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("r.jsonl");
        let dir = watchers_dir(&log);
        std::fs::create_dir_all(&dir).unwrap();
        for (id, session) in [("s-1", "s"), ("s-2", "s"), ("t-3", "t")] {
            std::fs::write(dir.join(format!("{id}.lock")), format!("{{\"pid\":1,\"host\":\"h\",\"session\":\"{session}\"}}\n")).unwrap();
        }
        assert_eq!(presence(&log, SystemTime::now()).unwrap().listening, 2);
    }

    #[test]
    fn a_file_far_in_the_future_is_a_wrong_clock_not_a_listener() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("r.jsonl");
        let dir = watchers_dir(&log);
        lock(&dir, "a", None, at(10_000));
        assert_eq!(presence(&log, at(9_995)).unwrap().listening, 1, "a few seconds ahead is fine");
        assert_eq!(presence(&log, at(1_000)).unwrap().listening, 0);
        sweep(&log, at(1_000));
        assert!(!dir.join("a.lock").exists());
    }

    #[test]
    fn a_group_watcher_busy_in_another_part_says_so() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("r.jsonl");
        left(&watchers_dir(&log), 1_000_000, "elsewhere");
        assert_eq!(presence(&log, at(1100)).unwrap().left_because, Some(LeftBecause::Elsewhere));
    }

    #[test]
    fn removing_takes_the_folder_away() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("r.jsonl");
        lock(&watchers_dir(&log), "a", None, at(1000));
        remove(&log).unwrap();
        assert!(!watchers_dir(&log).exists());
        remove(&log).unwrap();
    }

    fn raw_lock(dir: &Path, id: &str, body: &str, touched: SystemTime) {
        std::fs::create_dir_all(dir).unwrap();
        let p = dir.join(format!("{id}.lock"));
        std::fs::write(&p, body).unwrap();
        std::fs::File::options().write(true).open(&p).unwrap().set_modified(touched).unwrap();
    }

    #[test]
    fn the_session_that_watched_last_is_kept_after_it_leaves() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("r.jsonl");
        let dir = watchers_dir(&log);
        assert_eq!(last_watcher(&log), None);
        raw_lock(&dir, "s1-1", "{\"pid\":1,\"host\":\"h\",\"session\":\"s1\",\"cwd\":\"/work/a\"}\n", at(1000));
        let w = last_watcher(&log).unwrap();
        assert_eq!((w.session.as_deref(), w.cwd.as_deref()), (Some("s1"), Some("/work/a")));
        assert_eq!(presence(&log, at(1001)).unwrap().session.as_deref(), Some("s1"));
        // It says goodbye: the lock goes, and `left` keeps who it was.
        std::fs::remove_file(dir.join("s1-1.lock")).unwrap();
        std::fs::write(dir.join("left"), "{\"at_ms\":1002000,\"why\":\"stopped\",\"session\":\"s1\",\"cwd\":\"/work/a\"}\n").unwrap();
        assert_eq!(last_watcher(&log).unwrap().session.as_deref(), Some("s1"));
        let p = presence(&log, at(2000)).unwrap();
        assert_eq!((p.listening, p.session.as_deref()), (0, Some("s1")));
        // A later session takes over.
        raw_lock(&dir, "s2-9", "{\"pid\":9,\"host\":\"h\",\"session\":\"s2\"}\n", at(3000));
        let w = last_watcher(&log).unwrap();
        assert_eq!((w.session.as_deref(), w.cwd), (Some("s2"), None));
    }

    #[test]
    fn a_killed_wait_swept_away_still_names_its_session() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("r.jsonl");
        let dir = watchers_dir(&log);
        raw_lock(&dir, "s1-1", "{\"pid\":1,\"host\":\"h\",\"session\":\"s1\",\"cwd\":\"/work/a\"}\n", at(1000));
        sweep(&log, at(2000));
        assert!(locks(&dir).is_empty());
        let w = last_watcher(&log).unwrap();
        assert_eq!((w.session.as_deref(), w.cwd.as_deref()), (Some("s1"), Some("/work/a")));
    }

    #[test]
    fn a_later_wait_with_no_session_isnt_taken_for_an_earlier_ones_session() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("r.jsonl");
        let dir = watchers_dir(&log);
        raw_lock(&dir, "s1-1", "{\"pid\":1,\"host\":\"h\",\"session\":\"s1\"}\n", at(1000));
        std::fs::write(dir.join("left"), "{\"at_ms\":2000000,\"why\":\"stopped\"}\n").unwrap();
        assert_eq!(last_watcher(&log), None);
    }

    #[test]
    fn a_wait_with_no_session_names_none() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("r.jsonl");
        lock(&watchers_dir(&log), "h-1", None, at(1000));
        assert_eq!(last_watcher(&log), None);
        assert_eq!(presence(&log, at(1001)).unwrap().session, None);
    }
}
