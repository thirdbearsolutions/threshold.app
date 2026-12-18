//! A review that spans several repositories: pinning each, joining their
//! diffs under the repos' names, and finding which repo a file is in.
//! See `threshold_core::repos` for the shape of it.

use std::path::Path;

use serde::Serialize;
use threshold_core::{Author, Body, Pin, RepoPart, RepoPin};

use crate::{diff_at, resolve_pin, DiffPayload};

/// One repo's part of the diff on screen.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct RepoView {
    pub name: String,
    pub repo: String,
    pub revision: String,
    /// `None` until the review is pinned: then every repo is.
    pub pin: Option<Pin>,
    /// SHA-256 of this repo's diff: what the verdict's `digests` carries.
    pub digest: String,
}

/// The repos a review spans, or an empty list for a review of one repo.
pub(crate) fn parts_of(log: &Path) -> Vec<RepoPart> {
    threshold_core::current_repos(&threshold_core::read_session(log))
}

/// The pins in force for `revision`, when they name exactly these repos.
/// A re-send that names other repos retires them like any revision does.
pub(crate) fn pins_of(log: &Path, parts: &[RepoPart], revision: Option<&str>) -> Option<Vec<RepoPin>> {
    let (pins, _) = threshold_core::repo_pins_in(&threshold_core::read_session(log), revision)?;
    (pins.iter().map(|p| &p.name).eq(parts.iter().map(|p| &p.name)) && pins.iter().all(|p| p.pin().is_valid()))
    .then_some(pins)
}

/// The review's diff: each repo's, pinned when `pins` is given, its files
/// under the repo's name, in the brief's order.
pub(crate) fn diff(parts: &[RepoPart], pins: Option<&[RepoPin]>, label: Option<&str>) -> Result<DiffPayload, String> {
    // Names the checks refuse aren't rendered either: two repos under one
    // name would show twice, read their files from one, and approve with
    // one digest for both.
    let problems = threshold_core::repos::problems(parts);
    if !problems.is_empty() {
        return Err(format!("this review's repos can't be read: {}", problems.join(" ")));
    }
    let mut files = vec![];
    let mut digests = vec![];
    let mut views = vec![];
    for part in parts {
        let pin = pins.and_then(|ps| ps.iter().find(|p| p.name == part.name)).map(RepoPin::pin);
        let d = diff_at(&part.repo, false, Some(&part.revision), pin.as_ref()).map_err(|e| format!("{}: {e}", part.name))?;
        files.extend(threshold_core::repos::prefix(&part.name, d.files));
        digests.push((part.name.clone(), d.digest.clone()));
        views.push(RepoView { name: part.name.clone(), repo: part.repo.clone(), revision: part.revision.clone(), pin: d.pin, digest: d.digest });
    }
    let summary = threshold_core::summarize(&files);
    Ok(DiffPayload {
        files,
        summary,
        source: label.map(str::to_string),
        pin: None,
        digest: threshold_core::repos::combined_digest(&digests),
        repos: views,
    })
}

/// The review's diff as it stands: pinned if it is.
pub(crate) fn current(log: &Path, parts: &[RepoPart], revision: Option<&str>) -> Result<DiffPayload, String> {
    let pins = pins_of(log, parts, revision);
    diff(parts, pins.as_deref(), revision)
}

/// Which repo `file` is in, with what to read it from there: the repo,
/// its revision, its pin, and the path inside it.
pub(crate) fn route(log: &Path, revision: Option<&str>, file: &str) -> Option<(String, String, Option<Pin>, String)> {
    let parts = parts_of(log);
    let (part, inner) = threshold_core::repos::split(&parts, file)?;
    let pin = pins_of(log, &parts, revision).and_then(|ps| ps.into_iter().find(|p| p.name == part.name)).map(|p| p.pin());
    Some((part.repo.clone(), part.revision.clone(), pin, inner.to_string()))
}

/// Pin every repo of the review, once, or say in the log why not.
///
/// All or nothing: a review half pinned would show some repos fixed and
/// others moving under one heading.
pub(crate) fn ensure_pinned(log: &Path, parts: &[RepoPart], revision: Option<String>) -> Option<Vec<RepoPin>> {
    if let Some(pins) = pins_of(log, parts, revision.as_deref()) {
        return Some(pins);
    }
    let mut pins = vec![];
    let mut unpinned = vec![];
    for part in parts {
        match resolve_pin(&part.repo, &part.revision) {
            Ok(Some(pin)) => pins.push((part, pin)),
            Ok(None) => unpinned.push(format!(
                "`{}`: `{}` names one commit, which git compares against the working tree rather than against another commit.",
                part.name, part.revision
            )),
            Err(e) => {
                let _ = threshold_core::diagnose(
                    log,
                    revision.clone(),
                    "pin_failed",
                    format!("git could not resolve `{}` in `{}` to a pair of commits, so this review cannot be pinned: {e}", part.revision, part.name),
                    vec![],
                );
                return None;
            }
        }
    }
    if !unpinned.is_empty() {
        let _ = threshold_core::diagnose(
            log,
            revision,
            "review_unpinned",
            "This review is not pinned to a pair of commits in every repo, so its diff includes a working tree and can change while it is being read. Commit the work and give each repo a two-commit range such as `main...HEAD`.".into(),
            unpinned,
        );
        return None;
    }
    let mut out = vec![];
    for (part, pin) in pins {
        let d = diff_at(&part.repo, false, Some(&part.revision), Some(&pin)).ok()?;
        out.push(RepoPin { name: part.name.clone(), base: pin.base, head: pin.head, digest: d.digest });
    }
    let combined = threshold_core::repos::combined_digest(&out.iter().map(|p| (p.name.clone(), p.digest.clone())).collect::<Vec<_>>());
    let _ = threshold_core::append_event(
        log,
        Author::Threshold,
        revision,
        Body::Pinned { base: String::new(), head: String::new(), digest: combined, repos: out.clone() },
    );
    Some(out)
}

/// Check what can be checked about the repos before any diff: names, and
/// that each is a git repository. Reports into the log and says whether
/// the review can go on.
pub(crate) fn check_parts(log: &Path, parts: &[RepoPart], revision: Option<String>) -> bool {
    let problems = threshold_core::repos::problems(parts);
    if !problems.is_empty() {
        let _ = threshold_core::diagnose(
            log,
            revision,
            "repos_invalid",
            "This review's `repos` can't be read, so its diff cannot be loaded. Fix each problem below and send the brief again.".into(),
            problems,
        );
        return false;
    }
    let missing: Vec<String> = parts
        .iter()
        .filter(|p| !Path::new(&p.repo).join(".git").exists())
        .map(|p| format!("`{}`: `{}`", p.name, p.repo))
        .collect();
    if !missing.is_empty() {
        let _ = threshold_core::diagnose(
            log,
            revision,
            "repo_not_a_git_repo",
            "Some of this review's repos are not git repositories, so the diff cannot be loaded.".into(),
            missing,
        );
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command;

    use threshold_core::{Body, Verdict};

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// A repo whose `work` branch changes `a.txt` from `main`.
    fn repo(root: &Path, name: &str, line: &str) -> std::path::PathBuf {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        for args in [&["init", "-q", "-b", "main"][..], &["config", "user.email", "t@example.com"], &["config", "user.name", "Test"]] {
            git(&dir, args);
        }
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", "first"]);
        git(&dir, &["checkout", "-q", "-b", "work"]);
        std::fs::write(dir.join("a.txt"), format!("one\n{line}\n")).unwrap();
        git(&dir, &["commit", "-qam", "change"]);
        dir
    }

    fn sha(text: &str) -> String {
        threshold_core::digest(text)
    }

    fn line(log: &Path, json: &str) {
        use std::io::Write;
        let n = threshold_core::last_seq(log) + 1;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(log).unwrap();
        writeln!(f, "{{\"seq\":{n},\"at_ms\":1,\"from\":\"agent\",\"revision\":\"main...work\",{json}}}").unwrap();
    }

    #[test]
    fn a_review_across_two_repos_is_pinned_audited_noted_and_approved_per_repo() {
        let tmp = tempfile::tempdir().unwrap();
        let api = repo(tmp.path(), "api", "from the api");
        let web = repo(tmp.path(), "web", "from the web");
        let log = tmp.path().join("r.jsonl");
        line(&log, &format!(
            r#""kind":"brief","title":"t","summary":"s","repos":[{{"name":"api","repo":"{}","revision":"main...work"}},{{"name":"web","repo":"{}","revision":"main...work"}}]"#,
            api.display(), web.display()
        ));
        // One chapter takes a hunk from each repo, named both ways.
        line(&log, r#""kind":"bundle","chapters":[{"title":"Both sides","hunks":[{"repo":"api","file":"a.txt","header":"@@ -1 +1,2 @@"},{"file":"web/a.txt","header":"@@ -1 +1,2 @@"}]}]"#);
        let rev = Some("main...work".to_string());
        crate::run_checks(&log, rev.clone());

        let events = threshold_core::read_session(&log);
        let codes: Vec<_> = events.iter().filter_map(|e| match &e.body { Body::Diagnostic { code, .. } => Some(code.clone()), _ => None }).collect();
        assert!(codes.is_empty(), "the bundle covers both repos: {codes:?}");
        let (pins, _) = threshold_core::repo_pins_in(&events, rev.as_deref()).expect("both repos pinned");
        assert_eq!(pins.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["api", "web"]);
        assert!(threshold_core::current_pin(&log, rev.as_deref()).is_none(), "no one-repo pin stands for it");

        let api_digest = sha(&git(&api, &["diff", "main...work"]));
        let web_digest = sha(&git(&web, &["diff", "main...work"]));
        let before = crate::review_diff(&log, rev.as_deref()).unwrap().unwrap();
        let paths: Vec<_> = before.files.iter().map(|f| f.display_path().to_string()).collect();
        assert_eq!(paths, ["api/a.txt", "web/a.txt"]);
        assert_eq!(before.repos.iter().map(|r| r.digest.clone()).collect::<Vec<_>>(), [api_digest.clone(), web_digest.clone()], "each digest is that repo's own `git diff`");

        // The branch moves on in one repo; the review does not.
        std::fs::write(api.join("a.txt"), "one\nmoved on\n").unwrap();
        git(&api, &["commit", "-qam", "later"]);
        let after = crate::review_diff(&log, rev.as_deref()).unwrap().unwrap();
        assert_eq!(after.digest, before.digest, "pinned in every repo");

        // A file's text comes from its own repo's pinned head.
        let (repo, spec, pin, inner) = super::route(&log, rev.as_deref(), "api/a.txt").unwrap();
        assert_eq!(crate::file_text_at(&repo, false, Some(&spec), pin.as_ref(), &inner).unwrap(), ["one", "from the api"]);

        // The reviewer's line note names its repo in the log.
        let note = crate::NoteArgs { text: "why?".into(), file: Some("web/a.txt".into()), line: Some(2), line_content: Some("from the web".into()), chapter: None, in_reply_to: None, attachments: vec![], on: None, ask: None };
        let events = crate::append_note(&log, rev.clone(), note).unwrap();
        let raw = std::fs::read_to_string(&log).unwrap();
        let written: serde_json::Value = serde_json::from_str(raw.lines().last().unwrap()).unwrap();
        assert_eq!((written["repo"].as_str(), written["file"].as_str()), (Some("web"), Some("a.txt")));
        assert!(matches!(&events.last().unwrap().body, Body::Note { file: Some(f), .. } if f == "web/a.txt"), "read back as the review names it");
        let anchors = crate::rendered_at(&log, rev.as_deref()).map(|(r, ev, p, d)| crate::anchors_for(&r, &ev, p.as_ref(), &d)).unwrap();
        assert_eq!((anchors[0].file.as_str(), anchors[0].line), ("web/a.txt", 2), "{anchors:?}");

        // One verdict, a digest per repo; only for the diff that is pinned.
        let decisions = tmp.path().join("decisions.json");
        let summary = threshold_core::summarize(&[]);
        assert!(crate::record_verdict(&decisions, Some(&log), rev.clone(), summary.clone(), Verdict::Approved, None, None, Some("stale".into())).is_err());
        let kept = crate::record_verdict(&decisions, Some(&log), rev.clone(), summary, Verdict::Approved, None, None, Some(before.digest.clone())).unwrap();
        let v = threshold_core::session_verdict(&log).unwrap();
        let Body::Verdict { digest, digests, .. } = v.body else { panic!() };
        assert_eq!(digest, None, "a review across repos has no single digest");
        assert_eq!((digests["api"].as_str(), digests["web"].as_str()), (api_digest.as_str(), web_digest.as_str()));
        assert_eq!(kept[0].digests, digests, "History keeps them too");
    }

    #[test]
    fn repos_that_cannot_be_read_are_reported_and_nothing_is_pinned() {
        let tmp = tempfile::tempdir().unwrap();
        let api = repo(tmp.path(), "api", "x");
        let log = tmp.path().join("r.jsonl");
        line(&log, &format!(r#""kind":"brief","title":"t","summary":"s","repos":[{{"name":"api","repo":"{0}","revision":"main...work"}},{{"name":"api","repo":"{0}","revision":"main...work"}}]"#, api.display()));
        crate::run_checks(&log, Some("main...work".into()));
        let events = threshold_core::read_session(&log);
        assert!(events.iter().any(|e| matches!(&e.body, Body::Diagnostic { code, detail, .. } if code == "repos_invalid" && detail[0].contains("Two repos"))));
        assert!(threshold_core::repo_pins_in(&events, Some("main...work")).is_none());
        assert!(crate::review_diff(&log, Some("main...work")).unwrap().is_err(), "two repos under one name aren't rendered as one");
        let decisions = tmp.path().join("decisions.json");
        let summary = threshold_core::summarize(&[]);
        assert!(crate::record_verdict(&decisions, Some(&log), Some("main...work".into()), summary.clone(), Verdict::Approved, None, None, Some("x".into())).is_err(), "nor approved");
        crate::record_verdict(&decisions, Some(&log), Some("main...work".into()), summary, Verdict::Rejected, Some("wrong repos".into()), None, Some("x".into())).unwrap();
        assert!(matches!(threshold_core::session_verdict(&log).unwrap().body, Body::Verdict { verdict: Verdict::Rejected, digest: None, ref digests, .. } if digests.is_empty()), "a rejection still stands");

        // One repo whose revision is a single commit: none of them is pinned.
        let log = tmp.path().join("s.jsonl");
        let web = repo(tmp.path(), "web", "y");
        line(&log, &format!(r#""kind":"brief","title":"t","summary":"s","repos":[{{"name":"api","repo":"{}","revision":"main...work"}},{{"name":"web","repo":"{}","revision":"HEAD"}}]"#, api.display(), web.display()));
        crate::run_checks(&log, Some("main...work".into()));
        let events = threshold_core::read_session(&log);
        assert!(events.iter().any(|e| matches!(&e.body, Body::Diagnostic { code, detail, .. } if code == "review_unpinned" && detail[0].starts_with("`web`"))));
        assert!(threshold_core::repo_pins_in(&events, Some("main...work")).is_none(), "all or nothing");
        assert_eq!(crate::review_diff(&log, Some("main...work")).unwrap().unwrap().repos.len(), 2, "it still opens");

        // A repo with nothing at its revision is called out, and a stray
        // `repo` beside `repos` is not taken for the review's repo.
        let log = tmp.path().join("t.jsonl");
        line(&log, &format!(r#""kind":"brief","title":"t","summary":"s","repo":"{0}","repos":[{{"name":"api","repo":"{0}","revision":"main...work"}},{{"name":"web","repo":"{1}","revision":"main...main"}}]"#, api.display(), web.display()));
        crate::run_checks(&log, Some("main...work".into()));
        let events = threshold_core::read_session(&log);
        assert!(events.iter().any(|e| matches!(&e.body, Body::Diagnostic { code, detail, .. } if code == "repo_diff_empty" && detail.len() == 1 && detail[0].starts_with("`web`"))), "{events:?}");
        assert_eq!(crate::repo_of(&log), None);
    }
}
