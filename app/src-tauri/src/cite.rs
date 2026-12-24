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
pub(crate) fn git_quiet(repo: &str, args: &[&str]) -> Option<String> {
    let out = git_command().arg("-C").arg(repo).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// What git knows of `hash` in `repo`, if it names exactly one commit.
fn commit_in(repo: &str, hash: &str) -> Option<(CommitCite, String)> {
    if !looks_like_hash(hash) {
        return None;
    }
    // Every object whose id starts with the hash, and only objects: a
    // branch or tag that happens to be named like a hash (or a version
    // like `20230518`) is not what the text cites. Of those, it must be
    // exactly one commit: a hash that could be two is a citation of
    // neither.
    let hash = hash.to_ascii_lowercase();
    let listed = git_quiet(repo, &["rev-parse", &format!("--disambiguate={hash}")])?;
    let commits: Vec<String> = listed
        .lines()
        .map(str::trim)
        .filter(|o| threshold_core::is_object_id(o) && o.starts_with(&hash))
        .filter(|o| git_quiet(repo, &["cat-file", "-t", o]).is_some_and(|t| t.trim() == "commit"))
        .map(str::to_string)
        .collect();
    let [oid] = commits.as_slice() else { return None };
    let oid = oid.as_str();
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
/// Off the main thread: each hash is a few git runs.
#[tauri::command]
pub async fn cite_commits(app: AppHandle, hashes: Vec<String>) -> HashMap<String, CommitCite> {
    let repos = repos(&app);
    tauri::async_runtime::spawn_blocking(move || commits_for(&repos, hashes)).await.unwrap_or_default()
}

fn commits_for(repos: &[(Option<String>, String)], hashes: Vec<String>) -> HashMap<String, CommitCite> {
    let key = repos.iter().map(|(_, p)| p.as_str()).collect::<Vec<_>>().join("\n");
    let mut out = HashMap::new();
    for hash in hashes.into_iter().take(200) {
        let hash = hash.to_ascii_lowercase();
        let cache_key = (key.clone(), hash.clone());
        let cached = COMMITS.lock().unwrap().get(&cache_key).cloned();
        let found = cached.or_else(|| {
            let c = find_commit(repos, &hash).map(|(c, _, _)| c)?;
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
pub async fn commit_view(app: AppHandle, hash: String) -> Result<CommitView, String> {
    let repos = repos(&app);
    tauri::async_runtime::spawn_blocking(move || commit_view_in(&repos, &hash)).await.map_err(|e| e.to_string())?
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
        // The user is only ever before the host, never in the path.
        let (authority, path) = after_scheme.split_once('/')?;
        let host = authority.rsplit_once('@').map(|(_, h)| h).unwrap_or(authority);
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

/// The GitHub repo `repo` is a clone of: its `upstream` if that is on
/// GitHub (a fork's numbers are the original's), else its `origin`, else
/// its only GitHub remote.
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
    for preferred in ["upstream", "origin"] {
        if let Some((_, gh)) = found.iter().find(|(n, _)| n == preferred) {
            return Some(gh.clone());
        }
    }
    let first = found.first()?.1.clone();
    found.iter().all(|(_, g)| *g == first).then_some(first)
}

/// The GitHub repo `#123` refers to in the open review: the one its repo
/// is a clone of. In a review across repos, only when they all agree,
/// since otherwise `#123` could be any of them.
#[tauri::command]
pub async fn github_remote(app: AppHandle) -> Option<GithubRepo> {
    let repos = repos(&app);
    tauri::async_runtime::spawn_blocking(move || remote_for(&repos)).await.ok().flatten()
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
    // Asked each time, not kept: signing in or out of `gh` takes effect
    // without restarting Threshold. Only a preview not yet shown asks.
    // An app opened from the Finder doesn't get the shell's PATH.
    for gh in ["gh", "/opt/homebrew/bin/gh", "/usr/local/bin/gh", "/usr/bin/gh"] {
        let Ok(out) = std::process::Command::new(gh).args(["auth", "token", "--hostname", "github.com"]).output() else { continue };
        let t = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if out.status.success() && !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Some(t);
        }
    }
    None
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

/// What came back when GitHub didn't send the pull request or issue.
#[derive(Debug, Default)]
pub struct Answer {
    /// GitHub itself answered: it names every answer with a request id.
    /// Without one, something in between did, such as a proxy.
    pub from_github: bool,
    /// GitHub says the organisation requires single sign-on.
    pub sso: bool,
    /// GitHub says no requests are left for now.
    pub limited: bool,
    /// The request carried the gh tool's sign-in.
    pub token: bool,
}

/// Why there is no preview, as the hover card says it. A cause is named
/// only when the answer shows it; otherwise the card says who answered
/// and with what.
pub fn why_no_preview(status: u16, a: &Answer) -> String {
    if !a.from_github {
        return format!("The network answered {status} before GitHub did, perhaps a proxy or firewall.");
    }
    match status {
        404 if a.token => "GitHub has no such pull request or issue that you can see.".to_string(),
        404 => "GitHub didn't find it. If the repository is private, sign in with the gh command-line tool for a preview.".to_string(),
        401 => "GitHub didn't accept the gh tool's sign-in. Run gh auth login again for a preview.".to_string(),
        _ if status == 429 || a.limited => "GitHub is limiting requests for now.".to_string(),
        403 if a.sso => "GitHub refused access to it: the organisation requires single sign-on, so the gh tool's sign-in needs authorising for it.".to_string(),
        _ => format!("GitHub answered {status}, so there's no preview."),
    }
}

/// The pull request or issue `#number` in the open review's GitHub repo,
/// from GitHub. An error says why there is no preview; the link works
/// either way.
#[tauri::command]
pub async fn github_issue(app: AppHandle, number: u64) -> Result<IssueCite, String> {
    let gh = github_remote(app).await.ok_or("This review's repository isn't on GitHub.")?;
    let key = format!("{}/{}#{number}", gh.owner, gh.name);
    if let Some(hit) = ISSUES.lock().unwrap().get(&key) {
        return Ok(hit.clone());
    }
    let client = reqwest::Client::builder().timeout(Duration::from_secs(8)).build().map_err(|e| e.to_string())?;
    let mut req = client
        .get(format!("https://api.github.com/repos/{}/{}/issues/{number}", gh.owner, gh.name))
        .header("User-Agent", "Threshold")
        .header("Accept", "application/vnd.github+json");
    let token = tokio::task::spawn_blocking(gh_token).await.ok().flatten();
    if let Some(t) = &token {
        req = req.header("Authorization", format!("Bearer {t}"));
    }
    let res = req.send().await.map_err(|_| "GitHub couldn't be reached.".to_string())?;
    let status = res.status().as_u16();
    if !(200..300).contains(&status) {
        let header = |h: &str| res.headers().get(h).map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned());
        return Err(why_no_preview(status, &Answer {
            from_github: header("x-github-request-id").is_some(),
            sso: header("x-github-sso").is_some_and(|v| v.starts_with("required")),
            limited: header("x-ratelimit-remaining").as_deref() == Some("0"),
            token: token.is_some(),
        }));
    }
    let text = res.text().await.map_err(|e| e.to_string())?;
    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let issue = issue_from_json(number, &json).ok_or("GitHub's answer had no title.")?;
    ISSUES.lock().unwrap().insert(key, issue.clone());
    Ok(issue)
}

// --- Files and definitions the conversation names ----------------------
//
// "`DynamicFieldsModelSerializer` (api/serializers/utils.py:172)" points
// at code. A path that names exactly one file of the review's repo at the
// commit under review, and a name with exactly one `class`/`def`-style
// definition there, become links; anything else stays plain.

/// Each repo of the open review, with its name in a review across repos
/// and the commit its files are read at: the pinned head, else what the
/// revision's right side names now.
fn heads(app: &AppHandle) -> Vec<(Option<String>, String, String)> {
    let Some(log) = session_path_for(app) else { return vec![] };
    let revision = tauri::Manager::state::<crate::SessionState>(app).revision.lock().unwrap().clone();
    heads_of(&log, revision.as_deref())
}

/// The commit a revision's right side names, or "" for the working tree,
/// which is the right side of a one-commit spec (and of no spec at all).
fn right_of(repo: &str, spec: Option<&str>) -> Option<String> {
    let spec = spec.map(str::trim).filter(|r| !r.is_empty())?;
    match threshold_core::parse_range(spec) {
        threshold_core::Range::MergeBase { right, .. } | threshold_core::Range::Endpoints { right, .. } => crate::rev_parse_commit(repo, &right).ok(),
        threshold_core::Range::WorkingTree { .. } => Some(String::new()),
    }
}

fn heads_of(log: &Path, revision: Option<&str>) -> Vec<(Option<String>, String, String)> {
    let parts = multi::parts_of(log);
    if !parts.is_empty() {
        let pins = multi::pins_of(log, &parts, revision);
        return parts
            .iter()
            .filter_map(|p| {
                let pinned = pins.as_ref().and_then(|ps| ps.iter().find(|x| x.name == p.name)).map(|x| x.pin().head);
                let head = pinned.or_else(|| right_of(&p.repo, Some(&p.revision)))?;
                Some((Some(p.name.clone()), p.repo.clone(), head))
            })
            .collect();
    }
    let Some(repo) = repo_of(log) else { return vec![] };
    let pinned = threshold_core::current_pin(log, revision).map(|(p, _)| p.head);
    let head = pinned.or_else(|| match revision.map(str::trim).filter(|r| !r.is_empty()) {
        Some(_) => right_of(&repo, revision),
        None => Some(String::new()),
    });
    head.map(|h| vec![(None, repo, h)]).unwrap_or_default()
}

/// Every file at `head` in `repo`, kept: a commit's tree never changes.
/// With no head, the working tree's files, tracked or not (not ignored),
/// asked for each time.
fn tree(repo: &str, head: &str) -> std::sync::Arc<Vec<String>> {
    static TREES: LazyLock<Mutex<HashMap<(String, String), std::sync::Arc<Vec<String>>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    let split = |listed: String| std::sync::Arc::new(listed.split('\0').filter(|f| !f.is_empty()).map(str::to_string).collect::<Vec<_>>());
    if head.is_empty() {
        return split(git_quiet(repo, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"]).unwrap_or_default());
    }
    let key = (repo.to_string(), head.to_string());
    if let Some(t) = TREES.lock().unwrap().get(&key) {
        return t.clone();
    }
    let files = split(git_quiet(repo, &["ls-tree", "-r", "-z", "--name-only", "--full-tree", head]).unwrap_or_default());
    let mut trees = TREES.lock().unwrap();
    // A few revisions' worth, not every one ever opened.
    if trees.len() >= 16 {
        trees.clear();
    }
    trees.insert(key, files.clone());
    files
}

/// The one file `path` names among `heads`: the path itself from a repo's
/// root, or the only file whose path ends with it. As the review shows
/// it: under its repo's name in a review across repos.
fn resolve_path(heads: &[(Option<String>, String, String)], path: &str) -> Option<String> {
    resolve_path_with(heads, path, &mut HashMap::new())
}

/// [`resolve_path`], with the file lists of this batch kept across paths:
/// a working tree is listed once per batch, not once per path.
fn resolve_path_with(heads: &[(Option<String>, String, String)], path: &str, trees: &mut HashMap<(String, String), std::sync::Arc<Vec<String>>>) -> Option<String> {
    let path = path.trim().trim_start_matches("./").trim_start_matches('/');
    if path.is_empty() || path.len() > 400 || path.contains('\0') || path.split('/').any(|c| c == ".." || c.is_empty()) {
        return None;
    }
    // In a review across repos, a path may start with the repo's name;
    // if it names nothing there, it is tried as an ending everywhere.
    let named: Vec<_> = heads.iter().filter_map(|(n, r, h)| {
        let rest = path.strip_prefix(n.as_deref()?)?.strip_prefix('/')?;
        Some((n.clone(), r.clone(), h.clone(), rest))
    }).collect();
    let everywhere: Vec<(Option<String>, String, String, &str)> = heads.iter().map(|(n, r, h)| (n.clone(), r.clone(), h.clone(), path)).collect();
    if !named.is_empty() {
        if let Some(f) = find_in(&named, trees) {
            return Some(f);
        }
    }
    find_in(&everywhere, trees)
}

/// The one file the tries name: a whole path if exactly one repo has it,
/// else the only file anywhere ending with it.
fn find_in(tries: &[(Option<String>, String, String, &str)], trees: &mut HashMap<(String, String), std::sync::Arc<Vec<String>>>) -> Option<String> {
    let shown = |name: &Option<String>, f: &str| match name { Some(n) => format!("{n}/{f}"), None => f.to_string() };
    let mut exact = vec![];
    let mut ending = vec![];
    for (name, repo, head, want) in tries {
        let files = trees.entry((repo.clone(), head.clone())).or_insert_with(|| tree(repo, head)).clone();
        let suffix = format!("/{want}");
        if files.iter().any(|f| f == want) {
            exact.push(shown(name, want));
        }
        ending.extend(files.iter().filter(|f| f.ends_with(&suffix)).take(2).map(|f| shown(name, f)));
    }
    if exact.len() == 1 {
        return exact.pop();
    }
    (exact.is_empty() && ending.len() == 1).then(|| ending.remove(0))
}

/// Words that start a definition, in the languages people mostly review.
const DEFINES: &[&str] = &["class", "def", "function", "fn", "func", "fun", "struct", "enum", "trait", "interface", "type", "module", "object"];
/// Words that may come before one: `export default async function`.
const MODIFIERS: &str = "export|pub|pub\\([a-z]+\\)|default|async|abstract|public|private|protected|internal|static|final|data|sealed|open|unsafe|declare|const|case|inline|value|annotation|enum|override|suspend|operator|infix|tailrec|readonly|extern|virtual";
/// Words that bind a name at the top of a file: `export const getProject = …`.
const BINDS: &[&str] = &["const", "let", "var", "val"];
/// Words that make `word(…) {` a statement rather than a method's
/// definition: `if (x) {`, `for x in items(y) {`, `new Foo(x) {`.
const STATEMENTS: &[&str] = &[
    "if", "else", "for", "while", "switch", "match", "catch", "return", "new", "await", "throw", "yield", "case", "in", "do", "with",
    "synchronized", "using", "lock", "foreach", "when", "try", "loop", "elif", "unless", "until",
];
/// Files whose methods are written `name(args) {`, with no keyword. In
/// other languages that shape is a call (Kotlin's `repeat(3) {`).
const SHORTHAND: &[&str] = &["js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "vue", "svelte", "java", "cs", "c", "h", "cc", "cpp", "cxx", "hpp", "hh", "m", "mm", "dart", "groovy"];
/// Words that open a type whose body holds methods: the `ProjectService`
/// of `ProjectService.update`. Rust's `impl` counts.
const TYPES: &[&str] = &["class", "struct", "interface", "trait", "enum", "object", "impl", "module", "namespace", "record"];

/// Whether `name` could be a defined name: one identifier, not a keyword.
pub fn is_identifier(name: &str) -> bool {
    let mut cs = name.chars();
    (2..=80).contains(&name.len())
        && cs.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && cs.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !DEFINES.contains(&name)
}

/// The identifier `s` starts with.
fn ident_prefix(s: &str) -> &str {
    let end = s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(s.len());
    &s[..end]
}

fn is_modifier(w: &str) -> bool {
    MODIFIERS.split('|').any(|m| m == w) || (w.starts_with("pub(") && w.ends_with(')'))
}

/// What a definition line defines: the name, and for a Go method the type
/// it belongs to (`func (s *Store) Save()` is `Store`'s `Save`).
#[derive(Debug, PartialEq, Eq)]
struct Def<'a> {
    name: &'a str,
    owner: Option<&'a str>,
}

/// The name `line` of `file` defines, in any of the shapes the grep in
/// [`resolve_names`] looks for.
fn defined_on<'a>(line: &'a str, file: &str) -> Option<Def<'a>> {
    keyword_def(line).or_else(|| binding_def(line)).or_else(|| method_def(line, file))
}

/// `class Name`, `def Name`, `func (r *Type) Name` …
fn keyword_def(line: &str) -> Option<Def<'_>> {
    let mut words = line.split_whitespace();
    while let Some(w) = words.next() {
        if !DEFINES.contains(&w) {
            // Only modifiers come first: `static int f(struct shelf *s)`
            // defines `f`, not `shelf`.
            if is_modifier(w) {
                continue;
            }
            return None;
        }
        if w == "func" {
            // Where the word ends in the line, to read a Go receiver.
            let at = w.as_ptr() as usize - line.as_ptr() as usize + w.len();
            let rest = line[at..].trim_start();
            if let Some(inner) = rest.strip_prefix('(') {
                let close = inner.find(')')?;
                let owner = inner[..close].split_whitespace().last().map(|t| ident_prefix(t.trim_start_matches(['*', '&'])));
                let name = ident_prefix(inner[close + 1..].trim_start());
                return (!name.is_empty()).then_some(Def { name, owner: owner.filter(|o| !o.is_empty()) });
            }
        }
        let mut next = words.next()?;
        // `enum class Foo`: the name follows the last keyword; `fun <T>
        // List<T>.first()`: type parameters come first.
        while DEFINES.contains(&next) || next.starts_with('<') {
            next = words.next()?;
        }
        let name = ident_prefix(next);
        // `fun Shelf.reindex()`: Kotlin's extension defines `reindex`, for
        // `Shelf`, not `Shelf` itself.
        if w == "fun" {
            let after = next[name.len()..].trim_start_matches(|c| c != '.' && c != '(');
            if let Some(ext) = after.strip_prefix('.') {
                let method = ident_prefix(ext);
                return (!method.is_empty() && !name.is_empty()).then_some(Def { name: method, owner: Some(name) });
            }
        }
        return (!name.is_empty()).then_some(Def { name, owner: None });
    }
    None
}

/// `export const getProject = …` or `val limit: Int = 3`, at the top of
/// a file only: a local variable isn't what a reviewer is pointed at.
fn binding_def(line: &str) -> Option<Def<'_>> {
    if line.starts_with(char::is_whitespace) {
        return None;
    }
    let mut words = line.split_whitespace();
    while let Some(w) = words.next() {
        if BINDS.contains(&w) {
            let next = words.next()?;
            let name = ident_prefix(next);
            if name.is_empty() || DEFINES.contains(&name) || BINDS.contains(&name) {
                return None;
            }
            let after = next[name.len()..].trim_start();
            let after = if after.is_empty() { words.next().unwrap_or("") } else { after };
            let binds = (after.starts_with(':') && !after.starts_with("::")) || (after.starts_with('=') && !after.starts_with("=="));
            return binds.then_some(Def { name, owner: None });
        }
        if !is_modifier(w) {
            return None;
        }
    }
    None
}

/// `async getProject(id) {` or `public Project getProject(String id) {`:
/// a method written without a keyword, in a language that has them.
fn method_def<'a>(line: &'a str, file: &str) -> Option<Def<'a>> {
    let ext = file.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    if !SHORTHAND.contains(&ext.as_str()) {
        return None;
    }
    let body = line.trim().strip_suffix('{')?.trim_end();
    let open = body.find('(')?;
    let close = body.rfind(')')?;
    if body.matches('(').count() != 1 || body.matches(')').count() != 1 || close < open {
        return None;
    }
    if body[open..close].contains(['"', '\'', '`']) || body[close + 1..].contains(['=', ';', '{', '}']) {
        return None;
    }
    // Annotations on the same line: `@Override public String toString() {`.
    let mut words: Vec<&str> = body[..open].split_whitespace().skip_while(|w| w.starts_with('@')).collect();
    let last = words.pop()?;
    // `get<T>`: the name before its type parameters; `*make`: C's pointer.
    let last = last.split('<').next().unwrap_or(last).trim_start_matches(['*', '&']);
    // `Shelf::reindex`: C++'s method defined outside its class.
    let (owner, last) = match last.rsplit_once("::") {
        Some((ty, n)) => (Some(ty.rsplit("::").next().unwrap_or(ty)), n),
        None => (None, last),
    };
    let name = ident_prefix(last);
    let word = |w: &&str| w.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && w.chars().all(|c| c.is_ascii_alphanumeric() || "_<>,.?*&:[]".contains(c));
    // In C, C++, Objective-C, Java and C# a method has a return type or a
    // modifier before it; `FOR_EACH_BOOK(b, s) {` and `TEST(a, b) {` are
    // macros being used.
    let typed = matches!(ext.as_str(), "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "m" | "mm" | "java" | "cs");
    // A constructor (`public Foo(int x) {`, Dart's `Thing(this.x) {`,
    // C++'s `Shelf::Shelf() {`) is its class, not a second definition of
    // it: a capitalised name with nothing but modifiers before it.
    let constructor = owner == Some(name) || (name.starts_with(|c: char| c.is_ascii_uppercase()) && words.iter().all(|w| is_modifier(w)));
    let fine = name.len() == last.len()
        && !constructor
        && is_identifier(name)
        && !STATEMENTS.contains(&name)
        && (!typed || !words.is_empty())
        && owner.is_none_or(|o| !o.is_empty() && ident_prefix(o).len() == o.len())
        && words.iter().all(|w| word(w) && !STATEMENTS.contains(w) && !DEFINES.contains(w));
    fine.then_some(Def { name, owner })
}

/// The type a line opens, if it opens one: `class Shelf`, `impl Shelf`,
/// `impl Display for Shelf`.
fn type_on(line: &str) -> Option<String> {
    // `export const http = {`: an object whose methods are `http.get`.
    if line.trim_end().ends_with('{') {
        if let Some(d) = binding_def(line) {
            return Some(d.name.to_string());
        }
    }
    // Type parameters say nothing of which type it is: `impl<K, V> Map<K, V>`
    // reads as `impl Map`.
    let mut plain = String::with_capacity(line.len());
    let mut depth = 0usize;
    for c in line.chars() {
        match c {
            '<' => depth += 1,
            '>' if depth > 0 => depth -= 1,
            _ if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    let line = plain.as_str();
    let mut words = line.split_whitespace();
    while let Some(w) = words.next() {
        if !TYPES.contains(&w) {
            if is_modifier(w) {
                continue;
            }
            return None;
        }
        let mut next = words.next()?;
        while TYPES.contains(&next) {
            next = words.next()?;
        }
        if w == "impl" {
            // `impl<T> Trait for Type`: the type after `for`, else the first.
            let rest: Vec<&str> = std::iter::once(next).chain(words).collect();
            let at = rest.iter().position(|x| *x == "for").map_or(0, |i| i + 1);
            let name = ident_prefix(rest.get(at)?);
            return (!name.is_empty()).then(|| name.to_string());
        }
        let name = ident_prefix(next);
        return (!name.is_empty()).then(|| name.to_string());
    }
    None
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// Where a name is defined.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Place {
    pub file: String,
    pub line: u64,
}

/// A name as the conversation cites it: `handle_changes`, or qualified,
/// `app.services.handle_changes`, `ProjectService.update`, `Store::save`.
fn split_qualified(asked: &str) -> Option<(Vec<&str>, &str)> {
    let parts: Vec<&str> = asked.split("::").flat_map(|p| p.split('.')).collect();
    let (name, qual) = parts.split_last()?;
    let segment = |s: &&str| !s.is_empty() && s.len() <= 80 && ident_prefix(s).len() == s.len() && !s.starts_with(|c: char| c.is_ascii_digit());
    (parts.len() <= 6 && is_identifier(name) && qual.iter().all(segment)).then(|| (qual.to_vec(), *name))
}

/// Whether `file` is the module `qual` names: `app/services.py`,
/// `app/services/__init__.py` or `app/services/index.ts` for `app.services`.
fn module_is(file: &str, qual: &[&str]) -> bool {
    if qual.is_empty() {
        return false;
    }
    let stem = match file.rsplit_once('/') {
        Some((dir, base)) => format!("{dir}/{}", base.split('.').next().unwrap_or(base)),
        None => file.split('.').next().unwrap_or(file).to_string(),
    };
    let mut parts: Vec<&str> = stem.split('/').collect();
    // A Go package is its folder, whatever its files are called.
    if file.ends_with(".go") && parts.len() > 1 && parts[..parts.len() - 1].ends_with(qual) {
        return true;
    }
    if parts.len() > 1 && matches!(parts.last(), Some(&"__init__" | &"index" | &"mod")) {
        parts.pop();
    }
    parts.ends_with(qual)
}

/// A definition found by the grep, before it is known to be the one.
struct Found {
    place: Place,
    repo: String,
    head: String,
    file: String,
    owner: Option<String>,
    /// Not indented: a module's own, not a method of something in it.
    top: bool,
}

/// The text of `file` at `head` in `repo` (the working tree for no head).
fn text_at(repo: &str, head: &str, file: &str) -> Option<String> {
    if head.is_empty() {
        let path = Path::new(repo).join(file);
        return std::fs::read_to_string(path).ok();
    }
    git_quiet(repo, &["show", &format!("{head}:{file}")])
}

/// The files at `head` (the working tree for no head) that hold the word
/// `word`.
fn files_naming(repo: &str, head: &str, word: &str) -> std::collections::HashSet<String> {
    let mut args = vec!["grep", "-z", "-l", "-I", "-w", "-F", "--no-color", "-e", word];
    if head.is_empty() {
        args.push("--untracked");
    } else {
        args.push(head);
    }
    args.push("--");
    let prefix = format!("{head}:");
    git_quiet(repo, &args)
        .unwrap_or_default()
        .split('\0')
        .filter(|f| !f.is_empty())
        .map(|f| if head.is_empty() { f.to_string() } else { f.strip_prefix(&prefix).unwrap_or(f).to_string() })
        .collect()
}

/// The type whose body holds line `line` of `text`: the nearest type
/// opened above it, less indented than it.
fn enclosing_type(text: &str, line: u64) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let at = usize::try_from(line).ok()?.checked_sub(1)?;
    let own = indent_of(lines.get(at)?);
    // The block it sits in is the nearest line above that is less
    // indented, skipping blank lines, comments and a brace on its own
    // line. If that isn't a type (a function, an `if`), it isn't a method.
    let code = |l: &&&str| {
        let t = l.trim();
        !(t.is_empty() || t == "{" || t.starts_with("//") || t.starts_with('#') || t.starts_with("/*") || t.starts_with('*'))
    };
    let block = lines[..at].iter().rev().filter(code).find(|l| indent_of(l) < own)?;
    type_on(block)
}

/// For each of `names`, its definition, when the review's repos have
/// exactly one: a line that reads `class Name`, `def Name`, `function
/// Name`, a top-level `const Name =`, a method `Name(…) {` and so on, as
/// a grep for them would find. A qualified name, `module.Name` or
/// `Type.Name`, is the one definition in that module, or in that type's
/// body.
fn resolve_names(heads: &[(Option<String>, String, String)], names: &[String]) -> HashMap<String, Place> {
    let asked: Vec<(&String, Vec<&str>, &str)> = names.iter().filter_map(|n| split_qualified(n).map(|(q, last)| (n, q, last))).take(100).collect();
    if asked.is_empty() {
        return HashMap::new();
    }
    let mut wanted: Vec<&str> = asked.iter().map(|(_, _, last)| *last).collect();
    wanted.sort_unstable();
    wanted.dedup();
    let alternation = wanted.join("|");
    let keyword = format!("^[[:space:]]*(({MODIFIERS})[[:space:]]+)*({})[[:space:]]+(<[^>]*>[[:space:]]*)?([A-Za-z_][A-Za-z0-9_<>,]*\\.)?({alternation})([^A-Za-z0-9_]|$)", DEFINES.join("|"));
    let receiver = format!("^[[:space:]]*func[[:space:]]*\\([^)]*\\)[[:space:]]*({alternation})([^A-Za-z0-9_]|$)");
    let binding = format!("^(({MODIFIERS})[[:space:]]+)*({})[[:space:]]+({alternation})[[:space:]]*[:=]", BINDS.join("|"));
    let method = format!("^[[:space:]]*([@A-Za-z_][]A-Za-z0-9_<>,.?*&:[]*[[:space:]]+)*[*&]*([A-Za-z_][A-Za-z0-9_]*::)*({alternation})[[:space:]]*(<[^>]*>)?[[:space:]]*\\([^()]*\\)[^{{}};=()]*\\{{[[:space:]]*$");
    let mut seen: HashMap<&str, Vec<Found>> = HashMap::new();
    for (name, repo, head) in heads {
        // `-z`: the file name and line number end with NUL, whatever the
        // path holds.
        // Prose is left out: a README's example of a class is not a
        // second definition of it.
        let mut args = vec!["grep", "-z", "-n", "-I", "-E", "--no-color", "-e", &keyword, "-e", &receiver, "-e", &binding, "-e", &method];
        if head.is_empty() {
            args.push("--untracked");
        } else {
            args.push(head);
        }
        args.extend(["--", ".", ":(exclude)*.md", ":(exclude)*.markdown", ":(exclude)*.mdx", ":(exclude)*.rst", ":(exclude)*.txt", ":(exclude)*.adoc", ":(exclude)*.ipynb"]);
        let Some(out) = git_quiet(repo, &args) else { continue };
        for line in out.lines() {
            let mut f = line.splitn(3, '\0');
            let (Some(file), Some(n), Some(text)) = (f.next(), f.next(), f.next()) else { continue };
            let file = if head.is_empty() { file } else { file.strip_prefix(&format!("{head}:")).unwrap_or(file) };
            let (Ok(n), Some(def)) = (n.parse::<u64>(), defined_on(text, file)) else { continue };
            let Some(key) = wanted.iter().find(|w| **w == def.name) else { continue };
            let shown = match name { Some(r) => format!("{r}/{file}"), None => file.to_string() };
            seen.entry(key).or_default().push(Found {
                place: Place { file: shown, line: n },
                repo: repo.clone(),
                head: head.clone(),
                file: file.to_string(),
                owner: def.owner.map(str::to_string),
                top: !text.starts_with(char::is_whitespace),
            });
        }
    }
    // Each file read once, for the types around its methods, and only a
    // file that names the type at all: one grep per type, not one read
    // per candidate.
    let mut texts: HashMap<(String, String, String), Option<String>> = HashMap::new();
    let mut naming: HashMap<(String, String, String), std::collections::HashSet<String>> = HashMap::new();
    let mut out = HashMap::new();
    for (asked, qual, last) in asked {
        let Some(found) = seen.get(last) else { continue };
        let hits: Vec<&Found> = if qual.is_empty() {
            found.iter().collect()
        } else {
            let (ty, module) = qual.split_last().expect("qualified");
            found
                .iter()
                .filter(|f| {
                    if f.top && module_is(&f.file, &qual) {
                        return true;
                    }
                    if !(module.is_empty() || module_is(&f.file, module)) {
                        return false;
                    }
                    if f.owner.as_deref() == Some(*ty) {
                        return true;
                    }
                    let mentions = naming.entry((f.repo.clone(), f.head.clone(), ty.to_string())).or_insert_with(|| files_naming(&f.repo, &f.head, ty));
                    if !mentions.contains(&f.file) {
                        return false;
                    }
                    let text = texts.entry((f.repo.clone(), f.head.clone(), f.file.clone())).or_insert_with(|| text_at(&f.repo, &f.head, &f.file));
                    text.as_deref().and_then(|t| enclosing_type(t, f.place.line)).as_deref() == Some(*ty)
                })
                .collect()
        };
        if let [one] = hits.as_slice() {
            out.insert(asked.clone(), one.place.clone());
        }
    }
    out
}

/// What the conversation's paths and names point at.
#[derive(Serialize, Default)]
pub struct CodeCites {
    /// Each path that names one file, with that file as the review shows it.
    pub paths: HashMap<String, String>,
    /// Each name with one definition, and where it is.
    pub names: HashMap<String, Place>,
}

/// Look up the paths and names a message cites in the open review's
/// repos, at the commit under review.
#[tauri::command]
pub async fn cite_code(app: AppHandle, paths: Vec<String>, names: Vec<String>) -> CodeCites {
    let heads = heads(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let mut trees = HashMap::new();
        let paths = paths.into_iter().take(200).filter_map(|p| resolve_path_with(&heads, &p, &mut trees).map(|f| (p, f))).collect();
        CodeCites { paths, names: resolve_names(&heads, &names) }
    })
    .await
    .unwrap_or_default()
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

    fn code_repo() -> tempfile::TempDir {
        let dir = repo();
        let p = dir.path();
        std::fs::create_dir_all(p.join("api/serializers")).unwrap();
        std::fs::create_dir_all(p.join("web/api/serializers")).unwrap();
        std::fs::write(p.join("api/serializers/utils.py"), "import x\n\nclass DynamicFieldsModelSerializer(ModelSerializer):\n    pass\n").unwrap();
        std::fs::write(p.join("api/serializers/product_variant.py"), "class ProductVariantSerializer(DynamicFieldsModelSerializer):\n    exclude = ('shopify_variants',)\n\ndef helper():\n    pass\n").unwrap();
        std::fs::write(p.join("web/api/serializers/utils.py"), "def helper():\n    pass\n").unwrap();
        std::fs::write(p.join("web/app.ts"), "export default async function render(x) {}\nexport class Shelf {}\nexport const enum Mode { A }\n").unwrap();
        std::fs::write(p.join("web/kinds.kt"), "enum class Colour { RED }\n").unwrap();
        std::fs::write(p.join("web/lib.rs"), "pub const fn limit() -> u8 { 1 }\n").unwrap();
        std::fs::write(p.join("web/main.go"), "func Serve() {}\n").unwrap();
        run(p, &["add", "."]);
        run(p, &["commit", "-q", "-m", "code"]);
        dir
    }

    #[test]
    fn a_path_names_a_file_by_its_whole_path_or_a_unique_ending() {
        let dir = code_repo();
        let p = dir.path().to_str().unwrap().to_string();
        let head = run(dir.path(), &["rev-parse", "HEAD"]);
        let heads = vec![(None, p, head)];
        assert_eq!(resolve_path(&heads, "api/serializers/product_variant.py").as_deref(), Some("api/serializers/product_variant.py"));
        assert_eq!(resolve_path(&heads, "serializers/product_variant.py").as_deref(), Some("api/serializers/product_variant.py"));
        assert_eq!(resolve_path(&heads, "product_variant.py").as_deref(), Some("api/serializers/product_variant.py"));
        // Two files end with it; the whole path wins over an ending.
        assert_eq!(resolve_path(&heads, "serializers/utils.py"), None);
        assert_eq!(resolve_path(&heads, "api/serializers/utils.py").as_deref(), Some("api/serializers/utils.py"));
        assert_eq!(resolve_path(&heads, "nope.py"), None);
        assert_eq!(resolve_path(&heads, "../etc/passwd"), None);
        assert_eq!(resolve_path(&heads, "tils.py"), None);
    }

    #[test]
    fn a_name_links_only_when_it_has_one_definition() {
        let dir = code_repo();
        let p = dir.path().to_str().unwrap().to_string();
        let head = run(dir.path(), &["rev-parse", "HEAD"]);
        let heads = vec![(None, p, head)];
        let names: Vec<String> = ["DynamicFieldsModelSerializer", "ProductVariantSerializer", "ModelSerializer", "helper", "render", "Shelf", "class", "only="].iter().map(|s| s.to_string()).collect();
        let found = resolve_names(&heads, &names);
        assert_eq!(found.get("DynamicFieldsModelSerializer"), Some(&Place { file: "api/serializers/utils.py".into(), line: 3 }));
        assert_eq!(found.get("ProductVariantSerializer"), Some(&Place { file: "api/serializers/product_variant.py".into(), line: 1 }));
        assert_eq!(found.get("render"), Some(&Place { file: "web/app.ts".into(), line: 1 }));
        assert_eq!(found.get("Shelf"), Some(&Place { file: "web/app.ts".into(), line: 2 }));
        let more = resolve_names(&heads, &["Mode".into(), "Colour".into(), "limit".into(), "Serve".into()]);
        assert_eq!(more.get("Mode").map(|p| p.line), Some(3));
        assert_eq!(more.get("Colour").map(|p| p.file.as_str()), Some("web/kinds.kt"));
        assert_eq!(more.get("limit").map(|p| p.file.as_str()), Some("web/lib.rs"));
        assert_eq!(more.get("Serve").map(|p| p.file.as_str()), Some("web/main.go"));
        // An example in the docs is not a second definition.
        std::fs::write(dir.path().join("README.md"), "```py\nclass ProductVariantSerializer:\n```\n").unwrap();
        run(dir.path(), &["add", "."]);
        run(dir.path(), &["commit", "-q", "-m", "docs"]);
        let head2 = run(dir.path(), &["rev-parse", "HEAD"]);
        let heads2 = vec![(None, dir.path().to_str().unwrap().to_string(), head2)];
        assert!(resolve_names(&heads2, &["ProductVariantSerializer".to_string()]).contains_key("ProductVariantSerializer"));
        // Defined nowhere here, defined twice, or not a name at all.
        for n in ["ModelSerializer", "helper", "class", "only="] {
            assert!(!found.contains_key(n), "{n}");
        }
    }

    #[test]
    fn methods_bindings_and_go_receivers_are_definitions() {
        let d = |line: &str, file: &str| defined_on(line, file).map(|d| (d.name.to_string(), d.owner.map(str::to_string)));
        let named = |n: &str| Some((n.to_string(), None));
        assert_eq!(d("export const getProject = async (id) => {", "api.ts"), named("getProject"));
        assert_eq!(d("const LIMIT: u8 = 3;", "lib.rs"), named("LIMIT"));
        assert_eq!(d("val limit: Int = 3", "a.kt"), named("limit"));
        assert_eq!(d("  async getProject(id: string): Promise<Project> {", "api.ts"), named("getProject"));
        assert_eq!(d("    public Project getProject(String id) throws IOException {", "P.java"), named("getProject"));
        assert_eq!(d("func (s *ProjectService) Update(ctx context.Context) error {", "svc.go"), Some(("Update".into(), Some("ProjectService".into()))));
        assert_eq!(d("fun update(x: Int): Int {", "a.kt"), named("update"));
        assert_eq!(d("fun Shelf.reindex(from: Int) {", "a.kt"), Some(("reindex".into(), Some("Shelf".into()))));
        assert_eq!(d("fun <T> List<T>.second(): T {", "a.kt"), Some(("second".into(), Some("List".into()))));
        assert_eq!(d("class Book(val t: String) {", "a.kt"), named("Book"));
        assert_eq!(d("static int count_books(const char *name, struct shelf *s) {", "shelf.c"), named("count_books"));
        assert_eq!(d("void Shelf::reindex(int from) {", "shelf.cpp"), Some(("reindex".into(), Some("Shelf".into()))));
        assert_eq!(d("    @Override public String toString() {", "A.java"), named("toString"));
        // Statements, calls and locals are not definitions.
        for (line, file) in [
            ("    const local = 1;", "a.ts"),
            ("const { a, b } = x;", "a.ts"),
            ("if (ready) {", "a.ts"),
            ("  } catch (e) {", "a.ts"),
            ("  for x in items(y) {", "a.rs"),
            ("  match parse(x) {", "a.rs"),
            ("  useEffect(() => {", "a.tsx"),
            ("  describe(\"x\", function () {", "a.test.ts"),
            ("  new Thread(r) {", "A.java"),
            ("  repeat(3) {", "a.kt"),
            ("  render(x) {", "a.py"),
            ("const same == 1", "a.ts"),
            ("  FOR_EACH_BOOK(book, *this) {", "shelf.cpp"),
            ("TEST(Shelf, Sorts) {", "shelf_test.cc"),
            ("    public Foo(int x) {", "Foo.java"),
            ("    public Bar() {", "Bar.cs"),
            ("  Thing(this.x) {", "thing.dart"),
            ("Shelf::Shelf(int n) {", "shelf.cpp"),
        ] {
            assert_eq!(defined_on(line, file), None, "{line}");
        }
    }

    #[test]
    fn a_qualified_name_is_the_definition_in_that_module_or_type() {
        let dir = repo();
        let p = dir.path();
        std::fs::create_dir_all(p.join("app/services")).unwrap();
        std::fs::create_dir_all(p.join("app/models")).unwrap();
        std::fs::create_dir_all(p.join("frontend/src")).unwrap();
        std::fs::write(p.join("app/services/__init__.py"), "def handle_changes(x):\n    pass\n").unwrap();
        std::fs::write(p.join("app/models/project.py"), "def handle_changes(x):\n    pass\n\nclass Other:\n    def update(self):\n        pass\n\nclass ProjectService:\n    def update(self):\n        pass\n\ndef update():\n    pass\n").unwrap();
        std::fs::write(p.join("frontend/src/api.ts"), "export class Client {\n  async getProject(id: string): Promise<P> {\n    return x;\n  }\n}\n\nexport const http = {\n  fetchAll(url) {\n    return x;\n  },\n};\n").unwrap();
        std::fs::write(p.join("frontend/src/store.go"), "package src\n\nfunc (s *Store) Save() error {\n\treturn nil\n}\n\nfunc (q Queue) Save() error {\n\treturn nil\n}\n").unwrap();
        std::fs::write(p.join("frontend/src/shelf.rs"), "pub struct Shelf;\n\nimpl<K, V> Map<K, V> {\n    fn put(&self) {}\n}\n\nimpl Display for Shelf {\n    fn fmt(&self) {}\n}\n\nimpl Other {\n    fn fmt(&self) {}\n}\n\nimpl Shelf {\n    fn save(&self) {}\n}\n\nfn outer() {\n    fn helper() {}\n}\n").unwrap();
        std::fs::write(p.join("frontend/src/book.kt"), "class Book(val t: String) {\n}\n\nfun Book.title(): String {\n    return t\n}\n").unwrap();
        std::fs::create_dir_all(p.join("internal/store")).unwrap();
        std::fs::write(p.join("internal/store/api.go"), "package store\n\nfunc Open() error {\n\treturn nil\n}\n").unwrap();
        std::fs::write(p.join("app/storage.py"), "class Storage:\n    def url(self):\n        pass\n\n    def gate(self):\n        pass\n\ndef gate():\n    pass\n\nif __name__ == '__main__':\n    def url():\n        pass\n").unwrap();
        run(p, &["add", "."]);
        run(p, &["commit", "-q", "-m", "services"]);
        let heads = vec![(None, p.to_str().unwrap().to_string(), run(p, &["rev-parse", "HEAD"]))];
        let ask: Vec<String> = ["app.services.handle_changes", "services.handle_changes", "handle_changes", "ProjectService.update", "project.ProjectService.update", "Other.update", "update", "Missing.update", "getProject", "Client.getProject", "Store.Save", "Queue::Save", "Save", "Shelf::fmt", "fmt", "1x.update", "Shelf::helper", "store.Open", "Storage.url", "storage.gate", "Storage.gate", "http.fetchAll", "Map::put", "Book", "Book.title"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let found = resolve_names(&heads, &ask);
        let at = |n: &str| found.get(n).map(|p| (p.file.as_str(), p.line));
        assert_eq!(at("app.services.handle_changes"), Some(("app/services/__init__.py", 1)));
        assert_eq!(at("services.handle_changes"), Some(("app/services/__init__.py", 1)));
        assert_eq!(at("ProjectService.update"), Some(("app/models/project.py", 9)));
        assert_eq!(at("project.ProjectService.update"), Some(("app/models/project.py", 9)));
        assert_eq!(at("Other.update"), Some(("app/models/project.py", 5)));
        assert_eq!(at("getProject"), Some(("frontend/src/api.ts", 2)));
        assert_eq!(at("Client.getProject"), Some(("frontend/src/api.ts", 2)));
        assert_eq!(at("http.fetchAll"), Some(("frontend/src/api.ts", 8)));
        assert_eq!(at("Store.Save"), Some(("frontend/src/store.go", 3)));
        assert_eq!(at("Queue::Save"), Some(("frontend/src/store.go", 7)));
        assert_eq!(at("Shelf::fmt"), Some(("frontend/src/shelf.rs", 8)));
        assert_eq!(at("Map::put"), Some(("frontend/src/shelf.rs", 4)));
        assert_eq!(at("Book"), Some(("frontend/src/book.kt", 1)));
        assert_eq!(at("Book.title"), Some(("frontend/src/book.kt", 4)));
        // Asked on its own, not alongside `Book`.
        let alone = resolve_names(&heads, &["Book.title".to_string()]);
        assert_eq!(alone.get("Book.title").map(|p| p.line), Some(4));
        assert_eq!(at("store.Open"), Some(("internal/store/api.go", 3)));
        // Under `if __name__`, not inside the class.
        assert_eq!(at("Storage.url"), Some(("app/storage.py", 2)));
        // The module's own function, not the method of the same name.
        assert_eq!(at("storage.gate"), Some(("app/storage.py", 8)));
        assert_eq!(at("Storage.gate"), Some(("app/storage.py", 5)));
        // Defined more than once, in no such type, or not a name.
        for n in ["handle_changes", "update", "Missing.update", "Save", "fmt", "1x.update", "Shelf::helper"] {
            assert_eq!(at(n), None, "{n}");
        }
    }

    #[test]
    fn a_missing_preview_names_its_cause_only_when_the_answer_shows_it() {
        let github = |sso, limited, token| Answer { from_github: true, sso, limited, token };
        // A proxy's 403 is not GitHub's, and not single sign-on.
        let proxy = why_no_preview(403, &Answer::default());
        assert!(proxy.contains("network answered 403") && !proxy.contains("sign-on"), "{proxy}");
        assert!(why_no_preview(404, &Answer::default()).contains("network answered 404"));
        assert!(why_no_preview(403, &github(true, false, true)).contains("single sign-on"));
        let plain = why_no_preview(403, &github(false, false, true));
        assert!(plain.contains("GitHub answered 403") && !plain.contains("sign-on"), "{plain}");
        assert!(why_no_preview(403, &github(false, true, false)).contains("limiting"));
        assert!(why_no_preview(429, &github(false, false, false)).contains("limiting"));
        assert!(why_no_preview(404, &github(false, false, false)).contains("private"));
        assert!(why_no_preview(404, &github(false, false, true)).contains("that you can see"));
        assert!(why_no_preview(401, &github(false, false, true)).contains("gh auth login"));
        assert!(why_no_preview(502, &github(false, false, false)).contains("502"));
    }

    #[test]
    fn in_a_review_across_repos_a_path_can_start_with_the_repos_name() {
        let a = code_repo();
        let b = repo();
        let heads = vec![
            (Some("server".to_string()), a.path().to_str().unwrap().to_string(), run(a.path(), &["rev-parse", "HEAD"])),
            (Some("web".to_string()), b.path().to_str().unwrap().to_string(), run(b.path(), &["rev-parse", "HEAD"])),
        ];
        assert_eq!(resolve_path(&heads, "server/web/app.ts").as_deref(), Some("server/web/app.ts"));
        assert_eq!(resolve_path(&heads, "web/a.txt").as_deref(), Some("web/a.txt"));
        assert_eq!(resolve_path(&heads, "app.ts").as_deref(), Some("server/web/app.ts"));
        assert_eq!(resolve_path(&heads, "a.txt"), None);
        // `web/` is a repo's name, but `web/app.ts` is only an ending in the other.
        assert_eq!(resolve_path(&heads, "web/app.ts").as_deref(), Some("server/web/app.ts"));
        let found = resolve_names(&heads, &["Shelf".to_string()]);
        assert_eq!(found.get("Shelf").map(|p| p.file.as_str()), Some("server/web/app.ts"));
    }

    #[test]
    fn a_pinned_review_reads_its_files_at_the_pinned_head() {
        let dir = code_repo();
        let p = dir.path().to_str().unwrap().to_string();
        let log = dir.path().join("review.jsonl");
        let head = run(dir.path(), &["rev-parse", "HEAD"]);
        std::fs::write(&log, format!("{{\"seq\":1,\"at_ms\":1,\"from\":\"agent\",\"revision\":\"HEAD~1...HEAD\",\"kind\":\"brief\",\"repo\":{p:?},\"title\":\"t\",\"summary\":\"s\",\"implications\":[]}}\n")).unwrap();
        let heads = heads_of(&log, Some("HEAD~1...HEAD"));
        assert_eq!(heads, vec![(None, p.clone(), head)]);
        // A review of uncommitted work reads the working tree, where a
        // new file and what it defines already are.
        assert_eq!(heads_of(&log, Some("HEAD")), vec![(None, p.clone(), String::new())]);
        std::fs::write(dir.path().join("fresh.py"), "class Fresh:\n    pass\n").unwrap();
        let wt = heads_of(&log, None);
        assert_eq!(resolve_path(&wt, "fresh.py").as_deref(), Some("fresh.py"));
        assert_eq!(resolve_names(&wt, &["Fresh".to_string()]).get("Fresh"), Some(&Place { file: "fresh.py".into(), line: 1 }));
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
        // A branch named like a hash is not the commit the hash names.
        let head = run(dir.path(), &["rev-parse", "HEAD"]);
        run(dir.path(), &["branch", &head[..8], "HEAD~1"]);
        assert_eq!(commit_in(&p, &head[..8]).unwrap().0.oid, head);
        run(dir.path(), &["tag", "20230518", "HEAD~1"]);
        assert!(commit_in(&p, "20230518").is_none());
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
        for url in ["https://gitlab.com/acme/shop", "/srv/git/shop.git", "https://github.com/acme", "https://github.com/acme/shop/tree/main", "git@github.com:../x", "git@gitlab.com:acme/shop.git", "C:/repos/shop", "https://git.example.com/mirror/@github.com/acme/shop"] {
            assert_eq!(github_of(url), None, "{url}");
        }
    }

    #[test]
    fn upstream_then_origin_wins_and_disagreeing_repos_give_no_remote() {
        let a = repo();
        run(a.path(), &["remote", "add", "fork", "git@github.com:other/shop.git"]);
        run(a.path(), &["remote", "add", "origin", "git@github.com:me/shop.git"]);
        let pa = a.path().to_str().unwrap().to_string();
        assert_eq!(github_remote_of(&pa), Some(GithubRepo { owner: "me".into(), name: "shop".into() }));
        let f = repo();
        run(f.path(), &["remote", "add", "origin", "git@github.com:me/shop.git"]);
        run(f.path(), &["remote", "add", "upstream", "git@github.com:acme/shop.git"]);
        assert_eq!(github_remote_of(f.path().to_str().unwrap()).map(|g| g.owner), Some("acme".to_string()));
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
