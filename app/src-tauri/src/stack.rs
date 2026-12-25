//! Reviews read together: what only makes sense across them.
//!
//! They arrive two ways. A group (`threshold_core::group`) has a log of
//! its own saying how its parts fit together, in stacks and bundles. The
//! older way is a stack of layers, each brief naming the same `stack` and
//! its own `layer`. Either way each review keeps everything a review has
//! (its pin, narrative, flags, threads and verdict with its own digest).
//! Here: approving several at once, noticing when one no longer sits on
//! what it builds on, and a note written on one that belongs on another.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use threshold_core::{Author, Body, ReviewSummary, Verdict};

/// A part as the reviewer knows it: "Layer 2 (Frontend)", or in a group
/// its title.
fn label(r: &ReviewSummary) -> String {
    match r.layer {
        Some(n) => format!("Layer {n} ({})", r.title),
        None => format!("“{}”", r.title),
    }
}

/// A review read with others, and the ones it builds on.
pub(crate) struct Member {
    pub review: ReviewSummary,
    pub on: Vec<PathBuf>,
}

/// The reviews read together with `review`, in order: the parts of its
/// group, or the layers of its stack, or why there are none.
pub(crate) fn members(dir: &Path, review: &Path) -> Result<Vec<Member>, String> {
    let all = threshold_core::list_reviews(dir);
    if let Some((log, g)) = threshold_core::group_of(&all, review) {
        let at = |n: &String| log.path.with_file_name(n);
        return Ok(g
            .reviews
            .iter()
            .filter_map(|n| Some(Member { review: all.iter().find(|r| r.path == at(n))?.clone(), on: g.builds_on[n].iter().map(at).collect() }))
            .collect());
    }
    let layers = threshold_core::stack_of(&all, review);
    if layers.is_empty() {
        return Err("this review is not part of a stack or a bundle".into());
    }
    Ok(layers.iter().enumerate().map(|(i, r)| Member { review: r.clone(), on: layers[..i].iter().map(|l| l.path.clone()).collect() }).collect())
}

/// A part that no longer starts from something it builds on, and why.
#[derive(Debug, serde::Serialize)]
pub(crate) struct Apart {
    pub part: PathBuf,
    pub text: String,
}

/// Where a part no longer starts from something it builds on: its base
/// should have that part's head in its history. In the old style of stack
/// a layer's base is exactly the head of the layer below. Parts not yet
/// pinned, or in different repos, say nothing either way. One per part.
pub(crate) fn apart(members: &[Member]) -> Vec<Apart> {
    let mut out = Vec::new();
    for (i, m) in members.iter().enumerate() {
        let Some(pin) = &m.review.pin else { continue };
        // A part that has landed squashed is no longer in anyone's history,
        // so an approved one is only missing if an older version is there.
        let outdated = |b: &ReviewSummary, repo: &str, head: &str| {
            b.verdict != Some(Verdict::Approved)
                || threshold_core::read_session(&b.path).iter().any(|e| matches!(&e.body, Body::Pinned { head: old, .. } if threshold_core::is_object_id(old) && old != head && contains(repo, &pin.base, old)))
        };
        let missing = if m.review.in_group.is_none() {
            // Starting from the layer below with more on top isn't this:
            // [`hidden`] says that, since the layer below is all there.
            i.checked_sub(1).map(|b| &members[b].review).filter(|b| {
                b.pin.as_ref().is_some_and(|b| b.head != pin.base && m.review.repo.as_deref().is_none_or(|repo| !contains(repo, &pin.base, &b.head)))
            })
        } else {
            m.on.iter().filter_map(|p| members.iter().find(|x| &x.review.path == p)).map(|x| &x.review).find(|b| {
                b.repo == m.review.repo && b.pin.as_ref().is_some_and(|p| m.review.repo.as_deref().is_some_and(|repo| !contains(repo, &pin.base, &p.head) && outdated(b, repo, &p.head)))
            })
        };
        if let Some(b) = missing {
            out.push(Apart { part: m.review.path.clone(), text: format!("{} isn't built on {} as it stands: {} has changed since and wasn't merged in.", label(&m.review), label(b), label(b)) });
        }
    }
    out
}

/// A part whose starting point holds code that no part's diff shows. For
/// a part on parts beside each other: what merging them doesn't make, a
/// conflict fitted together by hand, a fix made in the merge, anything
/// committed on top of it. For a part stacked on one other: commits
/// between the two, a fix made on a branch in between, say. Either way
/// the reviewer would approve every part without reading it.
#[derive(Debug, Clone, serde::Serialize)]
pub(crate) struct Hidden {
    pub part: PathBuf,
    pub text: String,
    /// Git can't merge the parts by itself: the code is how they were
    /// fitted together.
    pub conflicted: bool,
    /// It starts from one part, not a join of several.
    pub stacked: bool,
    /// For a stacked part, the commits in between, as `abc1234 subject`.
    #[serde(skip)]
    pub commits: Vec<String>,
    /// What to diff to read it: the tree git's own merge makes, and the
    /// commit the part starts from.
    #[serde(skip)]
    pub repo: String,
    #[serde(skip)]
    pub merged: String,
    #[serde(skip)]
    pub base: String,
}

/// Each part whose starting point isn't exactly what it builds on, in one
/// repo, allowing for what the group as a whole starts from ([`group_starts`]):
/// the head of the part below it, or what git makes of merging the
/// parts beside each other that it joins. Parts not yet pinned, or
/// already said to have come apart, are left to [`apart`]. A git that
/// can't say (older than 2.38, for a join) says nothing.
pub(crate) fn hidden(members: &[Member]) -> Vec<Hidden> {
    let mut out = Vec::new();
    for m in members {
        let (Some(pin), Some(repo)) = (&m.review.pin, m.review.repo.as_deref()) else { continue };
        let ons: Vec<&ReviewSummary> = m.on.iter().filter_map(|p| members.iter().find(|x| &x.review.path == p)).map(|x| &x.review).filter(|b| b.repo.as_deref() == Some(repo)).collect();
        if ons.iter().any(|b| b.pin.is_none()) {
            continue;
        }
        // The parts it starts from directly: what it builds on, less
        // what those already build on.
        let heads: Vec<(&ReviewSummary, &str)> = ons.iter().map(|b| (*b, b.pin.as_ref().unwrap().head.as_str())).collect();
        let tips: Vec<(&ReviewSummary, &str)> = heads.iter().filter(|(_, h)| !heads.iter().any(|(_, o)| o != h && contains(repo, o, h))).copied().collect();
        if tips.is_empty() || tips.iter().any(|(_, h)| !contains(repo, &pin.base, h)) {
            continue;
        }
        // Stacked straight on the part below: nothing to ask git.
        if let [(_, h)] = tips.as_slice() {
            if *h == pin.base {
                continue;
            }
        }
        // A join can also merge in something that is no part at all, say
        // main after a fix landed there: that is already reviewed, or
        // nobody's to review here, so it goes into git's merge too.
        // Only what the group as a whole starts from: a branch nobody
        // reviewed, merged in on the way, is still code in no part.
        let starts = group_starts(members, m, repo);
        let mut heads: Vec<String> = tips.iter().map(|(_, h)| h.to_string()).collect();
        if !starts.is_empty() {
            let mut extra: Vec<String> = outside(repo, &pin.base, &heads);
            // A join begun from a newer main, rather than merging it in.
            for gb in &starts {
                if let Some(mb) = git_line(repo, &["merge-base", &pin.base, gb]) {
                    if !heads.iter().any(|t| t == &mb || contains(repo, t, &mb)) && !extra.contains(&mb) {
                        extra.push(mb);
                    }
                }
            }
            heads.extend(extra.into_iter().filter(|p| starts.iter().any(|gb| contains(repo, gb, p))));
        }
        let Some((merged, conflicted)) = merged_tree(repo, &heads) else { continue };
        let Some(base_tree) = git_line(repo, &["rev-parse", "--verify", "--quiet", &format!("{}^{{tree}}", pin.base)]) else { continue };
        if base_tree == merged {
            continue;
        }
        let names = tips.iter().map(|(b, _)| label(b)).collect::<Vec<_>>();
        let stacked = names.len() == 1;
        let joined = match names.as_slice() {
            [a, b] => format!("{a} and {b}"),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
            _ => String::new(),
        };
        let (commits, count) = if stacked { between(repo, &pin.base, &heads) } else { (Vec::new(), 0) };
        let text = if stacked {
            let more = match count {
                0 => "something in between is".to_string(),
                1 => "a commit in between is".to_string(),
                n => format!("{n} commits in between are"),
            };
            format!("{} doesn't start where {} ends: {more} in neither part's diff.", label(&m.review), names[0])
        } else if conflicted {
            format!("{} starts from a merge of {joined}, which git can't make by itself. How they were fitted together is in no part's diff.", label(&m.review))
        } else {
            format!("{} starts from a merge of {joined} that isn't what git makes of them by itself. What it adds or takes away is in no part's diff.", label(&m.review))
        };
        out.push(Hidden { part: m.review.path.clone(), text, conflicted, stacked, commits, repo: repo.to_string(), merged, base: pin.base.clone() });
    }
    out
}

/// What a group as a whole starts from, as commits: its own pinned base
/// (for an older stack, its bottom layer's), and what the bottom part's
/// range starts from now (the `main` of `main...low`), so main merged in
/// after the group was sent doesn't count either. Only `repo`'s.
fn group_starts(members: &[Member], m: &Member, repo: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    match &m.review.in_group {
        Some(g) => out.extend(g.parent().and_then(|d| threshold_core::list_reviews(d).into_iter().find(|r| &r.path == g)?.pin.map(|p| p.base))),
        None => out.extend(members.first().and_then(|b| b.review.pin.as_ref()).map(|p| p.base.clone())),
    }
    for b in members.iter().filter(|b| b.on.is_empty() && b.review.repo.as_deref() == Some(repo)) {
        let Some(from) = b.review.revision.as_deref().and_then(|r| r.split("..").next()).map(str::trim).filter(|f| !f.is_empty() && !f.starts_with('-')) else { continue };
        if let Some(at) = git_line(repo, &["rev-parse", "--verify", "--quiet", "--end-of-options", &format!("{from}^{{commit}}")]) {
            if !out.contains(&at) {
                out.push(at);
            }
        }
    }
    out
}

/// The commits a stacked part's `base` has that `heads` don't, as
/// `abc1234 subject`, merges left out unless that's all there is, at
/// most [`BETWEEN_SHOWN`] and a line for the rest. Object ids in: asked
/// once. With how many there are in all.
fn between(repo: &str, base: &str, heads: &[String]) -> (Vec<String>, usize) {
    static KNOWN: Mutex<BTreeMap<(String, String, Vec<String>), (Vec<String>, usize)>> = Mutex::new(BTreeMap::new());
    let key = (repo.to_string(), base.to_string(), heads.to_vec());
    if let Some(k) = KNOWN.lock().unwrap().get(&key) {
        return k.clone();
    }
    let log = |merges: bool| -> Option<Vec<String>> {
        let mut args = vec!["log".to_string(), "--format=%h %s".into()];
        if !merges {
            args.push("--no-merges".into());
        }
        args.push(base.to_string());
        args.extend(heads.iter().map(|h| format!("^{h}")));
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        crate::cite::git_quiet(repo, &refs).map(|o| o.lines().map(str::to_string).collect())
    };
    let Some(mut got) = log(false) else { return (Vec::new(), 0) };
    if got.is_empty() {
        got = log(true).unwrap_or_default();
    }
    let count = got.len();
    if got.len() > BETWEEN_SHOWN {
        let rest = got.len() - (BETWEEN_SHOWN - 1);
        got.truncate(BETWEEN_SHOWN - 1);
        got.push(format!("and {rest} more"));
    }
    KNOWN.lock().unwrap().insert(key, (got.clone(), count));
    (got, count)
}

/// How many commits in between are named before "and N more".
const BETWEEN_SHOWN: usize = 5;

/// Commits a join at `base` merged in that are not parts: the other
/// parents of the merges along its first-parent line, back to the parts,
/// that no part's history holds.
fn outside(repo: &str, base: &str, tips: &[String]) -> Vec<String> {
    let mut args = vec!["rev-list".to_string(), "--first-parent".into(), "--parents".into(), base.to_string()];
    args.extend(tips.iter().map(|t| format!("^{t}")));
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let Some(out) = crate::cite::git_quiet(repo, &refs) else { return vec![] };
    let mut found: Vec<String> = Vec::new();
    for line in out.lines() {
        let r: Vec<&str> = line.split_whitespace().collect();
        for p in r.iter().skip(2) {
            if tips.iter().any(|t| t == p || contains(repo, t, p)) || found.iter().any(|f| f == p) {
                continue;
            }
            found.push(p.to_string());
        }
    }
    found
}

/// One line of git's answer, when git answers.
fn git_line(repo: &str, args: &[&str]) -> Option<String> {
    let out = crate::git_command().args(["-C", repo]).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| threshold_core::is_object_id(s))
}

/// The tree git makes of merging `heads`, and whether it ran into a
/// conflict. Object ids in, so the answer never changes: asked once.
fn merged_tree(repo: &str, heads: &[String]) -> Option<(String, bool)> {
    static KNOWN: Mutex<BTreeMap<(String, Vec<String>), Option<(String, bool)>>> = Mutex::new(BTreeMap::new());
    let key = (repo.to_string(), heads.to_vec());
    if let Some(k) = KNOWN.lock().unwrap().get(&key) {
        return k.clone();
    }
    // One part: nothing to merge, its own tree.
    if let [one] = heads {
        let got = git_line(repo, &["rev-parse", "--verify", "--quiet", &format!("{one}^{{tree}}")]).map(|t| (t, false));
        if got.is_some() {
            KNOWN.lock().unwrap().insert(key, got.clone());
        }
        return got;
    }
    let merge = |a: &str, b: &str| -> Option<(String, bool)> {
        let out = crate::git_command().args(["-C", repo, "merge-tree", "--write-tree", "--no-messages", a, b]).output().ok()?;
        let tree = String::from_utf8_lossy(&out.stdout).lines().next()?.trim().to_string();
        match out.status.code() {
            Some(c @ (0 | 1)) if threshold_core::is_object_id(&tree) => Some((tree, c == 1)),
            _ => None,
        }
    };
    // Two at a time, as an octopus merge would go: each result made a
    // commit (an object only, on no branch) so the next can merge it.
    let mut acc = heads.first()?.clone();
    let mut conflicted = false;
    let mut tree = String::new();
    for (i, h) in heads.iter().enumerate().skip(1) {
        // A failure isn't remembered: a lock or a fetch may clear it.
        let Some((t, c)) = merge(&acc, h) else { return None };
        conflicted |= c;
        tree = t;
        if i + 1 < heads.len() {
            // Named, since a repo may have no identity configured.
            acc = git_line(repo, &["-c", "user.name=Threshold", "-c", "user.email=threshold@localhost", "commit-tree", &tree, "-p", &acc, "-p", h, "-m", "threshold: parts merged"])?;
        }
    }
    let got = Some((tree, conflicted));
    KNOWN.lock().unwrap().insert(key, got.clone());
    got
}

/// Whether commit `tip` has `commit` in its history. Two object ids, so
/// the answer never changes and is asked of git once. A git that can't
/// say counts as yes: this is a warning, not a gate on a broken repo.
pub(crate) fn contains(repo: &str, tip: &str, commit: &str) -> bool {
    static KNOWN: Mutex<BTreeMap<(String, String), bool>> = Mutex::new(BTreeMap::new());
    if !threshold_core::is_object_id(tip) || !threshold_core::is_object_id(commit) {
        return true;
    }
    let key = (tip.to_string(), commit.to_string());
    if let Some(&k) = KNOWN.lock().unwrap().get(&key) {
        return k;
    }
    let code = crate::git_command().args(["-C", repo, "merge-base", "--is-ancestor", commit, tip]).output().ok().and_then(|o| o.status.code());
    match code {
        Some(c @ (0 | 1)) => {
            KNOWN.lock().unwrap().insert(key, c == 0);
            c == 0
        }
        _ => true,
    }
}

/// Approve the reviews read with `review` that have no verdict yet, each
/// with the digest of its own pinned diff: all of them, or only those in
/// `only`.
///
/// One that builds on something rejected is left for the reviewer to
/// decide once that is fixed. Everything else is checked before anything
/// is written, so it never leaves half approved what it said it would
/// approve: a part not yet pinned, or no longer built on what it builds
/// on, stops it, saying why.
pub(crate) fn approve_all(dir: &Path, decisions: &Path, review: &Path, only: Option<&[PathBuf]>) -> Result<Vec<ReviewSummary>, String> {
    let all = members(dir, review)?;
    let rejected = |p: &PathBuf| all.iter().any(|m| &m.review.path == p && m.review.verdict == Some(Verdict::Rejected));
    let mut plan = Vec::new();
    // One the reviewer archived is theirs to bring back, not to approve
    // in passing.
    for Member { review: r, .. } in all.iter().filter(|m| m.review.verdict.is_none() && !m.review.archived && !m.on.iter().any(rejected) && only.is_none_or(|o| o.contains(&m.review.path))) {
        let diff = if r.repos.is_empty() {
            let Some(pin) = &r.pin else {
                return Err(format!(
                    "{} isn't pinned yet, so there is no fixed diff to approve. Threshold pins a review a few seconds after it stops changing; try again in a moment.",
                    label(r)
                ));
            };
            let repo = crate::repo_of(&r.path).ok_or_else(|| format!("{} names no repo", label(r)))?;
            crate::diff_at(&repo, false, r.revision.as_deref(), Some(pin))
        } else {
            crate::review_diff(&r.path, r.revision.as_deref()).ok_or_else(|| format!("{} names no repo", label(r)))?
        }
        .map_err(|e| format!("{}: {e}", label(r)))?;
        plan.push((r.path.clone(), r.revision.clone(), diff));
    }
    if let Some(a) = apart(&all).into_iter().find(|a| plan.iter().any(|(p, ..)| p == &a.part)) {
        return Err(a.text);
    }
    // Approving all at once is the one way to approve without having
    // looked: a part over code no part shows is left for the reviewer to
    // read and approve on its own.
    let unseen = hidden(&all);
    let left_out = unseen.iter().find(|h| plan.iter().any(|(p, ..)| p == &h.part)).map(|h| h.text.clone());
    plan.retain(|(p, ..)| !unseen.iter().any(|h| &h.part == p));
    if plan.is_empty() {
        if let Some(t) = left_out {
            return Err(format!("{t} Read it on that part's page, then approve the part on its own."));
        }
    }
    if plan.is_empty() {
        return Err("nothing here is waiting for a verdict that can be given now".into());
    }
    let n = plan.len();
    for (path, revision, diff) in plan {
        crate::record_verdict(
            decisions,
            Some(&path),
            revision,
            diff.summary,
            Verdict::Approved,
            Some(format!("Approved together with the rest ({n} at once).")),
            diff.source,
            Some(diff.digest),
        )?;
    }
    Ok(threshold_core::list_reviews(dir))
}

/// What is wrong with the group in `log`, for its agent: its shape, parts
/// that have come apart, and a whole that is missing some of them.
pub(crate) fn group_problems(dir: &Path, log: &Path) -> Vec<String> {
    let all = threshold_core::list_reviews(dir);
    let Some((own, g)) = threshold_core::group_of(&all, log).filter(|(own, _)| own.path == log) else { return Vec::new() };
    let mut out = g.problems.clone();
    let Ok(parts) = members(dir, log) else { return out };
    out.extend(apart(&parts).into_iter().map(|a| a.text));
    out.extend(hidden(&parts).into_iter().map(|h| {
        if h.stacked {
            let which = if h.commits.is_empty() { String::new() } else { format!(" In between: {}.", h.commits.join("; ")) };
            format!("{}{which} Move it into one of the parts so the reviewer reads it: merge it into the part below and `regroup`, or send this part again starting at the head of the one below (`revised` with `\"restart\":true` and the new range in `to`). If it is main merged in, send the group again with a brief whose range starts from main as it is now.", h.text)
        } else {
            format!("{} Stack one part on the other instead, so that code is in the second, where the reviewer reads it.", h.text)
        }
    }));
    if let (Some(repo), Some(pin)) = (&own.repo, &own.pin) {
        for r in parts.iter().map(|m| &m.review).filter(|r| r.repo.as_ref() == Some(repo)) {
            if r.pin.as_ref().is_some_and(|p| !contains(repo, &pin.head, &p.head)) {
                out.push(format!("the group's own revision doesn't contain {} as it stands; merge it in and send the group a `revised`", label(r)));
            }
        }
    }
    out
}

/// The line a note sent from another layer was written about.
#[derive(serde::Deserialize, Debug, Clone)]
pub(crate) struct About {
    pub file: String,
    pub line: u32,
    #[serde(default)]
    pub content: Option<String>,
}

/// Write a note into another layer of the same stack, for something seen
/// while reading `from` that belongs to `to`: "fix this in layer 1".
///
/// It goes to that layer's log as a note on the review as a whole,
/// against that layer's revision, saying which layer it was written from
/// and, when it was about a line, which line. The agent reads it where it
/// will act on it, rather than having to work out which branch it meant.
pub(crate) fn note_to_layer(dir: &Path, from: &Path, to: &Path, text: &str, about: Option<About>) -> Result<Vec<ReviewSummary>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("a note needs some text".into());
    }
    let mut layers: Vec<ReviewSummary> = members(dir, from)?.into_iter().map(|m| m.review).collect();
    // And the group itself, which has a conversation of its own.
    let all = threshold_core::list_reviews(dir);
    layers.extend(threshold_core::group_of(&all, from).map(|(log, _)| log.clone()));
    let here = layers.iter().find(|l| l.path == from).ok_or("this review is not part of a stack or a bundle")?;
    let there = layers.iter().find(|l| l.path == to).ok_or("that review is not part of the same stack or bundle")?;
    if there.path == here.path {
        return Err("that is the review on screen; write the note here".into());
    }
    let mut out = format!("**From {}", label(here));
    if let Some(a) = &about {
        if a.file.contains('`') || a.file.contains('\n') {
            return Err("not a file path".into());
        }
        out.push_str(&format!(", on `{}:{}`", a.file, a.line));
    }
    out.push_str(":**\n\n");
    if let Some(c) = about.as_ref().and_then(|a| a.content.as_deref()).map(str::trim).filter(|c| !c.is_empty()) {
        // As code, so whatever the line says is shown and not rendered.
        let fence = if c.contains("```") { "~~~~" } else { "```" };
        out.push_str(&format!("{fence}\n{c}\n{fence}\n\n"));
    }
    out.push_str(text);
    let revision = threshold_core::current_revision(&threshold_core::read_session(&there.path));
    threshold_core::append_event(
        &there.path,
        Author::Human,
        revision,
        Body::Note { text: out, file: None, line: None, line_content: None, chapter: None, in_reply_to: None, flag: None },
    )
    .map_err(|e| format!("writing to {}: {e}", label(there)))?;
    Ok(threshold_core::list_reviews(dir))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }

    /// A repo with a three-layer stack: main, then a, b and c, each a
    /// branch on the one before, and a review per layer, pinned as
    /// Threshold would pin it.
    fn stack() -> (tempfile::TempDir, std::path::PathBuf, Vec<std::path::PathBuf>) {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["config", "user.email", "t@example.com"]);
        git(&repo, &["config", "user.name", "T"]);
        std::fs::write(repo.join("f.txt"), "zero\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-qm", "base"]);
        let dir = tmp.path().join("reviews");
        std::fs::create_dir(&dir).unwrap();
        let mut logs = Vec::new();
        let mut below = "main".to_string();
        for (i, name) in ["a", "b", "c"].iter().enumerate() {
            git(&repo, &["checkout", "-qb", name]);
            std::fs::write(repo.join(format!("{name}.txt")), format!("{name}\n")).unwrap();
            git(&repo, &["add", "."]);
            git(&repo, &["commit", "-qm", name]);
            let spec = format!("{below}...{name}");
            let log = dir.join(format!("{i}-{name}.jsonl"));
            let brief = Body::Brief { title: name.to_uppercase(), summary: "s".into(), implications: vec![], repo: Some(repo.to_str().unwrap().into()), stack: Some("abc".into()), layer: Some(i as u32 + 1), repos: Default::default() };
            threshold_core::append_event(&log, Author::Agent, Some(spec.clone()), brief).unwrap();
            pin(&repo, &log, &spec);
            logs.push(log);
            below = name.to_string();
        }
        (tmp, dir, logs)
    }

    /// Pin `log` to what `spec` names now, as Threshold's check does.
    fn pin(repo: &Path, log: &Path, spec: &str) {
        let r = repo.to_str().unwrap();
        let pin = crate::resolve_pin(r, spec).unwrap().unwrap();
        let digest = crate::diff_at(r, false, Some(spec), Some(&pin)).unwrap().digest;
        threshold_core::append_event(log, Author::Threshold, Some(spec.into()), Body::Pinned { base: pin.base, head: pin.head, digest, repos: Default::default() }).unwrap();
    }

    fn verdicts(log: &Path) -> Vec<(Verdict, Option<String>)> {
        threshold_core::read_session(log)
            .into_iter()
            .filter_map(|e| match e.body {
                Body::Verdict { verdict, digest, .. } => Some((verdict, digest)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn approving_a_stack_approves_each_undecided_layer_with_its_own_digest() {
        let (tmp, dir, logs) = stack();
        let decisions = tmp.path().join("decisions.json");
        // The middle layer was approved on its own already.
        threshold_core::append_event(&logs[1], Author::Human, None, Body::Verdict { verdict: Verdict::Approved, reason: None, digest: Some("earlier".into()), digests: Default::default() }).unwrap();
        let list = approve_all(&dir, &decisions, &logs[2], None).unwrap();
        assert!(list.iter().all(|r| r.verdict == Some(Verdict::Approved)));
        assert_eq!(verdicts(&logs[1]).len(), 1, "a layer with a verdict keeps it");
        let a = verdicts(&logs[0]);
        let c = verdicts(&logs[2]);
        assert_eq!((a.len(), c.len()), (1, 1));
        // Each digest is the one the agent checks with `git diff | shasum`.
        let repo = tmp.path().join("repo");
        let sha = |spec: &str| {
            use sha2::Digest;
            let text = Command::new("git").arg("-C").arg(&repo).args(["diff", spec]).output().unwrap().stdout;
            format!("{:x}", sha2::Sha256::digest(&text))
        };
        assert_eq!(a[0].1.as_deref(), Some(sha("main...a").as_str()));
        assert_eq!(c[0].1.as_deref(), Some(sha("b...c").as_str()));
        assert_eq!(threshold_core::load_decisions(&decisions).len(), 2);
        assert_eq!(approve_all(&dir, &decisions, &logs[0], None).unwrap_err(), "nothing here is waiting for a verdict that can be given now");
    }

    #[test]
    fn a_rejected_layer_or_an_unpinned_one_stops_the_whole_approval_before_anything_is_written() {
        let (tmp, dir, logs) = stack();
        let decisions = tmp.path().join("decisions.json");
        threshold_core::append_event(&logs[0], Author::Human, None, Body::Verdict { verdict: Verdict::Rejected, reason: Some("no".into()), digest: None, digests: Default::default() }).unwrap();
        assert!(approve_all(&dir, &decisions, &logs[1], None).is_err(), "everything builds on what was rejected");
        assert!(verdicts(&logs[1]).is_empty() && verdicts(&logs[2]).is_empty());

        let (tmp, dir, logs) = stack();
        let decisions = tmp.path().join("decisions.json");
        // The top layer was revised and not yet pinned again.
        threshold_core::append_event(&logs[2], Author::Agent, None, Body::Revised { to: "b...c".into(), note: None, restart: false }).unwrap();
        let e = approve_all(&dir, &decisions, &logs[0], None).unwrap_err();
        assert!(e.contains("Layer 3 (C) isn't pinned yet"), "{e}");
        assert!(logs.iter().all(|l| verdicts(l).is_empty()), "nothing was approved");
        assert!(!decisions.exists() || threshold_core::load_decisions(&decisions).is_empty());
    }

    #[test]
    fn a_stack_whose_layers_have_come_apart_is_said_and_not_approved() {
        let (tmp, dir, logs) = stack();
        let repo = tmp.path().join("repo");
        // A fix to the bottom layer that hasn't been merged up: the middle
        // layer, re-pinned, now sits on a commit the bottom layer no
        // longer ends at.
        git(&repo, &["checkout", "-q", "a"]);
        std::fs::write(repo.join("a.txt"), "a, fixed\n").unwrap();
        git(&repo, &["commit", "-qam", "fix a"]);
        threshold_core::append_event(&logs[0], Author::Agent, None, Body::Revised { to: "main...a".into(), note: None, restart: false }).unwrap();
        pin(&repo, &logs[0], "main...a");
        let why = apart(&members(&dir, &logs[0]).unwrap()).remove(0).text;
        assert!(why.starts_with("Layer 2 (B) isn't built on Layer 1 (A) as it stands"), "{why}");
        let e = approve_all(&dir, &tmp.path().join("d.json"), &logs[0], None).unwrap_err();
        assert_eq!(e, why);
    }

    /// A repo with a first part, two independent ones on it, and a last
    /// one on a merge of both, sent as a group with its own log.
    fn group() -> (tempfile::TempDir, PathBuf) {
        group_joined(|_, _| {}, |repo| {
            git(repo, &["merge", "-q", "--no-edit", "right"]);
        })
    }

    /// The same, with `extra` run in each part before it is committed (given
    /// its name), and `join` making the branch `last` starts from.
    fn group_joined(extra: impl Fn(&Path, &str), join: impl Fn(&Path)) -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let dir = tmp.path().join("reviews");
        std::fs::create_dir(&repo).unwrap();
        std::fs::create_dir(&dir).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["config", "user.email", "t@example.com"]);
        git(&repo, &["config", "user.name", "T"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "base"]);
        let mut part = |from: &str, name: &str| {
            git(&repo, &["checkout", "-qb", name, from]);
            std::fs::write(repo.join(name), name).unwrap();
            extra(&repo, name);
            git(&repo, &["add", "."]);
            git(&repo, &["commit", "-qm", name]);
            send(&repo, &dir, name, &format!("{from}...{name}"));
        };
        part("main", "first");
        part("first", "left");
        part("first", "right");
        git(&repo, &["checkout", "-qb", "both", "left"]);
        join(&repo);
        part("both", "last");
        send(&repo, &dir, "whole", "main...last");
        let shape: Body = serde_json::from_str(r#"{"kind":"group","stack":["first.jsonl",{"title":"Two","bundle":["left.jsonl","right.jsonl"]},"last.jsonl"]}"#).unwrap();
        threshold_core::append_event(&dir.join("whole.jsonl"), Author::Agent, None, shape).unwrap();
        (tmp, dir)
    }

    fn send(repo: &Path, dir: &Path, name: &str, spec: &str) {
        let log = dir.join(format!("{name}.jsonl"));
        let brief = Body::Brief { title: name.into(), summary: "s".into(), implications: vec![], repo: Some(repo.to_str().unwrap().into()), stack: None, layer: None, repos: Default::default() };
        threshold_core::append_event(&log, Author::Agent, Some(spec.into()), brief).unwrap();
        pin(repo, &log, spec);
    }

    /// Two parts, one stacked on the other, `high` starting from a branch
    /// `between` that `between` makes from `low`'s head. As a group, or as
    /// an older stack of two layers.
    fn stacked_on(between: impl Fn(&Path), old_style: bool) -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let dir = tmp.path().join("reviews");
        std::fs::create_dir(&repo).unwrap();
        std::fs::create_dir(&dir).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["config", "user.email", "t@example.com"]);
        git(&repo, &["config", "user.name", "T"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "base"]);
        let send_as = |name: &str, spec: &str, layer: u32| {
            if !old_style {
                return send(&repo, &dir, name, spec);
            }
            let log = dir.join(format!("{name}.jsonl"));
            let brief = Body::Brief { title: name.into(), summary: "s".into(), implications: vec![], repo: Some(repo.to_str().unwrap().into()), stack: Some("lh".into()), layer: Some(layer), repos: Default::default() };
            threshold_core::append_event(&log, Author::Agent, Some(spec.into()), brief).unwrap();
            pin(&repo, &log, spec);
        };
        git(&repo, &["checkout", "-qb", "low", "main"]);
        std::fs::write(repo.join("low"), "low\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-qm", "low"]);
        send_as("low", "main...low", 1);
        git(&repo, &["checkout", "-qb", "between", "low"]);
        between(&repo);
        git(&repo, &["checkout", "-qb", "high", "between"]);
        std::fs::write(repo.join("high"), "high\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-qm", "high"]);
        send_as("high", "between...high", 2);
        if !old_style {
            send(&repo, &dir, "whole", "main...high");
            let shape: Body = serde_json::from_str(r#"{"kind":"group","stack":["low.jsonl","high.jsonl"]}"#).unwrap();
            threshold_core::append_event(&dir.join("whole.jsonl"), Author::Agent, None, shape).unwrap();
        }
        (tmp, dir)
    }

    /// A commit made between the two parts, on the branch the upper one
    /// starts from.
    fn a_fix_between(repo: &Path) {
        std::fs::write(repo.join("fix"), "made between the parts\n").unwrap();
        git(repo, &["add", "."]);
        git(repo, &["commit", "-qm", "a fix in between"]);
    }

    #[test]
    fn a_part_stacked_straight_on_the_one_below_hides_nothing() {
        for old_style in [false, true] {
            let (_tmp, dir) = stacked_on(|_| {}, old_style);
            assert!(hidden(&members(&dir, &dir.join("high.jsonl")).unwrap()).is_empty());
        }
    }

    #[test]
    fn commits_between_two_stacked_parts_are_said_and_can_be_read() {
        let (tmp, dir) = stacked_on(a_fix_between, false);
        let at = |n: &str| dir.join(format!("{n}.jsonl"));
        let all = members(&dir, &at("whole")).unwrap();
        assert!(apart(&all).is_empty(), "the part below is all there");
        let found = hidden(&all);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].part, at("high"));
        assert!(found[0].stacked && !found[0].conflicted);
        assert_eq!(found[0].text, "“high” doesn't start where “low” ends: a commit in between is in neither part's diff.");
        assert_eq!(found[0].commits.len(), 1);
        assert!(found[0].commits[0].ends_with(" a fix in between"), "{:?}", found[0].commits);
        // Exactly the commit in between, nothing of either part.
        let h = &found[0];
        let diff = crate::diff_at(&h.repo, false, None, Some(&threshold_core::Pin { base: h.merged.clone(), head: h.base.clone() })).unwrap();
        let names: Vec<_> = diff.files.iter().filter_map(|f| f.new_path.clone()).collect();
        assert_eq!(names, vec!["fix".to_string()]);
        // Approve all leaves it to be read and approved on its own.
        approve_all(&dir, &tmp.path().join("d.json"), &at("whole"), None).unwrap();
        assert_eq!([verdicts(&at("low")).len(), verdicts(&at("high")).len()], [1, 0]);
        // The agent is told what to do about it.
        let told = group_problems(&dir, &at("whole"));
        assert!(told.iter().any(|p| p.contains(" a fix in between. Move it into one of the parts so the reviewer reads it: merge it into the part below and `regroup`")), "{told:?}");
    }

    #[test]
    fn commits_between_two_layers_of_an_older_stack_are_code_in_no_part_not_apart() {
        let (tmp, dir) = stacked_on(a_fix_between, true);
        let high = dir.join("high.jsonl");
        let all = members(&dir, &high).unwrap();
        assert!(apart(&all).is_empty(), "{:?}", apart(&all));
        let found = hidden(&all);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].text.starts_with("Layer 2 (high) doesn't start where Layer 1 (low) ends: a commit in between"), "{}", found[0].text);
        approve_all(&dir, &tmp.path().join("d.json"), &high, None).unwrap();
        assert_eq!([verdicts(&dir.join("low.jsonl")).len(), verdicts(&high).len()], [1, 0]);
    }

    #[test]
    fn main_merged_in_between_two_stacked_parts_is_not_code_in_no_part() {
        let (_tmp, dir) = stacked_on(
            |repo| {
                git(repo, &["checkout", "-q", "main"]);
                std::fs::write(repo.join("hotfix"), "fixed on main\n").unwrap();
                git(repo, &["add", "."]);
                git(repo, &["commit", "-qm", "hotfix"]);
                git(repo, &["checkout", "-q", "between"]);
                git(repo, &["merge", "-q", "--no-edit", "main"]);
            },
            false,
        );
        assert!(hidden(&members(&dir, &dir.join("whole.jsonl")).unwrap()).is_empty());
    }

    /// Main gets a hotfix after everything was sent, and it's merged into
    /// the branch between the parts.
    fn main_moved_after_and_merged_between(repo: &Path) {
        git(repo, &["checkout", "-q", "main"]);
        std::fs::write(repo.join("hotfix"), "fixed on main\n").unwrap();
        git(repo, &["add", "."]);
        git(repo, &["commit", "-qm", "hotfix"]);
        git(repo, &["checkout", "-q", "between"]);
        git(repo, &["merge", "-q", "--no-edit", "main"]);
    }

    #[test]
    fn main_merged_in_between_after_the_stack_was_sent_is_not_code_in_no_part() {
        for old_style in [false, true] {
            // Sent first, with nothing between; main moves and is merged
            // in, and the upper part is pinned again on that.
            let (tmp, dir) = stacked_on(|_| {}, old_style);
            let repo = tmp.path().join("repo");
            main_moved_after_and_merged_between(&repo);
            git(&repo, &["checkout", "-q", "high"]);
            git(&repo, &["merge", "-q", "--no-edit", "between"]);
            let high = dir.join("high.jsonl");
            threshold_core::append_event(&high, Author::Agent, None, Body::Revised { to: "between...high".into(), note: None, restart: false }).unwrap();
            pin(&repo, &high, "between...high");
            let found = hidden(&members(&dir, &high).unwrap());
            assert!(found.is_empty(), "old style {old_style}: {found:?}");
        }
    }

    #[test]
    fn only_a_merge_with_edits_in_between_is_still_named() {
        let (_tmp, dir) = stacked_on(
            |repo| {
                git(repo, &["checkout", "-q", "main"]);
                git(repo, &["checkout", "-q", "between"]);
                git(repo, &["merge", "-q", "--no-edit", "--no-ff", "--no-commit", "main"]);
                std::fs::write(repo.join("glue"), "edited in the merge\n").unwrap();
                git(repo, &["add", "."]);
                git(repo, &["commit", "-qm", "merge main, with an edit"]);
            },
            false,
        );
        let found = hidden(&members(&dir, &dir.join("whole.jsonl")).unwrap());
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].commits.iter().any(|c| c.ends_with("merge main, with an edit")), "{:?}", found[0].commits);
    }

    #[test]
    fn many_commits_in_between_are_named_up_to_a_few() {
        let (_tmp, dir) = stacked_on(
            |repo| {
                for i in 0..8 {
                    std::fs::write(repo.join(format!("fix{i}")), "x\n").unwrap();
                    git(repo, &["add", "."]);
                    git(repo, &["commit", "-qm", &format!("fix {i}")]);
                }
            },
            false,
        );
        let found = hidden(&members(&dir, &dir.join("whole.jsonl")).unwrap());
        assert!(found[0].text.contains("8 commits in between are in neither"), "{}", found[0].text);
        assert_eq!(found[0].commits.len(), BETWEEN_SHOWN);
        assert_eq!(found[0].commits.last().unwrap(), "and 4 more");
    }

    #[test]
    fn a_branch_nobody_reviewed_merged_in_between_two_stacked_parts_is_code_in_no_part() {
        let (_tmp, dir) = stacked_on(
            |repo| {
                git(repo, &["checkout", "-qb", "stray", "main"]);
                std::fs::write(repo.join("stray"), "never reviewed\n").unwrap();
                git(repo, &["add", "."]);
                git(repo, &["commit", "-qm", "stray"]);
                git(repo, &["checkout", "-q", "between"]);
                git(repo, &["merge", "-q", "--no-edit", "stray"]);
            },
            false,
        );
        let found = hidden(&members(&dir, &dir.join("whole.jsonl")).unwrap());
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].stacked);
    }

    #[test]
    fn a_join_git_made_by_itself_hides_nothing() {
        let (_tmp, dir) = group();
        let at = |n: &str| dir.join(format!("{n}.jsonl"));
        assert!(hidden(&members(&dir, &at("whole")).unwrap()).is_empty());
    }

    #[test]
    fn code_written_in_the_join_is_said_and_can_be_read() {
        let (tmp, dir) = group_joined(|_, _| {}, |repo| {
            git(repo, &["merge", "-q", "--no-edit", "--no-commit", "right"]);
            std::fs::write(repo.join("glue.txt"), "written by hand in the merge\n").unwrap();
            git(repo, &["add", "."]);
            git(repo, &["commit", "-qm", "merge right, with glue"]);
        });
        let at = |n: &str| dir.join(format!("{n}.jsonl"));
        let found = hidden(&members(&dir, &at("whole")).unwrap());
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].part, at("last"));
        assert!(!found[0].conflicted);
        assert!(found[0].text.starts_with("“last” starts from a merge of “left” and “right” that isn't what git makes"), "{}", found[0].text);
        // Approving everything at once leaves it for the reviewer to read.
        approve_all(&dir, &tmp.path().join("d.json"), &at("whole"), None).unwrap();
        let got: Vec<usize> = ["first", "left", "right", "last"].iter().map(|n| verdicts(&at(n)).len()).collect();
        assert_eq!(got, [1, 1, 1, 0]);
        let e = approve_all(&dir, &tmp.path().join("d.json"), &at("whole"), None).unwrap_err();
        assert!(e.contains("approve the part on its own"), "{e}");
        // The agent is told too.
        assert!(group_problems(&dir, &at("whole")).iter().any(|p| p.contains("Stack one part on the other")));
        // And the reviewer can read exactly that code.
        let h = &found[0];
        let diff = crate::diff_at(&h.repo, false, None, Some(&threshold_core::Pin { base: h.merged.clone(), head: h.base.clone() })).unwrap();
        let names: Vec<_> = diff.files.iter().filter_map(|f| f.new_path.clone()).collect();
        assert_eq!(names, vec!["glue.txt".to_string()]);
        let _ = tmp;
    }

    #[test]
    fn main_merged_into_the_join_is_not_code_in_no_part() {
        let (_tmp, dir) = group_joined(|_, _| {}, |repo| {
            // A fix lands on main meanwhile, and the join takes it in.
            git(repo, &["checkout", "-q", "main"]);
            std::fs::write(repo.join("hotfix"), "fixed on main\n").unwrap();
            git(repo, &["add", "."]);
            git(repo, &["commit", "-qm", "hotfix"]);
            git(repo, &["checkout", "-q", "both"]);
            git(repo, &["merge", "-q", "--no-edit", "right"]);
            git(repo, &["merge", "-q", "--no-edit", "main"]);
        });
        let at = |n: &str| dir.join(format!("{n}.jsonl"));
        assert!(hidden(&members(&dir, &at("whole")).unwrap()).is_empty());
    }

    #[test]
    fn a_join_begun_from_a_newer_main_is_not_code_in_no_part() {
        let (_tmp, dir) = group_joined(|_, _| {}, |repo| {
            git(repo, &["checkout", "-q", "main"]);
            std::fs::write(repo.join("hotfix"), "fixed on main\n").unwrap();
            git(repo, &["add", "."]);
            git(repo, &["commit", "-qm", "hotfix"]);
            git(repo, &["branch", "-qD", "both"]);
            git(repo, &["checkout", "-qb", "both", "main"]);
            git(repo, &["merge", "-q", "--no-edit", "left", "right"]);
        });
        let at = |n: &str| dir.join(format!("{n}.jsonl"));
        assert!(hidden(&members(&dir, &at("whole")).unwrap()).is_empty());
    }

    #[test]
    fn a_branch_merged_alongside_the_parts_is_found_with_no_identity_configured() {
        let (_tmp, dir) = group_joined(|_, _| {}, |repo| {
            git(repo, &["checkout", "-qb", "mid", "first"]);
            std::fs::write(repo.join("mid"), "mid\n").unwrap();
            git(repo, &["add", "."]);
            git(repo, &["commit", "-qm", "mid"]);
            git(repo, &["checkout", "-q", "both"]);
            git(repo, &["merge", "-q", "--no-edit", "right", "mid"]);
            git(repo, &["config", "--unset", "user.name"]);
            git(repo, &["config", "--unset", "user.email"]);
        });
        let at = |n: &str| dir.join(format!("{n}.jsonl"));
        // mid isn't a part, and isn't on main: code in no part, found
        // with no git identity configured.
        let found = hidden(&members(&dir, &at("whole")).unwrap());
        assert_eq!(found.len(), 1, "{found:?}");
    }

    #[test]
    fn a_branch_nobody_reviewed_merged_into_the_join_is_code_in_no_part() {
        let (_tmp, dir) = group_joined(|_, _| {}, |repo| {
            git(repo, &["checkout", "-qb", "stray", "first"]);
            std::fs::write(repo.join("stray"), "never reviewed\n").unwrap();
            git(repo, &["add", "."]);
            git(repo, &["commit", "-qm", "stray"]);
            git(repo, &["checkout", "-q", "both"]);
            git(repo, &["merge", "-q", "--no-edit", "right"]);
            git(repo, &["merge", "-q", "--no-edit", "stray"]);
        });
        let at = |n: &str| dir.join(format!("{n}.jsonl"));
        assert_eq!(hidden(&members(&dir, &at("whole")).unwrap()).len(), 1);
    }

    #[test]
    fn a_conflict_fitted_together_by_hand_is_said_as_one() {
        let (_tmp, dir) = group_joined(
            |repo, name| {
                if name == "left" || name == "right" {
                    std::fs::write(repo.join("shared"), format!("{name}\n")).unwrap();
                }
            },
            |repo| {
                // Both sides wrote a file of the same name: git can't merge it.
                let _ = Command::new("git").arg("-C").arg(repo).args(["merge", "-q", "--no-edit", "right"]).output();
                std::fs::write(repo.join("shared"), "both, by hand\n").unwrap();
                git(repo, &["add", "."]);
                git(repo, &["commit", "-qm", "merge right, by hand"]);
            },
        );
        let at = |n: &str| dir.join(format!("{n}.jsonl"));
        let found = hidden(&members(&dir, &at("whole")).unwrap());
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].conflicted);
        assert!(found[0].text.contains("which git can't make by itself"), "{}", found[0].text);
    }

    #[test]
    fn a_rejected_part_holds_back_only_what_builds_on_it() {
        let (tmp, dir) = group();
        let at = |n: &str| dir.join(format!("{n}.jsonl"));
        assert_eq!(group_problems(&dir, &at("whole")), Vec::<String>::new());
        threshold_core::append_event(&at("left"), Author::Human, None, Body::Verdict { verdict: Verdict::Rejected, reason: Some("no".into()), digest: None, digests: Default::default() }).unwrap();
        approve_all(&dir, &tmp.path().join("d.json"), &at("whole"), None).unwrap();
        let got: Vec<usize> = ["first", "left", "right", "last", "whole"].iter().map(|n| verdicts(&at(n)).len()).collect();
        assert_eq!(got, [1, 1, 1, 0, 0], "last waits for left, and the group has no verdict of its own");
    }

    #[test]
    fn only_the_parts_asked_for_are_approved() {
        let (tmp, dir) = group();
        let at = |n: &str| dir.join(format!("{n}.jsonl"));
        approve_all(&dir, &tmp.path().join("d.json"), &at("first"), Some(&[at("left"), at("right")])).unwrap();
        let got: Vec<usize> = ["first", "left", "right", "last"].iter().map(|n| verdicts(&at(n)).len()).collect();
        assert_eq!(got, [0, 1, 1, 0]);
    }

    #[test]
    fn a_part_changed_and_not_merged_on_is_said_for_each_that_misses_it() {
        let (tmp, dir) = group();
        let at = |n: &str| dir.join(format!("{n}.jsonl"));
        let repo = tmp.path().join("repo");
        git(&repo, &["checkout", "-q", "right"]);
        std::fs::write(repo.join("right"), "fixed").unwrap();
        git(&repo, &["commit", "-qam", "fix"]);
        threshold_core::append_event(&at("right"), Author::Agent, None, Body::Revised { to: "first...right".into(), note: None, restart: false }).unwrap();
        pin(&repo, &at("right"), "first...right");
        let said = group_problems(&dir, &at("whole"));
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said[0].starts_with("“last” isn't built on “right”"), "not left, which doesn't build on it: {said:?}");
        assert!(said[1].contains("own revision doesn't contain “right”"));
        assert!(approve_all(&dir, &tmp.path().join("d.json"), &at("whole"), None).is_err());
    }

    #[test]
    fn a_part_that_landed_squashed_does_not_hold_up_the_rest() {
        let (tmp, dir) = group();
        let at = |n: &str| dir.join(format!("{n}.jsonl"));
        let repo = tmp.path().join("repo");
        let d = tmp.path().join("d.json");
        approve_all(&dir, &d, &at("whole"), Some(&[at("first")])).unwrap();
        git(&repo, &["checkout", "-q", "main"]);
        git(&repo, &["merge", "-q", "--squash", "first"]);
        git(&repo, &["commit", "-qm", "first, squashed"]);
        git(&repo, &["checkout", "-q", "left"]);
        git(&repo, &["rebase", "-q", "--onto", "main", "first", "left"]);
        threshold_core::append_event(&at("left"), Author::Agent, None, Body::Revised { to: "main...left".into(), note: None, restart: false }).unwrap();
        pin(&repo, &at("left"), "main...left");
        // `last` is on the old left, which only matters for `last`.
        assert!(approve_all(&dir, &d, &at("whole"), Some(&[at("last")])).is_err());
        approve_all(&dir, &d, &at("whole"), Some(&[at("left"), at("right")])).unwrap();
        assert_eq!(verdicts(&at("left")).len(), 1);
    }

    #[test]
    fn a_note_for_another_layer_lands_in_that_layers_log_saying_where_it_came_from() {
        let (_tmp, dir, logs) = stack();
        let about = About { file: "c.txt".into(), line: 1, content: Some("c".into()) };
        note_to_layer(&dir, &logs[2], &logs[0], "Fix this in layer 1, please.", Some(about)).unwrap();
        let note = threshold_core::read_session(&logs[0]).into_iter().last().unwrap();
        assert_eq!(note.from, Author::Human);
        assert_eq!(note.revision.as_deref(), Some("main...a"), "against the layer it was sent to");
        match note.body {
            Body::Note { text, file, line, .. } => {
                assert_eq!((file, line), (None, None), "a note on the review as a whole");
                assert_eq!(text, "**From Layer 3 (C), on `c.txt:1`:**\n\n```\nc\n```\n\nFix this in layer 1, please.");
            }
            other => panic!("{other:?}"),
        }
        assert!(threshold_core::read_session(&logs[2]).iter().all(|e| !matches!(e.body, Body::Note { .. })), "nothing on the layer it was written from");

        // Not to itself, not outside the stack, and not empty.
        assert!(note_to_layer(&dir, &logs[2], &logs[2], "x", None).is_err());
        assert!(note_to_layer(&dir, &logs[2], &dir.join("nope.jsonl"), "x", None).is_err());
        assert!(note_to_layer(&dir, &logs[2], &logs[1], "  ", None).is_err());
        let plain = note_to_layer(&dir, &logs[0], &logs[1], "Leave it; layer 2 rewrites it.", None);
        assert!(plain.is_ok());
        let last = threshold_core::read_session(&logs[1]).into_iter().last().unwrap();
        assert!(matches!(last.body, Body::Note { ref text, .. } if text == "**From Layer 1 (A):**\n\nLeave it; layer 2 rewrites it."));
    }
}
