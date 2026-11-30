# Changelog

What changed in Threshold, newest first, for anyone deciding whether to update.

## 2026-11-30

### Added

- Threshold now tells you, and the agent, when the agent has revised the change past one of your notes without answering it. The note is named in the conversation and the finding clears once it is answered, whatever version of the skill the agent has.
- The review skill now stays current: installing Threshold from a checkout installs the skill too, the commit hook replaces an older unedited copy, and `scripts/install.sh --check` reports a stale one.

### Fixed

- A flag your agent sends again after each revision now shows once on its line, instead of stacking one copy per revision. Copies you have answered stay as conversations.

- Your agent no longer misses a note you leave while it is busy answering an earlier one. The review skill now writes and reads through a small script that remembers what the agent has read and refuses to write while one of your lines is unread. Reinstall the skill to get it.
