//! The messages of the package's own errors, as English sentences.

laravel_rust_support::messages! {
    prefix = "chat_";

    /// The error for text that isn't a member, `p:12` or `a:3`.
    MEMBER_INVALID = "Choose a person or an agent.";
    /// The error under `member` or `members` for someone the person may not bring into a conversation, as the
    /// application's [`ChatDirectory::reachable`](crate::ChatDirectory::reachable) answers.
    MEMBER_UNREACHABLE = "Choose people and agents you may write to.";
    /// The error under `body` for a message that shows nothing: only whitespace or invisible characters.
    BODY_EMPTY = "Write a message.";
    /// The error under `body` for a message longer than [`MAX_BODY_CHARS`](crate::MAX_BODY_CHARS).
    BODY_TOO_LONG = "A message has at most 8000 characters.";
    /// The error under `body` for a message with a control character.
    BODY_CONTROL_CHARACTER = "A message can't contain control characters.";
    /// The error under `body` or `title` for a text with a bidi embedding, override or isolate, which turns the text
    /// after it around: `invoice\u{202E}fdp.exe` would show as `invoiceexe.pdf`.
    TEXT_TURNED_AROUND = "Remove the character that turns this text around.";
    /// The error under `body` for a link that isn't a web or a mail address.
    LINK_SCHEME = "Links start with http://, https:// or mailto:.";
    /// The error under `body` for a message that mentions more than [`MAX_MENTIONS`](crate::MAX_MENTIONS) members.
    TOO_MANY_MENTIONS = "Mention at most 50 members in one message.";
    /// The error under `body` for quotes, lists or emphasis nested deeper than [`MAX_NESTING`](crate::MAX_NESTING).
    NESTED_TOO_DEEPLY = "Quotes, lists and formatting are nested too deeply.";
    /// The error under `body` for a mention of someone who isn't a member of the conversation.
    MENTIONED_NOT_A_MEMBER = "Only members of the conversation can be mentioned.";
    /// The error under `emoji` for a reaction that isn't one emoji.
    EMOJI_INVALID = "React with one emoji.";
    /// The error under `emoji` for a member's reaction beyond [`MAX_REACTIONS`](crate::MAX_REACTIONS) on one message.
    TOO_MANY_REACTIONS = "React with at most 20 emoji to one message.";
    /// The error under `title` for a title that shows nothing, is too long or has control characters.
    TITLE_INVALID = "Enter a title of at most 120 characters.";
    /// The error under `note` for a status note that shows nothing, is longer than
    /// [`MAX_STATUS_NOTE_CHARS`](crate::MAX_STATUS_NOTE_CHARS) or has a control character.
    STATUS_NOTE_INVALID = "Enter a note of at most 80 characters on one line.";
    /// The error under `until` for a status that would end before it starts.
    STATUS_UNTIL_PAST = "Choose a moment in the future.";
    /// The error under `draft` for a draft longer than [`MAX_BODY_CHARS`](crate::MAX_BODY_CHARS), or with a control
    /// character.
    DRAFT_TOO_LONG = "A draft has at most 8000 characters and no control characters.";
    /// The error for the kind of a context that isn't a short name.
    CONTEXT_KIND_INVALID = "A context's kind is up to 32 lowercase letters, digits and underscores.";
    /// The error under `client_ref` for a key that isn't up to 64 letters, digits and `-`, `_`, `.` or `:`.
    CLIENT_REF_INVALID = "A message's key has up to 64 letters, digits and the characters - _ . :";
    /// The error under `member` for a direct conversation with oneself.
    DIRECT_WITH_ONESELF = "Choose someone else to write to.";
    /// The error under `members` for a change of the members of a direct conversation.
    DIRECT_MEMBERS_FIXED = "A direct conversation keeps its two members.";
    /// The error under `members` for more than [`MAX_MEMBERS_AT_ONCE`](crate::MAX_MEMBERS_AT_ONCE) members added at
    /// once.
    TOO_MANY_MEMBERS = "Add at most 500 members at a time.";
    /// The error under `thread_root` for a reply to a message that isn't in the conversation, is a reply itself or
    /// was deleted.
    THREAD_ROOT_INVALID = "Reply to a message of this conversation that isn't a reply itself.";
    /// The error under `message` for a pin beyond [`MAX_PINS`](crate::MAX_PINS) in one conversation.
    TOO_MANY_PINS = "A conversation keeps at most 100 pinned messages. Unpin one first.";
    /// The error under `message` for a bookmark beyond [`MAX_BOOKMARKS`](crate::MAX_BOOKMARKS) of one member.
    TOO_MANY_BOOKMARKS = "Keep at most 1000 bookmarks. Remove one first.";
    /// The error for a file's name that shows nothing, is longer than 255 characters, or has a control character, `/`
    /// or `\`.
    FILE_NAME_INVALID = "A file's name has up to 255 characters, without control characters, / or \\.";
    /// The error under `files` for a file larger than [`Uploads::max_file_bytes`](crate::Uploads).
    FILE_TOO_LARGE = "This file is too large to send.";
    /// The error under `files` for more files at once than [`Uploads::max_files`](crate::Uploads).
    TOO_MANY_FILES = "Send fewer files with one message.";
    /// The error under `files` for a message without text that has no files either.
    NOTHING_TO_SEND = "Write a message or attach a file.";
    /// The error under `files` for a voice message that isn't one sound file.
    VOICE_NEEDS_ONE_RECORDING = "A voice message is one recording.";
    /// The error under `body` for a voice message with text.
    VOICE_HAS_NO_TEXT = "A voice message has no text.";
    /// The error under `duration_ms` for a length of a message that isn't a voice message, or of one that lasts no
    /// time or longer than an hour.
    VOICE_DURATION_INVALID = "Only a voice message has a length, of at most an hour.";
    /// The error under `title` for a channel without a context and without a title.
    CHANNEL_NEEDS_TITLE = "Give the channel a title.";
    /// The error under `q` for a search without a word, longer than [`MAX_SEARCH_CHARS`](crate::MAX_SEARCH_CHARS)
    /// characters, or with a control character or text that turns around.
    SEARCH_INVALID = "Search for a word, in at most 200 characters, without control characters.";
    /// The refusal of a change of the members by someone who isn't an owner of the conversation.
    ONLY_OWNERS = "Only an owner of the conversation can change its members.";
    /// The refusal of a change in a conversation that was archived for everyone.
    CONVERSATION_ARCHIVED = "This conversation is archived. Nobody can write in it any more.";
    /// The refusal of archiving a conversation by someone who neither owns it nor may moderate.
    ONLY_OWNERS_ARCHIVE = "Only an owner of the conversation can archive it.";
    /// The refusal of archiving or deleting a direct conversation for both of its members.
    DIRECT_STAYS = "A direct conversation can only be archived for yourself.";
    /// The refusal of bringing back the channel of a context by an owner or a moderator who may no longer open it, as
    /// when the context was deleted.
    CHANNEL_STAYS_ARCHIVED = "You can't bring back the channel of a record you may no longer open.";
    /// The refusal of `<@all>` by someone the application doesn't let mention everyone.
    MENTION_EVERYONE_NOT_ALLOWED = "You can't mention everyone in a conversation.";
    /// The refusal of a voice message by someone the application doesn't let send one.
    VOICE_NOT_ALLOWED = "You can't send voice messages.";
    /// The refusal of a change or deletion of a message by someone other than its author.
    ONLY_THE_AUTHOR = "Only its author can change or delete a message.";
    /// The error under `message` for text added to a message more than
    /// [`APPEND_WINDOW_SECONDS`](crate::APPEND_WINDOW_SECONDS) after it was sent.
    APPEND_TOO_LATE = "A message can be continued only in the first two minutes after it was sent.";
    /// The error under `text` for text added to a message that mentions someone the message didn't mention yet.
    APPEND_NEW_MENTION = "Mention members when you send a message, not while you continue it.";
    /// The description of the MCP tool `chat_conversations_list`.
    TOOL_CONVERSATIONS_LIST = "Lists your conversations, the most recently active first, or those you put in your archive. For the next page, pass the last one's key and last activity.";
    /// The description of the MCP tool `chat_conversation_get`.
    TOOL_CONVERSATION_GET = "Shows a conversation you are a member of: its members with their names, its context, and your settings and unread counts.";
    /// The description of the MCP tool `chat_messages_list`.
    TOOL_MESSAGES_LIST = "Lists a page of a conversation's messages, oldest first: the newest, or those before or after a message.";
    /// The description of the MCP tool `chat_thread_get`.
    TOOL_THREAD_GET = "Shows a message and a page of the replies in its thread.";
    /// The description of the MCP tool `chat_pins_list`.
    TOOL_PINS_LIST = "Lists the pinned messages of a conversation.";
    /// The description of the MCP tool `chat_bookmarks_list`.
    TOOL_BOOKMARKS_LIST = "Lists your bookmarked messages, the newest first.";
    /// The description of the MCP tool `chat_search`.
    TOOL_SEARCH = "Finds messages with words in the conversations you are a member of, the newest first, optionally in one conversation, by one member, in a time span or with files only.";
    /// The description of the MCP tool `chat_unread`.
    TOOL_UNREAD = "Counts the messages and mentions you haven't read.";
    /// The description of the MCP tool `chat_people`.
    TOOL_PEOPLE = "Finds up to twenty people and agents by name whom you may write to, with the key to mention or add them, such as p:12.";
    /// The description of the MCP tool `chat_attachment_get`.
    TOOL_ATTACHMENT_GET = "Shows a file of a message and an address that downloads it in the next five minutes.";
    /// The description of the MCP tool `chat_attachment_upload_url`.
    TOOL_ATTACHMENT_UPLOAD_URL = "Gives an address that sends one message with files to a conversation in the next five minutes: post a form with files[] and, if you like, body, voice and thread_root to it. Posting again answers with the message it sent.";
    /// The description of the MCP tool `chat_direct_open`.
    TOOL_DIRECT_OPEN = "Opens your direct conversation with a person or an agent, such as p:12, or finds the one you have.";
    /// The description of the MCP tool `chat_group_create`.
    TOOL_GROUP_CREATE = "Creates a group you own, with a title and members if you like.";
    /// The description of the MCP tool `chat_channel_open`.
    TOOL_CHANNEL_OPEN = "Opens a channel you own with a title, or the channel of a context such as a project, which you join when it is there already.";
    /// The description of the MCP tool `chat_channel_join`.
    TOOL_CHANNEL_JOIN = "Joins the channel of a context you take part in.";
    /// The description of the MCP tool `chat_members_add`.
    TOOL_MEMBERS_ADD = "Adds people and agents to a group or a channel you own, such as p:12 and a:3.";
    /// The description of the MCP tool `chat_member_remove`.
    TOOL_MEMBER_REMOVE = "Takes a member out of a conversation: yourself to leave it, someone else as its owner or as a moderator.";
    /// The description of the MCP tool `chat_preferences_set`.
    TOOL_PREFERENCES_SET = "Changes your settings for a conversation: what you are notified of, until when it is muted, and whether it is pinned or archived. What you leave out stays.";
    /// The description of the MCP tool `chat_draft_save`.
    TOOL_DRAFT_SAVE = "Keeps what you started writing in a conversation, or throws it away when empty.";
    /// The description of the MCP tool `chat_read_mark`.
    TOOL_READ_MARK = "Marks a conversation read up to a message.";
    /// The description of the MCP tool `chat_typing`.
    TOOL_TYPING = "Tells the other members of a conversation that you are writing.";
    /// The description of the MCP tool `chat_message_send`.
    TOOL_MESSAGE_SEND = "Sends a message as CommonMark, which mentions members as <@p:12> or <@a:3>, in a conversation or as a reply in a thread. A client_ref of your own makes sending it again find it.";
    /// The description of the MCP tool `chat_message_append`.
    TOOL_MESSAGE_APPEND = "Adds text to the end of your message while you are still writing it, in the first two minutes after you sent it. Start the text with the space or line breaks that separate it.";
    /// The description of the MCP tool `chat_message_edit`.
    TOOL_MESSAGE_EDIT = "Changes the text of your message; it shows as edited.";
    /// The description of the MCP tool `chat_message_delete`.
    TOOL_MESSAGE_DELETE = "Deletes your message, or another member's as a moderator; a tombstone keeps its place.";
    /// The description of the MCP tool `chat_react`.
    TOOL_REACT = "Reacts to a message with one emoji.";
    /// The description of the MCP tool `chat_unreact`.
    TOOL_UNREACT = "Takes your reaction to a message back.";
    /// The description of the MCP tool `chat_pin`.
    TOOL_PIN = "Pins a message in its conversation.";
    /// The description of the MCP tool `chat_unpin`.
    TOOL_UNPIN = "Unpins a message.";
    /// The description of the MCP tool `chat_bookmark`.
    TOOL_BOOKMARK = "Keeps a message among your bookmarks.";
    /// The description of the MCP tool `chat_unbookmark`.
    TOOL_UNBOOKMARK = "Takes a message out of your bookmarks.";
    /// The description of the MCP tool `chat_status_set`.
    TOOL_STATUS_SET = "Sets your status: available, busy, away or do_not_disturb, with a short note and when it ends. Only who shares a conversation with you sees it.";
    /// The description of the MCP tool `chat_status_clear`.
    TOOL_STATUS_CLEAR = "Takes your status away.";
    /// The description of the MCP tool `chat_conversation_archive`.
    TOOL_CONVERSATION_ARCHIVE = "Archives a group or a channel for all its members, as its owner or as a moderator: nobody writes in it any more, and it is deleted once its retention ran out.";
    /// The description of the MCP tool `chat_conversation_unarchive`.
    TOOL_CONVERSATION_UNARCHIVE = "Brings a group or a channel back from the archive of all its members, as its owner or as a moderator.";
    /// The description of the MCP tool `chat_conversation_delete`.
    TOOL_CONVERSATION_DELETE = "Deletes a group or a channel for all its members, with all its messages and files, as a moderator. This can't be undone.";
    /// The description of the MCP tool `chat_export`.
    TOOL_EXPORT = "Exports your own data: your messages and files, where you were mentioned, your reactions, bookmarks, conversations and status, as JSON, with an address that downloads all of it with your files as one ZIP archive in the next five minutes.";
}
