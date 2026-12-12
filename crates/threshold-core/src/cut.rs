//! Cutting a reviewed narrative into a stack of branches, one per
//! chapter.
//!
//! Chapters give a reading order over one diff. A stack of pull requests
//! needs a merge order too, and the reviewer has already said which
//! changes go together. So branch N holds the base plus exactly the
//! changes of chapters 1 to N: chapter 1's branch sits on the base, and
//! each later one on the one before. The last holds the whole reviewed
//! change, which is checked against the reviewed head; the steps before
//! it are built from git's own line numbers, which is why a diff shown
//! through a converter is refused rather than cut.
//!
//! This module decides what goes where and builds each file's content at
//! each step. It runs no git: the desktop reads the blobs and writes the
//! commits.
//!
//! Every step is built from the base, never by applying a chapter onto the
//! branch before it, so a chapter's changes always apply: two changes git
//! drew as separate hunks never share a line. What is reported instead is
//! what the reviewer would want to know before handing the stack on: a
//! change two chapters claim, a lockfile or migration split across
//! chapters, a file with nothing to split (a pure rename, a mode change),
//! and a chapter that ends up adding nothing of its own.

use serde::Serialize;

use crate::bundle::{change_positions, Chapter};
use crate::diff::{DiffFile, LineKind};

/// Something about the cut the reviewer should know. Chapter numbers are
/// 1-based, as the contents list shows them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CutProblem {
    /// Two or more chapters claim the same change. It goes in with the
    /// first of them, and the later ones show it again without adding it.
    Overlap { file: String, line: Option<u32>, chapters: Vec<usize> },
    /// A file that changes type (a file to a link, or back), whose two
    /// halves chapters put apart. Both go in with the earlier chapter.
    TypeChange { file: String, chapter: usize },
    /// A file that only makes sense whole has its changes in more than
    /// one chapter, so the earlier branches carry part of it.
    SplitWhole { file: String, why: String, chapters: Vec<usize> },
    /// A file whose change has no lines to place (a pure rename, a mode
    /// change), so no chapter names it. It goes in with chapter 1.
    Carried { file: String, why: String },
    /// A chapter none of whose changes are its own: every one is in an
    /// earlier chapter too. Its branch is an empty commit.
    Empty { chapter: usize },
}

impl CutProblem {
    /// The chapters (1-based) this problem touches, for the commit message
    /// of each.
    pub fn chapters(&self) -> Vec<usize> {
        match self {
            CutProblem::Overlap { chapters, .. } => chapters.clone(),
            // Every branch from the first part to the last holds only some.
            CutProblem::SplitWhole { chapters, .. } => (chapters[0]..=chapters[chapters.len() - 1]).collect(),
            CutProblem::TypeChange { chapter, .. } => vec![*chapter],
            CutProblem::Carried { .. } => vec![1],
            CutProblem::Empty { chapter } => vec![*chapter],
        }
    }

    /// One plain sentence, for the screen and for commit messages.
    pub fn describe(&self) -> String {
        let list = |c: &[usize]| {
            let names: Vec<String> = c.iter().map(|n| n.to_string()).collect();
            match names.len() {
                0 | 1 => names.concat(),
                n => format!("{} and {}", names[..n - 1].join(", "), names[n - 1]),
            }
        };
        match self {
            CutProblem::Overlap { file, line, chapters } => format!(
                "The change at {file}{} is in chapters {}; it goes in with chapter {}.",
                line.map(|l| format!(" line {l}")).unwrap_or_default(),
                list(chapters),
                chapters[0]
            ),
            CutProblem::TypeChange { file, chapter } => format!("{file} changes type (between a file, a link and a folder), and its parts are in different chapters; they all go in with chapter {chapter}."),
            CutProblem::SplitWhole { file, why, chapters } => format!(
                "{file} is a {why} split across chapters {}, so the branches before chapter {} hold only part of it.",
                list(chapters),
                chapters[chapters.len() - 1]
            ),
            CutProblem::Carried { file, why } => format!("{file} is a {why} with no lines for a chapter to name; it goes in with chapter 1."),
            CutProblem::Empty { chapter } => format!("Chapter {chapter} adds nothing an earlier chapter hasn't; its branch is an empty commit."),
        }
    }
}

/// One chapter's step in the stack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CutStep {
    pub title: String,
    pub summary: String,
    /// Added and removed lines this chapter brings in, its own only.
    pub added: usize,
    pub removed: usize,
    /// Files this chapter changes, its own changes only, in diff order.
    pub files: Vec<String>,
}

/// Which chapter brings in each change of a diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CutPlan {
    pub steps: Vec<CutStep>,
    pub problems: Vec<CutProblem>,
    /// For each file, each hunk, each line: the 0-based chapter whose
    /// branch first has it. `None` for context. A binary hunk has no
    /// lines; its owner is in `units`.
    #[serde(skip)]
    owners: Vec<Vec<Vec<Option<usize>>>>,
    /// For each file, each hunk: the chapter that takes it as a unit.
    /// Set for binary hunks, and for a file with no hunks at all.
    #[serde(skip)]
    units: Vec<Vec<Option<usize>>>,
    /// Files with no hunks, which chapter 1 carries.
    #[serde(skip)]
    hunkless: Vec<bool>,
}

/// What one file is at one step of the stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Side {
    /// As in the base, which may mean absent (an added file).
    Base,
    /// As in the reviewed head, which may mean absent (a deleted file).
    Head,
    /// Some of its changes and not others: content to build with
    /// [`CutPlan::partial`], at [`partial_path`].
    Partial,
}

const LOCKFILES: &[&str] = &[
    "Cargo.lock",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lockb",
    "Gemfile.lock",
    "poetry.lock",
    "Pipfile.lock",
    "uv.lock",
    "composer.lock",
    "go.sum",
    "mix.lock",
    "pubspec.lock",
    "Podfile.lock",
    "flake.lock",
];

/// Why a file only makes sense whole, if it does: a lockfile, or a
/// database migration.
pub fn whole_only(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next().unwrap_or(path);
    if LOCKFILES.contains(&name) {
        return Some("lockfile");
    }
    let dirs: Vec<&str> = path.split('/').collect();
    if dirs[..dirs.len().saturating_sub(1)].iter().any(|d| matches!(*d, "migrations" | "migrate" | "migration")) {
        return Some("migration");
    }
    None
}

fn path_of(f: &DiffFile) -> String {
    f.new_path.clone().or_else(|| f.old_path.clone()).unwrap_or_default()
}

/// Decide which chapter brings in each change.
///
/// Refuses a narrative that doesn't account for the diff exactly: a cut
/// of it would leave changes out of every branch, or name changes that
/// aren't there.
pub fn plan(files: &[DiffFile], chapters: &[Chapter]) -> Result<CutPlan, String> {
    if chapters.is_empty() {
        return Err("this review has no chapters to cut".into());
    }
    let cov = crate::bundle::coverage(files, chapters);
    if !cov.unbundled.is_empty() {
        return Err(format!(
            "{} change{} in no chapter, so no branch would hold {}",
            cov.unbundled.len(),
            if cov.unbundled.len() == 1 { " is" } else { "s are" },
            if cov.unbundled.len() == 1 { "it" } else { "them" }
        ));
    }
    if let Some(r) = cov.phantom.first() {
        // A part of a hunk that is there, but whose lines take no change,
        // is a different mistake from naming a hunk that isn't.
        let there = files.iter().any(|f| path_of(f) == r.file && f.hunks.iter().any(|h| h.header == r.header));
        return Err(match (there, r.lines) {
            (true, Some([a, b])) => {
                let i = chapters.iter().position(|c| c.hunks.contains(r)).unwrap_or(0);
                format!("Chapter {} (\"{}\") takes lines {a} to {b} of {}, and no change is there. A run of removed lines sits at one line, so it can't be split between chapters.", i + 1, chapters[i].title, r.file)
            }
            _ => "the chapters name hunks this diff doesn't have; the narrative is about another version of the change".into(),
        });
    }

    let mut problems = Vec::new();
    let mut owners: Vec<Vec<Vec<Option<usize>>>> = Vec::new();
    let mut units: Vec<Vec<Option<usize>>> = Vec::new();
    let mut hunkless = Vec::new();

    // Who brings in each change: the first chapter that claims it.
    for f in files {
        let path = path_of(f);
        let mut file_owners = Vec::new();
        let mut file_units = Vec::new();
        hunkless.push(f.hunks.is_empty());
        if f.hunks.is_empty() {
            let why = match f.status {
                crate::diff::FileStatus::Renamed => "rename",
                crate::diff::FileStatus::Added => "new empty file",
                crate::diff::FileStatus::Deleted => "deleted empty file",
                crate::diff::FileStatus::Modified => "mode change",
            };
            problems.push(CutProblem::Carried { file: path.clone(), why: why.into() });
        }
        for hunk in &f.hunks {
            let refs: Vec<(usize, &crate::bundle::HunkRef)> = chapters
                .iter()
                .enumerate()
                .flat_map(|(i, c)| c.hunks.iter().map(move |r| (i, r)))
                .filter(|(_, r)| r.file == path && r.header == hunk.header)
                .collect();
            let positions = change_positions(hunk);
            if positions.is_empty() {
                // A binary file's one hunk, taken whole.
                let claim: Vec<usize> = dedup(refs.iter().map(|(i, _)| *i).collect());
                if claim.len() > 1 {
                    problems.push(CutProblem::Overlap { file: path.clone(), line: None, chapters: claim.iter().map(|i| i + 1).collect() });
                }
                file_units.push(claim.first().copied());
                file_owners.push(vec![]);
                continue;
            }
            let mut overlap: Vec<usize> = Vec::new();
            let mut first_at: Option<u32> = None;
            let mut changes = positions.into_iter();
            let mut line_owners = Vec::new();
            for line in &hunk.lines {
                if line.kind == LineKind::Context {
                    line_owners.push(None);
                    continue;
                }
                let at = changes.next().unwrap_or(0);
                let claim: Vec<usize> = dedup(refs.iter().filter(|(_, r)| r.lines.is_none_or(|[a, b]| a <= at && at <= b)).map(|(i, _)| *i).collect());
                if claim.len() > 1 {
                    overlap.extend(&claim);
                    first_at.get_or_insert(at);
                }
                // Coverage is complete, so someone claims it.
                line_owners.push(Some(claim.first().copied().unwrap_or(0)));
            }
            if !overlap.is_empty() {
                let mut c = dedup(overlap);
                c.sort_unstable();
                problems.push(CutProblem::Overlap { file: path.clone(), line: first_at, chapters: c.iter().map(|i| i + 1).collect() });
            }
            file_owners.push(line_owners);
            file_units.push(None);
        }
        owners.push(file_owners);
        units.push(file_units);
    }

    // A path that changes type (a file becoming a link or a folder, or
    // back) is two or more entries in the diff, a deletion and an
    // addition, at the path or under it. None makes sense without the
    // others, so all go in with the earliest.
    let related = |a: &str, b: &str| a == b || b.strip_prefix(a).is_some_and(|r| r.starts_with('/')) || a.strip_prefix(b).is_some_and(|r| r.starts_with('/'));
    for i in 0..files.len() {
        let path = path_of(&files[i]);
        let same: Vec<usize> = (0..files.len()).filter(|&j| related(&path, &path_of(&files[j]))).collect();
        if same.len() < 2 || same[0] != i {
            continue;
        }
        let owned = |j: usize| owners[j].iter().flatten().flatten().copied().chain(units[j].iter().flatten().copied()).collect::<Vec<_>>();
        let Some(first) = same.iter().flat_map(|&j| owned(j)).min() else { continue };
        let split = same.iter().flat_map(|&j| owned(j)).any(|o| o != first);
        for &j in &same {
            for h in owners[j].iter_mut() {
                for o in h.iter_mut().flatten() {
                    *o = first;
                }
            }
            for u in units[j].iter_mut().flatten() {
                *u = first;
            }
        }
        if split {
            problems.push(CutProblem::TypeChange { file: path, chapter: first + 1 });
        }
    }

    // What each chapter brings in of its own.
    let mut steps: Vec<CutStep> = chapters
        .iter()
        .map(|c| CutStep { title: c.title.clone(), summary: c.summary.clone(), added: 0, removed: 0, files: vec![] })
        .collect();
    let own_file = |steps: &mut Vec<CutStep>, i: usize, path: &str| {
        if !steps[i].files.iter().any(|f| f == path) {
            steps[i].files.push(path.to_string());
        }
    };
    for (i, f) in files.iter().enumerate() {
        let path = path_of(f);
        let mut owning: Vec<usize> = Vec::new();
        if hunkless[i] {
            own_file(&mut steps, 0, &path);
        }
        for (h, hunk) in f.hunks.iter().enumerate() {
            if let Some(o) = units[i][h] {
                own_file(&mut steps, o, &path);
                owning.push(o);
            }
            for (line, o) in hunk.lines.iter().zip(&owners[i][h]) {
                let Some(o) = *o else { continue };
                if line.kind == LineKind::Added {
                    steps[o].added += 1;
                } else {
                    steps[o].removed += 1;
                }
                own_file(&mut steps, o, &path);
                owning.push(o);
            }
        }
        if let Some(why) = whole_only(&path) {
            let mut c = dedup(owning);
            c.sort_unstable();
            if c.len() > 1 {
                problems.push(CutProblem::SplitWhole { file: path.clone(), why: why.into(), chapters: c.iter().map(|i| i + 1).collect() });
            }
        }
    }

    for (i, s) in steps.iter().enumerate() {
        if s.files.is_empty() {
            problems.push(CutProblem::Empty { chapter: i + 1 });
        }
    }
    Ok(CutPlan { steps, problems, owners, units, hunkless })
}

fn dedup(v: Vec<usize>) -> Vec<usize> {
    let mut out = Vec::new();
    for x in v {
        if !out.contains(&x) {
            out.push(x);
        }
    }
    out
}

/// The path a file has at a step where it is [`Side::Partial`]: where it
/// is being changed, so a renamed file is already at its new name, and a
/// deleted one is still at its old.
pub fn partial_path(f: &DiffFile) -> String {
    path_of(f)
}

/// The 0-based line index of a hunk's first old and new line, from its
/// `@@ -a,b +c,d @@` header. A side with a count of 0 starts after line
/// `a` (or `c`), which as an index is `a`.
fn starts(header: &str) -> (usize, usize) {
    let side = |sign: char| -> usize {
        let Some(part) = header.split_whitespace().find(|w| w.starts_with(sign) && w.len() > 1) else { return 0 };
        let mut it = part[1..].splitn(2, ',');
        let start: usize = it.next().and_then(|s| s.parse().ok()).unwrap_or(1);
        let count: usize = it.next().and_then(|s| s.parse().ok()).unwrap_or(1);
        if count == 0 { start } else { start.saturating_sub(1) }
    };
    (side('-'), side('+'))
}

/// `text` as lines, each keeping its own line ending, so a file comes
/// back byte for byte: CRLF, no newline at the end, and all.
fn lines_of(text: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, b) in text.iter().enumerate() {
        if *b == b'\n' {
            out.push(&text[start..=i]);
            start = i + 1;
        }
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

impl CutPlan {
    /// What file `file` (by index into the diff) is at step `step`
    /// (0-based), the branch for chapter `step + 1`.
    pub fn side(&self, file: usize, step: usize) -> Side {
        if self.hunkless[file] {
            return Side::Head;
        }
        let mut taken = 0;
        let mut total = 0;
        for (h, lines) in self.owners[file].iter().enumerate() {
            if let Some(Some(o)) = self.units[file].get(h).map(|u| u.as_ref()) {
                total += 1;
                if *o <= step {
                    taken += 1;
                }
                continue;
            }
            for o in lines.iter().flatten() {
                total += 1;
                if *o <= step {
                    taken += 1;
                }
            }
        }
        if taken == 0 {
            Side::Base
        } else if taken == total {
            Side::Head
        } else {
            Side::Partial
        }
    }

    /// The content of `files[file]` at step `step`: the base with the
    /// changes of chapters 1 to `step + 1` applied, and no others.
    ///
    /// Every line is copied from the base or the head, never rebuilt from
    /// the diff text, so line endings come through exactly. A kept line
    /// that had no newline (the base's last) gets one when something now
    /// follows it.
    pub fn partial(&self, files: &[DiffFile], file: usize, step: usize, base: &[u8], head: &[u8]) -> Vec<u8> {
        let old = lines_of(base);
        let new = lines_of(head);
        let mut out: Vec<u8> = Vec::with_capacity(base.len().max(head.len()));
        let push = |out: &mut Vec<u8>, line: &[u8]| {
            // A kept line with no ending, with something after it now: end
            // it the way the line that follows ends.
            if !out.is_empty() && out.last() != Some(&b'\n') {
                if line.ends_with(b"\r\n") {
                    out.push(b'\r');
                }
                out.push(b'\n');
            }
            out.extend_from_slice(line);
        };
        let mut o = 0;
        for (h, hunk) in files[file].hunks.iter().enumerate() {
            let (os, ns) = starts(&hunk.header);
            while o < os && o < old.len() {
                push(&mut out, old[o]);
                o += 1;
            }
            let mut n = ns;
            for (k, line) in hunk.lines.iter().enumerate() {
                let take = self.owners[file][h].get(k).copied().flatten().is_some_and(|w| w <= step);
                match line.kind {
                    LineKind::Context => {
                        if let Some(l) = old.get(o) {
                            push(&mut out, l);
                        }
                        o += 1;
                        n += 1;
                    }
                    LineKind::Removed => {
                        if !take {
                            if let Some(l) = old.get(o) {
                                push(&mut out, l);
                            }
                        }
                        o += 1;
                    }
                    LineKind::Added => {
                        if take {
                            if let Some(l) = new.get(n) {
                                push(&mut out, l);
                            }
                        }
                        n += 1;
                    }
                }
            }
        }
        while o < old.len() {
            push(&mut out, old[o]);
            o += 1;
        }
        out
    }
}

/// A branch name for chapter `n` (1-based) of `of`: `<prefix>/NN-<slug>`,
/// the slug from the title in lower-case ASCII letters, digits and
/// dashes, at most 40 characters and cut at a whole word. Numbered so the stack sorts in order.
pub fn branch_name(prefix: &str, n: usize, of: usize, title: &str) -> String {
    let mut slug = String::new();
    // Accented Latin letters lose their accents; other letters, which have
    // no plain spelling here, are left out rather than turned into dashes.
    let plain = |c: char| -> Option<char> {
        Some(match c {
            'à'..='å' | 'À'..='Å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'Ç' | 'ć' | 'č' => 'c',
            'è'..='ë' | 'È'..='Ë' | 'ē' | 'ę' | 'ě' => 'e',
            'ì'..='ï' | 'Ì'..='Ï' | 'ī' => 'i',
            'ñ' | 'Ñ' | 'ń' | 'ň' => 'n',
            'ò'..='ö' | 'ø' | 'Ò'..='Ö' | 'Ø' | 'ō' | 'ő' => 'o',
            'ù'..='ü' | 'Ù'..='Ü' | 'ū' | 'ů' | 'ű' => 'u',
            'ý' | 'ÿ' | 'Ý' => 'y',
            'ś' | 'š' | 'ß' => 's',
            'ź' | 'ż' | 'ž' => 'z',
            'ł' | 'Ł' => 'l',
            'ř' => 'r',
            'ť' => 't',
            'ď' => 'd',
            _ => return None,
        })
    };
    for c in title.chars() {
        if let Some(p) = plain(c) {
            slug.push(p);
        } else if !c.is_ascii() && c.is_alphanumeric() {
            continue;
        } else if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
        // One past the limit, to tell whether the 40th character ends a word.
        if slug.len() > 40 {
            break;
        }
    }
    let slug = if slug.len() > 40 {
        let head = &slug[..40];
        // Cut at the last whole word. When that would keep less than half
        // the limit (one long word after a short one, or a single word
        // longer than the limit), cut where the limit falls instead.
        if slug.as_bytes()[40] == b'-' {
            head
        } else {
            match head.rfind('-') {
                Some(i) if i >= 20 => &head[..i],
                _ => head,
            }
        }
    } else {
        &slug
    };
    let slug = slug.trim_end_matches('-');
    let width = of.to_string().len().max(2);
    if slug.is_empty() {
        format!("{prefix}/{n:0width$}")
    } else {
        format!("{prefix}/{n:0width$}-{slug}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::HunkRef;
    use crate::diff::parse_unified_diff;

    fn ch(title: &str, hunks: Vec<HunkRef>) -> Chapter {
        Chapter { title: title.into(), summary: String::new(), hunks }
    }

    const BASE: &str = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\nm\nn\no\n";
    const HEAD: &str = "a\nB\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\nm\nN\no\n";
    const DIFF: &str = "diff --git a/x.txt b/x.txt\nindex 1..2 100644\n--- a/x.txt\n+++ b/x.txt\n@@ -1,5 +1,5 @@\n a\n-b\n+B\n c\n d\n e\n@@ -11,5 +11,5 @@\n k\n l\n m\n-n\n+N\n o\n";

    #[test]
    fn each_branch_holds_its_chapters_and_every_earlier_one() {
        let files = parse_unified_diff(DIFF);
        let chapters = vec![
            ch("Second hunk first", vec![HunkRef::whole("x.txt", "@@ -11,5 +11,5 @@")]),
            ch("Then the first", vec![HunkRef::whole("x.txt", "@@ -1,5 +1,5 @@")]),
        ];
        let p = plan(&files, &chapters).unwrap();
        assert!(p.problems.is_empty(), "{:?}", p.problems);
        assert_eq!(p.side(0, 0), Side::Partial);
        assert_eq!(p.side(0, 1), Side::Head);
        let step0 = p.partial(&files, 0, 0, BASE.as_bytes(), HEAD.as_bytes());
        assert_eq!(String::from_utf8(step0).unwrap(), "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\nm\nN\no\n");
        // Every change taken is the head, byte for byte.
        let all = p.partial(&files, 0, 1, BASE.as_bytes(), HEAD.as_bytes());
        assert_eq!(all, HEAD.as_bytes());
        assert_eq!((p.steps[0].added, p.steps[0].removed), (1, 1));
    }

    #[test]
    fn nothing_taken_is_the_base_and_line_endings_survive() {
        let base = "one\r\ntwo\r\nthree";
        let head = "one\r\nTWO\r\nthree\r\nfour";
        let diff = "diff --git a/w.txt b/w.txt\n--- a/w.txt\n+++ b/w.txt\n@@ -1,3 +1,4 @@\n one\r\n-two\r\n+TWO\r\n-three\n\\ No newline at end of file\n+three\r\n+four\n\\ No newline at end of file\n";
        let files = parse_unified_diff(diff);
        let h = files[0].hunks[0].header.clone();
        // TWO goes first (new line 2); three and four later (new lines 3 and 4).
        let chapters = vec![
            ch("Rename two", vec![HunkRef { file: "w.txt".into(), header: h.clone(), lines: Some([2, 2]) }]),
            ch("Add four", vec![HunkRef { file: "w.txt".into(), header: h, lines: Some([3, 4]) }]),
        ];
        let p = plan(&files, &chapters).unwrap();
        let none = CutPlan { owners: vec![vec![p.owners[0][0].iter().map(|o| o.map(|_| 9)).collect()]], ..p.clone() };
        assert_eq!(none.partial(&files, 0, 0, base.as_bytes(), head.as_bytes()), base.as_bytes());
        let first = p.partial(&files, 0, 0, base.as_bytes(), head.as_bytes());
        assert_eq!(String::from_utf8(first).unwrap(), "one\r\nTWO\r\nthree");
        assert_eq!(p.partial(&files, 0, 1, base.as_bytes(), head.as_bytes()), head.as_bytes());
    }

    #[test]
    fn a_change_two_chapters_claim_goes_in_with_the_first_and_is_reported() {
        let files = parse_unified_diff(DIFF);
        let both = HunkRef::whole("x.txt", "@@ -1,5 +1,5 @@");
        let chapters = vec![
            ch("One", vec![both.clone()]),
            ch("Two", vec![both, HunkRef::whole("x.txt", "@@ -11,5 +11,5 @@")]),
        ];
        let p = plan(&files, &chapters).unwrap();
        assert_eq!(p.problems, vec![CutProblem::Overlap { file: "x.txt".into(), line: Some(2), chapters: vec![1, 2] }]);
        assert_eq!((p.steps[1].added, p.steps[1].removed), (1, 1));
        assert!(p.problems[0].describe().contains("goes in with chapter 1"));
    }

    #[test]
    fn a_chapter_with_nothing_of_its_own_is_reported_empty() {
        let files = parse_unified_diff(DIFF);
        let all = vec![HunkRef::whole("x.txt", "@@ -1,5 +1,5 @@"), HunkRef::whole("x.txt", "@@ -11,5 +11,5 @@")];
        let p = plan(&files, &[ch("All", all.clone()), ch("Again", all)]).unwrap();
        assert!(p.problems.contains(&CutProblem::Empty { chapter: 2 }));
    }

    #[test]
    fn a_narrative_that_misses_a_change_is_refused() {
        let files = parse_unified_diff(DIFF);
        let e = plan(&files, &[ch("Half", vec![HunkRef::whole("x.txt", "@@ -1,5 +1,5 @@")])]).unwrap_err();
        assert!(e.contains("1 change is in no chapter"), "{e}");
        let e = plan(&files, &[ch("Wrong", vec![HunkRef::whole("x.txt", "@@ -1,5 +1,5 @@"), HunkRef::whole("x.txt", "@@ -11,5 +11,5 @@"), HunkRef::whole("y", "@@ -1 +1 @@")])]).unwrap_err();
        assert!(e.contains("another version"), "{e}");
        assert!(plan(&files, &[]).is_err());
    }

    #[test]
    fn a_lockfile_split_across_chapters_is_reported() {
        let diff = DIFF.replace("x.txt", "app/Cargo.lock");
        let files = parse_unified_diff(&diff);
        let p = plan(&files, &[
            ch("A", vec![HunkRef::whole("app/Cargo.lock", "@@ -1,5 +1,5 @@")]),
            ch("B", vec![]),
            ch("C", vec![HunkRef::whole("app/Cargo.lock", "@@ -11,5 +11,5 @@")]),
        ])
        .unwrap();
        assert!(p.problems.contains(&CutProblem::SplitWhole { file: "app/Cargo.lock".into(), why: "lockfile".into(), chapters: vec![1, 3] }));
        assert!(p.problems.contains(&CutProblem::Empty { chapter: 2 }));
        assert_eq!(whole_only("db/migrations/0004_add.sql"), Some("migration"));
        assert_eq!(whole_only("src/migrations.rs"), None);
        assert_eq!(whole_only("package-lock.json"), Some("lockfile"));
    }

    #[test]
    fn added_deleted_and_binary_files_go_in_whole_with_their_chapter() {
        let diff = "diff --git a/new.txt b/new.txt\nnew file mode 100644\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+x\n+y\ndiff --git a/gone.txt b/gone.txt\ndeleted file mode 100644\n--- a/gone.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-z\ndiff --git a/logo.png b/logo.png\nindex 1..2 100644\nBinary files a/logo.png and b/logo.png differ\ndiff --git a/old.rs b/new.rs\nsimilarity index 100%\nrename from old.rs\nrename to new.rs\n";
        let files = parse_unified_diff(diff);
        let p = plan(&files, &[
            ch("Add", vec![HunkRef::whole("new.txt", "@@ -0,0 +1,2 @@")]),
            ch("Remove and redraw", vec![HunkRef::whole("gone.txt", "@@ -1 +0,0 @@"), HunkRef::whole("logo.png", "Binary files a/logo.png and b/logo.png differ")]),
        ])
        .unwrap();
        assert_eq!(p.problems, vec![CutProblem::Carried { file: "new.rs".into(), why: "rename".into() }]);
        assert_eq!([p.side(0, 0), p.side(1, 0), p.side(2, 0), p.side(3, 0)], [Side::Head, Side::Base, Side::Base, Side::Head]);
        assert_eq!([p.side(1, 1), p.side(2, 1)], [Side::Head, Side::Head]);
        assert_eq!(p.steps[0].files, vec!["new.txt", "new.rs"]);
    }

    #[test]
    fn a_split_new_file_is_built_from_the_parts_taken_so_far() {
        let diff = "diff --git a/n.txt b/n.txt\nnew file mode 100644\n--- /dev/null\n+++ b/n.txt\n@@ -0,0 +1,3 @@\n+1\n+2\n+3\n";
        let files = parse_unified_diff(diff);
        let h = "@@ -0,0 +1,3 @@";
        let p = plan(&files, &[
            ch("Top", vec![HunkRef { file: "n.txt".into(), header: h.into(), lines: Some([1, 1]) }]),
            ch("Rest", vec![HunkRef { file: "n.txt".into(), header: h.into(), lines: Some([2, 3]) }]),
        ])
        .unwrap();
        assert_eq!(p.side(0, 0), Side::Partial);
        assert_eq!(p.partial(&files, 0, 0, b"", b"1\n2\n3\n"), b"1\n");
    }

    #[test]
    fn branch_names_sort_in_order_and_stay_plain() {
        assert_eq!(branch_name("threshold/r", 1, 3, "Move covers → storage!"), "threshold/r/01-move-covers-storage");
        assert_eq!(branch_name("threshold/r", 12, 120, "…"), "threshold/r/012");
        assert_eq!(branch_name("t", 3, 3, "Ünïcödé façade"), "t/03-unicode-facade");
        assert_eq!(branch_name("t", 2, 3, "日本語のタイトル"), "t/02");
        assert!(branch_name("t", 1, 1, &"word ".repeat(30)).len() <= "t/01-".len() + 40);
    }

    #[test]
    fn a_long_title_is_cut_at_a_whole_word() {
        assert_eq!(
            branch_name("t", 2, 9, "The rules where claims and closes are recorded"),
            "t/02-the-rules-where-claims-and-closes-are"
        );
        assert_eq!(
            branch_name("t", 7, 9, "CLI: project update flags and project show output"),
            "t/07-cli-project-update-flags-and-project"
        );
        // A word that ends exactly at the limit is kept.
        assert_eq!(branch_name("t", 1, 1, &format!("{} tail", "a".repeat(40))), format!("t/01-{}", "a".repeat(40)));
        assert_eq!(branch_name("t", 1, 1, &format!("{} {} tail", "b".repeat(9), "c".repeat(30))), format!("t/01-{}-{}", "b".repeat(9), "c".repeat(30)));
        // One word longer than the limit has nowhere else to be cut.
        assert_eq!(branch_name("t", 1, 1, &"x".repeat(60)), format!("t/01-{}", "x".repeat(40)));
        // A short word before a long one keeps the long one's start rather
        // than shrinking to the short word.
        assert_eq!(
            branch_name("t", 4, 9, "Fix reallyLongGeneratedIdentifierNameForTheClient"),
            "t/04-fix-reallylonggeneratedidentifiernamefor"
        );
        // Punctuation runs don't leave a trailing dash.
        assert_eq!(branch_name("t", 1, 1, "abcdefghij abcdefghij abcdefghij abcdefg -- more"), "t/01-abcdefghij-abcdefghij-abcdefghij-abcdefg");
    }

    #[test]
    fn a_kept_last_line_takes_the_ending_of_the_line_after_it() {
        let base = "a\r\nb";
        let head = "a\r\nb\r\nc\r\n";
        let diff = "diff --git a/c.txt b/c.txt\n--- a/c.txt\n+++ b/c.txt\n@@ -1,2 +1,3 @@\n a\r\n-b\n\\ No newline at end of file\n+b\r\n+c\r\n";
        let files = parse_unified_diff(diff);
        let h = files[0].hunks[0].header.clone();
        let p = plan(&files, &[
            ch("Add c", vec![HunkRef { file: "c.txt".into(), header: h.clone(), lines: Some([3, 3]) }]),
            ch("End b", vec![HunkRef { file: "c.txt".into(), header: h, lines: Some([2, 2]) }]),
        ])
        .unwrap();
        assert_eq!(String::from_utf8(p.partial(&files, 0, 0, base.as_bytes(), head.as_bytes())).unwrap(), "a\r\nb\r\nc\r\n");
    }

    #[test]
    fn a_file_that_changes_type_goes_in_whole_with_the_earlier_half() {
        let diff = format!("{DIFF}diff --git a/t b/t\ndeleted file mode 100644\n--- a/t\n+++ /dev/null\n@@ -1 +0,0 @@\n-hello\ndiff --git a/t b/t\nnew file mode 120000\n--- /dev/null\n+++ b/t\n@@ -0,0 +1 @@\n+target\n\\ No newline at end of file\n");
        let files = parse_unified_diff(&diff);
        assert_eq!(files.len(), 3);
        let p = plan(&files, &[
            ch("One", vec![HunkRef::whole("x.txt", "@@ -1,5 +1,5 @@")]),
            ch("Two", vec![HunkRef::whole("x.txt", "@@ -11,5 +11,5 @@"), HunkRef::whole("t", "@@ -0,0 +1 @@")]),
            ch("Three", vec![HunkRef::whole("t", "@@ -1 +0,0 @@")]),
        ])
        .unwrap();
        assert!(p.problems.contains(&CutProblem::TypeChange { file: "t".into(), chapter: 2 }), "{:?}", p.problems);
        assert!(p.problems.contains(&CutProblem::Empty { chapter: 3 }));
        assert_eq!([p.side(1, 0), p.side(2, 0)], [Side::Base, Side::Base]);
        assert_eq!([p.side(1, 1), p.side(2, 1)], [Side::Head, Side::Head]);
    }

    #[test]
    fn a_part_that_takes_no_change_is_named() {
        let diff = "diff --git a/gone.txt b/gone.txt\ndeleted file mode 100644\n--- a/gone.txt\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-a\n-b\n";
        let files = parse_unified_diff(diff);
        let h = "@@ -1,2 +0,0 @@";
        let e = plan(&files, &[
            ch("A", vec![HunkRef { file: "gone.txt".into(), header: h.into(), lines: Some([1, 1]) }]),
            ch("B", vec![HunkRef { file: "gone.txt".into(), header: h.into(), lines: Some([2, 30]) }]),
        ])
        .unwrap_err();
        assert!(e.starts_with("Chapter 2 (\"B\") takes lines 2 to 30 of gone.txt, and no change is there"), "{e}");
    }
}
