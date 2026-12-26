import { usePage } from '@inertiajs/react';

import { ChatRefusal, toast } from './api';
import { isReachable } from './connection';
import { toasts } from './toasts';

type Translations = { [key: string]: string | Translations };

// The chat's own wording. An application overrides any of it under the same key in the translations it shares with
// every page, and adds a language the same way.
const en = {
    ...toasts.en,
    'chat.title': 'Chat',
    'chat.cancel': 'Cancel',
    'chat.back': 'Back to the conversations',
    'chat.loading': 'Loading…',
    'chat.someone': 'Someone',
    'chat.agent': 'AI',
    'chat.agent_hint': 'An AI agent with an account of its own',
    'chat.system': 'Chat',
    'chat.everyone': 'everyone',
    'chat.members_one': ':count member',
    'chat.members_other': ':count members',
    'chat.none_open': 'No conversation open',
    'chat.none_open_description': 'Choose a conversation on the left, or start a new one.',
    'chat.typing': ':names is typing…',
    'chat.kinds.direct': 'Direct conversation',
    'chat.kinds.group': 'Group',
    'chat.kinds.channel': 'Channel',
    'chat.list.label': 'Conversations',
    'chat.list.empty': 'No conversations yet',
    'chat.list.empty_description': 'Start one with “New conversation”.',
    'chat.list.no_messages': 'No messages yet',
    'chat.list.draft': 'Draft: :text',
    'chat.list.files_one': ':count file',
    'chat.list.files_other': ':count files',
    'chat.list.unread': 'Unread: :count',
    'chat.history.label': 'Messages',
    'chat.history.older': 'Load older messages',
    'chat.offline.banner':
        'Offline: you see what this browser kept. What you write is sent once the connection is back.',
    'chat.offline.not_kept': 'This conversation isn’t kept for reading offline.',
    'chat.offline.files': 'Files and voice messages need a connection.',
    'chat.offline.waiting': 'Waiting for the connection',
    'chat.offline.not_sent': 'Not sent: :reason',
    'chat.offline.queued': 'Not sent yet',
    'chat.offline.withdraw': 'Withdraw',
    'chat.offline.discard': 'Discard',
    'chat.offline.into_conversation': 'Send into the conversation',
    'chat.list.unsent_one': ':count message not sent yet',
    'chat.list.unsent_other': ':count messages not sent yet',
    'chat.history.empty': 'No messages yet',
    'chat.history.empty_description': 'Write the first message to :name.',
    'chat.composer.label': 'Message',
    'chat.composer.placeholder': 'Write a message…',
    'chat.composer.hint': 'Enter sends, Shift+Enter starts a new line.',
    'chat.composer.send': 'Send',
    'chat.composer.attach': 'Attach files',
    'chat.composer.files': 'Files to send',
    'chat.composer.remove_file': 'Remove :name',
    'chat.call.missed': 'Missed call',
    'chat.call.not_answered': 'Call not answered',
    'chat.message.from': 'Message from :name',
    'chat.message.actions': 'Actions for the message from :name',
    'chat.message.edited': 'edited',
    'chat.message.pinned': 'pinned',
    'chat.message.deleted': 'This message was deleted.',
    'chat.message.deleted_account': 'Deleted account',
    'chat.manage.label': 'Manage the conversation',
    'chat.manage.archive': 'Archive for everyone',
    'chat.manage.unarchive': 'Bring back for everyone',
    'chat.manage.delete': 'Delete for everyone',
    'chat.manage.delete_title': 'Delete the conversation for everyone?',
    'chat.manage.delete_description': 'All its messages and files are deleted for every member. This can’t be undone.',
    'chat.manage.archived': 'This conversation is archived. Nobody can write in it any more.',
    'chat.export': 'Export my data',
    'chat.message.edit': 'Edit',
    'chat.message.edit_label': 'Change the message',
    'chat.message.save': 'Save',
    'chat.message.delete': 'Delete',
    'chat.message.delete_title': 'Delete the message?',
    'chat.message.delete_description': 'Everyone in the conversation sees that it was deleted. This can’t be undone.',
    'chat.message.pin': 'Pin',
    'chat.message.unpin': 'Unpin',
    'chat.message.bookmark': 'Bookmark',
    'chat.message.unbookmark': 'Remove bookmark',
    'chat.reactions.label': 'Reactions',
    'chat.reactions.add': 'React with :emoji',
    'chat.reactions.toggle': ':emoji, :count',
    'chat.thread.title': 'Thread',
    'chat.thread.label': 'Messages of the thread',
    'chat.thread.reply': 'Reply in thread',
    'chat.thread.earlier': 'Load earlier replies',
    'chat.thread.replies_one': ':count reply',
    'chat.thread.replies_other': ':count replies',
    'chat.thread.composer': 'Reply',
    'chat.panels.pins': 'Pinned',
    'chat.panels.no_pins': 'No pinned messages.',
    'chat.panels.bookmarks': 'Bookmarks',
    'chat.panels.no_bookmarks': 'No bookmarks yet.',
    'chat.panels.open': 'Open the conversation',
    'chat.search.label': 'Search messages',
    'chat.search.placeholder': 'Search messages',
    'chat.search.submit': 'Search',
    'chat.search.title': 'Search',
    'chat.search.for': 'Messages with “:q”',
    'chat.search.nothing': 'No messages found.',
    'chat.start.open': 'New conversation',
    'chat.start.title': 'New conversation',
    'chat.start.description': 'Choose whom to write to.',
    'chat.start.description_group':
        'Choose whom to write to: one person for a direct conversation, several for a group.',
    'chat.start.search': 'Search people',
    'chat.start.found': 'People',
    'chat.start.group_title': 'Name of the group (optional)',
    'chat.start.direct': 'Write',
    'chat.start.group': 'Create the group',
    'chat.status.title': 'Your status',
    'chat.status.description': 'Who shares a conversation with you sees it.',
    'chat.status.availability': 'Availability',
    'chat.status.available': 'Available',
    'chat.status.busy': 'Busy',
    'chat.status.away': 'Away',
    'chat.status.do_not_disturb': 'Do not disturb',
    'chat.status.offline': 'Offline',
    'chat.status.note': 'Note',
    'chat.status.ends': 'Clear',
    'chat.status.end.never': 'Never',
    'chat.status.end.hour': 'In an hour',
    'chat.status.end.four_hours': 'In four hours',
    'chat.status.end.midnight': 'At midnight',
    'chat.status.save': 'Set the status',
    'chat.status.clear': 'Clear the status',
    'chat.voice.record': 'Record a voice message',
    'chat.voice.recording': 'Recording :time',
    'chat.voice.recorded': 'Recorded :time',
    'chat.voice.send': 'Send the recording',
    'chat.voice.message': 'Voice message',
    'chat.voice.play': 'Play',
    'chat.voice.pause': 'Pause',
    'chat.voice.played': 'Played',
    'chat.voice.unplayable': 'This browser can’t play the voice message.',
    'chat.voice.no_transcript': 'No transcript yet.',
    'chat.voice.no_microphone': 'The browser may not use the microphone.',
    'chat.errors.network': 'The chat can’t be reached. Check the connection and try again.',
    'chat.errors.forbidden': 'You may not do that.',
    'chat.errors.not_found': 'That is no longer there.',
    'chat.errors.too_many': 'Too many requests at once. Wait a moment.',
    'chat.errors.too_large': 'That is too large to send.',
    'chat.errors.unknown': 'Something went wrong. Try again.',
    'chat.errors.member_invalid': 'Choose a person or an agent.',
    'chat.errors.member_unreachable': 'Choose people and agents you may write to.',
    'chat.errors.body_empty': 'Write a message.',
    'chat.errors.body_too_long': 'A message has at most 8000 characters.',
    'chat.errors.body_control_character': 'A message can’t contain control characters.',
    'chat.errors.text_turned_around': 'Remove the character that turns this text around.',
    'chat.errors.link_scheme': 'Links start with http://, https:// or mailto:.',
    'chat.errors.too_many_mentions': 'Mention at most 50 members in one message.',
    'chat.errors.nested_too_deeply': 'Quotes, lists and formatting are nested too deeply.',
    'chat.errors.mentioned_not_a_member': 'Only members of the conversation can be mentioned.',
    'chat.errors.emoji_invalid': 'React with one emoji.',
    'chat.errors.too_many_reactions': 'React with at most 20 emoji to one message.',
    'chat.errors.title_invalid': 'Enter a title of at most 120 characters.',
    'chat.errors.status_note_invalid': 'Enter a note of at most 80 characters on one line.',
    'chat.errors.status_until_past': 'Choose a moment in the future.',
    'chat.errors.draft_too_long': 'A draft has at most 8000 characters and no control characters.',
    'chat.errors.direct_with_oneself': 'Choose someone else to write to.',
    'chat.errors.too_many_members': 'Add at most 500 members at a time.',
    'chat.errors.thread_root_invalid': 'Reply to a message of this conversation that isn’t a reply itself.',
    'chat.errors.too_many_pins': 'A conversation keeps at most 100 pinned messages. Unpin one first.',
    'chat.errors.too_many_bookmarks': 'Keep at most 1000 bookmarks. Remove one first.',
    'chat.errors.file_name_invalid': 'A file’s name has up to 255 characters, without control characters, / or \\.',
    'chat.errors.file_too_large': 'This file is too large to send.',
    'chat.errors.too_many_files': 'Send fewer files with one message.',
    'chat.errors.nothing_to_send': 'Write a message or attach a file.',
    'chat.errors.voice_needs_one_recording': 'A voice message is one recording.',
    'chat.errors.voice_has_no_text': 'A voice message has no text.',
    'chat.errors.voice_duration_invalid': 'Only a voice message has a length, of at most an hour.',
    'chat.errors.search_invalid': 'Search for a word, in at most 200 characters, without control characters.',
    'chat.errors.mention_everyone_not_allowed': 'You can’t mention everyone in a conversation.',
    'chat.errors.voice_not_allowed': 'You can’t send voice messages.',
    'chat.errors.only_the_author': 'Only its author can change or delete a message.',
    'chat.errors.context_kind_invalid': 'A context’s kind is up to 32 lowercase letters, digits and underscores.',
    'chat.errors.client_ref_invalid': 'A message’s key has up to 64 letters, digits and the characters - _ . :',
    'chat.errors.direct_members_fixed': 'A direct conversation keeps its two members.',
    'chat.errors.channel_needs_title': 'Give the channel a title.',
    'chat.errors.only_owners': 'Only an owner of the conversation can change its members.',
    'chat.errors.append_too_late': 'A message can be continued only in the first two minutes after it was sent.',
    'chat.errors.append_new_mention': 'Mention members when you send a message, not while you continue it.',
    'chat.errors.conversation_archived': 'This conversation is archived. Nobody can write in it any more.',
    'chat.errors.only_owners_archive': 'Only an owner of the conversation can archive it.',
    'chat.errors.channel_stays_archived': 'You can’t bring back the channel of a record you may no longer open.',
    'chat.errors.direct_stays': 'A direct conversation can only be archived for yourself.',
};

export type MessageKey = keyof typeof en;

const de: Record<MessageKey, string> = {
    ...toasts.de,
    'chat.title': 'Chat',
    'chat.cancel': 'Abbrechen',
    'chat.back': 'Zurück zu den Unterhaltungen',
    'chat.loading': 'Wird geladen …',
    'chat.someone': 'Jemand',
    'chat.agent': 'KI',
    'chat.agent_hint': 'Eine KI mit eigenem Konto',
    'chat.system': 'Chat',
    'chat.everyone': 'alle',
    'chat.members_one': ':count Mitglied',
    'chat.members_other': ':count Mitglieder',
    'chat.none_open': 'Keine Unterhaltung geöffnet',
    'chat.none_open_description': 'Wähl links eine Unterhaltung, oder beginn eine neue.',
    'chat.typing': ':names schreibt …',
    'chat.kinds.direct': 'Direktnachricht',
    'chat.kinds.group': 'Gruppe',
    'chat.kinds.channel': 'Kanal',
    'chat.list.label': 'Unterhaltungen',
    'chat.list.empty': 'Noch keine Unterhaltungen',
    'chat.list.empty_description': 'Beginn eine mit „Neue Unterhaltung“.',
    'chat.list.no_messages': 'Noch keine Nachrichten',
    'chat.list.draft': 'Entwurf: :text',
    'chat.list.files_one': ':count Datei',
    'chat.list.files_other': ':count Dateien',
    'chat.list.unread': 'Ungelesen: :count',
    'chat.history.label': 'Nachrichten',
    'chat.history.older': 'Ältere Nachrichten laden',
    'chat.offline.banner':
        'Offline: Du siehst, was dieser Browser behalten hat. Was du schreibst, geht raus, sobald die Verbindung zurück ist.',
    'chat.offline.not_kept': 'Diese Unterhaltung ist zum Lesen ohne Verbindung nicht gespeichert.',
    'chat.offline.files': 'Dateien und Sprachnachrichten brauchen eine Verbindung.',
    'chat.offline.waiting': 'Wartet auf Verbindung',
    'chat.offline.not_sent': 'Nicht gesendet: :reason',
    'chat.offline.queued': 'Noch nicht gesendet',
    'chat.offline.withdraw': 'Zurückziehen',
    'chat.offline.discard': 'Verwerfen',
    'chat.offline.into_conversation': 'In die Unterhaltung senden',
    'chat.list.unsent_one': ':count Nachricht noch nicht gesendet',
    'chat.list.unsent_other': ':count Nachrichten noch nicht gesendet',
    'chat.history.empty': 'Noch keine Nachrichten',
    'chat.history.empty_description': 'Schreib die erste Nachricht an :name.',
    'chat.composer.label': 'Nachricht',
    'chat.composer.placeholder': 'Nachricht schreiben …',
    'chat.composer.hint': 'Enter sendet, Umschalt+Enter beginnt eine neue Zeile.',
    'chat.composer.send': 'Senden',
    'chat.composer.attach': 'Dateien anhängen',
    'chat.composer.files': 'Zu sendende Dateien',
    'chat.composer.remove_file': ':name entfernen',
    'chat.call.missed': 'Verpasster Anruf',
    'chat.call.not_answered': 'Anruf nicht angenommen',
    'chat.message.from': 'Nachricht von :name',
    'chat.message.actions': 'Aktionen für die Nachricht von :name',
    'chat.message.edited': 'bearbeitet',
    'chat.message.pinned': 'angeheftet',
    'chat.message.deleted': 'Diese Nachricht wurde gelöscht.',
    'chat.message.deleted_account': 'Gelöschtes Konto',
    'chat.manage.label': 'Unterhaltung verwalten',
    'chat.manage.archive': 'Für alle archivieren',
    'chat.manage.unarchive': 'Für alle zurückholen',
    'chat.manage.delete': 'Für alle löschen',
    'chat.manage.delete_title': 'Unterhaltung für alle löschen?',
    'chat.manage.delete_description':
        'Alle ihre Nachrichten und Dateien werden für jedes Mitglied gelöscht. Das lässt sich nicht rückgängig machen.',
    'chat.manage.archived': 'Diese Unterhaltung ist archiviert. Niemand kann mehr darin schreiben.',
    'chat.export': 'Meine Daten exportieren',
    'chat.message.edit': 'Bearbeiten',
    'chat.message.edit_label': 'Nachricht ändern',
    'chat.message.save': 'Speichern',
    'chat.message.delete': 'Löschen',
    'chat.message.delete_title': 'Nachricht löschen?',
    'chat.message.delete_description':
        'Alle in der Unterhaltung sehen, dass sie gelöscht wurde. Das lässt sich nicht rückgängig machen.',
    'chat.message.pin': 'Anheften',
    'chat.message.unpin': 'Lösen',
    'chat.message.bookmark': 'Merken',
    'chat.message.unbookmark': 'Lesezeichen entfernen',
    'chat.reactions.label': 'Reaktionen',
    'chat.reactions.add': 'Mit :emoji reagieren',
    'chat.reactions.toggle': ':emoji, :count',
    'chat.thread.title': 'Thread',
    'chat.thread.label': 'Nachrichten des Threads',
    'chat.thread.reply': 'Im Thread antworten',
    'chat.thread.earlier': 'Frühere Antworten laden',
    'chat.thread.replies_one': ':count Antwort',
    'chat.thread.replies_other': ':count Antworten',
    'chat.thread.composer': 'Antwort',
    'chat.panels.pins': 'Angeheftet',
    'chat.panels.no_pins': 'Keine angehefteten Nachrichten.',
    'chat.panels.bookmarks': 'Gemerkt',
    'chat.panels.no_bookmarks': 'Noch nichts gemerkt.',
    'chat.panels.open': 'Unterhaltung öffnen',
    'chat.search.label': 'Nachrichten durchsuchen',
    'chat.search.placeholder': 'Nachrichten durchsuchen',
    'chat.search.submit': 'Suchen',
    'chat.search.title': 'Suche',
    'chat.search.for': 'Nachrichten mit „:q“',
    'chat.search.nothing': 'Keine Nachrichten gefunden.',
    'chat.start.open': 'Neue Unterhaltung',
    'chat.start.title': 'Neue Unterhaltung',
    'chat.start.description': 'Wähl, an wen du schreibst.',
    'chat.start.description_group':
        'Wähl, an wen du schreibst: eine Person für eine Direktnachricht, mehrere für eine Gruppe.',
    'chat.start.search': 'Personen suchen',
    'chat.start.found': 'Personen',
    'chat.start.group_title': 'Name der Gruppe (freiwillig)',
    'chat.start.direct': 'Schreiben',
    'chat.start.group': 'Gruppe anlegen',
    'chat.status.title': 'Dein Status',
    'chat.status.description': 'Wer mit dir eine Unterhaltung teilt, sieht ihn.',
    'chat.status.availability': 'Erreichbarkeit',
    'chat.status.available': 'Erreichbar',
    'chat.status.busy': 'Beschäftigt',
    'chat.status.away': 'Abwesend',
    'chat.status.do_not_disturb': 'Nicht stören',
    'chat.status.offline': 'Offline',
    'chat.status.note': 'Notiz',
    'chat.status.ends': 'Zurücksetzen',
    'chat.status.end.never': 'Nie',
    'chat.status.end.hour': 'Nach einer Stunde',
    'chat.status.end.four_hours': 'Nach vier Stunden',
    'chat.status.end.midnight': 'Um Mitternacht',
    'chat.status.save': 'Status setzen',
    'chat.status.clear': 'Status zurücksetzen',
    'chat.voice.record': 'Sprachnachricht aufnehmen',
    'chat.voice.recording': 'Aufnahme :time',
    'chat.voice.recorded': 'Aufgenommen :time',
    'chat.voice.send': 'Aufnahme senden',
    'chat.voice.message': 'Sprachnachricht',
    'chat.voice.play': 'Abspielen',
    'chat.voice.pause': 'Anhalten',
    'chat.voice.played': 'Abgespielt',
    'chat.voice.unplayable': 'Dieser Browser kann die Sprachnachricht nicht abspielen.',
    'chat.voice.no_transcript': 'Noch keine Abschrift.',
    'chat.voice.no_microphone': 'Der Browser darf das Mikrofon nicht verwenden.',
    'chat.errors.network': 'Der Chat ist nicht erreichbar. Prüf die Verbindung und versuch es noch einmal.',
    'chat.errors.forbidden': 'Das darfst du nicht.',
    'chat.errors.not_found': 'Das gibt es nicht mehr.',
    'chat.errors.too_many': 'Zu viele Anfragen auf einmal. Warte einen Moment.',
    'chat.errors.too_large': 'Das ist zu groß zum Senden.',
    'chat.errors.unknown': 'Etwas ist schiefgegangen. Versuch es noch einmal.',
    'chat.errors.member_invalid': 'Wähl eine Person oder einen Agenten.',
    'chat.errors.member_unreachable': 'Wähl Personen und Agenten, an die du schreiben darfst.',
    'chat.errors.body_empty': 'Schreib eine Nachricht.',
    'chat.errors.body_too_long': 'Eine Nachricht hat höchstens 8000 Zeichen.',
    'chat.errors.body_control_character': 'Eine Nachricht darf keine Steuerzeichen enthalten.',
    'chat.errors.text_turned_around': 'Entfern das Zeichen, das diesen Text umdreht.',
    'chat.errors.link_scheme': 'Links beginnen mit http://, https:// oder mailto:.',
    'chat.errors.too_many_mentions': 'Erwähn höchstens 50 Mitglieder in einer Nachricht.',
    'chat.errors.nested_too_deeply': 'Zitate, Listen und Formatierungen sind zu tief verschachtelt.',
    'chat.errors.mentioned_not_a_member': 'Nur Mitglieder der Unterhaltung können erwähnt werden.',
    'chat.errors.emoji_invalid': 'Reagier mit einem Emoji.',
    'chat.errors.too_many_reactions': 'Reagier mit höchstens 20 Emoji auf eine Nachricht.',
    'chat.errors.title_invalid': 'Gib einen Titel mit höchstens 120 Zeichen ein.',
    'chat.errors.status_note_invalid': 'Gib eine Notiz mit höchstens 80 Zeichen in einer Zeile ein.',
    'chat.errors.status_until_past': 'Wähl einen Zeitpunkt in der Zukunft.',
    'chat.errors.draft_too_long': 'Ein Entwurf hat höchstens 8000 Zeichen und keine Steuerzeichen.',
    'chat.errors.direct_with_oneself': 'Wähl jemand anderen, an den du schreibst.',
    'chat.errors.too_many_members': 'Füg höchstens 500 Mitglieder auf einmal hinzu.',
    'chat.errors.thread_root_invalid':
        'Antworte auf eine Nachricht dieser Unterhaltung, die nicht selbst eine Antwort ist.',
    'chat.errors.too_many_pins': 'Eine Unterhaltung hält höchstens 100 angeheftete Nachrichten. Löse zuerst eine.',
    'chat.errors.too_many_bookmarks': 'Merk dir höchstens 1000 Nachrichten. Entfern zuerst eine.',
    'chat.errors.file_name_invalid': 'Ein Dateiname hat bis zu 255 Zeichen, ohne Steuerzeichen, / oder \\.',
    'chat.errors.file_too_large': 'Diese Datei ist zu groß zum Senden.',
    'chat.errors.too_many_files': 'Sende weniger Dateien mit einer Nachricht.',
    'chat.errors.nothing_to_send': 'Schreib eine Nachricht oder häng eine Datei an.',
    'chat.errors.voice_needs_one_recording': 'Eine Sprachnachricht ist eine Aufnahme.',
    'chat.errors.voice_has_no_text': 'Eine Sprachnachricht hat keinen Text.',
    'chat.errors.voice_duration_invalid': 'Nur eine Sprachnachricht hat eine Länge, von höchstens einer Stunde.',
    'chat.errors.search_invalid': 'Such nach einem Wort, mit höchstens 200 Zeichen und ohne Steuerzeichen.',
    'chat.errors.mention_everyone_not_allowed': 'Du darfst nicht alle in einer Unterhaltung erwähnen.',
    'chat.errors.voice_not_allowed': 'Du darfst keine Sprachnachrichten senden.',
    'chat.errors.only_the_author': 'Nur wer sie geschrieben hat, kann eine Nachricht ändern oder löschen.',
    'chat.errors.context_kind_invalid':
        'Die Art eines Kontexts hat bis zu 32 Kleinbuchstaben, Ziffern und Unterstriche.',
    'chat.errors.client_ref_invalid': 'Der Schlüssel einer Nachricht hat bis zu 64 Buchstaben, Ziffern und - _ . :',
    'chat.errors.direct_members_fixed': 'Eine Direktnachricht behält ihre zwei Mitglieder.',
    'chat.errors.channel_needs_title': 'Gib dem Kanal einen Titel.',
    'chat.errors.only_owners': 'Nur wem die Unterhaltung gehört, kann ihre Mitglieder ändern.',
    'chat.errors.append_too_late':
        'Eine Nachricht lässt sich nur in den ersten zwei Minuten nach dem Senden fortsetzen.',
    'chat.errors.append_new_mention': 'Erwähn Mitglieder beim Senden einer Nachricht, nicht beim Fortsetzen.',
    'chat.errors.conversation_archived': 'Diese Unterhaltung ist archiviert. Niemand kann mehr darin schreiben.',
    'chat.errors.only_owners_archive': 'Nur wem die Unterhaltung gehört, kann sie archivieren.',
    'chat.errors.channel_stays_archived':
        'Den Kanal eines Eintrags, den du nicht mehr öffnen darfst, kannst du nicht zurückholen.',
    'chat.errors.direct_stays': 'Eine Direktnachricht lässt sich nur für dich selbst archivieren.',
};

export const messages: Record<string, Record<MessageKey, string>> = { en, de };

function shared(translations: Translations | undefined, key: string): string | undefined {
    // laravel-rust-localization 0.9 shares every text by its whole key, earlier versions by groups.
    const whole = translations?.[key];
    if (typeof whole === 'string') {
        return whole;
    }
    let found: string | Translations | undefined = translations;

    for (const segment of key.split('.')) {
        found = typeof found === 'object' ? found[segment] : undefined;
    }

    return typeof found === 'string' ? found : undefined;
}

export type Translate = (key: MessageKey, replace?: Record<string, string | number>) => string;

export function useTranslation() {
    const { locale, translations } = usePage<{ locale?: string; translations?: Translations }>().props;
    // Laravel names locales with an underscore ("pt_BR"), BCP 47 with a hyphen ("pt-BR"): the language comes first in both.
    const language = locale?.split(/[-_]/)[0] || 'en';
    const t: Translate = (key, replace = {}) =>
        (shared(translations, key) ?? (Object.hasOwn(messages, language) ? messages[language] : en)[key]).replace(
            /:(\w+)/g,
            (placeholder, name: string) => (Object.hasOwn(replace, name) ? String(replace[name]) : placeholder),
        );

    return {
        locale: language,
        t,
        /** The text for `count` of something: `key_one` for one, `key_other` for any other number. */
        tc: (key: string, count: number) => t(`${key}_${count === 1 ? 'one' : 'other'}` as MessageKey, { count }),
    };
}

// The server answers in the request's language. An English sentence of its messages the page shows in the reader's
// language; one it doesn't know, such as one the server translated already, it shows as it came.
const byServerText: Record<string, MessageKey> = Object.fromEntries(
    Object.entries(en)
        .filter(([key]) => key.startsWith('chat.errors.'))
        .map(([key, text]) => [text.replaceAll('’', "'"), key as MessageKey]),
);

/** What the framework answers a refusal with when nobody gave a reason, in English whatever the reader's language. */
const WITHOUT_A_REASON = new Set(['', 'Forbidden', 'This action is unauthorized.', 'Invalid signature.']);

/** What went wrong, in the reader's language: the first field's error, or why the request was refused. */
export function errorText(t: Translate, reason: ChatRefusal | string): string {
    if (typeof reason === 'string') {
        const key = byServerText[reason];
        return key ? t(key) : reason;
    }
    const first = Object.values(reason.errors)[0]?.[0];
    if (first) {
        return errorText(t, first);
    }
    if (reason.message && byServerText[reason.message]) {
        return t(byServerText[reason.message]);
    }
    switch (reason.status) {
        case 0:
            return t('chat.errors.network');
        case 403:
            return WITHOUT_A_REASON.has(reason.message) ? t('chat.errors.forbidden') : reason.message;
        case 404:
            return t('chat.errors.not_found');
        case 413:
            return t('chat.errors.too_large');
        case 429:
            return t('chat.errors.too_many');
        default:
            return t('chat.errors.unknown');
    }
}

/**
 * Says in a toast why a request of the page failed, as every failure of the chat's is told; one that got no answer
 * the page says once, as it shows that it is offline.
 */
export function useRefusalToast() {
    const { t } = useTranslation();
    return (error: unknown) => {
        const refusal = error instanceof ChatRefusal ? error : new ChatRefusal(0, {}, '');
        if (refusal.status === 0 && !isReachable()) {
            return;
        }
        toast('error', 'chat.toasts.refused', { reason: errorText(t, refusal) });
    };
}
