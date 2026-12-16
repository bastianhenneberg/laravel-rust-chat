import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { usePage } from '@inertiajs/react';
import { describe, expect, it, vi } from 'vite-plus/test';

import { ConversationPanel } from '../../vendor/chat/embedded';
import { ChatSlots } from '../../vendor/chat/slots';

import Index from '../../pages/vendor/chat/Index';

import { ada, channel, direct, grace, message, opened, people, server, words } from '../chat';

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
