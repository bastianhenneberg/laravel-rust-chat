# Changelog

All notable changes to this crate are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate follows
[Semantic Versioning](https://semver.org).

## Unreleased

The API and the routes are those of 0.11.1.

### Upgrading

Run `laravel chat:ui`, which writes the page header anew.

### Changed

- A long title breaks within the page header instead of running out of the screen on a phone. The chat's own page
  always shows the same short title, but the header goes into the application with `laravel chat:ui` and behaves there
  as those of the other packages do.
- CI lints the library and its tests with every combination of the features (`scripts/check-features.sh`), so a
  break that only some of them show comes out at once.

## 0.11.1 – 2026-12-31

The API, the routes and the pages are those of 0.11.0; there is nothing to do when upgrading.

### Changed

- laravel-rust-support is a dependency of the feature `ui` only, whose pages are all the crate needs it for. Cargo no
  longer warns of an unused dependency without `ui`, and an application with neither `ui` nor `mcp` no longer builds
  it; with `mcp` it still comes with laravel-rust-mcp-access.
- CI also lints and tests the crate without its optional features.
- The checks of the pages run with vite-plus 1.12.0, which closes five vulnerabilities `npm audit` reported in the
  development tools. An application never gets them from this crate.

## 0.11.0 – 2026-12-28

The chat runs on laravel-rust 0.7.

### Upgrading

1. This release requires laravel-rust 0.7. Upgrade the application to it first, as its `docs/upgrade.md` describes
   for 0.6 and 0.7, and raise this dependency to `0.11` in the same step, with laravel-rust-support 0.3,
   laravel-rust-mcp-access 0.16 and laravel-rust-wayfinder 0.6: an application on laravel-rust 0.7 can't use a crate
   built for 0.5.
2. Run `laravel chat:ui` and `laravel wayfinder:generate` again, as after every update.

No table and no route parameter of this crate has another name: the chat names its tables itself, and the framework's
new rules for plurals and singulars (its 0.6) don't reach them. There is no migration, and the chat's code and the
README's examples stay the same.

### Changed

- **Breaking:** built on laravel-rust 0.7, laravel-rust-support 0.3, laravel-rust-mcp-access 0.16 and, with `ui`,
  laravel-rust-wayfinder 0.6.

## 0.10.0 – 2026-12-26

A call nobody took stands as a line in the direct conversation of the two, and a page kept in the browser misses no
message any more.

### Upgrading

1. Raise laravel-rust-mcp-access to 0.15.2 in the same step.
2. Run `laravel migrate`: `chat_messages` gets the columns of a call.
3. Run `laravel chat:ui` and `laravel wayfinder:generate` again.
4. Look at each `match` over `MessageKind`: the new `Call` goes into its wildcard arm, and such a message has neither
   author nor text.
5. A client of the MCP tools that sends a field a tool doesn't know is refused now, with the field's name.

### Added

- `post_call(CallRecord::missed(id, caller, other, rang_at))` writes a call nobody took into the direct conversation
  of the two, once per `CallId`. The message, of the new kind `MessageKind::Call`, has no author and no text but a
  `call` with the caller, the outcome and when it rang, so each page says it in its reader's language. It is unread
  only for who was called. The members' pages hear of it; `ChatEvents` and webhooks don't, as the application tells of
  the call itself. A caller who is forgotten leaves nothing of the call, and `Export::calls` holds a member's calls
  without who the other one was.
- The page shows such a call to who was called as missed, and to the caller as not answered, also in the list. The slot
  `callBack` of `ChatSlots` stands beside a missed one, such as a button of the application that calls back.

### Changed

- Built on laravel-rust-mcp-access 0.15.2 and laravel-rust-support 0.2.2. A tool refuses a field it doesn't know, with
  its name, instead of passing over it.

### Fixed

- What the browser keeps of a conversation has no gap any more after a message the page missed, before its channel was
  subscribed or while the connection was lost: the page reads what is missing. A conversation that missed more than a
  page is kept from its newest page on instead of being forgotten, and of two changes at the same time none is lost.
- The page says why the server refused a change in the language the server answered in, instead of only that it isn't
  allowed.
- A history that is closed while it still scrolls, such as the chat in a meeting's room, is where the reader left it
  once it is shown again, instead of at its end.

## 0.9.0 – 2026-12-26

The tools run on laravel-rust-mcp-access 0.15, whose areas are abilities with an English label made by `text!`.

### Upgrading

Raise laravel-rust-mcp-access to 0.15 together with laravel-rust-api-tokens 0.10, as their upgrade notes describe. The
chat's code stays the same.

### Changed

- Built on laravel-rust-mcp-access 0.15 and laravel-rust-support 0.2.1.

### Documentation

- `ChatHolder` says that an agent at an MCP entrance calls without a token, and what that means for a super admin's
  powers.

## 0.8.0 – 2026-12-25

The tools run on laravel-rust-mcp-access 0.14, whose entrances let in agents the application checks itself.

### Upgrading

Raise laravel-rust-mcp-access to 0.14 in the same step and run `laravel migrate`, as its upgrade notes describe. The
tools need nothing more: an agent at an entrance acts as the person its entrance names, with that account's `may` and
membership. An agent comes without a token, so `current_token()` is `None` for it, as in the browser. If your `may`
grants a super admin's powers when there is no token, an agent gets them too: leave them out where your entrance's
`caller` builds the holder (README, MCP).

### Changed

- Built on laravel-rust-mcp-access 0.14.

## 0.7.2 – 2026-12-25

### Upgrading

1. Run `laravel chat:ui` again.

### Fixed

- `ConversationPanel`, the conversation in a page of the application such as a meeting's room, catches up what it
  missed as the chat's page does: once its channel is subscribed, after a lost connection, and from before the reader's
  own message sent meanwhile. It caught up nothing before, so a message sent meanwhile showed only after a reload.
- The chat in a panel that was hidden, such as a meeting's room before the reader opens it, shows the newest message once
  it is shown, unless the reader had scrolled up. It opened at the oldest one it had loaded.
- A page opened from what the browser kept catches up from the last message it had without a gap, not from the newest
  it shows: one sent just before the reader's own while the page didn't listen no longer stays missing.
- Older messages that arrive after the conversation started again from its newest page are left out instead of leaving
  a hole before it.
- A conversation left while it caught up no longer counts its missed messages as unread a second time.
- After a lost connection the newest message, the reader's own, stays in view when what was caught up comes before it.
- The README says that the limit of ten pages counts since the page last caught up.

## 0.7.1 – 2026-12-25

### Upgrading

1. Run `laravel chat:ui` again: the pages catch up once their channel is subscribed, not only after a lost connection.

### Fixed

- The crate documentation and `Search::words` say what 0.7.0 left out: a function that may answer with a refusal or
  a validation error takes its text from `lang::get!`, and like it, panics outside a running application.
- A message sent between the server rendering the chat's page and the subscription of its channel shows at once, not
  only after a reload. The pages catch up each time Reverb confirms the subscription: the first time, and after a lost
  connection, where they caught up as soon as the connection was back, a moment before the channel listened again. A
  conversation opened while the page listens is caught up when the list heard of a newer message than the server read
  for it, and a message caught up after a newer one leaves the newer in the list.
- A message sent just before the reader's own no longer stays hidden until a reload when the page wasn't listening:
  the page catches up after the last message the server listed for it, not after the newest it shows. The same holds
  after catching up failed, and when Back opens the page again. A page that missed more than ten pages of messages
  starts the conversation again from its newest page instead of reading every one.
- A list the server read before a message arrived no longer takes that message out of the list again.

## 0.7.0 – 2026-12-24

The chat's messages come with their German translation, in the language of the request.

### Upgrading

1. `MESSAGES` is gone, and with it the names an application translated the messages under. Delete the translations
   under `validation.chat_…`: German comes with the package. For another language or your own wording, add the English
   text to your `lang/<locale>.json`, which wins over the package's. The language is the framework's, `APP_LOCALE` or
   `lang::set_locale`, which laravel-rust-localization sets from 0.8.1 on.
2. `ChatHolder::translate_tool` is gone: delete it from your holder. A tool's description comes in the language
   `McpHolder::speaking` sets, from the same translations.
3. `Refused` is no longer `Copy`. Its `message` stays the English text; it displays in the request's language.
4. Run `laravel chat:ui` again: the comment of `vendor/chat/i18n.ts` changed with the language the server answers in.

### Added

- The German translation of every message, `lang/de.json`, looked up by the framework.

### Changed

- Built on laravel-rust-support 0.2 and, with `mcp`, laravel-rust-mcp-access 0.13; the lockfile takes
  laravel-rust-wayfinder 0.5.1. An application raises laravel-rust-mcp-access to 0.13 and laravel-rust-api-tokens to
  0.9 in the same step, as their upgrade notes describe. A tool's refusal with a reason other than `403` and `404`,
  such as a listener's `409`, now reaches the client with that reason and is logged as `denied`.
- A refusal (`403`), a validation error (`422`) and a tool's description come in the request's language, through
  `lang::get!`, instead of in English for the application to translate afterwards, which laravel-rust-localization 0.9
  no longer does.

### Fixed

- The chat's pages show the wording an application overrides with laravel-rust-localization 0.9 as well, which shares
  every text by its whole key (`"chat.title"`) instead of in groups. Both forms work.

### Removed

- `MESSAGES`, the names to translate the messages under, and `ChatHolder::translate_tool`.

## 0.6.0 – 2026-12-23

### Changed

- Built on laravel-rust 0.5, laravel-rust-wayfinder 0.5 with `ui` and laravel-rust-mcp-access 0.12 with `mcp`; the
  lockfile takes laravel-rust-support 0.1.4. An application moves to laravel-rust 0.5 together with the packages; a
  chat for 0.4 doesn't fit beside them.

## 0.5.1 – 2026-12-18

### Changed

- The lockfile takes laravel-rust-api-tokens 0.7.2, laravel-rust-mcp-access 0.11.2, laravel-rust-wayfinder 0.4.1,
  rmcp 3.16, tracing 0.1.45, zip 9.10 and mail-builder 2.0.2. What the crate asks for stays the same.
- The agent skills under `.agents/skills` are those of laravel-rust 0.4.0, which find the framework's documentation
  with `docs-path.mjs`.
- The README and `NewAttachment::stored` say which files the chat deletes: only those its messages hold, by the path
  stored with each, never others it finds on a disk. A file handed over with `NewAttachment::stored` belongs to the
  chat from then on and goes with its message, and the disk may hold the application's own files as well. A test puts
  foreign files beside the chat's on the disk and shows that `chat:prune` leaves them.

## 0.5.0 – 2026-12-17

### Changed

- Built on laravel-rust 0.4, laravel-rust-wayfinder 0.4 with `ui` and laravel-rust-mcp-access 0.11 with `mcp`.

### Fixed

- `chat:prune` gets through when the scheduler runs it in a debug build of laravel-rust 0.4. The scheduler's own frames
  take most of the 2 MiB of a worker or test thread there, and the pruning on top of them overflowed it and aborted
  the process. The pruning now runs in a task of its own, which starts at the foot of the stack, with the command's
  context and tracing span, and the command waits for it. Release builds were not affected.

### Upgrading

- Breaking: raise laravel-rust to `0.4` as its `docs/upgrade.md` describes, with `ui` laravel-rust-wayfinder to `0.4`
  and with `mcp` laravel-rust-mcp-access to `0.11`, and take this crate with the tag `v0.5.0`. An application on
  laravel-rust 0.3 stays on `v0.4.0`.

## 0.4.0 – 2026-12-17

### Added

- With the feature `ui`: `ChatSlots` (`vendor/chat/slots`), where the application puts actions of its own into the
  header of the open conversation, such as starting a call there; and `ConversationPanel` (`vendor/chat/embedded`),
  one conversation's history and where to write for a page of the application's own, such as a meeting's room, with
  `embedded` and `Embedded` (`ChatEmbedded`), which read what it needs.
- `profiled`, the members as the application shows them (`Profiled`, `ChatProfiled`, read in Rust with `member` and
  `profile`), and with the feature `ui`
  `people_url`, where a page finds people and agents to write to: for a page of the application's own, such as one
  that invites to a meeting.
- `add_members_as_moderator`: adds members as a moderator, who needn't own the conversation, such as the host of a
  meeting whose conversation it is. `MembersChanged` says `by_moderator` for it, as for a moderator's removal.

### Upgrading

- Run `laravel chat:ui`: it writes the two new files.

## 0.3.1 – 2026-12-16

### Added

- `ConversationAbandoned`, for the application's audit log: a conversation was deleted with all its messages and files,
  as its last member left or was forgotten. It isn't broadcast.

### Fixed

- A direct conversation, a group or a channel without a context in which nobody is left goes whole at once, when its
  last member leaves (`remove_member`) or is forgotten (`forget_member`, `ForgetMember`), with its messages and files:
  nobody could read it any more, nor bring anyone back into it. Before, its tombstones and empty places stayed until
  the retention ran out, 24 months after the last message. The change runs in the transaction that took the member out,
  under the conversation's lock. The channel of a context stays, as the application may bring members back into it.
- `chat:prune` deletes a conversation without a context that was left without members before, counted in
  `ChatPruned`.
- A member's avatar without a picture shows the initials of their first and last word, each its first letter or
  digit, as an application's own avatars commonly do: "Ada (Test)" is "AT", not "A(", and "E2E Ausrollen4 B" is "EB",
  not "EA". Before, the page took the first sign of the first two words.

## 0.3.0 – 2026-12-16

### Changed

- Built on laravel-rust-mcp-access 0.10, a public dependency of the feature `mcp`. A tool's refusal tells the client
  why with the message the routes answer with, such as `ONLY_THE_AUTHOR`, `ONLY_OWNERS` or `CHANNEL_STAYS_ARCHIVED`,
  instead of only that it isn't allowed. A tool call that the database ends for a conflict with another at the same
  time runs again, three times at most, and then answers `mcp-access.conflict`.

### Upgrading

- Breaking, with `mcp`: raise laravel-rust-mcp-access to `0.10` with the tag `v0.3.0`, as its CHANGELOG describes:
  `McpHolder::may_reach` takes a `Reach`, `resource` takes the issuer, and `mcp-access.conflict` needs a translation.
  The chat's tools reach beyond the database only through events, broadcasts and jobs, which wait for the commit, and
  delete files once it commits, so a call run again does nothing twice.

## 0.2.1 – 2026-12-15

### Added

- `ChatDirectory::who_may_hear(members)`: who of a change's members still hears of it, asked once for all of them. An
  account switched off, or one that lost the right to use the chat, hears nothing more on a page it kept open, which
  Reverb keeps connected, not even that it was taken out of a conversation, and gets no push or webhook of a new
  message. Its default lets everyone hear, as before.
- `opened_channels_after(after, kind, limit)`: the contexts of the channels opened, one page at a time and of one kind
  if asked, for an application with many channels.
- `CHANNEL_STAYS_ARCHIVED`, the refusal of bringing back a context's channel by someone who may no longer open it.
- A message written offline in a thread that is gone since waits in its conversation, which the page offers to send it
  into. Run `laravel chat:ui`.

### Changed

- `unarchive` and `unarchive_as_moderator` bring back the channel of a context only while who does it may open the
  context; `unarchive_context` brings it back always. Until now an owner brought back a channel whose record was
  deleted, and it could be written in again.
- `archive_context` and `unarchive_context` take the lock all openings share first: an opening of the channel at the
  same time no longer leaves an open channel for a record that is gone.
- The page, opened without a connection at a conversation's address from a copy of another address, opens that
  conversation from what the browser kept, instead of the list, and the list for one it didn't keep, instead of the
  conversation of the copy. A copy marked `<meta name="chat-offline-copy">` by the application's service worker starts
  from what was kept also where the browser has a network but the server gives no answer.
- On a narrow screen the header of a conversation shows its whole name: the way back is an arrow, named for who
  doesn't see it, and the pinned messages a pin with their number.
- Without a connection the page shows nobody else as online or offline, as it doesn't know; the reader's own status
  says "Offline" and can't be set until the connection is back.
- A tab whose reader signed out elsewhere says so when something is written, keeps it in the field and loads again.
- What waits to be sent goes in the order it was written, also two in the same millisecond.

## 0.2.0 – 2026-12-15

### Breaking

- `ChatUser` builds on the new `ChatAccount`: `may` and `member` move there. `ChatUser` names `type Account`, who may
  act at a signed address and through the tools, and `account(member)` finds it by its member instead of an account's
  id. An application implements `ChatAccount` for its user and gives `type Account = Self` where only people chat.
- `mcp::ChatHolder::chat_user` is now `chat_account`, which gives the account behind the token as any `ChatAccount`.
- A signed address names its member, such as `p:12` or `a:3`, instead of an account's id: an address issued by an
  earlier version is refused with `404` once the application runs this one; they last five minutes.

### Added

- `ChatAccount`: whoever acts in the chat, a person or an AI agent, with `member()` and `may(ChatAbility)`. An
  application whose agents have accounts of their own, such as service accounts, lets them use the MCP tools and the
  signed addresses as themselves.
- The page marks an AI agent with a badge wherever it names one: in the list of conversations, in the header of a
  direct conversation, at its messages and among the people found to start a conversation with. Run `laravel chat:ui`.

## 0.1.2 – 2026-12-15

### Added

- The pages work without a connection: they keep the newest conversations and messages in the browser for the reader
  alone, show them when the server can't be reached, and send what is written meanwhile once it can, each message
  once under its key. `vendor/chat/offline` gives the application `keepChatOnlyFor`, `forgetChatInThisBrowser` and
  `unsentCount`, for signing in and out. New files `connection.ts`, `keeping.ts`, `offline.ts` and `queued.tsx`; run
  `laravel chat:ui`.

### Changed

- A message's `client_ref` reaches only its author: no broadcast carries it, and nobody else reads it with the
  message. Until now every member saw the key the author chose.
- Sending again under a key finds the message also in a conversation archived since: an author whose answer was lost
  learns that it arrived, instead of being told the conversation is archived.

## 0.1.1 – 2026-12-15

### Added

- `channels_of(Member)`: the contexts of the channels a member has a place in or had one, also one a sync took them
  out of, and `opened_channels()`: the contexts of all channels opened, oldest first, in one query each. An
  application lets each follow with `SyncChannel` when a change may touch them, such as someone's rights, a role's or
  whether an account is active; until now it had to read the chat's tables itself.
- `ChatContext::who_may_open(members, context)`: who of several members may open a context's channel, all at once.
  `sync_channel` asks it once instead of `may_open` for each; its default asks `may_open` of each, so an
  application that doesn't give it works as before.

### Changed

- `sync_channel` brings back who it took out as soon as `may_open` lets them in again, not only when
  `ChatContext::members` names them: someone who joined a customer's channel of their own accord and lost their
  rights for a while, or whose account was switched off, has their place back with them. They didn't leave
  themselves. Who left themselves, was taken out by an owner or a moderator, or was forgotten still stays out.

## 0.1.0 – 2026-12-15

First release.

### Added

- `channel_of(&Context)`: whether a context's channel was opened, and which it is, so a record's page can lead to it;
  who may join it, `ChatContext::may_open` still decides, and who may not neither reads nor joins it.
- `sync_channel(&Context)` and the queued job `SyncChannel`: a context's channel follows the context, as the
  application's `ChatContext` answers now. A person who takes part in it and never belonged to the channel joins it,
  a person who may no longer open it is taken out, and comes back when they take part again; who left it themselves
  or was taken out by an owner or a moderator isn't brought back, and agents stay. It takes the lock all openings
  share first, and tells of the change with `MembersChanged` without `by`: once of who was taken out, then once of who
  joined, so who was taken out learns no names of who joins.
- Joining a context's channel through the routes or the MCP tool asks `ChatContext::may_open` under the channel's
  lock, and opening one asks it, and `ChatContext::members`, under the lock all openings share, so a sync after a
  change of the context never misses the join or the opening.
- The page's list names the channel of a context after it, as `ChatContext::describe` says when the page is read,
  in one call for all its channels, and the conversation's header links its title to the context's page; a channel
  with a title of its own keeps it, and its header still names the context.
- `MembersChanged` says how it came about: `opened` when the conversation was opened with it, `by_moderator` when a
  moderator took a member out, so an application's log tells them apart.
- `Context` is read back from JSON, such as a queued job's, and checked again as `Context::new` checks it.
- Privacy (GDPR), see the README's section: retention with `prune`, `laravel chat:prune` and a daily schedule at 03:00
  (24 months after a thread's last message, 12 months after a conversation was archived for everyone; `Retention`
  changes them); archiving a group or a channel for everyone (`archive`, `archive_as_moderator`, `unarchive`,
  `archive_context`, `PUT` and `DELETE /conversations/{c}/archive`) and deleting it (`delete_conversation`,
  `DELETE /conversations/{c}`), after which nobody writes in it; a member's export of their own data (`export`,
  `Export::into_zip`, `GET /export`, the right `ChatAbility::Export`, `laravel chat:export --person --to`); forgetting a
  deleted account (`forget_member`, the job `ForgetMember`), whose messages become tombstones and whose places stay
  empty, marked as forgotten, so that `sync_channel` never takes them in again. The MCP tools
  `chat_conversation_archive`, `chat_conversation_unarchive`, `chat_conversation_delete` and `chat_export`; the events
  `ChatPruned`, `ChatExported`, `MemberForgotten`, `ConversationArchived`, `ConversationUnarchived`,
  `ConversationDeleted` and `MessagesForgotten`; `Conversation::archived_at`. The page archives, brings back and deletes
  a conversation for everyone from its header, shows an archived one without a composer, offers the export and names
  a tombstone's author, and a forgotten member another message mentions (`Message::forgotten`), "Deleted account".
- The dependency `zip` 9.9.0, without its default features: it only writes the export's archive, without compression
  (the files are kept as they were sent), so it brings no compression crate; MIT, the crate most Rust projects use
  for ZIP, maintained by zip-rs (zip2). It adds `zip`, `typed-path`, `constant_time_eq`, `nix` and `cfg_aliases` to
  the lock file, and `cargo deny check` passes.

- Pages with the feature `ui`: `GET /` and `GET /conversations/{c}` answer a browser with the chat's page, rendered
  with Inertia, and `laravel chat:ui` writes it into the application, with `assert_ui_current` for its tests. The page
  hears new messages, every change and who is online on the reader's own channel, through `@laravel/echo-react` and
  `pusher-js` in the application. Changes answer with a toast, except sending, reactions,
  reading and drafts, whose result shows in the history; errors always do. The side panel has an address of its own
  (`?thread=12`, `?panel=pins`, `?panel=bookmarks`, `?panel=search&q=…`), which Back closes; the list shows the newest
  message's text without its marks and members by name (`ChatRow.last_message` comes with its `document`); a
  reconnected page catches up after the newest message it shows and keeps the thread open; a voice message that wasn't
  sent stays, with the reason, to be sent again under the same key.
- Who is online, `PUT` and `DELETE /presence`, `online_of` and `PresenceChanged`: by the rule of the status, only to
  who shares a conversation with the member, written at most once a minute, online for two minutes after; a goodbye
  counts at most once a minute, and another tab that is seen beats at once when one closes; `at` says when, so a page
  keeps the latest of broadcasts that arrive out of order; the channel
  `chat.presence`, whose members everyone on it saw, is gone.
- A member's status, `PUT` and `DELETE /status`, `chat_status_set` and `chat_status_clear`: available, busy, away or
  do not disturb, with a note of one line and an end, seen only by the member and who shares a conversation with
  them, and heard as `StatusChanged`.
- `MessageSent`, `MessageEdited` and `MessageAppended` carry the text's `document`, as the routes show it, so a page
  draws a message it hears without parsing its text; webhooks get it too. A broadcast leaves a text or a transcript
  (`MessageTranscribed`) longer than `BROADCAST_TEXT_BYTES` out and says `"abridged": true`, so that it stays within
  Reverb's limit.
- A voice message's length, `duration_ms`, which the page measures while recording and the attachment shows.
- The feature `typescript`: `ts_rs::TS` for the types the routes and pages show, named with a `Chat` prefix.
- A message with text to a conversation, not to a thread, takes the place of the author's draft there, which it clears
  in the same transaction; a voice message's transcription is queued after `MessageSent`, so a page hears the message
  before its transcript even with a queue that runs at once.
- MCP tools with the feature `mcp`: `mcp::tools` gives laravel-rust-mcp-access one tool for each route, which asks for
  the rights, then for the membership, then reads its arguments, and locks its conversation first when it changes
  something. `chat_attachment_get` and `chat_attachment_upload_url` hand out addresses signed for one member and five
  minutes, so that no file passes through MCP; an upload address sends one message, and asks the account named by
  `ChatUser::account` again whether it may when it is used, as a download address does.
- `chat_locks`: opening a direct conversation or a context's channel takes its turn on its one row, then locks the
  conversation if it is there, before anything is read, so that openings at the same time, over MCP or the routes,
  find each other on every database.
- `append` and `chat_message_append`: an author continues their own message in the first two minutes, as a streamed
  answer does, heard as `MessageAppended`; `APPEND_WINDOW_SECONDS`.
- Webhooks with the feature `webhooks`: `SignedWebhooks` sends new messages, mentions and changes of membership to the
  endpoints `WebhookSubscribers` names, signed as Standard Webhooks asks, tried again on `429`, `5xx` and no answer,
  never into the server's own networks, and with nothing the member can no longer read.
- Routes as JSON, `routes::<User>`, behind the traits the application implements: `ChatUser` (`may(ChatAbility)`),
  `ChatDirectory` (profiles, finding people), `ChatContext` (showing a context, its people, who may open or join its
  channel) and `ChatEvents` (announcing a new message elsewhere, in a queued job). A guest hears `401`, an account
  without the ability `403`, one that isn't a member `404`, all before the input is read.
- `channels::<User>`: a person's own channel and who is online. Every event of a conversation goes to the own channel
  of each member it reads after its lock, so who left or was removed hears nothing more on a page still open; a
  conversation has no channel of its own. `Typing` goes through a throttled route with the member the session names,
  and nothing is kept.
- `ChatDirectory::reachable`: before anyone is brought into a conversation, the routes ask the application once who
  the person may reach, and refuse everyone else.
- Files with a message, up to `Uploads` (10 files of 25 MB unless the application says): checked once the form is
  read and before any is kept, typed by their content, kept under random names on a disk that isn't public, handed out
  through an address signed for one member for five minutes, inline only for pictures and sounds, and deleted with
  their message.
- Voice messages, one recording as a browser makes it (WebM, MP4) or another sound file, transcribed after they are
  sent by the application's `Transcriber` in a queued job.
- `search` and `Search`: German full-text search on PostgreSQL, whole words on MySQL and MariaDB, parts of words on
  SQLite, among the conversations the member is in now, with filters and pages by key.
- `<@all>` mentions everyone in a conversation; `join_channel` and `NewChannel::or_join` for the channel of a context;
  `delete_as_moderator`, `remove_member_as_moderator`, `unread_of`, `conversation` and `context_of`.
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
