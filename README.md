# Laravel Rust Chat

Conversations for Laravel for Rust applications: direct messages, groups and channels for people and AI agents, with
threads, mentions, reactions, pins, bookmarks, drafts and unread counts, in the application's own database.

This is a community package. It is not made, maintained or endorsed by Laravel. Deutsch: [README.de.md](README.de.md)

**In development.** Nothing is released yet. The crate holds the conversations and their messages as a Rust API and as
JSON routes with their channels, files, voice messages and search; pages and MCP tools follow. Report vulnerabilities
as described in [SECURITY.md](https://github.com/bastianhenneberg/laravel-rust-chat/blob/main/SECURITY.md).

## Members

A member is a person or an AI agent of the application, by its key: `Member::Person(12)` or `Member::Agent(3)`. The
package knows nothing else of them; the application decides who they are and who may talk to whom. In JSON a member is
`{"kind": "person", "id": 12}`, in a mention `<@p:12>`; `<@all>` mentions everyone in the conversation.

## Conversations

`ChatServiceProvider` adds the tables to the application's migrations: `chat_conversations`, `chat_members`,
`chat_messages`, `chat_mentions`, `chat_reactions`, `chat_pins` and `chat_bookmarks`.

```rust
providers.add(ChatServiceProvider::new());
```

| Function | What it does |
|---|---|
| `open_direct(one, other)` | The direct conversation of two members, opened on first use; there is one per pair, whoever opens it |
| `create_group(owner, NewGroup::new().titled(title).with_members(members))` | A group its creator owns |
| `open_channel(owner, NewChannel::of(context))` | The channel of a record of the application, such as `Context::new("project", 12)`: one per record, given only to its members. `NewChannel::titled(title)` opens a channel of its own |
| `add_members(conversation, by, members)` | An owner adds members; who joins has read what came before |
| `remove_member(conversation, by, member)` | A member leaves, or an owner removes them; their bookmarks of it go; when the last owner leaves, the member who joined first takes over |
| `set_preferences(conversation, member, Preferences::new()…)` | A member's own settings: `notify(Notify::Mentions)`, `muted_until(time)`, `pinned()`, `archived()` and their opposites |
| `save_draft(conversation, member, draft)` | Keeps what a member started writing, for them alone |
| `conversations_of(member, Shelf::inbox())` | A page of a member's conversations, the most recently active first, with their unread counts and last message; `Shelf::archive()` lists the archived ones, `.after(&last)` the next page |

A direct conversation keeps its two members. A group and a channel take at most `MAX_MEMBERS_AT_ONCE` (500) members
in one call.

## Messages

A message's text is a `Body`: CommonMark without HTML, at most 8 000 characters, read as a tree of blocks and inlines
(`Body::document`) that a page renders as elements of its own. What could run in a browser never gets there:

- HTML, as a block or within a line, stays text, shown as written; an HTML block becomes code.
- A link leads to `http://`, `https://` or `mailto:`; any other link, `javascript:` or `data:` among them, refuses the
  whole text. An image becomes a link to it, so a message loads nothing from elsewhere.
- Control characters other than line breaks and tabs are refused, and so are bidi embeddings, overrides and
  isolates, which turn the text after them around, text that shows nothing, and more than 32 elements nested within
  one another, such as quotes in quotes. A title follows the same rules.

```rust
let sent = send(conversation, ada, NewMessage::text(Body::parse("Hi <@p:2>, **welcome**!")?)).await?;
```

| Function | What it does |
|---|---|
| `send(conversation, author, NewMessage::text(body))` | Sends a message; `.in_thread_of(root)` replies in a thread, `.with_client_ref(key)` sends it once however often the client retries. `NewMessage::transcript(body)` holds what was said in a call |
| `edit(message, author, body)` | Its author changes a message; a mention it adds must be of a member, one it had stays |
| `delete(message, author)` | Its author deletes a message: a tombstone without its text, reactions, pins and bookmarks keeps its place |
| `react(message, member, emoji)`, `unreact(…)` | A reaction with an emoji, at most 20 different ones per member and message |
| `mark_read(conversation, member, message)` | A member has read up to a message; reading never goes back |
| `pin(message, by)`, `unpin(…)`, `pins_of(conversation, member)` | Messages pinned for every member, at most 100 |
| `bookmark(message, member)`, `unbookmark(…)`, `bookmarks_of(member, before)` | Messages a member keeps for themselves |
| `messages(conversation, member, Page::Latest)` | A page of 50 messages with their reactions and files, without the replies in threads, in four queries; `Page::Before(id)` reads further back, `Page::After(id)` catches up |
| `thread(root, member, page)` | A message and a page of its replies, in four queries |
| `search(member, Search::words("rechnung"))` | The messages with the words in the member's conversations, newest first; see [Search](#search) |
| `delete_as_moderator(message, moderator)`, `remove_member_as_moderator(…)` | What a moderator does, as a member of the conversation |
| `unread_of(member)` | What the bell counts across a member's conversations, as each one's `Notify` lets it |

Each member has three counters: `unread_count`, the messages of others after the one they read that weren't deleted;
`unread_replies`, the same for replies in threads; and `unread_mentions`, those of both that mention them. Sending,
deleting, changing a mention and reading keep them in step. For now every member counts the replies of every thread;
the replies have a counter of their own so that following a thread can later decide which of them count, without
changing what is stored for the messages.

## What the application answers

The routes ask the application four things, each a trait it implements:

| Trait | Given with | What it answers |
|---|---|---|
| `ChatUser` | the account type of `routes::<User>` | `may(ChatAbility)`: `Use`, `CreateGroups`, `CreateChannels`, `MentionEveryone`, `Moderate`, `UseVoice` |
| `ChatDirectory` | `ChatServiceProvider::directory` | the profiles of members, in one go, the people found for a mention, and who a person may bring into a conversation |
| `ChatContext` | `ChatServiceProvider::contexts` | how a context is shown, who takes part in it, and whether someone may open or join its channel |
| `ChatEvents` | `ChatServiceProvider::events` | a new message to announce elsewhere, such as a push, to who the settings let hear it, in a queued job |

Before anyone is brought into a conversation, the routes ask `ChatDirectory::reachable` once for all of them: who
isn't there, is barred, or is an agent the person may not use is refused with `422` under `member` or `members`.
Without a directory, members are shown by their keys and nobody else is brought in; without contexts, nobody opens or
joins the channel of one through the routes; without events, the chat's own channels are all.

## Routes

`routes::<User>` adds JSON routes under a prefix of the application's choice; `channels::<User>` authorizes the chat's
channels in its `routes/channels.rs`:

```rust
routing.web(|route| route.prefix("/chat").group(laravel_rust_chat::routes::<User>));
routing.channels(laravel_rust_chat::channels::<User>);
```

Every route answers a guest with `401`, an account that may not `Use` the chat with `403`, and an account that isn't a
member of the conversation or message the path names with `404`, as for one that isn't there: these come before the
input is read, so who may not learns nothing from input they send. Input that doesn't pass answers `422` with its
field.

| Route | What it does |
|---|---|
| `GET /conversations?archive&after&after_activity` | The list, or the archive, by key |
| `POST /directs`, `/groups`, `/channels` | Opens or creates a conversation; groups need `CreateGroups`, channels `CreateChannels`. A channel of a context (`context_kind`, `context_id`) needs `ChatContext::may_open` and joins it when it is there |
| `GET /conversations/{c}` | The conversation, the account's place in it, its members with their profiles and its context |
| `POST /conversations/{c}/join` | Joins the channel of a context the application lets the account take part in; `404` for anything else |
| `PUT /conversations/{c}/preferences`, `/draft`, `/read` | The account's own settings, draft and reading |
| `POST /conversations/{c}/members`, `DELETE …/members/{member}` | An owner adds or removes members; a member leaves; a moderator removes one |
| `POST /conversations/{c}/typing` | Tells the others that the account types, at most 30 times a minute; see [Real time](#real-time) |
| `GET /conversations/{c}/messages?before&after`, `GET /messages/{m}/thread` | Pages of messages and of a thread |
| `POST /conversations/{c}/messages` | Sends a message, as JSON or as a form with `files[]`; `<@all>` needs `MentionEveryone`, `voice=1` needs `UseVoice` |
| `PUT`, `DELETE /messages/{m}` | Its author changes or deletes it; a moderator who is a member deletes it too |
| `PUT`, `DELETE /messages/{m}/reactions/{emoji}`, `/pin`, `/bookmark` | Reactions, pins and bookmarks |
| `GET /conversations/{c}/pins`, `GET /bookmarks?before` | Pinned messages and the account's bookmarks |
| `GET /search?q&conversation&author&from&until&attachments&before` | See [Search](#search) |
| `GET /unread` | What the bell counts: conversations, messages and mentions |
| `GET /people?q` | People to mention or add, from `ChatDirectory` |
| `GET /attachments/{a}` | Leads to a file's signed address; see [Files](#files-and-voice-messages) |

## Real time

| Channel | Who may listen | What it carries |
|---|---|---|
| `private-chat.members.person.{id}` | That person alone, while they may `Use` the chat | Everything in their conversations: messages, edits, deletions, transcripts, reactions, pins, members, typing; and `ReadUpTo`, how far they read |
| `presence-chat.presence` | Everyone who may `Use` the chat | Who is online, as `{"kind": "person", "id": 12}` and nothing more |

A conversation has no channel of its own. Reverb checks who may listen only when a page subscribes: a member who left
or was removed would go on hearing a conversation's channel on a page still open. So each change reads the
conversation's members after its lock and goes to each of their own channels; who left before it isn't among them and
hears nothing more, however long their page stays open. That costs one call to Reverb for every 100 members; a group of
100 measured 2 ms more at the 95th percentile than one channel. Nor does anyone see who has a conversation open, which
would tell who read what.

Typing goes through the server, `POST /conversations/{c}/typing`, which broadcasts `Typing` with the member the session
names to the other members and keeps nothing; a browser can't type in someone else's name. An application's bell is a
live prop on the person's own channel that reloads `unread_of` when a `MessageSent` arrives. A message in a broadcast
carries its `client_ref`, the key its author's page sent it under, so that page can replace what it showed while
sending; for anyone else the key is of no use, as it finds only the author's own messages.

The chat sends nothing from browser to browser: run Reverb with `REVERB_APP_ACCEPT_CLIENT_EVENTS_FROM=none`. Reverb
lets subscribers whisper by default, and on a private or presence channel it can't name the sender, so whoever is on
`chat.presence` could send everyone online anything, in nobody's name and past the throttle.

A channel keeps nothing for who isn't listening: a page that reconnects, after a restart of Reverb or a network that
dropped, catches up with `GET /conversations/{c}/messages?after={last}`.

## Files and voice messages

A message holds up to 10 files of up to 25 MB each, `Uploads` changes both and the disk, `local` unless the
application says. The form is read whole, and the route checks the number and size of the files before it keeps any,
answering `422` under `files`: a browser hears why, where an answer before the body is read looks like a broken
connection to it. A file's type is read from its content, never its name, and its name must be at most 255 characters
without control characters or text that turns around. It is kept under a random name, on a disk that isn't public.

`GET /attachments/{a}` leads a member to an address signed for them that lasts five minutes. That address hands the
file out only to the same person while they are a member: pictures (PNG, JPEG, GIF, WebP) and recordings (WebM and
MP4, as browsers record, Ogg, Opus, MP3, M4A, AAC, WAV) inline, every other file, SVG and HTML included, as a download
of type `application/octet-stream`, always with `nosniff`, `Content-Security-Policy: sandbox` and
`Cache-Control: private, no-store`. A page that plays a long recording asks for a fresh address once five minutes
have passed. Deleting a message deletes its files.

A voice message is one recording, without text. With a `Transcriber`, `ChatServiceProvider::transcribe_with`, a
queued job hands it to the application's speech-to-text service once the message is sent, keeps the text with the
file, makes it searchable and broadcasts `MessageTranscribed`; it tries five times. Without one, voice messages have no
transcript.

## Search

`search(member, Search::words(…))` finds messages by their words and file names, and a voice message by its
transcript, in the conversations the member is a member of now, without deleted messages: 50 at a time, the newest
first, the next page `.before(last)`. Filters: `.in_conversation`, `.by(author)`, `.sent_after`, `.sent_before`,
`.with_files()`. On PostgreSQL the words are found in German, with their forms (`Rechnungen` finds `Rechnung`) and as
a search engine reads them (`"…"`, `or`, `-`), through a GIN index; MySQL and MariaDB find whole words with their
full-text index; SQLite finds each word as part of a word.

## Rules every change keeps

- Each change is one function, which a page's handler, an MCP tool and a console command all call. It runs in one
  transaction that locks the conversation's row first, then reads, checks and writes; two changes of one conversation
  wait for each other, and a refusal comes before anything is written. On SQLite, which has no row locks, a write that
  changes nothing takes the database's lock first.
- Who isn't a member gets `404`, so a conversation's existence stays hidden. A member who may not do something gets
  `Refused` (`403`): only an owner changes the members, only its author changes or deletes a message. Input that
  doesn't pass answers with a validation error (`422`) under its field, its message one of `MESSAGES`, under the name
  an application translates it by.
- Each change tells the application by an event once the transaction commits: `MessageSent`, `MessageEdited`,
  `MessageDeleted`, `ReactionChanged`, `PinChanged`, `ReadUpTo` and `MembersChanged`. They are broadcast on the
  private channel `chat.conversations.{id}`; `ReadUpTo` only on the reader's own `chat.members.person.{id}`, and
  `MembersChanged` also on the channels of who joined or left. Who may listen on a channel, the application decides.

## Limitations

- One application database: the tables have no column for a tenant.
- Someone who may no longer `Use` the chat, or whose account is barred, keeps their own channel and `chat.presence` on
  a page still open until it reconnects: Reverb has no way yet to end a subscription from the server. They hear only
  what happens in conversations they are still a member of; remove them from those, too.
- Read receipts per person, pages, MCP tools, thumbnails, deleting old messages and calls come later.

## Developing

- `cargo test --all-features --locked` against the database `DATABASE_URL` names: PostgreSQL, MySQL, MariaDB or SQLite
  (`-- --test-threads=1`), each test on a copy of its own.
- The tests of changes at the same time, which print how much 20 senders in one channel hold each other up, and the
  measurements of a conversation of 10 000 messages and of a search among 20 000, with the plans the database
  chooses, empty their database: the suite leaves
  them out, and they run only when `CHAT_CONCURRENCY` names the same database as `DATABASE_URL`. CI runs them on a
  database of their own next to each database's tests; `scripts/concurrency.sh` runs them on databases of its own.
- `scripts/rust-like-ci.sh` runs CI's Rust and database jobs in Docker, those tests included.

## License

MIT, see [LICENSE](LICENSE).
