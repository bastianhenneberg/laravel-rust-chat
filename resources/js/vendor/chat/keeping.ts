import { router } from '@inertiajs/react';
import { type Dispatch, useEffect, useRef, useState } from 'react';

import {
    type ChatMember,
    type ChatOpened,
    type ChatProfiled,
    type ChatRow,
    type ChatShownMessages,
} from '@/wayfinder/pages';

import { type ChatApi, ChatRefusal, toast } from './api';
import { answered, isReachable, onReachability } from './connection';
import { errorText, type Translate } from './i18n';
import {
    changeConversation,
    forgetConversation,
    keepConversation,
    keepFor,
    keepList,
    keptConversation,
    keptConversations,
    keptList,
    type KeptOpened,
    onOutboxChange,
    ownerKey,
    queued,
    refuse,
    unqueue,
} from './offline';
import { type Action, type ChatEvent, type ChatState, isAbridged, opening, reduce } from './state';

// The page and what the browser keeps of the chat: the page keeps what it shows, reads it back when the server can't
// be reached, and sends what was written meanwhile once it can.

/** How long the page waits after a change before it keeps it: a burst of messages is kept once. */
const KEEP_PAUSE_MS = 1000;
/** How long the page waits before it tries again to send what waits, the first time, and at most. */
const FIRST_RETRY_MS = 5000;
const LAST_RETRY_MS = 60_000;
/** Only one of the reader's tabs sends what waits at a time. */
const SENDING_LOCK = 'laravel-rust-chat-outbox';

/** The changes of a conversation's messages, which what is kept of it follows while it isn't open. */
const MESSAGE_EVENTS = new Set<ChatEvent['name']>([
    'MessageSent',
    'MessageEdited',
    'MessageAppended',
    'MessageDeleted',
    'MessageTranscribed',
    'ReactionChanged',
    'MessagesForgotten',
]);

/** Best effort: a browser that keeps nothing, such as one in a private window that refuses, shows the chat as before. */
function quietly(keeping: Promise<unknown>) {
    keeping.catch(() => undefined);
}

/**
 * The address the browser opened this document at. Inertia writes the page's own address into the history before the
 * page first renders, and a copy from the service worker names the list, so only the navigation remembers it.
 */
function openedAddress(): string {
    const [navigation] = performance.getEntriesByType('navigation');

    return navigation ? new URL(navigation.name).pathname : window.location.pathname;
}

/**
 * Whether the service worker served this document from its copy, because the server gave no answer: then the page
 * starts without a connection, even where the browser has a network. Asked once, at the start: the mark goes with it.
 */
function servedFromCopy(): boolean {
    const mark = document.querySelector('meta[name="chat-offline-copy"]');
    mark?.remove();

    return mark !== null;
}

function conversationAt(api: ChatApi, path: string): number | null {
    const base = new URL(api.base, window.location.origin).pathname;
    const match = path.startsWith(`${base}/conversations/`) ? /^(\d+)$/.exec(path.slice(base.length + 15)) : null;
    return match ? Number(match[1]) : null;
}

function isList(api: ChatApi, path: string): boolean {
    return path === new URL(api.base, window.location.origin).pathname;
}

/**
 * The conversation `id` as it was kept, opened at its own address without asking the server; the list alone for
 * `null`. One that wasn't kept stays as the page shows it when `shown`, and is told in a toast otherwise: a click
 * leaves the page as it is, and a page opened at its address shows the list instead of what the copy it came from
 * showed, so no other conversation stands under its address.
 */
async function showKept(api: ChatApi, id: number | null, how: 'push' | 'replace', t: Translate, shown = false) {
    const kept = id === null ? null : await keptConversation(id);
    if (id !== null && kept === null) {
        if (shown) {
            return;
        }
        toast('error', 'chat.toasts.refused', { reason: t('chat.offline.not_kept') });
        if (how === 'push') {
            return;
        }
    }
    router[how]({
        url: kept === null ? api.base : api.conversationUrl(kept.conversation.id),
        props: (props) => ({ ...props, opened: kept }),
        preserveState: true,
    });
}

/** The message up to which none is missing in what is kept; what an earlier version kept doesn't say it. */
function completeUpTo(kept: KeptOpened): number {
    return kept.completeUpTo ?? kept.messages.messages.at(-1)?.id ?? 0;
}

/**
 * What is kept of the conversation after `event`, heard in the unbroken stretch `stretch`. A message sent moves on how
 * far it is complete only when each one before it was heard in the same stretch: between two of them, some may have
 * gone past the page.
 */
function keptAfter(
    me: ChatMember,
    kept: KeptOpened,
    event: ChatEvent,
    now: number,
    stretch: string | null,
): KeptOpened {
    const sent =
        event.name === 'MessageSent' && event.payload.message.thread_root_id === null ? event.payload.message.id : null;
    const before: ChatState = {
        me,
        rows: [],
        people: {},
        statuses: {},
        online: {},
        said: {},
        open: opening(kept),
        thread: null,
        queued: [],
    };
    const messages = reduce(before, { type: 'event', event, now }).open?.messages ?? kept.messages.messages;
    const completeBefore = completeUpTo(kept);
    const after = { ...kept, messages: { messages, has_more: kept.messages.has_more }, completeUpTo: completeBefore };
    return sent !== null && stretch !== null && kept.heardSince === stretch
        ? { ...after, completeUpTo: Math.max(completeBefore, sent) }
        : after;
}

/** Keeps up what is kept of conversation `id` with `event`, heard in the unbroken stretch `stretch`. */
async function keepHeard(me: ChatMember, id: number, event: ChatEvent, now: number, stretch: string | null) {
    const gone =
        event.name === 'ConversationArchived' ||
        event.name === 'ConversationDeleted' ||
        (event.name === 'MembersChanged' &&
            event.payload.removed.some((member) => member.kind === me.kind && member.id === me.id));
    if (gone) {
        await forgetConversation(id);
    } else if (MESSAGE_EVENTS.has(event.name)) {
        await changeConversation(me, id, (kept) => keptAfter(me, kept, event, now, stretch));
    }
}

/**
 * What is kept with the messages the server listed after `after`, or with its newest page `anew` when it missed more
 * than a page. Of a message both have, the server's is the newer one, but for one deleted while the server answered.
 */
function withMissed(
    kept: KeptOpened,
    after: number,
    read: ChatShownMessages,
    anew: boolean,
    heardSince: string | null,
): KeptOpened {
    const last = read.messages.at(-1)?.id ?? after;
    // Another of the reader's tabs kept it anew meanwhile, from elsewhere: the next change brings it up to date.
    if (completeUpTo(kept) !== after) {
        return kept;
    }
    const deleted = new Map(
        kept.messages.messages.flatMap((message) => (message.deleted_at ? [[message.id, message] as const] : [])),
    );
    const before = anew ? [] : kept.messages.messages.filter((message) => message.id <= after);
    const since = kept.messages.messages.filter((message) => message.id > last);
    const missed = read.messages.map((message) => deleted.get(message.id) ?? message);
    return {
        ...kept,
        messages: {
            messages: [...before, ...missed, ...since],
            has_more: anew ? read.has_more : kept.messages.has_more,
        },
        completeUpTo: last,
        heardSince: heardSince ?? undefined,
    };
}

/**
 * What is kept of the conversations the page doesn't show, brought up to the newest message the list knows: one
 * request for each that may have missed messages, and a second for its newest page when it missed more than one.
 * `stretch` names the unbroken one the page hears in now.
 */
async function caughtUpKept(
    me: ChatMember,
    api: ChatApi,
    rows: ChatRow[],
    open: number | null,
    stretch: () => string | null,
) {
    for (const kept of await keptConversations()) {
        const id = kept.conversation.id;
        const row = rows.find((known) => known.conversation.id === id);
        const after = completeUpTo(kept);
        if (id === open || !row?.last_message || row.last_message.thread_root_id !== null) {
            continue;
        }
        if (row.last_message.id <= after) {
            continue;
        }
        // What is sent from here on is heard, or the stretch is another by then.
        const heardSince = stretch();
        const missed = await api.after(id, after);
        const read = missed.has_more ? await api.newest(id) : missed;
        await changeConversation(me, id, (now) => withMissed(now, after, read, missed.has_more, heardSince));
    }
}

/**
 * Keeps what the page shows for `me` while the server answers, and shows what was kept when it doesn't: at once when
 * the page opens without a connection or from the service worker's copy, and for every conversation opened from the
 * page then. A page the server served keeps what it loaded when the connection goes later. Returns what keeps up
 * what is kept with an event the page heard, as it came, and with each new subscription of the reader's channel, and
 * whether what the browser kept is `me`'s by now, for the outbox.
 */
export function useKeeping({
    me,
    api,
    state,
    opened,
    dispatch,
    t,
}: {
    me: ChatMember;
    api: ChatApi;
    state: ChatState;
    opened: ChatOpened | null;
    dispatch: Dispatch<Action>;
    t: Translate;
}): { heard: (event: ChatEvent) => void; subscribed: () => void; owned: Promise<boolean> } {
    const [owned] = useState(() =>
        keepFor(me).then(
            () => true,
            () => false,
        ),
    );
    // The unbroken stretch the page hears in, by a name no other tab or visit gives one: what is kept outlives them.
    const stretch = useRef<string | null>(null);
    const words = useRef(t);
    useEffect(() => {
        words.current = t;
    });
    const afterOwned = (keep: () => Promise<unknown>) => quietly(owned.then((usable) => (usable ? keep() : undefined)));

    useEffect(() => {
        if (servedFromCopy()) {
            answered(0);
        }
        if (isReachable()) {
            return;
        }
        afterOwned(async () => {
            const list = await keptList();
            if (list) {
                dispatch({ type: 'rows', rows: list.rows });
                dispatch({ type: 'profiles', profiles: list.people });
            }
            // The page may come from the service worker's cache, as it was another time and at the list's address,
            // whatever address the browser opened: what was kept since is newer, and the address says what to show.
            const id = conversationAt(api, openedAddress());
            const shown = opened?.conversation.id ?? null;
            if (id !== null || shown !== null) {
                await showKept(api, id, 'replace', words.current, id === shown);
            }
        });
    }, []);

    useEffect(
        () =>
            router.on('before', (event) => {
                const { url, method } = event.detail.visit;
                if (isReachable() || method !== 'get') {
                    return;
                }
                const id = conversationAt(api, url.pathname);
                if (id === null && !isList(api, url.pathname)) {
                    return;
                }
                event.preventDefault();
                quietly(showKept(api, id, 'push', words.current));
            }),
        [api],
    );

    useEffect(() => {
        if (!isReachable()) {
            return;
        }
        const keeping = window.setTimeout(
            () =>
                afterOwned(async () => {
                    await keepList(me, state.rows, Object.values(state.people) as ChatProfiled[]);
                    await caughtUpKept(me, api, state.rows, state.open?.id ?? null, () => stretch.current);
                }),
            KEEP_PAUSE_MS,
        );
        return () => window.clearTimeout(keeping);
    }, [state.rows, state.people]);

    useEffect(() => {
        const open = state.open;
        if (!opened || open?.id !== opened.conversation.id || !isReachable()) {
            return;
        }
        const keeping = window.setTimeout(
            () =>
                afterOwned(() =>
                    keepConversation(me, {
                        ...opened,
                        messages: { messages: open.messages, has_more: open.hasMore },
                        completeUpTo: open.completeUpTo,
                    }),
                ),
            KEEP_PAUSE_MS,
        );
        return () => window.clearTimeout(keeping);
    }, [opened, state.open?.messages, state.open?.completeUpTo]);

    // Not `crypto.randomUUID`, which a page without HTTPS lacks: that one hears all the same.
    const startStretch = () => {
        stretch.current = `${Date.now()}:${Math.random()}`;
    };
    const heard = (event: ChatEvent) => {
        if (isAbridged(event)) {
            // Its message is read apart and comes later, or not at all: until then it is missing.
            if (event.name === 'MessageSent') {
                startStretch();
            }
            return;
        }
        if ('conversation_id' in event.payload) {
            const id = event.payload.conversation_id;
            const heardIn = stretch.current;
            afterOwned(() => keepHeard(me, id, event, Date.now(), heardIn));
        }
    };
    return { heard, subscribed: startStretch, owned };
}

/**
 * What `me` wrote that waits to be sent, in the page's state, and sent in the order it was written while the server
 * answers: at once, when the connection is back, and after a while again while it isn't. What the server refuses waits
 * with the reason until it is discarded; a conversation the server no longer shows is forgotten with it.
 *
 * Nothing is read or sent before `owned` says what is kept is `me`'s, and each message goes only for whoever wrote it:
 * one by someone else is discarded, never sent in `me`'s name. A session that has ended stops sending and leads to the
 * sign-in, by visiting the page again.
 */
export function useOutbox(
    me: ChatMember,
    owned: Promise<boolean>,
    api: ChatApi,
    dispatch: Dispatch<Action>,
    t: Translate,
) {
    const words = useRef(t);
    useEffect(() => {
        words.current = t;
    });
    useEffect(() => {
        let stopped = false;
        let retry: number | undefined;
        let delay = FIRST_RETRY_MS;

        let signedOut = false;

        function load() {
            quietly(
                owned.then(async (usable) => {
                    const waiting = usable ? (await queued()).filter(({ member }) => member === ownerKey(me)) : [];
                    if (!stopped) {
                        dispatch({ type: 'queued', queued: waiting });
                    }
                }),
            );
        }

        function later() {
            window.clearTimeout(retry);
            retry = window.setTimeout(flush, delay);
            delay = Math.min(delay * 2, LAST_RETRY_MS);
        }

        async function sendAll() {
            let sent = 0;
            const tried = new Set<string>();
            // Read anew after each: what is written while it sends is sent in the same round.
            for (;;) {
                const message = (await queued()).find(
                    (waiting) => waiting.refusal === null && !tried.has(waiting.client_ref),
                );
                if (!message || stopped) {
                    break;
                }
                tried.add(message.client_ref);
                if (message.member !== ownerKey(me)) {
                    await unqueue(message.client_ref);
                    continue;
                }
                try {
                    const shown = await api.send(message.conversation, {
                        body: message.body,
                        thread_root: message.thread_root,
                        client_ref: message.client_ref,
                    });
                    await unqueue(message.client_ref);
                    dispatch({ type: 'sent', message: shown });
                    sent += 1;
                } catch (error) {
                    const refusal = error instanceof ChatRefusal ? error : new ChatRefusal(0, {}, '');
                    // Without an answer, or from a server that can't take it now, it waits and tries again.
                    if (refusal.status === 0 || refusal.status === 429 || refusal.status >= 500) {
                        later();
                        break;
                    }
                    // A session that ended can't send anything: the page, visited again, leads to the sign-in, and what
                    // waits goes with the page opened after it.
                    if (refusal.status === 401 || refusal.status === 419) {
                        signedOut = true;
                        router.reload();
                        break;
                    }
                    const reason = errorText(words.current, refusal);
                    await refuse(me, message, reason, refusal.status === 422 && 'thread_root' in refusal.errors);
                    if (refusal.status === 404) {
                        await forgetConversation(message.conversation);
                    }
                    toast('error', 'chat.toasts.refused', {
                        reason: words.current('chat.offline.not_sent', { reason }),
                    });
                }
            }
            if (sent > 0) {
                delay = FIRST_RETRY_MS;
                toast('success', 'chat.toasts.queued_sent');
            }
        }

        // A round asked for while one runs follows it: it would send the same messages again beside it.
        let running = false;
        let again = false;

        function flush() {
            window.clearTimeout(retry);
            if (stopped || signedOut || !navigator.onLine) {
                return;
            }
            if (running) {
                again = true;
                return;
            }
            running = true;
            const sendIfOwned = () => owned.then((usable) => (usable ? sendAll() : undefined));
            const round = navigator.locks
                ? navigator.locks.request(SENDING_LOCK, { ifAvailable: true }, (lock) => lock && sendIfOwned())
                : sendIfOwned();
            void round
                .catch(() => undefined)
                .finally(() => {
                    running = false;
                    if (again) {
                        again = false;
                        flush();
                    }
                });
        }

        load();
        flush();
        const stopLoading = onOutboxChange(() => {
            load();
            flush();
        });
        const stopWatching = onReachability(() => isReachable() && flush());
        window.addEventListener('online', flush);
        return () => {
            stopped = true;
            window.clearTimeout(retry);
            stopLoading();
            stopWatching();
            window.removeEventListener('online', flush);
        };
    }, [me.kind, me.id, owned, api]);
}
