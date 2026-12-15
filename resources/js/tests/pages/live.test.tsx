import { router } from '@inertiajs/react';
import { useConnectionStatus } from '@laravel/echo-react';
import { act, fireEvent, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vite-plus/test';

import { ada, alan, channel, direct, grace, message, opened, server, show, words } from '../chat';

const flash = vi.spyOn(router, 'flash');
const visit = vi.spyOn(router, 'visit');
const reload = vi.spyOn(router, 'reload');
const push = vi.spyOn(router, 'push');
const replace = vi.spyOn(router, 'replace');

function seen(state: DocumentVisibilityState) {
    Object.defineProperty(document, 'visibilityState', { configurable: true, value: state });
    act(() => {
        document.dispatchEvent(new Event('visibilitychange'));
    });
}

afterEach(() => seen('visible'));

describe.each(['de', 'en'])('what the page hears (%s)', (locale) => {
    const t = words(locale);
    const links = () => within(screen.getByRole('navigation', { name: t('chat.list.label') })).queryAllByRole('link');

    it('leaves a conversation the reader was taken out of, and takes it out of the list', () => {
        server();
        const row = direct(10, grace, null);
        show(locale, { conversations: [row, direct(11, alan, null)], opened: opened(row, []) });

        channel().emit('MembersChanged', {
            conversation_id: 10,
            kind: 'direct',
            added: [],
            removed: [ada],
            by: grace,
            opened: false,
            by_moderator: false,
        });

        expect(visit).toHaveBeenCalledWith('/chat');
        expect(links().map((link) => link.getAttribute('href'))).toEqual(['/chat/conversations/11']);
    });

    it('shows who else is typing, never the reader', () => {
        server();
        const row = direct(10, grace, null);
        show(locale, { conversations: [row], opened: opened(row, []) });

        channel().emit('Typing', { conversation_id: 10, member: ada });

        expect(screen.queryByText(t('chat.typing', { names: 'Ada Lovelace' }))).toBeNull();
    });

    it('counts a reply that arrives twice in the open thread once', async () => {
        const root = { ...message(5, grace, 'Plan?'), thread_reply_count: 2 };
        server(({ url }) =>
            url === '/chat/messages/5/thread'
                ? { body: { root, replies: { messages: [], has_more: false } } }
                : undefined,
        );
        const row = direct(10, grace, root);
        show(locale, { conversations: [row], opened: opened(row, [root]) });
        await userEvent.click(screen.getByRole('button', { name: t('chat.thread.replies_other', { count: 2 }) }));
        await screen.findByRole('dialog', { name: t('chat.thread.title') });
        const reply = { ...message(8, grace, 'Ten'), thread_root_id: 5 };

        channel().emit('MessageSent', { conversation_id: 10, message: reply, document: reply.document });
        channel().emit('MessageSent', { conversation_id: 10, message: reply, document: reply.document });

        expect(screen.getAllByRole('button', { name: t('chat.thread.replies_other', { count: 3 }) })).toHaveLength(1);
        expect(screen.queryByRole('button', { name: t('chat.thread.replies_other', { count: 4 }) })).toBeNull();
    });

    it('counts nothing as unread in the open conversation', () => {
        server();
        const row = direct(10, grace, null);
        show(locale, { conversations: [row], opened: opened(row, []) });

        channel().emit('MessageSent', {
            conversation_id: 10,
            message: message(7, grace, 'Ready?'),
            document: message(7, grace, 'Ready?').document,
        });

        expect(within(links()[0]).queryByLabelText(t('chat.list.unread', { count: 1 }))).toBeNull();
    });

    it('marks a message read only once the page is seen', () => {
        const requests = server();
        const row = direct(10, grace, null);
        show(locale, { conversations: [row], opened: opened(row, []) });
        const reads = () => requests.mock.calls.filter(([config]) => config.url.endsWith('/read'));

        seen('hidden');
        channel().emit('MessageSent', {
            conversation_id: 10,
            message: message(7, grace, 'Ready?'),
            document: message(7, grace, 'Ready?').document,
        });
        expect(reads()).toEqual([]);

        seen('visible');
        expect(reads().map(([config]) => config.data)).toEqual([{ up_to: 7 }]);
    });

    it('puts a conversation it didn’t list at the top with one request, and leaves one in the archive there', async () => {
        const archived = { ...opened(direct(12, alan, null), []), messages: undefined };
        archived.membership = { ...archived.membership, conversation_id: 12, archived_at: '2026-12-14T08:00:00Z' };
        archived.conversation = { ...archived.conversation, id: 12 };
        const fresh = { ...opened(direct(13, grace, null), []), messages: undefined };
        fresh.conversation = { ...fresh.conversation, id: 13 };
        fresh.membership = { ...fresh.membership, conversation_id: 13, unread_count: 1 };
        const requests = server(({ url }) =>
            url === '/chat/conversations/12'
                ? { body: archived }
                : url === '/chat/conversations/13'
                  ? { body: fresh }
                  : undefined,
        );
        show(locale, { conversations: [direct(10, grace, null)] });
        const shownOf = (url: string) => requests.mock.calls.filter(([config]) => config.url === url);

        for (const id of [20, 21]) {
            channel().emit('MessageSent', {
                conversation_id: 12,
                message: message(id, alan, 'Archived', 12),
                document: message(id, alan, 'Archived', 12).document,
            });
            await waitFor(() => expect(shownOf('/chat/conversations/12')).toHaveLength(1));
        }
        channel().emit('MessageSent', {
            conversation_id: 13,
            message: message(30, grace, 'New here', 13),
            document: message(30, grace, 'New here', 13).document,
        });

        await waitFor(() => expect(links()).toHaveLength(2));
        expect(links()[0].getAttribute('href')).toBe('/chat/conversations/13');
        expect(within(links()[0]).getByText('New here')).toBeTruthy();
        expect(within(links()[0]).getByLabelText(t('chat.list.unread', { count: 1 }))).toBeTruthy();
        expect(screen.queryByText('Archived')).toBeNull();
        expect(reload).not.toHaveBeenCalled();
    });

    it('says in a toast when marking read or reading the pins fails, and marks read again once seen', async () => {
        const requests = server(({ url }) =>
            url.endsWith('/read') || url.endsWith('/pins')
                ? { status: 503, body: { message: 'Service Unavailable' } }
                : undefined,
        );
        const row = direct(10, grace, message(5, grace, 'Hello'));
        show(locale, { conversations: [row], opened: opened(row, [message(5, grace, 'Hello')]) });

        await waitFor(() =>
            expect(flash.mock.calls.filter(([, toast]) => (toast as { type: string }).type === 'error')).toHaveLength(
                2,
            ),
        );

        seen('visible');
        expect(requests.mock.calls.filter(([config]) => config.url.endsWith('/read'))).toHaveLength(2);
    });

    it('lists a conversation it didn’t list with the newest of two messages that arrive at once', async () => {
        const fresh = { ...opened(direct(13, grace, null), []), messages: undefined };
        fresh.conversation = { ...fresh.conversation, id: 13 };
        fresh.membership = { ...fresh.membership, conversation_id: 13 };
        server(({ url }) => (url === '/chat/conversations/13' ? { body: fresh } : undefined));
        show(locale, { conversations: [direct(10, grace, null)] });

        for (const [id, text] of [
            [30, 'First'],
            [31, 'Second'],
        ] as const) {
            channel().emit('MessageSent', {
                conversation_id: 13,
                message: message(id, grace, text, 13),
                document: message(id, grace, text, 13).document,
            });
        }

        await waitFor(() => expect(links()).toHaveLength(2));
        await waitFor(() => expect(within(links()[0]).getByText('Second')).toBeTruthy());
    });

    it('opens a panel at its own address, which Back closes and a link opens again', async () => {
        const back = vi.spyOn(window.history, 'back').mockImplementation(() => undefined);
        server();
        const row = direct(10, grace, null);
        const page = show(locale, { conversations: [row], opened: opened(row, []) }, '/chat/conversations/10');

        await userEvent.click(screen.getByRole('button', { name: t('chat.panels.pins') }));
        expect(page.address()).toBe('/chat/conversations/10?panel=pins');
        expect(await screen.findByRole('dialog', { name: t('chat.panels.pins') })).toBeTruthy();
        expect(push).toHaveBeenCalledOnce();
        expect(replace).not.toHaveBeenCalled();

        await userEvent.click(screen.getByRole('button', { name: 'Close' }));
        expect(back).toHaveBeenCalledOnce();
        page.unmount();

        show(locale, { conversations: [row], opened: opened(row, []) }, '/chat/conversations/10?panel=bookmarks');
        expect(await screen.findByRole('dialog', { name: t('chat.panels.bookmarks') })).toBeTruthy();
    });

    it('closes a thread at its address that isn’t there for the reader, and says so', async () => {
        server(({ url }) =>
            url === '/chat/messages/99/thread' ? { status: 404, body: { message: 'Not Found' } } : undefined,
        );
        const row = direct(10, grace, null);
        const page = show(
            locale,
            { conversations: [row], opened: opened(row, []) },
            '/chat/conversations/10?thread=99',
        );

        await waitFor(() => expect(page.address()).toBe('/chat/conversations/10'));
        expect(screen.queryByRole('dialog')).toBeNull();
        expect(flash.mock.calls.filter(([, toast]) => (toast as { type: string }).type === 'error')).toHaveLength(1);
    });

    it('keeps the thread opened since when an earlier one turns out not to be there', async () => {
        const root = { ...message(5, grace, 'Plan?'), thread_reply_count: 2 };
        let answered: (value: void) => void = () => undefined;
        const answers = new Promise<void>((resolve) => (answered = resolve));
        const requests = server(({ url }) =>
            url === '/chat/messages/5/thread'
                ? { body: { root, replies: { messages: [], has_more: false } } }
                : url === '/chat/messages/99/thread'
                  ? { status: 404, body: { message: 'Not Found' } }
                  : undefined,
        );
        const answer = requests.getMockImplementation()!;
        requests.mockImplementation(async (config) => {
            if (config.url === '/chat/messages/99/thread') {
                await answers;
            }
            return answer(config);
        });
        const row = direct(10, grace, root);
        const page = show(
            locale,
            { conversations: [row], opened: opened(row, [root]) },
            '/chat/conversations/10?thread=99',
        );

        await userEvent.click(screen.getByRole('button', { name: t('chat.thread.replies_other', { count: 2 }) }));
        await act(async () => answered());

        expect(page.address()).toBe('/chat/conversations/10?thread=5');
        expect(await screen.findByRole('dialog', { name: t('chat.thread.title') })).toBeTruthy();
        expect(flash).not.toHaveBeenCalled();
    });

    it('closes a thread that isn’t there at the address the page has by then', async () => {
        let answered: (value: void) => void = () => undefined;
        const answers = new Promise<void>((resolve) => (answered = resolve));
        const requests = server(({ url }) =>
            url === '/chat/messages/99/thread' ? { status: 404, body: { message: 'Not Found' } } : undefined,
        );
        const answer = requests.getMockImplementation()!;
        requests.mockImplementation(async (config) => {
            await answers;
            return answer(config);
        });
        const row = direct(10, grace, null);
        const page = show(
            locale,
            { conversations: [row], opened: opened(row, []) },
            '/chat/conversations/10?thread=99',
        );

        act(() => push({ url: '/chat/conversations/10?thread=99&from=list' }));
        await act(async () => answered());

        await waitFor(() => expect(page.address()).toBe('/chat/conversations/10?from=list'));
    });

    it('asks again after a while, and after a reconnect, whether a conversation is still in the archive', async () => {
        vi.useFakeTimers({ shouldAdvanceTime: true });
        let archivedAt: string | null = '2026-12-14T08:00:00Z';
        const shown = () => {
            const it = { ...opened(direct(12, alan, null), []), messages: undefined };
            it.conversation = { ...it.conversation, id: 12 };
            it.membership = { ...it.membership, conversation_id: 12, archived_at: archivedAt };
            return it;
        };
        const requests = server(({ url }) => (url === '/chat/conversations/12' ? { body: shown() } : undefined));
        const page = show(locale, { conversations: [direct(10, grace, null)] });
        const asked = () => requests.mock.calls.filter(([config]) => config.url === '/chat/conversations/12').length;
        const said = (id: number, text: string) =>
            channel().emit('MessageSent', {
                conversation_id: 12,
                message: message(id, alan, text, 12),
                document: message(id, alan, text, 12).document,
            });

        said(20, 'Archived');
        await waitFor(() => expect(asked()).toBe(1));
        await act(() => vi.advanceTimersByTimeAsync(299_000));
        said(21, 'Still archived');
        expect(asked()).toBe(1);

        vi.mocked(useConnectionStatus).mockReturnValue('reconnecting');
        page.visit({});
        vi.mocked(useConnectionStatus).mockReturnValue('connected');
        page.visit({});
        said(22, 'Asked after the reconnect');
        await waitFor(() => expect(asked()).toBe(2));

        archivedAt = null;
        await act(() => vi.advanceTimersByTimeAsync(300_000));
        said(23, 'Back from the archive');
        await waitFor(() => expect(links()).toHaveLength(2));
        expect(asked()).toBe(3);
        expect(within(links()[0]).getByText('Back from the archive')).toBeTruthy();
    });

    it('says in one toast that typing fails, again only after it worked once more', async () => {
        vi.useFakeTimers({ shouldAdvanceTime: true });
        let failing = true;
        server(({ url }) =>
            failing && url.endsWith('/typing') ? { status: 503, body: { message: 'Service Unavailable' } } : undefined,
        );
        const row = direct(10, grace, null);
        show(locale, { conversations: [row], opened: opened(row, []) });
        const composer = screen.getByRole('textbox', { name: t('chat.composer.label') });
        const errors = () => flash.mock.calls.filter(([, toast]) => (toast as { type: string }).type === 'error');
        const typed = async (text: string) => {
            fireEvent.change(composer, { target: { value: text } });
            await act(() => vi.advanceTimersByTimeAsync(4_001));
        };

        await typed('a');
        await typed('ab');
        await typed('abc');
        expect(errors()).toHaveLength(1);
        failing = false;
        await typed('abcd');
        failing = true;
        await typed('abcde');
        expect(errors()).toHaveLength(2);
    });

    it('shows the status the reader set at once, and one they cleared no more', async () => {
        server(({ method, url }) =>
            method === 'put' && url === '/chat/status'
                ? { body: { availability: 'busy', note: null, until: null } }
                : undefined,
        );
        const row = direct(10, grace, null);
        show(locale, {
            conversations: [row],
            opened: opened(row, []),
            statuses: [{ member: grace, availability: 'away', note: 'Lunch', until: null }],
        });

        await userEvent.click(screen.getByRole('button', { name: t('chat.status.available') }));
        await userEvent.selectOptions(screen.getByLabelText(t('chat.status.availability')), 'busy');
        await userEvent.click(screen.getByRole('button', { name: t('chat.status.save') }));
        expect(await screen.findByRole('button', { name: t('chat.status.busy') })).toBeTruthy();

        channel().emit('StatusChanged', { member: grace, status: null });
        expect(screen.queryByText('Lunch')).toBeNull();
    });
});
