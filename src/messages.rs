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
    /// The error under `title` for a channel without a context and without a title.
    CHANNEL_NEEDS_TITLE = "Give the channel a title.";
    /// The error under `q` for a search without a word, longer than [`MAX_SEARCH_CHARS`](crate::MAX_SEARCH_CHARS)
    /// characters, or with a control character or text that turns around.
    SEARCH_INVALID = "Search for a word, in at most 200 characters, without control characters.";
    /// The refusal of a change of the members by someone who isn't an owner of the conversation.
    ONLY_OWNERS = "Only an owner of the conversation can change its members.";
    /// The refusal of `<@all>` by someone the application doesn't let mention everyone.
    MENTION_EVERYONE_NOT_ALLOWED = "You can't mention everyone in a conversation.";
    /// The refusal of a voice message by someone the application doesn't let send one.
    VOICE_NOT_ALLOWED = "You can't send voice messages.";
    /// The refusal of a change or deletion of a message by someone other than its author.
    ONLY_THE_AUTHOR = "Only its author can change or delete a message.";
}
