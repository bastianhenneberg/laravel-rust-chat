import { Link } from '@inertiajs/react';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';

import { Button } from '@/components/ui/button';
import { Empty, EmptyDescription, EmptyHeader, EmptyTitle } from '@/components/ui/empty';
import { type ChatOpened } from '@/wayfinder/pages';

import { memberKey, sameMember, useApi } from './api';
import { useReachable } from './connection';
import { Composer } from './composer';
import { useRefusalToast, useTranslation } from './i18n';
import { ArrowLeftIcon, PinIcon } from './icons';
import { useTitle } from './list';
import { AgentBadge } from './people';
import { ManageConversation } from './manage';
import { MessageItem } from './message';
import { QueuedMessages } from './queued';
import { useChatSlots } from './slots';
import { useChat } from './state';
import { StatusDot, shownAvailability } from './status';

function useNow(running: boolean): number {
    const [now, setNow] = useState(() => Date.now());
    useEffect(() => {
        if (!running) {
            return;
        }
        const tick = window.setInterval(() => setNow(Date.now()), 1000);
        return () => window.clearInterval(tick);
    }, [running]);
    return now;
}

/**
 * The conversation open on the page: its messages, the older ones on request, and where to write. `embedded` in a page
 * of the application's own, it leaves out what belongs to the chat's page: the way back, the pins and managing it.
 */
export function History({
    opened,
    online,
    onPanel,
    embedded = false,
}: {
    opened: ChatOpened;
    online: Set<string>;
    onPanel: (panel: { kind: 'thread'; root: number } | { kind: 'pins' }) => void;
    embedded?: boolean;
}) {
    const { t, tc } = useTranslation();
    const api = useApi();
    const refused = useRefusalToast();
    const { state, dispatch } = useChat();
    const { conversationActions, callBack } = useChatSlots();
    const titleOf = useTitle(state.people);
    const open = state.open;
    const [loading, setLoading] = useState(false);
    const scroller = useRef<HTMLDivElement>(null);
    // Measured before a message arrives: a long one would put the bottom out of reach after it.
    const atBottom = useRef(true);
    const read = useRef(opened.membership.last_read_message_id ?? 0);
    const id = opened.conversation.id;
    const counterpart =
        opened.conversation.kind === 'direct'
            ? (opened.members.find((member) => !sameMember(member, state.me)) ?? null)
            : null;
    const row = state.rows.find((known) => known.conversation.id === id);
    const title = titleOf({ conversation: opened.conversation, counterpart, context_link: opened.context_link });
    const contextNamesIt = opened.conversation.title === null;
    const messages = open?.messages ?? [];
    const last = messages.at(-1)?.id ?? 0;
    const typing = Object.entries(open?.typing ?? {});
    const now = useNow(typing.length > 0);
    const typingNow = typing
        .filter(([, until]) => until > now)
        .map(([key]) => state.people[key]?.name ?? t('chat.someone'));

    useEffect(() => {
        if (embedded) {
            return;
        }
        api.pins(id)
            .then((pins) => dispatch({ type: 'pins', conversation: id, ids: pins.map((pin) => pin.id) }))
            .catch((error: unknown) => {
                dispatch({ type: 'pins', conversation: id, ids: [] });
                refused(error);
            });
    }, [id]);

    useEffect(() => {
        function readUpToLast() {
            if (last > read.current && document.visibilityState === 'visible') {
                const before = read.current;
                read.current = last;
                api.read(id, last)
                    .then(() => dispatch({ type: 'read', conversation: id }))
                    .catch((error: unknown) => {
                        read.current = before;
                        refused(error);
                    });
            }
        }
        readUpToLast();
        document.addEventListener('visibilitychange', readUpToLast);
        return () => document.removeEventListener('visibilitychange', readUpToLast);
    }, [last]);

    // What the page catches up may come before the newest message, the reader's own sent while it didn't listen.
    useLayoutEffect(() => {
        const list = scroller.current;
        if (list && atBottom.current) {
            list.scrollTop = list.scrollHeight;
        }
    }, [last, open?.completeUpTo]);

    // A list that isn't shown has no height to scroll, such as the chat of a meeting's room before it is opened: it
    // goes to the end once it is shown, unless the reader had scrolled up.
    useEffect(() => {
        const list = scroller.current;
        if (!list) {
            return;
        }
        const resized = new ResizeObserver(() => {
            if (atBottom.current) {
                list.scrollTop = list.scrollHeight;
            }
        });
        resized.observe(list);
        return () => resized.disconnect();
    }, []);

    useLayoutEffect(() => {
        const list = scroller.current;
        if (list) {
            list.scrollTop = list.scrollHeight;
        }
    }, [id]);

    async function older() {
        const first = messages[0];
        if (!first) {
            return;
        }
        setLoading(true);
        try {
            const page = await api.older(id, first.id);
            dispatch({
                type: 'older',
                conversation: id,
                before: first.id,
                messages: page.messages,
                hasMore: page.has_more,
            });
        } catch (error) {
            refused(error);
        } finally {
            setLoading(false);
        }
    }

    const counterpartKey = counterpart ? memberKey(counterpart) : null;
    // Without the server, whether they are there now is unknown: the header claims nothing.
    const presenceKnown = useReachable();

    return (
        <section aria-label={title} className="flex min-h-0 flex-1 flex-col">
            <header className="flex items-center gap-2 border-b p-3">
                {/* On a phone the conversation takes the screen: the arrow leads back, and the name keeps the line. */}
                {!embedded && (
                    <Button asChild variant="ghost" size="icon" className="shrink-0 md:hidden">
                        <Link href={api.base} aria-label={t('chat.back')}>
                            <ArrowLeftIcon />
                        </Link>
                    </Button>
                )}
                {counterpartKey && presenceKnown && (
                    <StatusDot
                        availability={shownAvailability(state.statuses[counterpartKey], online.has(counterpartKey))}
                    />
                )}
                <div className="grid min-w-0 flex-1">
                    <div className="flex min-w-0 items-center gap-2">
                        <h2 className="truncate font-semibold">
                            {contextNamesIt && opened.context_link ? (
                                <a href={opened.context_link.href} className="underline-offset-4 hover:underline">
                                    <bdi>{title}</bdi>
                                </a>
                            ) : (
                                <bdi>{title}</bdi>
                            )}
                        </h2>
                        <AgentBadge member={counterpart} />
                    </div>
                    {counterpartKey && state.statuses[counterpartKey]?.note ? (
                        <span className="truncate text-sm text-muted-foreground">
                            <bdi>{state.statuses[counterpartKey].note}</bdi>
                        </span>
                    ) : opened.context_link && !contextNamesIt ? (
                        <a
                            href={opened.context_link.href}
                            className="truncate text-sm text-muted-foreground underline underline-offset-4"
                        >
                            <bdi>{opened.context_link.title}</bdi>
                        </a>
                    ) : opened.conversation.kind !== 'direct' ? (
                        <span className="text-sm text-muted-foreground">
                            {tc('chat.members', opened.members.length)}
                        </span>
                    ) : null}
                </div>
                {!embedded && (
                    <>
                        {conversationActions?.(opened.conversation)}
                        <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            className="shrink-0"
                            onClick={() => onPanel({ kind: 'pins' })}
                        >
                            <PinIcon />
                            <span className="sr-only sm:not-sr-only">{t('chat.panels.pins')}</span>
                            {open?.pins && open.pins.length > 0 ? ` (${open.pins.length})` : ''}
                        </Button>
                        <ManageConversation opened={opened} />
                    </>
                )}
            </header>
            <div
                ref={scroller}
                className="min-h-0 flex-1 overflow-y-auto p-2"
                onScroll={(event) => {
                    const list = event.currentTarget;
                    // The last scroll of a list closed meanwhile comes once it has no height: that says nothing.
                    if (list.clientHeight > 0) {
                        atBottom.current = list.scrollHeight - list.scrollTop - list.clientHeight < 200;
                    }
                }}
            >
                {open?.hasMore && (
                    <div className="flex justify-center p-2">
                        <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            disabled={loading}
                            onClick={() => void older()}
                        >
                            {t('chat.history.older')}
                        </Button>
                    </div>
                )}
                {messages.length === 0 && !state.queued.some((message) => message.conversation === id) ? (
                    <Empty>
                        <EmptyHeader>
                            <EmptyTitle>{t('chat.history.empty')}</EmptyTitle>
                            <EmptyDescription>{t('chat.history.empty_description', { name: title })}</EmptyDescription>
                        </EmptyHeader>
                    </Empty>
                ) : (
                    <ol aria-label={t('chat.history.label')} className="grid gap-1">
                        {messages.map((message) => (
                            <MessageItem
                                key={message.id}
                                message={message}
                                onThread={(root) => onPanel({ kind: 'thread', root: root.id })}
                                callBack={embedded ? undefined : callBack?.(opened.conversation)}
                            />
                        ))}
                    </ol>
                )}
                <QueuedMessages conversation={id} />
            </div>
            <p aria-live="polite" className="min-h-6 px-4 text-sm text-muted-foreground">
                {typingNow.length > 0 && t('chat.typing', { names: typingNow.join(', ') })}
            </p>
            {open?.archivedAt ? (
                <p className="border-t p-4 text-center text-sm text-muted-foreground">{t('chat.manage.archived')}</p>
            ) : (
                <Composer
                    key={id}
                    conversation={id}
                    draft={row?.membership.draft ?? opened.membership.draft}
                    onSent={(message) => dispatch({ type: 'sent', message })}
                />
            )}
        </section>
    );
}
