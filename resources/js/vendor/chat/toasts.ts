// The wording of the toasts the chat shows after a change. The application shows them with every page, so it loads
// these few texts with every page; the rest of the wording comes with the chat's page.
const en = {
    'chat.toasts.created': 'Conversation started.',
    'chat.toasts.edited': 'Message changed.',
    'chat.toasts.deleted': 'Message deleted.',
    'chat.toasts.pinned': 'Message pinned.',
    'chat.toasts.unpinned': 'Message unpinned.',
    'chat.toasts.bookmarked': 'Message bookmarked.',
    'chat.toasts.unbookmarked': 'Bookmark removed.',
    'chat.toasts.status_set': 'Status set.',
    'chat.toasts.status_cleared': 'Status cleared.',
    'chat.toasts.archived': 'Conversation archived for everyone.',
    'chat.toasts.unarchived': 'Conversation brought back for everyone.',
    'chat.toasts.conversation_deleted': 'Conversation deleted for everyone.',
    'chat.toasts.export_started': 'Your export is being downloaded.',
    'chat.toasts.queued': 'Saved. It is sent once the connection is back.',
    'chat.toasts.queued_sent': 'What you wrote offline is sent.',
    'chat.toasts.withdrawn': 'Message withdrawn.',
    'chat.toasts.signed_out': 'This tab is signed out: sign in again to write.',
    'chat.toasts.into_conversation': 'Moved into the conversation.',
    'chat.toasts.refused': ':reason',
};

export type ToastKey = keyof typeof en;

const de: Record<ToastKey, string> = {
    'chat.toasts.created': 'Unterhaltung begonnen.',
    'chat.toasts.edited': 'Nachricht geändert.',
    'chat.toasts.deleted': 'Nachricht gelöscht.',
    'chat.toasts.pinned': 'Nachricht angeheftet.',
    'chat.toasts.unpinned': 'Nachricht gelöst.',
    'chat.toasts.bookmarked': 'Nachricht gemerkt.',
    'chat.toasts.unbookmarked': 'Lesezeichen entfernt.',
    'chat.toasts.status_set': 'Status gesetzt.',
    'chat.toasts.status_cleared': 'Status zurückgesetzt.',
    'chat.toasts.archived': 'Unterhaltung für alle archiviert.',
    'chat.toasts.unarchived': 'Unterhaltung für alle zurückgeholt.',
    'chat.toasts.conversation_deleted': 'Unterhaltung für alle gelöscht.',
    'chat.toasts.export_started': 'Dein Export wird heruntergeladen.',
    'chat.toasts.queued': 'Gespeichert. Geht raus, sobald die Verbindung zurück ist.',
    'chat.toasts.queued_sent': 'Was du offline geschrieben hast, ist gesendet.',
    'chat.toasts.withdrawn': 'Nachricht zurückgezogen.',
    'chat.toasts.signed_out': 'Dieser Tab ist abgemeldet: Bitte melde dich neu an, um zu schreiben.',
    'chat.toasts.into_conversation': 'In die Unterhaltung verschoben.',
    'chat.toasts.refused': ':reason',
};

export const toasts: Record<string, Record<ToastKey, string>> = { en, de };
