import { router } from '@inertiajs/react';
import { useEcho } from '@laravel/echo-react';
import { act, fireEvent, within } from '@testing-library/react';
import { describe, expect, it, onTestFinished, vi } from 'vite-plus/test';

import events from '../../../src/events.rs?raw';
import { ada, alan, channel, direct, grace, message, opened, server, show, words } from './chat';
import { subscription } from './subscription';

/** The events the server broadcasts on a member's own channel, as `src/events.rs` lists them, and how far they read. */
function broadcast(): string[] {
    const plain = /heard_by_their_recipients!\(([^)]*)\)/.exec(events)?.[1] ?? '';
    const withText = [...events.matchAll(/^\s{4}(\w+) => \|/gm)].map(([, name]) => name);
    return [...plain.split(',').map((name) => name.trim()), ...withText, 'ReadUpTo'].filter(Boolean).sort();
}

describe('the page’s channel', () => {
    it('listens for every event the server broadcasts on the reader’s own channel, and only there', () => {
        server();
        show('en');

        const heard = vi.mocked(useEcho).mock.calls.map(([name, event]) => [name, event]);
        expect([...new Set(heard.map(([, event]) => String(event).slice(1)))].sort()).toEqual(broadcast());
        expect(new Set(heard.map(([name]) => name))).toEqual(new Set(['chat.members.person.1']));
    });

    it('catches up what was sent between the server rendering the page and the channel’s subscription', async () => {
        const reload = vi.spyOn(router, 'reload');
        const shown = message(10, grace, 'Hallo');
        const meanwhile = message(11, grace, 'Inzwischen gesendet');
        const requests = server(({ url }) =>
            url === '/chat/conversations/10/messages?after=10'
                ? { body: { messages: [meanwhile], has_more: false } }
                : undefined,
        );
        const row = direct(10, grace, shown);
        const page = show('de', { conversations: [row], opened: opened(row, [shown]) });
        const asked = () => requests.mock.calls.map(([config]) => config.url);
        expect(asked()).not.toContain('/chat/conversations/10/messages?after=10');

        subscription.succeed();

        const history = page.getByRole('list', { name: words('de')('chat.history.label') });
        expect(await within(history).findByText('Inzwischen gesendet')).toBeTruthy();
        expect(reload).toHaveBeenCalledWith({ only: ['conversations', 'people', 'statuses', 'online'] });
    });

    it('catches up at once when the channel was subscribed already, as another page left it', async () => {
        const shown = message(10, grace, 'Hallo');
        server(({ url }) =>
            url === '/chat/conversations/10/messages?after=10'
                ? { body: { messages: [message(11, grace, 'Inzwischen gesendet')], has_more: false } }
                : undefined,
        );
        subscription.succeed();
        const row = direct(10, grace, shown);
        const page = show('de', { conversations: [row], opened: opened(row, [shown]) });

        const history = page.getByRole('list', { name: words('de')('chat.history.label') });
        expect(await within(history).findByText('Inzwischen gesendet')).toBeTruthy();
    });

    it('shows a message the channel and the catching up both bring once, in the order it was sent', async () => {
        const shown = message(10, grace, 'Hallo');
        const meanwhile = message(11, grace, 'Inzwischen gesendet');
        const live = message(12, grace, 'Gerade eben');
        server(({ url }) =>
            url === '/chat/conversations/10/messages?after=10'
                ? { body: { messages: [meanwhile, live], has_more: false } }
                : undefined,
        );
        const row = direct(10, grace, shown);
        const page = show('de', { conversations: [row], opened: opened(row, [shown]) });

        subscription.succeed();
        channel().emit('MessageSent', { conversation_id: 10, message: live, document: live.document });

        const history = page.getByRole('list', { name: words('de')('chat.history.label') });
        await within(history).findByText('Inzwischen gesendet');
        expect(within(history).getAllByText('Gerade eben')).toHaveLength(1);
        expect(history.textContent?.indexOf('Inzwischen gesendet')).toBeLessThan(
            history.textContent?.indexOf('Gerade eben') ?? -1,
        );
        const link = page.getByRole('link', { name: /Grace Hopper/ });
        expect(within(link).getByText('Gerade eben')).toBeTruthy();
    });

    it('catches up what came before the reader’s own message, sent while the page didn’t listen', async () => {
        const shown = message(10, grace, 'Hallo');
        const missed = message(11, grace, 'Verpasst');
        const own = message(12, ada, 'Eigene');
        server(({ method, url }) => {
            if (method.toLowerCase() === 'post' && url === '/chat/conversations/10/messages') {
                return { status: 201, body: own };
            }
            return url === '/chat/conversations/10/messages?after=10'
                ? { body: { messages: [missed, own], has_more: false } }
                : undefined;
        });
        const row = direct(10, grace, shown);
        const page = show('de', { conversations: [row], opened: opened(row, [shown]) });
        const history = page.getByRole('list', { name: words('de')('chat.history.label') });
        const text = page.getAllByRole('textbox').at(-1)!;
        fireEvent.change(text, { target: { value: 'Eigene' } });
        fireEvent.keyDown(text, { key: 'Enter' });
        await within(history).findByText('Eigene');

        subscription.succeed();

        expect(await within(history).findByText('Verpasst')).toBeTruthy();
        expect(within(history).getAllByText('Eigene')).toHaveLength(1);
    });

    it('stays at the end when what it catches up comes before the reader’s own newest message', async () => {
        // The browser lays out each message 100 pixels high; happy-dom lays out nothing.
        function laidOut(this: HTMLElement) {
            return this.querySelectorAll('li').length * 100;
        }
        const height = vi.spyOn(HTMLElement.prototype, 'scrollHeight', 'get').mockImplementation(laidOut);
        onTestFinished(() => height.mockRestore());
        const shown = message(10, grace, 'Hallo');
        const own = message(12, ada, 'Eigene');
        server(({ method, url }) => {
            if (method.toLowerCase() === 'post' && url === '/chat/conversations/10/messages') {
                return { status: 201, body: own };
            }
            return url === '/chat/conversations/10/messages?after=10'
                ? { body: { messages: [message(11, grace, 'Verpasst'), own], has_more: false } }
                : undefined;
        });
        const row = direct(10, grace, shown);
        const page = show('de', { conversations: [row], opened: opened(row, [shown]) });
        const history = page.getByRole('list', { name: words('de')('chat.history.label') });
        const scroller = history.closest<HTMLElement>('.overflow-y-auto')!;
        const text = page.getAllByRole('textbox').at(-1)!;
        fireEvent.change(text, { target: { value: 'Eigene' } });
        fireEvent.keyDown(text, { key: 'Enter' });
        await within(history).findByText('Eigene');

        subscription.succeed();
        await within(history).findByText('Verpasst');

        expect(scroller.scrollTop).toBe(scroller.scrollHeight);
    });

    it('catches up from where it stopped when a message arrives after catching up failed', async () => {
        const shown = message(10, grace, 'Hallo');
        const missed = message(11, grace, 'Verpasst');
        const live = message(12, grace, 'Gerade eben');
        let failing = true;
        server(({ url }) => {
            if (url !== '/chat/conversations/10/messages?after=10') {
                return undefined;
            }
            return failing ? { status: 503 } : { body: { messages: [missed, live], has_more: false } };
        });
        const row = direct(10, grace, shown);
        const page = show('de', { conversations: [row], opened: opened(row, [shown]) });
        const history = page.getByRole('list', { name: words('de')('chat.history.label') });
        subscription.succeed();
        channel().emit('MessageSent', { conversation_id: 10, message: live, document: live.document });
        expect(within(history).getByText('Gerade eben')).toBeTruthy();

        failing = false;
        subscription.lose();
        subscription.succeed();

        expect(await within(history).findByText('Verpasst')).toBeTruthy();
        expect(within(history).getAllByText('Gerade eben')).toHaveLength(1);
    });

    it('starts again from the newest page after more messages than it reads one by one', async () => {
        const shown = message(10, grace, 'Hallo');
        const newest = message(5000, grace, 'Die neueste');
        const requests = server(({ url }) => {
            const after = /messages\?after=(\d+)$/.exec(url)?.[1];
            if (after) {
                const next = message(Number(after) + 1, grace, `Verpasst ${after}`);
                return { body: { messages: [next], has_more: true } };
            }
            return url === '/chat/conversations/10/messages'
                ? { body: { messages: [newest], has_more: true } }
                : undefined;
        });
        const row = direct(10, grace, shown);
        const page = show('de', { conversations: [row], opened: opened(row, [shown]) });
        const history = page.getByRole('list', { name: words('de')('chat.history.label') });
        const live = message(5001, grace, 'Gerade eben');

        subscription.succeed();
        channel().emit('MessageSent', { conversation_id: 10, message: live, document: live.document });

        expect(await within(history).findByText('Die neueste')).toBeTruthy();
        expect(within(history).getByText('Gerade eben')).toBeTruthy();
        expect(within(history).queryByText(/Hallo|Verpasst/)).toBeNull();
        expect(page.getByRole('button', { name: words('de')('chat.history.older') })).toBeTruthy();
        expect(requests.mock.calls.filter(([{ url }]) => url.includes('after='))).toHaveLength(10);
    });

    it('leaves out older messages read before it started again from the newest page', async () => {
        const shown = message(1000, grace, 'Hallo');
        let olderArrive = () => {};
        const older = new Promise<void>((resolve) => (olderArrive = resolve));
        server(async ({ url }) => {
            if (url.includes('before=')) {
                await older;
                return { body: { messages: [message(999, grace, 'Älter')], has_more: true } };
            }
            const after = /messages\?after=(\d+)$/.exec(url)?.[1];
            if (after) {
                return { body: { messages: [message(Number(after) + 1, grace, `Verpasst ${after}`)], has_more: true } };
            }
            return url === '/chat/conversations/10/messages'
                ? { body: { messages: [message(5000, grace, 'Die neueste')], has_more: true } }
                : undefined;
        });
        const row = direct(10, grace, shown);
        const page = show('de', { conversations: [row], opened: opened(row, [shown], true) });
        const history = page.getByRole('list', { name: words('de')('chat.history.label') });

        fireEvent.click(page.getByRole('button', { name: words('de')('chat.history.older') }));
        subscription.succeed();
        await within(history).findByText('Die neueste');
        await act(async () => olderArrive());

        expect(within(history).queryByText('Älter')).toBeNull();
        expect(within(history).getByText('Die neueste')).toBeTruthy();
    });

    it('counts a missed message once when the reader opens another conversation while it catches up', async () => {
        const hello = message(10, grace, 'Hallo');
        const other = message(5, alan, 'Anderswo', 20);
        const missed = message(11, grace, 'Verpasst');
        let missedArrive = () => {};
        const late = new Promise<void>((resolve) => (missedArrive = resolve));
        server(async ({ url }) => {
            if (url === '/chat/conversations/10/messages?after=10') {
                await late;
                return { body: { messages: [missed], has_more: false } };
            }
            return undefined;
        });
        const rows = [direct(10, grace, hello), direct(20, alan, other)];
        const page = show('de', { conversations: rows, opened: opened(rows[0], [hello]) });
        await act(async () => {});
        subscription.succeed();
        const read = [direct(10, grace, missed, 1), direct(20, alan, other)];
        page.visit({ conversations: read, opened: opened(read[1], [other]) });
        const link = page.getByRole('link', { name: /Grace Hopper/ });
        expect(within(link).getByLabelText(words('de')('chat.list.unread', { count: 1 }))).toBeTruthy();

        await act(async () => missedArrive());

        expect(within(link).getByLabelText(words('de')('chat.list.unread', { count: 1 }))).toBeTruthy();
    });

    it('still knows what it missed when Back mounts the page again', async () => {
        const shown = message(10, grace, 'Hallo');
        const missed = message(11, grace, 'Verpasst');
        const live = message(12, grace, 'Gerade eben');
        server(({ url }) =>
            url === '/chat/conversations/10/messages?after=10'
                ? { body: { messages: [missed, live], has_more: false } }
                : undefined,
        );
        const row = direct(10, grace, shown);
        const props = { conversations: [row], opened: opened(row, [shown]) };
        const before = show('de', props);
        channel().emit('MessageSent', { conversation_id: 10, message: live, document: live.document });
        before.unmount();

        window.dispatchEvent(new PopStateEvent('popstate'));
        const page = show('de', props);
        const history = page.getByRole('list', { name: words('de')('chat.history.label') });
        expect(within(history).getByText('Gerade eben')).toBeTruthy();
        subscription.succeed();

        expect(await within(history).findByText('Verpasst')).toBeTruthy();
    });

    it('keeps a message the channel brought when the list the server read before it arrives after it', () => {
        server();
        const read = () => [
            direct(20, alan, message(20, alan, 'Anderswo', 20)),
            direct(10, grace, message(10, grace, 'Hallo')),
        ];
        const page = show('de', { conversations: read() });
        const live = message(21, grace, 'Gerade eben');

        channel().emit('MessageSent', { conversation_id: 10, message: live, document: live.document });
        page.visit({ conversations: read() });

        const conversations = page.getAllByRole('link', { name: /Grace Hopper|Alan Turing/ });
        expect(conversations.map((link) => link.textContent)).toEqual([
            expect.stringContaining('Gerade eben'),
            expect.stringContaining('Anderswo'),
        ]);
    });

    it('reads only what came since the last time it caught up', async () => {
        const shown = message(10, grace, 'Hallo');
        const requests = server(({ url }) => {
            const after = Number(/\/10\/messages\?after=(\d+)$/.exec(url)?.[1]);
            const missed = [message(11, grace, 'Verpasst')].filter(({ id }) => id > after);
            return after ? { body: { messages: missed, has_more: false } } : undefined;
        });
        const row = direct(10, grace, shown);
        const page = show('de', { conversations: [row], opened: opened(row, [shown]) });
        const history = page.getByRole('list', { name: words('de')('chat.history.label') });
        subscription.succeed();
        await within(history).findByText('Verpasst');

        // The page takes in what it caught up after it is painted, before the connection is lost again.
        await act(async () => {});
        subscription.lose();
        subscription.succeed();

        const asked = requests.mock.calls.map(([{ url }]) => url).filter((url) => url.includes('after='));
        expect(asked).toEqual(['/chat/conversations/10/messages?after=10', '/chat/conversations/10/messages?after=11']);
    });

    it('stops listening for the subscription when the page is left', () => {
        server();
        show('de').unmount();

        expect(subscription.waiting.size).toBe(0);
    });

    it('catches up a conversation it opens when the list heard of a newer message than the visit brought', async () => {
        const first = message(10, grace, 'Hallo', 10);
        const other = message(20, grace, 'Anderswo', 20);
        const meanwhile = message(21, grace, 'Inzwischen gesendet', 20);
        const requests = server(({ url }) =>
            url === '/chat/conversations/20/messages?after=20'
                ? { body: { messages: [meanwhile], has_more: false } }
                : undefined,
        );
        const rows = [direct(10, grace, first), direct(20, grace, other)];
        const page = show('de', { conversations: rows, opened: opened(rows[0], [first]) });

        channel().emit('MessageSent', { conversation_id: 20, message: meanwhile, document: meanwhile.document });
        page.visit({ opened: opened(rows[1], [other]) });

        const history = page.getByRole('list', { name: words('de')('chat.history.label') });
        expect(await within(history).findByText('Inzwischen gesendet')).toBeTruthy();
        expect(requests.mock.calls.map(([config]) => config.url)).toContain('/chat/conversations/20/messages?after=20');
    });

    it('catches up once the connection is back after it was lost, and keeps the thread open', async () => {
        const reload = vi.spyOn(router, 'reload');
        const root = message(10, grace, 'Hallo');
        const missed = message(11, grace, 'Verpasst');
        const alsoMissed = message(13, grace, 'Auch verpasst');
        const read = { ...message(12, grace, 'Im Faden gelesen'), thread_root_id: 10 };
        const reply = { ...message(14, grace, 'Im Faden verpasst'), thread_root_id: 10 };
        let threadReads = 0;
        const requests = server(({ url }) => {
            if (url === '/chat/conversations/10/messages?after=10') {
                return { body: { messages: [missed], has_more: true } };
            }
            if (url === '/chat/conversations/10/messages?after=11') {
                return { body: { messages: [alsoMissed], has_more: false } };
            }
            if (url === '/chat/conversations/10/messages?after=13') {
                return { body: { messages: [], has_more: false } };
            }
            if (url === '/chat/messages/10/thread') {
                threadReads += 1;
                return {
                    body: { root, replies: { messages: threadReads > 1 ? [read, reply] : [read], has_more: false } },
                };
            }
            return undefined;
        });
        const row = direct(10, grace, root);
        const page = show(
            'de',
            { conversations: [row], opened: opened(row, [root]) },
            '/chat/conversations/10?thread=10',
        );
        const thread = await page.findByRole('dialog', { name: words('de')('chat.thread.title') });
        subscription.succeed();
        // The page has a thread to catch up once the answer to its first read is in, not once it asked.
        await within(thread).findByText('Im Faden gelesen');
        // It takes the thread in after it is painted, before the connection is lost.
        await act(async () => {});
        reload.mockClear();

        subscription.lose();
        subscription.succeed();

        expect(await within(thread).findByText('Im Faden verpasst')).toBeTruthy();
        const history = page.getByRole('list', { name: words('de')('chat.history.label') });
        expect(history.textContent).toContain('Verpasst');
        expect(await within(history).findByText('Auch verpasst')).toBeTruthy();
        expect(reload).toHaveBeenCalledWith({ only: ['conversations', 'people', 'statuses', 'online'] });
        expect(requests.mock.calls.map(([config]) => config.url)).toContain('/chat/conversations/10/messages?after=10');
        expect(page.getByRole('dialog', { name: words('de')('chat.thread.title') })).toBe(thread);
        expect(page.address()).toBe('/chat/conversations/10?thread=10');
    });

    it('reads a long message from the routes when its broadcast leaves the text out', async () => {
        const long = message(11, grace, 'Lang '.repeat(2_000));
        const requests = server((request) =>
            request.url.endsWith('/conversations/10/messages?after=10')
                ? { body: { messages: [long], has_more: false } }
                : undefined,
        );
        const row = direct(10, grace, message(10, grace, 'Hallo'));
        const page = show('de', { conversations: [row], opened: opened(row, [message(10, grace, 'Hallo')]) });

        channel().emit('MessageSent', {
            conversation_id: 10,
            message: { ...long, body: null },
            document: null,
            abridged: true,
        });

        expect(await page.findAllByText(/^Lang Lang/)).not.toHaveLength(0);
        expect(requests.mock.calls.map(([config]) => config.url)).toContain('/chat/conversations/10/messages?after=10');
    });

    it('shows the transcript of a voice message once it arrives', () => {
        server();
        const t = words('de');
        const voice = {
            ...message(9, grace, ''),
            kind: 'voice' as const,
            body: null,
            document: null,
            attachments: [
                {
                    id: 4,
                    message_id: 9,
                    name: 'voice.webm',
                    media_type: 'video/webm',
                    size: 10,
                    transcript: null,
                    duration_ms: 7250,
                    created_at: '2026-12-14T09:00:00Z',
                },
            ],
        };
        const row = direct(10, grace, voice);
        const page = show('de', { conversations: [row], opened: opened(row, [voice]) });
        expect(page.getByText(t('chat.voice.no_transcript'))).toBeTruthy();

        channel().emit('MessageTranscribed', {
            conversation_id: 10,
            message_id: 9,
            attachment_id: 4,
            transcript: 'Die Rechnungen sind bezahlt',
        });

        expect(page.getByText('Die Rechnungen sind bezahlt')).toBeTruthy();
    });

    it('reads a long transcript from the routes when its broadcast leaves it out', async () => {
        const transcript = 'Bezahlt '.repeat(1_000).trim();
        const voice = {
            ...message(9, grace, ''),
            kind: 'voice' as const,
            body: null,
            document: null,
            attachments: [
                {
                    id: 4,
                    message_id: 9,
                    name: 'voice.webm',
                    media_type: 'video/webm',
                    size: 10,
                    transcript: null,
                    duration_ms: 7250,
                    created_at: '2026-12-14T09:00:00Z',
                },
            ],
        };
        const heard = { ...voice, attachments: [{ ...voice.attachments[0], transcript }] };
        server(({ url }) =>
            url === '/chat/conversations/10/messages?after=8'
                ? { body: { messages: [heard], has_more: false } }
                : undefined,
        );
        const row = direct(10, grace, voice);
        const page = show('de', { conversations: [row], opened: opened(row, [voice]) });

        channel().emit('MessageTranscribed', {
            conversation_id: 10,
            message_id: 9,
            attachment_id: 4,
            transcript: null as unknown as string,
            abridged: true,
        });

        expect(await page.findByText(transcript)).toBeTruthy();
    });
});
