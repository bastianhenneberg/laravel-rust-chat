//! An application translates the package's errors by the names in `MESSAGES`: each error's message is there, under
//! the package's prefix.

use laravel_rust_chat::{
    APPEND_NEW_MENTION, APPEND_TOO_LATE, CHANNEL_NEEDS_TITLE, CHANNEL_STAYS_ARCHIVED, CONVERSATION_ARCHIVED,
    DIRECT_MEMBERS_FIXED, DIRECT_STAYS, DIRECT_WITH_ONESELF, Draft, FILE_TOO_LARGE, MEMBER_UNREACHABLE,
    MENTION_EVERYONE_NOT_ALLOWED, MENTIONED_NOT_A_MEMBER, MESSAGES, NOTHING_TO_SEND, ONLY_OWNERS, ONLY_OWNERS_ARCHIVE,
    ONLY_THE_AUTHOR, ParseError, SEARCH_INVALID, STATUS_UNTIL_PAST, THREAD_ROOT_INVALID, TOO_MANY_BOOKMARKS,
    TOO_MANY_FILES, TOO_MANY_MEMBERS, TOO_MANY_PINS, TOO_MANY_REACTIONS, VOICE_DURATION_INVALID, VOICE_HAS_NO_TEXT,
    VOICE_NEEDS_ONE_RECORDING, VOICE_NOT_ALLOWED,
};

#[test]
fn every_error_of_a_value_has_its_message_in_the_list() {
    for (error, name) in [
        (ParseError::Member, "chat_member_invalid"),
        (ParseError::BodyEmpty, "chat_body_empty"),
        (ParseError::BodyTooLong, "chat_body_too_long"),
        (ParseError::BodyControlCharacter, "chat_body_control_character"),
        (ParseError::TurnedAround, "chat_text_turned_around"),
        (ParseError::LinkScheme, "chat_link_scheme"),
        (ParseError::TooManyMentions, "chat_too_many_mentions"),
        (ParseError::NestedTooDeeply, "chat_nested_too_deeply"),
        (ParseError::Emoji, "chat_emoji_invalid"),
        (ParseError::Title, "chat_title_invalid"),
        (ParseError::Draft, "chat_draft_too_long"),
        (ParseError::ContextKind, "chat_context_kind_invalid"),
        (ParseError::ClientRef, "chat_client_ref_invalid"),
        (ParseError::FileName, "chat_file_name_invalid"),
        (ParseError::StatusNote, "chat_status_note_invalid"),
    ] {
        assert!(MESSAGES.contains(&(name, error.message())), "{error:?}");
        assert_eq!(error.to_string(), error.message());
    }
    assert_eq!(MESSAGES.len(), 80);
}

#[test]
fn the_checks_of_a_change_have_their_messages_in_the_list() {
    for (message, name) in [
        (MENTIONED_NOT_A_MEMBER, "chat_mentioned_not_a_member"),
        (TOO_MANY_REACTIONS, "chat_too_many_reactions"),
        (DIRECT_WITH_ONESELF, "chat_direct_with_oneself"),
        (DIRECT_MEMBERS_FIXED, "chat_direct_members_fixed"),
        (TOO_MANY_MEMBERS, "chat_too_many_members"),
        (THREAD_ROOT_INVALID, "chat_thread_root_invalid"),
        (TOO_MANY_PINS, "chat_too_many_pins"),
        (TOO_MANY_BOOKMARKS, "chat_too_many_bookmarks"),
        (ONLY_OWNERS, "chat_only_owners"),
        (ONLY_THE_AUTHOR, "chat_only_the_author"),
        (FILE_TOO_LARGE, "chat_file_too_large"),
        (TOO_MANY_FILES, "chat_too_many_files"),
        (NOTHING_TO_SEND, "chat_nothing_to_send"),
        (VOICE_NEEDS_ONE_RECORDING, "chat_voice_needs_one_recording"),
        (CHANNEL_NEEDS_TITLE, "chat_channel_needs_title"),
        (CHANNEL_STAYS_ARCHIVED, "chat_channel_stays_archived"),
        (SEARCH_INVALID, "chat_search_invalid"),
        (MENTION_EVERYONE_NOT_ALLOWED, "chat_mention_everyone_not_allowed"),
        (VOICE_NOT_ALLOWED, "chat_voice_not_allowed"),
        (VOICE_HAS_NO_TEXT, "chat_voice_has_no_text"),
        (VOICE_DURATION_INVALID, "chat_voice_duration_invalid"),
        (MEMBER_UNREACHABLE, "chat_member_unreachable"),
        (APPEND_TOO_LATE, "chat_append_too_late"),
        (APPEND_NEW_MENTION, "chat_append_new_mention"),
        (STATUS_UNTIL_PAST, "chat_status_until_past"),
        (CONVERSATION_ARCHIVED, "chat_conversation_archived"),
        (ONLY_OWNERS_ARCHIVE, "chat_only_owners_archive"),
        (DIRECT_STAYS, "chat_direct_stays"),
    ] {
        assert!(MESSAGES.contains(&(name, message)), "{name}");
    }
}

/// A text is found by its message as well as by its name, such as the description of an MCP tool.
#[test]
fn every_message_is_one_of_its_own() {
    for (index, (name, message)) in MESSAGES.iter().enumerate() {
        assert!(
            MESSAGES[index + 1..]
                .iter()
                .all(|(other, text)| other != name && text != message),
            "{name}"
        );
    }
}

#[test]
fn a_draft_is_kept_out_of_logs() {
    let draft = Draft::parse("My password is hunter2").unwrap();

    assert_eq!(format!("{draft:?}"), "Draft(\"M…\")");
}
