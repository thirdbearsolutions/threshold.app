//! # threshold-core
//!
//! Parse `git diff` output into a structured, renderable form (`diff`),
//! count what it changes (`facts`), validate the revision
//! a diff is taken against (`revision`), resolve that revision to the
//! commits it names so the diff cannot move under the reviewer (`pin`),
//! carry the review conversation between agent and human (`session`),
//! persist a log of approve/reject decisions (`log`), and cut a reviewed
//! narrative into a stack of branches, one per chapter (`cut`).

mod anchor;
mod bundle;
mod cut;
mod diff;
mod inbox;
mod log;
mod pin;
pub mod repos;
mod revision;
mod facts;
mod session;

pub use anchor::{map_line, pin_when, resolve as resolve_anchors, Anchor, AnchorStatus};
pub use bundle::{coverage, hunk_refs, not_shown_in, Chapter, Coverage, HunkRef};
pub use cut::{branch_name, partial_path, plan as cut_plan, whole_only, CutPlan, CutProblem, CutStep, Side as CutSide};
pub use diff::{line_at, parse_unified_diff, unquote_path, DiffFile, DiffLine, FileStatus, Hunk, LineKind};
pub use inbox::{delete_review, inbox_dir, list as list_reviews, resolve_name as resolve_review_name, set_archived, stack_of, waiting, ReviewNameError, ReviewSummary, INBOX_SUBPATH};
pub use log::{append as append_decision, load as load_decisions, now_ms, Decision, Verdict};
pub use repos::{RepoPart, RepoPin};
pub use pin::{digest, is_object_id, parse_range, Pin, Range};
pub use revision::{validate_revision, RevisionError, MAX_REVISION_LEN};
pub use facts::{summarize, DiffFacts};
pub use session::{
    append as append_event, chapter_state, flag_counts, flagged, repeated_flags, thread, current_bundle, current_pin, current_repo, current_repos, repo_pins_in, append_in_repos, current_revision, current_view, diagnose, last_seq, read as read_session, read_since, open_threads, open_questions, questions, current_verdict, resolution, restarted_at, skipped_notes, verdict as session_verdict,
    AckState, Author, Body, ChapterState, Event, Flag, Mark, QuestionState, Attachment, append_attached, is_deleted, DELETED_MARK, assets_dir, save_attachment, is_attachment_of, media_type_of, MAX_ATTACHMENT_BYTES, MEDIA_TYPES,
};
