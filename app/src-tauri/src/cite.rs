//! Commits and pull requests an agent cites in a review's conversation.
//!
//! A reply that says "0784f2b20 (#294) added that call" is evidence, and
//! the reviewer should be able to check it without leaving the review.
//! A hash is looked up in the review's own repos and shown only if git
//! knows it there; `#294` becomes a link to the GitHub repo the review's
//! repo is a clone of. Nothing here is written anywhere.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use threshold_core::Pin;

use crate::{diff_at, git_command, multi, repo_of, session_path_for, DiffPayload};

/// A commit a message names, as the hover card shows it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CommitCite {
    /// The full object id.
    pub oid: String,
    /// The first line of its message.
    pub title: String,
    pub author: String,
    /// Author date, ISO 8601.
    pub date: String,
    /// In a review across repos, the name of the repo it was found in.
    pub repo: Option<String>,
    /// How many parents it has: 2 or more is a merge, shown against its
    /// first parent.
    pub parents: usize,
}

/// A commit opened from the conversation: its message and its diff.
#[derive(Serialize)]
pub struct CommitView {
    #[serde(flatten)]
    pub cite: CommitCite,
    /// The rest of the message, after the title.
    pub body: String,
    /// The commit against its first parent (or nothing, for a root).
    pub diff: DiffPayload,
}

/// The GitHub repository a review's repo is a clone of.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GithubRepo {
    pub owner: String,
    pub name: String,
}

/// A pull request or issue, as the hover card shows it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct IssueCite {
    pub number: u64,
    pub title: String,
    pub author: String,
    /// When it was opened, ISO 8601.
    pub date: String,
    /// `pull` or `issue`.
    pub kind: String,
    /// `open`, `closed` or `merged`.
    pub state: String,
    pub url: String,
}

/// Whether `s` could be an abbreviated or full commit id: 7 to 40 hex
/// digits. Checked before it reaches git, so nothing else can.
pub fn looks_like_hash(s: &str) -> bool {
    (7..=40).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The review's repos: `(name, path)`, the name only for a review across
/// several.
fn repos(app: &AppHandle) -> Vec<(Option<String>, String)> {
    let Some(log) = session_path_for(app) else { return vec![] };
    repos_of(&log)
}

fn repos_of(log: &Path) -> Vec<(Option<String>, String)> {
    let parts = multi::parts_of(log);
    if !parts.is_empty() {
        return parts.into_iter().map(|p| (Some(p.name), p.repo)).collect();
    }
    repo_of(log).map(|r| vec![(None, r)]).unwrap_or_default()
}

/// Run git in `repo`; its stdout, or `None` for any failure. A citation
/// that doesn't resolve is plain text, not an error.
fn git_quiet(repo: &str, args: &[&str]) -> Option<String> {
    let out = git_command().arg("-C").arg(repo).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// What git knows of `hash` in `repo`, if it names exactly one commit.
fn commit_in(repo: &str, hash: &str) -> Option<(CommitCite, String)> {
    if !looks_like_hash(hash) {
        return None;
    }
    // `--verify` fails for an ambiguous prefix as well as an unknown one:
    // a hash that could be two commits is not a citation of either.
    let oid = git_quiet(repo, &["rev-parse", "--verify", "--quiet", &format!("{hash}^{{commit}}")])?;
    let oid = oid.trim();
    if !threshold_core::is_object_id(oid) {
        return None;
    }
    let shown = git_quiet(repo, &["show", "-s", "--no-color", "--format=%s%x1f%an%x1f%aI%x1f%P%x1f%b", oid, "--"])?;
    let mut parts = shown.splitn(5, '\u{1f}');
    let title = parts.next()?.trim().to_string();
    let author = parts.next()?.trim().to_string();
    let date = parts.next()?.trim().to_string();
    let parents = parts.next()?.split_whitespace().count();
    let body = parts.next().unwrap_or("").trim().to_string();
    Some((CommitCite { oid: oid.to_string(), title, author, date, repo: None, parents }, body))
}

/// The first repo of `repos` in which `hash` names a commit.
fn find_commit(repos: &[(Option<String>, String)], hash: &str) -> Option<(CommitCite, String, String)> {
    repos.iter().find_map(|(name, path)| {
        commit_in(path, hash).map(|(mut c, body)| {
            c.repo = name.clone();
            (c, body, path.clone())
        })
    })
}

/// Commits found, by `(repo paths, hash)`. A commit never changes. A hash
/// that names nothing isn't kept: a fetch can bring it in.
static COMMITS: LazyLock<Mutex<HashMap<(String, String), CommitCite>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Each of `hashes` that names a commit in the open review's repos. A
/// hash left out names nothing there, or more than one thing.
#[tauri::command]
pub fn cite_commits(app: AppHandle, hashes: Vec<String>) -> HashMap<String, CommitCite> {
    let repos = repos(&app);
    let key = repos.iter().map(|(_, p)| p.as_str()).collect::<Vec<_>>().join("\n");
    let mut out = HashMap::new();
    for hash in hashes.into_iter().take(200) {
        let hash = hash.to_ascii_lowercase();
        let cache_key = (key.clone(), hash.clone());
        let cached = COMMITS.lock().unwrap().get(&cache_key).cloned();
        let found = cached.or_else(|| {
            let c = find_commit(&repos, &hash).map(|(c, _, _)| c)?;
            COMMITS.lock().unwrap().insert(cache_key, c.clone());
            Some(c)
        });
        if let Some(c) = found {
            out.insert(hash, c);
        }
    }
    out
}

/// The empty tree, which a root commit is compared against.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

/// A commit's message and diff, for a hash the conversation cites.
#[tauri::command]
pub fn commit_view(app: AppHandle, hash: String) -> Result<CommitView, String> {
    commit_view_in(&repos(&app), &hash)
}

fn commit_view_in(repos: &[(Option<String>, String)], hash: &str) -> Result<CommitView, String> {
    let (cite, body, repo) = find_commit(repos, &hash.to_ascii_lowercase()).ok_or_else(|| format!("{hash} isn't a commit in this review's repository."))?;
    let parent = git_quiet(&repo, &["rev-parse", "--verify", "--quiet", &format!("{}^1", cite.oid)])
        .map(|s| s.trim().to_string())
        .filter(|s| threshold_core::is_object_id(s))
        .unwrap_or_else(|| EMPTY_TREE.to_string());
    let pin = Pin { base: parent, head: cite.oid.clone() };
    let diff = diff_at(&repo, false, None, Some(&pin))?;
    Ok(CommitView { cite, body, diff })
}

/// The GitHub repo a remote URL points at, for the shapes git accepts:
/// `git@github.com:owner/name.git` (any user before the `@`),
/// `https://github.com/owner/name`, `ssh://git@github.com/owner/name.git`
/// and GitHub's SSH-over-443 host, `ssh.github.com`. A host alias from
/// an SSH config isn't something git can tell apart from another host.
pub fn github_of(url: &str) -> Option<GithubRepo> {
    let url = url.trim();
    let scp = (!url.contains("://")).then(|| url.split_once(':')).flatten().filter(|(host, _)| !host.contains('/'));
    let rest = if let Some((host, path)) = scp {
        let host = host.rsplit_once('@').map(|(_, h)| h).unwrap_or(host);
        if !is_github_host(host) {
            return None;
        }
        path
    } else {
        let after_scheme = url.split_once("://").map(|(_, r)| r)?;
        let host_and_path = after_scheme.rsplit_once('@').map(|(_, r)| r).unwrap_or(after_scheme);
        let (host, path) = host_and_path.split_once('/')?;
        let host = host.split(':').next()?;
        if !is_github_host(host) {
            return None;
        }
        path
    };
    let rest = rest.trim_end_matches('/');
    let rest = rest.strip_suffix(".git").unwrap_or(rest);
    let mut it = rest.split('/');
    let owner = it.next()?;
    let name = it.next()?;
    let ok = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) && s != "." && s != "..";
    (it.next().is_none() && ok(owner) && ok(name)).then(|| GithubRepo { owner: owner.to_string(), name: name.to_string() })
}

fn is_github_host(host: &str) -> bool {
    ["github.com", "www.github.com", "ssh.github.com"].iter().any(|h| host.eq_ignore_ascii_case(h))
}

/// The GitHub repo `repo` is a clone of: its `origin` if that is on
/// GitHub, else its only remote that is.
fn github_remote_of(repo: &str) -> Option<GithubRepo> {
    let names = git_quiet(repo, &["remote"])?;
    let mut found: Vec<(String, GithubRepo)> = vec![];
    for name in names.lines().map(str::trim).filter(|n| !n.is_empty() && !n.starts_with('-')) {
        if let Some(url) = git_quiet(repo, &["remote", "get-url", "--", name]) {
            if let Some(gh) = github_of(&url) {
                found.push((name.to_string(), gh));
            }
        }
    }
    if let Some((_, gh)) = found.iter().find(|(n, _)| n == "origin") {
        return Some(gh.clone());
    }
    let first = found.first()?.1.clone();
    found.iter().all(|(_, g)| *g == first).then_some(first)
}

/// The GitHub repo `#123` refers to in the open review: the one its repo
/// is a clone of. In a review across repos, only when they all agree,
/// since otherwise `#123` could be any of them.
#[tauri::command]
pub fn github_remote(app: AppHandle) -> Option<GithubRepo> {
    remote_for(&repos(&app))
}

fn remote_for(repos: &[(Option<String>, String)]) -> Option<GithubRepo> {
    let mut found: Option<GithubRepo> = None;
    for (_, path) in repos {
        let gh = github_remote_of(path)?;
        match &found {
            Some(f) if *f != gh => return None,
            _ => found = Some(gh),
        }
    }
    found
}

/// Pull requests and issues already fetched, by `owner/name#number`.
static ISSUES: LazyLock<Mutex<HashMap<String, IssueCite>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// The reviewer's own GitHub token from the `gh` command-line tool, if
/// it is installed and signed in, so a private repo's pull requests can
/// be previewed. It is sent only to api.github.com.
fn gh_token() -> Option<String> {
    static TOKEN: LazyLock<Option<String>> = LazyLock::new(|| {
        // An app opened from the Finder doesn't get the shell's PATH.
        for gh in ["gh", "/opt/homebrew/bin/gh", "/usr/local/bin/gh", "/usr/bin/gh"] {
            let Ok(out) = std::process::Command::new(gh).args(["auth", "token", "--hostname", "github.com"]).output() else { continue };
            let t = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if out.status.success() && !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Some(t);
            }
        }
        None
    });
    TOKEN.clone()
}

/// Read GitHub's answer for an issue or pull request.
pub fn issue_from_json(number: u64, json: &serde_json::Value) -> Option<IssueCite> {
    let title = json.get("title")?.as_str()?.to_string();
    let author = json.pointer("/user/login").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let date = json.get("created_at").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let url = json.get("html_url")?.as_str()?.to_string();
    let pull = json.get("pull_request");
    let merged = pull.and_then(|p| p.get("merged_at")).is_some_and(|m| !m.is_null());
    let state = if merged { "merged".to_string() } else { json.get("state").and_then(|v| v.as_str()).unwrap_or("open").to_string() };
    Some(IssueCite { number, title, author, date, kind: if pull.is_some() { "pull" } else { "issue" }.to_string(), state, url })
}

/// The pull request or issue `#number` in the open review's GitHub repo,
/// from GitHub. An error says why there is no preview; the link works
/// either way.
#[tauri::command]
pub async fn github_issue(app: AppHandle, number: u64) -> Result<IssueCite, String> {
    let gh = github_remote(app).ok_or("This review's repository isn't on GitHub.")?;
    let key = format!("{}/{}#{number}", gh.owner, gh.name);
    if let Some(hit) = ISSUES.lock().unwrap().get(&key) {
        return Ok(hit.clone());
    }
    let client = reqwest::Client::builder().timeout(Duration::from_secs(8)).build().map_err(|e| e.to_string())?;
    let mut req = client
        .get(format!("https://api.github.com/repos/{}/{}/issues/{number}", gh.owner, gh.name))
        .header("User-Agent", "Threshold")
        .header("Accept", "application/vnd.github+json");
    if let Some(t) = tokio::task::spawn_blocking(gh_token).await.ok().flatten() {
        req = req.header("Authorization", format!("Bearer {t}"));
    }
    let res = req.send().await.map_err(|_| "GitHub couldn't be reached.".to_string())?;
    let status = res.status().as_u16();
    if status == 404 {
        return Err(if gh_token().is_some() {
            "GitHub has no such pull request or issue that you can see.".to_string()
        } else {
            "GitHub didn't find it. If the repository is private, sign in with the gh command-line tool for a preview.".to_string()
        });
    }
    if status == 403 || status == 429 {
        return Err("GitHub is limiting requests for now.".to_string());
    }
    if !(200..300).contains(&status) {
        return Err(format!("GitHub answered {status}."));
    }
    let text = res.text().await.map_err(|e| e.to_string())?;
    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let issue = issue_from_json(number, &json).ok_or("GitHub's answer had no title.")?;
    ISSUES.lock().unwrap().insert(key, issue.clone());
    Ok(issue)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn run(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        run(p, &["init", "-q", "-b", "main"]);
        run(p, &["config", "user.name", "Ada"]);
        run(p, &["config", "user.email", "ada@example.com"]);
        std::fs::write(p.join("a.txt"), "one\n").unwrap();
        run(p, &["add", "."]);
        run(p, &["commit", "-q", "-m", "First pass\n\nWhy it exists."]);
        std::fs::write(p.join("a.txt"), "one\ntwo\n").unwrap();
        run(p, &["commit", "-q", "-am", "Add two"]);
        dir
    }

    #[test]
    fn only_hex_of_a_commit_id_length_is_a_hash() {
        assert!(looks_like_hash("0784f2b"));
        assert!(looks_like_hash("0784f2b20aBc"));
        assert!(!looks_like_hash("0784f2"));
        assert!(!looks_like_hash("0784f2g20"));
        assert!(!looks_like_hash("--output=x"));
        assert!(!looks_like_hash(&"a".repeat(41)));
    }

    #[test]
    fn a_hash_resolves_to_its_commit_title_author_and_date() {
        let dir = repo();
        let p = dir.path().to_str().unwrap().to_string();
        let head = run(dir.path(), &["rev-parse", "HEAD"]);
        let (c, _) = commit_in(&p, &head[..9]).unwrap();
        assert_eq!(c.oid, head);
        assert_eq!(c.title, "Add two");
        assert_eq!(c.author, "Ada");
        assert!(c.date.starts_with("20"), "{}", c.date);
    }

    #[test]
    fn a_hash_git_does_not_know_or_a_tree_is_not_a_commit() {
        let dir = repo();
        let p = dir.path().to_str().unwrap().to_string();
        assert!(commit_in(&p, "deadbeef00").is_none());
        let tree = run(dir.path(), &["rev-parse", "HEAD^{tree}"]);
        assert!(commit_in(&p, &tree).is_none());
        assert!(commit_in(&p, "HEAD").is_none());
    }

    #[test]
    fn a_cited_commit_opens_as_its_diff_against_its_parent() {
        let dir = repo();
        let p = dir.path().to_str().unwrap().to_string();
        let repos = vec![(None, p.clone())];
        let head = run(dir.path(), &["rev-parse", "HEAD"]);
        let v = commit_view_in(&repos, &head[..8]).unwrap();
        assert_eq!(v.diff.files.len(), 1);
        assert_eq!(v.diff.summary.lines_added, 1);
        assert_eq!(v.diff.summary.lines_removed, 0);
        assert_eq!(v.cite.parents, 1);
        // The first commit has no parent, and shows as everything added.
        let root = run(dir.path(), &["rev-parse", "HEAD~1"]);
        let v = commit_view_in(&repos, &root).unwrap();
        assert_eq!(v.cite.title, "First pass");
        assert_eq!(v.cite.parents, 0);
        assert_eq!(v.body, "Why it exists.");
        assert_eq!(v.diff.summary.lines_added, 1);
        assert!(commit_view_in(&repos, "deadbeef00").is_err());
    }

    #[test]
    fn in_a_review_across_repos_a_hash_names_the_repo_it_was_found_in() {
        let a = repo();
        let b = repo();
        std::fs::write(b.path().join("b.txt"), "b\n").unwrap();
        run(b.path(), &["add", "."]);
        run(b.path(), &["commit", "-q", "-m", "Only in web"]);
        let head = run(b.path(), &["rev-parse", "HEAD"]);
        let repos = vec![
            (Some("server".to_string()), a.path().to_str().unwrap().to_string()),
            (Some("web".to_string()), b.path().to_str().unwrap().to_string()),
        ];
        let (c, _, _) = find_commit(&repos, &head[..10]).unwrap();
        assert_eq!(c.repo.as_deref(), Some("web"));
    }

    #[test]
    fn github_remotes_are_read_in_every_shape_git_accepts() {
        let want = Some(GithubRepo { owner: "acme".into(), name: "shop".into() });
        for url in [
            "git@github.com:acme/shop.git",
            "git@github.com:acme/shop",
            "https://github.com/acme/shop.git",
            "https://github.com/acme/shop",
            "https://github.com/acme/shop/",
            "https://token@github.com/acme/shop.git",
            "ssh://git@github.com/acme/shop.git",
            "ssh://git@github.com:22/acme/shop.git",
            "ssh://git@ssh.github.com:443/acme/shop.git",
            "org-123@github.com:acme/shop.git",
        ] {
            assert_eq!(github_of(url), want, "{url}");
        }
        for url in ["https://gitlab.com/acme/shop", "/srv/git/shop.git", "https://github.com/acme", "https://github.com/acme/shop/tree/main", "git@github.com:../x", "git@gitlab.com:acme/shop.git", "C:/repos/shop"] {
            assert_eq!(github_of(url), None, "{url}");
        }
    }

    #[test]
    fn origin_wins_and_disagreeing_repos_give_no_remote() {
        let a = repo();
        run(a.path(), &["remote", "add", "upstream", "git@github.com:acme/shop.git"]);
        run(a.path(), &["remote", "add", "origin", "git@github.com:me/shop.git"]);
        let pa = a.path().to_str().unwrap().to_string();
        assert_eq!(github_remote_of(&pa), Some(GithubRepo { owner: "me".into(), name: "shop".into() }));
        let b = repo();
        run(b.path(), &["remote", "add", "origin", "https://github.com/acme/web"]);
        let pb = b.path().to_str().unwrap().to_string();
        assert_eq!(remote_for(&[(None, pa.clone())]).map(|g| g.owner), Some("me".to_string()));
        assert_eq!(remote_for(&[(Some("s".into()), pa), (Some("w".into()), pb)]), None);
        let c = repo();
        assert_eq!(remote_for(&[(None, c.path().to_str().unwrap().to_string())]), None);
    }

    #[test]
    fn githubs_answer_reads_as_a_pull_request_or_an_issue() {
        let pr = serde_json::json!({"title":"Business layer first pass","user":{"login":"ada"},"created_at":"2023-05-18T10:00:00Z","html_url":"https://github.com/acme/shop/pull/294","state":"closed","pull_request":{"merged_at":"2023-05-19T10:00:00Z"}});
        let c = issue_from_json(294, &pr).unwrap();
        assert_eq!((c.kind.as_str(), c.state.as_str(), c.author.as_str()), ("pull", "merged", "ada"));
        let issue = serde_json::json!({"title":"Crash","user":{"login":"bo"},"created_at":"2024-01-01T00:00:00Z","html_url":"https://github.com/acme/shop/issues/7","state":"open"});
        let c = issue_from_json(7, &issue).unwrap();
        assert_eq!((c.kind.as_str(), c.state.as_str()), ("issue", "open"));
    }
}
