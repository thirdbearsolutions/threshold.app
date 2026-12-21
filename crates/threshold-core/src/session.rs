//! The review session log: an append-only JSONL conversation between the
//! agent that proposed a change and the human reviewing it.
//!
//! One file, both sides appending, both sides watching. Append-only is the
//! whole design: there is no shared mutable state to lock, a reader that
//! knows the last `seq` it saw can resume without re-reading, and a writer
//! never has to rewrite what someone else may have just added. A verdict
//! is simply the terminal event kind rather than a separate mechanism.
//!
//! Each line is one [`Event`]. A line that fails to parse is skipped
//! rather than failing the read: a half-written trailing line is a normal
//! thing to observe while the other side is mid-append, and discarding the
//! entire conversation because of it would be far worse than ignoring one
//! event that is about to be re-read a moment later.

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;

use crate::bundle::Chapter;
use crate::log::Verdict;

/// Why Claude marked a line, set when the review is pushed.
///
/// Three, deliberately: a fourth would be decoration, and a reviewer
/// cannot hold more than a few meanings at a glance. Each has to stay
/// clear of the colours already spoken for — green is approval and only
/// approval, and amber is the human's own voice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Flag {
    /// The load-bearing line. Read this one properly.
    Attention,
    /// The risky one, with the reason.
    Caution,
    /// Looks odd, is not. Exists to stop a question being wasted, and is
    /// usually the most useful of the three.
    Context,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mark {
    /// Read it, looks right.
    Ok,
    /// Read it, something is wrong.
    Concern,
    /// Explicitly back to unmarked, so a mark can be taken back without
    /// rewriting an append-only log.
    Clear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Author {
    Agent,
    Human,
    /// The tool itself, reporting a fact about what it was given.
    ///
    /// Deliberately a third voice. A diagnostic is not the human speaking
    /// — attributing "3 hunks are not in any chapter" to them would be a
    /// lie, and one that changes how an agent responds to it.
    Threshold,
}

/// One entry in the conversation.
///
/// `kind` is the tag, so the JSON stays flat and readable by eye — this
/// file is something a person may well `cat` while debugging a handoff.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Body {
    /// The agent's opening context: what this change is and what to watch
    /// for. Without it the human judges a wall of diff cold.
    Brief {
        title: String,
        summary: String,
        #[serde(default)]
        implications: Vec<String>,
        /// Absolute path to the repository this review is about.
        ///
        /// A review pushed into the inbox has no command line to carry
        /// this, so the log has to be self-describing: without it
        /// Threshold cannot render a review it did not itself launch.
        /// Optional so logs written before the inbox existed still load.
        #[serde(default)]
        repo: Option<String>,
        /// The stack this review is a layer of, when it is one: the same
        /// text on every layer's brief. A stack of four PRs, each on the
        /// one below, is four reviews with one `stack` and layers 1–4, so
        /// each layer keeps its own pin, narrative, flags and verdict,
        /// and Threshold lists them as one entry read in order.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stack: Option<String>,
        /// Where this review sits in its stack, from 1 at the bottom.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layer: Option<u32>,
        /// For a review that spans several repositories, in place of
        /// `repo`: each one's name, path and revision. See
        /// [`crate::repos`]. Empty for a review of one repo.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        repos: Vec<crate::repos::RepoPart>,
    },
    /// A human comment that is deliberately *not* a decision. Attached to
    /// a line when `file` is set, general otherwise.
    Note {
        text: String,
        #[serde(default)]
        file: Option<String>,
        #[serde(default)]
        line: Option<u32>,
        /// The text of the annotated line, captured at the time.
        ///
        /// Line numbers shift the moment the agent revises, so this is
        /// what actually lets the agent find the code again, and lets the
        /// UI tell that an annotation has gone stale.
        #[serde(default)]
        line_content: Option<String>,
        /// Chapter title, when the note is about a whole chapter of the
        /// narrative rather than a line. Some observations belong to a
        /// section and to no single line in it.
        #[serde(default)]
        chapter: Option<String>,
        /// The note or reply this continues.
        ///
        /// Without it a follow-up lands as a second unrelated note on the
        /// same line rather than joining the exchange, so the reviewer can
        /// open a thread but never continue one.
        #[serde(default)]
        in_reply_to: Option<u64>,
        /// Set when Claude marked this line while pushing the review,
        /// rather than answering something.
        ///
        /// A flagged note is a pointer, not a question — but it is still a
        /// note, so the reviewer can reply and it becomes an ordinary
        /// thread without any of the machinery having to change.
        #[serde(default)]
        flag: Option<Flag>,
    },
    /// The agent answering a note.
    Reply {
        text: String,
        #[serde(default)]
        in_reply_to: Option<u64>,
    },
    /// The agent's narrative reading of the diff: chapters of hunks in
    /// the order that explains the change.
    ///
    /// Tied to the revision on the event. A revision invalidates the
    /// bundle, because a narrative describing code that has since changed
    /// is worse than no narrative at all — it reads as authoritative
    /// while pointing at the wrong lines.
    Bundle {
        chapters: Vec<Chapter>,
    },
    /// Threshold resolving the review's revision spec to the two commits
    /// git actually compares, so every later render diffs those instead
    /// of re-asking a question whose answer moves.
    ///
    /// Written by Threshold rather than by the agent, because Threshold
    /// is the party that must not be fooled: a pin the agent supplied
    /// would be one more claim to audit rather than a fact. Recorded in
    /// the log rather than held in memory so a review reopened tomorrow,
    /// in an app that has since restarted, is still the same review.
    Pinned {
        /// The commit the diff starts from. Empty, and left out of the
        /// line, for a review across several repos, whose pins are in
        /// `repos`.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        base: String,
        /// The commit the diff ends at.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        head: String,
        /// SHA-256 of the diff text at the moment of pinning, so a
        /// verdict can name content rather than a revision spec. For a
        /// review across repos, the combined digest (see
        /// [`crate::repos::combined_digest`]).
        digest: String,
        /// Each repo's pin, for a review across several.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        repos: Vec<crate::repos::RepoPin>,
    },
    /// The agent changed the code; the diff under review moves to `to`.
    ///
    /// Deliberately *not* named `revision`: [`Event`] is serialised with
    /// this body flattened into it, and [`Event::revision`] already owns
    /// that JSON key. Two fields flattening onto one key do not conflict
    /// loudly — the event simply fails to deserialise and, because a
    /// malformed line is skipped by design, silently vanishes from the
    /// conversation.
    Revised {
        to: String,
        #[serde(default)]
        note: Option<String>,
        /// The agent is re-sending the review in place: a new brief,
        /// bundle and flags follow, and everything from before this
        /// event is history. One file stays the one review, so there is
        /// one inbox entry, one verdict and one log to watch, instead of
        /// a copy whose notes reach nobody. See [`current_view`].
        ///
        /// A field on `revised` rather than a kind of its own, so that
        /// everything a revision retires (the pin, the verdict, the
        /// diagnostics) is retired by a re-send too, and a Threshold that
        /// predates it reads it as the revision it also is.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        restart: bool,
    },
    /// Threshold reporting a problem with what the agent pushed.
    ///
    /// The agent is already tailing this log for notes and a verdict, so
    /// findings arrive on a channel it is watching without inventing a
    /// second one.
    Diagnostic {
        /// Stable machine-readable identifier, e.g. `bundle_incomplete`.
        code: String,
        message: String,
        #[serde(default)]
        detail: Vec<String>,
    },
    /// The reviewer has been through a chapter.
    ///
    /// Progress through the review, deliberately *not* a verdict: marking
    /// every chapter as fine must not silently become approval, because a
    /// reviewer may still reject on something the chapters do not
    /// capture. The global verdict stays the terminal act.
    ChapterMark {
        /// Chapter title. Not an index: a revised bundle reorders
        /// chapters, and an index would silently re-point a mark at
        /// different content — the failure the coverage audit exists to
        /// prevent. A renamed chapter loses its marks, which is right,
        /// since a chapter whose title changed is not obviously the same
        /// chapter.
        chapter: String,
        mark: Mark,
    },
    /// One side saying a thread is settled.
    ///
    /// An event rather than a flag on the note: the log is append-only,
    /// so settling a thread is part of the conversation's history, and
    /// who settled it is the event's `from`. The reviewer resolving a
    /// thread accepts the answer; the agent resolving one is its claim
    /// that it has dealt with it, which the reviewer may not share.
    ///
    /// Nothing reopens a thread but saying more in it: a note or reply
    /// after this event means it is live again. See [`resolution`].
    Resolved {
        /// The `seq` of the note that opened the thread, or of any
        /// message in it.
        thread: u64,
    },
    /// A decision the agent needs from the reviewer, raised so it can be
    /// tracked rather than left inside a reply where it scrolls away.
    ///
    /// Its own thread: the reviewer answers it with a note in reply to
    /// it, and the question is settled by a [`Body::Settled`] event.
    /// Numbered Q1, Q2… in log order (see [`questions`]), which is how
    /// either side refers to it, rather than by `seq`.
    Question {
        /// One line, plain text.
        title: String,
        /// More context, as Markdown.
        #[serde(default)]
        text: Option<String>,
        /// The choices on offer, as Markdown, one per item.
        #[serde(default)]
        options: Vec<String>,
        /// What the agent would do, as Markdown.
        #[serde(default)]
        recommendation: Option<String>,
        /// The `seq` of a message in the thread the question came up
        /// in. None for a question about the review as a whole.
        #[serde(default)]
        thread: Option<u64>,
    },
    /// A question is settled: answered by the reviewer's note
    /// `resolved_by`, or withdrawn by the agent.
    ///
    /// Either side can write it. The reviewer answering from the list of
    /// questions writes its note and then this, pointing at that note;
    /// the agent writes it for an answer that landed somewhere else.
    Settled {
        /// The `seq` of the question.
        question: u64,
        #[serde(default)]
        resolved_by: Option<u64>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        withdrawn: bool,
    },
    /// Where the agent has got to with the reviewer's notes: seen, being
    /// worked on, or dealt with. `of` names the notes by `seq`.
    ///
    /// A reply already says a note was answered. This is for the time
    /// before one: a change that takes minutes, or a note nobody has
    /// picked up at all, which looked the same until now. `threshold-log
    /// read` sends `seen` by itself for the notes it shows.
    Ack {
        state: AckState,
        of: Vec<u64>,
    },
    /// How the reviews of a group fit together: one of `stack` (in order)
    /// and `bundle` (any order), each a list of parts. Makes this log the
    /// group's own. The last one in the log is the shape as it stands. See
    /// [`crate::group`].
    Group {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stack: Option<Vec<crate::group::Part>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bundle: Option<Vec<crate::group::Part>>,
        /// The review this change was split from, by file name: set aside
        /// while the group stands in for it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        split_from: Option<String>,
    },
    /// Something the agent made to go alongside the change, and not part
    /// of it: an explanation, a recording of it working, an experiment and
    /// its outputs. A folder of files of any type, copied into the
    /// review's assets folder, that opens on the first one.
    ///
    /// `label` is the agent's own word for what it is and nothing depends
    /// on it. Sent with `threshold-log add`. See [`items`].
    Item {
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        /// In the order they are listed; the first is the one it opens on.
        files: Vec<ItemFile>,
        /// The chapter it is about, by title, if it is about one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chapter: Option<String>,
        /// The `seq` of the item this is a new version of.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        replaces: Option<u64>,
        /// The note that asked for it: the item joins that thread.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        in_reply_to: Option<u64>,
    },
    /// The reviewer's mark on an item, as [`Body::ChapterMark`] is on a
    /// chapter. `item` is the `seq` of the version they were looking at,
    /// so a new version starts unmarked.
    ItemMark {
        item: u64,
        mark: Mark,
    },
    /// The terminal event.
    Verdict {
        verdict: Verdict,
        #[serde(default)]
        reason: Option<String>,
        /// SHA-256 of the diff the human actually read.
        ///
        /// Without it an approval names a revision spec, and the agent's
        /// "does this verdict match what I handed over?" check compares
        /// one constant string to an identical one and can never fail.
        /// A digest is the only part of a verdict that an agent cannot
        /// satisfy by accident.
        ///
        /// `serde(default)` for verdicts written before pinning existed.
        #[serde(default)]
        digest: Option<String>,
        /// For a review across several repos, in place of `digest`: the
        /// SHA-256 of each repo's diff the human read, by repo name.
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        digests: std::collections::BTreeMap<String, String>,
    },
}

/// How far the agent has got with a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AckState {
    /// Read it.
    Seen,
    /// Acting on it: a change, some research.
    Working,
    /// Dealt with, with or without a reply (a revision, say).
    Done,
}

/// One file of an item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemFile {
    /// Its path inside the item's folder, such as `out/times.csv`.
    pub name: String,
    /// Where the copy is: an absolute path in the review's assets folder,
    /// named by its SHA-256.
    pub path: String,
    #[serde(default)]
    pub size: u64,
}

/// Where in an item a note was written. A note has this in place of
/// `file` and `line`, which are always the change's own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    /// The `seq` of the item, as the version on screen.
    pub item: u64,
    /// The file in it, by name. None for the item as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// The text of that line, or the row of a table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// For a video, how many seconds in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// 1-based, monotonic within a session. Readers resume from the
    /// highest they have seen.
    pub seq: u64,
    pub at_ms: u64,
    pub from: Author,
    /// Which revision was under review when this was written.
    ///
    /// Recorded on every event, not just human ones: it is what makes a
    /// note about since-changed code visibly about the old version rather
    /// than silently re-anchored to whatever now sits at that line.
    #[serde(default)]
    pub revision: Option<String>,
    #[serde(flatten)]
    pub body: Body,
    /// Images and videos that go with a note or reply, by absolute path. Each lives
    /// in the review's own assets folder (see [`assets_dir`]), so the line
    /// stays one short line and the agent can open the file directly.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
    /// On a note about an item: where in it. The reviewer's to write, like
    /// `ask`. One that can't be read is left out, so it never costs the
    /// message it came on.
    #[serde(default, deserialize_with = "or_none", skip_serializing_if = "Option::is_none")]
    pub on: Option<Spot>,
    /// On a note asking the agent to make an item: what was asked for, in
    /// a word or two. Shown as being made until an item answers it.
    #[serde(default, deserialize_with = "or_none", skip_serializing_if = "Option::is_none")]
    pub ask: Option<String>,
}

/// The value, or `None` where it isn't of the right shape.
fn or_none<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).ok())
}

/// An image or a short video that goes with a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    /// Absolute path, inside the review's assets folder.
    pub path: String,
    /// One of [`MEDIA_TYPES`]: `image/png`, `image/apng`, `image/jpeg`,
    /// `image/gif`, `image/webp`, `video/webm` or `video/mp4`.
    pub media_type: String,
    /// A line shown under the thumbnail and the full-size view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    /// For a video, a still image to show as its thumbnail, by absolute
    /// path in the same assets folder. Without one the thumbnail is the
    /// video's first frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poster: Option<String>,
}

impl Attachment {
    pub fn is_video(&self) -> bool {
        self.media_type.starts_with("video/")
    }
}

/// The types a message can carry, with the extension each is saved
/// under and the bytes its files start with. An animated PNG is a PNG,
/// and saved as one.
pub const MEDIA_TYPES: [(&str, &str, &[u8]); 7] = [
    ("image/png", "png", b"\x89PNG\r\n\x1a\n"),
    ("image/apng", "png", b"\x89PNG\r\n\x1a\n"),
    ("image/jpeg", "jpg", b"\xff\xd8\xff"),
    ("image/gif", "gif", b"GIF8"),
    ("image/webp", "webp", b"RIFF"),
    ("video/webm", "webm", b"\x1a\x45\xdf\xa3"),
    // An MP4 starts with a box size, then "ftyp": checked below.
    ("video/mp4", "mp4", b""),
];

/// The MP4 major brands shown as video.
const MP4_BRANDS: [&[u8]; 11] = [b"isom", b"iso2", b"iso4", b"iso5", b"iso6", b"mp41", b"mp42", b"avc1", b"M4V ", b"dash", b"mmp4"];

/// Whether `bytes` start the way a file of `media_type` does.
fn looks_like(media_type: &str, magic: &[u8], bytes: &[u8]) -> bool {
    match media_type {
        "image/webp" => bytes.starts_with(magic) && bytes.get(8..12) == Some(b"WEBP"),
        // ftyp, then a brand that is an MP4 a browser plays: not a
        // QuickTime movie, an M4A or a HEIC photo, which share the box.
        "video/mp4" => bytes.get(4..8) == Some(b"ftyp") && bytes.get(8..12).is_some_and(|b| MP4_BRANDS.contains(&b)),
        _ => bytes.starts_with(magic),
    }
}

/// The media type of a file by the bytes it starts with, if it is one of
/// [`MEDIA_TYPES`].
pub fn sniff_media(bytes: &[u8]) -> Option<&'static str> {
    MEDIA_TYPES.iter().find(|(t, _, magic)| looks_like(t, magic, bytes)).map(|(t, _, _)| *t)
}

/// The media type a file in an assets folder is shown as, from its
/// extension: what [`save_attachment`] names it.
pub fn media_type_of(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" | "apng" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "webm" => Some("video/webm"),
        "mp4" => Some("video/mp4"),
        _ => None,
    }
}

/// The largest file a message can carry.
pub const MAX_ATTACHMENT_BYTES: usize = 20 * 1024 * 1024;

/// The folder a review's attachments live in: beside its log, named
/// after it, `<log>.assets`. Not a `.jsonl`, so the inbox never lists it.
pub fn assets_dir(log: &Path) -> std::path::PathBuf {
    let name = log.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    log.with_file_name(format!("{name}.assets"))
}

/// Save an image into the review's assets folder, named by its SHA-256 so
/// the same picture twice is one file, and return where it went.
///
/// Refused unless it is one of [`MEDIA_TYPES`] and its bytes start the
/// way that type's files do: a file named `.png` is not trusted to be one.
pub fn save_attachment(log: &Path, bytes: &[u8], media_type: &str) -> Result<Attachment, String> {
    use sha2::{Digest, Sha256};
    let Some((_, ext, magic)) = MEDIA_TYPES.iter().find(|(t, _, _)| *t == media_type) else {
        return Err(format!("only PNG, JPEG, GIF and WebP images and WebM and MP4 videos can be attached, not {media_type}"));
    };
    let what = if media_type.starts_with("video/") { "video" } else { "image" };
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err(format!("that {what} is over {} MB, the most an attachment can be", MAX_ATTACHMENT_BYTES / (1024 * 1024)));
    }
    if !looks_like(media_type, magic, bytes) {
        let name = ext.to_uppercase().replace("JPG", "JPEG").replace("WEBM", "WebM").replace("WEBP", "WebP");
        let a = if name == "MP4" { "an" } else { "a" };
        return Err(format!("that file is not {a} {name} {what}"));
    }
    let dir = assets_dir(log);
    std::fs::create_dir_all(&dir).map_err(|e| format!("making {}: {e}", dir.display()))?;
    let hash: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    let file = dir.join(format!("{hash}.{ext}"));
    if !file.exists() {
        // Written beside, then renamed, so a reader never sees half a file.
        // Named for this save alone, so two saves of one picture at once
        // don't trip over each other's half-written file.
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        let tmp = dir.join(format!(".{hash}.{}.{nanos}.part", std::process::id()));
        if let Err(e) = std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, &file)) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("saving the {what}: {e}"));
        }
    }
    let path = file.canonicalize().map_err(|e| format!("saving the {what}: {e}"))?;
    Ok(Attachment { path: path.to_string_lossy().into_owned(), media_type: media_type.into(), caption: None, poster: None })
}

/// Whether `path` is a file in the review's assets folder, after
/// symlinks: the only place Threshold will show an attachment from, so a
/// log can't point it at any other file on the machine.
pub fn is_attachment_of(log: &Path, path: &str) -> bool {
    let assets = assets_dir(log);
    // The folder itself must be a folder, not a link to somewhere else.
    if std::fs::symlink_metadata(&assets).map_or(true, |m| !m.is_dir()) {
        return false;
    }
    let (Ok(dir), Ok(file)) = (assets.canonicalize(), Path::new(path).canonicalize()) else { return false };
    // A hidden file is a save still being written.
    let hidden = file.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
    file.parent() == Some(dir.as_path()) && file.is_file() && !hidden
}

impl Event {
    pub fn is_verdict(&self) -> bool {
        matches!(self.body, Body::Verdict { .. })
    }
}

/// Read every well-formed event from the log, in file order.
///
/// A missing file is an empty session, not an error — the agent creates
/// the log by writing its brief, and the UI may open first.
pub fn read(path: &Path) -> Vec<Event> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let values: Vec<serde_json::Value> = text.lines().filter(|l| !l.trim().is_empty()).filter_map(|l| serde_json::from_str(l).ok()).collect();
    // Only a review across repos has repos to name, and only the names
    // its briefs give count: a `repo` anywhere else is left alone.
    let names: std::collections::HashSet<String> = values
        .iter()
        .filter(|v| v.get("kind").and_then(|k| k.as_str()) == Some("brief"))
        .filter_map(|v| v.get("repos").and_then(|r| r.as_array()))
        .flatten()
        .filter_map(|p| p.get("name").and_then(|n| n.as_str()).map(str::to_string))
        .collect();
    values
        .into_iter()
        .map(|v| if names.is_empty() { v } else { join_repo(v, &names) })
        .filter_map(|v| serde_json::from_value::<Event>(v).ok())
        .map(plain_names)
        .collect()
}

/// In a review across several repos, a note or a hunk may name its file
/// as `"repo":"provider","file":"src/x.rs"`. Read it as the review's own
/// name for that file, `provider/src/x.rs`, so it finds its line. See
/// [`crate::repos`].
fn join_repo(mut v: serde_json::Value, names: &std::collections::HashSet<String>) -> serde_json::Value {
    let join = |o: &mut serde_json::Map<String, serde_json::Value>| {
        let Some(repo) = o.get("repo").and_then(|r| r.as_str()).filter(|r| names.contains(*r)).map(str::to_string) else { return };
        if let Some(serde_json::Value::String(f)) = o.get_mut("file") {
            *f = crate::repos::join(&repo, f);
        }
    };
    let Some(o) = v.as_object_mut() else { return v };
    match o.get("kind").and_then(|k| k.as_str()) {
        Some("note") => join(o),
        Some("bundle") => {
            if let Some(chapters) = o.get_mut("chapters").and_then(|c| c.as_array_mut()) {
                for h in chapters.iter_mut().filter_map(|c| c.get_mut("hunks")).filter_map(|h| h.as_array_mut()).flatten() {
                    if let Some(h) = h.as_object_mut() {
                        join(h);
                    }
                }
            }
        }
        _ => {}
    }
    v
}

/// A log written before Threshold read git's quoted paths as names may
/// name a file the quoted way (`"caf\303\251.txt"`), in a note, a flag
/// or a chapter. Read it as the name, so it still finds its file.
fn plain_names(mut e: Event) -> Event {
    // git quotes a name only when there is something to escape, so an old
    // quoted name has a backslash; a name that merely starts and ends
    // with a quote is left as it is.
    let fix = |f: &mut String| {
        if f.len() > 1 && f.starts_with('"') && f.ends_with('"') && f.contains('\\') {
            *f = crate::diff::unquote_path(f);
        }
    };
    match &mut e.body {
        Body::Note { file: Some(f), .. } => fix(f),
        Body::Bundle { chapters } => chapters.iter_mut().flat_map(|c| c.hunks.iter_mut()).for_each(|h| fix(&mut h.file)),
        _ => {}
    }
    e
}

/// Events after `seq`, for a caller that has already seen up to it.
pub fn read_since(path: &Path, seq: u64) -> Vec<Event> {
    read(path).into_iter().filter(|e| e.seq > seq).collect()
}

/// The highest `seq` in the log, or 0 for an empty one.
pub fn last_seq(path: &Path) -> u64 {
    read(path).iter().map(|e| e.seq).max().unwrap_or(0)
}

/// Every event belonging to the thread rooted at `root`, in order,
/// including the root itself.
///
/// Threads are a chain rather than a flat list: an agent replies to a
/// note, the reviewer replies to that reply, and each link names its
/// parent. Walking transitively keeps the whole exchange together however
/// deep it goes.
pub fn thread(events: &[Event], root: u64) -> Vec<Event> {
    let mut ids = vec![root];
    // Events are append-only and a reply always follows what it answers,
    // so one forward pass is enough to close the chain.
    for e in events {
        if let Some(p) = parent_of(e) {
            if ids.contains(&p) && !ids.contains(&e.seq) {
                ids.push(e.seq);
            }
        }
    }
    events.iter().filter(|e| ids.contains(&e.seq)).cloned().collect()
}

/// The message an event continues, if it is part of a thread.
fn parent_of(e: &Event) -> Option<u64> {
    match &e.body {
        Body::Note { in_reply_to, .. } | Body::Reply { in_reply_to, .. } | Body::Item { in_reply_to, .. } => *in_reply_to,
        _ => None,
    }
}

/// The `seq` of the note that opened the thread `seq` belongs to.
fn root_of(events: &[Event], mut seq: u64) -> u64 {
    while let Some(p) = events.iter().find(|e| e.seq == seq).and_then(parent_of) {
        // A parent always comes first; anything else is a malformed log.
        if p >= seq {
            break;
        }
        seq = p;
    }
    seq
}

/// Who settled the thread rooted at `root`, if it is settled now.
///
/// A thread is settled by its latest `resolved` event, and only while
/// that event is the last word: a note or reply written after it reopens
/// the thread, because someone had more to say.
///
/// The agent's resolution counts only as the answer to a conversation:
/// the reviewer has spoken in the thread, and the agent's is the last
/// message in it. It cannot fold away its own flag, nor a note it has
/// not answered.
pub fn resolution(events: &[Event], root: u64) -> Option<Author> {
    let members = thread(events, root);
    let last = members.iter().max_by_key(|e| e.seq)?;
    // Every resolution of this thread that still stands: written after
    // the last thing said in it.
    let standing: Vec<Author> = events
        .iter()
        .filter(|e| e.seq > last.seq && matches!(&e.body, Body::Resolved { thread } if root_of(events, *thread) == root))
        .map(|e| e.from)
        .collect();
    // The reviewer's stands whatever the agent appends after it: only
    // saying more reopens a thread.
    if standing.contains(&Author::Human) {
        Some(Author::Human)
    } else if standing.contains(&Author::Agent) && last.from == Author::Agent && members.iter().any(|e| e.from == Author::Human) {
        Some(Author::Agent)
    } else {
        None
    }
}

/// The notes that opened a conversation the reviewer has not settled,
/// in order. A thread the agent marked resolved is still open until the
/// reviewer agrees: the count is theirs, and the agent cannot empty it.
///
/// A conversation is a thread someone has spoken in: any note that is
/// not one of Claude's flags, or a flag once it has an answer. A flag
/// nobody answered is a pointer into the code, not a question, and is
/// never "open".
pub fn open_threads(events: &[Event]) -> Vec<&Event> {
    let repeated = repeated_flags(events);
    events
        .iter()
        .filter(|e| matches!(&e.body, Body::Note { in_reply_to: None, .. }) && !repeated.contains(&e.seq))
        .filter(|e| !matches!(&e.body, Body::Note { flag: Some(_), .. }) || thread(events, e.seq).len() > 1)
        .filter(|e| resolution(events, e.seq) != Some(Author::Human))
        .collect()
}

/// A question, numbered, and where it stands.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct QuestionState {
    /// 1 for Q1: the question's place among the log's questions.
    pub number: usize,
    pub seq: u64,
    /// The `settled` event that closed it, if one has.
    pub settled: Option<u64>,
    pub resolved_by: Option<u64>,
    pub withdrawn: bool,
}

/// Every question in the log, in order, numbered from 1.
///
/// The latest `settled` event for a question is the one that counts. A
/// `settled` naming something that is not a question is ignored, and so
/// is one whose `resolved_by` isn't a note from the reviewer: only the
/// reviewer answers a question.
pub fn questions(events: &[Event]) -> Vec<QuestionState> {
    let answers = |seq: u64| events.iter().any(|e| e.seq == seq && e.from == Author::Human && matches!(e.body, Body::Note { .. }));
    events
        .iter()
        .filter(|e| matches!(e.body, Body::Question { .. }))
        .enumerate()
        .map(|(i, q)| {
            let settled = events.iter().filter(|e| e.seq > q.seq).rev().find_map(|e| match &e.body {
                Body::Settled { question, resolved_by, withdrawn } if *question == q.seq && (*withdrawn || resolved_by.is_some_and(answers)) => Some((e.seq, *resolved_by, *withdrawn)),
                _ => None,
            });
            QuestionState {
                number: i + 1,
                seq: q.seq,
                settled: settled.map(|s| s.0),
                resolved_by: settled.and_then(|s| s.1),
                withdrawn: settled.is_some_and(|s| s.2),
            }
        })
        .collect()
}

/// The questions nobody has settled, in order.
pub fn open_questions(events: &[Event]) -> Vec<QuestionState> {
    questions(events).into_iter().filter(|q| q.settled.is_none()).collect()
}

/// The repo the review is about, from the brief it was last sent with.
///
/// None for a review across several repos, even if its brief also names
/// a `repo`: the review is about the repos it lists.
pub fn current_repo(events: &[Event]) -> Option<String> {
    // The first brief that says where the review is: one sent without a
    // `repo`, and then again with one, is about the repo it names.
    current_view(events).into_iter().find_map(|e| match e.body {
        Body::Brief { repos, .. } if !repos.is_empty() => Some(None),
        Body::Brief { repo: Some(repo), .. } => Some(Some(repo)),
        _ => None,
    })?
}

/// The `seq` of the agent's latest re-send (a `revised` event with
/// `restart`), or 0 when the review has never been re-sent.
pub fn restarted_at(events: &[Event]) -> u64 {
    events
        .iter()
        .filter(|e| e.from == Author::Agent && matches!(e.body, Body::Revised { restart: true, .. }))
        .map(|e| e.seq)
        .max()
        .unwrap_or(0)
}

/// The review as it stands since the agent last re-sent it.
///
/// Everything from the re-send on, plus every thread from before it that
/// the reviewer has not settled, with what was said in it: a question
/// asked of the old version is still a question, and hiding it would lose
/// exactly the note a re-send used to lose. The rest of the earlier log
/// (the old brief, bundle, flags, marks and findings) is history: the
/// UI keeps it behind a disclosure, and nothing counts it.
pub fn current_view(events: &[Event]) -> Vec<Event> {
    let since = restarted_at(events);
    if since == 0 {
        return events.to_vec();
    }
    let mut kept: std::collections::HashSet<u64> = open_threads(events)
        .into_iter()
        .filter(|root| root.seq < since)
        .flat_map(|root| thread(events, root.seq).into_iter().map(|e| e.seq))
        .collect();
    // So is a question that was still open when the review was re-sent,
    // with what was said under it, answered since or not: its answer
    // belongs to the review as it stands.
    for q in questions(events).into_iter().filter(|q| q.seq < since && q.settled.is_none_or(|s| s >= since)) {
        kept.extend(thread(events, q.seq).into_iter().map(|e| e.seq));
    }
    // A re-send that sent no brief of its own still has to say what the
    // review is and which repo it is in: the last one stands.
    if !events.iter().any(|e| e.seq >= since && matches!(e.body, Body::Brief { .. })) {
        if let Some(b) = events.iter().rev().find(|e| matches!(e.body, Body::Brief { .. })) {
            kept.insert(b.seq);
        }
    }
    // What the agent made to go alongside is still there to look at, with
    // the reviewer's marks on it: it says it was made before the re-send.
    kept.extend(events.iter().filter(|e| matches!(e.body, Body::Item { .. } | Body::ItemMark { .. })).map(|e| e.seq));
    // And the same for how a group's parts fit together.
    if !events.iter().any(|e| e.seq >= since && matches!(e.body, Body::Group { .. })) {
        kept.extend(events.iter().rev().find(|e| matches!(e.body, Body::Group { .. })).map(|e| e.seq));
    }
    events
        .iter()
        .filter(|e| {
            e.seq >= since
                || kept.contains(&e.seq)
                || matches!(&e.body, Body::Resolved { thread } if kept.contains(&root_of(events, *thread)))
        })
        .cloned()
        .collect()
}

/// The reviewer's notes the agent has written past without answering.
///
/// A human note is skipped when nothing from the agent has joined its
/// thread since, yet the agent has gone on to send a `revised` or a
/// `bundle` after it. That is the shape of an agent that read the log by
/// counting lines and never saw the note: it is busy with the review, so
/// it is not away, and the note sits as "waiting for Claude…". Whatever
/// skill the agent loaded, Threshold can see this in the log and say so.
pub fn skipped_notes(events: &[Event]) -> Vec<&Event> {
    let parent = parent_of;
    let root_of = |mut seq: u64| {
        while let Some(p) = events.iter().find(|e| e.seq == seq).and_then(parent) {
            if p >= seq {
                break;
            }
            seq = p;
        }
        seq
    };
    let last_rewrite = events
        .iter()
        .filter(|e| e.from == Author::Agent && matches!(e.body, Body::Revised { .. } | Body::Bundle { .. }))
        .map(|e| e.seq)
        .max();
    let Some(last_rewrite) = last_rewrite else { return vec![] };
    // Decided: nobody is waiting on an answer any more. A verdict a
    // revision or re-send has since retired doesn't count.
    if current_verdict(events).is_some() {
        return vec![];
    }
    events
        .iter()
        .filter(|e| e.from == Author::Human && matches!(e.body, Body::Note { .. }) && e.seq < last_rewrite)
        .filter(|note| {
            let root = root_of(note.seq);
            // An item made for one request doesn't answer another in the
            // same thread. Anything else answers all that came before it.
            let for_another = |a: &Event, p: u64| {
                matches!(a.body, Body::Item { .. }) && p != note.seq && note.ask.is_some() && events.iter().any(|e| e.seq == p && e.ask.is_some())
            };
            !events.iter().any(|a| a.from == Author::Agent && a.seq > note.seq && parent(a).is_some_and(|p| root_of(p) == root && !for_another(a, p)))
        })
        // Nor one the agent says it has dealt with, a revision covering it.
        .filter(|note| {
            !events.iter().any(|a| {
                a.from == Author::Agent && a.seq > note.seq && matches!(&a.body, Body::Ack { state: AckState::Done, of } if of.contains(&note.seq))
            })
        })
        // A thread the reviewer settled themselves is not waiting on
        // anyone. One the agent marked resolved without a word still is.
        .filter(|note| resolution(events, root_of(note.seq)) != Some(Author::Human))
        .collect()
}

/// An item as it stands: its first version, whose `seq` names it, and the
/// newest, which is the one shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemVersions {
    pub root: u64,
    pub latest: u64,
}

/// Every item in the log, in the order each was first sent. A `replaces`
/// naming something that is not an earlier item starts an item of its own.
pub fn items(events: &[Event]) -> Vec<ItemVersions> {
    let mut out: Vec<ItemVersions> = Vec::new();
    let mut root: std::collections::HashMap<u64, usize> = Default::default();
    for e in events.iter().filter(|e| e.from == Author::Agent) {
        let Body::Item { replaces, .. } = &e.body else { continue };
        let at = match replaces.and_then(|r| root.get(&r).copied()) {
            Some(at) => {
                out[at].latest = e.seq;
                at
            }
            None => {
                out.push(ItemVersions { root: e.seq, latest: e.seq });
                out.len() - 1
            }
        };
        root.insert(e.seq, at);
    }
    out
}

/// Whether `name` is a plain path inside a folder: nothing absolute, and
/// no `..`.
pub fn is_inside_name(name: &str) -> bool {
    !name.is_empty() && Path::new(name).components().all(|c| matches!(c, std::path::Component::Normal(_)))
}

/// The copy of file `name` of the item sent as `seq`, once it is known to
/// be one of this review's own. See [`is_attachment_of`].
pub fn item_file(log: &Path, events: &[Event], seq: u64, name: &str) -> Result<std::path::PathBuf, String> {
    let files = events.iter().find(|e| e.seq == seq).and_then(|e| match &e.body {
        Body::Item { files, .. } => Some(files),
        _ => None,
    });
    let file = files.and_then(|f| f.iter().find(|f| f.name == name)).ok_or_else(|| format!("there is no {name} there"))?;
    if !is_attachment_of(log, &file.path) {
        return Err(format!("the copy of {name} is missing from this review's attachments folder"));
    }
    Path::new(&file.path).canonicalize().map_err(|e| format!("reading {name}: {e}"))
}

/// The state of one chapter, folded out of the log.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChapterState {
    pub mark: Option<Mark>,
    /// Notes anchored to this chapter, whether or not answered.
    pub notes: usize,
    /// Notes with no reply yet — what is still outstanding.
    pub unanswered: usize,
    /// Lines Claude flagged in this chapter's files, by kind. A chapter
    /// with two cautions is worth reading before one with none.
    pub attention: usize,
    pub caution: usize,
    pub context: usize,
}

/// Fold the log into the current state of `chapter`.
///
/// Derived rather than stored: the log is append-only, so the latest mark
/// wins and taking one back is another event rather than a rewrite.
pub fn chapter_state(events: &[Event], chapter: &str) -> ChapterState {
    let mark = events.iter().rev().find_map(|e| match &e.body {
        Body::ChapterMark { chapter: c, mark } if c == chapter => Some(*mark),
        _ => None,
    });
    let notes: Vec<&Event> = events
        .iter()
        .filter(|e| matches!(&e.body, Body::Note { chapter: Some(c), .. } if c == chapter))
        .collect();
    // A note the reviewer settled themselves is not waiting on an answer.
    let unanswered = notes
        .iter()
        .filter(|n| thread(events, n.seq).len() < 2 && resolution(events, n.seq) != Some(Author::Human))
        .count();
    ChapterState {
        // Clear is the absence of a mark, not a third state to display.
        mark: match mark {
            Some(Mark::Clear) | None => None,
            other => other,
        },
        notes: notes.len(),
        unanswered,
        // Filled by the caller, which knows which files a chapter covers;
        // the log alone cannot say which chapter a line belongs to.
        attention: 0,
        caution: 0,
        context: 0,
    }
}

/// Every line Claude flagged, in log order, each flag once.
///
/// Flags carry across revisions while their line is still there, so a
/// flag the agent sends again word for word after a `revised` event is
/// not counted again. See [`repeated_flags`].
pub fn flagged(events: &[Event]) -> Vec<&Event> {
    let repeated = repeated_flags(events);
    events
        .iter()
        .filter(|e| matches!(&e.body, Body::Note { flag: Some(_), .. }) && !repeated.contains(&e.seq))
        .collect()
}

/// Seqs of Claude's flags that repeat another flag word for word: same
/// file, line text (ignoring surrounding whitespace), kind and words. A
/// copy someone has answered is a conversation and always stays. The
/// newest copy stays too, since it was written against the code on
/// screen, unless an answered copy was also written after the last
/// revision. The UI hides the same ones (`threads.ts`, `repeatedFlags`).
pub fn repeated_flags(events: &[Event]) -> std::collections::HashSet<u64> {
    type Key<'a> = (Option<&'a str>, &'a str, Flag, &'a str);
    let mut groups: Vec<(Key, Vec<u64>)> = Vec::new();
    for e in events {
        if e.from != Author::Agent {
            continue;
        }
        let Body::Note { flag: Some(flag), in_reply_to: None, file, line_content, text, .. } = &e.body else { continue };
        let key = (file.as_deref(), line_content.as_deref().unwrap_or("").trim(), *flag, text.as_str());
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, seqs)) => seqs.push(e.seq),
            None => groups.push((key, vec![e.seq])),
        }
    }
    let answered = |root: u64| {
        let mut ids = std::collections::HashSet::from([root]);
        let mut any = false;
        for e in events {
            let Some(parent) = parent_of(e) else { continue };
            if ids.contains(&parent) {
                ids.insert(e.seq);
                any = true;
            }
        }
        any
    };
    let last_revised = events
        .iter()
        .filter(|e| e.from == Author::Agent && matches!(e.body, Body::Revised { .. }))
        .map(|e| e.seq)
        .max()
        .unwrap_or(0);
    let mut hidden = std::collections::HashSet::new();
    for (_, seqs) in groups.iter().filter(|(_, s)| s.len() > 1) {
        let answered: Vec<u64> = seqs.iter().copied().filter(|s| answered(*s)).collect();
        let shown = answered.iter().copied().filter(|s| *s > last_revised).last().unwrap_or(*seqs.last().unwrap());
        hidden.extend(seqs.iter().copied().filter(|s| *s != shown && !answered.contains(s)));
    }
    hidden
}

/// Count flags whose threads sit in `files`, for a chapter's tally.
///
/// Counted where [`crate::anchor::resolve`] placed them, not where they
/// were written: a flag carried to a renamed file counts for that file,
/// and an outdated one is not drawn in the gutter, so a table of contents
/// promising it would send the reviewer hunting for a mark that is not
/// there.
pub fn flag_counts(events: &[Event], anchors: &[crate::anchor::Anchor], files: &[String]) -> (usize, usize, usize) {
    let mut counts = (0, 0, 0);
    for e in flagged(events) {
        let Body::Note { flag: Some(f), .. } = &e.body else { continue };
        let Some(a) = anchors.iter().find(|a| a.seq == e.seq) else { continue };
        if a.status == crate::anchor::AnchorStatus::Outdated || !files.iter().any(|c| *c == a.file) {
            continue;
        }
        match f {
            Flag::Attention => counts.0 += 1,
            Flag::Caution => counts.1 += 1,
            Flag::Context => counts.2 += 1,
        }
    }
    counts
}

/// Append a diagnostic only if the same code has not already been
/// reported about what the agent has sent most recently.
///
/// The checks run on every load and every poll, so re-appending would
/// fill both the log and the reviewer's screen with the same finding.
/// Keyed on revision as well as code because the same problem against a
/// new revision is genuinely new information. And keyed on what the
/// finding was about: a `revised` event replaces the code, and a
/// `bundle` replaces the narrative a `bundle_*` finding describes, often
/// under the same spec string, as a `group` does the shape. The same problem in the replacement is
/// news the agent needs, so a finding from before it does not count.
/// The UI retires findings by the same rule (`diagnostics.ts`).
pub fn diagnose(
    path: &Path,
    revision: Option<String>,
    code: &str,
    message: String,
    detail: Vec<String>,
) -> std::io::Result<Option<Event>> {
    let events = read(path);
    let bundle_finding = code.starts_with("bundle_");
    let since = events
        .iter()
        .filter(|e| {
            e.from == Author::Agent
                && (matches!(e.body, Body::Revised { .. })
                    || (bundle_finding && matches!(e.body, Body::Bundle { .. }))
                    || (code == "group_broken" && matches!(e.body, Body::Group { .. })))
        })
        .map(|e| e.seq)
        .max()
        .unwrap_or(0);
    // A skipped-note finding is about notes, not about the code or the
    // narrative, so a revision does not make it stale: it is news only if
    // it names a note no earlier finding has named.
    if code == "note_skipped" {
        let named: std::collections::HashSet<&String> = events
            .iter()
            .filter_map(|e| match &e.body {
                Body::Diagnostic { code: c, detail: d, .. } if c == code => Some(d),
                _ => None,
            })
            .flatten()
            .collect();
        if detail.iter().all(|d| named.contains(d)) {
            return Ok(None);
        }
    }
    let already = code != "note_skipped"
        && events.iter().any(|e| {
            e.seq > since
                && e.revision == revision
                && matches!(&e.body, Body::Diagnostic { code: c, .. } if c == code)
        });
    if already {
        return Ok(None);
    }
    append(
        path,
        Author::Threshold,
        revision,
        Body::Diagnostic { code: code.to_string(), message, detail },
    )
    .map(Some)
}

/// The most recent bundle written against `revision`, if any.
///
/// Scoped to the revision on purpose: an older bundle describing an
/// earlier state of the code is not a fallback, it is a hazard, so it is
/// simply not returned.
///
/// A bundle from before the agent last re-sent the review is a reading of
/// the review it replaced, so it isn't offered either, even under the same
/// spec: until a new one arrives, the reviewer reads the plain files.
pub fn current_bundle(path: &Path, revision: Option<&str>) -> Option<Vec<Chapter>> {
    let events = read(path);
    let since = restarted_at(&events);
    events.into_iter().rev().find_map(|e| match e.body {
        Body::Bundle { chapters } if e.revision.as_deref() == revision && e.seq > since => Some(chapters),
        _ => None,
    })
}

/// The pin still in force for `revision`, if Threshold has resolved one.
///
/// Scoped to the revision for the same reason [`current_bundle`] is: a
/// pin taken against an earlier spec names commits that are no longer
/// what the review is about, and using it as a fallback would show the
/// reviewer the wrong change while looking entirely settled.
///
/// A `revised` event retires the pin even when the spec is unchanged,
/// which is the normal case rather than an edge: the review skill tells
/// the agent to amend and re-announce `main...HEAD`, so the spec is
/// identical on both sides of a revision and recency is the only thing
/// that distinguishes the old commits from the new ones. Without this a
/// revised review would keep rendering the diff it was pinned to and the
/// agent's fix would never appear.
pub fn current_pin(path: &Path, revision: Option<&str>) -> Option<(crate::pin::Pin, String)> {
    pin_in(&read(path), revision)
}

/// [`current_pin`], for a log already read.
pub fn pin_in(events: &[Event], revision: Option<&str>) -> Option<(crate::pin::Pin, String)> {
    let revised_at = events
        .iter()
        .rev()
        .find(|e| matches!(e.body, Body::Revised { .. }))
        .map(|e| e.seq)
        .unwrap_or(0);
    events.iter().rev().find_map(|e| match &e.body {
        Body::Pinned { base, head, digest, repos } if repos.is_empty() && e.revision.as_deref() == revision && e.seq > revised_at => {
            Some((crate::pin::Pin { base: base.clone(), head: head.clone() }, digest.clone()))
        }
        _ => None,
    })
}

/// The pins in force for a review across several repos, with their
/// combined digest: [`pin_in`]'s rules, for the `pinned` event that
/// names each repo's commits.
pub fn repo_pins_in(events: &[Event], revision: Option<&str>) -> Option<(Vec<crate::repos::RepoPin>, String)> {
    let revised_at = events
        .iter()
        .rev()
        .find(|e| matches!(e.body, Body::Revised { .. }))
        .map(|e| e.seq)
        .unwrap_or(0);
    events.iter().rev().find_map(|e| match &e.body {
        Body::Pinned { digest, repos, .. } if !repos.is_empty() && e.revision.as_deref() == revision && e.seq > revised_at => {
            Some((repos.clone(), digest.clone()))
        }
        _ => None,
    })
}

/// The repos a review spans, from the brief it was last sent with. Empty
/// for a review of one repo.
pub fn current_repos(events: &[Event]) -> Vec<crate::repos::RepoPart> {
    // By the same brief [`current_repo`] reads.
    current_view(events)
        .into_iter()
        .find_map(|e| match e.body {
            Body::Brief { repos, .. } if !repos.is_empty() => Some(repos),
            Body::Brief { repo: Some(_), .. } => Some(vec![]),
            _ => None,
        })
        .unwrap_or_default()
}

/// The revision a review is about now.
///
/// The latest `revised` event's `to` when there is one, else the latest
/// revision any event names — which, before a revision, is the brief's.
///
/// Not simply the latest revision named by any event: the `revised` event
/// the skill tells an agent to write carries no `revision` of its own, so
/// the newest explicit one still names the spec it replaced. And it has
/// to be one answer everywhere, because diagnostics and pins are keyed on
/// it: two callers disagreeing would report every finding twice and pin
/// the review twice under two labels.
pub fn current_revision(events: &[Event]) -> Option<String> {
    events
        .iter()
        .rev()
        .find_map(|e| match &e.body {
            Body::Revised { to, .. } => Some(to.clone()),
            _ => None,
        })
        .or_else(|| events.iter().rev().find_map(|e| e.revision.clone()))
}

/// The session's verdict, if one has been reached.
pub fn verdict(path: &Path) -> Option<Event> {
    current_verdict(&read(path)).cloned()
}

/// The verdict on the review as it stands now.
///
/// A `revised` event hands over different commits, and a verdict quotes
/// the digest of the diff it was given, so one written before the latest
/// revision is about a change nobody is looking at any more. Counting it
/// would file the revised review under Decided, where nothing waits on it
/// and nothing re-pins it.
pub fn current_verdict(events: &[Event]) -> Option<&Event> {
    let revised_at = events
        .iter()
        .rev()
        .find(|e| matches!(e.body, Body::Revised { .. }))
        .map(|e| e.seq)
        .unwrap_or(0);
    events.iter().rev().find(|e| e.is_verdict() && e.seq > revised_at)
}

/// Append one event, assigning it the next `seq`.
///
/// Opened with `append`, and written as a single line in a single `write`
/// call, so two processes appending concurrently interleave whole lines
/// rather than corrupting each other's — which is what makes a
/// lock-free-two-writer design safe here at all.
pub fn append(path: &Path, from: Author, revision: Option<String>, body: Body) -> std::io::Result<Event> {
    append_attached(path, from, revision, body, Vec::new())
}

/// What a deleted review's cursor file says instead of a line number.
pub const DELETED_MARK: &str = "deleted";

/// Whether the reviewer deleted this review: Threshold leaves the agent's
/// cursor file beside it saying so (see `inbox::delete_review`).
pub fn is_deleted(log: &Path) -> bool {
    let mut cursor = log.as_os_str().to_owned();
    cursor.push(".cursor");
    std::fs::read_to_string(Path::new(&cursor)).is_ok_and(|t| t.starts_with(DELETED_MARK))
}

/// [`append_attached`], for a review across several repos: a note on a
/// line names its repo and the file inside it, `"repo":"provider",
/// "file":"src/x.rs"`, the way an agent reading the log can find it.
/// Returns the event as Threshold reads it back.
pub fn append_in_repos(path: &Path, from: Author, revision: Option<String>, body: Body, extras: Extras, parts: &[crate::repos::RepoPart]) -> std::io::Result<Event> {
    let split = match &body {
        Body::Note { file: Some(f), .. } => crate::repos::split(parts, f).map(|(p, rest)| (p.name.clone(), rest.to_string())),
        _ => None,
    };
    let Some((repo, inner)) = split else {
        return write_event(path, from, revision, body, extras, None::<fn(&mut String)>);
    };
    let mut written = body.clone();
    if let Body::Note { file, .. } = &mut written {
        *file = Some(inner);
    }
    // Spliced in after the kind, so the line keeps its usual order: `seq`
    // first, which is how `threshold-log` finds a reviewer's line to say
    // it has been seen.
    let repo_field = format!("\"repo\":{},", serde_json::Value::String(repo));
    let mut event = write_event(path, from, revision, written, extras, Some(move |line: &mut String| {
        if let Some(at) = line.find("\"kind\":\"note\",") {
            line.insert_str(at + "\"kind\":\"note\",".len(), &repo_field);
        }
    }))?;
    event.body = body;
    Ok(event)
}

/// What an event carries beside its body.
#[derive(Debug, Clone, Default)]
pub struct Extras {
    pub attachments: Vec<Attachment>,
    pub on: Option<Spot>,
    pub ask: Option<String>,
}

/// [`append`], with images attached to the message.
pub fn append_attached(path: &Path, from: Author, revision: Option<String>, body: Body, attachments: Vec<Attachment>) -> std::io::Result<Event> {
    write_event(path, from, revision, body, Extras { attachments, ..Default::default() }, None::<fn(&mut String)>)
}

fn write_event(path: &Path, from: Author, revision: Option<String>, body: Body, extras: Extras, edit: Option<impl FnOnce(&mut String)>) -> std::io::Result<Event> {
    let event = Event {
        seq: last_seq(path) + 1,
        at_ms: crate::log::now_ms(),
        from,
        revision,
        body,
        attachments: extras.attachments,
        on: extras.on,
        ask: extras.ask,
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut line = serde_json::to_string(&event)?;
    if let Some(edit) = edit {
        edit(&mut line);
    }
    line.push('\n');
    // A review the reviewer deleted stays deleted: no writer, Threshold's
    // own checks or the phone included, brings it back into being.
    if is_deleted(path) {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "this review was deleted"));
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    f.write_all(line.as_bytes())?;
    Ok(event)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brief() -> Body {
        Body::Brief {
            title: "Move book covers into storage".into(),
            summary: "Uploads every cover and deletes the local copy.".into(),
            implications: vec!["Irreversible: the local files are deleted".into()],
            repo: Some("/tmp/repo".into()),
            stack: None,
            layer: None,
            repos: Default::default(),
        }
    }

    #[test]
    fn events_round_trip_and_seq_increments() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("session.jsonl");
        assert_eq!(last_seq(&p), 0, "a missing log is an empty session");

        let a = append(&p, Author::Agent, Some("main...HEAD".into()), brief()).unwrap();
        let b = append(
            &p,
            Author::Human,
            Some("main...HEAD".into()),
            Body::Note { text: "why?".into(), file: Some("src/x.rs".into()), line: Some(42), line_content: Some("let id: String".into()), chapter: None, in_reply_to: None, flag: None },
        )
        .unwrap();
        assert_eq!((a.seq, b.seq), (1, 2));

        let all = read(&p);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0], a);
        assert_eq!(all[1], b);
        assert_eq!(last_seq(&p), 2);
    }

    #[test]
    fn read_since_returns_only_what_the_caller_has_not_seen() {
        // The resume path: an agent that replied at seq 2 wants seq 3+.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        append(&p, Author::Agent, None, brief()).unwrap();
        append(&p, Author::Human, None, Body::Note { text: "one".into(), file: None, line: None, line_content: None, chapter: None, in_reply_to: None, flag: None }).unwrap();
        append(&p, Author::Human, None, Body::Note { text: "two".into(), file: None, line: None, line_content: None, chapter: None, in_reply_to: None, flag: None }).unwrap();

        let fresh = read_since(&p, 2);
        assert_eq!(fresh.len(), 1);
        assert!(matches!(&fresh[0].body, Body::Note { text, .. } if text == "two"));
        assert!(read_since(&p, 3).is_empty());
    }

    #[test]
    fn a_half_written_trailing_line_is_skipped_not_fatal() {
        // Observed routinely: the other side is mid-append. Losing the
        // whole conversation over it would be far worse than ignoring one
        // event that is about to be re-read a moment later.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        append(&p, Author::Agent, None, brief()).unwrap();
        let mut f = std::fs::OpenOptions::new().append(true).open(&p).unwrap();
        f.write_all(b"{\"seq\":2,\"at_ms\":1,\"from\":\"hum").unwrap();

        let events = read(&p);
        assert_eq!(events.len(), 1, "the complete event must survive");
        assert_eq!(last_seq(&p), 1, "and seq must not count the broken line");
    }

    #[test]
    fn a_note_records_the_revision_it_was_written_against() {
        // So a comment about since-changed code reads as being about the
        // old version rather than re-anchoring to whatever is there now.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        append(&p, Author::Human, Some("abc123".into()), Body::Note { text: "n".into(), file: Some("a.rs".into()), line: Some(1), line_content: Some("x".into()), chapter: None, in_reply_to: None, flag: None }).unwrap();
        append(&p, Author::Agent, Some("abc123".into()), Body::Revised { to: "def456".into(), note: Some("fixed".into()), restart: false }).unwrap();

        let events = read(&p);
        assert_eq!(events[0].revision.as_deref(), Some("abc123"));
        assert!(matches!(&events[1].body, Body::Revised { to, .. } if to == "def456"));
    }

    #[test]
    fn the_verdict_is_found_and_is_terminal() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        append(&p, Author::Agent, None, brief()).unwrap();
        assert!(verdict(&p).is_none(), "no verdict until one is written");

        append(&p, Author::Human, None, Body::Verdict { verdict: Verdict::Rejected, reason: Some("no down path".into()), digest: None, digests: Default::default() }).unwrap();
        let v = verdict(&p).expect("verdict must be found");
        assert!(v.is_verdict());
        assert!(matches!(v.body, Body::Verdict { verdict: Verdict::Rejected, reason: Some(r), .. } if r == "no down path"));
    }

    #[test]
    fn a_revision_retires_the_verdict_before_it() {
        // Approved, then the agent commits again: the digest that was
        // approved is no longer what is handed over, so the review is
        // waiting again until the new commits get a verdict of their own.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        append(&p, Author::Agent, None, brief()).unwrap();
        append(&p, Author::Human, None, Body::Verdict { verdict: Verdict::Approved, reason: None, digest: Some("d1".into()), digests: Default::default() }).unwrap();
        append(&p, Author::Agent, None, Body::Revised { to: "main...HEAD".into(), note: None, restart: false }).unwrap();
        assert!(verdict(&p).is_none(), "the approval was of the old commits");

        append(&p, Author::Human, None, Body::Verdict { verdict: Verdict::Approved, reason: None, digest: Some("d2".into()), digests: Default::default() }).unwrap();
        assert!(matches!(verdict(&p).unwrap().body, Body::Verdict { digest: Some(d), .. } if d == "d2"));
    }

    #[test]
    fn two_writers_appending_concurrently_produce_whole_readable_lines() {
        // The property the lock-free design rests on: O_APPEND plus one
        // write per line means interleaving happens between lines, never
        // inside one. If this breaks, the log silently corrupts.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        std::thread::scope(|s| {
            for who in [Author::Agent, Author::Human] {
                let p = p.clone();
                s.spawn(move || {
                    for i in 0..25 {
                        let _ = append(&p, who, None, Body::Note { text: format!("{who:?}-{i}"), file: None, line: None, line_content: None, chapter: None, in_reply_to: None, flag: None });
                    }
                });
            }
        });
        let raw = std::fs::read_to_string(&p).unwrap();
        let lines = raw.lines().filter(|l| !l.trim().is_empty()).count();
        assert_eq!(lines, 50, "every append must land as its own line");
        assert_eq!(read(&p).len(), 50, "and every line must parse");
    }
    #[test]
    fn every_body_variant_survives_a_round_trip_through_the_flattened_event() {
        // Event flattens Body into itself, so any body field sharing a
        // name with an Event field collides on one JSON key. That does
        // not fail loudly: the line just stops deserialising, and read()
        // skips malformed lines by design, so the event disappears from
        // the conversation without a word. Revised { revision } hit
        // exactly this. Exercising every variant keeps the next added
        // field from reintroducing it.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        let bodies = vec![
            brief(),
            Body::Note { text: "n".into(), file: Some("a.rs".into()), line: Some(3), line_content: Some("x".into()), chapter: None, in_reply_to: None, flag: None },
            Body::Note { text: "general".into(), file: None, line: None, line_content: None, chapter: Some("A chapter".into()), in_reply_to: None, flag: None },
            Body::Reply { text: "because".into(), in_reply_to: Some(2) },
            Body::Revised { to: "HEAD".into(), note: None, restart: false },
            Body::Bundle { chapters: vec![crate::bundle::Chapter { title: "t".into(), summary: "s".into(), hunks: vec![] }] },
            Body::Verdict { verdict: Verdict::Approved, reason: None, digest: Some("abc".into()), digests: Default::default() },
            Body::Pinned { base: "a".repeat(40), head: "b".repeat(40), digest: "c".repeat(64), repos: Default::default() },
            Body::Diagnostic { code: "bundle_incomplete".into(), message: "m".into(), detail: vec!["d".into()] },
            Body::ChapterMark { chapter: "A chapter".into(), mark: Mark::Ok },
        ];
        for b in &bodies {
            append(&p, Author::Agent, Some("rev".into()), b.clone()).unwrap();
        }
        let back = read(&p);
        assert_eq!(back.len(), bodies.len(), "a variant was lost in serialisation");
        for (got, want) in back.iter().zip(&bodies) {
            assert_eq!(&got.body, want);
            assert_eq!(got.revision.as_deref(), Some("rev"), "Event::revision must survive alongside the body");
        }
    }

    #[test]
    fn a_pin_belongs_to_the_revision_it_was_taken_against() {
        // A pin from an earlier spec names commits the review is no
        // longer about. Offered as a fallback it would render the wrong
        // change while looking entirely settled, which is worse than
        // rendering nothing.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        let oid = |c: char| std::iter::repeat(c).take(40).collect::<String>();

        append(
            &p,
            Author::Threshold,
            Some("main...HEAD".into()),
            Body::Pinned { base: oid('a'), head: oid('b'), digest: "d1".into(), repos: Default::default() },
        )
        .unwrap();

        let (pin, digest) = current_pin(&p, Some("main...HEAD")).expect("the pin for this revision");
        assert_eq!(pin.head, oid('b'));
        assert_eq!(digest, "d1");
        assert!(current_pin(&p, Some("other...HEAD")).is_none(), "a pin must not travel to another revision");
        assert!(current_pin(&p, None).is_none(), "nor to the working tree");
    }

    #[test]
    fn announcing_a_revision_retires_the_pin_even_when_the_spec_is_unchanged() {
        // The normal case, not an edge: the skill tells the agent to
        // amend and re-announce main...HEAD, so the spec is identical on
        // both sides and only recency separates the old commits from the
        // new. Keeping the pin here would render the pre-amend diff
        // forever and the agent's fix would never appear.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        let oid = |c: char| std::iter::repeat(c).take(40).collect::<String>();
        let rev = Some("main...HEAD".to_string());

        append(&p, Author::Threshold, rev.clone(), Body::Pinned { base: oid('a'), head: oid('b'), digest: "d".into(), repos: Default::default() }).unwrap();
        assert!(current_pin(&p, Some("main...HEAD")).is_some());

        append(&p, Author::Agent, rev.clone(), Body::Revised { to: "main...HEAD".into(), note: None, restart: false }).unwrap();
        assert!(current_pin(&p, Some("main...HEAD")).is_none(), "the pin must not survive the revision it predates");

        // Re-pinning puts the review back on a fixed referent.
        append(&p, Author::Threshold, rev.clone(), Body::Pinned { base: oid('a'), head: oid('e'), digest: "d2".into(), repos: Default::default() }).unwrap();
        let (pin, _) = current_pin(&p, Some("main...HEAD")).expect("re-pinned");
        assert_eq!(pin.head, oid('e'));
    }

    #[test]
    fn the_current_revision_follows_a_revised_event_that_names_no_revision_of_its_own() {
        // The skill's `revised` line has `to` and no `revision`, so the
        // newest explicit revision still names the spec it replaced.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        assert_eq!(current_revision(&read(&p)), None);

        append(&p, Author::Agent, None, brief()).unwrap();
        append(&p, Author::Agent, Some("v1".into()), Body::Bundle { chapters: vec![] }).unwrap();
        assert_eq!(current_revision(&read(&p)).as_deref(), Some("v1"), "before a revision, the latest one named");

        append(&p, Author::Agent, None, Body::Revised { to: "v2".into(), note: None, restart: false }).unwrap();
        assert_eq!(current_revision(&read(&p)).as_deref(), Some("v2"));

        // A reply still labelled with the old spec must not drag it back.
        append(&p, Author::Agent, Some("v1".into()), Body::Reply { text: "r".into(), in_reply_to: None }).unwrap();
        assert_eq!(current_revision(&read(&p)).as_deref(), Some("v2"));
    }

    #[test]
    fn the_latest_pin_for_a_revision_wins() {
        // Re-pinning is how an amended commit is picked up: the spec is
        // unchanged, so only recency distinguishes the two.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        let oid = |c: char| std::iter::repeat(c).take(40).collect::<String>();
        let rev = Some("main...HEAD".to_string());

        append(&p, Author::Threshold, rev.clone(), Body::Pinned { base: oid('a'), head: oid('b'), digest: "old".into(), repos: Default::default() }).unwrap();
        append(&p, Author::Threshold, rev.clone(), Body::Pinned { base: oid('a'), head: oid('c'), digest: "new".into(), repos: Default::default() }).unwrap();

        let (pin, digest) = current_pin(&p, Some("main...HEAD")).unwrap();
        assert_eq!(pin.head, oid('c'));
        assert_eq!(digest, "new");
    }

    #[test]
    fn a_bundle_written_against_another_revision_is_not_offered() {
        // A narrative describing code that has since changed reads as
        // authoritative while pointing at the wrong lines, so a stale
        // bundle must not be used as a fallback.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        let ch = |t: &str| crate::bundle::Chapter { title: t.into(), summary: String::new(), hunks: vec![] };

        append(&p, Author::Agent, Some("old".into()), Body::Bundle { chapters: vec![ch("stale")] }).unwrap();
        assert!(current_bundle(&p, Some("new")).is_none(), "a bundle for another revision must not be returned");
        assert_eq!(current_bundle(&p, Some("old")).unwrap()[0].title, "stale");

        append(&p, Author::Agent, Some("new".into()), Body::Bundle { chapters: vec![ch("fresh")] }).unwrap();
        assert_eq!(current_bundle(&p, Some("new")).unwrap()[0].title, "fresh");
    }

    #[test]
    fn the_latest_bundle_for_a_revision_wins() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        let ch = |t: &str| crate::bundle::Chapter { title: t.into(), summary: String::new(), hunks: vec![] };
        append(&p, Author::Agent, Some("r".into()), Body::Bundle { chapters: vec![ch("first")] }).unwrap();
        append(&p, Author::Agent, Some("r".into()), Body::Bundle { chapters: vec![ch("second")] }).unwrap();
        assert_eq!(current_bundle(&p, Some("r")).unwrap()[0].title, "second");
    }

    #[test]
    fn a_diagnostic_is_reported_once_per_revision() {
        // The checks run on every load and poll. Without this the log
        // fills with the same finding and the reviewer's screen with it.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        let rev = Some("v1".to_string());

        let first = diagnose(&p, rev.clone(), "bundle_incomplete", "3 missing".into(), vec![]).unwrap();
        assert!(first.is_some(), "the first report is written");
        for _ in 0..5 {
            assert!(diagnose(&p, rev.clone(), "bundle_incomplete", "3 missing".into(), vec![]).unwrap().is_none());
        }
        assert_eq!(read(&p).len(), 1);

        // A different problem is different information.
        assert!(diagnose(&p, rev.clone(), "revision_unreadable", "bad rev".into(), vec![]).unwrap().is_some());
        // And the same problem against a new revision is too: the agent
        // revised and still got it wrong, which it needs to hear.
        assert!(diagnose(&p, Some("v2".into()), "bundle_incomplete", "still 3".into(), vec![]).unwrap().is_some());
        assert_eq!(read(&p).len(), 3);
    }

    #[test]
    fn a_problem_that_survives_a_new_bundle_or_revision_is_reported_again() {
        // The skill re-announces `main...HEAD` after an amend, and a
        // corrected bundle comes at the same revision, so the spec string
        // alone cannot say the finding is about something new.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        let rev = Some("main...HEAD".to_string());
        let bundle = || Body::Bundle { chapters: vec![] };
        append(&p, Author::Agent, rev.clone(), bundle()).unwrap();
        assert!(diagnose(&p, rev.clone(), "bundle_incomplete", "17 of 66".into(), vec![]).unwrap().is_some());
        assert!(diagnose(&p, rev.clone(), "review_unpinned", "m".into(), vec![]).unwrap().is_some());

        // A second bundle, still incomplete: the agent needs to hear it.
        append(&p, Author::Agent, rev.clone(), bundle()).unwrap();
        assert!(diagnose(&p, rev.clone(), "bundle_incomplete", "3 of 66".into(), vec![]).unwrap().is_some());
        assert!(diagnose(&p, rev.clone(), "bundle_incomplete", "3 of 66".into(), vec![]).unwrap().is_none(), "once per bundle");
        // A bundle says nothing about the revision.
        assert!(diagnose(&p, rev.clone(), "review_unpinned", "m".into(), vec![]).unwrap().is_none());

        // A revision under the same spec replaces everything.
        append(&p, Author::Agent, rev.clone(), Body::Revised { to: "main...HEAD".into(), note: None, restart: false }).unwrap();
        assert!(diagnose(&p, rev.clone(), "review_unpinned", "m".into(), vec![]).unwrap().is_some());

        // Nothing but the agent's own events moves the line.
        append(&p, Author::Human, rev.clone(), Body::Note { text: "hm".into(), file: None, line: None, line_content: None, in_reply_to: None, chapter: None, flag: None }).unwrap();
        assert!(diagnose(&p, rev.clone(), "review_unpinned", "m".into(), vec![]).unwrap().is_none());
    }

    #[test]
    fn a_new_shape_is_checked_afresh() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("g.jsonl");
        let shape: Body = serde_json::from_str(r#"{"kind":"group","stack":["a.jsonl"]}"#).unwrap();
        for _ in 0..2 {
            append(&p, Author::Agent, None, shape.clone()).unwrap();
            assert!(diagnose(&p, None, "group_broken", "m".into(), vec![]).unwrap().is_some());
            assert!(diagnose(&p, None, "group_broken", "m".into(), vec![]).unwrap().is_none());
        }
    }

    #[test]
    fn a_diagnostic_is_attributed_to_threshold_not_a_participant() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        let e = diagnose(&p, None, "c", "m".into(), vec!["one".into()]).unwrap().unwrap();
        assert_eq!(e.from, Author::Threshold);
        assert!(matches!(e.body, Body::Diagnostic { detail, .. } if detail == vec!["one".to_string()]));
    }

    #[test]
    fn the_latest_mark_wins_and_can_be_taken_back() {
        // The log is append-only, so changing your mind is another event
        // rather than a rewrite, and Clear reads as no mark at all.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        let mark = |m| Body::ChapterMark { chapter: "Migration".into(), mark: m };

        assert_eq!(chapter_state(&read(&p), "Migration").mark, None);
        append(&p, Author::Human, None, mark(Mark::Ok)).unwrap();
        assert_eq!(chapter_state(&read(&p), "Migration").mark, Some(Mark::Ok));
        append(&p, Author::Human, None, mark(Mark::Concern)).unwrap();
        assert_eq!(chapter_state(&read(&p), "Migration").mark, Some(Mark::Concern));
        append(&p, Author::Human, None, mark(Mark::Clear)).unwrap();
        assert_eq!(chapter_state(&read(&p), "Migration").mark, None, "Clear is the absence of a mark");
    }

    #[test]
    fn chapter_notes_are_counted_and_answered_ones_stop_being_outstanding() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        let note = |t: &str, ch: &str| Body::Note {
            text: t.into(), file: None, line: None, line_content: None, chapter: Some(ch.into()), in_reply_to: None, flag: None,
        };
        let a = append(&p, Author::Human, None, note("first", "Migration")).unwrap();
        append(&p, Author::Human, None, note("second", "Migration")).unwrap();
        append(&p, Author::Human, None, note("elsewhere", "Rename")).unwrap();

        let st = chapter_state(&read(&p), "Migration");
        assert_eq!((st.notes, st.unanswered), (2, 2));

        append(&p, Author::Agent, None, Body::Reply { text: "because".into(), in_reply_to: Some(a.seq) }).unwrap();
        let st = chapter_state(&read(&p), "Migration");
        assert_eq!((st.notes, st.unanswered), (2, 1), "an answered note is no longer outstanding");
        assert_eq!(chapter_state(&read(&p), "Rename").notes, 1, "notes do not leak between chapters");
    }

    #[test]
    fn a_mark_belongs_to_the_chapter_title_it_names() {
        // Titles are the anchor. A mark must not follow a position.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        append(&p, Author::Human, None, Body::ChapterMark { chapter: "First".into(), mark: Mark::Ok }).unwrap();
        let events = read(&p);
        assert_eq!(chapter_state(&events, "First").mark, Some(Mark::Ok));
        assert_eq!(chapter_state(&events, "Second").mark, None);
        assert_eq!(chapter_state(&events, "first").mark, None, "titles are matched exactly");
    }

    #[test]
    fn a_thread_gathers_the_whole_chain_however_deep() {
        // The reviewer asks, the agent answers, the reviewer asks again.
        // Each link names its parent, so a flat "replies to root" scan
        // would drop the third message entirely.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        let note = |t: &str, parent: Option<u64>| Body::Note {
            text: t.into(), file: Some("a.rs".into()), line: Some(1),
            line_content: Some("x".into()), chapter: None, in_reply_to: parent, flag: None,
        };
        let root = append(&p, Author::Human, None, note("why?", None)).unwrap();
        let ans = append(&p, Author::Agent, None, Body::Reply { text: "because".into(), in_reply_to: Some(root.seq) }).unwrap();
        append(&p, Author::Human, None, note("but what about X?", Some(ans.seq))).unwrap();
        // An unrelated thread must not be swept in.
        append(&p, Author::Human, None, note("separate question", None)).unwrap();

        let events = read(&p);
        let t = thread(&events, root.seq);
        assert_eq!(t.len(), 3, "root, answer, and the follow-up to the answer");
        assert_eq!(t[0].seq, root.seq);
        assert!(matches!(&t[2].body, Body::Note { text, .. } if text == "but what about X?"));
    }

    #[test]
    fn an_unanswered_chapter_note_stops_counting_once_anything_replies() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        let n = append(&p, Author::Human, None, Body::Note {
            text: "q".into(), file: None, line: None, line_content: None,
            chapter: Some("Ch".into()), in_reply_to: None, flag: None,
        }).unwrap();
        assert_eq!(chapter_state(&read(&p), "Ch").unanswered, 1);
        append(&p, Author::Agent, None, Body::Reply { text: "a".into(), in_reply_to: Some(n.seq) }).unwrap();
        assert_eq!(chapter_state(&read(&p), "Ch").unanswered, 0);
    }

    #[test]
    fn flagged_lines_are_found_and_counted_per_file_set() {
        // A chapter's tally needs the files it covers: the log records
        // which file a flag is on, but nothing about which chapter that
        // file belongs to.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        let flag = |f: &str, k: Flag| Body::Note {
            text: "look".into(), file: Some(f.into()), line: Some(1),
            line_content: Some("x".into()), chapter: None, in_reply_to: None, flag: Some(k),
        };
        append(&p, Author::Agent, None, flag("a.rs", Flag::Caution)).unwrap();
        append(&p, Author::Agent, None, flag("a.rs", Flag::Context)).unwrap();
        append(&p, Author::Agent, None, flag("b.rs", Flag::Attention)).unwrap();
        // An ordinary question is not a flag.
        append(&p, Author::Human, None, Body::Note {
            text: "why?".into(), file: Some("a.rs".into()), line: Some(2),
            line_content: None, chapter: None, in_reply_to: None, flag: None,
        }).unwrap();

        let events = read(&p);
        assert_eq!(flagged(&events).len(), 3, "only flagged notes count");
        // Counted where drawn, so the diff has to show the flagged lines.
        let diff = crate::diff::parse_unified_diff(
            "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -0,0 +1 @@\n+x\ndiff --git a/b.rs b/b.rs\n--- a/b.rs\n+++ b/b.rs\n@@ -0,0 +1 @@\n+x\n",
        );
        let anchors = crate::anchor::resolve(&events, None, &diff, &mut |_, _| None);
        assert_eq!(flag_counts(&events, &anchors, &["a.rs".to_string()]), (0, 1, 1));
        assert_eq!(flag_counts(&events, &anchors, &["b.rs".to_string()]), (1, 0, 0));
        assert_eq!(flag_counts(&events, &anchors, &["a.rs".into(), "b.rs".into()]), (1, 1, 1));
        assert_eq!(flag_counts(&events, &anchors, &[]), (0, 0, 0));
    }

    #[test]
    fn a_flag_is_counted_where_it_is_drawn_and_not_once_its_code_is_gone() {
        // The table of contents must agree with the gutter. A chapter
        // promising two cautions while the diff shows one sends the
        // reviewer hunting for a mark that is not there.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        append(&p, Author::Agent, None, Body::Note {
            text: "the irreversible one".into(), file: Some("a.rs".into()), line: Some(2),
            line_content: Some("DROP TABLE products".into()), chapter: None, in_reply_to: None, flag: Some(Flag::Caution),
        }).unwrap();
        let events = read(&p);
        let count = |diff: &str| {
            let diff = crate::diff::parse_unified_diff(diff);
            let anchors = crate::anchor::resolve(&events, None, &diff, &mut |_, _| None);
            flag_counts(&events, &anchors, &["a.rs".to_string()])
        };

        assert_eq!(count("diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,1 +1,2 @@\n keep\n+DROP TABLE products\n"), (0, 1, 0));
        // The line number now holds something else, and the code is nowhere.
        assert_eq!(count("diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,1 +1,2 @@\n keep\n+let x = 1;\n"), (0, 0, 0));
        // Whitespace is not movement.
        assert_eq!(count("diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,1 +1,2 @@\n keep\n+    DROP TABLE products\n"), (0, 1, 0));
    }

    #[test]
    fn a_flagged_note_can_still_be_replied_to_like_any_other() {
        // A pointer that cannot be questioned would be a worse pointer;
        // reusing Note means threading already works on it.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        let root = append(&p, Author::Agent, None, Body::Note {
            text: "this is the risky one".into(), file: Some("a.rs".into()), line: Some(9),
            line_content: Some("drop table".into()), chapter: None, in_reply_to: None,
            flag: Some(Flag::Caution),
        }).unwrap();
        append(&p, Author::Human, None, Body::Note {
            text: "risky how?".into(), file: Some("a.rs".into()), line: Some(9),
            line_content: Some("drop table".into()), chapter: None,
            in_reply_to: Some(root.seq), flag: None,
        }).unwrap();
        assert_eq!(thread(&read(&p), root.seq).len(), 2);
    }


    #[test]
    fn a_thread_is_settled_by_whoever_resolved_it_until_someone_says_more() {
        let ev = |seq: u64, from: Author, body: Body| Event { seq, at_ms: seq, from, revision: None, body, attachments: vec![], on: None, ask: None };
        let note = |in_reply_to: Option<u64>, flag: Option<Flag>| Body::Note {
            text: "t".into(), file: None, line: None, line_content: None, chapter: None, in_reply_to, flag,
        };
        let reply = |to: u64| Body::Reply { text: "ok".into(), in_reply_to: Some(to) };
        let open = |events: &[Event]| open_threads(events).iter().map(|e| e.seq).collect::<Vec<_>>();
        let mut events = vec![
            ev(1, Author::Agent, note(None, Some(Flag::Caution))), // a pointer
            ev(2, Author::Human, note(None, None)),
            ev(3, Author::Agent, reply(2)),
            ev(4, Author::Human, note(None, None)),
        ];
        assert_eq!(open(&events), vec![2, 4], "an unanswered flag is not an open thread");
        assert_eq!(resolution(&events, 2), None);

        // The agent says it has dealt with one; it names a reply, not the root.
        events.push(ev(5, Author::Agent, Body::Resolved { thread: 3 }));
        assert_eq!(resolution(&events, 2), Some(Author::Agent));
        assert_eq!(open(&events), vec![2, 4], "the agent's claim does not take a thread off the reviewer's count");

        // The reviewer has more to say: the thread is live again.
        events.push(ev(6, Author::Human, note(Some(3), None)));
        assert_eq!(resolution(&events, 2), None);
        assert_eq!(open(&events), vec![2, 4]);

        // The reviewer accepts; the latest resolution is the one that counts.
        events.push(ev(7, Author::Agent, reply(6)));
        events.push(ev(8, Author::Agent, Body::Resolved { thread: 2 }));
        events.push(ev(9, Author::Human, Body::Resolved { thread: 2 }));
        assert_eq!(resolution(&events, 2), Some(Author::Human));
        // The agent resolving it again afterwards does not displace the reviewer's.
        events.push(ev(109, Author::Agent, Body::Resolved { thread: 2 }));
        assert_eq!(resolution(&events, 2), Some(Author::Human));
        events.pop();

        // An answered flag is a conversation, and can be settled like one.
        events.push(ev(10, Author::Human, note(Some(1), None)));
        assert_eq!(open(&events), vec![1, 4]);
        events.push(ev(11, Author::Human, Body::Resolved { thread: 1 }));
        assert_eq!(open(&events), vec![4]);

        // Resolving something that is not in the log settles nothing.
        events.push(ev(12, Author::Agent, Body::Resolved { thread: 99 }));
        assert_eq!(open(&events), vec![4]);

        // The agent cannot fold away a note it has not answered, nor its own flag.
        events.push(ev(13, Author::Agent, Body::Resolved { thread: 4 }));
        assert_eq!(resolution(&events, 4), None);
        events.push(ev(14, Author::Agent, note(None, Some(Flag::Context))));
        events.push(ev(15, Author::Agent, Body::Resolved { thread: 14 }));
        assert_eq!(resolution(&events, 14), None);
    }

    #[test]
    fn a_resolved_event_round_trips_as_one_line() {
        let line = r#"{"seq":5,"at_ms":1,"from":"agent","revision":"main...HEAD","kind":"resolved","thread":2}"#;
        let e: Event = serde_json::from_str(line).unwrap();
        assert_eq!(e.body, Body::Resolved { thread: 2 });
        assert_eq!(serde_json::to_string(&e).unwrap(), line);
    }

    #[test]
    fn a_note_the_agent_says_it_dealt_with_is_not_reported_as_skipped() {
        let ev = |seq: u64, from: Author, body: Body| Event { seq, at_ms: seq, from, revision: None, body, attachments: vec![], on: None, ask: None };
        let note = || Body::Note { text: "t".into(), file: None, line: None, line_content: None, chapter: None, in_reply_to: None, flag: None };
        let revised = || Body::Revised { to: "main...HEAD".into(), note: None, restart: false };
        let mut events = vec![ev(1, Author::Human, note()), ev(2, Author::Agent, Body::Ack { state: AckState::Working, of: vec![1] }), ev(3, Author::Agent, revised())];
        assert_eq!(skipped_notes(&events).len(), 1, "working on it is not an answer");
        events.push(ev(4, Author::Agent, Body::Ack { state: AckState::Done, of: vec![1] }));
        assert!(skipped_notes(&events).is_empty());
    }

    #[test]
    fn a_thread_the_reviewer_settled_is_not_reported_as_skipped() {
        let ev = |seq: u64, from: Author, body: Body| Event { seq, at_ms: seq, from, revision: None, body, attachments: vec![], on: None, ask: None };
        let note = || Body::Note { text: "t".into(), file: None, line: None, line_content: None, chapter: None, in_reply_to: None, flag: None };
        let revised = || Body::Revised { to: "main...HEAD".into(), note: None, restart: false };
        let mut events = vec![ev(1, Author::Human, note()), ev(2, Author::Agent, revised())];
        assert_eq!(skipped_notes(&events).len(), 1);
        // The agent resolving it without a word has still not answered it.
        events.push(ev(3, Author::Agent, Body::Resolved { thread: 1 }));
        assert_eq!(skipped_notes(&events).len(), 1);
        // The reviewer closing their own note means nobody is waiting.
        events.push(ev(4, Author::Human, Body::Resolved { thread: 1 }));
        assert!(skipped_notes(&events).is_empty());
    }

    #[test]
    fn a_note_the_agent_wrote_past_is_skipped_until_it_is_answered() {
        let ev = |seq: u64, from: Author, body: Body| Event { seq, at_ms: seq, from, revision: None, body, attachments: vec![], on: None, ask: None };
        let note = |text: &str, in_reply_to: Option<u64>| Body::Note {
            text: text.into(), file: None, line: None, line_content: None, chapter: None, in_reply_to, flag: None,
        };
        let reply = |to: u64| Body::Reply { text: "ok".into(), in_reply_to: Some(to) };
        let revised = || Body::Revised { to: "main...HEAD".into(), note: None, restart: false };
        let mut events = vec![
            ev(14, Author::Human, note("first", None)),
            ev(16, Author::Agent, reply(14)),
            // Written while the agent was busy making the change.
            ev(17, Author::Human, note("hoping for a better type", Some(16))),
            ev(18, Author::Agent, revised()),
        ];
        assert_eq!(skipped_notes(&events).iter().map(|e| e.seq).collect::<Vec<_>>(), vec![17]);

        // Answered anywhere in its thread, it is no longer skipped.
        events.push(ev(19, Author::Agent, reply(14)));
        assert!(skipped_notes(&events).is_empty());

        // A note after the agent's last rewrite is just waiting, not skipped.
        events.push(ev(20, Author::Human, note("another", None)));
        assert!(skipped_notes(&events).is_empty());

        // Written past again, then decided: nobody is waiting any more.
        events.push(ev(21, Author::Agent, revised()));
        assert_eq!(skipped_notes(&events).iter().map(|e| e.seq).collect::<Vec<_>>(), vec![20]);
        events.push(ev(22, Author::Human, Body::Verdict { verdict: crate::log::Verdict::Approved, reason: None, digest: None, digests: Default::default() }));
        assert!(skipped_notes(&events).is_empty());
    }

    #[test]
    fn a_flag_re_sent_with_each_revision_is_counted_once() {
        let flag = |seq: u64, line: u32, text: &str| Event {
            seq,
            at_ms: seq,
            from: Author::Agent,
            revision: None,
            body: Body::Note {
                text: text.into(),
                file: Some("pay.py".into()),
                line: Some(line),
                line_content: Some("return normalize_amount(amount), currency".into()),
                chapter: None,
                in_reply_to: None,
                flag: Some(Flag::Attention),
            },
            attachments: vec![],
            on: None,
            ask: None,
        };
        let mut events = vec![flag(3, 40, "look here"), flag(14, 44, "look here"), flag(23, 47, "look here"), flag(24, 47, "and this")];
        assert_eq!(flagged(&events).iter().map(|e| e.seq).collect::<Vec<_>>(), vec![23, 24]);

        // An answered copy always stays. With no revision events in this
        // log it was written against the code on screen, so it stands in
        // for the bare copies.
        events.push(Event {
            seq: 25,
            at_ms: 25,
            from: Author::Human,
            revision: None,
            body: Body::Note { text: "why?".into(), file: None, line: None, line_content: None, chapter: None, in_reply_to: Some(3), flag: None },
            attachments: vec![],
            on: None,
            ask: None,
        });
        assert_eq!(flagged(&events).iter().map(|e| e.seq).collect::<Vec<_>>(), vec![3, 24]);

        // After a revision the newest copy stays beside it: the old one may
        // no longer be on the code on screen.
        events.push(Event { seq: 26, at_ms: 26, from: Author::Agent, revision: None, body: Body::Revised { to: "main...HEAD".into(), note: None, restart: false }, attachments: vec![], on: None, ask: None });
        events.push(flag(27, 49, "look here"));
        assert_eq!(flagged(&events).iter().map(|e| e.seq).collect::<Vec<_>>(), vec![3, 24, 27]);
    }

    #[test]
    fn a_re_send_starts_a_fresh_view_but_keeps_what_the_reviewer_is_still_waiting_on() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("r.jsonl");
        let rev = Some("main...HEAD".to_string());
        let note = |text: &str, file: Option<&str>, flag: Option<Flag>, in_reply_to: Option<u64>| Body::Note {
            text: text.into(),
            file: file.map(Into::into),
            line: file.map(|_| 3),
            line_content: file.map(|_| "x".into()),
            chapter: None,
            in_reply_to,
            flag,
        };
        append(&p, Author::Agent, rev.clone(), brief()).unwrap(); // 1
        append(&p, Author::Agent, rev.clone(), Body::Bundle { chapters: vec![] }).unwrap(); // 2
        append(&p, Author::Agent, rev.clone(), note("old flag", Some("a.rs"), Some(Flag::Caution), None)).unwrap(); // 3
        append(&p, Author::Human, rev.clone(), note("settled question", None, None, None)).unwrap(); // 4
        append(&p, Author::Agent, rev.clone(), Body::Reply { text: "answer".into(), in_reply_to: Some(4) }).unwrap(); // 5
        append(&p, Author::Human, rev.clone(), Body::Resolved { thread: 4 }).unwrap(); // 6
        append(&p, Author::Human, rev.clone(), note("still open", Some("a.rs"), None, None)).unwrap(); // 7
        append(&p, Author::Human, rev.clone(), Body::ChapterMark { chapter: "One".into(), mark: Mark::Ok }).unwrap(); // 8
        append(&p, Author::Human, rev.clone(), Body::Verdict { verdict: crate::log::Verdict::Approved, reason: None, digest: None, digests: Default::default() }).unwrap(); // 9
        assert_eq!(restarted_at(&read(&p)), 0);
        assert_eq!(current_view(&read(&p)).len(), 9, "a review never re-sent is all view");

        append(&p, Author::Agent, rev.clone(), Body::Revised { to: "main...HEAD".into(), note: Some("re-sent".into()), restart: true }).unwrap(); // 10
        append(&p, Author::Agent, rev.clone(), Body::Brief { title: "Second go".into(), summary: "s".into(), implications: vec![], repo: Some("/tmp/repo".into()), stack: None, layer: None, repos: Default::default() }).unwrap(); // 11
        let events = read(&p);
        assert_eq!(restarted_at(&events), 10);
        let view: Vec<u64> = current_view(&events).iter().map(|e| e.seq).collect();
        assert_eq!(view, vec![7, 10, 11], "only the unsettled question survives from before");
        assert!(current_verdict(&events).is_none(), "a re-send retires the verdict as a revision does");
        assert_eq!(chapter_state(&current_view(&events), "One").mark, None, "marks were about the old narrative");
        assert!(flagged(&current_view(&events)).is_empty(), "old flags are not carried over");
        assert_eq!(skipped_notes(&events).iter().map(|e| e.seq).collect::<Vec<_>>(), vec![7], "the agent re-sent past an unanswered note");
        assert!(current_bundle(&p, rev.as_deref()).is_none(), "the old narrative is not offered under the same spec");
        assert_eq!(current_repo(&events).as_deref(), Some("/tmp/repo"));
        append(&p, Author::Agent, rev.clone(), Body::Brief { title: "Third go".into(), summary: "s".into(), implications: vec![], repo: Some("/tmp/other".into()), stack: None, layer: None, repos: Default::default() }).unwrap();
        append(&p, Author::Agent, rev.clone(), Body::Bundle { chapters: vec![] }).unwrap();
        assert_eq!(current_repo(&read(&p)).as_deref(), Some("/tmp/repo"), "the first brief since the re-send names the repo");
        assert!(current_bundle(&p, rev.as_deref()).is_some(), "a bundle sent with the re-send is");
    }

    #[test]
    fn a_re_send_with_no_brief_keeps_the_last_one_and_round_trips_as_one_line() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("r.jsonl");
        append(&p, Author::Agent, None, brief()).unwrap();
        append(&p, Author::Agent, None, Body::Revised { to: "main...HEAD".into(), note: None, restart: true }).unwrap();
        let view: Vec<u64> = current_view(&read(&p)).iter().map(|e| e.seq).collect();
        assert_eq!(view, vec![1, 2]);
        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(raw.lines().nth(1).unwrap().contains(r#""restart":true"#));
        assert!(!raw.lines().next().unwrap().contains("restart"));
        // A plain revision says nothing about restarting.
        append(&p, Author::Agent, None, Body::Revised { to: "main...HEAD".into(), note: None, restart: false }).unwrap();
        assert!(!std::fs::read_to_string(&p).unwrap().lines().nth(2).unwrap().contains("restart"));
    }

    #[test]
    fn an_image_is_saved_by_its_hash_in_the_review_s_assets_and_only_there_counts() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("2026-01-01-r.jsonl");
        let png = b"\x89PNG\r\n\x1a\nrest of it";
        let a = save_attachment(&log, png, "image/png").unwrap();
        assert!(a.path.ends_with(".png"));
        assert_eq!(Path::new(&a.path).parent().unwrap(), assets_dir(&log).canonicalize().unwrap());
        assert_eq!(save_attachment(&log, png, "image/png").unwrap(), a, "the same picture is one file");
        assert!(is_attachment_of(&log, &a.path));

        assert!(save_attachment(&log, b"<svg/>", "image/svg+xml").is_err(), "not one of the four");
        assert!(save_attachment(&log, b"not a png", "image/png").is_err(), "bytes that don't match the type");
        assert!(save_attachment(&log, b"RIFF0000WAVE", "image/webp").is_err(), "RIFF, but not WebP");
        assert!(save_attachment(&log, b"RIFF0000WEBPVP8 ", "image/webp").is_ok());

        // Anywhere else on the machine is not an attachment of this review.
        let elsewhere = dir.path().join("secret.png");
        std::fs::write(&elsewhere, png).unwrap();
        assert!(!is_attachment_of(&log, elsewhere.to_str().unwrap()));
        let sneaky = format!("{}/../secret.png", assets_dir(&log).display());
        assert!(!is_attachment_of(&log, &sneaky));
        assert!(!is_attachment_of(&dir.path().join("other.jsonl"), &a.path), "nor another review's");
        std::fs::write(assets_dir(&log).join(".x.png.part"), png).unwrap();
        assert!(!is_attachment_of(&log, &assets_dir(&log).join(".x.png.part").to_string_lossy()), "nor a save still being written");
        // An assets folder that is a link elsewhere lends nothing.
        let away = dir.path().join("away");
        std::fs::create_dir(&away).unwrap();
        std::fs::write(away.join("p.png"), png).unwrap();
        let linked = dir.path().join("l.jsonl");
        std::os::unix::fs::symlink(&away, assets_dir(&linked)).unwrap();
        assert!(!is_attachment_of(&linked, &assets_dir(&linked).join("p.png").to_string_lossy()));
        assert_eq!(save_attachment(&log, b"GIF89a", "image/png").unwrap_err(), "that file is not a PNG image");

        // It rides on the event, and a log without it reads as before.
        let e = append_attached(&log, Author::Human, None, Body::Note { text: "see".into(), file: None, line: None, line_content: None, chapter: None, in_reply_to: None, flag: None }, vec![a.clone()]).unwrap();
        assert_eq!(read(&log)[0].attachments, vec![a]);
        assert_eq!(e.seq, 1);
        append(&log, Author::Agent, None, Body::Reply { text: "ok".into(), in_reply_to: Some(1) }).unwrap();
        assert!(!std::fs::read_to_string(&log).unwrap().lines().nth(1).unwrap().contains("attachments"));
    }

    #[test]
    fn a_video_and_its_poster_and_caption_ride_on_an_agent_reply() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("2026-01-01-v.jsonl");
        let webm = save_attachment(&log, b"\x1a\x45\xdf\xa3 webm body", "video/webm").unwrap();
        assert!(webm.path.ends_with(".webm") && webm.is_video());
        let mp4 = save_attachment(&log, b"\0\0\0\x20ftypisom rest", "video/mp4").unwrap();
        assert!(save_attachment(&log, b"\0\0\0\x20ftypheic rest", "video/mp4").is_err(), "a HEIC photo is not a video");
        assert!(save_attachment(&log, b"\0\0\0\x20ftypqt   rest", "video/mp4").is_err(), "nor a QuickTime movie");
        assert!(mp4.path.ends_with(".mp4"));
        let apng = save_attachment(&log, b"\x89PNG\r\n\x1a\nacTL", "image/apng").unwrap();
        assert!(apng.path.ends_with(".png"), "an animated PNG is saved as a PNG");
        assert_eq!(save_attachment(&log, b"\0\0\0\x20moov", "video/mp4").unwrap_err(), "that file is not an MP4 video");
        assert_eq!(save_attachment(&log, b"GIF89a", "video/webm").unwrap_err(), "that file is not a WebM video");
        assert!(save_attachment(&log, b"x", "video/quicktime").is_err());
        assert_eq!(media_type_of(Path::new(&mp4.path)), Some("video/mp4"));
        assert_eq!(media_type_of(Path::new("/a/b.WEBM")), Some("video/webm"));
        assert_eq!(media_type_of(Path::new("/a/b.svg")), None);

        let still = save_attachment(&log, b"\x89PNG\r\n\x1a\nposter", "image/png").unwrap();
        let line = format!(
            r#"{{"seq":1,"at_ms":1,"from":"agent","kind":"reply","text":"see","in_reply_to":null,"attachments":[{{"path":"{}","media_type":"video/webm","caption":"the fade, scrolled","poster":"{}"}}]}}"#,
            webm.path, still.path
        );
        std::fs::write(&log, format!("{line}\n")).unwrap();
        let got = &read(&log)[0].attachments[0];
        assert_eq!(got.caption.as_deref(), Some("the fade, scrolled"));
        assert_eq!(got.poster.as_deref(), Some(still.path.as_str()));
        // Without them the line stays as short as before.
        append_attached(&log, Author::Human, None, Body::Reply { text: "ok".into(), in_reply_to: Some(1) }, vec![still]).unwrap();
        let written = std::fs::read_to_string(&log).unwrap();
        let second = written.lines().nth(1).unwrap();
        assert!(!second.contains("caption") && !second.contains("poster"));
    }

    fn line(json: &str) -> Event {
        serde_json::from_str(json).unwrap_or_else(|e| panic!("{json}: {e}"))
    }

    #[test]
    fn questions_are_numbered_in_log_order_and_settled_by_the_latest_word() {
        let events = vec![
            line(r#"{"seq":1,"at_ms":1,"from":"agent","kind":"brief","title":"t","summary":"s"}"#),
            line(r#"{"seq":2,"at_ms":1,"from":"agent","kind":"question","title":"Type the client?","options":["all of it","the ids only"],"recommendation":"the ids only","thread":1}"#),
            line(r#"{"seq":3,"at_ms":1,"from":"agent","kind":"question","title":"Where do refusals land?"}"#),
            line(r#"{"seq":4,"at_ms":1,"from":"human","kind":"note","text":"ids only","in_reply_to":2}"#),
            line(r#"{"seq":5,"at_ms":1,"from":"human","kind":"settled","question":2,"resolved_by":4}"#),
            line(r#"{"seq":6,"at_ms":1,"from":"agent","kind":"settled","question":1,"withdrawn":true}"#),
            line(r#"{"seq":7,"at_ms":1,"from":"agent","kind":"question","title":"Admin?"}"#),
            line(r#"{"seq":8,"at_ms":1,"from":"agent","kind":"settled","question":7,"withdrawn":true}"#),
        ];
        let qs = questions(&events);
        assert_eq!(qs.iter().map(|q| (q.number, q.seq)).collect::<Vec<_>>(), vec![(1, 2), (2, 3), (3, 7)]);
        assert_eq!((qs[0].settled, qs[0].resolved_by, qs[0].withdrawn), (Some(5), Some(4), false));
        assert_eq!(qs[1].settled, None, "nobody has settled Q2");
        assert!(qs[2].withdrawn);
        // seq 6 names the brief, which is not a question, and changes nothing.
        assert_eq!(open_questions(&events).iter().map(|q| q.number).collect::<Vec<_>>(), vec![2]);
        // The reviewer's answer is in the question's own thread.
        assert_eq!(thread(&events, 2).iter().map(|e| e.seq).collect::<Vec<_>>(), vec![2, 4]);

        // Only a note from the reviewer answers a question: not the
        // agent's own words, nor a line that isn't there.
        let mut more = events.clone();
        more.push(line(r#"{"seq":9,"at_ms":1,"from":"agent","kind":"reply","text":"I'll decide","in_reply_to":3}"#));
        more.push(line(r#"{"seq":10,"at_ms":1,"from":"agent","kind":"settled","question":3,"resolved_by":9}"#));
        more.push(line(r#"{"seq":11,"at_ms":1,"from":"agent","kind":"settled","question":3,"resolved_by":99}"#));
        assert_eq!(open_questions(&more).iter().map(|q| q.number).collect::<Vec<_>>(), vec![2]);
    }

    #[test]
    fn a_question_and_a_settled_event_round_trip_through_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("q.jsonl");
        let q = Body::Question { title: "Q".into(), text: None, options: vec!["a".into()], recommendation: Some("a".into()), thread: None };
        append(&p, Author::Agent, None, q.clone()).unwrap();
        append(&p, Author::Human, None, Body::Settled { question: 1, resolved_by: None, withdrawn: false }).unwrap();
        let events = read(&p);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].body, q);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(!text.contains("withdrawn"), "false is left out, as restart is: {text}");
    }

    #[test]
    fn an_open_question_stays_in_view_across_a_re_send() {
        let events = vec![
            line(r#"{"seq":1,"at_ms":1,"from":"agent","kind":"brief","title":"t","summary":"s"}"#),
            line(r#"{"seq":2,"at_ms":1,"from":"agent","kind":"question","title":"Still open"}"#),
            line(r#"{"seq":3,"at_ms":1,"from":"agent","kind":"question","title":"Settled"}"#),
            line(r#"{"seq":4,"at_ms":1,"from":"agent","kind":"settled","question":3,"withdrawn":true}"#),
            line(r#"{"seq":5,"at_ms":1,"from":"agent","kind":"revised","to":"main...HEAD","restart":true}"#),
        ];
        let view: Vec<u64> = current_view(&events).iter().map(|e| e.seq).collect();
        assert_eq!(view, vec![1, 2, 5]);

        // Answered after the re-send, it stays, with its answer.
        let mut more = events.clone();
        more.push(line(r#"{"seq":6,"at_ms":1,"from":"human","kind":"note","text":"yes","in_reply_to":2}"#));
        more.push(line(r#"{"seq":7,"at_ms":1,"from":"human","kind":"settled","question":2,"resolved_by":6}"#));
        let view: Vec<u64> = current_view(&more).iter().map(|e| e.seq).collect();
        assert_eq!(view, vec![1, 2, 5, 6, 7]);

        // A settled event that doesn't count leaves it open, and in view.
        let mut bogus = events.clone();
        bogus[3] = line(r#"{"seq":4,"at_ms":1,"from":"agent","kind":"settled","question":3,"resolved_by":1}"#);
        let view: Vec<u64> = current_view(&bogus).iter().map(|e| e.seq).collect();
        assert_eq!(view, vec![1, 2, 3, 5]);
    }


    #[test]
    fn a_log_naming_a_file_the_quoted_way_still_finds_it() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("old.jsonl");
        std::fs::write(
            &p,
            concat!(
                r#"{"seq":1,"at_ms":1,"from":"agent","kind":"bundle","chapters":[{"title":"t","hunks":[{"file":"\"caf\\303\\251.txt\"","header":"@@ -1 +1 @@"}]}]}"#, "\n",
                r#"{"seq":2,"at_ms":2,"from":"human","kind":"note","text":"?","file":"\"caf\\303\\251.txt\"","line":1}"#, "\n",
            ),
        )
        .unwrap();
        let events = read(&p);
        let Body::Bundle { chapters } = &events[0].body else { panic!() };
        assert_eq!(chapters[0].hunks[0].file, "café.txt");
        let Body::Note { file, .. } = &events[1].body else { panic!() };
        assert_eq!(file.as_deref(), Some("café.txt"));
    }

    #[test]
    fn an_ack_reads_as_written_and_a_malformed_one_is_dropped_alone() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("acks.jsonl");
        std::fs::write(
            &p,
            concat!(
                r#"{"seq":1,"at_ms":1,"from":"human","kind":"note","text":"why?"}"#, "\n",
                r#"{"seq":2,"at_ms":2,"from":"agent","kind":"ack","state":"working","of":[1]}"#, "\n",
                r#"{"seq":3,"at_ms":3,"from":"agent","kind":"ack","state":"pondering","of":[1]}"#, "\n",
                r#"{"seq":4,"at_ms":4,"from":"agent","kind":"reply","text":"because","in_reply_to":1}"#, "\n",
            ),
        )
        .unwrap();
        let events = read(&p);
        assert_eq!(events.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![1, 2, 4]);
        assert_eq!(events[1].body, Body::Ack { state: AckState::Working, of: vec![1] });
        // An ack is not part of any thread, and leaves the note open.
        assert_eq!(thread(&events, 1).iter().map(|e| e.seq).collect::<Vec<_>>(), vec![1, 4]);
        let line = serde_json::to_string(&events[1]).unwrap();
        assert!(line.contains(r#""kind":"ack","state":"working","of":[1]"#), "{line}");
    }

    #[test]
    fn a_note_or_hunk_naming_its_repo_reads_as_the_reviews_path_for_it() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("r.jsonl");
        std::fs::write(&p, concat!(
            r#"{"seq":1,"at_ms":1,"from":"agent","kind":"brief","title":"t","summary":"s","repos":[{"name":"api","repo":"/r/api","revision":"main...HEAD"}]}"#, "\n",
            r#"{"seq":2,"at_ms":1,"from":"agent","kind":"note","repo":"api","file":"src/x.rs","line":3,"text":"here","flag":"context"}"#, "\n",
            r#"{"seq":3,"at_ms":1,"from":"agent","kind":"bundle","chapters":[{"title":"c","hunks":[{"repo":"api","file":"src/x.rs","header":"@@ -1 +1 @@"},{"file":"api/y.rs","header":"@@ -1 +1 @@"}]}]}"#, "\n",
            r#"{"seq":4,"at_ms":1,"from":"agent","kind":"note","file":"plain.rs","line":1,"text":"no repo"}"#, "\n",
        )).unwrap();
        let events = read(&p);
        assert!(matches!(&events[1].body, Body::Note { file: Some(f), .. } if f == "api/src/x.rs"));
        let Body::Bundle { chapters } = &events[2].body else { panic!() };
        assert_eq!(chapters[0].hunks.iter().map(|h| h.file.as_str()).collect::<Vec<_>>(), ["api/src/x.rs", "api/y.rs"]);
        assert!(matches!(&events[3].body, Body::Note { file: Some(f), .. } if f == "plain.rs"));

        // In a review of one repo, or under a name no brief gives, `repo`
        // is not part of the path.
        let one = dir.path().join("one.jsonl");
        std::fs::write(&one, concat!(
            r#"{"seq":1,"at_ms":1,"from":"agent","kind":"brief","title":"t","summary":"s","repo":"/r/x"}"#, "\n",
            r#"{"seq":2,"at_ms":1,"from":"agent","kind":"note","repo":"/r/x","file":"src/a.rs","line":1,"text":"f","flag":"context"}"#, "\n",
        )).unwrap();
        assert!(matches!(&read(&one)[1].body, Body::Note { file: Some(f), .. } if f == "src/a.rs"));
        std::fs::write(dir.path().join("unknown.jsonl"), concat!(
            r#"{"seq":1,"at_ms":1,"from":"agent","kind":"brief","title":"t","summary":"s","repos":[{"name":"api","repo":"/r/api","revision":"main...HEAD"}]}"#, "\n",
            r#"{"seq":2,"at_ms":1,"from":"agent","kind":"note","repo":"android","file":"a.kt","line":1,"text":"f"}"#, "\n",
        )).unwrap();
        assert!(matches!(&read(&dir.path().join("unknown.jsonl"))[1].body, Body::Note { file: Some(f), .. } if f == "a.kt"));

        // A brief sent without a repo, then again with one, is about that repo.
        let late = dir.path().join("late.jsonl");
        std::fs::write(&late, concat!(
            r#"{"seq":1,"at_ms":1,"from":"agent","kind":"brief","title":"t","summary":"s"}"#, "\n",
            r#"{"seq":2,"at_ms":1,"from":"agent","kind":"brief","title":"t","summary":"s","repo":"/r/x"}"#, "\n",
        )).unwrap();
        assert_eq!(current_repo(&read(&late)).as_deref(), Some("/r/x"));
        assert_eq!(current_repos(&events)[0].name, "api");

        // Threshold writes a line note the same way, and reads it back joined.
        let parts = current_repos(&events);
        let note = Body::Note { text: "q".into(), file: Some("api/src/x.rs".into()), line: Some(3), line_content: None, chapter: None, in_reply_to: None, flag: None };
        append_in_repos(&p, Author::Human, None, note, Extras::default(), &parts).unwrap();
        let last = std::fs::read_to_string(&p).unwrap().lines().last().unwrap().to_string();
        assert!(last.contains(r#""repo":"api""#) && last.contains(r#""file":"src/x.rs""#), "{last}");
        assert!(last.starts_with(r#"{"seq":5,"at_ms":"#) && last.contains(r#""from":"human""#), "the usual order, which threshold-log reads by: {last}");
        assert!(matches!(&read(&p)[4].body, Body::Note { file: Some(f), .. } if f == "api/src/x.rs"));
    }


    #[test]
    fn an_item_made_for_one_request_leaves_another_in_the_thread_unanswered() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("r.jsonl");
        let line = |l: &str| {
            use std::io::Write;
            writeln!(std::fs::OpenOptions::new().create(true).append(true).open(&p).unwrap(), "{l}").unwrap();
        };
        line(r#"{"seq":1,"at_ms":1,"from":"agent","kind":"brief","title":"T","summary":"s"}"#);
        line(r#"{"seq":2,"at_ms":1,"from":"human","kind":"note","text":"a","ask":"Explanation"}"#);
        line(r#"{"seq":3,"at_ms":1,"from":"human","kind":"note","text":"b","ask":"Proof","in_reply_to":2}"#);
        line(r#"{"seq":4,"at_ms":1,"from":"agent","kind":"item","title":"A","files":[],"in_reply_to":2}"#);
        line(r#"{"seq":5,"at_ms":1,"from":"agent","kind":"revised","to":"main...HEAD"}"#);
        let skipped = |p: &Path| skipped_notes(&read(p)).iter().map(|e| e.seq).collect::<Vec<_>>();
        assert_eq!(skipped(&p), vec![3]);
        // Words of the wrong shape cost nothing but themselves.
        line(r#"{"seq":6,"at_ms":1,"from":"agent","kind":"reply","text":"hello","in_reply_to":3,"on":"the retry path","ask":["x"]}"#);
        let last = read(&p).pop().unwrap();
        assert!(last.seq == 6 && last.on.is_none() && last.ask.is_none());
        assert!(skipped(&p).is_empty(), "a reply answers all before it");
    }

    #[test]
    fn an_item_keeps_its_versions_joins_the_thread_that_asked_and_outlives_a_resend() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("r.jsonl");
        let item = |title: &str, replaces: Option<u64>, in_reply_to: Option<u64>| Body::Item {
            title: title.into(), label: Some("Lab".into()), chapter: None, replaces, in_reply_to,
            files: vec![ItemFile { name: "notes.md".into(), path: "/x".into(), size: 3 }],
        };
        append(&p, Author::Agent, None, brief()).unwrap(); // 1
        let ask = Body::Note { text: "Find out".into(), file: None, line: None, line_content: None, chapter: None, in_reply_to: None, flag: None };
        write_event(&p, Author::Human, None, ask.clone(), Extras { ask: Some("Lab".into()), ..Default::default() }, None::<fn(&mut String)>).unwrap(); // 2
        append(&p, Author::Agent, None, item("How slow", None, Some(2))).unwrap(); // 3
        append(&p, Author::Agent, None, item("Another", None, None)).unwrap(); // 4
        append(&p, Author::Agent, None, item("How slow, again", Some(3), None)).unwrap(); // 5
        append(&p, Author::Agent, None, item("Odd", Some(2), None)).unwrap(); // 6
        append(&p, Author::Human, None, Body::ItemMark { item: 5, mark: Mark::Ok }).unwrap(); // 7
        let spot = Spot { item: 5, file: Some("notes.md".into()), line: Some(2), content: Some("x".into()), at: None };
        write_event(&p, Author::Human, None, ask, Extras { on: Some(spot.clone()), ..Default::default() }, None::<fn(&mut String)>).unwrap(); // 8
        let events = read(&p);
        assert_eq!(events.len(), 8);
        assert_eq!(events[1].ask.as_deref(), Some("Lab"));
        assert_eq!(events[7].on, Some(spot));
        assert_eq!(
            items(&events),
            vec![ItemVersions { root: 3, latest: 5 }, ItemVersions { root: 4, latest: 4 }, ItemVersions { root: 6, latest: 6 }],
            "a replaces naming a note is not a version of it"
        );
        assert_eq!(thread(&events, 2).iter().map(|e| e.seq).collect::<Vec<_>>(), vec![2, 3]);

        append(&p, Author::Agent, None, Body::Revised { to: "main...HEAD".into(), note: None, restart: true }).unwrap(); // 9
        let events = read(&p);
        let left: Vec<u64> = skipped_notes(&events).iter().map(|e| e.seq).collect();
        assert_eq!(left, vec![8], "making what was asked for answers the note");
        append(&p, Author::Human, None, Body::Resolved { thread: 2 }).unwrap();
        let view: Vec<u64> = current_view(&read(&p)).iter().map(|e| e.seq).collect();
        assert!([3, 4, 5, 6, 7, 8, 9].iter().all(|s| view.contains(s)), "{view:?}");
        assert!(!view.contains(&2), "a settled request is history");
    }

    #[test]
    fn an_items_file_is_only_read_from_the_reviews_own_folder() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("r.jsonl");
        let assets = assets_dir(&p);
        std::fs::create_dir(&assets).unwrap();
        let (kept, outside) = (assets.join("abc"), dir.path().join("secret"));
        std::fs::write(&kept, "in").unwrap();
        std::fs::write(&outside, "out").unwrap();
        let file = |name: &str, path: &Path| ItemFile { name: name.into(), path: path.to_string_lossy().into_owned(), size: 2 };
        append(&p, Author::Agent, None, Body::Item { title: "t".into(), label: None, files: vec![file("a.txt", &kept), file("b.txt", &outside)], chapter: None, replaces: None, in_reply_to: None }).unwrap();
        let events = read(&p);
        assert_eq!(std::fs::read_to_string(item_file(&p, &events, 1, "a.txt").unwrap()).unwrap(), "in");
        assert!(item_file(&p, &events, 1, "b.txt").is_err());
        assert!(item_file(&p, &events, 1, "c.txt").is_err());
        assert!(item_file(&p, &events, 2, "a.txt").is_err());
        assert!(is_inside_name("out/a.txt") && !is_inside_name("../a") && !is_inside_name("/a") && !is_inside_name(""));
    }
}
