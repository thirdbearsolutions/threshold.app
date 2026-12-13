//! Reviewing a stack: one review per layer, read as one sequence.
//!
//! A stack of PRs, each on the one below, arrives as one review per layer
//! whose briefs share a `stack` name and number their `layer`. Each layer
//! keeps everything a review has (its pin, narrative, flags, threads and
//! verdict with its own digest), so nothing about a single review changes
//! and an older Threshold still shows every layer. What is here is what
//! only makes sense across layers: approving the lot, and a note written
//! while reading one layer that belongs on another.

use std::path::Path;

use threshold_core::{Author, Body, ReviewSummary, Verdict};

/// A layer as the reviewer knows it: "Layer 2 (Frontend)".
fn label(r: &ReviewSummary) -> String {
    match r.layer {
        Some(n) => format!("Layer {n} ({})", r.title),
        None => r.title.clone(),
    }
}

/// The layers of the stack `review` is in, or why there are none.
fn layers_of(dir: &Path, review: &Path) -> Result<Vec<ReviewSummary>, String> {
    let layers = threshold_core::stack_of(&threshold_core::list_reviews(dir), review);
    if layers.is_empty() {
        return Err("this review is not a layer of a stack".into());
    }
    Ok(layers)
}

/// Where a stack is not built layer on layer: each layer's base should be
/// the head of the layer below, as pinned. Says which, in words, or
/// nothing when every pinned pair lines up.
pub(crate) fn broken_link(layers: &[ReviewSummary]) -> Option<String> {
    layers.windows(2).find_map(|w| {
        let (below, above) = (&w[0], &w[1]);
        match (&below.pin, &above.pin) {
            (Some(b), Some(a)) if a.base != b.head => Some(format!(
                "{} isn't built on {} as it stands: its base is {}, and {} ends at {}. Merge the lower layer up and have the agent restack.",
                label(above),
                label(below),
                &a.base[..a.base.len().min(8)],
                label(below),
                &b.head[..b.head.len().min(8)],
            )),
            _ => None,
        }
    })
}

/// Approve every layer of the stack `review` is in that has no verdict
/// yet, each with the digest of its own pinned diff.
///
/// Everything is checked before anything is written, so it never leaves
/// half a stack approved: a rejected layer, a layer not yet pinned, and a
/// stack whose layers don't sit on one another each stop it, saying why.
/// The reviewer can still decide those layers one by one.
pub(crate) fn approve_all(dir: &Path, decisions: &Path, review: &Path) -> Result<Vec<ReviewSummary>, String> {
    let layers = layers_of(dir, review)?;
    if let Some(r) = layers.iter().find(|l| l.verdict == Some(Verdict::Rejected)) {
        return Err(format!("{} was rejected, so the stack can't be approved as a whole. Approve the other layers one by one if you mean to.", label(r)));
    }
    if let Some(why) = broken_link(&layers) {
        return Err(why);
    }
    let mut plan = Vec::new();
    // A layer the reviewer archived is theirs to bring back, not to
    // approve in passing.
    for l in layers.iter().filter(|l| l.verdict.is_none() && !l.archived) {
        let Some(pin) = &l.pin else {
            return Err(format!(
                "{} isn't pinned yet, so there is no fixed diff to approve. Threshold pins a review a few seconds after it stops changing; try again in a moment.",
                label(l)
            ));
        };
        let repo = crate::repo_of(&l.path).ok_or_else(|| format!("{} names no repo", label(l)))?;
        let diff = crate::diff_at(&repo, false, l.revision.as_deref(), Some(pin)).map_err(|e| format!("{}: {e}", label(l)))?;
        plan.push((l.path.clone(), l.revision.clone(), diff));
    }
    if plan.is_empty() {
        return Err("every layer already has a verdict".into());
    }
    let n = layers.len();
    for (path, revision, diff) in plan {
        crate::record_verdict(
            decisions,
            Some(&path),
            revision,
            diff.summary,
            Verdict::Approved,
            Some(format!("Approved with the whole stack ({n} layers).")),
            diff.source,
            Some(diff.digest),
        )?;
    }
    Ok(threshold_core::list_reviews(dir))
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
    let layers = layers_of(dir, from)?;
    let here = layers.iter().find(|l| l.path == from).ok_or("this review is not a layer of a stack")?;
    let there = layers.iter().find(|l| l.path == to).ok_or("that review is not a layer of this stack")?;
    if there.path == here.path {
        return Err("that is the layer on screen; write the note here".into());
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
        let list = approve_all(&dir, &decisions, &logs[2]).unwrap();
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
        assert_eq!(approve_all(&dir, &decisions, &logs[0]).unwrap_err(), "every layer already has a verdict");
    }

    #[test]
    fn a_rejected_layer_or_an_unpinned_one_stops_the_whole_approval_before_anything_is_written() {
        let (tmp, dir, logs) = stack();
        let decisions = tmp.path().join("decisions.json");
        threshold_core::append_event(&logs[0], Author::Human, None, Body::Verdict { verdict: Verdict::Rejected, reason: Some("no".into()), digest: None, digests: Default::default() }).unwrap();
        let e = approve_all(&dir, &decisions, &logs[1]).unwrap_err();
        assert!(e.contains("Layer 1 (A) was rejected"), "{e}");
        assert!(verdicts(&logs[1]).is_empty() && verdicts(&logs[2]).is_empty());

        let (tmp, dir, logs) = stack();
        let decisions = tmp.path().join("decisions.json");
        // The top layer was revised and not yet pinned again.
        threshold_core::append_event(&logs[2], Author::Agent, None, Body::Revised { to: "b...c".into(), note: None, restart: false }).unwrap();
        let e = approve_all(&dir, &decisions, &logs[0]).unwrap_err();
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
        let all = threshold_core::list_reviews(&dir);
        let why = broken_link(&threshold_core::stack_of(&all, &logs[0])).unwrap();
        assert!(why.starts_with("Layer 2 (B) isn't built on Layer 1 (A) as it stands"), "{why}");
        let e = approve_all(&dir, &tmp.path().join("d.json"), &logs[0]).unwrap_err();
        assert_eq!(e, why);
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
