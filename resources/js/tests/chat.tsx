import { http, router, usePage } from '@inertiajs/react';
import { useEcho } from '@laravel/echo-react';
import { act, render } from '@testing-library/react';
import { vi } from 'vite-plus/test';

import {
    type ChatMember,
    type ChatOpened,
    type ChatProfiled,
    type ChatRow,
    type ChatShownMessage,
    type ChatOnline,
    type ChatStatused,
    type PageProps,
} from '@/wayfinder/pages';

import Index from '../pages/vendor/chat/Index';
import { type MessageKey, messages } from '../vendor/chat/i18n';
import { type ChatEvents } from '../vendor/chat/state';

export const ada: ChatMember = { kind: 'person', id: 1 };
export const grace: ChatMember = { kind: 'person', id: 2 };
export const alan: ChatMember = { kind: 'person', id: 3 };

export const people: ChatProfiled[] = [
    { member: ada, name: 'Ada Lovelace', avatar_url: null },
    { member: grace, name: 'Grace Hopper', avatar_url: null },
    { member: alan, name: 'Alan Turing', avatar_url: null },
];

const at = '2026-12-14T09:00:00Z';

/** A message of `author` in the conversation, with `text` as its only paragraph. */
export function message(id: number, author: ChatMember, text: string, conversation = 10): ChatShownMessage {
    return {
        id,
        conversation_id: conversation,
        author,
        kind: 'text',
        body: text,
        call: null,
        document: { blocks: [{ type: 'paragraph', content: [{ type: 'text', text }] }] },
        thread_root_id: null,
        thread_reply_count: 0,
        thread_last_reply_at: null,
        edited_at: null,
        deleted_at: null,
        client_ref: null,
        created_at: at,
        reactions: [],
        attachments: [],
        forgotten: [],
    };
}

/** The direct conversation `id` of Ada with `other`, its last message `last`. */
export function direct(id: number, other: ChatMember, last: ChatShownMessage | null, unread = 0): ChatRow {
    return {
        counterpart: other,
        conversation: {
            id,
            kind: 'direct',
            title: null,
            context: null,
            last_message_id: last?.id ?? null,
            last_activity_at: at,
            created_at: at,
            archived_at: null,
        },
        membership: {
            conversation_id: id,
            member: ada,
            role: 'member',
            notify: 'all',
            muted_until: null,
            last_read_message_id: null,
            unread_count: unread,
            unread_replies: 0,
            unread_mentions: 0,
            is_pinned: false,
            archived_at: null,
            draft: null,
            joined_at: at,
        },
        last_message: last,
        context_link: null,
    };
}

/** The row `row` opened, with `shown` as its newest messages. */
export function opened(row: ChatRow, shown: ChatShownMessage[], hasMore = false): ChatOpened {
    return {
        ...row,
        messages: { messages: shown, has_more: hasMore },
        profiles: people,
        members: [ada, row.counterpart ?? grace],
    };
}

/** The text of `key` in `locale`, with its placeholders replaced. */
export function words(locale: string) {
    return (key: MessageKey, replace: Record<string, string | number> = {}) =>
        Object.entries(replace).reduce(
            (text, [name, value]) => text.replaceAll(`:${name}`, String(value)),
            messages[locale][key],
        );
}

type Answer = { status?: number; body?: unknown };
type Request = { method: string; url: string; data?: unknown };

/**
 * Answers the chat's requests with `answer`, which gets each request and returns its status and JSON body, or a promise
 * of them for an answer that comes late; a request it returns nothing for is answered with `204`, and the pins of a
 * conversation with none. Without a network nothing is answered. The calls are kept for the test to look at.
 */
export function server(
    answer: (request: Request) => Answer | undefined | Promise<Answer | undefined> = () => undefined,
) {
    const request = vi.fn(async (config: Request) => {
        if (!navigator.onLine) {
            throw Object.assign(new Error('Network Error'), { response: undefined });
        }
        const { status = 200, body = null } =
            (await answer(config)) ?? (config.url.endsWith('/pins') ? { body: [] } : { status: 204 });
        const data = body === null ? '' : JSON.stringify(body);
        if (status >= 400) {
            throw Object.assign(new Error(`HTTP ${status}`), { response: { status, data, headers: {} } });
        }
        return { status, data, headers: {} };
    });
    vi.spyOn(http, 'getClient').mockReturnValue({ request } as unknown as ReturnType<typeof http.getClient>);
    return request;
}

/** Plays the server's part on the reader's own channel: `emit` hands an event to the page's listener. */
export function channel() {
    return {
        emit<Name extends keyof ChatEvents>(name: Name, payload: ChatEvents[Name]) {
            const listener = vi
                .mocked(useEcho)
                .mock.calls.filter(([, event]) => event === `.${name}`)
                .at(-1)?.[2] as ((payload: ChatEvents[Name]) => void) | undefined;
            if (!listener) {
                throw new Error(`nothing listens for ${name}`);
            }
            act(() => listener(payload));
        },
    };
}

export type Props = PageProps<'vendor/chat/Index'>;

/**
 * The chat's page in `locale` at `url`, with the props an application hands it, in a browser at `opened`: another
 * address only when the page isn't the server's answer to it, as the service worker's copy of the list. A visit on the
 * client, such as opening a panel at its address, changes the address the page reads and keeps its props.
 */
export function show(locale: string, props: Partial<Props> = {}, url = '/chat') {
    let address = url;
    window.history.replaceState(null, '', url);
    vi.mocked(usePage).mockImplementation(
        () => ({ url: address, props: { locale, errors: {} } }) as unknown as ReturnType<typeof usePage>,
    );
    let all: Props = {
        me: { member: ada, abilities: [] },
        conversations: [],
        people,
        statuses: [] as ChatStatused[],
        online: [] as ChatOnline[],
        opened: null,
        base: '/chat',
        ...props,
    };
    const page = render(<Index {...all} />);
    const goTo = ({ url: next, props: change }: Parameters<typeof router.push>[0]) => {
        address = next ?? address;
        all = { ...all, ...((typeof change === 'function' ? change(all, {}) : change) as Partial<Props>) };
        page.rerender(<Index {...all} />);
    };
    vi.spyOn(router, 'push').mockImplementation(goTo);
    vi.spyOn(router, 'replace').mockImplementation(goTo);
    return {
        ...page,
        address: () => address,
        visit: (more: Partial<Props>) => {
            all = { ...all, ...more };
            page.rerender(<Index {...all} />);
        },
    };
}

/** The browser loses its network, or gets it back, and says so as a browser does. */
export function network(on: boolean) {
    Object.defineProperty(navigator, 'onLine', { configurable: true, value: on });
    act(() => {
        window.dispatchEvent(new Event(on ? 'online' : 'offline'));
    });
}
