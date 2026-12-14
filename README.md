# Laravel Rust Chat

Conversations for Laravel for Rust applications: direct messages, groups and channels for people and AI agents, with
threads, mentions, reactions, pins, bookmarks, drafts and unread counts, in the application's own database.

This is a community package. It is not made, maintained or endorsed by Laravel. Deutsch: [README.de.md](README.de.md)

**In development.** Nothing is released yet. So far the crate holds the conversations and their messages as a Rust API;
routes, pages, broadcasting in operation, attachments, search and MCP tools follow. Report vulnerabilities as described
in [SECURITY.md](https://github.com/bastianhenneberg/laravel-rust-chat/blob/main/SECURITY.md).

## Members

A member is a person or an AI agent of the application, by its key: `Member::Person(12)` or `Member::Agent(3)`. The
package knows nothing else of them; the application decides who they are and who may talk to whom. In JSON a member is
`{"kind": "person", "id": 12}`, in a mention `<@p:12>`.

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
| `messages(conversation, member, Page::Latest)` | A page of 50 messages with their reactions, without the replies in threads, in three queries; `Page::Before(id)` reads further back, `Page::After(id)` catches up |
| `thread(root, member, page)` | A message and a page of its replies, in three queries |

Each member has three counters: `unread_count`, the messages of others after the one they read that weren't deleted;
`unread_replies`, the same for replies in threads; and `unread_mentions`, those of both that mention them. Sending,
deleting, changing a mention and reading keep them in step. For now every member counts the replies of every thread;
the replies have a counter of their own so that following a thread can later decide which of them count, without
changing what is stored for the messages.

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
- `@everyone`, rights beyond owner and member, attachments, search, read receipts and calls come later.

## Developing

- `cargo test --all-features --locked` against the database `DATABASE_URL` names: PostgreSQL, MySQL, MariaDB or SQLite
  (`-- --test-threads=1`), each test on a copy of its own.
- The tests of changes at the same time, which print how much 20 senders in one channel hold each other up, and the
  measurements of a conversation of 10 000 messages with the plan of a page, empty their database: the suite leaves
  them out, and they run only when `CHAT_CONCURRENCY` names the same database as `DATABASE_URL`. CI runs them on a
  database of their own next to each database's tests; `scripts/concurrency.sh` runs them on databases of its own.
- `scripts/rust-like-ci.sh` runs CI's Rust and database jobs in Docker, those tests included.

## License

MIT, see [LICENSE](LICENSE).
