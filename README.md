# Laravel Rust Chat

Conversations for Laravel for Rust applications: direct messages, groups and channels for people and AI agents, with
threads, mentions, reactions, pins, bookmarks, drafts and unread counts, in the application's own database.

This is a community package. It is not made, maintained or endorsed by Laravel. Deutsch: [README.de.md](README.de.md)

The crate holds the conversations and their messages as a Rust API and as JSON routes with their channels, files,
voice messages and search, as pages with the feature `ui`, as MCP tools and as signed webhooks.

Version 0.11.1. As a product package it doesn't go to crates.io: an application takes a release by its tag in this
repository, and `Cargo.lock` holds its commit.

```toml
[dependencies.laravel-rust-chat]
git = "https://github.com/bastianhenneberg/laravel-rust-chat.git"
tag = "v0.11.1"
features = ["ui", "mcp"]
```

Report vulnerabilities as described in
[SECURITY.md](https://github.com/bastianhenneberg/laravel-rust-chat/blob/main/SECURITY.md).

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
| `channel_of(&context)` | The channel of a context, when it was opened: only whether there is one, as a record's page shows a way to it; who may join it, `ChatContext::may_open` still says |
| `sync_channel(&context)`, `SyncChannel::of(context)` | Brings a context's channel in line with the context: who takes part in it and never belonged to it joins, a person `may_open` now refuses is taken out and comes back when they take part or may open it again, asked once through `ChatContext::who_may_open`. Who left the channel themselves, or was taken out by an owner or a moderator, isn't brought back; agents stay, and an archived channel stays as it is. The application dispatches the job from its own events, such as someone joining a project's team |
| `channels_of(member)`, `opened_channels()` | The contexts of the channels a member has a place in or had one, also one they were taken out of, and of all channels opened, oldest first, in one query each: the application lets each follow with `SyncChannel` when what may touch them changes, such as someone's rights or a role's |
| `opened_channels_after(after, kind, limit)` | The same as `opened_channels()`, one page at a time and of one kind if asked: `OpenedChannels { contexts, next }`, where `next` is `after` for the next page, for an application with many channels |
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
| `post_call(CallRecord::missed(id, caller, other, rang_at))` | Writes a call nobody took into the direct conversation of the two, once per `CallId`: a line with the time it rang, without an author, unread only for who was called. Your application tells them of the call itself; the chat's events and webhooks don't. Call it in a queued job after your transaction committed |
| `edit(message, author, body)` | Its author changes a message; a mention it adds must be of a member, one it had stays |
| `delete(message, author)` | Its author deletes a message: a tombstone without its text, reactions, pins and bookmarks keeps its place |
| `react(message, member, emoji)`, `unreact(…)` | A reaction with an emoji, at most 20 different ones per member and message |
| `mark_read(conversation, member, message)` | A member has read up to a message; reading never goes back |
| `pin(message, by)`, `unpin(…)`, `pins_of(conversation, member)` | Messages pinned for every member, at most 100 |
| `bookmark(message, member)`, `unbookmark(…)`, `bookmarks_of(member, before)` | Messages a member keeps for themselves |
| `messages(conversation, member, Page::Latest)` | A page of 50 messages with their reactions and files, without the replies in threads, in four queries; `Page::Before(id)` reads further back, `Page::After(id)` catches up |
| `thread(root, member, page)` | A message and a page of its replies, in four queries |
| `search(member, Search::words("rechnung"))` | The messages with the words in the member's conversations, newest first; see [Search](#search) |
| `delete_as_moderator(message, moderator)`, `add_members_as_moderator(…)`, `remove_member_as_moderator(…)` | What a moderator does, as a member of the conversation |
| `unread_of(member)` | What the bell counts across a member's conversations, as each one's `Notify` lets it |

Each member has three counters: `unread_count`, the messages of others after the one they read that weren't deleted;
`unread_replies`, the same for replies in threads; and `unread_mentions`, those of both that mention them. Sending,
deleting, changing a mention and reading keep them in step. For now every member counts the replies of every thread;
the replies have a counter of their own so that following a thread can later decide which of them count, without
changing what is stored for the messages.

## What the application answers

The routes ask the application five things, each a trait it implements:

| Trait | Given with | What it answers |
|---|---|---|
| `ChatAccount` | whoever acts: the user, and an agent's account | `member()`: who acts, a person or an agent; `may(ChatAbility)`: `Use`, `CreateGroups`, `CreateChannels`, `MentionEveryone`, `Moderate`, `UseVoice` |
| `ChatUser` | the account type of `routes::<User>`, a `ChatAccount` that signs in | `type Account`: who may act at a signed address and through the tools; `account(member)`: that account, where no session names it |
| `ChatDirectory` | `ChatServiceProvider::directory` | the profiles of members, in one go, the people found for a mention, who a person may bring into a conversation, and who still hears of changes (`who_may_hear`, everyone unless it says otherwise) |
| `ChatContext` | `ChatServiceProvider::contexts` | how a context is shown, who takes part in it, and whether someone, or who of several at once (`who_may_open`), may open or join its channel |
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
| `PUT`, `DELETE /status` | The account's status; see [Status](#status) |
| `PUT`, `DELETE /conversations/{c}/archive` | An owner or a moderator archives a group or a channel for everyone, or brings it back |
| `DELETE /conversations/{c}` | A moderator (`Moderate`) deletes a group or a channel for everyone |
| `GET /export` | The account's own data as one ZIP archive (`Export`); see [Privacy](#privacy-gdpr) |

## MCP tools

With the feature `mcp`, `mcp::tools::<User>(area)` gives the chat's tools to
[laravel-rust-mcp-access](https://crates.io/crates/laravel-rust-mcp-access), one for each route: an AI agent of the
application reads and writes in the chat with its own token, as itself, with the rights the application gives its
account. The token's holder implements `mcp::ChatHolder`, which names the account the chat asks, a person or an
agent:

```rust
impl ChatHolder for User {
    type User = User;

    fn chat_account(&self) -> Option<impl ChatAccount + '_> {
        Some(self)
    }
}

McpAccessServiceProvider::new(laravel_rust_chat::mcp::tools::<User>(Area::Chat))
```

The tools ask `ChatAccount::may` of the account, not the token. If your tokens let someone do less than in the browser,
such as a super admin who holds their super powers only through a token that opens an area for them, answer in `may`
as the token of the current request lets them act. `laravel_rust_api_tokens::current_token()` gives that token, the
one of the MCP call, and `None` in a request without one, such as in the browser:

```rust,ignore
use laravel_rust_api_tokens::current_token;

impl ChatAccount for User {
    fn member(&self) -> Member {
        // A person is `p:<id>`; an agent with an account of its own would be `Member::Agent(id)`.
        Member::Person(self.id)
    }

    async fn may(&self, ability: ChatAbility) -> laravel::Result<bool> {
        let permission = /* the permission for `ability` */;
        // Through a token, the super powers only with the area `super_admin`; `permissions()` holds the roles'.
        if self.is_super_admin && current_token().await.is_none_or(|token| token.can(SUPER_ADMIN)) {
            return Ok(true);
        }
        Ok(self.permissions().await?.contains(permission))
    }
}
```

An agent at one of your laravel-rust-mcp-access entrances (`McpEntrance`) comes without a token, so `current_token()` is
`None` for it as in the browser, and this check would give it the super powers. Leave them out where your entrance's
`caller` builds the holder, such as with `is_super_admin: false`: an agent then acts with what the person's roles give.

Each tool asks, in this order, before it reads the rest of its arguments: whether the holder may `Use` the chat and do
what the tool does (`CreateGroups`, `CreateChannels`), and whether they are a member of the conversation it names; a
message or a file is named together with its conversation. Who may not hears why, as the routes say it, such as that
only an owner changes the members, or "you may not do that" where the refusal gives no reason; who isn't a member hears
"not found". A tool that changes something locks its conversation as the first thing its transaction does, before the
application is asked anything, so that it waits for another change of it as the routes do; opening a direct conversation
or a context's channel first takes its turn as every opening does, see
[Rules every change keeps](#rules-every-change-keeps).

| Tools | What they do |
|---|---|
| `chat_conversations_list`, `chat_conversation_get`, `chat_messages_list`, `chat_thread_get`, `chat_pins_list`, `chat_bookmarks_list`, `chat_search`, `chat_unread`, `chat_people` | Read as the routes do |
| `chat_direct_open`, `chat_group_create`, `chat_channel_open`, `chat_channel_join`, `chat_members_add`, `chat_member_remove`, `chat_preferences_set`, `chat_draft_save`, `chat_read_mark`, `chat_typing` | Conversations and the holder's place in them |
| `chat_message_send`, `chat_message_edit`, `chat_message_delete`, `chat_react`, `chat_unreact`, `chat_pin`, `chat_unpin`, `chat_bookmark`, `chat_unbookmark` | Messages; a `client_ref` makes sending again find the message |
| `chat_status_set`, `chat_status_clear` | The holder's status, as `PUT` and `DELETE /status` |
| `chat_conversation_archive`, `chat_conversation_unarchive`, `chat_conversation_delete` | Archives a group or a channel for everyone, brings it back or deletes it, as the routes do |
| `chat_export` | The holder's own data as JSON (`Export`), with an address that downloads the ZIP archive with their files in the next five minutes |
| `chat_message_append` | Adds text to the end of the holder's own message in the first two minutes after it was sent, for an answer that is streamed: each part reaches the members at once as `MessageAppended`, and counts as one unread message |
| `chat_attachment_get` | A file's name, type and size, with an address that downloads it in the next five minutes, while the holder may still `Use` the chat and is a member |
| `chat_attachment_upload_url` | An address that sends one message with files in the next five minutes, as a form with `files[]`; it is signed for the holder and the conversation; when it is used, the holder must still be a member who may `Use` the chat, and `<@all>` and voice need the right both when it was given and when it is used; posting to it again answers with the message it sent |

A file never passes through MCP itself: its addresses are signed for one member, such as `p:12` or `a:3`, and need no
session; `ChatUser::account` finds the account they name, and a member who left since is refused. An application whose
AI agents have accounts of their own, such as service accounts, makes `ChatUser::Account` a type that is either, so that
an agent's address sends and downloads as the agent. A tool's description comes in the language `McpHolder::speaking`
sets.

## Webhooks

With the feature `webhooks`, `ChatServiceProvider::webhooks(SignedWebhooks::new(subscribers))` sends the chat's events
to endpoints the application names, signed as [Standard Webhooks](https://www.standardwebhooks.com) asks: the service
of an AI agent hears of a message for it, answers through the MCP tools, and needs nothing else of the application.

| Type | For whom |
|---|---|
| `chat.message.created`, `chat.mention` | Each member the settings let hear of a new message; `chat.mention` when it mentions them |
| `chat.member.added`, `chat.member.removed` | The member added to a conversation, or who left it or was taken out |

The body is `{"type", "timestamp", "data"}`, with the headers `webhook-id` (the same on every try),
`webhook-timestamp` and `webhook-signature` (`v1,` and the HMAC-SHA256 in Base64). `data` holds the conversation, the
member and, for a message, the message as the member reads it, when it is sent: a message deleted since, or a member
who left since, is not told.

The application implements `WebhookSubscribers`: the endpoints of members, all in one go, and each endpoint with its
URL and `WebhookSecret` when it is sent, so that the chat keeps no secret, not even in its queue; and what to do when
an endpoint answers `410 Gone`. Each event goes to each endpoint in a queued job of its own, `chat.webhook`: `2xx`
takes it; `429`, `5xx`, a timeout of 15 seconds or no answer is tried again after 10 seconds, a minute, 5 and 30
minutes, 2 and 6 hours, or after a `Retry-After` up to 6 hours, eight times in all; any other answer is given up on.

The chat sends only over HTTPS to a host on the public internet: an address of the server's own networks
(loopback, private, link-local such as `169.254.169.254`, shared, IPv6 forms of them) is refused, a host name is
checked when it is resolved and the connection uses the addresses checked, so a name that points elsewhere a moment
later reaches nothing new. No redirect is followed and no proxy asked. `SignedWebhooks::allow_private_networks` lifts
this for a test or a development machine.

## Real time

| Channel | Who may listen | What it carries |
|---|---|---|
| `private-chat.members.person.{id}` | That person alone, while they may `Use` the chat | Everything in their conversations: messages, edits, deletions, transcripts, reactions, pins, members, typing; `ReadUpTo`, how far they read; and the status of who shares a conversation with them and whether they are online |

A conversation has no channel of its own. Reverb checks who may listen only when a page subscribes: a member who left
or was removed would go on hearing a conversation's channel on a page still open. So each change reads the
conversation's members after its lock and goes to each of their own channels; who left before it isn't among them and
hears nothing more, however long their page stays open. That costs one call to Reverb for every 100 members; a group of
100 measured 2 ms more at the 95th percentile than one channel. Nor does anyone see who has a conversation open, which
would tell who read what. Nor is there a channel of everyone online, whose members everyone listening would see.

The same holds for an account switched off, or one that lost the right to use the chat, while its page stays open:
Reverb keeps the connection, as it asks only when the page subscribes, and Reverb's call that ends a user's
connections reaches only members of a presence channel. `ChatDirectory::who_may_hear` therefore says, for all the
members of a change at once, who still hears of it; the chat sends to nobody it leaves out, so the open page hears
nothing more: no message, no name, no status, not even that it was taken out of a conversation. Nor is a new message
announced to it, through `ChatEvents` or as a webhook. It runs in the change's transaction, so it should be one read.

Typing goes through the server, `POST /conversations/{c}/typing`, which broadcasts `Typing` with the member the session
names to the other members and keeps nothing; a browser can't type in someone else's name. An application's bell is a
live prop on the person's own channel that reloads `unread_of` when a `MessageSent` arrives. A message in a broadcast
carries its `client_ref`, the key its author's page sent it under, so that page can replace what it showed while
sending; for anyone else the key is of no use, as it finds only the author's own messages.

The chat sends nothing from browser to browser: run Reverb with `REVERB_APP_ACCEPT_CLIENT_EVENTS_FROM=none`. Reverb
lets subscribers whisper by default, and on a private channel it can't name the sender, past the throttle.

A channel keeps nothing for who isn't listening: a page catches up with
`GET /conversations/{c}/messages?after={last}` each time Reverb confirms its subscription, once it listens, for what was
sent between the server rendering it and the subscription, and again after a restart of Reverb or a network that
dropped. `{last}` is the last message the server listed for the page, not the newest it shows: the reader's own message,
sent while the page didn't listen, may be newer than one it missed. The pages of `chat:ui` do so for the open
conversation, read the open thread's newest replies and the list again, and keep the thread and the older messages they
showed; `ConversationPanel` catches up its conversation the same way. After more than ten pages since it last caught
up, the conversation starts again from its newest page, and the older ones are read on request. A conversation they
open while listening is caught up as well when the list heard of a newer message than the server read for it.

A broadcast that would carry more than `BROADCAST_TEXT_BYTES` (4 000 bytes) of a message or a transcript leaves out
the text, the document, the transcript and the message's `body` and says `"abridged": true`: Reverb takes 10 000 bytes
in one call by default (`REVERB_MAX_REQUEST_SIZE`), a message's text may hold 8 000 characters and a transcript more.
A page that hears one reads the message from the routes; listeners and webhooks get the whole event.

## Status

A member says how reachable they are: `available`, `busy`, `away` or `do_not_disturb`, with a note of one line of at
most 80 characters and, if they like, the time it ends (`until`, which must lie ahead). `PUT /status` sets it and
answers with it, `DELETE /status` takes it back and answers `204`; both broadcast `StatusChanged` on the member's own
channel and the channels of who shares a conversation with them. A status is no directory: only the member and who
shares a conversation with them see it, on the page and in `statuses_for`; nobody else learns that one is set. The
note keeps the rules of a message's text: a character that turns text around or a control character answers `422`.

The page of `chat:ui` shows an availability as a dot in the theme's tokens alone, which the shape tells apart without
color too: available filled in `primary`, away a ring in `primary`, busy filled in `destructive`, do not disturb
`destructive` with a bar, offline a ring in `muted-foreground`. A reader of the screen hears its name.

### Who is online

Whether a member is online follows the rule of their status: only they and who shares a conversation with them learn it,
in `online_of` and as `PresenceChanged` on their own channels; there is no list of everyone online. A page that is seen
says so with `PUT /presence` every 30 seconds and at once when it is seen again; a page that is hidden says nothing. The
member is online for `ONLINE_SECONDS` (2 minutes) after the beat that was written, and a beat is written, and told, at
most once in `BEAT_SECONDS` (a minute): a page open all day costs one write and one broadcast a minute. When the page is
closed it says so with `DELETE /presence`, and who hears of the member sees them offline at once; otherwise their time
runs out. Another page of theirs that is seen hears it and beats at once, so closing one of two tabs leaves them online.
A goodbye counts at most once a minute as well, and the beat after it is written at once: a page that comes and goes is
told at most three times a minute. `PresenceChanged` says when the page said it, `at`: broadcasts may arrive out of
order, and the page keeps the latest by it, so a goodbye that arrives after the beat written after it changes nothing.
Both routes take 10 calls a minute together. The table keeps one row per member, when they were last seen and last said
goodbye, and no history. An agent has no page and is never online; there is no MCP tool for it.

The beat is told through the broadcaster, in the queue: run one. With the `sync` queue a broadcaster that is down fails
every beat that is written, as it fails sending a message; the page says so in one toast for its life, not every
minute.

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

The chat deletes only the files its messages hold, each by the path stored with it, and never looks through a disk for
others: the files of uploads, kept under `chat/` with a random name, and the files an application hands over with
`NewAttachment::stored`. Such a file belongs to the chat from then on and goes with its message, so hand over a copy of
a file the application keeps for itself. The disk may therefore hold the application's own files as well, `local`
included.

A voice message is one recording, without text. With a `Transcriber`, `ChatServiceProvider::transcribe_with`, a
queued job hands it to the application's speech-to-text service once the message is sent, keeps the text with the
file, makes it searchable and broadcasts `MessageTranscribed`; it tries five times. Without one, voice messages have no
transcript.

A page that records says how long the recording is, `duration_ms` beside `voice=1`, at most an hour; a recording a
browser makes doesn't say it itself. The attachment shows it as `duration_ms`, nothing when it wasn't given.

## Search

`search(member, Search::words(…))` finds messages by their words and file names, and a voice message by its
transcript, in the conversations the member is a member of now, without deleted messages: 50 at a time, the newest
first, the next page `.before(last)`. Filters: `.in_conversation`, `.by(author)`, `.sent_after`, `.sent_before`,
`.with_files()`. On PostgreSQL the words are found in German, with their forms (`Rechnungen` finds `Rechnung`) and as
a search engine reads them (`"…"`, `or`, `-`), through a GIN index; MySQL and MariaDB find whole words with their
full-text index; SQLite finds each word as part of a word.

## Pages

With the feature `ui`, `GET /` under the chat's prefix and `GET /conversations/{c}` answer a browser with the chat's
page, rendered with Inertia: the list of conversations with their status and unread counts, the open conversation with
its history, threads in a side panel, search, pins, bookmarks, drafts, the reader's status and voice messages. A client
that asks for JSON still gets JSON. On a phone the list and the open conversation take the screen in turn.

Run `laravel chat:ui` after installing and after every update: it writes the pages to `resources/js/pages/vendor/chat`
and `resources/js/vendor/chat`, replacing what an earlier version wrote, and Vite builds them with your own pages.
Check the files in. The command replaces and removes only files that start with its line
`// Generated by laravel-rust-chat …`, and names a shadcn/ui component the pages need that your application lacks,
before it writes anything: `avatar`, `badge`, `button`, `checkbox`, `dialog`, `dropdown-menu`, `empty`, `field`,
`input`, `select`, `sheet` and `textarea`. `assert_ui_current` in a test of your application fails when the files are
older than the crate. The pages read their props from `@/wayfinder/pages`, which `laravel wayfinder:generate` writes
from the crate's Rust types, whose names begin with `Chat`; run it after `laravel chat:ui`. What the routes answer as
JSON beside the props is in `vendor/chat/answers.ts`, which a test of the crate keeps to the Rust types.

New messages, edits, reactions, transcripts, typing, statuses and who is online arrive over the reader's own channel
(see [Real time](#real-time)), through
[`@laravel/echo-react`](https://www.npmjs.com/package/@laravel/echo-react), which brings `laravel-echo`, and
[`pusher-js`](https://www.npmjs.com/package/pusher-js) for Reverb's protocol. Both are MIT, maintained by Laravel and
Pusher, and what the framework's broadcasting guide uses; the pages need them because nothing else in an Inertia
application listens to Reverb. Add them to your application and configure Echo once, where the application starts:

```shell
npm install @laravel/echo-react pusher-js
```

```ts
import { socketId } from '@inertiajs/react';
import { configureEcho, echo } from '@laravel/echo-react';

configureEcho({
    broadcaster: 'reverb',
    key: import.meta.env.VITE_REVERB_APP_KEY,
    wsHost: import.meta.env.VITE_REVERB_HOST,
    wsPort: Number(import.meta.env.VITE_REVERB_PORT),
    wssPort: Number(import.meta.env.VITE_REVERB_PORT),
    forceTLS: import.meta.env.VITE_REVERB_SCHEME === 'https',
    enabledTransports: ['ws', 'wss'],
});
socketId.resolveUsing(() => echo().socketId());
```

The pages listen to the names the server broadcasts, as they are, whatever namespace the application gives Echo. An
application with laravel-rust-security-headers allows Reverb's address in its policy,
`.allow(Directive::ConnectSrc, Source::host("wss://reverb.example.com"))`, and the microphone for voice messages,
`.permissions_policy(PermissionsPolicy::strict().allow(Feature::Microphone, Allow::SelfOrigin))`: the strict defaults
refuse both, and the page then hears nothing, or offers no recording.

Every change answers with a toast, an error always, except for four whose result shows at once in the history: sending,
a reaction, reading and saving a draft. `vendor/chat/toasts.ts` holds the toasts' texts, for the place your application
shows its toasts. The pages' wording comes in German and English (`vendor/chat/i18n`); any text can be overridden under
the same key in the translations your pages share. A refusal from the server comes in the request's language. Without
the feature the crate brings no Inertia and no TypeScript; the `typescript` feature alone gives the types `ts_rs::TS`.

### Your own actions, and the chat in your own pages

Your application adds its own actions to the header of the open conversation, such as starting a call there, with
`ChatSlots` from `vendor/chat/slots`, around the chat's page in a layout of yours. `callBack` stands beside a call the
reader missed (`post_call`), not beside one they made:

```tsx
<ChatSlots.Provider
    value={{
        conversationActions: (conversation) => <StartCall conversation={conversation.id} />,
        callBack: (conversation) => <CallBack conversation={conversation.id} />,
    }}
>
    {children}
</ChatSlots.Provider>
```

A page of your own shows one conversation beside its content with `ConversationPanel` from `vendor/chat/embedded`: its
history and where to write, without the list, the pins or its settings; a thread opens on the chat's page in a tab of
its own. The handler of the page reads what the panel needs with `laravel_rust_chat::embedded(&user, conversation)`
(`404` for who isn't a member) and hands it over as a prop, whose type is `ChatEmbedded`. The panel hears the reader's
channel with the Echo your application configured, and catches up what it missed as the chat's page does.

### Without a connection

The page keeps what it shows in the browser's IndexedDB, for the reader alone: the newest 30 conversations of the list,
and the newest 50 messages of each of the 10 conversations opened last, without files or sound. When the server can't
be reached, the page says so above the list, shows what it kept, and opens a kept conversation without asking the
server. A text written then waits in the browser, under the key it is sent with, and goes once the server answers
again: right away, when the browser is online again, and after a while again while it isn't. The key makes it arrive
once, even after an answer that was lost. Files and voice messages need a connection. What waits shows below the
messages and in the list, and can be taken back; what the server refuses waits with the reason until it is discarded.
A message written in a thread whose first message was deleted meanwhile waits in the conversation, where it can be
sent into the conversation instead. Messages go in the order they were written, also two in the same millisecond. Only
one of the reader's tabs sends at a time; when the session has ended, sending stops and the page leads to the sign-in.
A tab whose reader signed out elsewhere, or after whom another signed in, keeps what is written in the field, says so,
and is loaded again. Without a connection, the page shows nobody else as online or offline: it doesn't know. The
reader's own status says "Offline", which the reader is, and can't be set until the connection is back.

The chat's page itself reads, keeps and sends nothing before it has made what is kept the reader's: what another member,
nobody known, or the reader too long ago kept, it forgets first. Every write checks the owner again, so a tab left open
after signing out keeps nothing more, and every message that waits names who wrote it and goes for them alone.

What is kept belongs to one member. Call `keepChatOnlyFor` from `vendor/chat/offline` with the member signed in on
every page, the sign-in page among them, with `null` when nobody is, and `forgetChatInThisBrowser` when the reader
signs out; `unsentCount` says beforehand how many messages would go with it. Answering the sign-out with
`Clear-Site-Data: "cache", "storage"` forgets it too when the page's script can't. What wasn't used for 14 days goes.

A conversation opened without a connection needs the page itself: a service worker of the application answers a
navigation to the chat's routes from its cache when the network fails. The pages bring none, as an application has one
service worker for all its pages. One kept copy of the page serves every address of the chat: the page opens the
conversation the browser's address names from what it kept, whatever address the copy was taken at, and the list for one
it didn't keep. The application's worker marks the copy it serves with `<meta name="chat-offline-copy">` in its head:
the page then starts from what it kept even where the browser has a network but the server gives no answer. Without the
mark, it starts so only when the browser has no network. A page the server served keeps what it loaded when the
connection goes later.

## Privacy (GDPR)

The chat keeps a person's messages only as long as it needs them, tells each person what it holds of them, and forgets
an account that is gone. Each of these tells the application by an event, from which it writes its audit log.

**Retention.** `laravel chat:prune` deletes what is due, and the provider schedules it daily at 03:00, so the
application's scheduler has to run (`laravel schedule:run` every minute, or `schedule:work`). A thread of a direct
conversation, a group or a channel without a context is deleted 24 months after its last message, with its replies,
files, mentions, reactions, pins and bookmarks; a conversation archived for everyone, a context's channel included, is
deleted 12 months after it was archived, and one left without messages goes, too, and so does one without a context with
no member left, as a conversation left before version 0.3.1 can be. A context's channel keeps its messages until it is
archived, which `archive_context` does when the application closes the context, such as a project.
`ChatServiceProvider::retention(Retention { months_after_last_message, months_after_archived })` changes the months.
Each run goes 500 threads at a time, one transaction for each conversation, and says what it deleted by `ChatPruned`.

**Archiving and deleting for everyone.** `archive` lets an owner, `archive_as_moderator` a moderator, archive a group or
a channel: it moves to the archive of every member, nobody sends, edits, reacts, pins, adds members or joins it any more
(`CONVERSATION_ARCHIVED`), reading, deleting and leaving still work, and `unarchive` brings it back. The channel of a
context comes back that way only while who brings it back may open its context, as `ChatContext::may_open` says: one
archived as its record was deleted stays in the archive (`CHANNEL_STAYS_ARCHIVED`), unless the application brings it
back with `unarchive_context`. `archive_context` and `unarchive_context` take the lock all openings share first, so an
opening of the channel that runs at the same time ends before and its channel is archived with it. A direct conversation
stays; each member archives it only for themselves (`DIRECT_STAYS`). `delete_conversation` deletes a group or a channel
with all its messages and files, for a moderator; the page asks first. They are heard as `ConversationArchived`,
`ConversationUnarchived` and `ConversationDeleted`. When the last member leaves a group or a channel without a context,
nobody can bring anyone back into it, and nobody could read it any more: it goes whole at once, with its messages and
files, heard as `ConversationAbandoned`.

**Access and portability (Art. 15 and 20).** `export` gathers a member's own data: their places in conversations, those
they left included; the messages they wrote and didn't delete, with their files; the calls they made and got, without
who the other one was; where they were mentioned, with the mentioning message's text but not its author; their
reactions, bookmarks and status. Others' replies, reactions and the members of a conversation stay out, as the rights of
others ask (Art. 15(4)). `Export::into_zip` streams it as one ZIP archive, `export.json` and `files/{id}-{name}`,
holding one file in memory at a time. Each person exports only their own, with the right `Export`: on the page (`GET
/export`), through `chat_export`, or for someone who no longer signs in with `laravel chat:export --person {id} --to
{file}`. Every export is heard as `ChatExported`, the console's with `on_the_console`.

**Erasure (Art. 17).** When an account is deleted, the application ends its sessions and tokens, then dispatches
`ForgetMember::new(member)` or calls `forget_member`. The member is taken out of each conversation first, so a message
they still send meanwhile is refused or forgotten with the rest. Their messages become tombstones of a deleted account,
without author, text or files, and so do the lines of the calls they made, so the threads they were part of stay
readable; their mentions, reactions, pins, bookmarks, drafts, settings, status and presence are deleted, and so are
others' reactions, pins and bookmarks on their messages. Of each membership an empty place stays, marked as forgotten,
so that `sync_channel` never takes them in again, even while `ChatContext::members` still names them; leave deleted
accounts out there all the same, as a channel opened later would take them in. A conversation left without an owner goes
to the member who joined it first. A direct conversation, a group or a channel without a context in which nobody is left
goes whole, as nobody could read it any more, and is heard as `ConversationAbandoned`; the channel of a context stays,
as the application may bring members back into it. Where others mentioned them, the text stays as written, and the page
names them "Deleted account" (`Message::forgotten`); such a message can still be edited. It goes 500 messages at a time,
may run again, finishing what a failed run left, and is heard as `MessagesForgotten` by the members and as
`MemberForgotten` by the application. An announcement or webhook already queued may still carry a text of theirs.
Barring an account is not the same: its name stays, and so do its messages.

The events for the audit log: `ChatPruned`, `ChatExported`, `MemberForgotten` and `ConversationAbandoned`, which aren't
broadcast, and `ConversationArchived`, `ConversationUnarchived`, `ConversationDeleted` and `MessagesForgotten`, which
are.

## Rules every change keeps

- Each change is one function, which a page's handler, an MCP tool and a console command all call. It runs in one
  transaction that locks the conversation's row first, then reads, checks and writes; two changes of one conversation
  wait for each other, and a refusal comes before anything is written. On SQLite, which has no row locks, a write that
  changes nothing takes the database's lock first.
- A route reads the membership twice, and on purpose: once before the lock, so that rights are checked before the
  input is read, and once under it, because the member may have left in between. A query log shows the second read
  as a repeated query.
- Opening a direct conversation or the channel of a context, which may not be there yet, first locks the one row of
  `chat_locks`, then the conversation if it is there: openings take turns, and one finds what the one before it
  opened. A lock of a key that isn't there would lock a gap of the index on MySQL and MariaDB, where two openings of
  neighboring keys would then wait for each other.
- Who isn't a member gets `404`, so a conversation's existence stays hidden. A member who may not do something gets
  `Refused` (`403`): only an owner changes the members, only its author changes or deletes a message. Input that
  doesn't pass answers with a validation error (`422`) under its field. Both messages come in the current language:
  the package brings German in `lang/de.json`, and an application's own `lang/<locale>.json` wins, with the English
  text as the key, for another language or its own wording.
- Each change tells the application by an event once the transaction commits: `MessageSent`, `MessageEdited`,
  `MessageAppended`, `MessageDeleted`, `ReactionChanged`, `PinChanged`, `ReadUpTo` and `MembersChanged`. They are
  broadcast on the own channel `chat.members.person.{id}` of each member the change reads after its lock; `ReadUpTo`
  only on the reader's, and `MembersChanged` also on the channels of who left. A conversation has no channel of its
  own.

## Limitations

- One application database: the tables have no column for a tenant.
- Someone who may no longer `Use` the chat, or whose account is barred, keeps their own channel on a page still open
  until it reconnects: Reverb has no way yet to end a subscription from the server. They hear only
  what happens in conversations they are still a member of; remove them from those, too.
- A webhook asks whether its member is still a member, and whether the message is still there, just before it is
  sent, not under a lock: a member who leaves in that moment can still hear of it once.
- The MCP tools `chat_direct_open` and `chat_channel_open` ask the application (`ChatUser::may`,
  `ChatDirectory::reachable`, `ChatContext::may_open` and `ChatContext::members`) under the lock all openings share,
  so that MySQL and MariaDB see what the opening before left: openings take turns, and slow answers slow down every
  opening. Measured with 50 openings of different channels at the same time, each waited at most 0.9 to 1.5 s
  (PostgreSQL, MySQL, MariaDB); with 50 ms more in `may`, 3.3 to 4.1 s; with 1.1 s more, a call ends after 30 s with
  `503`. Over the routes the application is asked before the lock, and an opening waited at most 0.3 to 0.6 s. Keep
  these answers fast.
- Read receipts per person, thumbnails, calls that were taken and a status that appears offline come later.

## Developing

- `cargo test --all-features --locked` against the database `DATABASE_URL` names: PostgreSQL, MySQL, MariaDB or SQLite
  (`-- --test-threads=1`), each test on a copy of its own.
- The tests of changes at the same time, which print how much 20 senders in one channel hold each other up, and the
  measurements of a conversation of 10 000 messages and of a search among 20 000, with the plans the database
  chooses, empty their database: the suite leaves
  them out, and they run only when `CHAT_CONCURRENCY` names the same database as `DATABASE_URL`. CI runs them on a
  database of their own next to each database's tests; `scripts/concurrency.sh` runs them on databases of its own.
- `scripts/check-features.sh` lints the library and its tests with every combination of the features, as CI's job
  Features does.
- `scripts/rust-like-ci.sh` runs CI's Rust, Core alone, Features and database jobs in Docker, those tests included.

## License

MIT, see [LICENSE](LICENSE).
