# Changelog

All notable changes to this crate are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate follows [Semantic Versioning](https://semver.org).

## Unreleased

### Added

- `Member`: a person or an AI agent of the application, by its key.
- The tables of conversations, their members and messages, with mentions, reactions, pins and bookmarks, added by
  `ChatServiceProvider`, with checks in the database for what each column may hold.
- Conversations: `open_direct` (one per pair), `create_group`, `open_channel` (one per `Context`, given only to its
  members, or one of its own), `add_members`, `remove_member` (who leaves takes their bookmarks of it along),
  `set_preferences`, `save_draft`, `membership_of` and `conversations_of`.
- Messages: `send` (once per client's key with `ClientRef`, in a thread with `in_thread_of`), `edit`, `delete` (a
  tombstone), `react`, `unreact`, `mark_read`, `pin`, `unpin`, `bookmark`, `unbookmark`, `messages`, `thread`,
  `pins_of` and `bookmarks_of`, with unread counts of messages, of replies in threads and of mentions kept in step.
  An edit checks only the mentions it adds: one of a member who has left since stays.
  Every member counts the replies of every thread for now; their own counter lets following a thread come later
  without changing what is stored.
- `Body`: CommonMark without HTML, read as a typed tree; links only to `http://`, `https://` and `mailto:`; no bidi
  controls that turn the text around, and no text that shows nothing, in a body or a title. `Title`, `Draft`,
  `Emoji` (UTS #51), `Context` and `ClientRef`, each made only by parsing, with their errors in `MESSAGES`.
- Each change in one transaction that locks the conversation first, and its event once it commits: `MessageSent`,
  `MessageEdited`, `MessageDeleted`, `ReactionChanged`, `PinChanged`, `ReadUpTo` and `MembersChanged`, broadcast on
  private channels.
