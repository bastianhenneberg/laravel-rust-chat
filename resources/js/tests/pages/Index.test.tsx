import { router } from '@inertiajs/react';
import { act, fireEvent, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vite-plus/test';

import { type ChatShownThread } from '../../vendor/chat/answers';

import { ada, alan, channel, direct, grace, message, opened, server, show, words } from '../chat';

const flash = vi.spyOn(router, 'flash');

const TURNED_AROUND = 'Remove the character that turns this text around.';

describe.each(['de', 'en'])('the chat (%s)', (locale) => {
    const t = words(locale);

    it('says so when there is no conversation yet, and none is open', () => {
        server();
        show(locale);

        expect(screen.getByRole('heading', { level: 1, name: t('chat.title') })).toBeTruthy();
        expect(screen.getByText(t('chat.list.empty'))).toBeTruthy();
        expect(screen.getByText(t('chat.none_open'))).toBeTruthy();
        expect(screen.getByRole('button', { name: t('chat.start.open') })).toBeTruthy();
    });

    it('lists each conversation after whom it is with, its last message and what is unread', () => {
        server();
        show(locale, {
            conversations: [direct(10, grace, message(5, grace, 'Ship it'), 2), direct(11, alan, null)],
            statuses: [{ member: grace, availability: 'busy', note: null, until: null }],
        });

        const list = screen.getByRole('navigation', { name: t('chat.list.label') });
        const links = within(list).getAllByRole('link');
        expect(links.map((link) => link.getAttribute('href'))).toEqual([
            '/chat/conversations/10',
            '/chat/conversations/11',
        ]);
        expect(within(links[0]).getByText('Grace Hopper')).toBeTruthy();
        expect(within(links[0]).getByText('Ship it')).toBeTruthy();
        expect(within(links[0]).getByLabelText(t('chat.list.unread', { count: 2 }))).toBeTruthy();
        expect(within(links[1]).getByText(t('chat.list.no_messages'))).toBeTruthy();
        expect(within(links[0]).getByRole('img', { name: t('chat.status.offline') })).toBeTruthy();
    });

    it('shows a message that arrives in the open conversation at once, and counts one elsewhere as unread', () => {
        server();
        const row = direct(10, grace, message(5, grace, 'Hello'));
        show(locale, {
            conversations: [row, direct(11, alan, message(6, alan, 'Morning'))],
            opened: opened(row, [message(5, grace, 'Hello')]),
        });

        channel().emit('MessageSent', {
            conversation_id: 10,
            message: message(7, grace, 'Ready?'),
            document: message(7, grace, 'Ready?').document,
        });
        channel().emit('MessageSent', {
            conversation_id: 11,
            message: message(8, alan, 'Lunch?', 11),
            document: null,
        });

        const history = screen.getByRole('list', { name: t('chat.history.label') });
        expect(within(history).getByText('Ready?')).toBeTruthy();
        const links = within(screen.getByRole('navigation', { name: t('chat.list.label') })).getAllByRole('link');
        expect(within(links[0]).getByText('Lunch?')).toBeTruthy();
        expect(within(links[0]).getByLabelText(t('chat.list.unread', { count: 1 }))).toBeTruthy();
    });

    it('heads an open conversation with its whole name, a way back to the list and its pinned messages', () => {
        server();
        const row = direct(10, grace, null);
        show(locale, { conversations: [row], opened: opened(row, []) }, '/chat/conversations/10');
        const header = within(screen.getByRole('region', { name: 'Grace Hopper' }));

        expect(header.getByRole('heading', { name: 'Grace Hopper' })).toBeTruthy();
        expect(header.getByRole('link', { name: t('chat.back') }).getAttribute('href')).toBe('/chat');
        expect(header.getByRole('link', { name: t('chat.back') }).textContent).toBe('');
        expect(header.getByRole('button', { name: t('chat.panels.pins') })).toBeTruthy();
    });

    it('shows who is typing, and their status as it changes', () => {
        server();
        const row = direct(10, grace, null);
        show(locale, { conversations: [row], opened: opened(row, []) });

        channel().emit('Typing', { conversation_id: 10, member: grace });
        channel().emit('StatusChanged', {
            member: grace,
            status: { availability: 'away', note: 'Lunch', until: null },
        });

        expect(screen.getByText(t('chat.typing', { names: 'Grace Hopper' }))).toBeTruthy();
        expect(screen.getByText('Lunch')).toBeTruthy();
        expect(
            within(screen.getByRole('region', { name: 'Grace Hopper' })).getByText(t('chat.history.empty')),
        ).toBeTruthy();
    });

    it('names the character that turns a text around in the reader’s language, below the message and in a toast', async () => {
        const requests = server(({ method }) =>
            method === 'post'
                ? { status: 422, body: { message: TURNED_AROUND, errors: { body: [TURNED_AROUND] } } }
                : undefined,
        );
        const row = direct(10, grace, null);
        show(locale, { conversations: [row], opened: opened(row, []) });

        const composer = screen.getByRole('textbox', { name: t('chat.composer.label') });
        await userEvent.type(composer, 'invoice‮fdp.exe{Enter}');

        expect((await screen.findByRole('alert')).textContent).toBe(t('chat.errors.text_turned_around'));
        expect(composer.getAttribute('aria-invalid')).toBe('true');
        expect((composer as HTMLTextAreaElement).value).toBe('invoice‮fdp.exe');
        expect(requests).toHaveBeenCalledWith(
            expect.objectContaining({ method: 'post', url: '/chat/conversations/10/messages' }),
        );
        expect(flash).toHaveBeenCalledWith('toast', {
            type: 'error',
            message: 'chat.toasts.refused',
            replace: { reason: t('chat.errors.text_turned_around') },
        });
    });

    it('sends a message, shows it, and shows no toast for it', async () => {
        const sent = message(9, ada, 'On my way');
        server(({ method }) => (method === 'post' ? { status: 201, body: sent } : undefined));
        const row = direct(10, grace, null);
        show(locale, { conversations: [row], opened: opened(row, []) });

        await userEvent.type(screen.getByRole('textbox', { name: t('chat.composer.label') }), 'On my way{Enter}');

        const history = await screen.findByRole('list', { name: t('chat.history.label') });
        expect(within(history).getByText('On my way')).toBeTruthy();
        expect((screen.getByRole('textbox', { name: t('chat.composer.label') }) as HTMLTextAreaElement).value).toBe('');
        expect(flash).not.toHaveBeenCalled();
    });

    it('keeps no draft of a message sent with the button', async () => {
        const requests = server(({ method }) =>
            method === 'post' ? { status: 201, body: message(9, ada, 'On my way') } : undefined,
        );
        const row = direct(10, grace, null);
        const page = show(locale, { conversations: [row], opened: opened(row, []) });

        await userEvent.type(screen.getByRole('textbox', { name: t('chat.composer.label') }), 'On my way');
        await userEvent.click(screen.getByRole('button', { name: t('chat.composer.send') }));
        const history = await screen.findByRole('list', { name: t('chat.history.label') });
        await within(history).findByText('On my way');
        page.unmount();

        const urls = requests.mock.calls.map(([config]) => config.url);
        expect(urls).toContain('/chat/conversations/10/messages');
        expect(urls.filter((url) => url.endsWith('/draft'))).toEqual([]);
    });

    it('waits with a text whose answer was lost, and sends it again under the same key', async () => {
        let answer: (value: void) => void = () => undefined;
        let attempts = 0;
        const requests = server(({ method }) =>
            method === 'post' ? { status: 201, body: message(9, ada, 'First') } : undefined,
        );
        requests.mockImplementation(async (config) => {
            if (!config.url.endsWith('/messages')) {
                return { status: 204, data: '', headers: {} };
            }
            attempts += 1;
            if (attempts === 1) {
                throw Object.assign(new Error('lost'), { response: undefined });
            }
            await new Promise((resolve) => (answer = resolve));
            return { status: 201, data: JSON.stringify(message(9, ada, 'First')), headers: {} };
        });
        const row = direct(10, grace, null);
        show(locale, { conversations: [row], opened: opened(row, []) });
        const composer = screen.getByRole('textbox', { name: t('chat.composer.label') });

        await userEvent.type(composer, 'First{Enter}');
        await screen.findByText(t('chat.offline.waiting'));
        await waitFor(() => expect(attempts).toBe(2));
        await userEvent.type(composer, 'Second');
        await act(async () => answer());

        await waitFor(() => expect(screen.queryByText(t('chat.offline.waiting'))).toBeNull());
        expect((composer as HTMLTextAreaElement).value).toBe('Second');
        expect(flash).toHaveBeenCalledWith('toast', { type: 'success', message: 'chat.toasts.queued', replace: {} });
        expect(flash).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'chat.toasts.queued_sent',
            replace: {},
        });
        const sent = requests.mock.calls.map(([config]) => config).filter((config) => config.url.endsWith('/messages'));
        expect(sent).toHaveLength(2);
        expect((sent[0].data as { client_ref: string }).client_ref).toBe(
            (sent[1].data as { client_ref: string }).client_ref,
        );
    });

    it('marks the next conversation as read, and drops what a slow answer brings for the one before', async () => {
        let older: (value: unknown) => void = () => undefined;
        const requests = server();
        requests.mockImplementation(async (config) => {
            if (config.url.includes('?before=')) {
                await new Promise((resolve) => (older = resolve));
                return {
                    status: 200,
                    data: JSON.stringify({ messages: [message(1, grace, 'From before')], has_more: false }),
                    headers: {},
                };
            }
            return { status: 204, data: '', headers: {} };
        });
        const first = direct(10, grace, message(900, grace, 'Late in A'));
        const next = direct(11, alan, message(850, alan, 'Earlier in B', 11), 1);
        const page = show(locale, {
            conversations: [first, next],
            opened: opened(first, [message(900, grace, 'Late in A')], true),
        });

        await userEvent.click(screen.getByRole('button', { name: t('chat.history.older') }));
        page.visit({ opened: opened(next, [message(850, alan, 'Earlier in B', 11)]) });
        await act(async () => older(undefined));

        await waitFor(() =>
            expect(requests.mock.calls.map(([config]) => config.url)).toContain('/chat/conversations/11/read'),
        );
        expect(screen.queryByText('From before')).toBeNull();
    });

    it('keeps what was written as the draft after a pause and when the conversation is left', async () => {
        vi.useFakeTimers({ shouldAdvanceTime: true });
        const requests = server();
        const row = direct(10, grace, null);
        const page = show(locale, { conversations: [row], opened: opened(row, []) });
        const composer = screen.getByRole('textbox', { name: t('chat.composer.label') });

        fireEvent.change(composer, { target: { value: 'Half a thought' } });
        await act(() => vi.advanceTimersByTimeAsync(1000));
        fireEvent.change(composer, { target: { value: 'Half a thought, and more' } });
        page.unmount();

        const drafts = requests.mock.calls.map(([config]) => config).filter((config) => config.url.endsWith('/draft'));
        expect(drafts.map((config) => config.data)).toEqual([
            { draft: 'Half a thought' },
            { draft: 'Half a thought, and more' },
        ]);
        expect(flash).not.toHaveBeenCalled();
    });

    it('shows a kept draft in the list and in the composer when the conversation opens again', () => {
        server();
        const row = direct(10, grace, null);
        row.membership.draft = 'Half a thought';
        show(locale, { conversations: [row], opened: opened(row, []) });

        expect(screen.getByText(t('chat.list.draft', { text: 'Half a thought' }))).toBeTruthy();
        expect((screen.getByRole('textbox', { name: t('chat.composer.label') }) as HTMLTextAreaElement).value).toBe(
            'Half a thought',
        );
    });

    it('opens a thread with its replies, the earlier ones on request, and shows a reply that arrives in it', async () => {
        const root = { ...message(5, grace, 'Plan for Monday?'), thread_reply_count: 2 };
        const first = { ...message(6, ada, 'Who comes?'), thread_root_id: 5 };
        const reply = { ...message(7, ada, 'Standup at nine'), thread_root_id: 5 };
        const latest: ChatShownThread = { root, replies: { messages: [reply], has_more: true } };
        const earlier: ChatShownThread = { root, replies: { messages: [first], has_more: false } };
        server(({ url }) =>
            url === '/chat/messages/5/thread'
                ? { body: latest }
                : url === '/chat/messages/5/thread?before=7'
                  ? { body: earlier }
                  : undefined,
        );
        const row = direct(10, grace, root);
        show(locale, { conversations: [row], opened: opened(row, [root]) });

        await userEvent.click(screen.getByRole('button', { name: t('chat.thread.replies_other', { count: 2 }) }));
        const thread = await screen.findByRole('list', { name: t('chat.thread.label') });
        expect(await within(thread).findByText('Standup at nine')).toBeTruthy();

        await userEvent.click(within(thread).getByRole('button', { name: t('chat.thread.earlier') }));
        expect(await within(thread).findByText('Who comes?')).toBeTruthy();
        expect(within(thread).queryByRole('button', { name: t('chat.thread.earlier') })).toBeNull();

        const late = { ...message(8, grace, 'Make it ten'), thread_root_id: 5 };
        channel().emit('MessageSent', { conversation_id: 10, message: late, document: late.document });

        expect(within(thread).getByText('Make it ten')).toBeTruthy();
        expect(screen.getAllByRole('button', { name: t('chat.thread.replies_other', { count: 3 }) }).length).toBe(1);
    });

    it('searches the messages and says when nothing is found', async () => {
        const found = message(5, grace, 'The invoice is paid');
        server(({ url }) =>
            url.startsWith('/chat/search?q=invoice')
                ? { body: { messages: [found], has_more: false, authors: [] } }
                : url.startsWith('/chat/search')
                  ? { body: { messages: [], has_more: false, authors: [] } }
                  : undefined,
        );
        show(locale, { conversations: [direct(10, grace, null)] });

        const search = screen.getByRole('searchbox', { name: t('chat.search.label') });
        await userEvent.type(search, 'invoice{Enter}');
        const panel = await screen.findByRole('dialog', { name: t('chat.search.title') });
        expect(await within(panel).findByText('The invoice is paid')).toBeTruthy();
        expect(
            within(panel)
                .getByRole('link', { name: t('chat.panels.open') })
                .getAttribute('href'),
        ).toBe('/chat/conversations/10');

        await userEvent.clear(search);
        await userEvent.type(search, 'nothing{Enter}');
        expect(await screen.findByText(t('chat.search.nothing'))).toBeTruthy();
    });

    it('takes a bookmark away with a toast, and the message out of the list', async () => {
        const requests = server(({ url }) =>
            url === '/chat/bookmarks'
                ? { body: { messages: [message(5, grace, 'Keep this')], has_more: false, authors: [] } }
                : undefined,
        );
        show(locale, { conversations: [direct(10, grace, null)] });

        await userEvent.click(screen.getByRole('button', { name: t('chat.panels.bookmarks') }));
        const panel = await screen.findByRole('dialog', { name: t('chat.panels.bookmarks') });
        await userEvent.click(await within(panel).findByRole('button', { name: t('chat.message.unbookmark') }));

        await waitFor(() =>
            expect(flash).toHaveBeenLastCalledWith('toast', {
                type: 'success',
                message: 'chat.toasts.unbookmarked',
                replace: {},
            }),
        );
        expect(within(panel).queryByText('Keep this')).toBeNull();
        expect(requests).toHaveBeenCalledWith(
            expect.objectContaining({ method: 'delete', url: '/chat/messages/5/bookmark' }),
        );
    });

    it('says in a toast when looking for people fails', async () => {
        server(({ url }) =>
            url.startsWith('/chat/people') ? { status: 429, body: { message: 'Too Many Attempts.' } } : undefined,
        );
        show(locale);

        await userEvent.click(screen.getByRole('button', { name: t('chat.start.open') }));
        await userEvent.type(await screen.findByLabelText(t('chat.start.search')), 'Gra');

        await waitFor(() =>
            expect(flash).toHaveBeenLastCalledWith(
                'toast',
                expect.objectContaining({ type: 'error', message: 'chat.toasts.refused' }),
            ),
        );
    });

    it('stops showing a status once its time is up', async () => {
        vi.useFakeTimers({ shouldAdvanceTime: true });
        server();
        const row = direct(10, grace, null);
        const until = new Date(Date.now() + 60_000).toISOString();
        show(locale, {
            conversations: [row],
            opened: opened(row, []),
            statuses: [{ member: grace, availability: 'busy', note: 'In a meeting', until }],
        });
        expect(screen.getByText('In a meeting')).toBeTruthy();

        await act(() => vi.advanceTimersByTimeAsync(61_000));

        expect(screen.queryByText('In a meeting')).toBeNull();
    });

    it('sets a status with a toast, and names a note that turns around', async () => {
        const requests = server(({ method, data }) =>
            method === 'put' && (data as { note?: string | null } | undefined)?.note?.includes('‮')
                ? { status: 422, body: { message: TURNED_AROUND, errors: { note: [TURNED_AROUND] } } }
                : undefined,
        );
        show(locale);

        await userEvent.click(screen.getByRole('button', { name: t('chat.status.available') }));
        await userEvent.selectOptions(screen.getByLabelText(t('chat.status.availability')), 'busy');
        await userEvent.type(screen.getByLabelText(t('chat.status.note')), 'In a ‮workshop');
        await userEvent.click(screen.getByRole('button', { name: t('chat.status.save') }));

        expect((await screen.findByRole('alert')).textContent).toBe(t('chat.errors.text_turned_around'));

        await userEvent.clear(screen.getByLabelText(t('chat.status.note')));
        await userEvent.type(screen.getByLabelText(t('chat.status.note')), 'In a workshop');
        await userEvent.click(screen.getByRole('button', { name: t('chat.status.save') }));

        await waitFor(() =>
            expect(flash).toHaveBeenLastCalledWith('toast', {
                type: 'success',
                message: 'chat.toasts.status_set',
                replace: {},
            }),
        );
        expect(requests).toHaveBeenLastCalledWith(
            expect.objectContaining({
                method: 'put',
                url: '/chat/status',
                data: { availability: 'busy', note: 'In a workshop', until: null },
            }),
        );
    });
});
