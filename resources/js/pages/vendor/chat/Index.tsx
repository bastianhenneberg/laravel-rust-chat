import { router, usePage } from '@inertiajs/react';
import { useEffect, useMemo, useReducer, useRef, useState } from 'react';

import { Button } from '@/components/ui/button';
import { Empty, EmptyDescription, EmptyHeader, EmptyTitle } from '@/components/ui/empty';
import { Input } from '@/components/ui/input';
import { type ChatShownMessage, type PageProps } from '@/wayfinder/pages';

import { Api, chatApi, memberKey, sameMember, toast } from '../../../vendor/chat/api';
import { PageHeader } from '../../../vendor/chat/frame';
import { History } from '../../../vendor/chat/history';
import { useReachable } from '../../../vendor/chat/connection';
import { useRefusalToast, useTranslation } from '../../../vendor/chat/i18n';
import { useKeeping, useOutbox } from '../../../vendor/chat/keeping';
import { ConversationList } from '../../../vendor/chat/list';
import { type Panel, panelOf, panelUrl, SidePanel } from '../../../vendor/chat/panels';
import { useChatEvents, usePresence, useSubscribed } from '../../../vendor/chat/realtime';
import { StartConversation } from '../../../vendor/chat/start';
import {
    type ChatEvent,
    type ChatState,
    byKey,
    completed,
    isAbridged,
    isOutdated,
    nextEnd,
    opening,
    reduce,
    shown,
    Store,
} from '../../../vendor/chat/state';
import { StatusSetting } from '../../../vendor/chat/status';

/** The longest a page waits at once for a status to end; a timer of the browser runs out after about 24 days. */
const A_DAY_MS = 86_400_000;

/** How long the page takes a conversation it found in the archive to stay there, without asking again. */
const ARCHIVE_KEPT_MS = 300_000;

/** How many pages of missed messages the page reads; after more, the conversation starts again from its newest page. */
const MOST_PAGES_MISSED = 10;

// Back and Forward mount the page again, from the props its history kept, which are older than what the page heard
// since. Once a panel's address is left or opened that way, the page starts again from what it held.
let held: { base: string; opened: number | null; state: ChatState } | null = null;
let fromHistory = false;
if (typeof window !== 'undefined') {
    window.addEventListener('popstate', () => (fromHistory = true));
}

export default function Index({
    me,
    conversations,
    people,
    statuses,
    online: onlineNow,
    opened,
    base,
}: PageProps<'vendor/chat/Index'>) {
    const { t } = useTranslation();
    const api = useMemo(() => chatApi(base), [base]);
    const refused = useRefusalToast();
    const [state, dispatch] = useReducer(reduce, null, (): ChatState => {
        const kept =
            fromHistory && held?.base === base && held.opened === (opened?.conversation.id ?? null) ? held.state : null;
        fromHistory = false;
        return (
            kept ?? {
                me: me.member,
                rows: conversations,
                people: byKey([...people, ...(opened?.profiles ?? [])]),
                statuses: byKey(statuses),
                online: byKey(onlineNow),
                said: {},
                open: opening(opened),
                thread: null,
                queued: [],
            }
        );
    });
    const mounted = useRef({ conversations, people, statuses, onlineNow, opened });
    const { url } = usePage();
    const panel = useMemo(() => panelOf(url), [url]);
    const pushed = useRef(false);
    const archived = useRef(new Map<number, number>());

    useEffect(() => {
        held = { base, opened: state.open?.id ?? null, state };
    }, [state]);

    /** Opens `next` at its own address, so Back closes it; a panel open already gives way to it. */
    function showPanel(next: Panel) {
        const visit = { url: panelUrl(url, next), preserveState: true, preserveScroll: true };
        if (panel === null) {
            pushed.current = true;
            router.push(visit);
        } else {
            router.replace(visit);
        }
    }

    function closePanel() {
        if (pushed.current) {
            pushed.current = false;
            window.history.back();
        } else {
            router.replace({ url: panelUrl(url, null), preserveState: true, preserveScroll: true });
        }
    }
    const [q, setQ] = useState('');
    const online = useMemo(() => new Set(Object.keys(state.online)), [state.online]);
    const beatNow = usePresence(api, refused);

    // The props the page mounted with are its state already; these take only what a visit or a reload brings later.
    useEffect(() => {
        if (conversations !== mounted.current.conversations) {
            dispatch({ type: 'rows', rows: conversations });
        }
    }, [conversations]);
    useEffect(() => {
        if (people !== mounted.current.people) {
            dispatch({ type: 'profiles', profiles: people });
        }
    }, [people]);
    useEffect(() => {
        if (statuses !== mounted.current.statuses) {
            dispatch({ type: 'statuses', statuses });
        }
    }, [statuses]);
    useEffect(() => {
        if (onlineNow !== mounted.current.onlineNow) {
            dispatch({ type: 'online', online: onlineNow });
        }
    }, [onlineNow]);
    useEffect(() => {
        const end = nextEnd({ statuses: state.statuses, online: state.online });
        if (end === null) {
            return;
        }
        const ending = window.setTimeout(
            () => dispatch({ type: 'ended', now: Date.now() }),
            Math.min(Math.max(0, end - Date.now()), A_DAY_MS),
        );
        return () => window.clearTimeout(ending);
    }, [state.statuses, state.online]);
    useEffect(() => {
        if (opened === mounted.current.opened) {
            return;
        }
        dispatch({ type: 'opened', opened });
        if (opened) {
            dispatch({ type: 'profiles', profiles: opened.profiles });
            // The channel may have brought a message after the server read the conversation for this visit.
            const newest = opened.messages.messages.at(-1)?.id ?? 0;
            const heard = state.rows.find((row) => row.conversation.id === opened.conversation.id)?.last_message;
            if (heard && heard.id > newest) {
                missed(opened.conversation.id, newest).catch(refused);
            }
        }
    }, [opened]);

    const reachable = useReachable();
    const keeping = useKeeping({ me: me.member, api, state, opened, dispatch, t });
    useOutbox(me.member, keeping.owned, api, dispatch, t);
    const unsent = useMemo(() => {
        const counted: Record<number, number> = {};
        state.queued.forEach(({ conversation }) => (counted[conversation] = (counted[conversation] ?? 0) + 1));
        return counted;
    }, [state.queued]);

    function heard(event: ChatEvent) {
        if (isAbridged(event)) {
            completed(api, state, event)
                .then((whole) => whole && apply(whole))
                .catch(refused);
        } else {
            apply(event);
        }
    }

    function apply(event: ChatEvent) {
        dispatch({ type: 'event', event, now: Date.now() });
        keeping.heard(event);
        switch (event.name) {
            case 'MessageSent': {
                const { conversation_id, message } = event.payload;
                if (!state.rows.some((row) => row.conversation.id === conversation_id)) {
                    list(conversation_id, shown(message, event.payload.document));
                } else if (message.author && !state.people[memberKey(message.author)]) {
                    api.shown(conversation_id)
                        .then(({ profiles }) => dispatch({ type: 'profiles', profiles }))
                        .catch(refused);
                }
                break;
            }
            case 'PresenceChanged':
                // Another of the reader's pages said goodbye: this one says they are still there once it is seen.
                if (
                    event.payload.until === null &&
                    sameMember(event.payload.member, me.member) &&
                    !isOutdated(state, event.payload)
                ) {
                    beatNow();
                }
                break;
            case 'ConversationDeleted':
                if (state.open?.id === event.payload.conversation_id) {
                    router.visit(base);
                }
                break;
            case 'ConversationUnarchived':
                router.reload({ only: ['conversations'] });
                break;
            case 'MembersChanged': {
                const { conversation_id, removed, added } = event.payload;
                if (removed.some((member) => sameMember(member, me.member)) && state.open?.id === conversation_id) {
                    router.visit(base);
                } else if (added.length > 0) {
                    router.reload({ only: ['conversations', 'people', 'statuses', 'online'] });
                }
                break;
            }
            default:
                break;
        }
    }

    /**
     * Puts a conversation the list doesn't show yet at its top, with `message` as its newest: one request for the
     * conversation, and none for a while for one in the archive, which stays there. Taking it out of the archive
     * elsewhere tells this page nothing, so it asks again after the while, and after a reconnect.
     */
    function list(id: number, message: ChatShownMessage) {
        if (Date.now() - (archived.current.get(id) ?? -Infinity) < ARCHIVE_KEPT_MS) {
            return;
        }
        api.shown(id)
            .then(({ conversation, membership, members, profiles, context_link }) => {
                if (membership.archived_at !== null) {
                    archived.current.set(id, Date.now());
                    return;
                }
                dispatch({ type: 'profiles', profiles });
                const counterpart =
                    conversation.kind === 'direct'
                        ? (members.find((member) => !sameMember(member, me.member)) ?? null)
                        : null;
                dispatch({
                    type: 'listed',
                    row: { conversation, membership, last_message: message, counterpart, context_link },
                });
            })
            .catch(refused);
    }

    useChatEvents(me.member, heard);
    useSubscribed(me.member, () => {
        archived.current.clear();
        router.reload({ only: ['conversations', 'people', 'statuses', 'online'] });
        caughtUp().catch(refused);
    });

    /**
     * What the open conversation and thread missed while the page didn't listen, read after the last message
     * the server brought it up to, so the thread and the older messages read stay open.
     */
    async function caughtUp() {
        const { open, thread } = state;
        if (open) {
            await missed(open.id, open.completeUpTo);
        }
        if (thread) {
            const missed = await api.thread(thread.root.id);
            missed.replies.messages.forEach((message) => dispatch({ type: 'sent', message }));
        }
    }

    /** Brings the messages of `conversation` after the message `after` to the page, page by page. */
    async function missed(conversation: number, after: number) {
        for (let read = 0; read < MOST_PAGES_MISSED; read++) {
            const { messages, has_more } = await api.after(conversation, after);
            dispatch({ type: 'caught up', conversation, messages });
            if (!has_more) {
                return;
            }
            after = messages.at(-1)?.id ?? after;
        }
        dispatch({ type: 'newest', conversation, page: await api.newest(conversation) });
    }

    const store = useMemo(() => ({ state, dispatch, abilities: me.abilities }), [state, me.abilities]);

    return (
        <Api.Provider value={api}>
            <Store.Provider value={store}>
                <div className="flex flex-col gap-4">
                    <PageHeader
                        title={t('chat.title')}
                        actions={
                            // On a phone an open conversation takes the screen; its back link leads to these.
                            <div className={`flex-wrap items-center gap-2 ${state.open ? 'hidden md:flex' : 'flex'}`}>
                                <form
                                    role="search"
                                    className="flex w-full gap-2 sm:w-auto"
                                    onSubmit={(event) => {
                                        event.preventDefault();
                                        if (q.trim() !== '') {
                                            showPanel({ kind: 'search', q: q.trim() });
                                        }
                                    }}
                                >
                                    <Input
                                        type="search"
                                        aria-label={t('chat.search.label')}
                                        placeholder={t('chat.search.placeholder')}
                                        value={q}
                                        onChange={(event) => setQ(event.target.value)}
                                    />
                                    <Button type="submit" variant="outline">
                                        {t('chat.search.submit')}
                                    </Button>
                                </form>
                                <Button
                                    type="button"
                                    variant="outline"
                                    onClick={() => showPanel({ kind: 'bookmarks' })}
                                >
                                    {t('chat.panels.bookmarks')}
                                </Button>
                                {me.abilities.includes('export') && (
                                    <Button asChild variant="outline">
                                        <a
                                            href={api.exportUrl}
                                            download
                                            onClick={() => toast('success', 'chat.toasts.export_started')}
                                        >
                                            {t('chat.export')}
                                        </a>
                                    </Button>
                                )}
                                <StatusSetting status={state.statuses[memberKey(me.member)]} />
                                <StartConversation />
                            </div>
                        }
                    />
                    {!reachable && (
                        <p role="status" className="rounded-md border bg-muted px-3 py-2 text-sm text-muted-foreground">
                            {t('chat.offline.banner')}
                        </p>
                    )}
                    <div
                        className={`grid min-h-[28rem] grid-cols-[minmax(0,1fr)] overflow-hidden rounded-lg border md:h-[calc(100dvh-14rem)] md:grid-cols-[18rem_minmax(0,1fr)] xl:grid-cols-[22rem_minmax(0,1fr)] ${state.open ? 'h-[calc(100dvh-11rem)]' : ''}`}
                    >
                        <div className={`min-h-0 flex-col border-r ${state.open ? 'hidden md:flex' : 'flex'}`}>
                            <ConversationList
                                rows={state.rows}
                                people={state.people}
                                statuses={state.statuses}
                                online={online}
                                opened={state.open?.id ?? null}
                                unsent={unsent}
                            />
                        </div>
                        <div className={`min-h-0 flex-col ${state.open ? 'flex' : 'hidden md:flex'}`}>
                            {opened && state.open ? (
                                <History
                                    key={opened.conversation.id}
                                    opened={opened}
                                    online={online}
                                    onPanel={showPanel}
                                />
                            ) : (
                                <Empty>
                                    <EmptyHeader>
                                        <EmptyTitle>{t('chat.none_open')}</EmptyTitle>
                                        <EmptyDescription>{t('chat.none_open_description')}</EmptyDescription>
                                    </EmptyHeader>
                                </Empty>
                            )}
                        </div>
                    </div>
                </div>
                <SidePanel panel={panel} onClose={closePanel} />
            </Store.Provider>
        </Api.Provider>
    );
}
