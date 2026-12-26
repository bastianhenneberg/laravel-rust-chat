import { createContext, useContext } from 'react';

import {
    type ChatAbility,
    type ChatDocument,
    type ChatEmoji,
    type ChatMember,
    type ChatOpened,
    type ChatProfiled,
    type ChatRow,
    type ChatShownMessage,
    type ChatShownMessages,
    type ChatOnline,
    type ChatStatused,
    type ChatStatusNote,
    type ChatAvailability,
    type ChatConversationKind,
} from '@/wayfinder/pages';

import { type ChatApi, memberKey, sameMember } from './api';
import { type ChatShownThread } from './answers';
import { type KeptOpened, type Queued } from './offline';

/** A message as an event brings it, with its text as a tree beside it. */
type ChatMessage = Omit<ChatShownMessage, 'document'>;

// What the page holds of the chat, and how each change it hears of, on the reader's own channel or in the answer to
// its own request, changes it. A change may arrive twice, once in the answer and once on the channel: each is applied
// so the second changes nothing.

/** The events of the reader's own channel, by the name the server broadcasts them with. */
export interface ChatEvents {
    MessageSent: { conversation_id: number; message: ChatMessage; document: ChatDocument | null; abridged?: true };
    MessageEdited: { conversation_id: number; message: ChatMessage; document: ChatDocument | null; abridged?: true };
    MessageAppended: {
        conversation_id: number;
        message_id: number;
        body: string;
        document: ChatDocument;
        abridged?: true;
    };
    MessageDeleted: { conversation_id: number; message_id: number; deleted_by: ChatMember; by_moderator: boolean };
    MessageTranscribed: {
        conversation_id: number;
        message_id: number;
        attachment_id: number;
        transcript: string;
        abridged?: true;
    };
    ReactionChanged: {
        conversation_id: number;
        message_id: number;
        member: ChatMember;
        emoji: ChatEmoji;
        change: 'added' | 'removed';
    };
    PinChanged: { conversation_id: number; message_id: number; by: ChatMember; change: 'added' | 'removed' };
    ReadUpTo: {
        member: ChatMember;
        conversation_id: number;
        up_to: number;
        unread_count: number;
        unread_replies: number;
        unread_mentions: number;
    };
    MembersChanged: {
        conversation_id: number;
        kind: ChatConversationKind;
        added: ChatMember[];
        removed: ChatMember[];
        by: ChatMember | null;
        opened: boolean;
        by_moderator: boolean;
    };
    Typing: { conversation_id: number; member: ChatMember };
    StatusChanged: {
        member: ChatMember;
        status: { availability: ChatAvailability; note: ChatStatusNote | null; until: string | null } | null;
    };
    PresenceChanged: { member: ChatMember; until: string | null; at: string };
    ConversationArchived: { conversation_id: number; kind: ChatConversationKind; by: ChatMember | null };
    ConversationUnarchived: { conversation_id: number; kind: ChatConversationKind; by: ChatMember | null };
    ConversationDeleted: {
        conversation_id: number;
        kind: ChatConversationKind;
        by: ChatMember;
        messages: number;
        files: number;
    };
    MessagesForgotten: { conversation_id: number; message_ids: number[] };
}

export type ChatEvent = { [Name in keyof ChatEvents]: { name: Name; payload: ChatEvents[Name] } }[keyof ChatEvents];

/** The conversation open on the page. */
export interface Open {
    id: number;
    messages: ChatShownMessage[];
    hasMore: boolean;
    /**
     * The last message up to which the server gave the page every one. A newer one it shows, the reader's own or one
     * from the channel, may have come after others the page missed.
     */
    completeUpTo: number;
    /** The ids of its pinned messages, once they are loaded. */
    pins: number[] | null;
    /** Who is typing, until when, by `memberKey`. */
    typing: Record<string, number>;
    /** When it was archived for everyone, so that nobody writes in it any more. */
    archivedAt: string | null;
}

export interface ChatState {
    me: ChatMember;
    rows: ChatRow[];
    people: Record<string, ChatProfiled>;
    statuses: Record<string, ChatStatused>;
    /** Who is online, until when unless their page says so again, by `memberKey`. */
    online: Record<string, ChatOnline>;
    /** When each member's page last said it was there or went, as the events say, by `memberKey`. */
    said: Record<string, number>;
    open: Open | null;
    thread: ChatShownThread | null;
    /** What was written without a connection and waits to be sent, the oldest first. */
    queued: Queued[];
}

export type Action =
    | { type: 'event'; event: ChatEvent; now: number }
    | { type: 'sent'; message: ChatShownMessage }
    | { type: 'caught up'; conversation: number; messages: ChatShownMessage[] }
    | { type: 'newest'; conversation: number; page: ChatShownMessages }
    | { type: 'changed'; message: ChatShownMessage }
    | { type: 'older'; conversation: number; before: number; messages: ChatShownMessage[]; hasMore: boolean }
    | { type: 'thread'; thread: ChatShownThread | null }
    | { type: 'earlier replies'; root: number; replies: ChatShownMessages }
    | { type: 'pins'; conversation: number; ids: number[] }
    | { type: 'profiles'; profiles: ChatProfiled[] }
    | { type: 'rows'; rows: ChatRow[] }
    | { type: 'listed'; row: ChatRow }
    | { type: 'statuses'; statuses: ChatStatused[] }
    | { type: 'online'; online: ChatOnline[] }
    | { type: 'ended'; now: number }
    | { type: 'opened'; opened: ChatOpened | null }
    | { type: 'read'; conversation: number }
    | { type: 'draft'; conversation: number; draft: string | null }
    | { type: 'reacted'; message: number; emoji: string; on: boolean }
    | { type: 'pinned'; message: number; on: boolean }
    | { type: 'deleted'; message: number; now: number }
    | { type: 'archived'; conversation: number; at: string | null }
    | { type: 'gone'; conversation: number }
    | { type: 'queued'; queued: Queued[] };

export function byKey<T extends { member: ChatMember }>(list: T[]): Record<string, T> {
    return Object.fromEntries(list.map((item) => [memberKey(item.member), item]));
}

/** The message, with its parsed text when it has one: `document` is what the server parsed `body` into. */
export function shown(message: ChatMessage, document: ChatDocument | null): ChatShownMessage {
    return { ...message, document };
}

function upsert(messages: ChatShownMessage[], message: ChatShownMessage): ChatShownMessage[] {
    return messages.some((known) => known.id === message.id)
        ? messages.map((known) => (known.id === message.id ? message : known))
        : [...messages, message].sort((one, other) => one.id - other.id);
}

function each(state: ChatState, id: number, change: (message: ChatShownMessage) => ChatShownMessage): ChatState {
    const changed = (messages: ChatShownMessage[]) =>
        messages.map((message) => (message.id === id ? change(message) : message));
    return {
        ...state,
        open: state.open && { ...state.open, messages: changed(state.open.messages) },
        thread: state.thread && {
            root: state.thread.root.id === id ? change(state.thread.root) : state.thread.root,
            replies: { ...state.thread.replies, messages: changed(state.thread.replies.messages) },
        },
        rows: state.rows.map((row) =>
            row.last_message?.id === id ? { ...row, last_message: change(row.last_message) } : row,
        ),
    };
}

function reacted(message: ChatShownMessage, member: ChatMember, emoji: string, on: boolean): ChatShownMessage {
    const others = message.reactions.map((reaction) =>
        reaction.emoji === emoji
            ? { ...reaction, members: reaction.members.filter((known) => !sameMember(known, member)) }
            : reaction,
    );
    const reactions = on
        ? others.some((reaction) => reaction.emoji === emoji)
            ? others.map((reaction) =>
                  reaction.emoji === emoji ? { ...reaction, members: [...reaction.members, member] } : reaction,
              )
            : [...others, { emoji, members: [member] }]
        : others;
    return { ...message, reactions: reactions.filter((reaction) => reaction.members.length > 0) };
}

function deleted(message: ChatShownMessage, now: number): ChatShownMessage {
    return {
        ...message,
        body: null,
        document: null,
        call: null,
        attachments: [],
        reactions: [],
        deleted_at: message.deleted_at ?? new Date(now).toISOString(),
    };
}

function shownOn(state: ChatState, id: number): ChatShownMessage | undefined {
    return (
        state.open?.messages.find((message) => message.id === id) ??
        (state.thread?.root.id === id ? state.thread.root : undefined) ??
        state.thread?.replies.messages.find((message) => message.id === id)
    );
}

function known(state: ChatState, id: number): boolean {
    return shownOn(state, id) !== undefined;
}

/** Whether a status's or someone's being online ran out: it ends by itself, and no event says so. */
function hasEnded({ until }: { until: string | null }, now: number): boolean {
    return until !== null && Date.parse(until) <= now;
}

function unended<T extends { until: string | null }>(all: Record<string, T>, now: number): Record<string, T> {
    return Object.fromEntries(Object.entries(all).filter(([, one]) => !hasEnded(one, now)));
}

/**
 * Whether the page heard something later of the member than `presence` says. Broadcasts may arrive out of order: a
 * goodbye of one tab can come after the beat another tab wrote after it. A goodbye in the same millisecond as a beat
 * came first, as the beat after a goodbye is written at once.
 */
export function isOutdated({ said }: Pick<ChatState, 'said'>, presence: ChatEvents['PresenceChanged']): boolean {
    const last = said[memberKey(presence.member)] ?? -Infinity;
    const at = Date.parse(presence.at);
    return at < last || (at === last && presence.until === null);
}

/** When the next status ends by itself, or the next one who is online goes offline, if one does. */
export function nextEnd({ statuses, online }: Pick<ChatState, 'statuses' | 'online'>): number | null {
    const ends = [...Object.values(statuses), ...Object.values(online)].flatMap(({ until }) =>
        until ? [Date.parse(until)] : [],
    );
    return ends.length > 0 ? Math.min(...ends) : null;
}

type Abridged = Extract<
    ChatEvent,
    { name: 'MessageSent' | 'MessageEdited' | 'MessageAppended' | 'MessageTranscribed' }
>;

/** Whether the broadcast left the message's text or transcript out, as it does for a long one. */
export function isAbridged(event: ChatEvent): event is Abridged {
    return 'abridged' in event.payload && event.payload.abridged === true;
}

/**
 * The event as if its broadcast had held the message's whole text or transcript, which the page reads from the
 * routes. Nothing for a message the page doesn't show.
 */
export async function completed(api: ChatApi, state: ChatState, event: Abridged): Promise<ChatEvent | null> {
    const conversation = event.payload.conversation_id;
    const id = 'message' in event.payload ? event.payload.message.id : event.payload.message_id;
    const root = 'message' in event.payload ? event.payload.message.thread_root_id : shownOn(state, id)?.thread_root_id;
    if (root === undefined) {
        return null;
    }
    const thread = root === null ? null : await api.thread(root);
    const read = thread ? [thread.root, ...thread.replies.messages] : (await api.after(conversation, id - 1)).messages;
    const message = read.find((candidate) => candidate.id === id);
    if (event.name === 'MessageTranscribed') {
        const attachment_id = event.payload.attachment_id;
        const transcript = message?.attachments.find((attachment) => attachment.id === attachment_id)?.transcript;
        return transcript
            ? {
                  name: event.name,
                  payload: { conversation_id: conversation, message_id: id, attachment_id, transcript },
              }
            : null;
    }
    if (message?.body == null || message.document === null) {
        return null;
    }
    const { document, ...stored } = message;
    return event.name === 'MessageAppended'
        ? { name: event.name, payload: { conversation_id: conversation, message_id: id, body: message.body, document } }
        : { name: event.name, payload: { conversation_id: conversation, message: stored, document } };
}

/** A message that arrived: in the open conversation or thread, and as the newest message of its conversation. */
function arrived(state: ChatState, message: ChatShownMessage): ChatState {
    const isOpen = state.open?.id === message.conversation_id;
    const isReply = message.thread_root_id !== null;
    const isNew = !known(state, message.id);
    const fromOthers = !sameMember(message.author ?? message.call?.caller ?? null, state.me);
    let next = state;

    if (isReply) {
        if (state.thread && state.thread.root.id === message.thread_root_id) {
            const replies = { ...state.thread.replies, messages: upsert(state.thread.replies.messages, message) };
            next = { ...next, thread: { ...state.thread, replies } };
        }
        if (isNew) {
            next = each(next, message.thread_root_id!, (root) => ({
                ...root,
                thread_reply_count: root.thread_reply_count + 1,
                thread_last_reply_at: message.created_at,
            }));
        }
        return next;
    }

    if (isOpen && next.open) {
        const typing = { ...next.open.typing };
        if (message.author) {
            delete typing[memberKey(message.author)];
        }
        next = { ...next, open: { ...next.open, messages: upsert(next.open.messages, message), typing } };
    }
    const row = next.rows.find((known) => known.conversation.id === message.conversation_id);
    // A message caught up after a newer one the channel brought is not the conversation's newest.
    if (row && message.id >= (row.last_message?.id ?? 0)) {
        const counted = isNew && fromOthers && !isOpen;
        const updated: ChatRow = {
            ...row,
            last_message: message,
            conversation: { ...row.conversation, last_message_id: message.id, last_activity_at: message.created_at },
            membership: counted ? { ...row.membership, unread_count: row.membership.unread_count + 1 } : row.membership,
        };
        next = { ...next, rows: [updated, ...next.rows.filter((known) => known !== row)] };
    }
    return next;
}

/** The next messages of the conversation `id` after `completeUpTo`, as the server lists them without a gap. */
function caughtUp(state: ChatState, id: number, messages: ChatShownMessage[]): ChatState {
    // The reader opened another meanwhile: the list the server read for it counts these messages already.
    if (state.open?.id !== id) {
        return state;
    }
    const next = messages.reduce((before, message) => reduce(before, { type: 'sent', message }), state);
    const last = messages.at(-1);
    return last && next.open
        ? { ...next, open: { ...next.open, completeUpTo: Math.max(next.open.completeUpTo, last.id) } }
        : next;
}

/** The open conversation `id` from its newest page on, as if just opened, with what the channel brought since. */
function startedAnew(state: ChatState, id: number, page: ChatShownMessages): ChatState {
    if (state.open?.id !== id) {
        return state;
    }
    const completeUpTo = page.messages.at(-1)?.id ?? 0;
    const since = state.open.messages.filter((message) => message.id > completeUpTo);
    return {
        ...state,
        open: { ...state.open, messages: [...page.messages, ...since], hasMore: page.has_more, completeUpTo },
    };
}

/**
 * The list as the server read it, but for the conversations the channel brought a newer message of since: these stay
 * as the page knows them, at the top.
 */
function reread(known: ChatRow[], read: ChatRow[]): ChatRow[] {
    const newer = known.filter((row) =>
        read.some(
            ({ conversation, last_message }) =>
                conversation.id === row.conversation.id && (row.last_message?.id ?? 0) > (last_message?.id ?? 0),
        ),
    );
    const kept = new Set(newer.map((row) => row.conversation.id));
    return [...newer, ...read.filter((row) => !kept.has(row.conversation.id))];
}

export function reduce(state: ChatState, action: Action): ChatState {
    switch (action.type) {
        case 'sent':
            // The socket may have brought the message, and what happened to it since, before the answer to sending.
            return known(state, action.message.id) ? state : arrived(state, action.message);
        case 'caught up':
            return caughtUp(state, action.conversation, action.messages);
        case 'newest':
            return startedAnew(state, action.conversation, action.page);
        case 'changed':
            return each(state, action.message.id, () => action.message);
        case 'older':
            // Older ones read before the conversation started anew from its newest page would leave a hole before it.
            return state.open?.id === action.conversation && state.open.messages[0]?.id === action.before
                ? {
                      ...state,
                      open: {
                          ...state.open,
                          messages: [...action.messages, ...state.open.messages],
                          hasMore: action.hasMore,
                      },
                  }
                : state;
        case 'thread':
            return { ...state, thread: action.thread };
        case 'earlier replies':
            return state.thread?.root.id === action.root
                ? {
                      ...state,
                      thread: {
                          ...state.thread,
                          replies: {
                              messages: [...action.replies.messages, ...state.thread.replies.messages],
                              has_more: action.replies.has_more,
                          },
                      },
                  }
                : state;
        case 'pins':
            return state.open?.id === action.conversation
                ? { ...state, open: { ...state.open, pins: action.ids } }
                : state;
        case 'profiles':
            return { ...state, people: { ...state.people, ...byKey(action.profiles) } };
        case 'rows':
            return { ...state, rows: reread(state.rows, action.rows) };
        case 'listed': {
            const listed = state.rows.find((row) => row.conversation.id === action.row.conversation.id);
            if (listed && (listed.last_message?.id ?? 0) >= (action.row.last_message?.id ?? 0)) {
                return state;
            }
            return { ...state, rows: [action.row, ...state.rows.filter((row) => row !== listed)] };
        }
        case 'statuses':
            return { ...state, statuses: byKey(action.statuses) };
        case 'online':
            return { ...state, online: byKey(action.online) };
        case 'ended':
            return {
                ...state,
                statuses: unended(state.statuses, action.now),
                online: unended(state.online, action.now),
            };
        case 'opened':
            // The page's first render already holds what it opened; only a visit brings another.
            return state.open?.messages === action.opened?.messages.messages
                ? state
                : { ...state, open: opening(action.opened), thread: null };
        case 'read':
            return {
                ...state,
                rows: state.rows.map((row) =>
                    row.conversation.id === action.conversation
                        ? { ...row, membership: { ...row.membership, unread_count: 0, unread_mentions: 0 } }
                        : row,
                ),
            };
        case 'draft':
            return {
                ...state,
                rows: state.rows.map((row) =>
                    row.conversation.id === action.conversation
                        ? { ...row, membership: { ...row.membership, draft: action.draft } }
                        : row,
                ),
            };
        case 'reacted':
            return each(state, action.message, (message) => reacted(message, state.me, action.emoji, action.on));
        case 'pinned':
            return pinned(state, action.message, action.on);
        case 'deleted':
            return each(state, action.message, (message) => deleted(message, action.now));
        case 'archived':
            return archived(state, action.conversation, action.at);
        case 'gone':
            return gone(state, action.conversation);
        case 'event':
            return heard(state, action.event, action.now);
        case 'queued':
            return { ...state, queued: action.queued };
    }
}

/**
 * The conversation `id` archived for everyone at `at`, or brought back with `null`: an archived one leaves the list,
 * as it is on the archive's shelf now; one brought back comes again with the list the page reads anew.
 */
function archived(state: ChatState, id: number, at: string | null): ChatState {
    return {
        ...state,
        rows: at === null ? state.rows : state.rows.filter((row) => row.conversation.id !== id),
        open: state.open?.id === id ? { ...state.open, archivedAt: at } : state.open,
    };
}

/** The conversation `id` deleted for everyone: nothing of it is left on the page. */
function gone(state: ChatState, id: number): ChatState {
    return {
        ...state,
        rows: state.rows.filter((row) => row.conversation.id !== id),
        open: state.open?.id === id ? null : state.open,
        thread: state.thread?.root.conversation_id === id ? null : state.thread,
    };
}

/** A message of an account that is gone: a tombstone without its author, in the thread it was part of. */
function forgotten(message: ChatShownMessage, now: number): ChatShownMessage {
    return { ...deleted(message, now), author: null };
}

/** The conversation a page opened, as the page holds it; one the browser kept says how far it was complete. */
export function opening(opened: KeptOpened | null): Open | null {
    return (
        opened && {
            id: opened.conversation.id,
            messages: opened.messages.messages,
            hasMore: opened.messages.has_more,
            completeUpTo: opened.completeUpTo ?? opened.messages.messages.at(-1)?.id ?? 0,
            pins: null,
            typing: {},
            archivedAt: opened.conversation.archived_at,
        }
    );
}

function pinned(state: ChatState, message: number, on: boolean): ChatState {
    if (!state.open?.pins) {
        return state;
    }
    const pins = state.open.pins.filter((id) => id !== message);
    return { ...state, open: { ...state.open, pins: on ? [message, ...pins] : pins } };
}

function heard(state: ChatState, event: ChatEvent, now: number): ChatState {
    switch (event.name) {
        case 'MessageSent':
            return arrived(state, shown(event.payload.message, event.payload.document));
        case 'MessageEdited':
            return each(state, event.payload.message.id, () => shown(event.payload.message, event.payload.document));
        case 'MessageAppended':
            return each(state, event.payload.message_id, (message) => ({
                ...message,
                body: event.payload.body,
                document: event.payload.document,
            }));
        case 'MessageDeleted':
            return each(state, event.payload.message_id, (message) => deleted(message, now));
        case 'MessageTranscribed': {
            const { message_id, attachment_id, transcript } = event.payload;
            return each(state, message_id, (message) => ({
                ...message,
                attachments: message.attachments.map((attachment) =>
                    attachment.id === attachment_id ? { ...attachment, transcript } : attachment,
                ),
            }));
        }
        case 'ReactionChanged': {
            const { message_id, member, emoji, change } = event.payload;
            return each(state, message_id, (message) => reacted(message, member, emoji, change === 'added'));
        }
        case 'PinChanged':
            return state.open?.id === event.payload.conversation_id
                ? pinned(state, event.payload.message_id, event.payload.change === 'added')
                : state;
        case 'ReadUpTo': {
            const { conversation_id, unread_count, unread_replies, unread_mentions } = event.payload;
            return {
                ...state,
                rows: state.rows.map((row) =>
                    row.conversation.id === conversation_id
                        ? { ...row, membership: { ...row.membership, unread_count, unread_replies, unread_mentions } }
                        : row,
                ),
            };
        }
        case 'Typing': {
            const { conversation_id, member } = event.payload;
            if (state.open?.id !== conversation_id || sameMember(member, state.me)) {
                return state;
            }
            return {
                ...state,
                open: { ...state.open, typing: { ...state.open.typing, [memberKey(member)]: now + TYPING_SHOWN_MS } },
            };
        }
        case 'StatusChanged': {
            const key = memberKey(event.payload.member);
            const statuses = { ...state.statuses };
            if (event.payload.status) {
                statuses[key] = { member: event.payload.member, ...event.payload.status };
            } else {
                delete statuses[key];
            }
            return { ...state, statuses };
        }
        case 'PresenceChanged': {
            if (isOutdated(state, event.payload)) {
                return state;
            }
            const key = memberKey(event.payload.member);
            const said = { ...state.said, [key]: Date.parse(event.payload.at) };
            const online = { ...state.online };
            if (event.payload.until) {
                online[key] = { member: event.payload.member, until: event.payload.until };
            } else {
                delete online[key];
            }
            return { ...state, online, said };
        }
        case 'MembersChanged':
            return event.payload.removed.some((member) => sameMember(member, state.me))
                ? { ...state, rows: state.rows.filter((row) => row.conversation.id !== event.payload.conversation_id) }
                : state;
        case 'ConversationArchived':
            return archived(state, event.payload.conversation_id, new Date(now).toISOString());
        case 'ConversationUnarchived':
            return archived(state, event.payload.conversation_id, null);
        case 'ConversationDeleted':
            return gone(state, event.payload.conversation_id);
        case 'MessagesForgotten':
            return event.payload.message_ids.reduce(
                (changed, id) => each(changed, id, (message) => forgotten(message, now)),
                state,
            );
    }
}

/** How long someone shows as typing after they last said so; the server is told at most every few seconds. */
export const TYPING_SHOWN_MS = 6000;

/** The chat's state on the page, with what changes it and what the reader may do. */
export interface ChatStore {
    state: ChatState;
    dispatch: (action: Action) => void;
    abilities: ChatAbility[];
}

export const Store = createContext<ChatStore | null>(null);

export function useChat(): ChatStore {
    const store = useContext(Store);
    if (!store) {
        throw new Error('laravel-rust-chat: the chat’s parts render inside its page.');
    }
    return store;
}
