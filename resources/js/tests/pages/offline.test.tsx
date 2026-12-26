import { router } from '@inertiajs/react';
import { act, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, onTestFinished, vi } from 'vite-plus/test';

import {
    keepConversation,
    keepFor,
    keepList,
    keptConversation,
    keptList,
    ownerKey,
    type Queued,
    queue,
    queued,
} from '../../vendor/chat/offline';
import { answered } from '../../vendor/chat/connection';
import { ada, channel, direct, grace, message, network, opened, people, server, show, words } from '../chat';
import { subscription } from '../subscription';

const flash = vi.spyOn(router, 'flash');
const reload = vi.spyOn(router, 'reload');

function toasted(type: 'success' | 'error', message: string, replace: Record<string, string> = {}) {
    expect(flash).toHaveBeenCalledWith('toast', { type, message, replace });
}

/** What an earlier visit kept: the list with conversations 10 and 11, and conversation 10 with one message. */
async function keptBefore() {
    const ten = direct(10, grace, message(1, grace, 'Kept hello'));
    await keepFor(ada);
    await keepList(ada, [ten, direct(11, grace, null)], people);
    await keepConversation(ada, opened(ten, [message(1, grace, 'Kept hello')]));
}

/** The browser opened this document at `path`, as its navigation remembers it, for the rest of the test. */
function openedAt(path: string) {
    const navigation = vi
        .spyOn(performance, 'getEntriesByType')
        .mockReturnValue([{ name: `http://localhost${path}` } as PerformanceEntry]);
    onTestFinished(() => navigation.mockRestore());
}

/** The messages the page tried to send. */
function posts(requests: ReturnType<typeof server>) {
    return requests.mock.calls.filter(([config]) => config.method === 'post' && config.url.endsWith('/messages'));
}

/** A visit Inertia is about to make, as a link of the page starts it. */
function visiting(path: string) {
    const visit = new CustomEvent('inertia:before', {
        cancelable: true,
        detail: { visit: { url: new URL(path, window.location.origin), method: 'get' } },
    });
    act(() => {
        document.dispatchEvent(visit);
    });
    return visit;
}

describe.each(['de', 'en'])('the chat without a connection (%s)', (locale) => {
    const t = words(locale);

    it('shows what was kept, and opens a kept conversation without asking the server', async () => {
        await keptBefore();
        const requests = server();
        network(false);

        show(locale, { conversations: [] }, '/chat/conversations/10');

        expect(await screen.findByRole('status')).toHaveProperty('textContent', t('chat.offline.banner'));
        const history = await screen.findByRole('list', { name: t('chat.history.label') });
        expect(within(history).getByText('Kept hello')).toBeTruthy();
        const list = screen.getByRole('navigation', { name: t('chat.list.label') });
        expect(within(list).getAllByRole('link')).toHaveLength(2);

        expect(visiting('/chat/conversations/11').defaultPrevented).toBe(true);
        await waitFor(() => toasted('error', 'chat.toasts.refused', { reason: t('chat.offline.not_kept') }));
        expect(visiting('/profile').defaultPrevented).toBe(false);
        expect(requests.mock.calls.map(([config]) => config.url)).not.toContain('/chat/conversations/10/messages');
    });

    it('opens the conversation at the address the browser opened, from the copy of the list it was given', async () => {
        await keptBefore();
        network(false);

        // The browser opened the conversation's address; Inertia has already written the list's into the history.
        openedAt('/chat/conversations/10');

        const page = show(locale, { conversations: [] }, '/chat');

        const history = await screen.findByRole('list', { name: t('chat.history.label') });
        expect(within(history).getByText('Kept hello')).toBeTruthy();
        expect(page.address()).toBe('/chat/conversations/10');
    });

    it('shows the list at the address of a conversation not kept, not the one the copy showed', async () => {
        const twelve = direct(12, grace, message(2, grace, 'Twelve from the copy'));
        await keptBefore();
        network(false);
        openedAt('/chat/conversations/11');

        const page = show(
            locale,
            { conversations: [twelve], opened: opened(twelve, [message(2, grace, 'Twelve from the copy')]) },
            '/chat/conversations/12',
        );

        await waitFor(() => toasted('error', 'chat.toasts.refused', { reason: t('chat.offline.not_kept') }));
        await waitFor(() => expect(page.address()).toBe('/chat'));
        expect(screen.queryByRole('list', { name: t('chat.history.label') })).toBeNull();
    });

    it('starts from what was kept when the service worker served its copy, though the browser has a network', async () => {
        await keptBefore();
        server();
        const mark = document.createElement('meta');
        mark.name = 'chat-offline-copy';
        document.head.append(mark);
        openedAt('/chat/conversations/10');

        const page = show(locale, { conversations: [] }, '/chat');

        expect(await screen.findByRole('status')).toHaveProperty('textContent', t('chat.offline.banner'));
        const history = await screen.findByRole('list', { name: t('chat.history.label') });
        expect(within(history).getByText('Kept hello')).toBeTruthy();
        expect(page.address()).toBe('/chat/conversations/10');
        expect(document.querySelector('meta[name="chat-offline-copy"]')).toBeNull();
    });

    it('keeps what the server served when a request goes unanswered later', async () => {
        await keptBefore();
        server();
        const fresh = direct(10, grace, message(5, grace, 'Fresh news'));
        openedAt('/chat/conversations/10');

        const page = show(locale, { conversations: [fresh] }, '/chat');
        await screen.findByText('Fresh news');
        act(() => answered(0));
        await new Promise((resolve) => setTimeout(resolve, 100));
        act(() => answered(200));

        expect(screen.getByText('Fresh news')).toBeTruthy();
        expect(screen.queryByText('Kept hello')).toBeNull();
        expect(page.address()).toBe('/chat');
    });

    it.each(['/chat/conversations/10/messages', '/chat/conversations/1e1', '/crm/conversations/10'])(
        'opens nothing at %s, which names no conversation',
        async (address) => {
            await keptBefore();
            network(false);
            openedAt(address);

            const page = show(locale, { conversations: [] }, '/chat');

            await screen.findByRole('navigation', { name: t('chat.list.label') });
            await new Promise((resolve) => setTimeout(resolve, 100));
            expect(screen.queryByRole('list', { name: t('chat.history.label') })).toBeNull();
            expect(page.address()).toBe('/chat');
        },
    );

    it('keeps what is written, shows that it waits, and sends it once when the connection is back', async () => {
        await keptBefore();
        const requests = server(({ method, url }) =>
            method === 'post' && url.endsWith('/messages')
                ? { status: 201, body: message(7, ada, 'Later') }
                : undefined,
        );
        const row = direct(10, grace, null);
        show(locale, { conversations: [row], opened: opened(row, []) }, '/chat/conversations/10');
        network(false);
        const composer = screen.getByRole('textbox', { name: t('chat.composer.label') });

        await userEvent.type(composer, 'Later{Enter}');

        await screen.findByText(t('chat.offline.waiting'));
        toasted('success', 'chat.toasts.queued');
        expect(screen.getByText('Later')).toBeTruthy();
        expect(screen.getByLabelText(t('chat.list.unsent_one', { count: 1 }))).toBeTruthy();
        expect(screen.getByRole('button', { name: t('chat.composer.attach') })).toHaveProperty('disabled', true);
        expect(screen.getByText(t('chat.offline.files'))).toBeTruthy();
        expect((composer as HTMLTextAreaElement).value).toBe('');
        expect(requests.mock.calls.filter(([config]) => config.url.endsWith('/messages'))).toEqual([]);

        network(true);

        await waitFor(() => expect(screen.queryByText(t('chat.offline.waiting'))).toBeNull());
        const sent = requests.mock.calls
            .filter(([config]) => config.url.endsWith('/messages'))
            .map(([config]) => config);
        expect(sent).toHaveLength(1);
        expect(sent[0].data).toMatchObject({ body: 'Later', thread_root: null });
        expect((sent[0].data as { client_ref: string }).client_ref).toMatch(/^web:/);
        expect(within(screen.getByRole('list', { name: t('chat.history.label') })).getByText('Later')).toBeTruthy();
        toasted('success', 'chat.toasts.queued_sent');
        expect(await queued()).toEqual([]);
    });

    it('says why the server refused what waited, and discards it on request', async () => {
        await keptBefore();
        server(({ method }) =>
            method === 'post'
                ? {
                      status: 403,
                      body: { message: 'This conversation is archived. Nobody can write in it any more.' },
                  }
                : undefined,
        );
        const row = direct(10, grace, null);
        show(locale, { conversations: [row], opened: opened(row, []) }, '/chat/conversations/10');
        network(false);
        await userEvent.type(screen.getByRole('textbox', { name: t('chat.composer.label') }), 'Too late{Enter}');
        await screen.findByText(t('chat.offline.waiting'));

        network(true);

        const reason = t('chat.errors.conversation_archived');
        expect(await screen.findByText(t('chat.offline.not_sent', { reason }))).toBeTruthy();
        toasted('error', 'chat.toasts.refused', { reason: t('chat.offline.not_sent', { reason }) });
        await userEvent.click(screen.getByRole('button', { name: t('chat.offline.discard') }));
        await waitFor(() => expect(screen.queryByText('Too late')).toBeNull());
        toasted('success', 'chat.toasts.withdrawn');
        expect(await queued()).toEqual([]);
    });
    it('stops sending once the session has ended, keeps what waits, and leads to the sign-in', async () => {
        await keptBefore();
        const requests = server(({ method }) =>
            method === 'post' ? { status: 401, body: { message: 'Unauthenticated.' } } : undefined,
        );
        const row = direct(10, grace, null);
        show(locale, { conversations: [row], opened: opened(row, []) }, '/chat/conversations/10');
        network(false);
        await userEvent.type(
            screen.getByRole('textbox', { name: t('chat.composer.label') }),
            'After the session{Enter}',
        );
        await screen.findByText(t('chat.offline.waiting'));

        network(true);
        await waitFor(() => expect(posts(requests)).toHaveLength(1));
        network(true);

        await new Promise((resolve) => setTimeout(resolve, 200));
        expect(posts(requests)).toHaveLength(1);
        expect((await queued()).map(({ body, refusal }) => [body, refusal])).toEqual([['After the session', null]]);
        expect(screen.getByText(t('chat.offline.waiting'))).toBeTruthy();
        expect(reload).toHaveBeenCalledTimes(1);
    });

    it('forgets a conversation the server no longer shows, with why its message wasn’t sent', async () => {
        await keptBefore();
        server(({ method }) => (method === 'post' ? { status: 404, body: { message: 'Not Found' } } : undefined));
        const row = direct(10, grace, null);
        show(locale, { conversations: [row], opened: opened(row, []) }, '/chat/conversations/10');
        network(false);
        await userEvent.type(screen.getByRole('textbox', { name: t('chat.composer.label') }), 'Too late{Enter}');
        await screen.findByText(t('chat.offline.waiting'));

        network(true);

        await waitFor(async () => expect((await queued())[0]?.refusal).not.toBeNull());
        await waitFor(async () => expect(await keptConversation(10)).toBeNull());
    });

    it('offers to send into the conversation what was written in a thread that is gone since', async () => {
        await keptBefore();
        await queue(ada, { ...written('web:thread-1', 'In the thread'), thread_root: 5 });
        const requests = server(({ method, url, data }) => {
            if (method !== 'post' || !url.endsWith('/messages')) {
                return undefined;
            }
            return (data as { thread_root: number | null }).thread_root === null
                ? { status: 201, body: message(8, ada, 'In the thread', 10) }
                : {
                      status: 422,
                      body: {
                          message: 'The given data was invalid.',
                          errors: {
                              thread_root: ["Reply to a message of this conversation that isn't a reply itself."],
                          },
                      },
                  };
        });
        const row = direct(10, grace, null);

        show(locale, { conversations: [row], opened: opened(row, []) }, '/chat/conversations/10');

        await userEvent.click(await screen.findByRole('button', { name: t('chat.offline.into_conversation') }));

        toasted('success', 'chat.toasts.into_conversation');
        await waitFor(() => expect(posts(requests)).toHaveLength(2));
        expect(posts(requests).map(([config]) => (config.data as { thread_root: number | null }).thread_root)).toEqual([
            5,
            null,
        ]);
        await waitFor(async () => expect(await queued()).toEqual([]));
        const history = screen.getByRole('list', { name: t('chat.history.label') });
        expect(await within(history).findByText('In the thread')).toBeTruthy();
    });

    it('shows what was kept since, when the page came from an earlier visit', async () => {
        await keptBefore();
        server();
        network(false);
        const ten = direct(10, grace, null);

        show(locale, { conversations: [], opened: opened(ten, [message(1, grace, 'From the cache')]) }, '/chat');

        await waitFor(() => expect(screen.queryByText('From the cache')).toBeNull());
        expect(screen.getByText(t('chat.none_open'))).toBeTruthy();
    });

    it('keeps how far the conversation was complete, below the reader’s own message sent while it didn’t listen', async () => {
        const ten = direct(10, grace, message(1, grace, 'Hello'));
        server(({ method, url }) =>
            method.toLowerCase() === 'post' && url === '/chat/conversations/10/messages'
                ? { status: 201, body: message(3, ada, 'Mine') }
                : undefined,
        );
        show(
            locale,
            { conversations: [ten], opened: opened(ten, [message(1, grace, 'Hello')]) },
            '/chat/conversations/10',
        );
        const history = screen.getByRole('list', { name: t('chat.history.label') });
        await userEvent.type(screen.getAllByRole('textbox').at(-1)!, 'Mine{Enter}');
        await within(history).findByText('Mine');

        await waitFor(
            async () => expect((await keptConversation(10))?.messages.messages.map(({ id }) => id)).toEqual([1, 3]),
            { timeout: 3000 },
        );
        expect((await keptConversation(10))?.completeUpTo).toBe(1);
    });

    it('catches up a kept conversation from how far it was complete, not from the reader’s own message', async () => {
        const ten = direct(10, grace, message(3, ada, 'Mine'));
        await keepFor(ada);
        await keepList(ada, [ten], people);
        await keepConversation(ada, {
            ...opened(ten, [message(1, grace, 'Hello'), message(3, ada, 'Mine')]),
            completeUpTo: 1,
        });
        const requests = server(({ url }) =>
            url === '/chat/conversations/10/messages?after=1'
                ? { body: { messages: [message(2, grace, 'Missed'), message(3, ada, 'Mine')], has_more: false } }
                : undefined,
        );
        network(false);
        show(locale, { conversations: [] }, '/chat/conversations/10');
        const history = await screen.findByRole('list', { name: t('chat.history.label') });
        await within(history).findByText('Mine');

        network(true);
        subscription.succeed();

        expect(await within(history).findByText('Missed')).toBeTruthy();
        expect(requests.mock.calls.map(([config]) => config.url)).not.toContain(
            '/chat/conversations/10/messages?after=3',
        );
    });
});

describe('what someone else kept in this browser', () => {
    it('neither shows nor sends what they wrote', async () => {
        await keepFor(grace);
        await queue(grace, {
            client_ref: 'web:grace-1',
            conversation: 10,
            thread_root: null,
            body: 'Secret of Grace',
            written_at: '2026-12-15T10:00:00Z',
            refusal: null,
        });
        const requests = server(({ method, url }) =>
            method === 'post' && url.endsWith('/messages') ? { status: 201, body: null } : undefined,
        );
        const row = direct(10, grace, null);

        show('en', { conversations: [row], opened: opened(row, []) }, '/chat/conversations/10');
        const shownAtAnyTime = vi.fn(() => screen.queryByText('Secret of Grace') !== null);
        const watching = new MutationObserver(shownAtAnyTime);
        watching.observe(document.body, { childList: true, subtree: true, characterData: true });

        await waitFor(async () => expect(await queued()).toEqual([]));
        await new Promise((resolve) => setTimeout(resolve, 200));
        watching.disconnect();
        expect(posts(requests)).toEqual([]);
        expect(shownAtAnyTime.mock.results.some(({ value }) => value === true)).toBe(false);
        expect(screen.queryByText('Secret of Grace')).toBeNull();
    });

    it('opens none of their conversations at the address the browser opened', async () => {
        const kept = direct(10, ada, message(1, ada, 'Kept for Grace'));
        await keepFor(grace);
        await keepList(grace, [kept], people);
        await keepConversation(grace, opened(kept, [message(1, ada, 'Kept for Grace')]));
        server();
        network(false);
        openedAt('/chat/conversations/10');

        const page = show('en', { conversations: [] }, '/chat');
        const shownAtAnyTime = vi.fn(() => screen.queryByText('Kept for Grace') !== null);
        const watching = new MutationObserver(shownAtAnyTime);
        watching.observe(document.body, { childList: true, subtree: true, characterData: true });

        await new Promise((resolve) => setTimeout(resolve, 200));
        watching.disconnect();
        expect(shownAtAnyTime.mock.results.some(({ value }) => value === true)).toBe(false);
        expect(page.address()).toBe('/chat');
    });

    it('keeps what the reader writes in the field once another took the browser over, and says so', async () => {
        const t = words('en');
        server();
        const row = direct(10, grace, null);
        show('en', { conversations: [row], opened: opened(row, []) }, '/chat/conversations/10');
        await keepFor(grace);
        network(false);
        const composer = screen.getByRole('textbox', { name: t('chat.composer.label') });

        await userEvent.type(composer, 'Not for Grace{Enter}');

        await waitFor(() => toasted('error', 'chat.toasts.signed_out'));
        expect(reload).toHaveBeenCalled();
        expect((composer as HTMLTextAreaElement).value).toBe('Not for Grace');
        expect(await queued()).toEqual([]);
    });

    it('discards a message someone else wrote, even among the reader’s own, and sends only theirs', async () => {
        await keepFor(ada);
        await queue(ada, { ...written('web:ada-1', 'From Ada'), written_at: '2026-12-15T10:01:00Z' });
        await writtenBehindThePage({ ...written('web:grace-1', 'Secret of Grace'), member: ownerKey(grace) });
        const requests = server(({ method, url }) =>
            method === 'post' && url.endsWith('/messages')
                ? { status: 201, body: message(5, ada, 'From Ada', 10) }
                : undefined,
        );
        const row = direct(10, grace, null);

        show('en', { conversations: [row], opened: opened(row, []) }, '/chat/conversations/10');

        await waitFor(async () => expect(await queued()).toEqual([]));
        expect(posts(requests).map(([config]) => (config.data as { body: string }).body)).toEqual(['From Ada']);
        expect(screen.queryByText('Secret of Grace')).toBeNull();
    });
});

/** A text written offline in conversation 10, without its writer. */
function written(clientRef: string, body: string) {
    return {
        client_ref: clientRef,
        conversation: 10,
        thread_root: null,
        body,
        written_at: '2026-12-15T10:00:00Z',
        refusal: null,
    };
}

/** Puts `message` in the outbox past the chat's own checks, as another tab of an older version could have. */
async function writtenBehindThePage(message: Queued) {
    const stores = await new Promise<IDBDatabase>((resolve) => {
        const opening = indexedDB.open('laravel-rust-chat');
        opening.onsuccess = () => resolve(opening.result);
    });
    await new Promise((resolve) => {
        const transaction = stores.transaction('outbox', 'readwrite');
        transaction.objectStore('outbox').put(message);
        transaction.oncomplete = resolve;
    });
    stores.close();
}

describe('what the page keeps while it is online', () => {
    const kept = { timeout: 3000 };

    it('keeps the list, follows the conversations it kept, and forgets those that are gone', async () => {
        await keptBefore();
        await keepConversation(ada, opened(direct(11, grace, null), [message(2, grace, 'Eleven')]));
        server();
        const twelve = direct(12, grace, null);

        show('en', {
            conversations: [twelve, direct(10, grace, message(1, grace, 'Kept hello')), direct(11, grace, null)],
            opened: opened(twelve, [message(3, grace, 'Twelve')]),
        });
        channel().emit('MessageSent', {
            conversation_id: 10,
            message: { ...message(4, grace, 'While away'), conversation_id: 10 },
            document: null,
        });
        channel().emit('ConversationArchived', { conversation_id: 11, kind: 'direct', by: grace });
        channel().emit('ConversationDeleted', {
            conversation_id: 12,
            kind: 'direct',
            by: grace,
            messages: 1,
            files: 0,
        });

        await waitFor(
            async () => expect((await keptConversation(10))?.messages.messages.map(({ id }) => id)).toEqual([1, 4]),
            kept,
        );
        expect(await keptConversation(11)).toBeNull();
        expect(await keptConversation(12)).toBeNull();
        await waitFor(
            async () => expect((await keptList())?.rows.map((row) => row.conversation.id)).toEqual([10]),
            kept,
        );
    });

    it('keeps the open conversation with its newest messages', async () => {
        server();
        const twelve = direct(12, grace, null);

        show('en', { conversations: [twelve], opened: opened(twelve, [message(3, grace, 'Twelve')]) });
        channel().emit('MessageSent', {
            conversation_id: 12,
            message: message(4, grace, 'Thirteen', 12),
            document: null,
        });

        await waitFor(
            async () => expect((await keptConversation(12))?.messages.messages.map(({ id }) => id)).toEqual([3, 4]),
            { timeout: 3000 },
        );
    });

    /** The page beside conversation 10, kept up to message 1, on a channel subscribed just now. */
    async function besideKept(answer: Parameters<typeof server>[0]) {
        const ten = direct(10, grace, message(1, grace, 'Hello'));
        await keepFor(ada);
        await keepConversation(ada, opened(ten, [message(1, grace, 'Hello')]));
        const requests = server(answer);
        show('en', { conversations: [ten] });
        subscription.succeed();
        return {
            hear: (id: number) =>
                channel().emit('MessageSent', {
                    conversation_id: 10,
                    message: message(id, grace, `${id}`),
                    document: null,
                }),
            /** From which message on the page read what it missed, one after the other. */
            read: () =>
                requests.mock.calls
                    .flatMap(([{ url }]) => /10\/messages\?after=(\d+)$/.exec(url)?.[1] ?? [])
                    .map(Number),
        };
    }

    async function keptIds(id = 10) {
        return (await keptConversation(id))?.messages.messages.map((message) => message.id);
    }

    /** The messages after `after` up to `last`, as the server lists them. */
    function listed(after: number, last: number) {
        const messages = Array.from({ length: last - after }, (_, index) => message(after + 1 + index, grace, 'Read'));
        return { body: { messages, has_more: false } };
    }

    it('fills the gap before a message it heard, then keeps up with what it hears without asking', async () => {
        const { hear, read } = await besideKept(({ url }) => (url.endsWith('?after=1') ? listed(1, 4) : undefined));

        hear(3);
        hear(4);
        await waitFor(async () => expect(await keptIds()).toEqual([1, 2, 3, 4]), kept);

        hear(5);
        hear(6);
        await waitFor(async () => expect((await keptList())?.rows[0].last_message?.id).toBe(6), kept);
        await waitFor(async () => expect((await keptConversation(10))?.completeUpTo).toBe(6), kept);
        expect(await keptIds()).toEqual([1, 2, 3, 4, 5, 6]);
        expect(read()).toEqual([1]);
    });

    it('fills the gap a lost connection left between two messages it heard', async () => {
        const { hear, read } = await besideKept(({ url }) =>
            url.endsWith('?after=1') ? listed(1, 2) : url.endsWith('?after=3') ? listed(3, 5) : undefined,
        );
        hear(2);
        await waitFor(async () => expect((await keptConversation(10))?.heardSince).toBeTruthy(), kept);
        hear(3);

        subscription.lose();
        subscription.succeed();
        hear(5);

        await waitFor(async () => expect(await keptIds()).toEqual([1, 2, 3, 4, 5]), kept);
        expect(read()).toEqual([1, 3]);
    });

    it('reads again a message whose text it couldn’t read when its broadcast left it out', async () => {
        let failing = true;
        const { hear } = await besideKept(({ url }) => {
            if (url.endsWith('?after=1')) {
                return listed(1, 2);
            }
            if (url.endsWith('?after=2') && failing) {
                failing = false;
                return { status: 500 };
            }
            return url.endsWith('?after=2') ? listed(2, 4) : undefined;
        });
        hear(2);
        await waitFor(async () => expect((await keptConversation(10))?.heardSince).toBeTruthy(), kept);

        channel().emit('MessageSent', {
            conversation_id: 10,
            message: { ...message(3, grace, ''), body: null },
            document: null,
            abridged: true,
        });
        hear(4);

        await waitFor(async () => expect(await keptIds()).toEqual([1, 2, 3, 4]), kept);
    });

    it('keeps a message deleted that was deleted while the server listed it', async () => {
        let answer: () => void = () => undefined;
        const { hear, read } = await besideKept(({ url }) =>
            url.endsWith('?after=1')
                ? new Promise((resolve) => {
                      answer = () => resolve(listed(1, 3));
                  })
                : undefined,
        );
        hear(3);
        await waitFor(() => expect(read()).toEqual([1]), kept);

        channel().emit('MessageDeleted', {
            conversation_id: 10,
            message_id: 3,
            deleted_by: grace,
            by_moderator: false,
        });
        await waitFor(async () => expect((await keptConversation(10))?.messages.messages[1].deleted_at).toBeTruthy());
        answer();

        await waitFor(async () => expect(await keptIds()).toEqual([1, 2, 3]), kept);
        expect((await keptConversation(10))?.messages.messages[2]).toMatchObject({ body: null });
    });

    it('starts a kept conversation that missed more than a page anew from its newest page', async () => {
        await keepFor(ada);
        await keepConversation(ada, opened(direct(11, grace, null), [message(2, grace, 'Older')]));
        const requests = server(({ url }) => {
            if (url === '/chat/conversations/11/messages?after=2') {
                return { body: { messages: [message(6, grace, 'Many')], has_more: true } };
            }
            if (url === '/chat/conversations/11/messages') {
                return { body: { messages: [message(8, grace, 'Many'), message(9, grace, 'More')], has_more: true } };
            }
            return undefined;
        });

        show('en', { conversations: [direct(11, grace, message(9, grace, 'More'))] });

        await waitFor(async () => expect(await keptIds(11)).toEqual([8, 9]), kept);
        expect(await keptConversation(11)).toMatchObject({ completeUpTo: 9, messages: { has_more: true } });
        expect(requests.mock.calls.filter(([{ url }]) => url.includes('/11/messages'))).toHaveLength(2);
    });
});
