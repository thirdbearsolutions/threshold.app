//! One review across several repositories.
//!
//! A change can span repos: a provider in one, its clients in others. A
//! brief may name several (repo, revision) pairs instead of one `repo`,
//! each under a short `name`. Each pair is pinned the way a one-repo
//! review is, and the review's diff is every pair's diff in brief order,
//! each file under its repo's name: `provider/src/token.rs`. So the
//! narrative, the every-hunk audit, flags, notes and search all work on
//! one diff, and a chapter can take hunks from any repo.
//!
//! In the log, a note or a bundle's hunk names its file either as that
//! joined path, or as `"repo":"provider","file":"src/token.rs"`; both
//! read the same (see [`crate::session::read`]). Threshold writes the
//! second, so an agent reading a note finds the repo by name.
//!
//! One verdict covers the review, carrying `digests`: the SHA-256 of
//! each repo's own `git diff`, by name, so the agent checks each with the
//! same one-liner it uses for a one-repo review.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::diff::DiffFile;
use crate::pin::Pin;

/// One repository of a review that spans several, as the brief names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoPart {
    /// Short, unique within the review, and a single path segment: the
    /// files of this repo are shown, and named, under it.
    pub name: String,
    /// Absolute path to the repository.
    pub repo: String,
    /// What to diff in it, as for a one-repo review: `main...HEAD`.
    pub revision: String,
}

/// One repository's pin, as a `pinned` event records it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoPin {
    pub name: String,
    pub base: String,
    pub head: String,
    /// SHA-256 of this repo's diff between `base` and `head`: what the
    /// verdict's `digests` carries for it.
    pub digest: String,
}

impl RepoPin {
    pub fn pin(&self) -> Pin {
        Pin { base: self.base.clone(), head: self.head.clone() }
    }
}

/// Longest repo name. It prefixes every path in the review.
pub const MAX_NAME_LEN: usize = 40;

/// Why a brief's `repos` can't be read as a review. Empty when it can.
///
/// Names have to be unique, and one plain path segment, because each is
/// the first segment of every path in the review: `a/b` or `..` would
/// make a file's repo ambiguous.
pub fn problems(parts: &[RepoPart]) -> Vec<String> {
    let mut out = vec![];
    let mut seen = std::collections::HashSet::new();
    for p in parts {
        let n = &p.name;
        if n.is_empty() || n.len() > MAX_NAME_LEN || n == "." || n == ".." || !n.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) {
            out.push(format!(
                "`{n}` can't be a repo's name: use up to {MAX_NAME_LEN} letters, digits, `.`, `_` or `-`, such as `provider`."
            ));
        } else if !seen.insert(n.as_str()) {
            out.push(format!("Two repos are both named `{n}`; each needs its own name."));
        }
        if !p.repo.starts_with('/') {
            out.push(format!("`{n}`'s `repo` is `{}`, which is not an absolute path.", p.repo));
        }
        if let Err(e) = crate::revision::validate_revision(&p.revision) {
            out.push(format!("`{n}`'s `revision`: {e}"));
        }
    }
    out
}

/// `path` in repo `name`, as the review names it.
pub fn join(name: &str, path: &str) -> String {
    format!("{name}/{path}")
}

/// Which repo a path in the review is in, and the path inside it.
pub fn split<'a>(parts: &'a [RepoPart], path: &'a str) -> Option<(&'a RepoPart, &'a str)> {
    let (name, rest) = path.split_once('/')?;
    let part = parts.iter().find(|p| p.name == name)?;
    (!rest.is_empty()).then_some((part, rest))
}

/// One repo's files as the review shows them: every path under its name.
pub fn prefix(name: &str, files: Vec<DiffFile>) -> Vec<DiffFile> {
    files
        .into_iter()
        .map(|mut f| {
            f.old_path = f.old_path.map(|p| join(name, &p));
            f.new_path = f.new_path.map(|p| join(name, &p));
            f
        })
        .collect()
}

/// The digest of a review across repos: of each repo's name and digest,
/// one per line, in brief order.
///
/// Threshold's own check that what was approved is what is pinned. The
/// agent never needs it: the verdict gives each repo's digest by name.
pub fn combined_digest(digests: &[(String, String)]) -> String {
    let text: String = digests.iter().map(|(n, d)| format!("{n} {d}\n")).collect();
    crate::pin::digest(&text)
}

/// The verdict's `digests`, from each repo's.
pub fn digest_map(digests: &[(String, String)]) -> BTreeMap<String, String> {
    digests.iter().cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(name: &str) -> RepoPart {
        RepoPart { name: name.into(), repo: format!("/src/{name}"), revision: "main...HEAD".into() }
    }

    #[test]
    fn a_path_is_split_at_its_first_segment_into_repo_and_file() {
        let parts = vec![part("provider"), part("app")];
        let (p, f) = split(&parts, "app/app/main.rs").unwrap();
        assert_eq!((p.name.as_str(), f), ("app", "app/main.rs"), "a folder named like a repo stays part of the path");
        assert!(split(&parts, "other/x.rs").is_none());
        assert!(split(&parts, "provider/").is_none());
        assert!(split(&parts, "provider").is_none());
    }

    #[test]
    fn names_must_be_unique_single_segments_and_repos_absolute() {
        assert!(problems(&[part("provider"), part("web-client"), part("ios_1.2")]).is_empty());
        let mut bad = part("a/b");
        bad.repo = "relative".into();
        let p = problems(&[bad, part(".."), part("x"), part("x")]);
        assert_eq!(p.len(), 4, "{p:?}");
        assert!(p[1].contains("absolute"));
        assert!(p[3].contains("Two repos"));
        let mut dash = part("y");
        dash.revision = "--output=/tmp/x".into();
        assert_eq!(problems(&[dash]).len(), 1, "a revision is validated as a one-repo review's is");
    }

    #[test]
    fn files_are_shown_under_their_repo() {
        let files = crate::diff::parse_unified_diff("diff --git a/x b/y\nsimilarity index 90%\nrename from x\nrename to y\n");
        let out = prefix("p", files);
        assert_eq!(out[0].old_path.as_deref(), Some("p/x"));
        assert_eq!(out[0].new_path.as_deref(), Some("p/y"));
    }

    #[test]
    fn the_combined_digest_changes_with_any_repo_or_its_order() {
        let a = vec![("p".to_string(), "1".to_string()), ("q".to_string(), "2".to_string())];
        let b = vec![("p".to_string(), "1".to_string()), ("q".to_string(), "3".to_string())];
        let c = vec![("q".to_string(), "2".to_string()), ("p".to_string(), "1".to_string())];
        assert_ne!(combined_digest(&a), combined_digest(&b));
        assert_ne!(combined_digest(&a), combined_digest(&c));
        assert_eq!(digest_map(&a).get("q").map(String::as_str), Some("2"));
    }
}
