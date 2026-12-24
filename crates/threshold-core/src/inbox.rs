//! The review inbox: a directory of session logs that agents push into.
//!
//! The handoff is a file appearing in a directory. No process to launch,
//! no port, no flag, no filename to agree on in advance — an agent writes
//! `~/.threshold/reviews/<anything>.jsonl` and Threshold picks it up.
//!
//! That also removes a whole class of bug rather than mitigating it: when
//! every review is its own file, two concurrent reviews cannot read each
//! other's verdict, which was only ever prevented by convention before.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::session::{self, Body};

/// Where agents push reviews. Under `$HOME` rather than an app-support
/// directory so it is somewhere a person can `ls`, and somewhere an agent
/// can write without knowing anything about macOS bundle layout.
pub const INBOX_SUBPATH: &str = ".threshold/reviews";

pub fn inbox_dir(home: &Path) -> PathBuf {
    home.join(INBOX_SUBPATH)
}

/// One review, as summarised for the list.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ReviewSummary {
    pub path: PathBuf,
    /// From the brief. Falls back to the filename when a log has no brief
    /// yet — an agent may create the file before it has written anything.
    pub title: String,
    pub repo: Option<String>,
    pub revision: Option<String>,
    /// True once a verdict has been written on the current revision. One
    /// from before a `revised` event does not count: see
    /// [`session::current_verdict`].
    pub decided: bool,
    /// Timestamp of the newest event, or 0 for an empty log.
    pub last_at_ms: u64,
    pub events: usize,
    /// Events written by the agent or the human, leaving out Threshold's
    /// own.
    ///
    /// What "this review was updated" should be measured by. Threshold
    /// pins and diagnoses a review in the background, seconds after it
    /// arrives, and those lines are addressed to the agent; counting them
    /// would announce every new review to the reviewer twice.
    pub spoken: usize,
    /// Put away by the reviewer without a verdict. See [`set_archived`].
    pub archived: bool,
    /// The stack this review is a layer of, and which layer, from the
    /// brief it was last sent with. See [`session::Body::Brief`].
    pub stack: Option<String>,
    pub layer: Option<u32>,
    /// The verdict on the current revision, when there is one: what a
    /// stack shows on each of its layers.
    pub verdict: Option<crate::log::Verdict>,
    /// The two commits the current revision is pinned to, once it is.
    /// A stack's layer is built on the one below when its base is that
    /// layer's head.
    pub pin: Option<crate::pin::Pin>,
    /// For a review across several repos, their names, in the brief's
    /// order; `repo` is then `None`. Empty for a review of one repo.
    pub repos: Vec<String>,
    /// For a group's own log: its shape. It has no verdict of its own; it
    /// is `decided` once every part is. See [`crate::group`].
    pub group: Option<crate::group::Group>,
    /// The group this review is a part of.
    pub in_group: Option<PathBuf>,
    /// The group this review was split into, which stands in for it.
    pub split_into: Option<PathBuf>,
    /// Who is listening to it now, or when the last of them stopped;
    /// `None` when no agent's wait has ever said. See [`crate::watchers`].
    pub presence: Option<crate::watchers::Presence>,
}

/// Whether an event is someone saying something in a review. Threshold's
/// own lines are not, and neither is settling a thread or an agent saying
/// it has seen a note: tidying up an archived review, or an agent reading
/// it, must not bring it back with nothing new to read.
fn is_spoken(e: &session::Event) -> bool {
    e.from != session::Author::Threshold && !matches!(e.body, session::Body::Resolved { .. } | session::Body::Ack { .. })
}

/// The file beside the reviews that records which are archived. Not a
/// `.jsonl`, so it is never mistaken for a review.
const ARCHIVE_FILE: &str = "archive.json";

/// Archived reviews, by file name, with how many spoken events each had
/// when it was put away.
type Archive = BTreeMap<String, usize>;

fn load_archive(dir: &Path) -> Archive {
    std::fs::read_to_string(dir.join(ARCHIVE_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Archive a review, or bring it back, without deciding it.
///
/// Recorded beside the reviews rather than in the review's own log. The
/// log is the conversation, and putting a review away is not something
/// said to the agent: an event there would wake a session tailing the file
/// to tell it nothing it can act on, and it is not a verdict, so an agent
/// still waiting on one keeps waiting.
///
/// Archiving remembers how much had been said. When the agent or the
/// reviewer says more — a reply, a revision — the review is back in the
/// inbox without anyone unarchiving it, the way a mail thread returns when
/// someone answers it. Something new in a review is never filed away
/// unseen.
pub fn set_archived(dir: &Path, review: &Path, archived: bool) -> std::io::Result<()> {
    let Some(name) = review.file_name().map(|n| n.to_string_lossy().into_owned()) else {
        return Ok(());
    };
    let mut archive = load_archive(dir);
    if archived {
        let spoken = session::read(review).iter().filter(|e| is_spoken(e)).count();
        archive.insert(name, spoken);
    } else {
        archive.remove(&name);
    }
    std::fs::create_dir_all(dir)?;
    // Written whole to a temporary file and renamed into place, so a crash
    // mid-write cannot leave a half-written archive that unarchives
    // everything.
    let tmp = dir.join(format!("{ARCHIVE_FILE}.tmp"));
    std::fs::write(&tmp, serde_json::to_string_pretty(&archive).unwrap_or_default())?;
    std::fs::rename(tmp, dir.join(ARCHIVE_FILE))
}

/// Delete a review for good: its log, its images and videos, and its line
/// in the archive. The agent's read cursor is left saying `deleted`, which
/// keeps every writer from creating the log again.
///
/// For a review that should never have existed, a test seed or one sent
/// to the wrong repo, where archiving would keep a record nobody wants.
/// Only a `.jsonl` directly in `dir` is touched, after symlinks, so a path
/// from the UI can't reach anything else. The assets folder goes only if
/// it is a real folder; a link there is removed, never followed.
pub fn delete_review(dir: &Path, review: &Path) -> Result<(), String> {
    let (Ok(dir), Some(name)) = (dir.canonicalize(), review.file_name().map(|n| n.to_string_lossy().into_owned())) else {
        return Err("only a review in the inbox can be deleted".into());
    };
    let in_inbox = review.parent().and_then(|p| p.canonicalize().ok()).as_deref() == Some(dir.as_path());
    let is_log = name.ends_with(".jsonl") && !name.starts_with('.');
    if !in_inbox || !is_log {
        return Err("only a review in the inbox can be deleted".into());
    }
    match std::fs::symlink_metadata(review) {
        Err(_) => return Err(format!("{name} is not there any more")),
        Ok(m) if !m.is_file() => return Err(format!("{name} is a link or a folder, not a review file; remove it by hand")),
        Ok(_) => {}
    }
    let review = dir.join(&name);
    // The mark first, so nothing writes the log back into being between
    // its removal and the mark: every writer checks it (see
    // `session::is_deleted`), the agent's threshold-log included.
    std::fs::write(dir.join(format!("{name}.cursor")), format!("{}\n", session::DELETED_MARK)).map_err(|e| format!("marking {name} deleted: {e}"))?;
    std::fs::remove_file(&review).map_err(|e| format!("deleting {name}: {e}"))?;
    // The archive line after the file: a line with no file is harmless, a
    // file that has lost its line would jump back into the inbox.
    let mut archive = load_archive(&dir);
    if archive.remove(&name).is_some() {
        let tmp = dir.join(format!("{ARCHIVE_FILE}.tmp"));
        std::fs::write(&tmp, serde_json::to_string_pretty(&archive).unwrap_or_default())
            .and_then(|_| std::fs::rename(&tmp, dir.join(ARCHIVE_FILE)))
            .map_err(|e| format!("updating the archive: {e}"))?;
    }
    let assets = session::assets_dir(&review);
    match std::fs::symlink_metadata(&assets) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(&assets).map_err(|e| format!("deleting {}: {e}", assets.display()))?,
        Ok(_) => { let _ = std::fs::remove_file(&assets); }
        Err(_) => {}
    }
    // Last, and as far as it goes: a wait still running may be writing
    // there, and stops within two seconds once it sees the review gone.
    let _ = crate::watchers::remove(&review);
    Ok(())
}

fn summarise(path: &Path, archive: &Archive) -> ReviewSummary {
    let events = session::read(path);
    // The brief the review was last sent with: a re-send may retitle it.
    let view = session::current_view(&events);
    let brief = view.iter().find_map(|e| match &e.body {
        Body::Brief { title, repo, .. } => Some((title.clone(), repo.clone())),
        _ => None,
    });
    // Stack and layer together or not at all, and only a name with
    // something in it: a layer with no stack has nothing to be read with.
    let (stack, layer) = view
        .iter()
        .find_map(|e| match &e.body {
            Body::Brief { stack, layer, .. } => Some((stack.clone(), *layer)),
            _ => None,
        })
        .and_then(|(s, l)| Some((s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())?, l.filter(|&l| l >= 1)?)))
        // A review across several repos is not a layer of a stack: a
        // stack's layers sit on one another in one repo.
        .filter(|_| session::current_repos(&events).is_empty())
        .map_or((None, None), |(s, l)| (Some(s), Some(l)));
    // So a review that has been revised lists its current state rather
    // than the one it opened on.
    let revision = session::current_revision(&events);
    let (title, repo) = brief.unwrap_or_else(|| {
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        (name, None)
    });
    let spoken = events.iter().filter(|e| is_spoken(e)).count();
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let verdict = session::current_verdict(&events).and_then(|e| match &e.body {
        Body::Verdict { verdict, .. } => Some(*verdict),
        _ => None,
    });
    let pin = session::pin_in(&events, revision.as_deref()).map(|(p, _)| p);
    let repos: Vec<String> = session::current_repos(&events).into_iter().map(|p| p.name).collect();
    // Named by its repos, it has no one repo of its own.
    let repo = if repos.is_empty() { repo } else { None };
    ReviewSummary {
        repos,
        path: path.to_path_buf(),
        title,
        repo,
        decided: verdict.is_some(),
        verdict,
        pin,
        stack,
        layer,
        revision,
        // An agent saying it has picked up a note is not news.
        last_at_ms: events.iter().filter(|e| !matches!(e.body, session::Body::Ack { .. })).map(|e| e.at_ms).max().unwrap_or(0),
        events: events.len(),
        spoken,
        // Still archived only while nothing more has been said.
        archived: archive.get(&name).is_some_and(|&at| spoken <= at),
        group: view.iter().rev().find_map(|e| match &e.body {
            Body::Group { stack, bundle, split_from } => crate::group::read(&name, stack.as_deref(), bundle.as_deref(), split_from.as_deref(), &|n| {
                path.with_file_name(n).is_file()
            }),
            _ => None,
        }),
        in_group: None,
        split_into: None,
        presence: crate::watchers::presence(path, std::time::SystemTime::now()),
    }
}

/// Tie each group to its parts. A review is a part of one group: the one
/// whose log comes first, with the other told so.
fn join_groups(reviews: &mut [ReviewSummary]) {
    let mut groups: Vec<(PathBuf, crate::group::Group)> = reviews.iter().filter_map(|r| Some((r.path.clone(), r.group.clone()?))).collect();
    groups.sort_by(|a, b| a.0.cmp(&b.0));
    for (path, g) in &groups {
        let at = |reviews: &[ReviewSummary], name: &str| reviews.iter().position(|r| r.path == path.with_file_name(name));
        // One put away without a verdict is not waiting for one.
        let mut decided = true;
        let mut archived = true;
        let mut left_out = Vec::new();
        let mut last = 0;
        let mut problems = Vec::new();
        for name in &g.reviews {
            let Some(i) = at(reviews, name) else { continue };
            if reviews[i].group.is_some() {
                left_out.push(name.clone());
                problems.push(format!("`{name}` is itself a group; write its stack or bundle into this one instead"));
            } else if let Some(other) = &reviews[i].in_group {
                problems.push(format!("`{name}` is already a part of `{}`", other.file_name().unwrap_or_default().to_string_lossy()));
            } else {
                reviews[i].in_group = Some(path.clone());
                // The group says where it sits now.
                (reviews[i].stack, reviews[i].layer) = (None, None);
            }
            if reviews[i].group.is_none() {
                decided &= reviews[i].decided || reviews[i].archived;
                archived &= reviews[i].archived;
                last = last.max(reviews[i].last_at_ms);
            }
        }
        if let Some(i) = reviews.iter().position(|r| &r.path == path) {
            reviews[i].decided = decided;
            // Back in the inbox as soon as any part is.
            reviews[i].archived &= archived;
            reviews[i].last_at_ms = reviews[i].last_at_ms.max(last);
            reviews[i].verdict = None;
            let put_away = reviews[i].archived;
            if let Some(g) = &mut reviews[i].group {
                g.problems.extend(problems);
                if !left_out.iter().all(|n| g.leave_out(n)) {
                    reviews[i].group = None;
                    reviews[i].decided = false;
                }
            }
            // Put away, the group no longer stands in for what it was
            // split from.
            if let Some(i) = g.split_from.as_deref().and_then(|n| at(reviews, n)).filter(|_| !put_away) {
                reviews[i].split_into.get_or_insert(path.clone());
            }
        }
    }
}

/// The group `review` is the log of, or a part of, with its own entry.
pub fn group_of<'a>(reviews: &'a [ReviewSummary], review: &Path) -> Option<(&'a ReviewSummary, &'a crate::group::Group)> {
    let me = reviews.iter().find(|r| r.path == review)?;
    let path = if me.group.is_some() { &me.path } else { me.in_group.as_ref()? };
    let log = reviews.iter().find(|r| &r.path == path)?;
    Some((log, log.group.as_ref()?))
}

/// Every review in `dir`, newest first, undecided before decided.
///
/// The ordering is the point of the list: what is waiting on you comes
/// first, and history stays reachable underneath rather than being
/// deleted. A missing directory is an empty inbox, not an error.
pub fn list(dir: &Path) -> Vec<ReviewSummary> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let archive = load_archive(dir);
    let mut out: Vec<ReviewSummary> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .map(|p| summarise(&p, &archive))
        .collect();
    join_groups(&mut out);
    out.sort_by(|a, b| {
        a.decided
            .cmp(&b.decided)
            .then(b.last_at_ms.cmp(&a.last_at_ms))
            .then(a.path.cmp(&b.path))
    });
    out
}

/// The layers of the stack `review` belongs to, bottom first, from the
/// list `list` returns. Empty when it is not a layer of a stack.
///
/// Layers are ordered by their number, then by file name, so two layers
/// given the same number still come out in one order every time. An
/// archived layer is still a layer: the stack is what the agent sent.
pub fn stack_of(reviews: &[ReviewSummary], review: &Path) -> Vec<ReviewSummary> {
    let Some(me) = reviews.iter().find(|r| r.path == review) else {
        return Vec::new();
    };
    let Some(stack) = me.stack.as_deref() else {
        return Vec::new();
    };
    let mut layers: Vec<ReviewSummary> = reviews
        .iter()
        .filter(|r| r.stack.as_deref() == Some(stack) && r.repo == me.repo)
        .cloned()
        .collect();
    layers.sort_by(|a, b| a.layer.cmp(&b.layer).then(a.path.cmp(&b.path)));
    layers
}

/// Why a name from outside the app does not name a review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewNameError {
    /// Empty, not a bare file name, hidden, or not a `.jsonl`.
    NotAReviewName,
    /// Well-formed, but no such review, or it resolves outside the inbox
    /// (a symlink out of it). Deliberately one answer for both: a caller
    /// probing the filesystem should learn nothing about what exists.
    NotFound,
}

impl std::fmt::Display for ReviewNameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAReviewName => f.write_str("not a review name"),
            Self::NotFound => f.write_str("no such review"),
        }
    }
}

/// The review in `dir` called `name`, where `name` arrived over the
/// network.
///
/// This is the one place a network bug becomes command execution: a
/// review's brief names a repo, and loading its diff runs `git` there. So
/// a caller names a review by its file name in the inbox and nothing else
/// — never a path, never a repo — and the answer must still be inside the
/// inbox once symlinks are followed.
pub fn resolve_name(dir: &Path, name: &str) -> Result<PathBuf, ReviewNameError> {
    let bare = !name.is_empty()
        && !name.starts_with('.')
        && name.ends_with(".jsonl")
        && !name.contains(['/', '\\', '\0'])
        && Path::new(name).file_name() == Some(std::ffi::OsStr::new(name));
    if !bare {
        return Err(ReviewNameError::NotAReviewName);
    }
    let inbox = std::fs::canonicalize(dir).map_err(|_| ReviewNameError::NotFound)?;
    let full = std::fs::canonicalize(inbox.join(name)).map_err(|_| ReviewNameError::NotFound)?;
    if full.parent() != Some(inbox.as_path()) || !full.is_file() {
        return Err(ReviewNameError::NotFound);
    }
    // The inbox's own spelling of the path, not the canonical one, so it
    // matches what `list` reports and what the archive is keyed by.
    Ok(dir.join(name))
}

/// How many things are waiting on a decision: each review with no
/// verdict, and a stack with layers still waiting once, as the inbox
/// lists it. Archived reviews are not: the reviewer has put them away,
/// and a badge that cannot be cleared without a verdict nobody wants to
/// give is a badge that gets ignored.
pub fn waiting(dir: &Path) -> usize {
    let mut stacks = std::collections::HashSet::new();
    list(dir)
        .into_iter()
        .filter(|r| !r.decided && !r.archived)
        // A part counts with its group, and a review split into one is
        // set aside for it.
        .filter(|r| r.in_group.is_none() && r.split_into.is_none())
        .filter(|r| match &r.stack {
            Some(s) => stacks.insert((r.repo.clone(), s.clone())),
            None => true,
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::Verdict;
    use crate::session::{append, Author};

    #[test]
    fn deleting_a_review_removes_its_log_images_cursor_and_archive_line_and_nothing_else() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("reviews");
        std::fs::create_dir(&dir).unwrap();
        let r = dir.join("2026-01-01-seed.jsonl");
        let keep = dir.join("2026-01-02-real.jsonl");
        append(&r, Author::Agent, None, brief("seed", "/r")).unwrap();
        append(&keep, Author::Agent, None, brief("real", "/r")).unwrap();
        crate::session::save_attachment(&r, b"\x89PNG\r\n\x1a\nx", "image/png").unwrap();
        crate::session::save_attachment(&keep, b"\x89PNG\r\n\x1a\ny", "image/png").unwrap();
        std::fs::write(dir.join("2026-01-01-seed.jsonl.cursor"), "1").unwrap();
        set_archived(&dir, &r, true).unwrap();
        set_archived(&dir, &keep, true).unwrap();
        for l in [&r, &keep] {
            let w = crate::watchers::watchers_dir(l);
            std::fs::create_dir_all(&w).unwrap();
            std::fs::write(w.join("s.lock"), "{}").unwrap();
        }

        delete_review(&dir, &r).unwrap();
        assert!(!r.exists() && !crate::session::assets_dir(&r).exists());
        assert!(!crate::watchers::watchers_dir(&r).exists(), "who was listening goes with it");
        assert!(crate::watchers::watchers_dir(&keep).exists());
        assert_eq!(std::fs::read_to_string(dir.join("2026-01-01-seed.jsonl.cursor")).unwrap().trim(), session::DELETED_MARK, "the cursor marks it deleted");
        assert!(append(&r, Author::Threshold, None, Body::Reply { text: "late check".into(), in_reply_to: None }).is_err(), "no writer brings it back");
        assert!(!r.exists());
        let left = list(&dir);
        assert_eq!(left.len(), 1);
        assert!(left[0].archived, "the other review keeps its archive line");
        assert!(crate::session::assets_dir(&keep).exists());
        assert!(!load_archive(&dir).contains_key("2026-01-01-seed.jsonl"));

        // Nothing outside the inbox, and nothing that isn't a review.
        let outside = tmp.path().join("other.jsonl");
        std::fs::write(&outside, "").unwrap();
        assert!(delete_review(&dir, &outside).is_err());
        assert!(delete_review(&dir, &dir.join("../other.jsonl")).is_err());
        assert!(outside.exists());
        assert!(delete_review(&dir, &dir.join("archive.json")).is_err());
        assert!(delete_review(&dir, &dir.join("missing.jsonl")).is_err());
        // A review that is a link elsewhere is not followed.
        std::os::unix::fs::symlink(&outside, dir.join("link.jsonl")).unwrap();
        assert!(delete_review(&dir, &dir.join("link.jsonl")).is_err());
        assert!(outside.exists());
        // An assets folder that is a link loses the link, not its target.
        let away = tmp.path().join("away");
        std::fs::create_dir(&away).unwrap();
        std::fs::write(away.join("p.png"), "x").unwrap();
        let l = dir.join("2026-01-03-l.jsonl");
        append(&l, Author::Agent, None, brief("l", "/r")).unwrap();
        std::os::unix::fs::symlink(&away, crate::session::assets_dir(&l)).unwrap();
        delete_review(&dir, &l).unwrap();
        assert!(away.join("p.png").exists());
        assert!(std::fs::symlink_metadata(crate::session::assets_dir(&l)).is_err());
    }

    #[test]
    fn a_group_is_one_thing_waiting_until_every_part_is_decided() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        for n in ["a", "b", "all", "g"] {
            append(&dir.join(format!("{n}.jsonl")), Author::Agent, Some("main...x".into()), brief(n, "/r")).unwrap();
        }
        let shape: Body = serde_json::from_str(r#"{"kind":"group","bundle":["a.jsonl",{"review":"b.jsonl","wait_for":"Monday"}],"split_from":"all.jsonl"}"#).unwrap();
        append(&dir.join("g.jsonl"), Author::Agent, None, shape).unwrap();
        let by = |n: &str| list(dir).into_iter().find(|r| r.title == n).unwrap();
        assert_eq!(waiting(dir), 1);
        assert_eq!(by("a").in_group.unwrap(), dir.join("g.jsonl"));
        assert_eq!(by("all").split_into.unwrap(), dir.join("g.jsonl"));
        assert!(by("g").group.unwrap().problems.is_empty());
        let yes = || Body::Verdict { verdict: Verdict::Approved, reason: None, digest: None, digests: Default::default() };
        append(&dir.join("a.jsonl"), Author::Human, None, yes()).unwrap();
        assert!(!by("g").decided);
        append(&dir.join("b.jsonl"), Author::Human, None, yes()).unwrap();
        assert!(by("g").decided);
        assert_eq!(waiting(dir), 0);
        let all = list(dir);
        assert_eq!(group_of(&all, &dir.join("b.jsonl")).unwrap().0.title, "g");
        assert!(group_of(&all, &dir.join("all.jsonl")).is_none());
        // Deleted, a part is missed and the rest stays a group.
        delete_review(dir, &dir.join("b.jsonl")).unwrap();
        let g = by("g").group.unwrap();
        assert_eq!(g.reviews, ["a.jsonl"]);
        assert!(g.problems[0].contains("no review called `b.jsonl`"));
    }

    #[test]
    fn a_group_with_odd_parts_still_settles() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let send = |n: &str, e: Body| append(&dir.join(format!("{n}.jsonl")), Author::Agent, Some("main...x".into()), e).unwrap();
        let shape = |s: &str| serde_json::from_str::<Body>(s).unwrap();
        for n in ["a", "b", "c", "all", "g", "inner"] {
            send(n, brief(n, "/r"));
        }
        send("inner", shape(r#"{"kind":"group","stack":["c.jsonl"]}"#));
        send("g", shape(r#"{"kind":"group","stack":["a.jsonl",{"title":"T","bundle":["inner.jsonl"]},{"review":"b.jsonl","needs":["inner.jsonl"]}],"split_from":"all.jsonl"}"#));
        let by = |n: &str| list(dir).into_iter().find(|r| r.title == n).unwrap();
        // A group can't be a part: it has no verdict to give.
        let g = by("g").group.unwrap();
        assert_eq!((g.reviews.len(), g.root.parts.len(), g.builds_on["b.jsonl"].len()), (2, 2, 1));
        assert!(g.problems[0].contains("itself a group"));
        // A part put away isn't waited for.
        set_archived(dir, &dir.join("b.jsonl"), true).unwrap();
        append(&dir.join("a.jsonl"), Author::Human, None, Body::Verdict { verdict: Verdict::Approved, reason: None, digest: None, digests: Default::default() }).unwrap();
        assert!(by("g").decided);
        // Sent again with a new brief, it is still a group.
        send("g", Body::Revised { to: "main...y".into(), note: None, restart: true });
        send("g", brief("g", "/r"));
        assert!(by("g").group.is_some() && by("a").in_group.is_some());
        // Put away whole, it gives back what it was split from.
        assert!(by("all").split_into.is_some());
        for n in ["a", "g"] {
            set_archived(dir, &dir.join(format!("{n}.jsonl")), true).unwrap();
        }
        assert!(by("all").split_into.is_none());
    }

    fn brief(title: &str, repo: &str) -> Body {
        Body::Brief {
            title: title.into(),
            summary: "s".into(),
            implications: vec![],
            repo: Some(repo.into()),
            stack: None,
            layer: None,
            repos: Default::default(),
        }
    }

    fn layer(title: &str, repo: &str, stack: &str, layer: u32) -> Body {
        Body::Brief { title: title.into(), summary: "s".into(), implications: vec![], repo: Some(repo.into()), stack: Some(stack.into()), layer: Some(layer), repos: Default::default() }
    }

    #[test]
    fn a_layer_reports_its_stack_its_verdict_and_its_pin() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("b.jsonl");
        let rev = Some("main...backend".to_string());
        append(&p, Author::Agent, rev.clone(), layer("Backend", "/r", "  analytics  ", 1)).unwrap();
        append(&p, Author::Threshold, rev.clone(), Body::Pinned { base: "a".repeat(40), head: "b".repeat(40), digest: "d".into(), repos: Default::default() }).unwrap();
        let r = &list(dir.path())[0];
        assert_eq!((r.stack.as_deref(), r.layer), (Some("analytics"), Some(1)), "the name is trimmed");
        assert_eq!(r.pin.as_ref().map(|p| p.head.clone()), Some("b".repeat(40)));
        assert_eq!(r.verdict, None);

        append(&p, Author::Human, rev.clone(), Body::Verdict { verdict: Verdict::Rejected, reason: Some("no".into()), digest: None, digests: Default::default() }).unwrap();
        assert_eq!(list(dir.path())[0].verdict, Some(Verdict::Rejected));
        // A revision retires the pin and the verdict alike.
        append(&p, Author::Agent, rev.clone(), Body::Revised { to: "main...backend".into(), note: None, restart: false }).unwrap();
        let r = &list(dir.path())[0];
        assert_eq!((r.verdict, r.pin.is_none(), r.decided), (None, true, false));
    }

    #[test]
    fn a_stack_needs_a_name_and_a_layer_from_one() {
        let dir = tempfile::tempdir().unwrap();
        for (i, (stack, n)) in [(Some(" "), Some(1)), (Some("s"), Some(0)), (Some("s"), None), (None, Some(2))].into_iter().enumerate() {
            let p = dir.path().join(format!("{i}.jsonl"));
            append(&p, Author::Agent, None, Body::Brief { title: "t".into(), summary: "s".into(), implications: vec![], repo: Some("/r".into()), stack: stack.map(Into::into), layer: n, repos: Default::default() }).unwrap();
        }
        assert!(list(dir.path()).iter().all(|r| r.stack.is_none() && r.layer.is_none()));
    }

    #[test]
    fn a_stack_is_its_layers_in_order_in_one_repo() {
        let dir = tempfile::tempdir().unwrap();
        // Written top first, and with file names that sort the wrong way.
        let files = [("a-feature.jsonl", "Feature", 3), ("b-backend.jsonl", "Backend", 1), ("c-frontend.jsonl", "Frontend", 2)];
        for (name, title, n) in files {
            append(&dir.path().join(name), Author::Agent, None, layer(title, "/r", "s", n)).unwrap();
        }
        // The same name in another repo is another stack, and a review
        // with no stack is no one's layer.
        append(&dir.path().join("d-other.jsonl"), Author::Agent, None, layer("Elsewhere", "/other", "s", 2)).unwrap();
        append(&dir.path().join("e-solo.jsonl"), Author::Agent, None, brief("Solo", "/r")).unwrap();
        let all = list(dir.path());
        let titles: Vec<String> = stack_of(&all, &dir.path().join("a-feature.jsonl")).into_iter().map(|r| r.title).collect();
        assert_eq!(titles, ["Backend", "Frontend", "Feature"]);
        assert_eq!(stack_of(&all, &dir.path().join("d-other.jsonl")).len(), 1);
        assert!(stack_of(&all, &dir.path().join("e-solo.jsonl")).is_empty());
        assert!(stack_of(&all, &dir.path().join("missing.jsonl")).is_empty());
        // Waiting: the stack once, the other repo's stack once, the solo review.
        assert_eq!(waiting(dir.path()), 3);
    }

    #[test]
    fn a_missing_inbox_is_empty_rather_than_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(list(&dir.path().join("nope")).is_empty());
        assert_eq!(waiting(&dir.path().join("nope")), 0);
    }

    #[test]
    fn a_review_reports_its_title_repo_and_revision_from_the_log() {
        // The whole point of a self-describing log: rendered from the file
        // alone, with no command line to supply context.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("one.jsonl");
        append(&p, Author::Agent, Some("main...HEAD".into()), brief("Drop the column", "/repo/a")).unwrap();

        let r = &list(dir.path())[0];
        assert_eq!(r.title, "Drop the column");
        assert_eq!(r.repo.as_deref(), Some("/repo/a"));
        assert_eq!(r.revision.as_deref(), Some("main...HEAD"));
        assert!(!r.decided);
    }

    #[test]
    fn waiting_reviews_sort_above_decided_ones() {
        let dir = tempfile::tempdir().unwrap();
        let done = dir.path().join("done.jsonl");
        append(&done, Author::Agent, None, brief("finished", "/r")).unwrap();
        append(&done, Author::Human, None, Body::Verdict { verdict: Verdict::Approved, reason: None, digest: None, digests: Default::default() }).unwrap();

        let open = dir.path().join("open.jsonl");
        append(&open, Author::Agent, None, brief("still waiting", "/r")).unwrap();

        let all = list(dir.path());
        assert_eq!(all[0].title, "still waiting", "what needs you comes first");
        assert!(all[1].decided, "history stays reachable underneath");
        assert_eq!(waiting(dir.path()), 1);
    }

    #[test]
    fn a_review_revised_after_its_verdict_is_waiting_again() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("revised.jsonl");
        append(&p, Author::Agent, Some("main...HEAD".into()), brief("Drop the column", "/r")).unwrap();
        append(&p, Author::Human, None, Body::Verdict { verdict: Verdict::Approved, reason: None, digest: Some("d1".into()), digests: Default::default() }).unwrap();
        assert_eq!(waiting(dir.path()), 0);

        append(&p, Author::Agent, None, Body::Revised { to: "main...HEAD".into(), note: Some("fixed the down path".into()), restart: false }).unwrap();
        assert!(!list(dir.path())[0].decided, "the approval was of commits no longer handed over");
        assert_eq!(waiting(dir.path()), 1);
    }

    #[test]
    fn a_re_sent_review_is_one_entry_titled_as_it_was_last_sent() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("r.jsonl");
        append(&p, Author::Agent, Some("main...HEAD".into()), brief("First go", "/r")).unwrap();
        append(&p, Author::Human, None, Body::Verdict { verdict: Verdict::Rejected, reason: Some("redo".into()), digest: None, digests: Default::default() }).unwrap();
        append(&p, Author::Agent, None, Body::Revised { to: "main...HEAD".into(), note: None, restart: true }).unwrap();
        append(&p, Author::Agent, Some("main...HEAD".into()), brief("Second go", "/r")).unwrap();
        let all = list(dir.path());
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].title, "Second go");
        assert!(!all[0].decided, "the rejection was of the review it replaced");
    }

    #[test]
    fn the_current_revision_wins_after_a_revision() {
        // A revised review must list where it is now, not where it opened.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("r.jsonl");
        append(&p, Author::Agent, Some("v1".into()), brief("t", "/r")).unwrap();
        append(&p, Author::Agent, Some("v2".into()), Body::Revised { to: "v2".into(), note: None, restart: false }).unwrap();
        assert_eq!(list(dir.path())[0].revision.as_deref(), Some("v2"));
    }

    #[test]
    fn threshold_writing_into_a_review_is_not_the_review_being_spoken_in() {
        // Background checks append to reviews nobody has opened; the
        // reviewer should hear about the agent, not about Threshold.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("r.jsonl");
        append(&p, Author::Agent, None, brief("t", "/r")).unwrap();
        crate::session::diagnose(&p, None, "review_unpinned", "m".into(), vec![]).unwrap();
        let r = &list(dir.path())[0];
        assert_eq!((r.events, r.spoken), (2, 1));
    }

    #[test]
    fn an_archived_review_is_listed_as_archived_and_stops_waiting() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("stale.jsonl");
        append(&p, Author::Agent, None, brief("stale", "/r")).unwrap();
        assert_eq!(waiting(dir.path()), 1);

        set_archived(dir.path(), &p, true).unwrap();
        let r = &list(dir.path())[0];
        assert!(r.archived);
        assert!(!r.decided, "archiving is not a verdict");
        assert_eq!(waiting(dir.path()), 0);
        assert!(session::verdict(&p).is_none(), "and nothing was written into the conversation");
        assert_eq!(session::read(&p).len(), 1);

        set_archived(dir.path(), &p, false).unwrap();
        assert!(!list(dir.path())[0].archived);
        assert_eq!(waiting(dir.path()), 1);
    }

    #[test]
    fn something_new_said_in_an_archived_review_brings_it_back() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("r.jsonl");
        append(&p, Author::Agent, None, brief("t", "/r")).unwrap();
        set_archived(dir.path(), &p, true).unwrap();

        // Threshold's own bookkeeping is not news.
        session::diagnose(&p, None, "review_unpinned", "m".into(), vec![]).unwrap();
        assert!(list(dir.path())[0].archived);
        // Nor is Claude saying it has seen a note, which doesn't move
        // the review up the inbox either.
        let before = list(dir.path())[0].last_at_ms;
        std::thread::sleep(std::time::Duration::from_millis(5));
        append(&p, Author::Agent, None, Body::Ack { state: session::AckState::Seen, of: vec![1] }).unwrap();
        assert!(list(dir.path())[0].archived);
        assert_eq!(list(dir.path())[0].last_at_ms, before);

        // Claude answering is.
        append(&p, Author::Agent, None, Body::Reply { text: "fixed".into(), in_reply_to: None }).unwrap();
        assert!(!list(dir.path())[0].archived);
    }

    #[test]
    fn the_archive_file_is_not_a_review_and_a_corrupt_one_archives_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("r.jsonl");
        append(&p, Author::Agent, None, brief("t", "/r")).unwrap();
        set_archived(dir.path(), &p, true).unwrap();
        assert_eq!(list(dir.path()).len(), 1, "archive.json is not listed");
        std::fs::write(dir.path().join("archive.json"), "{ not json").unwrap();
        assert!(!list(dir.path())[0].archived);
    }

    #[test]
    fn a_log_with_no_brief_yet_falls_back_to_its_filename() {
        // An agent may create the file before writing anything; the review
        // must still be listed rather than silently withheld.
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("half-written-review.jsonl"), "").unwrap();
        let r = &list(dir.path())[0];
        assert_eq!(r.title, "half-written-review");
        assert_eq!(r.events, 0);
        assert!(!r.decided);
    }

    #[test]
    fn a_review_is_named_by_its_file_name_in_the_inbox() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("r.jsonl");
        append(&p, Author::Agent, None, brief("t", "/r")).unwrap();
        assert_eq!(resolve_name(dir.path(), "r.jsonl"), Ok(p));
    }

    #[test]
    fn a_name_from_the_network_cannot_reach_outside_the_inbox() {
        // Reaching a file outside the inbox would let a request choose the
        // repo `git` runs in, so every escape is refused.
        let root = tempfile::tempdir().unwrap();
        let inbox = root.path().join("reviews");
        std::fs::create_dir(&inbox).unwrap();
        let outside = root.path().join("outside.jsonl");
        append(&outside, Author::Agent, None, brief("not yours", "/etc")).unwrap();
        std::fs::create_dir(inbox.join("sub")).unwrap();
        append(&inbox.join("sub/nested.jsonl"), Author::Agent, None, brief("n", "/r")).unwrap();
        std::fs::write(inbox.join("notes.txt"), "x").unwrap();
        std::os::unix::fs::symlink(&outside, inbox.join("link.jsonl")).unwrap();
        assert!(inbox.join("link.jsonl").exists(), "the symlink must point at something, or this proves nothing");

        for name in ["../outside.jsonl", "sub/nested.jsonl", "..", "", ".hidden.jsonl", "notes.txt", "a\\b.jsonl", "nul\0.jsonl", "/etc/passwd", outside.to_str().unwrap()] {
            assert_eq!(resolve_name(&inbox, name), Err(ReviewNameError::NotAReviewName), "{name:?}");
        }
        assert_eq!(resolve_name(&inbox, "link.jsonl"), Err(ReviewNameError::NotFound), "a symlink out of the inbox");
        assert_eq!(resolve_name(&inbox, "missing.jsonl"), Err(ReviewNameError::NotFound));
    }

    #[test]
    fn non_jsonl_files_in_the_directory_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("notes.txt"), "hello").unwrap();
        std::fs::write(dir.path().join(".DS_Store"), "junk").unwrap();
        append(&dir.path().join("real.jsonl"), Author::Agent, None, brief("real", "/r")).unwrap();
        let all = list(dir.path());
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].title, "real");
    }
}
