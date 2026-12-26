import { usePage } from '@inertiajs/react';
import { render, screen, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vite-plus/test';

import { type ChatMember, type ChatShownMessage } from '@/wayfinder/pages';

import Index from '../../pages/vendor/chat/Index';
import { ConversationPanel } from '../../vendor/chat/embedded';
import { ChatSlots } from '../../vendor/chat/slots';

import { ada, alan, channel, direct, grace, message, opened, people, server, show, words } from '../chat';

/** The line of a call `caller` made, which nobody took. */
function call(id: number, caller: ChatMember, conversation = 10): ChatShownMessage {
    return {
        ...message(id, grace, '', conversation),
        author: null,
        kind: 'call',
        body: null,
        document: null,
        call: { id: 7, caller, outcome: 'missed', at: '2026-12-15T07:58:00Z' },
    };
}

describe.each(['de', 'en'])('a call nobody took (%s)', (locale) => {
    const t = words(locale);
    const history = () => screen.getByRole('list', { name: t('chat.history.label') });
    const list = () => screen.getByRole('navigation', { name: t('chat.list.label') });

    /** The page with the conversation of `line` open, in an application that calls back. */
    function openWith(line: ChatShownMessage) {
        server();
        vi.mocked(usePage).mockImplementation(
            () =>
                ({ url: '/chat/conversations/10', props: { locale, errors: {} } }) as unknown as ReturnType<
                    typeof usePage
                >,
        );
        const row = direct(10, grace, line);
        render(
            <ChatSlots.Provider
                value={{ callBack: (conversation) => <button type="button">Call back {conversation.id}</button> }}
            >
                <Index
                    me={{ member: ada, abilities: [] }}
                    conversations={[row]}
                    people={people}
                    statuses={[]}
                    online={[]}
                    opened={opened(row, [line])}
                    base="/chat"
                />
            </ChatSlots.Provider>,
        );
    }

    it('says to who was called that they missed it and when, and calls back', () => {
        const line = call(5, grace);
        openWith(line);

        const item = within(history()).getByRole('listitem');
        expect(within(item).getByText(t('chat.call.missed'))).toBeTruthy();
        expect(item.querySelector('time')?.getAttribute('datetime')).toBe('2026-12-15T07:58:00Z');
        expect(within(item).getByRole('button', { name: 'Call back 10' })).toBeTruthy();
        expect(within(item).queryByText(t('chat.message.deleted_account'))).toBeNull();
        expect(within(list()).getByText(t('chat.call.missed'))).toBeTruthy();
    });

    it('says to the caller that nobody took it, with nothing to call back', () => {
        openWith(call(5, ada));

        const item = within(history()).getByRole('listitem');
        expect(within(item).getByText(t('chat.call.not_answered'))).toBeTruthy();
        expect(within(item).queryByRole('button')).toBeNull();
        expect(within(list()).getByText(t('chat.call.not_answered'))).toBeTruthy();
    });

    it('stands without a button in a page of the application, such as the call itself', () => {
        server();
        vi.mocked(usePage).mockImplementation(
            () => ({ url: '/meetings/7/room', props: { locale, errors: {} } }) as unknown as ReturnType<typeof usePage>,
        );
        const line = call(5, grace);
        render(
            <ChatSlots.Provider value={{ callBack: () => <button type="button">Call back</button> }}>
                <ConversationPanel
                    embedded={{
                        me: { member: ada, abilities: [] },
                        opened: opened(direct(10, grace, line), [line]),
                        base: '/chat',
                    }}
                />
            </ChatSlots.Provider>,
        );

        expect(screen.getByText(t('chat.call.missed'))).toBeTruthy();
        expect(screen.queryByRole('button', { name: 'Call back' })).toBeNull();
    });

    it.each(['MessageDeleted', 'MessagesForgotten'] as const)('says nothing of the call after %s', (event) => {
        openWith(call(5, grace));

        if (event === 'MessageDeleted') {
            channel().emit(event, { conversation_id: 10, message_id: 5, deleted_by: grace, by_moderator: true });
        } else {
            channel().emit(event, { conversation_id: 10, message_ids: [5] });
        }

        const item = within(history()).getByRole('listitem');
        expect(item.textContent).toBe(t('chat.message.deleted'));
        expect(within(list()).getByText(t('chat.message.deleted'))).toBeTruthy();
    });

    it('is unread for who was called, not for the caller', () => {
        server();
        show(locale, { conversations: [direct(10, grace, null), direct(11, alan, null)] });

        const own = channel();
        own.emit('MessageSent', { conversation_id: 10, message: call(5, grace, 10), document: null });
        own.emit('MessageSent', { conversation_id: 11, message: call(6, ada, 11), document: null });

        const [first, second] = within(list()).getAllByRole('link');
        expect(first.getAttribute('href')).toBe('/chat/conversations/11');
        expect(within(first).queryByLabelText(t('chat.list.unread', { count: 1 }))).toBeNull();
        expect(within(second).getByLabelText(t('chat.list.unread', { count: 1 }))).toBeTruthy();
    });
});
