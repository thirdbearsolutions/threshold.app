//! Rebundling a diff into a narrative: named chapters of hunks, in the
//! order that makes the change comprehensible rather than the order the
//! filesystem imposes.
//!
//! # Why coverage is the whole point
//!
//! A narrative is the *agent's claim* about a change; the file view is the
//! *ground truth*. Those are not the same kind of thing, and conflating
//! them is dangerous in one specific way: if nine hunks are grouped into
//! three tidy chapters and the tenth is quietly left out, the reviewer
//! reads a coherent story and approves a change they never saw. Nothing
//! about that looks like a failure from their side.
//!
//! So this module's real job is not grouping — it is *auditing* the
//! grouping. [`coverage`] reports what a bundle claims, what it misses,
//! and what it claims that does not exist, so the UI can show all three
//! rather than only the tidy story.

use serde::{Deserialize, Serialize};

use crate::diff::DiffFile;

/// A reference to one hunk of one file, or to part of one.
///
/// A hunk header (`@@ -1,2 +3,4 @@ ...`) is unique within a file for a
/// given revision and is already parsed, so it serves as the identifier
/// without inventing one and without depending on positional indexes that
/// shift the moment anything is reordered.
///
/// `lines` narrows the reference to the changes at new-file lines
/// `[first, last]`, inclusive, so two unrelated changes git put in one
/// hunk can sit in the chapters they belong to. A removed line is at the
/// new-file line it sat just above (see [`change_positions`]).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct HunkRef {
    pub file: String,
    pub header: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<[u32; 2]>,
}

impl HunkRef {
    /// The whole hunk.
    pub fn whole(file: impl Into<String>, header: impl Into<String>) -> Self {
        HunkRef { file: file.into(), header: header.into(), lines: None }
    }

    fn same_hunk(&self, other: &HunkRef) -> bool {
        self.file == other.file && self.header == other.header
    }

    /// Whether the change at new-file position `at` is one this names.
    fn takes(&self, at: u32) -> bool {
        self.lines.is_none_or(|[a, b]| a <= at && at <= b)
    }
}

/// Where each added or removed line of a hunk is, in order: its new-file
/// line number, or for a removed line, the number of the new-file line it
/// sat just above. That is the line a reader sees the removal next to.
pub fn change_positions(hunk: &crate::diff::Hunk) -> Vec<u32> {
    use crate::diff::LineKind;
    let mut n = crate::diff::new_start(&hunk.header);
    let mut out = Vec::new();
    for line in &hunk.lines {
        match line.kind {
            LineKind::Removed => out.push(n),
            LineKind::Added => {
                out.push(n);
                n += 1;
            }
            LineKind::Context => n += 1,
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Chapter {
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub hunks: Vec<HunkRef>,
}

/// What a bundle claims, measured against the diff actually under review.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Coverage {
    /// Hunks in the diff every change of which some chapter claims, whole
    /// or in slices.
    pub claimed: usize,
    /// Every hunk in the diff.
    pub total: usize,
    /// In the diff, claimed by nobody. These must be shown, not hidden:
    /// an omitted hunk is the failure this module exists to prevent.
    pub unbundled: Vec<HunkRef>,
    /// Claimed by a chapter but absent from the diff — the narrative is
    /// describing a different revision, so nothing in it can be trusted
    /// to line up.
    pub phantom: Vec<HunkRef>,
}

impl Coverage {
    /// Whether the narrative accounts for the diff exactly.
    pub fn is_complete(&self) -> bool {
        self.unbundled.is_empty() && self.phantom.is_empty()
    }
}

/// Whether new-file line `line` of `file` is in a hunk that `refs` (one
/// chapter's) takes only in parts, none of which shows that line: the
/// line belongs to another chapter's part. A part shows its changes and
/// up to three unchanged lines either side. Lines outside any hunk, and
/// hunks the chapter takes whole or not at all, are not this function's
/// business, so a chapter's tallies stay by file as before.
pub fn in_another_part(files: &[DiffFile], refs: &[HunkRef], file: &str, line: u32) -> bool {
    let Some(f) = files.iter().find(|f| f.new_path.as_deref().or(f.old_path.as_deref()) == Some(file)) else {
        return false;
    };
    for hunk in &f.hunks {
        let start = crate::diff::new_start(&hunk.header);
        let len = hunk.lines.iter().filter(|l| l.kind != crate::diff::LineKind::Removed).count() as u32;
        if line < start || line >= start + len {
            continue;
        }
        let mine: Vec<&HunkRef> = refs.iter().filter(|r| r.file == file && r.header == hunk.header).collect();
        if mine.is_empty() || mine.iter().any(|r| r.lines.is_none()) {
            return false;
        }
        return !mine.iter().any(|r| r.lines.is_some_and(|[a, b]| a.saturating_sub(3) <= line && line <= b + 3));
    }
    false
}

/// Every hunk in `files`, in diff order.
pub fn hunk_refs(files: &[DiffFile]) -> Vec<HunkRef> {
    hunks_of(files).into_iter().map(|(r, _)| r).collect()
}

fn hunks_of(files: &[DiffFile]) -> Vec<(HunkRef, &crate::diff::Hunk)> {
    files
        .iter()
        .flat_map(|f| {
            // A deleted file has no new_path; fall back so its hunks are
            // still addressable rather than silently unreferenceable.
            let path = f.new_path.clone().or_else(|| f.old_path.clone()).unwrap_or_default();
            f.hunks.iter().map(move |h| (HunkRef::whole(path.clone(), h.header.clone()), h))
        })
        .collect()
}

/// Audit `chapters` against the diff, line by line: a hunk is claimed
/// once every change in it is, whether by one reference to the whole hunk
/// or by slices of it in several chapters.
pub fn coverage(files: &[DiffFile], chapters: &[Chapter]) -> Coverage {
    let actual = hunks_of(files);
    let claimed: Vec<&HunkRef> = chapters.iter().flat_map(|c| c.hunks.iter()).collect();

    let mut unbundled = Vec::new();
    let mut whole = 0;
    for (hunk, body) in &actual {
        let refs: Vec<&&HunkRef> = claimed.iter().filter(|r| r.same_hunk(hunk)).collect();
        let at = change_positions(body);
        let left: Vec<u32> = at.iter().copied().filter(|&p| !refs.iter().any(|r| r.takes(p))).collect();
        if refs.is_empty() || (left.len() == at.len() && !at.is_empty()) {
            // Nobody claims any of it: name the hunk, as before slices.
            unbundled.push(hunk.clone());
        } else if left.is_empty() {
            whole += 1;
        } else {
            // What the slices leave, as slices of its own: each run of
            // unclaimed changes, from its first position to its last.
            let mut run: Option<[u32; 2]> = None;
            for &p in &at {
                if left.contains(&p) {
                    run = Some(match run {
                        Some([a, _]) => [a, p],
                        None => [p, p],
                    });
                } else if let Some(r) = run.take() {
                    unbundled.push(HunkRef { lines: Some(r), ..hunk.clone() });
                }
            }
            if let Some(r) = run {
                unbundled.push(HunkRef { lines: Some(r), ..hunk.clone() });
            }
        }
    }

    // Claimed but not in the diff: a hunk that isn't there, or a slice
    // that names none of its hunk's changes. Either way the narrative is
    // describing a different revision.
    let phantom: Vec<HunkRef> = claimed
        .iter()
        .filter(|r| match actual.iter().find(|(h, _)| r.same_hunk(h)) {
            None => true,
            Some((_, body)) => match r.lines {
                None => false,
                Some([a, b]) => a > b || !change_positions(body).iter().any(|&p| r.takes(p)),
            },
        })
        .map(|h| (*h).clone())
        // A chapter listing the same missing hunk twice is one problem,
        // not two.
        .fold(Vec::new(), |mut acc, h| {
            if !acc.contains(&h) {
                acc.push(h);
            }
            acc
        });

    Coverage { claimed: whole, total: actual.len(), unbundled, phantom }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::parse_unified_diff;

    const DIFF: &str = "\
diff --git a/a.rs b/a.rs
index 1..2 100644
--- a/a.rs
+++ b/a.rs
@@ -1,2 +1,3 @@
 one
+two
 three
@@ -10,2 +11,3 @@
 ten
+eleven
 twelve
diff --git a/b.rs b/b.rs
index 3..4 100644
--- a/b.rs
+++ b/b.rs
@@ -5,2 +5,3 @@
 five
+six
 seven
";

    fn files() -> Vec<DiffFile> {
        parse_unified_diff(DIFF)
    }

    fn href(file: &str, header: &str) -> HunkRef {
        HunkRef::whole(file, header)
    }

    #[test]
    fn every_hunk_in_the_diff_is_addressable() {
        let refs = hunk_refs(&files());
        assert_eq!(refs.len(), 3);
        assert_eq!(refs[0].file, "a.rs");
        assert_eq!(refs[2].file, "b.rs");
    }

    #[test]
    fn a_bundle_covering_everything_reports_complete() {
        let f = files();
        let all = hunk_refs(&f);
        let chapters = vec![
            Chapter { title: "first".into(), summary: String::new(), hunks: vec![all[0].clone(), all[1].clone()] },
            Chapter { title: "second".into(), summary: String::new(), hunks: vec![all[2].clone()] },
        ];
        let c = coverage(&f, &chapters);
        assert_eq!((c.claimed, c.total), (3, 3));
        assert!(c.is_complete());
    }

    #[test]
    fn an_omitted_hunk_is_reported_rather_than_disappearing() {
        // The failure this module exists to prevent: a tidy narrative that
        // quietly leaves something out, so the reviewer approves a change
        // they were never shown.
        let f = files();
        let all = hunk_refs(&f);
        let chapters = vec![Chapter { title: "only some".into(), summary: String::new(), hunks: vec![all[0].clone()] }];
        let c = coverage(&f, &chapters);
        assert_eq!((c.claimed, c.total), (1, 3));
        assert!(!c.is_complete());
        assert_eq!(c.unbundled, vec![all[1].clone(), all[2].clone()]);
    }

    #[test]
    fn an_empty_bundle_leaves_the_entire_diff_unbundled() {
        // Not "complete because nothing was claimed".
        let f = files();
        let c = coverage(&f, &[]);
        assert_eq!((c.claimed, c.total), (0, 3));
        assert_eq!(c.unbundled.len(), 3);
        assert!(!c.is_complete());
    }

    #[test]
    fn a_chapter_naming_a_hunk_that_is_not_there_is_flagged_as_phantom() {
        // Means the narrative describes a different revision, so none of
        // its groupings can be trusted to line up with what is on screen.
        let f = files();
        let all = hunk_refs(&f);
        let mut hunks = all.clone();
        hunks.push(href("a.rs", "@@ -99,1 +99,1 @@"));
        let chapters = vec![Chapter { title: "stale".into(), summary: String::new(), hunks }];
        let c = coverage(&f, &chapters);
        assert_eq!(c.claimed, 3, "the real hunks still count as claimed");
        assert_eq!(c.phantom, vec![href("a.rs", "@@ -99,1 +99,1 @@")]);
        assert!(!c.is_complete());
    }

    #[test]
    fn the_same_missing_hunk_named_twice_is_one_problem() {
        let f = files();
        let ghost = href("b.rs", "@@ -50,1 +50,1 @@");
        let chapters = vec![
            Chapter { title: "one".into(), summary: String::new(), hunks: vec![ghost.clone()] },
            Chapter { title: "two".into(), summary: String::new(), hunks: vec![ghost.clone()] },
        ];
        assert_eq!(coverage(&f, &chapters).phantom, vec![ghost]);
    }

    #[test]
    fn a_hunk_claimed_by_two_chapters_is_covered_not_double_counted() {
        // Overlapping chapters are a reasonable way to explain a change
        // that genuinely serves two purposes; the count must stay honest.
        let f = files();
        let all = hunk_refs(&f);
        let chapters = vec![
            Chapter { title: "one".into(), summary: String::new(), hunks: all.clone() },
            Chapter { title: "two".into(), summary: String::new(), hunks: vec![all[0].clone()] },
        ];
        let c = coverage(&f, &chapters);
        assert_eq!((c.claimed, c.total), (3, 3));
        assert!(c.is_complete());
    }

    /// Two unrelated changes git put in one hunk: an addition at new line 2
    /// and a rewrite at new lines 6..7 (one removed, two added).
    const ADJACENT: &str = "\
diff --git a/m.rs b/m.rs
index 1..2 100644
--- a/m.rs
+++ b/m.rs
@@ -1,6 +1,8 @@ mod m
 one
+amount
 three
 four
 five
-old state
+state a
+state b
 seven
";

    fn sliced(lines: [u32; 2]) -> HunkRef {
        HunkRef { lines: Some(lines), ..href("m.rs", "@@ -1,6 +1,8 @@ mod m") }
    }

    #[test]
    fn a_removed_line_sits_at_the_new_line_below_it() {
        let f = parse_unified_diff(ADJACENT);
        assert_eq!(change_positions(&f[0].hunks[0]), vec![2, 6, 6, 7]);
    }

    #[test]
    fn slices_in_two_chapters_cover_one_hunk() {
        let f = parse_unified_diff(ADJACENT);
        let chapters = vec![
            Chapter { title: "amounts".into(), summary: String::new(), hunks: vec![sliced([1, 3])] },
            Chapter { title: "states".into(), summary: String::new(), hunks: vec![sliced([6, 7])] },
        ];
        let c = coverage(&f, &chapters);
        assert_eq!((c.claimed, c.total), (1, 1));
        assert!(c.is_complete(), "{c:?}");
    }

    #[test]
    fn what_a_slice_leaves_is_reported_as_a_slice() {
        // The split must not let part of a hunk drop out unseen.
        let f = parse_unified_diff(ADJACENT);
        let chapters = vec![Chapter { title: "amounts".into(), summary: String::new(), hunks: vec![sliced([2, 2])] }];
        let c = coverage(&f, &chapters);
        assert_eq!((c.claimed, c.total), (0, 1));
        assert_eq!(c.unbundled, vec![sliced([6, 7])]);
        assert!(!c.is_complete());

        // A slice that only takes the removal leaves the two additions.
        let chapters = vec![Chapter { title: "x".into(), summary: String::new(), hunks: vec![sliced([1, 2]), sliced([6, 6])] }];
        assert_eq!(coverage(&f, &chapters).unbundled, vec![sliced([7, 7])]);
    }

    #[test]
    fn a_slice_with_no_changes_in_it_is_phantom() {
        let f = parse_unified_diff(ADJACENT);
        let whole = href("m.rs", "@@ -1,6 +1,8 @@ mod m");
        for bad in [sliced([3, 5]), sliced([40, 50]), sliced([7, 6])] {
            let chapters = vec![Chapter { title: "x".into(), summary: String::new(), hunks: vec![whole.clone(), bad.clone()] }];
            let c = coverage(&f, &chapters);
            assert_eq!(c.phantom, vec![bad], "the whole hunk still counts");
            assert_eq!(c.claimed, 1);
        }
    }

    #[test]
    fn a_reference_without_lines_reads_and_writes_as_before() {
        let r: HunkRef = serde_json::from_str(r#"{"file":"a.rs","header":"@@ -1 +1 @@"}"#).unwrap();
        assert_eq!(r.lines, None);
        assert_eq!(serde_json::to_string(&r).unwrap(), r#"{"file":"a.rs","header":"@@ -1 +1 @@"}"#);
        let r: HunkRef = serde_json::from_str(r#"{"file":"a.rs","header":"@@ -1 +1 @@","lines":[3,9]}"#).unwrap();
        assert_eq!(r.lines, Some([3, 9]));
    }

    #[test]
    fn a_line_in_another_chapters_part_is_not_this_chapters() {
        let f = parse_unified_diff(ADJACENT);
        let amounts = [sliced([1, 3])];
        let states = [sliced([6, 7])];
        assert!(in_another_part(&f, &amounts, "m.rs", 7), "the state line is the other part's");
        assert!(!in_another_part(&f, &states, "m.rs", 7));
        assert!(!in_another_part(&f, &amounts, "m.rs", 2));
        assert!(!in_another_part(&f, &[href("m.rs", "@@ -1,6 +1,8 @@ mod m")], "m.rs", 7), "a whole hunk takes every line");
        assert!(!in_another_part(&f, &amounts, "m.rs", 40), "outside the hunk, by file as before");
        assert!(!in_another_part(&f, &amounts, "other.rs", 7));
    }
}
