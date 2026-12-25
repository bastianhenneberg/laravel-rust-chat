import { http, router } from '@inertiajs/react';
import { createContext, useContext } from 'react';

import {
    type ChatConversation,
    type ChatMember,
    type ChatOpened,
    type ChatProfiled,
    type ChatShownMessage,
    type ChatShownMessages,
    type ChatStatused,
} from '@/wayfinder/pages';

import { type ChatFound, type ChatShownThread } from './answers';
import { answered } from './connection';
import { type ToastKey } from './toasts';

// The chat's requests from its page: JSON to and from the chat's routes through Inertia's HTTP client, which sends the
// session's XSRF token. A change comes back on the page's own channel too; the page applies each change so that
// hearing it a second time changes nothing.

/** A request the server refused: its status and, for input that didn't pass, the message under each field. */
export class ChatRefusal extends Error {
    constructor(
        readonly status: number,
        readonly errors: Record<string, string[]>,
        message: string,
    ) {
        super(message);
    }
}

type Method = 'get' | 'post' | 'put' | 'delete';

async function request<T>(method: Method, url: string, data?: unknown): Promise<T> {
    try {
        const response = await http.getClient().request({
            method,
            url,
            data,
            headers: { Accept: 'application/json' },
        });
        answered(response.status);
        return (response.data ? JSON.parse(response.data) : null) as T;
    } catch (error) {
        const refused = refusal(error);
        answered(refused.status);
        throw refused;
    }
}

/**
 * A request that outlives the page, for its goodbye when it is closed: Inertia's client can't keep one alive, so it
 * sends the XSRF token itself, from the cookie Inertia reads it from.
 */
function lastRequest(method: Method, url: string) {
    const token = document.cookie.match(/(?:^|;\s*)XSRF-TOKEN=([^;]*)/)?.[1];
    void fetch(url, {
        method,
        keepalive: true,
        headers: { Accept: 'application/json', ...(token ? { 'X-XSRF-TOKEN': decodeURIComponent(token) } : {}) },
        // Nobody is left to tell when it fails: who hears of the member lets them go when their time runs out.
    }).catch(() => undefined);
}

function refusal(error: unknown): ChatRefusal {
    const response = (error as { response?: { status: number; data: string } }).response;
    if (!response) {
        return new ChatRefusal(0, {}, '');
    }
    let body: { message?: string; errors?: Record<string, string[]> } = {};
    try {
        body = JSON.parse(response.data);
    } catch {
        body = {};
    }
    return new ChatRefusal(response.status, body.errors ?? {}, body.message ?? '');
}

/** `p:12` or `a:3`, as the routes name a member. */
export function memberKey(member: ChatMember): string {
    return `${member.kind === 'person' ? 'p' : 'a'}:${member.id}`;
}

export function sameMember(one: ChatMember | null | undefined, other: ChatMember | null | undefined): boolean {
    return !!one && !!other && one.kind === other.kind && one.id === other.id;
}

/** The chat's routes under `base`, where the application mounts them. */
export function chatApi(base: string) {
    const conversation = (id: number) => `${base}/conversations/${id}`;
    const message = (id: number) => `${base}/messages/${id}`;

    return {
        base,
        conversationUrl: conversation,
        attachmentUrl: (id: number) => `${base}/attachments/${id}`,
        older: (id: number, before: number) =>
            request<ChatShownMessages>('get', `${conversation(id)}/messages?before=${before}`),
        newest: (id: number) => request<ChatShownMessages>('get', `${conversation(id)}/messages`),
        after: (id: number, after: number) =>
            request<ChatShownMessages>('get', `${conversation(id)}/messages?after=${after}`),
        send: (id: number, data: FormData | Record<string, unknown>) =>
            request<ChatShownMessage>('post', `${conversation(id)}/messages`, data),
        edit: (id: number, body: string) => request<ChatShownMessage>('put', message(id), { body }),
        remove: (id: number) => request<null>('delete', message(id)),
        thread: (id: number, before?: number) =>
            request<ChatShownThread>('get', `${message(id)}/thread${before ? `?before=${before}` : ''}`),
        react: (id: number, emoji: string, on: boolean) =>
            request<null>(on ? 'put' : 'delete', `${message(id)}/reactions/${encodeURIComponent(emoji)}`),
        pin: (id: number, on: boolean) => request<null>(on ? 'put' : 'delete', `${message(id)}/pin`),
        bookmark: (id: number, on: boolean) => request<null>(on ? 'put' : 'delete', `${message(id)}/bookmark`),
        pins: (id: number) => request<ChatShownMessage[]>('get', `${conversation(id)}/pins`),
        bookmarks: () => request<ChatFound>('get', `${base}/bookmarks`),
        search: (q: string) => request<ChatFound>('get', `${base}/search?q=${encodeURIComponent(q)}`),
        people: (q: string) => request<ChatProfiled[]>('get', `${base}/people?q=${encodeURIComponent(q)}`),
        shown: (id: number) => request<Omit<ChatOpened, 'messages'>>('get', conversation(id)),
        archive: (id: number, on: boolean) =>
            request<ChatConversation>(on ? 'put' : 'delete', `${conversation(id)}/archive`),
        destroy: (id: number) => request<null>('delete', conversation(id)),
        exportUrl: `${base}/export`,
        draft: (id: number, draft: string | null) => request<null>('put', `${conversation(id)}/draft`, { draft }),
        read: (id: number, upTo: number) => request<unknown>('put', `${conversation(id)}/read`, { up_to: upTo }),
        typing: (id: number) => request<null>('post', `${conversation(id)}/typing`),
        beat: () => request<null>('put', `${base}/presence`),
        leave: () => lastRequest('delete', `${base}/presence`),
        direct: (member: ChatMember) =>
            request<{ id: number }>('post', `${base}/directs`, { member: memberKey(member) }),
        group: (title: string | null, members: ChatMember[]) =>
            request<{ id: number }>('post', `${base}/groups`, { title, members: members.map(memberKey) }),
        status: (input: { availability: string; note: string | null; until: string | null } | null) =>
            input
                ? request<Omit<ChatStatused, 'member'>>('put', `${base}/status`, input)
                : request<null>('delete', `${base}/status`),
    };
}

export type ChatApi = ReturnType<typeof chatApi>;

export const Api = createContext<ChatApi | null>(null);

export function useApi(): ChatApi {
    const api = useContext(Api);
    if (!api) {
        throw new Error('laravel-rust-chat: the chat’s parts render inside its page.');
    }
    return api;
}

/** Shows `key` as a toast, as the application shows a toast flashed by the server. */
export function toast(type: 'success' | 'error', key: ToastKey, replace: Record<string, string> = {}) {
    router.flash('toast', { type, message: key, replace });
}
