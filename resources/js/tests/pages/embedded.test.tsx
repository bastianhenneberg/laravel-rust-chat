import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { usePage } from '@inertiajs/react';
import { describe, expect, it, onTestFinished, vi } from 'vite-plus/test';

import { ConversationPanel } from '../../vendor/chat/embedded';
import { ChatSlots } from '../../vendor/chat/slots';

import Index from '../../pages/vendor/chat/Index';

import { ada, channel, direct, grace, message, opened, people, server, words } from '../chat';
import { subscription } from '../subscription';

function inLocale(locale: string, url = '/meetings/7/room') {
    vi.mocked(usePage).mockImplementation(
        () => ({ url, props: { locale, errors: {} } }) as unknown as ReturnType<typeof usePage>,
    );
}

describe.each(['de', 'en'])('the chat in a page of the application (%s)', (locale) => {
    const t = words(locale);
    const row = direct(10, grace, message(5, grace, 'Hello'));

    it('puts the application’s actions into the header of the open conversation', () => {
        server();
        inLocale(locale, '/chat/conversations/10');
        render(
            <ChatSlots.Provider
                value={{
                    conversationActions: (conversation) => <button type="button">Call in {conversation.id}</button>,
                }}
            >
                <Index
                    me={{ member: ada, abilities: [] }}
                    conversations={[row]}
                    people={people}
                    statuses={[]}
                    online={[]}
                    opened={opened(row, [message(5, grace, 'Hello')])}
                    base="/chat"
                />
            </ChatSlots.Provider>,
        );

        const header = screen.getByRole('region', { name: 'Grace Hopper' }).querySelector('header')!;
        expect(within(header).getByRole('button', { name: 'Call in 10' })).toBeTruthy();
        expect(within(header).getByRole('button', { name: t('chat.panels.pins') })).toBeTruthy();
    });

    it('shows the conversation with its messages, without the chat page’s way back, pins and settings', () => {
        server();
        inLocale(locale);
        render(
            <ConversationPanel
                embedded={{
                    me: { member: ada, abilities: [] },
                    opened: opened(row, [message(5, grace, 'Hello')]),
                    base: '/chat',
                }}
            />,
        );

        const panel = screen.getByRole('region', { name: 'Grace Hopper' });
        expect(within(panel).getByText('Hello')).toBeTruthy();
        expect(within(panel).queryByRole('link', { name: t('chat.back') })).toBeNull();
        expect(within(panel).queryByRole('button', { name: t('chat.panels.pins') })).toBeNull();
        expect(within(panel).getByRole('textbox')).toBeTruthy();
    });

    it('shows a message that arrives on the reader’s channel, and sends what the reader writes', async () => {
        const requests = server((request) =>
            request.method === 'post' && request.url === '/chat/conversations/10/messages'
                ? { body: message(8, ada, 'On my way') }
                : undefined,
        );
        inLocale(locale);
        render(
            <ConversationPanel
                embedded={{
                    me: { member: ada, abilities: [] },
                    opened: opened(row, [message(5, grace, 'Hello')]),
                    base: '/chat',
                }}
            />,
        );

        channel().emit('MessageSent', {
            conversation_id: 10,
            message: message(7, grace, 'Ready?'),
            document: message(7, grace, 'Ready?').document,
        });
        expect(screen.getByText('Ready?')).toBeTruthy();

        await userEvent.type(screen.getByRole('textbox'), 'On my way{Enter}');
        await waitFor(() => expect(screen.getByText('On my way')).toBeTruthy());
        expect(
            requests.mock.calls.some(
                ([request]) => request.method === 'post' && request.url === '/chat/conversations/10/messages',
            ),
        ).toBe(true);
    });

    it('catches up what was sent before its channel was subscribed, and again after a lost connection', async () => {
        const shown = message(5, grace, 'Hello');
        const requests = server(({ url }) => {
            if (url === '/chat/conversations/10/messages?after=5') {
                return { body: { messages: [message(6, grace, 'Meanwhile')], has_more: false } };
            }
            return url === '/chat/conversations/10/messages?after=6'
                ? { body: { messages: [message(7, grace, 'While away')], has_more: false } }
                : undefined;
        });
        inLocale(locale);
        render(
            <ConversationPanel
                embedded={{ me: { member: ada, abilities: [] }, opened: opened(row, [shown]), base: '/chat' }}
            />,
        );
        const history = screen.getByRole('list', { name: t('chat.history.label') });
        expect(within(history).queryByText('Meanwhile')).toBeNull();

        subscription.succeed();

        expect(await within(history).findByText('Meanwhile')).toBeTruthy();

        // The page takes in what it caught up after it is painted, before the connection is lost again.
        await act(async () => {});
        subscription.lose();
        subscription.succeed();

        expect(await within(history).findByText('While away')).toBeTruthy();
        expect(requests.mock.calls.map(([{ url }]) => url).filter((url) => url.includes('after='))).toEqual([
            '/chat/conversations/10/messages?after=5',
            '/chat/conversations/10/messages?after=6',
        ]);
    });

    it('catches up after a lost connection from before the reader’s own message', async () => {
        const shown = message(5, grace, 'Hello');
        const own = message(7, ada, 'Mine');
        const requests = server(({ method, url }) => {
            if (method.toLowerCase() === 'post' && url === '/chat/conversations/10/messages') {
                return { status: 201, body: own };
            }
            return url === '/chat/conversations/10/messages?after=5'
                ? { body: { messages: [message(6, grace, 'Missed'), own], has_more: false } }
                : undefined;
        });
        inLocale(locale);
        render(
            <ConversationPanel
                embedded={{ me: { member: ada, abilities: [] }, opened: opened(row, [shown]), base: '/chat' }}
            />,
        );
        const history = screen.getByRole('list', { name: t('chat.history.label') });
        const text = screen.getByRole('textbox');
        fireEvent.change(text, { target: { value: 'Mine' } });
        fireEvent.keyDown(text, { key: 'Enter' });
        await within(history).findByText('Mine');

        subscription.succeed();

        expect(await within(history).findByText('Missed')).toBeTruthy();
        expect(within(history).getAllByText('Mine')).toHaveLength(1);
        expect(requests.mock.calls.map(([{ url }]) => url)).toContain('/chat/conversations/10/messages?after=5');
    });

    it('shows the newest message once a panel that was hidden is shown, unless the reader had scrolled up', () => {
        let resized = () => {};
        const observed = vi.fn();
        vi.stubGlobal(
            'ResizeObserver',
            class {
                constructor(changed: () => void) {
                    resized = changed;
                }
                observe = observed;
                disconnect() {}
            },
        );
        const height = vi.spyOn(HTMLElement.prototype, 'scrollHeight', 'get').mockReturnValue(0);
        const shown = vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(0);
        onTestFinished(() => {
            height.mockRestore();
            shown.mockRestore();
            vi.unstubAllGlobals();
        });
        server();
        inLocale(locale);
        render(
            <ConversationPanel
                embedded={{
                    me: { member: ada, abilities: [] },
                    opened: opened(row, [message(5, grace, 'Hello')]),
                    base: '/chat',
                }}
            />,
        );
        const history = screen.getByRole('list', { name: t('chat.history.label') });
        const scroller = history.closest<HTMLElement>('.overflow-y-auto')!;
        expect(scroller.scrollTop).toBe(0);
        expect(observed).toHaveBeenCalledWith(scroller);

        height.mockReturnValue(900);
        shown.mockReturnValue(300);
        resized();

        expect(scroller.scrollTop).toBe(900);

        scroller.scrollTop = 100;
        fireEvent.scroll(scroller);
        resized();

        expect(scroller.scrollTop).toBe(100);

        // Closed while the list still scrolls: its last scroll event comes once it is hidden.
        height.mockReturnValue(0);
        shown.mockReturnValue(0);
        fireEvent.scroll(scroller);
        height.mockReturnValue(900);
        shown.mockReturnValue(300);
        resized();

        expect(scroller.scrollTop).toBe(100);
    });

    it('opens a thread on the chat’s page, in a tab of its own', async () => {
        server();
        inLocale(locale);
        const open = vi.spyOn(window, 'open').mockReturnValue(null);
        const root = { ...message(5, grace, 'Hello'), thread_reply_count: 2 };
        render(
            <ConversationPanel
                embedded={{ me: { member: ada, abilities: [] }, opened: opened(row, [root]), base: '/chat' }}
            />,
        );

        await userEvent.click(screen.getByRole('button', { name: t('chat.thread.replies_other', { count: 2 }) }));

        expect(open).toHaveBeenCalledWith('/chat/conversations/10?thread=5', '_blank', 'noopener');
    });
});
