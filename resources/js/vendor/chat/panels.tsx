import { Link } from '@inertiajs/react';
import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';

import { Button } from '@/components/ui/button';
import { Empty, EmptyHeader, EmptyTitle } from '@/components/ui/empty';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '@/components/ui/sheet';
import { type ChatShownMessage } from '@/wayfinder/pages';

import { type ChatFound } from './answers';
import { toast, useApi } from './api';
import { Composer } from './composer';
import { QueuedMessages } from './queued';
import { MessageDocument } from './document';
import { useRefusalToast, useTranslation } from './i18n';
import { MessageItem } from './message';
import { AgentBadge, useMentionNames, useNames } from './people';
import { useChat } from './state';

/** What the side panel shows. */
export type Panel =
    | { kind: 'thread'; root: number }
    | { kind: 'pins' }
    | { kind: 'bookmarks' }
    | { kind: 'search'; q: string };

/** The panel the address names: `?thread=12`, `?panel=pins`, `?panel=bookmarks` or `?panel=search&q=…`. */
export function panelOf(url: string): Panel | null {
    const query = new URL(url, 'http://localhost').searchParams;
    const root = Number(query.get('thread'));
    if (Number.isSafeInteger(root) && root > 0) {
        return { kind: 'thread', root };
    }
    const q = query.get('q')?.trim() ?? '';
    switch (query.get('panel')) {
        case 'pins':
            return { kind: 'pins' };
        case 'bookmarks':
            return { kind: 'bookmarks' };
        case 'search':
            return q === '' ? null : { kind: 'search', q };
        default:
            return null;
    }
}

/** `url` with the address of `panel`, or without a panel's. */
export function panelUrl(url: string, panel: Panel | null): string {
    const address = new URL(url, 'http://localhost');
    for (const name of ['thread', 'panel', 'q']) {
        address.searchParams.delete(name);
    }
    if (panel?.kind === 'thread') {
        address.searchParams.set('thread', String(panel.root));
    } else if (panel) {
        address.searchParams.set('panel', panel.kind);
        if (panel.kind === 'search') {
            address.searchParams.set('q', panel.q);
        }
    }
    return `${address.pathname}${address.search}${address.hash}`;
}

type Listing = 'pins' | 'bookmarks' | 'search';

function Found({
    listing,
    messages,
    empty,
    onTakenOut,
}: {
    listing: Listing;
    messages: ChatShownMessage[] | null;
    empty: string;
    onTakenOut: (id: number) => void;
}) {
    const { t, tc } = useTranslation();
    const api = useApi();
    const { state, dispatch } = useChat();
    const nameOf = useNames(state.people);
    const mentionedIn = useMentionNames(state.people);
    const refused = useRefusalToast();

    if (messages === null) {
        return <p className="p-4 text-sm text-muted-foreground">{t('chat.loading')}</p>;
    }
    if (messages.length === 0) {
        return (
            <Empty>
                <EmptyHeader>
                    <EmptyTitle>{empty}</EmptyTitle>
                </EmptyHeader>
            </Empty>
        );
    }
    return (
        <ul className="grid gap-3 p-4">
            {messages.map((message) => (
                <li key={message.id} className="grid gap-1 rounded-md border p-3">
                    <span className="flex items-center gap-2 text-sm font-medium">
                        <bdi>{nameOf(message.author)}</bdi>
                        <AgentBadge member={message.author} />
                    </span>
                    {message.document ? (
                        <MessageDocument document={message.document} nameOf={mentionedIn(message)} />
                    ) : (
                        <p className="text-sm text-muted-foreground">
                            {tc('chat.list.files', message.attachments.length)}
                        </p>
                    )}
                    <div className="flex flex-wrap gap-2">
                        <Link
                            href={api.conversationUrl(message.conversation_id)}
                            className="text-sm text-primary underline underline-offset-4"
                        >
                            {t('chat.panels.open')}
                        </Link>
                        {state.open?.pins?.includes(message.id) && (
                            <Button
                                type="button"
                                variant="link"
                                size="sm"
                                className="h-auto px-0"
                                onClick={() =>
                                    api
                                        .pin(message.id, false)
                                        .then(() => {
                                            dispatch({ type: 'pinned', message: message.id, on: false });
                                            toast('success', 'chat.toasts.unpinned');
                                            if (listing === 'pins') {
                                                onTakenOut(message.id);
                                            }
                                        })
                                        .catch(refused)
                                }
                            >
                                {t('chat.message.unpin')}
                            </Button>
                        )}
                        {listing === 'bookmarks' && (
                            <Button
                                type="button"
                                variant="link"
                                size="sm"
                                className="h-auto px-0"
                                onClick={() =>
                                    api
                                        .bookmark(message.id, false)
                                        .then(() => {
                                            toast('success', 'chat.toasts.unbookmarked');
                                            onTakenOut(message.id);
                                        })
                                        .catch(refused)
                                }
                            >
                                {t('chat.message.unbookmark')}
                            </Button>
                        )}
                    </div>
                </li>
            ))}
        </ul>
    );
}

/** A thread, which closes itself when it can't be read, such as a stranger's opened from its address. */
function Thread({ rootId, onGone }: { rootId: number; onGone: () => void }) {
    const { t } = useTranslation();
    const api = useApi();
    const { state, dispatch } = useChat();
    const refused = useRefusalToast();
    const [loading, setLoading] = useState(false);
    const gone = useRef(onGone);
    useEffect(() => {
        gone.current = onGone;
    });

    useEffect(() => {
        let shown = true;
        api.thread(rootId)
            .then((thread) => shown && dispatch({ type: 'thread', thread }))
            .catch((error: unknown) => {
                if (shown) {
                    refused(error);
                    gone.current();
                }
            });
        return () => {
            shown = false;
            dispatch({ type: 'thread', thread: null });
        };
    }, [rootId]);

    const thread = state.thread?.root.id === rootId ? state.thread : null;
    // Opened from its address, the root shows once the thread is read; opened from a message on the page, at once.
    const root = thread?.root ?? state.open?.messages.find((message) => message.id === rootId);
    if (!root) {
        return null;
    }

    function earlier(before: number) {
        setLoading(true);
        api.thread(rootId, before)
            .then(({ replies }) => dispatch({ type: 'earlier replies', root: rootId, replies }))
            .catch(refused)
            .finally(() => setLoading(false));
    }

    return (
        <div className="flex min-h-0 flex-1 flex-col">
            <ol className="min-h-0 flex-1 overflow-y-auto p-2" aria-label={t('chat.thread.label')}>
                <MessageItem message={root} inThread />
                {thread?.replies.has_more && thread.replies.messages[0] && (
                    <li className="flex justify-center p-2">
                        <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            disabled={loading}
                            onClick={() => earlier(thread.replies.messages[0]!.id)}
                        >
                            {t('chat.thread.earlier')}
                        </Button>
                    </li>
                )}
                {thread?.replies.messages.map((reply) => (
                    <MessageItem key={reply.id} message={reply} inThread />
                ))}
            </ol>
            <QueuedMessages conversation={root.conversation_id} threadRoot={root.id} />
            {!state.open?.archivedAt && (
                <Composer
                    conversation={root.conversation_id}
                    threadRoot={root.id}
                    onSent={(message) => dispatch({ type: 'sent', message })}
                />
            )}
        </div>
    );
}

function Listed({
    listing,
    load,
    empty,
}: {
    listing: Listing;
    load: () => Promise<ChatShownMessage[]>;
    empty: string;
}) {
    const [messages, setMessages] = useState<ChatShownMessage[] | null>(null);
    const refused = useRefusalToast();

    useEffect(() => {
        setMessages(null);
        load()
            .then(setMessages)
            .catch((error: unknown) => {
                setMessages([]);
                refused(error);
            });
    }, [load]);

    return (
        <Found
            listing={listing}
            messages={messages}
            empty={empty}
            onTakenOut={(id) => setMessages((listed) => listed?.filter((message) => message.id !== id) ?? null)}
        />
    );
}

export function SidePanel({ panel, onClose }: { panel: Panel | null; onClose: () => void }) {
    const { t } = useTranslation();
    const api = useApi();
    const { state, dispatch } = useChat();
    const open = state.open?.id ?? null;

    const load = useMemo(() => {
        const withAuthors = (found: Promise<ChatFound>) =>
            found.then(({ authors, messages }) => {
                dispatch({ type: 'profiles', profiles: authors });
                return messages;
            });
        switch (panel?.kind) {
            case 'pins':
                return open === null ? null : () => api.pins(open);
            case 'bookmarks':
                return () => withAuthors(api.bookmarks());
            case 'search': {
                const q = panel.q;
                return () => withAuthors(api.search(q));
            }
            default:
                return null;
        }
    }, [panel, open]);

    let title = '';
    let description: string | undefined;
    let body: ReactNode = null;
    switch (panel?.kind) {
        case 'thread':
            title = t('chat.thread.title');
            body = <Thread rootId={panel.root} onGone={onClose} />;
            break;
        case 'pins':
            title = t('chat.panels.pins');
            body = load && <Listed listing="pins" load={load} empty={t('chat.panels.no_pins')} />;
            break;
        case 'bookmarks':
            title = t('chat.panels.bookmarks');
            body = load && <Listed listing="bookmarks" load={load} empty={t('chat.panels.no_bookmarks')} />;
            break;
        case 'search':
            title = t('chat.search.title');
            description = t('chat.search.for', { q: panel.q });
            body = load && <Listed listing="search" load={load} empty={t('chat.search.nothing')} />;
            break;
        case undefined:
            break;
    }

    return (
        <Sheet open={panel !== null} onOpenChange={(isOpen) => !isOpen && onClose()}>
            <SheetContent side="right" className="flex w-full flex-col gap-0 p-0 sm:w-[28rem]">
                <SheetHeader className="border-b">
                    <SheetTitle>{title}</SheetTitle>
                    <SheetDescription className={description ? undefined : 'sr-only'}>
                        {description ?? title}
                    </SheetDescription>
                </SheetHeader>
                {body}
            </SheetContent>
        </Sheet>
    );
}
