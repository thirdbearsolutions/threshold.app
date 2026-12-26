//! The threshold-review skill: shipped inside the app, and copied into
//! Claude Code's skills folder when the person asks.
//!
//! The one place Threshold writes outside its own folders, so it is
//! careful there: a copy that matches is left alone, and a different one
//! is only replaced when the person has said so.

use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum SkillStatus {
    /// Nothing at the destination.
    Missing,
    /// Every file at the destination is the one this app ships.
    Installed,
    /// Something else is there: an older or edited copy, or one missing
    /// a file this build ships.
    Different,
}

/// The skill as one build ships it: its instructions and the script they
/// tell the agent to run.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Bundled<'a> {
    pub skill: &'a str,
    pub script: &'a str,
}

/// The script's file name, beside SKILL.md.
pub(crate) const SCRIPT_NAME: &str = "threshold-log";

impl Bundled<'_> {
    fn files(&self) -> [(&'static str, &str); 2] {
        [("SKILL.md", self.skill), (SCRIPT_NAME, self.script)]
    }
}

/// Where Claude Code looks for this skill.
pub(crate) fn destination() -> PathBuf {
    let home = std::env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."));
    home.join(".claude/skills/threshold-review")
}

pub(crate) fn status(bundled: Bundled, dest: &Path) -> SkillStatus {
    // Read through a symlink: a link to a checkout of this skill is an
    // install like any other.
    match std::fs::read_to_string(dest.join("SKILL.md")) {
        Ok(_) if bundled.files().iter().all(|(name, text)| matches(&dest.join(name), text)) => SkillStatus::Installed,
        Ok(_) => SkillStatus::Different,
        Err(_) if dest.symlink_metadata().is_ok() => SkillStatus::Different,
        Err(_) => SkillStatus::Missing,
    }
}

/// The file holds `text`, and a script is one the agent can run.
fn matches(path: &Path, text: &str) -> bool {
    if std::fs::read_to_string(path).ok().as_deref() != Some(text) {
        return false;
    }
    #[cfg(unix)]
    if path.file_name().is_some_and(|n| n == SCRIPT_NAME) {
        use std::os::unix::fs::PermissionsExt;
        return std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0);
    }
    true
}

/// Write the bundled files into `dir`, the script executable.
pub(crate) fn write_files(bundled: Bundled, dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    for (name, text) in bundled.files() {
        let path = dir.join(name);
        std::fs::write(&path, text).map_err(|e| format!("writing {}: {e}", path.display()))?;
        #[cfg(unix)]
        if name == SCRIPT_NAME {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| format!("making {} executable: {e}", path.display()))?;
        }
    }
    Ok(())
}

/// Copy the bundled skill to `dest`. Refuses to replace a different copy
/// unless `replace` is set.
pub(crate) fn install(bundled: Bundled, dest: &Path, replace: bool) -> Result<SkillStatus, String> {
    match status(bundled, dest) {
        SkillStatus::Installed => return Ok(SkillStatus::Installed),
        SkillStatus::Different if !replace => return Err("a different copy of the skill is already installed".into()),
        _ => {}
    }
    // A symlink is replaced, not written through: writing through would
    // edit whatever it points at, which is somebody's checkout.
    if dest.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
        std::fs::remove_file(dest).map_err(|e| format!("removing the old link at {}: {e}", dest.display()))?;
    }
    write_files(bundled, dest)?;
    Ok(status(bundled, dest))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SKILL: Bundled = Bundled { skill: "---\nname: threshold-review\n---\nbody\n", script: "#!/bin/sh\necho hi\n" };

    #[test]
    fn installs_into_an_empty_folder_and_then_reports_installed() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("skills/threshold-review");
        assert_eq!(status(SKILL, &dest), SkillStatus::Missing);
        assert_eq!(install(SKILL, &dest, false).unwrap(), SkillStatus::Installed);
        assert_eq!(install(SKILL, &dest, false).unwrap(), SkillStatus::Installed);
    }

    #[test]
    fn a_different_copy_is_kept_unless_replacing_is_asked_for() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("threshold-review");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("SKILL.md"), "edited by hand").unwrap();
        assert_eq!(status(SKILL, &dest), SkillStatus::Different);
        assert!(install(SKILL, &dest, false).is_err());
        assert_eq!(std::fs::read_to_string(dest.join("SKILL.md")).unwrap(), "edited by hand");
        assert_eq!(install(SKILL, &dest, true).unwrap(), SkillStatus::Installed);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_checkout_counts_and_is_never_written_through() {
        let tmp = tempfile::tempdir().unwrap();
        let checkout = tmp.path().join("checkout");
        std::fs::create_dir_all(&checkout).unwrap();
        write_files(SKILL, &checkout).unwrap();
        let dest = tmp.path().join("threshold-review");
        std::os::unix::fs::symlink(&checkout, &dest).unwrap();
        assert_eq!(status(SKILL, &dest), SkillStatus::Installed);

        // An older checkout behind the link: replacing swaps the link for
        // a copy and leaves the checkout as it was.
        std::fs::write(checkout.join("SKILL.md"), "older").unwrap();
        assert_eq!(status(SKILL, &dest), SkillStatus::Different);
        assert_eq!(install(SKILL, &dest, true).unwrap(), SkillStatus::Installed);
        assert_eq!(std::fs::read_to_string(checkout.join("SKILL.md")).unwrap(), "older");
        assert!(!dest.symlink_metadata().unwrap().file_type().is_symlink());
    }
    #[test]
    fn an_install_from_before_the_script_counts_as_different() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("threshold-review");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("SKILL.md"), SKILL.skill).unwrap();
        assert_eq!(status(SKILL, &dest), SkillStatus::Different);
        assert_eq!(install(SKILL, &dest, true).unwrap(), SkillStatus::Installed);
    }

    #[cfg(unix)]
    #[test]
    fn a_script_that_cannot_run_counts_as_different() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("threshold-review");
        install(SKILL, &dest, false).unwrap();
        std::fs::set_permissions(dest.join(SCRIPT_NAME), std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(status(SKILL, &dest), SkillStatus::Different);
    }

    /// The real script this build ships, run the way an agent runs it.
    #[cfg(unix)]
    mod script {
        use std::path::Path;
        use std::process::{Command, Output};

        const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../skills/threshold-review/threshold-log");

        fn run(args: &[&str]) -> Output {
            Command::new("sh").arg(SCRIPT).args(args).output().unwrap()
        }

        fn append_line(log: &Path, line: &str) {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new().append(true).open(log).unwrap();
            writeln!(f, "{line}").unwrap();
        }

        fn lines(log: &Path) -> Vec<serde_json::Value> {
            std::fs::read_to_string(log).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
        }

        #[test]
        fn append_fills_in_seq_time_and_author_and_creates_the_log() {
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("reviews/r.jsonl");
            let l = log.to_str().unwrap();
            assert!(run(&["append", l, r#"{"kind":"brief","title":"T"}"#]).status.success());
            assert!(run(&["append", l, "{\"kind\":\"note\",\"text\":\"ok\"}  \r"]).status.success(), "trailing space and CR are trimmed");
            let got = lines(&log);
            assert_eq!(got[0]["seq"], 1);
            assert_eq!(got[0]["from"], "agent");
            assert_eq!(got[0]["kind"], "brief");
            assert!(got[0]["at_ms"].as_u64().unwrap() > 1_600_000_000_000);
            assert_eq!(got[1]["seq"], 2);
        }

        #[test]
        fn a_reviewer_line_written_mid_batch_blocks_the_next_append_until_it_is_read() {
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("r.jsonl");
            let l = log.to_str().unwrap();
            run(&["append", l, r#"{"kind":"brief"}"#]);
            run(&["append", l, r#"{"kind":"bundle"}"#]);
            append_line(&log, r#"{"seq":3,"from":"human","kind":"note","text":"why?"}"#);

            let refused = run(&["append", l, r#"{"kind":"revised","to":"main...HEAD"}"#]);
            assert_eq!(refused.status.code(), Some(3));
            assert_eq!(lines(&log).len(), 3, "nothing written while a note is unread");

            let read = run(&["read", l]);
            let out = String::from_utf8(read.stdout).unwrap();
            assert_eq!(out, "3: {\"seq\":3,\"from\":\"human\",\"kind\":\"note\",\"text\":\"why?\"}\n", "only the reviewer's line, numbered");
            assert!(run(&["append", l, r#"{"kind":"reply","in_reply_to":3}"#]).status.success());
        }

        #[test]
        fn a_re_send_the_log_reader_would_drop_is_refused() {
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("r.jsonl");
            let l = log.to_str().unwrap();
            for bad in [r#"{"kind":"revised","to":"main...HEAD","restart":"true"}"#, r#"{"kind":"revised","restart":true}"#] {
                let out = run(&["append", l, bad]);
                assert_eq!(out.status.code(), Some(2), "{bad}");
            }
            assert!(!log.exists() || lines(&log).is_empty(), "nothing written");
            assert!(run(&["append", l, r#"{"kind":"revised","to":"main...HEAD","restart":true}"#]).status.success());
            let got = threshold_core::read_session(&log);
            assert!(matches!(got[0].body, threshold_core::Body::Revised { restart: true, .. }), "and what it writes reads back as a re-send");
        }

        #[test]
        fn a_bundle_slice_the_log_reader_would_drop_is_refused() {
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("r.jsonl");
            let l = log.to_str().unwrap();
            let bundle = |lines: &str| format!(r#"{{"kind":"bundle","chapters":[{{"title":"a","hunks":[{{"file":"m.rs","header":"@@ -1 +1 @@","lines":{lines}}}]}}]}}"#);
            // Each of these the log reader would drop, and the bundle with it.
            for bad in ["[7,6]", "\"6-7\"", "[6]", "[6.5,7]", "[-1,2]", "[3.0,4]", "[1e20,1e21]", "[4294967296,4294967297]"] {
                assert_eq!(run(&["append", l, &bundle(bad)]).status.code(), Some(2), "{bad}");
            }
            assert!(!log.exists() || lines(&log).is_empty(), "nothing written");
            assert!(run(&["append", l, &bundle("[6, 7]")]).status.success());
            let got = threshold_core::read_session(&log);
            let threshold_core::Body::Bundle { chapters } = &got[0].body else { panic!("a bundle") };
            assert_eq!(chapters[0].hunks[0].lines, Some([6, 7]), "and what it writes reads back as a slice");
        }

        /// The same, on a machine with no JSON checker at all: no
        /// osascript, node or python, only the shell's own tools.
        #[test]
        fn a_bundle_slice_is_checked_without_node_or_python() {
            let tmp = tempfile::tempdir().unwrap();
            let bin = tmp.path().join("bin");
            std::fs::create_dir(&bin).unwrap();
            for dir in ["/usr/bin", "/bin"] {
                for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                    let name = e.file_name();
                    let n = name.to_string_lossy();
                    if n.starts_with("node") || n.starts_with("python") || n == "osascript" || bin.join(&name).exists() {
                        continue;
                    }
                    let _ = std::os::unix::fs::symlink(e.path(), bin.join(&name));
                }
            }
            let log = tmp.path().join("r.jsonl");
            let l = log.to_str().unwrap();
            let run = |event: &str| Command::new("sh").arg(SCRIPT).args(["append", l, event]).env("PATH", &bin).output().unwrap();
            let bundle = |lines: &str| format!(r#"{{"kind":"bundle","chapters":[{{"title":"a","hunks":[{{"file":"m.rs","header":"@@ -1 +1 @@","lines":{lines}}}]}}]}}"#);
            for bad in ["[7,6]", "\"6-7\"", "[6]", "[6.5,7]", "[-1,2]", "[3.0,4]", "[4294967296,4294967297]"] {
                assert_eq!(run(&bundle(bad)).status.code(), Some(2), "{bad}");
            }
            assert!(!log.exists() || lines(&log).is_empty(), "nothing written");
            assert!(run(&bundle("[6, 7]")).status.success());
        }

        /// A PATH with the shell's own tools, without the named checkers.
        fn path_without(tmp: &Path, skip: &[&str]) -> std::path::PathBuf {
            let bin = tmp.join(format!("bin-{}", skip.join("-")));
            std::fs::create_dir(&bin).unwrap();
            for dir in ["/usr/local/bin", "/usr/bin", "/bin"] {
                for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                    let name = e.file_name();
                    let n = name.to_string_lossy();
                    if skip.iter().any(|s| n.starts_with(s)) || bin.join(&name).exists() {
                        continue;
                    }
                    let _ = std::os::unix::fs::symlink(e.path(), bin.join(&name));
                }
            }
            bin
        }

        /// An ack is checked by every checker, and `read` sends "seen"
        /// for the reviewer's notes it shows, once, and reads back.
        #[test]
        fn acks_are_checked_and_read_says_seen_for_the_notes_it_showed() {
            let tmp = tempfile::tempdir().unwrap();
            let paths = [
                (std::env::var_os("PATH").unwrap(), "node"),
                (path_without(tmp.path(), &["node"]).into_os_string(), "python"),
                (path_without(tmp.path(), &["node", "python", "osascript"]).into_os_string(), "shell"),
            ];
            for (i, (path, checker)) in paths.iter().enumerate() {
                let log = tmp.path().join(format!("a{i}.jsonl"));
                let l = log.to_str().unwrap();
                let run = |args: &[&str]| Command::new("sh").arg(SCRIPT).args(args).env("PATH", path).output().unwrap();
                for bad in [
                    r#"{"kind":"ack"}"#,
                    r#"{"kind":"ack","state":"pondering","of":[1]}"#,
                    r#"{"kind":"ack","state":"seen","of":[]}"#,
                    r#"{"kind":"ack","state":"bogus","state":"seen","of":[2]}"#,
                    r#"{"kind":"ack","state":"seen","of":[2],"of":[3]}"#,
                    r#"{"kind":"ack","state":"seen","of":[2],"kind":"reply"}"#,
                    r#"{"kind":"ack","state":"seen","of":[99999999999999999999]}"#,
                    r#"{"kind":"ack","state":"seen","of":1}"#,
                    r#"{"kind":"ack","state":"seen","of":["1"]}"#,
                    r#"{"kind":"ack","state":"seen","of":[0]}"#,
                    r#"{"kind":"ack","state":"seen","of":[1.5]}"#,
                    r#"{"kind":"ack","state":"seen"}"#,
                ] {
                    assert_eq!(run(&["append", l, bad]).status.code(), Some(2), "{checker}: {bad}");
                }
                assert!(!log.exists() || lines(&log).is_empty(), "{checker}: nothing written");

                // The reviewer writes two notes and a chapter mark; the agent reads.
                let human = |seq: u64, rest: &str| format!("{{\"seq\":{seq},\"at_ms\":1,\"from\":\"human\",{rest}}}\n");
                let text = [
                    human(1, r#""kind":"note","text":"why?""#),
                    human(2, r#""kind":"chaptermark","chapter":"a","mark":"ok""#),
                    human(3, r#""kind":"note","text":"and \"kind\":\"note\"?","in_reply_to":1"#),
                ]
                .concat();
                std::fs::write(&log, text).unwrap();
                let out = run(&["read", l]);
                assert!(out.status.success(), "{checker}: {}", String::from_utf8_lossy(&out.stderr));
                let got = threshold_core::read_session(&log);
                let last = got.last().unwrap();
                assert_eq!(last.seq, 4, "{checker}");
                assert_eq!(last.from, threshold_core::Author::Agent);
                assert_eq!(last.body, threshold_core::Body::Ack { state: threshold_core::AckState::Seen, of: vec![1, 3] }, "{checker}");
                // Its own line is not news to it, and nothing more is sent.
                assert!(run(&["read", l]).stdout.is_empty(), "{checker}");
                assert_eq!(lines(&log).len(), 4, "{checker}");
                // And the agent can say it is working on one.
                assert!(run(&["append", l, r#"{"kind":"ack","state":"working","of":[3]}"#]).status.success(), "{checker}");
                assert_eq!(threshold_core::read_session(&log).last().unwrap().body, threshold_core::Body::Ack { state: threshold_core::AckState::Working, of: vec![3] });
            }
        }

        /// A note read while another writer's line is still landing gets
        /// its ack once that line is whole, rather than none.
        #[test]
        fn a_note_read_beside_a_half_written_line_still_gets_its_ack() {
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("half.jsonl");
            std::fs::write(&log, "{\"seq\":1,\"at_ms\":1,\"from\":\"human\",\"kind\":\"note\",\"text\":\"why?\"}\n{\"seq\":2,\"at_ms\":1,\"from\":\"human\",\"kind\":\"note\",\"text\":\"half").unwrap();
            let child = Command::new("sh").arg(SCRIPT).args(["read", log.to_str().unwrap()]).stdout(std::process::Stdio::piped()).spawn().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(600));
            use std::io::Write;
            std::fs::OpenOptions::new().append(true).open(&log).unwrap().write_all(b" done\"}\n").unwrap();
            assert!(child.wait_with_output().unwrap().status.success());
            let got = threshold_core::read_session(&log);
            assert_eq!(got.last().unwrap().body, threshold_core::Body::Ack { state: threshold_core::AckState::Seen, of: vec![1] });
            assert_eq!(got.last().unwrap().seq, 3);

            // A log deleted under a read is never written back.
            let gone = tmp.path().join("gone.jsonl");
            std::fs::write(&gone, "{\"seq\":1,\"at_ms\":1,\"from\":\"human\",\"kind\":\"note\",\"text\":\"x").unwrap();
            let child = Command::new("sh").arg(SCRIPT).args(["read", gone.to_str().unwrap()]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
            std::fs::write(&gone, "{\"seq\":1,\"at_ms\":1,\"from\":\"human\",\"kind\":\"note\",\"text\":\"x\"}\n").unwrap();
            let _ = child.wait_with_output();
            // Nothing half-written now: it read and acked. Delete and read again.
            std::fs::remove_file(&gone).unwrap();
            let _ = Command::new("sh").arg(SCRIPT).args(["read", gone.to_str().unwrap()]).output();
            assert!(!gone.exists(), "no log brought back");
        }

        #[test]
        fn a_question_or_settled_event_the_log_reader_would_drop_is_refused() {
            let tmp = tempfile::tempdir().unwrap();
            // node, then python with no node, then neither: each checker
            // refuses what the reader would drop, and passes the rest.
            let paths = [
                (std::env::var_os("PATH").unwrap(), "node"),
                (path_without(tmp.path(), &["node"]).into_os_string(), "python"),
                (path_without(tmp.path(), &["node", "python", "osascript"]).into_os_string(), "shell"),
            ];
            for (i, (path, checker)) in paths.iter().enumerate() {
                let log = tmp.path().join(format!("r{i}.jsonl"));
                let l = log.to_str().unwrap();
                let run = |event: &str| Command::new("sh").arg(SCRIPT).args(["append", l, event]).env("PATH", path).output().unwrap();
                let mut bad = vec![
                    r#"{"kind":"question"}"#,
                    r#"{"kind":"question","title":""}"#,
                    r#"{"kind":"question","title":"  "}"#,
                    r#"{"kind":"question","title":"x","options":"a"}"#,
                    r#"{"kind":"question","title":"x","thread":"3"}"#,
                    r#"{"kind":"question","title":"x","thread":0}"#,
                    r#"{"kind":"question","title":"x","thread":2.0}"#,
                    r#"{"kind":"question","title":"x","text":5}"#,
                    r#"{"kind":"question","title":"x","recommendation":["a"]}"#,
                    r#"{"kind":"settled","question":1}"#,
                    r#"{"kind":"settled","resolved_by":2}"#,
                    r#"{"kind":"settled","question":"1","withdrawn":true}"#,
                    r#"{"kind":"settled","question":1,"withdrawn":true,"resolved_by":2}"#,
                    r#"{"kind":"settled","question":1,"withdrawn":true,"resolved_by":"2"}"#,
                    r#"{"kind":"settled","question":1,"resolved_by":2,"withdrawn":"yes"}"#,
                ];
                // What only a JSON checker can tell.
                if *checker != "shell" {
                    bad.extend([
                        r#"{"kind":"question","title":"x","options":[1]}"#,
                        r#"{"kind":"question","title":"x","options":null}"#,
                        r#"{"kind":"question","title":"two\nlines"}"#,
                        r#"{"kind":"settled","question":1,"resolved_by":2.5}"#,
                        r#"{"kind":"settled","question":1,"resolved_by":2,"withdrawn":null}"#,
                    ]);
                }
                for e in bad {
                    assert_eq!(run(e).status.code(), Some(2), "{checker}: {e}");
                }
                assert!(!log.exists() || lines(&log).is_empty(), "{checker}: nothing written");
                for good in [
                    r#"{"kind":"question","title":"Type the client?","options":["all","ids"],"recommendation":"ids","thread":1,"text":"why"}"#,
                    r#"{"kind":"settled","question":1,"resolved_by":1}"#,
                    r#"{"kind":"settled","question":1,"withdrawn":true}"#,
                    r#"{"kind":"question","title":"Again?","text":null,"recommendation":null,"thread":null}"#,
                ] {
                    assert!(run(good).status.success(), "{checker}: {good}");
                }
                let got = threshold_core::read_session(&log);
                assert_eq!(got.len(), 4, "{checker}: every line reads back");
                assert!(matches!(&got[0].body, threshold_core::Body::Question { options, thread: Some(1), .. } if options.len() == 2));
            }
        }

        #[test]
        fn a_brief_across_several_repos_is_checked_with_every_checker() {
            let tmp = tempfile::tempdir().unwrap();
            let paths = [
                (std::env::var_os("PATH").unwrap(), "node"),
                (path_without(tmp.path(), &["node"]).into_os_string(), "python"),
                (path_without(tmp.path(), &["node", "python", "osascript"]).into_os_string(), "shell"),
            ];
            for (i, (path, checker)) in paths.iter().enumerate() {
                let log = tmp.path().join(format!("m{i}.jsonl"));
                let l = log.to_str().unwrap();
                let run = |event: &str| Command::new("sh").arg(SCRIPT).args(["append", l, event]).env("PATH", path).output().unwrap();
                let mut bad = vec![
                    r#"{"kind":"brief","title":"t","summary":"s","repos":[]}"#,
                    r#"{"kind":"brief","title":"t","summary":"s","repos":[{"name":"a b","repo":"/r/a","revision":"main...HEAD"}]}"#,
                    r#"{"kind":"brief","title":"t","summary":"s","repos":[{"name":"a","repo":"r/a","revision":"main...HEAD"}]}"#,
                    r#"{"kind":"brief","title":"t","summary":"s","repos":[{"name":"a","repo":"/r/a","revision":"--output=x"}]}"#,
                    r#"{"kind":"brief","title":"t","summary":"s","stack":"s","layer":1,"repos":[{"name":"a","repo":"/r/a","revision":"main...HEAD"}]}"#,
                    r#"{"kind":"brief","title":"t","summary":"s","repo":"/r/a","repos":[{"name":"a","repo":"/r/a","revision":"main...HEAD"}]}"#,
                ];
                if *checker != "shell" {
                    bad.extend([
                        r#"{"kind":"brief","title":"t","summary":"s","repos":[{"name":"a","repo":"/r/a","revision":"x...y"},{"name":"a","repo":"/r/b","revision":"x...y"}]}"#,
                        r#"{"kind":"brief","title":"t","summary":"s","repos":[{"name":"..","repo":"/r/a","revision":"x...y"}]}"#,
                        r#"{"kind":"brief","title":"t","summary":"s","repos":[{"name":"a","repo":"/r/a"}]}"#,
                    ]);
                }
                for e in bad {
                    assert_eq!(run(e).status.code(), Some(2), "{checker}: {e}");
                }
                let good = r#"{"revision":"main...HEAD","kind":"brief","title":"t","summary":"s","repos":[{"name":"provider","repo":"/r/provider","revision":"main...HEAD"},{"name":"web-client","repo":"/r/web","revision":"main...sign-out"}]}"#;
                assert!(run(good).status.success(), "{checker}: {good}");
                let got = threshold_core::read_session(&log);
                assert_eq!(threshold_core::current_repos(&got).len(), 2, "{checker}: it reads back");
            }
        }

        #[test]
        fn a_layer_of_a_stack_needs_both_its_stack_and_its_layer_with_every_checker() {
            let tmp = tempfile::tempdir().unwrap();
            let paths = [
                (std::env::var_os("PATH").unwrap(), "node"),
                (path_without(tmp.path(), &["node"]).into_os_string(), "python"),
                (path_without(tmp.path(), &["node", "python", "osascript"]).into_os_string(), "shell"),
            ];
            for (i, (path, checker)) in paths.iter().enumerate() {
                let log = tmp.path().join(format!("r{i}.jsonl"));
                let l = log.to_str().unwrap();
                let run = |event: &str| Command::new("sh").arg(SCRIPT).args(["append", l, event]).env("PATH", path).output().unwrap();
                for e in [
                    r#"{"kind":"brief","title":"t","summary":"s","stack":"Covers"}"#,
                    r#"{"kind":"brief","title":"t","summary":"s","layer":1}"#,
                    r#"{"kind":"brief","title":"t","summary":"s","stack":"Covers","layer":0}"#,
                    r#"{"kind":"brief","title":"t","summary":"s","stack":"Covers","layer":"1"}"#,
                    r#"{"kind":"brief","title":"t","summary":"s","stack":"","layer":1}"#,
                    r#"{"kind":"brief","title":"t","summary":"s","stack":"  ","layer":1}"#,
                    r#"{"kind":"brief","title":"t","summary":"s","stack":"Co\"vers","layer":1}"#,
                    r#"{"kind":"brief","title":"t","summary":"s","stack":1,"layer":1}"#,
                    r#"{"kind":"brief","title":"t","summary":"s","stack":" Covers","layer":1}"#,
                    r#"{"kind":"brief","title":"t","summary":"s","stack":"Covers","layer":2,"layer":3}"#,
                    r#"{"kind":"brief","title":"t","summary":"s","stack":"a\tb","layer":1}"#,
                    r#"{"kind":"brief","title":"t","summary":"s","stack":"Covers","layer":5000000000}"#,
                ] {
                    assert_eq!(run(e).status.code(), Some(2), "{checker}: {e}");
                }
                if *checker != "shell" {
                    for e in [r#"{"kind":"brief","title":"t","summary":"s","stack":"Covers","layer":1.5}"#, r#"{"kind":"brief","title":"t","summary":"s","stack":"two\nlines","layer":1}"#] {
                        assert_eq!(run(e).status.code(), Some(2), "{checker}: {e}");
                    }
                }
                assert!(!log.exists() || lines(&log).is_empty(), "{checker}: nothing written");
                assert!(run(r#"{"kind":"brief","title":"t","summary":"s","repo":"/r","stack":"Covers into storage","layer":2}"#).status.success(), "{checker}");
                assert!(run(r#"{"kind":"brief","title":"t","summary":"s"}"#).status.success(), "{checker}: a brief on its own");
                let got = threshold_core::read_session(&log);
                assert!(matches!(&got[0].body, threshold_core::Body::Brief { stack: Some(s), layer: Some(2), .. } if s == "Covers into storage"), "{checker}");
            }
        }

        #[test]
        fn restack_revises_every_layer_to_its_own_revision_or_none_of_them() {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path().join("reviews dir");
            std::fs::create_dir(&dir).unwrap();
            let log = |n: &str| dir.join(format!("{n}.jsonl"));
            // Written top first; one layer revised once already; the same
            // name in another repo, and a review on its own.
            for (name, rev, layer, repo) in [("c", "b...c", 3, "/r"), ("a", "main...a", 1, "/r"), ("b", "a...b", 2, "/r"), ("x", "a...b", 2, "/other")] {
                let brief = format!(r#"{{"kind":"brief","revision":"{rev}","title":"{name}","summary":"s","repo":"{repo}","stack":"Covers","layer":{layer}}}"#);
                assert!(run(&["append", log(name).to_str().unwrap(), &brief]).status.success());
            }
            assert!(run(&["append", log("b").to_str().unwrap(), r#"{"kind":"revised","to":"a...b2"}"#]).status.success());
            assert!(run(&["append", log("solo").to_str().unwrap(), r#"{"kind":"brief","title":"s","summary":"s"}"#]).status.success());
            // A reviewer's note on the middle layer, not yet read.
            append_line(&log("b"), r#"{"seq":3,"at_ms":1,"from":"threshold","kind":"pinned","base":"0a","head":"0b","digest":"d"}"#);
            append_line(&log("b"), r#"{"seq":4,"at_ms":1,"from":"human","kind":"note","text":"wait"}"#);
            let out = run(&["restack", log("c").to_str().unwrap(), "merged a up"]);
            assert_eq!(out.status.code(), Some(3), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(lines(&log("a")).len(), 1, "nothing written to any layer");
            assert!(run(&["read", log("b").to_str().unwrap()]).status.success());

            let out = run(&["restack", log("c").to_str().unwrap(), r#"merged "a" up"#]);
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            for (name, to) in [("a", "main...a"), ("b", "a...b2"), ("c", "b...c")] {
                let last = threshold_core::read_session(&log(name)).pop().unwrap();
                assert!(matches!(&last.body, threshold_core::Body::Revised { to: t, note: Some(n), restart: false } if t == to && n == r#"merged "a" up"#), "{name}: {last:?}");
                assert_eq!(last.from, threshold_core::Author::Agent);
            }
            assert_eq!(lines(&log("x")).len(), 1, "another repo's stack is left alone");
            assert_eq!(lines(&log("solo")).len(), 1);
            let before = lines(&log("a")).len();
            let out = run(&["restack", log("a").to_str().unwrap(), "a\tb"]);
            assert_eq!(out.status.code(), Some(2));
            assert!(String::from_utf8_lossy(&out.stderr).contains("nothing was written"));
            assert_eq!(lines(&log("a")).len(), before);
            let out = run(&["regroup", log("solo").to_str().unwrap()]);
            assert_eq!(out.status.code(), Some(2), "a review on its own has no stack");
        }

        #[test]
        fn a_group_is_checked_waited_on_and_revised_only_where_it_moved() {
            let tmp = tempfile::tempdir().unwrap();
            let repo = tmp.path().join("repo");
            std::fs::create_dir(&repo).unwrap();
            let git = |args: &[&str]| {
                let out = Command::new("git").arg("-C").arg(&repo).args(["-c", "user.email=t@example.com", "-c", "user.name=T"]).args(args).output().unwrap();
                assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
                String::from_utf8(out.stdout).unwrap().trim().to_string()
            };
            git(&["init", "-q", "-b", "main"]);
            git(&["commit", "-q", "--allow-empty", "-m", "base"]);
            let log = |n: &str| tmp.path().join(format!("{n}.jsonl"));
            let pin = |n: &str| {
                let seq = lines(&log(n)).len() + 1;
                append_line(&log(n), &format!(r#"{{"seq":{seq},"at_ms":1,"from":"threshold","kind":"pinned","base":"{}","head":"{}","digest":"d"}}"#, git(&["rev-parse", "main"]), git(&["rev-parse", n])));
                assert!(run(&["read", log(n).to_str().unwrap()]).status.success());
            };
            for n in ["a", "b", "g", "old"] {
                git(&["branch", n, "main"]);
                let brief = format!(r#"{{"kind":"brief","revision":"main...{n}","title":"{n}","summary":"s","repo":"{}"}}"#, repo.display());
                assert!(run(&["append", log(n).to_str().unwrap(), &brief]).status.success());
                pin(n);
            }
            let g = log("g");
            let g = g.to_str().unwrap();
            let paths = [
                (std::env::var_os("PATH").unwrap(), "node"),
                (path_without(tmp.path(), &["node"]).into_os_string(), "python"),
                (path_without(tmp.path(), &["node", "python", "osascript"]).into_os_string(), "shell"),
            ];
            let good = r#"{"kind":"group","stack":["a.jsonl",{"title":"More","bundle":[{"review":"b.jsonl","wait_for":"a day","needs":["a.jsonl"]}]}],"split_from":"old.jsonl"}"#;
            for (path, checker) in &paths {
                let send = |e: &str| Command::new("sh").arg(SCRIPT).args(["append", g, e]).env("PATH", path).output().unwrap().status.code();
                for e in [
                    r#"{"kind":"group"}"#,
                    r#"{"kind":"group","stack":[]}"#,
                    r#"{"kind":"group","stack":"a.jsonl"}"#,
                    r#"{"kind":"group","bundle":["a.jsonl",{"review":"b.jsonl","needs":"a.jsonl"}]}"#,
                    r#"{"kind":"group","bundle":["a.jsonl","gone.jsonl"]}"#,
                    r#"{"kind":"group","bundle":["a.jsonl","g.jsonl"]}"#,
                ] {
                    assert_eq!(send(e), Some(2), "{checker}: {e}");
                }
                assert_eq!(send(good), Some(0), "{checker}");
            }
            assert!(matches!(threshold_core::read_session(&log("g")).pop().unwrap().body, threshold_core::Body::Group { stack: Some(_), .. }));
            // A group isn't a part of another, and a link isn't a part.
            assert_eq!(run(&["append", log("old").to_str().unwrap(), r#"{"kind":"group","stack":["a.jsonl","g.jsonl"]}"#]).status.code(), Some(2));

            // From a part, a wait covers the group's own log and every
            // other part, and not the review it was split from.
            append_line(&log("old"), r#"{"seq":3,"at_ms":1,"from":"human","kind":"note","text":"old"}"#);
            assert_eq!(run(&["wait-group", log("b").to_str().unwrap(), "1"]).status.code(), Some(124));
            append_line(&log("a"), r#"{"seq":3,"at_ms":1,"from":"human","kind":"note","text":"on a"}"#);
            append_line(&log("g"), r#"{"seq":6,"at_ms":1,"from":"human","kind":"note","text":"on all"}"#);
            let out = run(&["wait-group", log("b").to_str().unwrap(), "5"]);
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            assert!(text.contains(&format!("== {g} (group)")) && text.contains("a.jsonl (part)") && text.contains("on all"), "{text}");

            // One part moves, and the whole with it; the other keeps its verdict.
            let tree = git(&["rev-parse", "main^{tree}"]);
            let moved = git(&["commit-tree", &tree, "-p", "main", "-m", "more"]);
            for n in ["b", "g"] {
                git(&["branch", "-f", n, &moved]);
            }
            let before = lines(&log("a")).len();
            let out = run(&["regroup", g, "fixed b"]);
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(lines(&log("a")).len(), before, "a hasn't moved");
            for n in ["b", "g"] {
                assert!(matches!(threshold_core::read_session(&log(n)).pop().unwrap().body, threshold_core::Body::Revised { to, .. } if to == format!("main...{n}")), "{n}");
            }

            // Sent and not pinned yet, neither is sent a second time.
            let before = (lines(&log("b")).len(), lines(&log("g")).len());
            assert!(run(&["regroup", g, "again"]).status.success());
            assert_eq!((lines(&log("b")).len(), lines(&log("g")).len()), before);

            // Linked to but not in the group, a review isn't revised.
            assert!(run(&["append", g, r#"{"kind":"group","stack":["a.jsonl",{"review":"b.jsonl","needs":["old.jsonl"]}]}"#]).status.success());
            assert!(run(&["read", log("old").to_str().unwrap()]).status.success());
            git(&["branch", "-f", "old", &moved]);
            let before = lines(&log("old")).len();
            run(&["regroup", g]);
            assert_eq!(lines(&log("old")).len(), before);

            // With the group deleted, a wait on a part still hears it, and
            // one on the group says so.
            let waiting = Command::new("sh").arg(SCRIPT).args(["wait-group", log("b").to_str().unwrap(), "20"]).stdout(std::process::Stdio::piped()).spawn().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(1500));
            std::fs::remove_file(log("g")).unwrap();
            std::fs::write(format!("{g}.cursor"), "deleted\n").unwrap();
            assert_eq!(run(&["wait-group", g, "1"]).status.code(), Some(5));
            let seq = lines(&log("b")).len() + 1;
            append_line(&log("b"), &format!(r#"{{"seq":{seq},"at_ms":1,"from":"human","kind":"note","text":"still here"}}"#));
            assert!(String::from_utf8_lossy(&waiting.wait_with_output().unwrap().stdout).contains("still here"));
        }

        #[test]
        fn wait_stack_wakes_for_a_line_in_any_layer_and_reads_that_layer() {
            let tmp = tempfile::tempdir().unwrap();
            let log = |n: &str| tmp.path().join(format!("{n}.jsonl"));
            for (name, layer) in [("a", 1), ("b", 2)] {
                let brief = format!(r#"{{"kind":"brief","revision":"x","title":"{name}","summary":"s","repo":"/r","stack":"S","layer":{layer}}}"#);
                assert!(run(&["append", log(name).to_str().unwrap(), &brief]).status.success());
            }
            let quiet = run(&["wait-stack", log("b").to_str().unwrap(), "1"]);
            assert_eq!(quiet.status.code(), Some(124));
            // A line still being written in a layer is not there yet.
            {
                use std::io::Write;
                let mut f = std::fs::OpenOptions::new().append(true).open(log("b")).unwrap();
                write!(f, r#"{{"seq":2,"at_ms":1,"from":"human","kind":"no"#).unwrap();
            }
            assert_eq!(run(&["wait-stack", log("b").to_str().unwrap(), "1"]).status.code(), Some(124));
            {
                use std::io::Write;
                let mut f = std::fs::OpenOptions::new().append(true).open(log("b")).unwrap();
                writeln!(f, r#"te","text":"later"}}"#).unwrap();
            }
            assert!(run(&["read", log("b").to_str().unwrap()]).status.success());
            // A note for layer 1, written while the agent watches layer 2.
            append_line(&log("a"), r#"{"seq":2,"at_ms":1,"from":"human","kind":"note","text":"fix this in layer 1"}"#);
            let out = run(&["wait-stack", log("b").to_str().unwrap(), "10"]);
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            let text = String::from_utf8_lossy(&out.stdout);
            assert!(text.contains(&format!("== {} (layer 1)", log("a").display())), "{text}");
            assert!(text.contains("fix this in layer 1"));
            assert!(!text.contains("(layer 2)"), "only the layer with something new");
            assert_eq!(run(&["cursor", log("a").to_str().unwrap()]).stdout, b"2\n", "read moved that layer's cursor");
            assert_eq!(run(&["wait-stack", log("solo").to_str().unwrap(), "1"]).status.code(), Some(1));
        }

        #[test]
        fn attachments_the_log_reader_would_drop_are_refused() {
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("r.jsonl");
            let l = log.to_str().unwrap();
            for bad in [
                r#"{"kind":"reply","text":"x","attachments":"/a.png"}"#,
                r#"{"kind":"reply","text":"x","attachments":[{"path":"/a.png"}]}"#,
                r#"{"kind":"reply","text":"x","attachments":[{"path":"rel.png","media_type":"image/png"}]}"#,
                r#"{"kind":"reply","text":"x","attachments":[{"path":"/etc/passwd","media_type":"image/png"}]}"#,
                r#"{"kind":"reply","text":"x","attachments":[{"path":"/r.assets/../../x.png","media_type":"image/png"}]}"#,
                r#"{"kind":"reply","text":"x","attachments":[{"path":"/r.assets/a.svg","media_type":"image/svg+xml"}]}"#,
            ] {
                assert_eq!(run(&["append", l, bad]).status.code(), Some(2), "{bad}");
            }
            let own = format!("{}/r.assets/a.png", tmp.path().canonicalize().unwrap().display());
            let elsewhere = format!("{}/other.assets/a.png", tmp.path().canonicalize().unwrap().display());
            let reply = |p: &str| format!(r#"{{"kind":"reply","text":"x","attachments":[{{"path":"{p}","media_type":"image/png"}}]}}"#);
            assert_eq!(run(&["append", l, &reply(&elsewhere)]).status.code(), Some(2), "another log's folder");
            let canon = tmp.path().canonicalize().unwrap().join("r.jsonl");
            assert_eq!(run(&["append", canon.to_str().unwrap(), &reply(&own)]).status.code(), Some(2), "not there yet");
            std::fs::create_dir_all(threshold_core::assets_dir(&canon)).unwrap();
            std::fs::write(&own, b"\x89PNG\r\n\x1a\n").unwrap();
            assert!(run(&["append", canon.to_str().unwrap(), &reply(&own)]).status.success());
            let got = threshold_core::read_session(&log);
            assert_eq!(got[0].attachments[0].path, own, "and it reads back with its image");
        }

        #[test]
        fn attach_copies_a_picture_or_video_in_and_every_checker_takes_video_caption_and_poster() {
            let tmp = tempfile::tempdir().unwrap();
            let src = tmp.path().join("src");
            std::fs::create_dir(&src).unwrap();
            let file = |name: &str, bytes: &[u8]| {
                let p = src.join(name);
                std::fs::write(&p, bytes).unwrap();
                p.to_string_lossy().into_owned()
            };
            let mp4 = file("fade.mp4", b"\0\0\0\x20ftypisom body");
            let png = file("still.png", b"\x89PNG\r\n\x1a\nbody");
            let webm = file("clip.webm", b"\x1a\x45\xdf\xa3body");
            let txt = file("notes.txt", b"hello");
            let paths = [
                (std::env::var_os("PATH").unwrap(), "node"),
                (path_without(tmp.path(), &["node"]).into_os_string(), "python"),
                (path_without(tmp.path(), &["node", "python", "osascript"]).into_os_string(), "shell"),
            ];
            for (i, (path, checker)) in paths.iter().enumerate() {
                let log = tmp.path().join(format!("r{i}.jsonl"));
                let l = log.to_str().unwrap();
                let run = |args: &[&str]| Command::new("sh").arg(SCRIPT).args(args).env("PATH", path).output().unwrap();
                let attach = |f: &str| {
                    let out = run(&["attach", l, f]);
                    assert!(out.status.success(), "{checker}: attach {f}: {}", String::from_utf8_lossy(&out.stderr));
                    serde_json::from_slice::<threshold_core::Attachment>(&out.stdout).unwrap()
                };
                let video = attach(&mp4);
                assert_eq!(video.media_type, "video/mp4");
                assert!(threshold_core::is_attachment_of(&log, &video.path), "{checker}: copied into the log's own folder");
                assert_eq!(attach(&mp4), video, "{checker}: the same file twice is one copy");
                let still = attach(&png);
                assert_eq!(still.media_type, "image/png");
                assert_eq!(attach(&webm).media_type, "video/webm");
                assert_eq!(run(&["attach", l, &txt]).status.code(), Some(2), "{checker}: not a picture or video");
                assert_eq!(run(&["attach", l, "/no/such/file.png"]).status.code(), Some(2));
                // The copy outlives the original.
                let reply = format!(r#"{{"kind":"reply","text":"the fade","attachments":[{{"path":"{}","media_type":"video/mp4","caption":"scrolled to the credits","poster":"{}"}}]}}"#, video.path, still.path);
                let bad = [
                    reply.replace("video/mp4", "video/quicktime"),
                    reply.replace(&still.path, &png),
                    reply.replace(&video.path, &mp4),
                ];
                for b in &bad {
                    assert_eq!(run(&["append", l, b]).status.code(), Some(2), "{checker}: {b}");
                }
                let one = format!(r#"{{"path":"{}","media_type":"image/png"}}"#, still.path);
                let list = |items: &str| format!(r#"{{"kind":"reply","text":"x","attachments":[{one},{items}]}}"#);
                for b in [
                    reply.replace(r#""scrolled to the credits""#, "3"),
                    reply.replace("scrolled to the credits", "two\\nlines"),
                    list(&format!(r#"{{"path":"{}"}}"#, still.path)),
                    list(r#"{"media_type":"image/png"}"#),
                    list(&format!(r#""{}""#, still.path)),
                    list(&format!(r#"{{"path":"{}","media_type":"text/plain"}}"#, still.path)),
                    list(&format!(r#"{{"path":"{}/gone.png","media_type":"image/png"}}"#, std::path::Path::new(&still.path).parent().unwrap().display())),
                ] {
                    assert_eq!(run(&["append", l, &b]).status.code(), Some(2), "{checker}: {b}");
                }
                let b = reply.replace("scrolled to the credits", "two\\u000alines");
                assert_eq!(run(&["append", l, &b]).status.code(), Some(2), "{checker}: {b}");
                if *checker == "shell" {
                    let b = reply.replace(r#""media_type":"video/mp4""#, r#""media_type":"video/mp4","media_type":"image/png""#);
                    assert_eq!(run(&["append", l, &b]).status.code(), Some(2), "{checker}: a key twice");
                }
                let heic = file("photo.heic", b"\0\0\0\x18ftypheic rest");
                assert_eq!(run(&["attach", l, &heic]).status.code(), Some(2), "{checker}: a HEIC photo is not an MP4");
                let out = run(&["append", l, &reply.replace(&video.path, &mp4)]);
                assert!(String::from_utf8_lossy(&out.stderr).contains("attach"), "{checker}: a path outside says how to copy it in");
                assert!(run(&["append", l, &reply]).status.success(), "{checker}: {reply}");
                let got = threshold_core::read_session(&log);
                assert_eq!(got.len(), 1, "{checker}: only the good line");
                let a = &got[0].attachments[0];
                assert_eq!((a.caption.as_deref(), a.poster.as_deref()), (Some("scrolled to the credits"), Some(still.path.as_str())));
            }
        }

        #[test]
        fn add_hands_over_a_folder_as_it_is_and_every_checker_agrees() {
            let tmp = tempfile::tempdir().unwrap();
            let lab = tmp.path().join("my lab");
            std::fs::create_dir_all(lab.join("out")).unwrap();
            for (name, text) in [("run.sh", "echo hi\n"), ("README.md", "# What I found\n"), ("out/times & more.csv", "n,ms\n1,2\n"), (".DS_Store", "x"), ("empty", "")] {
                std::fs::write(lab.join(name), text).unwrap();
            }
            let src = lab.to_str().unwrap();
            let paths = [
                (std::env::var_os("PATH").unwrap(), "node"),
                (path_without(tmp.path(), &["node"]).into_os_string(), "python"),
                (path_without(tmp.path(), &["node", "python", "osascript"]).into_os_string(), "shell"),
            ];
            for (i, (path, checker)) in paths.iter().enumerate() {
                let dir = tmp.path().join("re views");
                std::fs::create_dir_all(&dir).unwrap();
                let log = dir.join(format!("r{i}.jsonl"));
                let l = log.to_str().unwrap();
                let run = |args: &[&str]| {
                    let out = Command::new("sh").arg(SCRIPT).args(args).env("PATH", path).output().unwrap();
                    (out.status.code(), String::from_utf8_lossy(&out.stderr).into_owned())
                };
                assert_eq!(run(&["append", l, r#"{"kind":"brief","title":"T","summary":"s"}"#]).0, Some(0));
                let (code, err) = run(&["add", l, src, r#"{"title":"Is {it} \"slow\"?","label":"Lab","chapter":"One"}"#]);
                assert_eq!(code, Some(0), "{checker}: {err}");
                assert_eq!(run(&["add", l, src, r#" {"title":"Again","replaces":2} "#, "./run.sh"]).0, Some(0), "{checker}");
                assert_eq!(run(&["add", l, &format!("{src}/run.sh"), r#"{"title":"One file"}"#]).0, Some(0), "{checker}");
                let bad = [
                    "{}", r#"{"title":3}"#, r#"{"title":" "}"#, r#"{"title":"a\nb"}"#, r#"{"title":"x","label":3}"#, r#"{"title":"x","replaces":1}"#,
                    r#"{"title":"x","in_reply_to":"2"}"#, r#"{"title":"x","files":[]}"#, r#"{"title":"x","title":"y"}"#, "title",
                    r#"{"title":"x","in_reply_to":999}"#, r#"{"title":"x","ask":"Lab"}"#,
                ];
                for b in bad {
                    assert_eq!(run(&["add", l, src, b]).0, Some(2), "{checker}: {b}");
                }
                assert_eq!(run(&["add", l, src, r#"{"title":"x"}"#, "gone.md"]).0, Some(2), "{checker}");
                assert_eq!(run(&["add", l, "/no/such", r#"{"title":"x"}"#]).0, Some(2), "{checker}");
                let (code, err) = run(&["append", l, r#"{"kind":"item","title":"x","files":[]}"#]);
                assert!(code == Some(2) && err.contains(" add "), "{checker}: {err}");

                assert_eq!(run(&["append", l, r#"{"kind":"reply","text":"hi","on":"the retry path"}"#]).0, Some(2), "{checker}");

                let events = threshold_core::read_session(&log);
                assert_eq!(events.len(), 4, "{checker}");
                let files = |n: usize| match &events[n].body {
                    threshold_core::Body::Item { files, .. } => files.iter().map(|f| f.name.clone()).collect::<Vec<_>>(),
                    b => panic!("{b:?}"),
                };
                assert_eq!(files(1), ["README.md", "empty", "out/times & more.csv", "run.sh"], "{checker}: opens on the README");
                assert_eq!(files(2)[0], "run.sh", "{checker}: or on the one named");
                assert_eq!(files(3), ["run.sh"], "{checker}");
                assert!(matches!(&events[1].body, threshold_core::Body::Item { title, label: Some(l), chapter: Some(c), .. } if title == r#"Is {it} "slow"?"# && l == "Lab" && c == "One"));
                assert_eq!(threshold_core::items(&events).len(), 2, "{checker}");
                assert!(matches!(crate::read_item(&log, 2, "out/times & more.csv"), Ok(crate::ItemContent::Text { text, .. }) if text == "n,ms\n1,2\n"), "{checker}");
                let out = crate::unpack_item(&log, 2).unwrap();
                assert_eq!(std::fs::read_to_string(out.join("out/times & more.csv")).unwrap(), "n,ms\n1,2\n");
            }
            let log = tmp.path().join("r.jsonl");
            // Nothing is copied when one file is too big, or can't be seen.
            let big = std::fs::File::create(lab.join("z.bin")).unwrap();
            big.set_len(20 * 1024 * 1024 + 1).unwrap();
            let out = run(&["add", log.to_str().unwrap(), src, r#"{"title":"x"}"#]);
            assert!(out.status.code() == Some(2) && String::from_utf8_lossy(&out.stderr).contains("20 MB"));
            std::fs::remove_file(lab.join("z.bin")).unwrap();
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(lab.join("out"), std::fs::Permissions::from_mode(0o000)).unwrap();
            let out = run(&["add", log.to_str().unwrap(), src, r#"{"title":"x"}"#]);
            std::fs::set_permissions(lab.join("out"), std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(out.status.code() == Some(2) && String::from_utf8_lossy(&out.stderr).contains("could not read"));
            assert!(!log.exists() && !tmp.path().join("r.assets").exists());
            // A link could lead anywhere, so it is refused.
            std::os::unix::fs::symlink("/etc/hosts", lab.join("hosts")).unwrap();
            let out = run(&["add", log.to_str().unwrap(), src, r#"{"title":"x"}"#]);
            assert!(out.status.code() == Some(2) && String::from_utf8_lossy(&out.stderr).contains("link"));
            assert!(!log.exists());
            std::fs::remove_file(lab.join("hosts")).unwrap();
            std::fs::write(lab.join("two\nlines"), "x").unwrap();
            assert_eq!(run(&["add", log.to_str().unwrap(), src, r#"{"title":"x"}"#]).status.code(), Some(2));
        }

        #[test]
        fn attach_then_append_works_under_a_folder_with_a_space_in_its_name() {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path().join("my reviews");
            std::fs::create_dir(&dir).unwrap();
            let log = dir.join("r.jsonl");
            let l = log.to_str().unwrap();
            let png = tmp.path().join("a.png");
            std::fs::write(&png, b"\x89PNG\r\n\x1a\nbody").unwrap();
            let out = run(&["attach", l, png.to_str().unwrap()]);
            assert!(out.status.success());
            let a: threshold_core::Attachment = serde_json::from_slice(&out.stdout).unwrap();
            let reply = format!(r#"{{"kind":"reply","text":"x","attachments":[{{"path":"{}","media_type":"image/png"}}]}}"#, a.path);
            let out = run(&["append", l, &reply]);
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(threshold_core::read_session(&log)[0].attachments, vec![a]);
        }

        #[test]
        fn writing_never_moves_the_cursor_so_wait_still_finds_an_earlier_note() {
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("r.jsonl");
            let l = log.to_str().unwrap();
            run(&["append", l, r#"{"kind":"brief"}"#]);
            run(&["read", l]);
            assert_eq!(String::from_utf8(run(&["cursor", l]).stdout).unwrap().trim(), "1");
            run(&["append", l, r#"{"kind":"note","text":"flag"}"#]);
            append_line(&log, r#"{"seq":3,"from":"threshold","kind":"pinned"}"#);
            assert_eq!(String::from_utf8(run(&["cursor", l]).stdout).unwrap().trim(), "1");

            // There is an unread line already, so wait returns at once.
            let waited = run(&["wait", l, "5"]);
            assert!(waited.status.success());
            assert!(String::from_utf8(waited.stdout).unwrap().starts_with("3: "));
            assert_eq!(String::from_utf8(run(&["cursor", l]).stdout).unwrap().trim(), "3");

            // Nothing left: the time limit passes and says so.
            assert_eq!(run(&["wait", l, "1"]).status.code(), Some(124));
        }

        #[test]
        fn a_wait_on_a_review_that_is_deleted_ends_and_says_so() {
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("r.jsonl");
            let l = log.to_str().unwrap().to_string();
            run(&["append", &l, r#"{"kind":"brief"}"#]);
            let waiting = std::thread::spawn({
                let l = l.clone();
                move || run(&["wait", &l, "20"])
            });
            std::thread::sleep(std::time::Duration::from_millis(500));
            std::fs::remove_file(&log).unwrap();
            let out = waiting.join().unwrap();
            assert_eq!(out.status.code(), Some(5));
            assert!(String::from_utf8_lossy(&out.stderr).contains("deleted"));

            // Deleted by Threshold, the review stays deleted: every command
            // says so, and nothing writes it back into being.
            let dir = tmp.path().join("inbox");
            std::fs::create_dir(&dir).unwrap();
            let log = dir.join("2026-01-01-x.jsonl");
            let l = log.to_str().unwrap();
            run(&["append", l, r#"{"kind":"brief"}"#]);
            threshold_core::delete_review(&dir, &log).unwrap();
            for args in [vec!["append", l, r#"{"kind":"note","text":"hi"}"#], vec!["read", l], vec!["wait", l, "1"]] {
                assert_eq!(run(&args).status.code(), Some(5), "{args:?}");
            }
            assert!(!log.exists(), "not written back");
        }

        /// A wait as an agent would start one: in the background, as a
        /// session or as no session at all.
        fn spawn_wait(args: &[&str], session: Option<&str>) -> std::process::Child {
            let mut c = Command::new("sh");
            c.arg(SCRIPT).args(args).env_remove("CLAUDE_CODE_SESSION_ID").env_remove("THRESHOLD_AGENT");
            if let Some(s) = session {
                c.env("CLAUDE_CODE_SESSION_ID", s);
            }
            c.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().unwrap()
        }

        fn locks(log: &Path) -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(threshold_core::watchers::watchers_dir(log))
                .map(|d| d.filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".lock")).collect())
                .unwrap_or_default();
            v.sort();
            v
        }

        fn left(log: &Path) -> serde_json::Value {
            serde_json::from_str(&std::fs::read_to_string(threshold_core::watchers::watchers_dir(log).join("left")).unwrap()).unwrap()
        }

        /// Wait for `f` to hold, for up to five seconds.
        fn soon(f: impl Fn() -> bool) -> bool {
            for _ in 0..50 {
                if f() {
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            false
        }

        #[test]
        fn two_agents_waiting_on_one_review_keep_a_file_each_and_say_why_they_left() {
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("r.jsonl");
            let l = log.to_str().unwrap();
            run(&["append", l, r#"{"kind":"brief"}"#]);
            let mut one = spawn_wait(&["wait", l, "30"], Some("session-one"));
            let mut two = spawn_wait(&["wait", l, "30"], Some("session-two"));
            assert!(soon(|| locks(&log).len() == 2), "{:?}", locks(&log));
            let names = locks(&log);
            assert!(names[0].starts_with("session-one-") && names[1].starts_with("session-two-"), "{names:?}");
            let body: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(threshold_core::watchers::watchers_dir(&log).join(&names[0])).unwrap()).unwrap();
            assert_eq!(body["session"], "session-one");
            assert_eq!(body["agent"], "Claude Code");
            assert_eq!(body["command"], "wait");
            assert!(body["pid"].as_u64().is_some() && body["host"].as_str().is_some_and(|h| !h.is_empty()));
            let p = threshold_core::presence(&log, std::time::SystemTime::now()).unwrap();
            assert_eq!(p.listening, 2);

            // A note: whichever reads it goes to work on it, and says so.
            // (Both may: they share the review's read position.)
            append_line(&log, r#"{"seq":2,"at_ms":1,"from":"human","kind":"note","text":"why?"}"#);
            assert!(soon(|| locks(&log).len() < 2), "one went to read it");
            assert_eq!(left(&log)["why"], "read");
            // Any still waiting is stopped by its session: its file goes too.
            for c in [&mut one, &mut two] {
                if c.try_wait().unwrap().is_none() {
                    Command::new("kill").arg(c.id().to_string()).status().unwrap();
                    c.wait().unwrap();
                    assert_eq!(left(&log)["why"], "stopped");
                } else {
                    c.wait().unwrap();
                }
            }
            assert!(locks(&log).is_empty());
            let p = threshold_core::presence(&log, std::time::SystemTime::now()).unwrap();
            assert_eq!(p.listening, 0);
            assert!(p.left_at_ms.is_some());
        }

        #[test]
        fn a_wait_says_which_session_and_directory_it_runs_in_and_that_outlives_it() {
            let tmp = tempfile::tempdir().unwrap();
            let work = tmp.path().join("a \"quoted\" dir");
            std::fs::create_dir(&work).unwrap();
            let log = tmp.path().join("r.jsonl");
            let l = log.to_str().unwrap();
            run(&["append", l, r#"{"kind":"brief"}"#]);
            let mut c = Command::new("sh");
            c.arg(SCRIPT).args(["wait", l, "30"]).current_dir(&work).env_remove("THRESHOLD_AGENT").env_remove("CLAUDE_PROJECT_DIR").env("CLAUDE_CODE_SESSION_ID", "sess-1");
            let mut child = c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
            assert!(soon(|| locks(&log).len() == 1));
            let body: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(threshold_core::watchers::watchers_dir(&log).join(&locks(&log)[0])).unwrap()).unwrap();
            let real = std::fs::canonicalize(&work).unwrap();
            assert_eq!(body["session"], "sess-1");
            assert_eq!(std::fs::canonicalize(body["cwd"].as_str().unwrap()).unwrap(), real);
            Command::new("kill").arg(child.id().to_string()).status().unwrap();
            child.wait().unwrap();
            assert_eq!(left(&log)["session"], "sess-1");
            let w = threshold_core::watchers::last_watcher(&log).unwrap();
            assert_eq!(w.session.as_deref(), Some("sess-1"));
            assert_eq!(std::fs::canonicalize(w.cwd.unwrap()).unwrap(), real);
        }

        #[test]
        fn a_wait_records_claude_codes_project_directory_over_where_it_runs() {
            let tmp = tempfile::tempdir().unwrap();
            let sub = tmp.path().join("sub");
            std::fs::create_dir(&sub).unwrap();
            let log = tmp.path().join("r.jsonl");
            let l = log.to_str().unwrap();
            run(&["append", l, r#"{"kind":"brief"}"#]);
            let out = Command::new("sh").arg(SCRIPT).args(["wait", l, "1"]).current_dir(&sub)
                .env("CLAUDE_CODE_SESSION_ID", "s").env("CLAUDE_PROJECT_DIR", "/the/project").output().unwrap();
            assert_eq!(out.status.code(), Some(124));
            assert_eq!(left(&log)["cwd"], "/the/project");
        }

        #[test]
        fn a_wait_that_runs_out_of_time_says_so_and_the_next_follows() {
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("r.jsonl");
            let l = log.to_str().unwrap();
            run(&["append", l, r#"{"kind":"brief"}"#]);
            let out = spawn_wait(&["wait", l, "1"], Some("s")).wait_with_output().unwrap();
            assert_eq!(out.status.code(), Some(124));
            assert!(locks(&log).is_empty());
            assert_eq!(left(&log)["why"], "timeout");
            // Still listening, for the moment it takes to start the next wait.
            assert_eq!(threshold_core::presence(&log, std::time::SystemTime::now()).unwrap().listening, 1);
        }

        #[test]
        fn wait_group_keeps_a_file_in_every_log_it_watches() {
            let tmp = tempfile::tempdir().unwrap();
            let log = |n: &str| tmp.path().join(format!("{n}.jsonl"));
            for (name, layer) in [("a", 1), ("b", 2)] {
                let brief = format!(r#"{{"kind":"brief","revision":"x","title":"{name}","summary":"s","repo":"/r","stack":"S","layer":{layer}}}"#);
                assert!(run(&["append", log(name).to_str().unwrap(), &brief]).status.success());
            }
            let waiting = spawn_wait(&["wait-group", log("b").to_str().unwrap(), "30"], Some("grouped"));
            assert!(soon(|| locks(&log("a")).len() == 1 && locks(&log("b")).len() == 1));
            for n in ["a", "b"] {
                let l = locks(&log(n));
                assert!(l.len() == 1 && l[0].starts_with("grouped-"), "{l:?}");
            }
            append_line(&log("a"), r#"{"seq":2,"at_ms":1,"from":"human","kind":"note","text":"fix this in layer 1"}"#);
            let out = waiting.wait_with_output().unwrap();
            assert!(out.status.success());
            for n in ["a", "b"] {
                assert!(locks(&log(n)).is_empty(), "{n}");
            }
            // It went to act on the note in one part; it's busy with the group.
            assert_eq!(left(&log("a"))["why"], "read");
            assert_eq!(left(&log("b"))["why"], "elsewhere");
        }

        #[test]
        fn a_killed_wait_goes_stale_by_age_and_by_pid_and_a_wait_with_no_session_is_named_by_host_and_pid() {
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("r.jsonl");
            let l = log.to_str().unwrap();
            run(&["append", l, r#"{"kind":"brief"}"#]);
            // No session: the file is named by host and pid, and has no
            // session or name in it.
            let mut killed = spawn_wait(&["wait", l, "30"], None);
            let pid = killed.id();
            assert!(soon(|| locks(&log).len() == 1));
            let name = locks(&log).remove(0);
            assert!(name.ends_with(&format!("-{pid}.lock")), "{name}");
            let body: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(threshold_core::watchers::watchers_dir(&log).join(&name)).unwrap()).unwrap();
            assert!(body.get("session").is_none() && body.get("agent").is_none(), "{body}");
            assert_eq!(body["pid"].as_u64(), Some(pid as u64));

            // Killed outright: nothing tidies up, and the file stays.
            killed.kill().unwrap();
            killed.wait().unwrap();
            assert_eq!(locks(&log), vec![name.clone()]);
            let later = std::time::SystemTime::now() + threshold_core::watchers::LIVE_FOR;
            let p = threshold_core::presence(&log, later).unwrap();
            assert_eq!((p.listening, p.left_because), (0, Some(threshold_core::LeftBecause::Stopped)), "stale by age");

            // The next wait on this machine sees its pid is gone and clears it.
            let mut next = spawn_wait(&["wait", l, "30"], None);
            assert!(soon(|| locks(&log).len() == 1 && locks(&log)[0] != name), "{:?}", locks(&log));
            next.kill().unwrap();
            next.wait().unwrap();
        }

        #[test]
        fn one_session_waiting_twice_keeps_two_files_and_counts_once() {
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("r.jsonl");
            let l = log.to_str().unwrap();
            run(&["append", l, r#"{"kind":"brief"}"#]);
            let mut a = spawn_wait(&["wait", l, "30"], Some("same"));
            let mut b = spawn_wait(&["wait", l, "30"], Some("same"));
            assert!(soon(|| locks(&log).len() == 2), "{:?}", locks(&log));
            assert_eq!(threshold_core::presence(&log, std::time::SystemTime::now()).unwrap().listening, 1);
            for c in [&mut a, &mut b] {
                c.kill().unwrap();
                c.wait().unwrap();
            }
        }

        #[test]
        fn a_verdict_or_threshold_line_is_not_going_to_work_on_a_note() {
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("r.jsonl");
            let l = log.to_str().unwrap();
            run(&["append", l, r#"{"kind":"brief"}"#]);
            let waiting = spawn_wait(&["wait", l, "30"], Some("v"));
            assert!(soon(|| locks(&log).len() == 1));
            append_line(&log, r#"{"seq":2,"at_ms":1,"from":"human","kind":"verdict","verdict":"approved"}"#);
            waiting.wait_with_output().unwrap();
            assert_eq!(left(&log)["why"], "stopped");
        }

        #[test]
        fn a_wait_on_a_review_being_deleted_leaves_no_folder_behind() {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path().join("inbox");
            std::fs::create_dir(&dir).unwrap();
            let log = dir.join("2026-01-01-x.jsonl");
            let l = log.to_str().unwrap();
            run(&["append", l, r#"{"kind":"brief"}"#]);
            let waiting = spawn_wait(&["wait", l, "30"], Some("d"));
            assert!(soon(|| locks(&log).len() == 1));
            threshold_core::delete_review(&dir, &log).unwrap();
            let out = waiting.wait_with_output().unwrap();
            assert_eq!(out.status.code(), Some(5));
            assert!(!threshold_core::watchers::watchers_dir(&log).exists());
        }

        #[test]
        fn a_line_still_being_written_is_not_read() {
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("r.jsonl");
            let l = log.to_str().unwrap();
            run(&["append", l, r#"{"kind":"brief"}"#]);
            run(&["read", l]);
            std::fs::OpenOptions::new().append(true).open(&log).map(|mut f| {
                use std::io::Write;
                write!(f, r#"{{"seq":2,"from":"human","#).unwrap();
            }).unwrap();
            assert_eq!(String::from_utf8(run(&["read", l]).stdout).unwrap(), "");
            assert_eq!(String::from_utf8(run(&["cursor", l]).stdout).unwrap().trim(), "1");
        }

        #[test]
        fn malformed_events_are_refused_before_anything_is_written() {
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("r.jsonl");
            let l = log.to_str().unwrap();
            for bad in [
                "not json",
                "{\"a\":1,\n\"b\":2}",
                r#"{"seq":9,"kind":"note"}"#,
                r#"{"from":"human","kind":"note"}"#,
                "{}",
                "{kind: note, text: oops}",
                r#"{"kind":"note",}"#,
                r#"{"text":"kind"}"#,
            ] {
                assert_eq!(run(&["append", l, bad]).status.code(), Some(2), "{bad}");
            }
            assert!(!log.exists());
            assert_eq!(run(&["wait", l, "abc"]).status.code(), Some(1), "no log yet");
            run(&["append", l, r#"{"kind":"brief"}"#]);
            assert_eq!(run(&["wait", l, "abc"]).status.code(), Some(2), "a limit that is not a number");
        }

        #[test]
        fn a_threshold_line_that_quotes_an_agent_event_is_still_unread() {
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("r.jsonl");
            let l = log.to_str().unwrap();
            run(&["append", l, r#"{"kind":"brief","text":"what \"from\":\"agent\" means"}"#]);
            run(&["read", l]);
            append_line(&log, r#"{"seq":2,"at_ms":1,"from":"threshold","kind":"diagnostic","detail":[{"from":"agent"}]}"#);
            assert_eq!(run(&["append", l, r#"{"kind":"note","text":"from"}"#]).status.code(), Some(3));
            assert!(String::from_utf8(run(&["read", l]).stdout).unwrap().starts_with("2: "));
            assert!(run(&["append", l, r#"{"kind":"note","text":"from"}"#]).status.success(), "the word from in a value is fine");
        }

        #[test]
        fn append_never_writes_onto_the_end_of_an_unfinished_line() {
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("r.jsonl");
            let l = log.to_str().unwrap();
            run(&["append", l, r#"{"kind":"brief"}"#]);
            {
                use std::io::Write;
                let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
                write!(f, r#"{{"seq":2,"from":"human","kind":"note","text":"half"#).unwrap();
            }
            assert_eq!(run(&["append", l, r#"{"kind":"note","text":"x"}"#]).status.code(), Some(4));
            assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(), 2);
        }
    }

    /// scripts/install-skill.sh, which the install scripts and the commit
    /// hook run, against a scratch destination.
    #[cfg(unix)]
    #[test]
    fn the_install_script_installs_reports_and_leaves_edits_and_links_alone() {
        use std::process::Command;
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/install-skill.sh");
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("threshold-review");
        let run = |arg: &str| {
            let mut c = Command::new("bash");
            c.arg(script).env("THRESHOLD_SKILL_DEST", &dest);
            if !arg.is_empty() {
                c.arg(arg);
            }
            let out = c.output().unwrap();
            (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned())
        };
        assert_eq!(run("--check").0, Some(1));
        assert!(run("--check").1.contains("not installed"));
        assert_eq!(run("--if-unedited").0, Some(0));
        assert!(!dest.exists(), "never installs what nobody asked for");
        assert_eq!(run("").0, Some(0));
        assert_eq!(run("--check"), (Some(0), "skill        current\n".into()));

        std::fs::write(dest.join("SKILL.md"), "edited by hand").unwrap();
        assert!(run("--check").1.contains("matches no version this checkout knows"));
        assert_eq!(run("--if-unedited").0, Some(0));
        assert_eq!(run("").0, Some(1), "an edited copy is left alone");
        assert_eq!(std::fs::read_to_string(dest.join("SKILL.md")).unwrap(), "edited by hand");
        assert_eq!(run("--force").0, Some(0));
        assert_eq!(run("--check").0, Some(0));

        std::fs::remove_dir_all(&dest).unwrap();
        std::os::unix::fs::symlink(tmp.path(), &dest).unwrap();
        assert!(run("--check").1.contains("linked to"));
        assert_eq!(run("--force").0, Some(0));
        assert!(dest.symlink_metadata().unwrap().file_type().is_symlink(), "a link is never replaced");

        // A copy this script installed from a commit that is gone (amended,
        // squashed) is still known to be unedited, by the record it wrote.
        std::fs::remove_file(&dest).unwrap();
        assert_eq!(run("").0, Some(0));
        std::fs::write(dest.join("SKILL.md"), "from an amended commit").unwrap();
        let blob = String::from_utf8(Command::new("git").args(["hash-object"]).arg(dest.join("SKILL.md")).output().unwrap().stdout).unwrap();
        let marker = std::fs::read_to_string(dest.join(".threshold-installed")).unwrap();
        let marker: String = marker.lines().map(|l| if l.starts_with("SKILL.md ") { format!("SKILL.md {}", blob.trim()) } else { l.to_string() }).collect::<Vec<_>>().join("\n");
        std::fs::write(dest.join(".threshold-installed"), marker + "\n").unwrap();
        assert!(run("--check").1.contains("an older version"));
        std::fs::remove_dir_all(&dest).unwrap();
        std::os::unix::fs::symlink(tmp.path(), &dest).unwrap();

        // An edited script on its own is still an edit, not an empty folder.
        std::fs::remove_file(&dest).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("threshold-log"), "edited").unwrap();
        assert_eq!(run("").0, Some(1));
        assert_eq!(std::fs::read_to_string(dest.join("threshold-log")).unwrap(), "edited");
    }
}
