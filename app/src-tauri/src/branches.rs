//! Cutting a review's chapters into a stack of branches in its repo.
//!
//! Which change goes in which branch is decided in `threshold_core::cut`.
//! This writes the result with git's plumbing: a scratch index, one commit
//! per chapter, each on the one before. The reviewer's checkout, index and
//! working tree are never touched, and nothing is written to the review's
//! log. Branches are created all together or not at all, never over one
//! that exists, and only once the last branch has been checked to hold
//! exactly the reviewed change.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::Serialize;
use tauri::{AppHandle, Manager};
use threshold_core::{CutPlan, CutSide, DiffFile, Pin};

use crate::{git_command, git_error, git_spawn_error, rendered_at, session_path_for, SessionState};

/// One branch the cut would make.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct PlannedBranch {
    chapter: usize,
    title: String,
    name: String,
    added: usize,
    removed: usize,
    files: Vec<String>,
}

/// What cutting this review would do, before anything is written.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct CutPreview {
    repo: String,
    base: String,
    branches: Vec<PlannedBranch>,
    /// What can't be cut cleanly, one sentence each.
    problems: Vec<String>,
    /// Branch names of this cut that already exist. While any does,
    /// nothing is created.
    existing: Vec<String>,
    /// What was previewed: the pin and the chapters. Making the branches
    /// is refused if either has moved since.
    token: String,
}

/// A branch the cut made.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct CutBranch {
    chapter: usize,
    title: String,
    name: String,
    commit: String,
}

struct Cut {
    token: String,
    /// Notes about single files, by the 1-based chapters they concern.
    notes: Vec<(usize, String)>,
    prefix: String,
    repo: String,
    pin: Pin,
    files: Vec<DiffFile>,
    plan: CutPlan,
    names: Vec<String>,
    title: String,
}

/// The branch prefix for a review: `threshold/<log name>`, so each
/// review's stack is apart from every other's and from the agent's own.
fn prefix(log: &Path) -> String {
    let stem = log.file_stem().and_then(|s| s.to_str()).unwrap_or("review");
    let clean: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '-' }).collect();
    let clean = clean.trim_matches(|c| c == '.' || c == '-').replace("..", ".");
    format!("threshold/{}", if clean.is_empty() { "review" } else { &clean })
}

fn prepare(log: &Path, revision: Option<&str>) -> Result<Cut, String> {
    let (repo, events, pin, files) = rendered_at(log, revision).ok_or("this review has no repo, or its diff can't be read")?;
    let pin = pin.filter(|p| p.is_valid()).ok_or(
        "only a review pinned to two commits can be cut: this one compares against the working tree, which has no commit to build on",
    )?;
    let chapters = threshold_core::current_bundle(log, revision).ok_or("this review has no chapters to cut")?;
    let plan = threshold_core::cut_plan(&files, &chapters).map_err(|e| unquote_in(&e))?;
    let token = threshold_core::digest(&format!("{}\n{}\n{}", pin.base, pin.head, serde_json::to_string(&chapters).unwrap_or_default()));

    // The cut works on the files' own lines. A diff shown through a
    // converter (a textconv in .gitattributes, diff.external) numbers
    // something else, and cutting by it would put changes in the wrong
    // branches.
    let shown = git_in(&repo, None, &["diff", &pin.base, &pin.head], None)?;
    let raw = git_in(&repo, None, &["diff", "--no-ext-diff", "--no-textconv", &pin.base, &pin.head], None)?;
    if shown != raw {
        return Err("This repo shows some files through a converter (a textconv in .gitattributes, or diff.external), so the diff you read isn't the files' own lines and can't be cut by them.".into());
    }
    for f in &files {
        let (a, b) = sides(f);
        if let Some(p) = a.iter().chain(b.iter()).find(|p| p.contains('\u{FFFD}')) {
            return Err(format!("{p} has a name that isn't UTF-8 text, which the cut can't write back; rename it, or cut by hand."));
        }
    }
    let pre = prefix(log);
    let n = plan.steps.len();
    let names: Vec<String> = plan.steps.iter().enumerate().map(|(i, s)| threshold_core::branch_name(&pre, i + 1, n, &s.title)).collect();
    for name in &names {
        let ok = git_command().args(["check-ref-format", "--branch", name]).output().map_err(git_spawn_error)?;
        if !ok.status.success() {
            return Err(format!("git won't take {name} as a branch name"));
        }
    }
    let title = events
        .iter()
        .rev()
        .find_map(|e| match &e.body {
            threshold_core::Body::Brief { title, .. } => Some(title.clone()),
            _ => None,
        })
        .unwrap_or_default();
    // git needs a name to put on the commits; better to say so before
    // the reviewer clicks than after.
    for who in ["GIT_AUTHOR_IDENT", "GIT_COMMITTER_IDENT"] {
        if git_in(&repo, None, &["var", who], None).is_err() {
            return Err("git doesn't know your name and email in this repo, so it can't make the commits. Set them with git config --global user.name \"Your Name\" and git config --global user.email you@example.com, then try again.".into());
        }
    }
    // A mode change (the exec bit) on a file whose lines are split goes in
    // with the first chapter to take any of it: say so.
    let mut notes = Vec::new();
    let mut paths: Vec<String> = Vec::new();
    for f in &files {
        let (a, b) = sides(f);
        paths.extend(a);
        paths.extend(b);
    }
    let (base_e, head_e) = (entries(&repo, &pin.base, &paths)?, entries(&repo, &pin.head, &paths)?);
    for (i, f) in files.iter().enumerate() {
        let (Some(a), Some(b)) = sides(f) else { continue };
        let (Some((ma, _)), Some((mb, _))) = (base_e.get(&a), head_e.get(&b)) else { continue };
        if ma == mb || f.hunks.is_empty() {
            continue;
        }
        let first = (0..n).find(|&s| plan.side(i, s) != threshold_core::CutSide::Base);
        if let Some(s) = first.filter(|&s| plan.side(i, s) == threshold_core::CutSide::Partial) {
            notes.push((s + 1, format!("{b}'s mode change ({ma} to {mb}) goes in with chapter {}, the first to take part of it.", s + 1)));
        }
    }
    Ok(Cut { token, notes, prefix: pre, repo, pin, files, plan, names, title })
}

fn git_in(repo: &str, index: Option<&Path>, args: &[&str], input: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let mut cmd = git_command();
    cmd.arg("-C").arg(repo).args(args);
    cmd.env("GIT_LITERAL_PATHSPECS", "1");
    if let Some(i) = index {
        cmd.env("GIT_INDEX_FILE", i);
    }
    cmd.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(git_spawn_error)?;
    if let Some(bytes) = input {
        // Written from a thread, so a large input can't deadlock against
        // git filling its stdout pipe.
        let mut stdin = child.stdin.take().expect("piped");
        let bytes = bytes.to_vec();
        std::thread::spawn(move || {
            let _ = stdin.write_all(&bytes);
        });
    }
    let out = child.wait_with_output().map_err(git_spawn_error)?;
    if !out.status.success() {
        return Err(git_error(&out.stderr));
    }
    Ok(out.stdout)
}

fn oid_of(out: Vec<u8>) -> Result<String, String> {
    let s = String::from_utf8_lossy(&out).trim().to_string();
    if threshold_core::is_object_id(&s) { Ok(s) } else { Err(format!("git gave {s:?} where an object id was expected")) }
}

/// The tree entries (mode, object id) of `paths` in commit `commit`.
fn entries(repo: &str, commit: &str, paths: &[String]) -> Result<HashMap<String, (String, String)>, String> {
    let mut out = HashMap::new();
    for chunk in paths.chunks(500) {
        let mut args: Vec<&str> = vec!["ls-tree", "-z", "--full-tree", commit, "--"];
        args.extend(chunk.iter().map(String::as_str));
        let text = git_in(repo, None, &args, None)?;
        for rec in text.split(|b| *b == 0).filter(|r| !r.is_empty()) {
            let rec = String::from_utf8_lossy(rec);
            let Some((meta, path)) = rec.split_once('\t') else { continue };
            let mut it = meta.split(' ');
            let (Some(mode), Some(_kind), Some(oid)) = (it.next(), it.next(), it.next()) else { continue };
            out.insert(path.to_string(), (mode.to_string(), oid.to_string()));
        }
    }
    Ok(out)
}

/// A path as git wrote it in the diff, unquoted: git puts a path with
/// unusual bytes (an accented letter, a tab) in double quotes with C
/// escapes, octal for each byte past ASCII.
pub(crate) fn unquote(p: &str) -> String {
    let Some(inner) = p.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else { return p.to_string() };
    let b = inner.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' || i + 1 >= b.len() {
            out.push(b[i]);
            i += 1;
            continue;
        }
        let c = b[i + 1];
        i += 2;
        out.push(match c {
            b'n' => b'\n',
            b't' => b'\t',
            b'r' => b'\r',
            b'a' => 7,
            b'b' => 8,
            b'f' => 12,
            b'v' => 11,
            b'0'..=b'7' => {
                let mut v = (c - b'0') as u32;
                for _ in 0..2 {
                    if i < b.len() && (b'0'..=b'7').contains(&b[i]) {
                        v = v * 8 + (b[i] - b'0') as u32;
                        i += 1;
                    }
                }
                v as u8
            }
            other => other,
        });
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The paths a file has on each side: where it is in the base, and in the
/// head. `None` where it doesn't exist.
fn sides(f: &DiffFile) -> (Option<String>, Option<String>) {
    let (a, b) = quoted_sides(f);
    (a.map(|p| unquote(&p)), b.map(|p| unquote(&p)))
}

fn quoted_sides(f: &DiffFile) -> (Option<String>, Option<String>) {
    use threshold_core::FileStatus::*;
    match f.status {
        Added => (None, f.new_path.clone()),
        Deleted => (f.old_path.clone(), None),
        Modified => (f.new_path.clone().or(f.old_path.clone()), f.new_path.clone().or(f.old_path.clone())),
        Renamed => (f.old_path.clone(), f.new_path.clone()),
    }
}

const ZERO: &str = "0000000000000000000000000000000000000000";

/// Make the commits, check the last against the reviewed head, then
/// create every branch in one transaction. Returns what was made.
fn cut(log: &Path, revision: Option<&str>, token: Option<&str>) -> Result<Vec<CutBranch>, String> {
    let c = prepare(log, revision)?;
    if token.is_some_and(|t| t != c.token) {
        return Err("The chapters or the change have moved since this list was shown, so nothing was made. Look again before making branches.".into());
    }
    let repo = c.repo.as_str();
    let existing = existing(repo, &c.prefix, &c.names)?;
    if !existing.is_empty() {
        return Err(format!(
            "This review has been cut before. Delete what's there to cut it again: git -C {} branch -D {}",
            shell_word(repo),
            existing.iter().map(|e| shell_word(e)).collect::<Vec<_>>().join(" ")
        ));
    }

    let mut paths: Vec<String> = Vec::new();
    for f in &c.files {
        let (a, b) = sides(f);
        paths.extend(a);
        paths.extend(b);
    }
    let base_entries = entries(repo, &c.pin.base, &paths)?;
    let head_entries = entries(repo, &c.pin.head, &paths)?;
    let blob = |oid: &str| git_in(repo, None, &["cat-file", "blob", oid], None);

    let index = ScratchIndex::new()?;
    git_in(repo, Some(&index.0), &["read-tree", &c.pin.base], None)?;

    let mut parent = c.pin.base.clone();
    let mut made = Vec::new();
    let mut last: Vec<Option<CutSide>> = vec![None; c.files.len()];
    let n = c.plan.steps.len();
    for (step, s) in c.plan.steps.iter().enumerate() {
        // Every path is cleared before any is set, so a file that changes
        // type, two entries for one path, never clears what the other set.
        let mut clear = String::new();
        let mut info = String::new();
        for (i, f) in c.files.iter().enumerate() {
            let side = c.plan.side(i, step);
            if last[i].as_ref() == Some(&side) && side != CutSide::Partial {
                continue;
            }
            let (a, b) = sides(f);
            // Clear both of the file's paths, then set the one it has now.
            for p in a.iter().chain(b.iter()) {
                clear.push_str(&format!("0 {ZERO}\t{p}\0"));
            }
            let at = |entries: &HashMap<String, (String, String)>, p: &Option<String>| p.as_ref().and_then(|p| entries.get(p).map(|e| (p.clone(), e.clone())));
            let set = match side {
                CutSide::Base => at(&base_entries, &a),
                CutSide::Head => at(&head_entries, &b),
                CutSide::Partial => {
                    let old = at(&base_entries, &a);
                    let new = at(&head_entries, &b);
                    let base_bytes = match &old { Some((_, (_, oid))) => blob(oid)?, None => vec![] };
                    let head_bytes = match &new { Some((_, (_, oid))) => blob(oid)?, None => vec![] };
                    let bytes = c.plan.partial(&c.files, i, step, &base_bytes, &head_bytes);
                    let oid = oid_of(git_in(repo, None, &["hash-object", "-w", "--no-filters", "--stdin"], Some(&bytes))?)?;
                    let mode = new.or(old).map(|(_, (m, _))| m).unwrap_or_else(|| "100644".into());
                    Some((unquote(&threshold_core::partial_path(f)), (mode, oid)))
                }
            };
            if let Some((p, (mode, oid))) = set {
                info.push_str(&format!("{mode} {oid}\t{p}\0"));
            }
            last[i] = Some(side);
        }
        if !clear.is_empty() {
            clear.push_str(&info);
            git_in(repo, Some(&index.0), &["update-index", "-z", "--index-info"], Some(clear.as_bytes()))?;
        }
        let tree = oid_of(git_in(repo, Some(&index.0), &["write-tree"], None)?)?;
        let message = message(&c, step, n);
        let commit = oid_of(git_in(repo, None, &["commit-tree", &tree, "-p", &parent, "-F", "-"], Some(message.as_bytes()))?)?;
        made.push(CutBranch { chapter: step + 1, title: s.title.clone(), name: c.names[step].clone(), commit: commit.clone() });
        parent = commit;
    }

    // The whole stack has to come out as the change that was reviewed.
    let tree_of = |commit: &str| oid_of(git_in(repo, None, &["rev-parse", "--verify", &format!("{commit}^{{tree}}")], None)?);
    if tree_of(&parent)? != tree_of(&c.pin.head)? {
        return Err("the last branch didn't come out the same as the reviewed change, so no branch was created. This is a bug in Threshold; please report it with the review".into());
    }

    let mut tx = String::from("start\n");
    for b in &made {
        tx.push_str(&format!("create refs/heads/{} {}\n", b.name, b.commit));
    }
    tx.push_str("commit\n");
    git_in(repo, None, &["update-ref", "--stdin"], Some(tx.as_bytes()))?;
    Ok(made)
}

/// Branches already under this review's prefix, or at the prefix itself
/// (which would stop any branch going under it): an earlier cut, perhaps
/// of chapters since renamed, or a branch of the same names.
fn existing(repo: &str, prefix: &str, names: &[String]) -> Result<Vec<String>, String> {
    let mut found: Vec<String> = git_in(repo, None, &["for-each-ref", "--format=%(refname:strip=2)", &format!("refs/heads/{prefix}/")], None)?
        .split(|b| *b == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| String::from_utf8_lossy(l).into_owned())
        .collect();
    // `threshold` itself, or the prefix, as a branch would stop any branch
    // going under it.
    let parents = [prefix.to_string(), prefix.split('/').next().unwrap_or(prefix).to_string()];
    for name in names.iter().chain(parents.iter()) {
        if found.contains(name) {
            continue;
        }
        let ok = git_command()
            .arg("-C")
            .arg(repo)
            .args(["show-ref", "--verify", "--quiet", &format!("refs/heads/{name}")])
            .status()
            .map_err(git_spawn_error)?;
        if ok.success() {
            found.push(name.clone());
        }
    }
    Ok(found)
}

/// The chapter's title and summary, which review it came from, and what
/// can't be cut cleanly about it.
fn message(c: &Cut, step: usize, n: usize) -> String {
    let s = &c.plan.steps[step];
    // One line of title for the subject, whatever the title holds.
    let subject = s.title.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut m = format!("{}\n", if subject.is_empty() { format!("Chapter {}", step + 1) } else { subject });
    if !s.summary.trim().is_empty() {
        m.push_str(&format!("\n{}\n", s.summary.trim()));
    }
    let notes: Vec<String> = c
        .plan
        .problems
        .iter()
        .filter(|p| p.chapters().contains(&(step + 1)))
        .map(|p| format!("- {}", unquote_in(&p.describe())))
        .chain(c.notes.iter().filter(|(s, _)| *s == step + 1).map(|(_, t)| format!("- {t}")))
        .collect();
    if !notes.is_empty() {
        m.push_str(&format!("\nNot cut cleanly:\n{}\n", notes.join("\n")));
    }
    let review = if c.title.trim().is_empty() { String::new() } else { format!(" of the review \"{}\"", c.title.trim()) };
    m.push_str(&format!("\nChapter {} of {n}{review}, cut by Threshold. The stack starts from {}.\n", step + 1, &c.pin.base[..12]));
    m
}

fn preview(log: &Path, revision: Option<&str>) -> Result<CutPreview, String> {
    let c = prepare(log, revision)?;
    let existing = existing(&c.repo, &c.prefix, &c.names)?;
    Ok(CutPreview {
        base: c.pin.base.clone(),
        branches: c
            .plan
            .steps
            .iter()
            .enumerate()
            .map(|(i, s)| PlannedBranch { chapter: i + 1, title: s.title.clone(), name: c.names[i].clone(), added: s.added, removed: s.removed, files: s.files.iter().map(|f| unquote(f)).collect() })
            .collect(),
        problems: c.plan.problems.iter().map(|p| unquote_in(&p.describe())).chain(c.notes.iter().map(|(_, t)| t.clone())).collect(),
        token: c.token.clone(),
        existing,
        repo: c.repo,
    })
}

/// A problem's sentence with any quoted path in it unquoted.
fn unquote_in(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('"') {
        let Some(len) = rest[start + 1..].find('"') else { break };
        out.push_str(&rest[..start]);
        out.push_str(&unquote(&rest[start..start + len + 2]));
        rest = &rest[start + len + 2..];
    }
    out.push_str(rest);
    out
}

/// `s` as one word for a POSIX shell.
fn shell_word(s: &str) -> String {
    if !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-+:@".contains(&b)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// A temporary index file, removed when dropped.
struct ScratchIndex(PathBuf);

impl ScratchIndex {
    fn new() -> Result<Self, String> {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        Ok(ScratchIndex(std::env::temp_dir().join(format!("threshold-cut-{}-{nanos}.index", std::process::id()))))
    }
}

impl Drop for ScratchIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(self.0.with_extension("index.lock"));
    }
}

fn active(app: &AppHandle) -> Result<(PathBuf, Option<String>), String> {
    let log = session_path_for(app).ok_or("no review is open")?;
    let revision = app.state::<SessionState>().revision.lock().unwrap().clone();
    Ok((log, revision))
}

/// What cutting the open review would make, and what can't be cut cleanly.
#[tauri::command]
pub(crate) async fn cut_preview(app: AppHandle) -> Result<CutPreview, String> {
    let (log, revision) = active(&app)?;
    tauri::async_runtime::spawn_blocking(move || preview(&log, revision.as_deref())).await.map_err(|e| e.to_string())?
}

/// Cut the open review's chapters into branches.
#[tauri::command]
pub(crate) async fn cut_branches(app: AppHandle, token: String) -> Result<Vec<CutBranch>, String> {
    let (log, revision) = active(&app)?;
    tauri::async_runtime::spawn_blocking(move || cut(&log, revision.as_deref(), Some(&token))).await.map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use threshold_core::{Author, Body, Chapter, HunkRef};

    fn run(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    const BEFORE: &str = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\nm\nn\no\n";

    /// A repo where `work` changes two far-apart lines of x.txt, adds a
    /// file, deletes one, renames one, and changes a binary.
    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        run(d, &["init", "-q", "-b", "main"]);
        run(d, &["config", "user.email", "t@example.com"]);
        run(d, &["config", "user.name", "Test"]);
        std::fs::write(d.join("x.txt"), BEFORE).unwrap();
        std::fs::write(d.join("gone.txt"), "bye\n").unwrap();
        std::fs::write(d.join("old name.rs"), "fn main() {}\n").unwrap();
        std::fs::write(d.join("logo.bin"), [0u8, 1, 2, 3]).unwrap();
        run(d, &["add", "-A"]);
        run(d, &["commit", "-q", "-m", "first"]);
        run(d, &["checkout", "-q", "-b", "work"]);
        std::fs::write(d.join("x.txt"), BEFORE.replace("b\n", "B\n").replace("n\n", "N\n")).unwrap();
        std::fs::write(d.join("new.txt"), "hello\r\nworld").unwrap();
        std::fs::remove_file(d.join("gone.txt")).unwrap();
        run(d, &["mv", "old name.rs", "new name.rs"]);
        std::fs::write(d.join("logo.bin"), [0u8, 9, 9, 9]).unwrap();
        run(d, &["add", "-A"]);
        run(d, &["commit", "-q", "-m", "the change"]);
        dir
    }

    fn review(inbox: &Path, repo: &Path, chapters: impl Fn(&[DiffFile]) -> Vec<Chapter>) -> PathBuf {
        let p = inbox.join("2026-12-07-093000-stack.jsonl");
        let rev = Some("main...HEAD".to_string());
        let brief = Body::Brief { title: "Stack me".into(), summary: "s".into(), implications: vec![], repo: Some(repo.to_str().unwrap().into()) };
        threshold_core::append_event(&p, Author::Agent, rev.clone(), brief).unwrap();
        let base = run(repo, &["merge-base", "main", "HEAD"]).trim().to_string();
        let head = run(repo, &["rev-parse", "HEAD"]).trim().to_string();
        threshold_core::append_event(&p, Author::Threshold, rev.clone(), Body::Pinned { base, head, digest: String::new() }).unwrap();
        let files = rendered_at(&p, rev.as_deref()).unwrap().3;
        threshold_core::append_event(&p, Author::Agent, rev, Body::Bundle { chapters: chapters(&files) }).unwrap();
        p
    }

    fn refs(files: &[DiffFile], pick: &[&str]) -> Vec<HunkRef> {
        threshold_core::hunk_refs(files).into_iter().filter(|r| pick.iter().any(|p| r.file == *p)).collect()
    }

    #[test]
    fn each_chapter_becomes_a_branch_on_the_one_before_and_the_last_is_the_review() {
        let dir = repo();
        let inbox = tempfile::tempdir().unwrap();
        let log = review(inbox.path(), dir.path(), |files| {
            let x = refs(files, &["x.txt"]);
            vec![
                Chapter { title: "The second line".into(), summary: "Why B.".into(), hunks: vec![x[0].clone(), refs(files, &["new.txt"])[0].clone()] },
                Chapter { title: "The rest".into(), summary: String::new(), hunks: [vec![x[1].clone()], refs(files, &["gone.txt", "logo.bin"])].concat() },
            ]
        });
        let rev = Some("main...HEAD");
        let before = run(dir.path(), &["status", "--porcelain"]);
        let head_before = run(dir.path(), &["rev-parse", "HEAD"]);

        let p = preview(&log, rev).unwrap();
        assert_eq!(p.branches.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["threshold/2026-12-07-093000-stack/01-the-second-line", "threshold/2026-12-07-093000-stack/02-the-rest"]);
        assert_eq!(p.problems, vec!["new name.rs is a rename with no lines for a chapter to name; it goes in with chapter 1.".to_string()]);
        assert!(p.existing.is_empty());

        let made = cut(&log, rev, None).unwrap();
        let d = dir.path();
        let one = &made[0].name;
        assert_eq!(run(d, &["show", &format!("{one}:x.txt")]), BEFORE.replace("b\n", "B\n"));
        assert_eq!(run(d, &["show", &format!("{one}:new.txt")]), "hello\r\nworld");
        assert_eq!(run(d, &["show", &format!("{one}:gone.txt")]), "bye\n");
        assert_eq!(run(d, &["show", &format!("{one}:new name.rs")]), "fn main() {}\n");
        assert_eq!(run(d, &["rev-parse", &format!("{one}^")]).trim(), run(d, &["merge-base", "main", "work"]).trim());
        assert_eq!(run(d, &["rev-parse", &format!("{}^", made[1].name)]).trim(), made[0].commit);
        assert_eq!(run(d, &["rev-parse", &format!("{}^{{tree}}", made[1].name)]), run(d, &["rev-parse", "work^{tree}"]));
        let msg = run(d, &["log", "-1", "--format=%B", one]);
        assert!(msg.starts_with("The second line\n\nWhy B.\n"), "{msg}");
        assert!(msg.contains("Chapter 1 of 2 of the review \"Stack me\", cut by Threshold."), "{msg}");
        assert!(msg.contains("new name.rs is a rename"), "{msg}");

        // The reviewer's checkout is as it was.
        assert_eq!(run(d, &["status", "--porcelain"]), before);
        assert_eq!(run(d, &["rev-parse", "HEAD"]), head_before);

        // Again: nothing is made over what is there.
        let again = cut(&log, rev, None).unwrap_err();
        assert!(again.contains("cut before") && again.contains("branch -D threshold/2026-12-07-093000-stack/01-the-second-line"), "{again}");
        assert_eq!(preview(&log, rev).unwrap().existing.len(), 2);
    }

    #[test]
    fn a_split_hunk_is_cut_where_the_chapters_split_it() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        run(d, &["init", "-q", "-b", "main"]);
        run(d, &["config", "user.email", "t@example.com"]);
        run(d, &["config", "user.name", "Test"]);
        std::fs::write(d.join("s.py"), "import os\n\ndef f():\n    return 1\n").unwrap();
        run(d, &["add", "-A"]);
        run(d, &["commit", "-q", "-m", "first"]);
        run(d, &["checkout", "-q", "-b", "work"]);
        std::fs::write(d.join("s.py"), "import os\nimport re\n\ndef f():\n    return 2\n").unwrap();
        run(d, &["commit", "-qam", "two things"]);
        let inbox = tempfile::tempdir().unwrap();
        let log = review(inbox.path(), d, |files| {
            let h = threshold_core::hunk_refs(files)[0].clone();
            vec![
                Chapter { title: "Return two".into(), summary: String::new(), hunks: vec![HunkRef { lines: Some([5, 5]), ..h.clone() }] },
                Chapter { title: "Import re".into(), summary: String::new(), hunks: vec![HunkRef { lines: Some([2, 2]), ..h }] },
            ]
        });
        let made = cut(&log, Some("main...HEAD"), None).unwrap();
        assert_eq!(run(d, &["show", &format!("{}:s.py", made[0].name)]), "import os\n\ndef f():\n    return 2\n");
        assert_eq!(run(d, &["show", &format!("{}:s.py", made[1].name)]), "import os\nimport re\n\ndef f():\n    return 2\n");
    }

    #[test]
    fn an_unpinned_or_incomplete_review_is_refused_and_nothing_is_made() {
        let dir = repo();
        let inbox = tempfile::tempdir().unwrap();
        let log = review(inbox.path(), dir.path(), |files| vec![Chapter { title: "Half".into(), summary: String::new(), hunks: refs(files, &["x.txt"]) }]);
        let e = cut(&log, Some("main...HEAD"), None).unwrap_err();
        assert!(e.contains("in no chapter"), "{e}");
        assert_eq!(run(dir.path(), &["branch", "--list", "threshold/*"]), "");

        let loose = inbox.path().join("loose.jsonl");
        let brief = Body::Brief { title: "t".into(), summary: "s".into(), implications: vec![], repo: Some(dir.path().to_str().unwrap().into()) };
        threshold_core::append_event(&loose, Author::Agent, Some("HEAD~1".into()), brief).unwrap();
        let e = preview(&loose, Some("HEAD~1")).unwrap_err();
        assert!(e.contains("pinned"), "{e}");
    }

    #[test]
    fn the_prefix_is_a_plain_ref_component() {
        assert_eq!(prefix(Path::new("/x/2026-12-07-093000-shop.jsonl")), "threshold/2026-12-07-093000-shop");
        assert_eq!(prefix(Path::new("/x/a b..c~.jsonl")), "threshold/a-b.c");
    }

    #[test]
    fn a_quoted_path_a_type_change_and_a_recut_under_new_titles() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        run(d, &["init", "-q", "-b", "main"]);
        run(d, &["config", "user.email", "t@example.com"]);
        run(d, &["config", "user.name", "Test"]);
        run(d, &["config", "core.quotepath", "true"]);
        std::fs::write(d.join("é.txt"), "a\n").unwrap();
        std::fs::write(d.join("t"), "hello\n").unwrap();
        std::fs::write(d.join("bïn.bin"), [0u8, 1]).unwrap();
        std::fs::write(d.join("rün.sh"), "r\n").unwrap();
        run(d, &["add", "-A"]);
        run(d, &["commit", "-q", "-m", "first"]);
        run(d, &["checkout", "-q", "-b", "work"]);
        std::fs::write(d.join("é.txt"), "a\nb\n").unwrap();
        std::fs::remove_file(d.join("t")).unwrap();
        std::os::unix::fs::symlink("é.txt", d.join("t")).unwrap();
        // A binary and a mode-only change: no ---/+++ lines to name them.
        std::fs::write(d.join("bïn.bin"), [0u8, 2]).unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(d.join("rün.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        run(d, &["add", "-A"]);
        run(d, &["commit", "-q", "-m", "change"]);
        let inbox = tempfile::tempdir().unwrap();
        let titles = std::cell::Cell::new(("Accent", "Link"));
        let make = |files: &[DiffFile]| {
            let all = threshold_core::hunk_refs(files);
            let (one, two) = titles.get();
            // The link's addition in chapter 1, its deletion in chapter 2.
            let t: Vec<HunkRef> = all.iter().filter(|r| r.file == "t").cloned().collect();
            let e: Vec<HunkRef> = all.iter().filter(|r| r.file != "t").cloned().collect();
            let (add, del): (Vec<HunkRef>, Vec<HunkRef>) = t.into_iter().partition(|r| r.header.starts_with("@@ -0,0"));
            vec![
                Chapter { title: one.into(), summary: String::new(), hunks: [e, add].concat() },
                Chapter { title: two.into(), summary: String::new(), hunks: del },
            ]
        };
        let log = review(inbox.path(), d, make);
        let p = preview(&log, Some("main...HEAD")).unwrap();
        assert!(p.branches[0].files.contains(&"é.txt".to_string()), "{:?}", p.branches[0].files);
        assert!(p.problems.iter().any(|x| x.contains("t changes type")), "{:?}", p.problems);
        let made = cut(&log, Some("main...HEAD"), None).unwrap();
        assert_eq!(run(d, &["show", &format!("{}:é.txt", made[0].name)]), "a\nb\n");
        assert_eq!(run(d, &["ls-tree", &made[0].name, "--", "t"]).split_whitespace().next(), Some("120000"));
        assert!(p.problems.iter().any(|x| x == "rün.sh is a mode change with no lines for a chapter to name; it goes in with chapter 1."), "{:?}", p.problems);
        assert_eq!(run(d, &["rev-parse", &format!("{}:bïn.bin", made[0].name)]), run(d, &["rev-parse", "work:bïn.bin"]));

        // The chapters are renamed and the review cut again: the earlier
        // stack is in the way, and said to be.
        titles.set(("Accents first", "Links later"));
        let rev = Some("main...HEAD".to_string());
        let files = rendered_at(&log, rev.as_deref()).unwrap().3;
        threshold_core::append_event(&log, Author::Agent, rev.clone(), Body::Bundle { chapters: make(&files) }).unwrap();
        let p = preview(&log, rev.as_deref()).unwrap();
        assert_eq!(p.existing.len(), 2, "{:?}", p.existing);
        assert!(cut(&log, rev.as_deref(), None).unwrap_err().contains("cut before"));
    }

    #[test]
    fn a_quoted_path_reads_as_its_name() {
        assert_eq!(unquote("\"\\303\\251.txt\""), "é.txt");
        assert_eq!(unquote("\"b/\\303\\251.txt\""), "b/é.txt", "a folder named b stays");
        assert_eq!(unquote("plain.txt"), "plain.txt");
        assert_eq!(unquote("\"a\\tb\""), "a\tb");
        assert_eq!(shell_word("threshold/x/01-a"), "threshold/x/01-a");
        assert_eq!(shell_word("/my repo"), "'/my repo'");
    }

    #[test]
    fn a_file_that_becomes_a_folder_a_folder_named_b_a_converter_and_a_stale_preview() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        run(d, &["init", "-q", "-b", "main"]);
        run(d, &["config", "user.email", "t@example.com"]);
        run(d, &["config", "user.name", "Test"]);
        std::fs::write(d.join("foo"), "file\n").unwrap();
        std::fs::create_dir(d.join("b")).unwrap();
        std::fs::write(d.join("b/x.txt"), "x\n").unwrap();
        std::fs::write(d.join("keep.txt"), "1\n").unwrap();
        run(d, &["add", "-A"]);
        run(d, &["commit", "-q", "-m", "first"]);
        run(d, &["checkout", "-q", "-b", "work"]);
        std::fs::remove_file(d.join("foo")).unwrap();
        std::fs::create_dir(d.join("foo")).unwrap();
        std::fs::write(d.join("foo/bar"), "inside\n").unwrap();
        std::fs::remove_file(d.join("b/x.txt")).unwrap();
        std::fs::write(d.join("keep.txt"), "2\n").unwrap();
        run(d, &["add", "-A"]);
        run(d, &["commit", "-q", "-m", "change"]);
        let inbox = tempfile::tempdir().unwrap();
        let log = review(inbox.path(), d, |files| {
            let all = threshold_core::hunk_refs(files);
            let pick = |f: &str| all.iter().filter(|r| r.file == f).cloned().collect::<Vec<_>>();
            vec![
                Chapter { title: "Keep".into(), summary: String::new(), hunks: [pick("keep.txt"), pick("foo/bar")].concat() },
                Chapter { title: "Gone".into(), summary: String::new(), hunks: [pick("foo"), pick("b/x.txt")].concat() },
            ]
        });
        let rev = Some("main...HEAD");
        let p = preview(&log, rev).unwrap();
        assert!(p.problems.iter().any(|x| x.starts_with("foo changes type")), "{:?}", p.problems);
        assert!(p.branches[1].files.contains(&"b/x.txt".to_string()), "{:?}", p.branches[1].files);

        // A preview from before the chapters changed is refused.
        assert!(cut(&log, rev, Some("stale")).unwrap_err().contains("moved since"));
        let made = cut(&log, rev, Some(&p.token)).unwrap();
        assert_eq!(run(d, &["show", &format!("{}:foo/bar", made[0].name)]), "inside\n");
        assert_eq!(run(d, &["show", &format!("{}:b/x.txt", made[0].name)]), "x\n", "deleted only in chapter 2");
        assert!(run(d, &["ls-tree", &made[1].name, "--", "b"]).is_empty());

        // A diff shown through a converter is refused, and a branch named
        // `threshold` is in the way.
        run(d, &["branch", "-D", &made[0].name, &made[1].name]);
        std::fs::write(d.join(".git/info/attributes"), "*.txt diff=fold\n").unwrap();
        run(d, &["config", "diff.fold.textconv", "sed s/^/C/"]);
        assert!(preview(&log, rev).unwrap_err().contains("converter"));
        std::fs::remove_file(d.join(".git/info/attributes")).unwrap();
        run(d, &["branch", "threshold"]);
        assert_eq!(preview(&log, rev).unwrap().existing, vec!["threshold".to_string()]);
    }
}
