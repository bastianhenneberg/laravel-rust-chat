import { screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vite-plus/test';

import { type ChatMember } from '@/wayfinder/pages';

import { direct, grace, message, opened, people, server, show, words } from '../chat';

const assistant: ChatMember = { kind: 'agent', id: 1 };
const everyone = [...people, { member: assistant, name: 'Assistant', avatar_url: null }];

describe.each(['de', 'en'])('an AI agent (%s)', (locale) => {
    const t = words(locale);

    it('carries its badge in the list, the header and its messages, and a person carries none', () => {
        server();
        const answered = message(5, assistant, 'Here is the summary');
        const asked = message(4, grace, 'Can you sum it up?');
        const withAssistant = direct(10, assistant, answered);
        const withGrace = direct(11, grace, asked);
        show(locale, {
            people: everyone,
            conversations: [withAssistant, withGrace],
            opened: { ...opened(withAssistant, [asked, answered]), profiles: everyone },
        });

        const list = screen.getByRole('navigation', { name: t('chat.list.label') });
        const rows = within(list).getAllByRole('link');
        expect(within(rows[0]).getByText(t('chat.agent'))).toBeTruthy();
        expect(within(rows[1]).queryByText(t('chat.agent'))).toBeNull();
        const header = screen.getByRole('heading', { level: 2, name: 'Assistant' }).parentElement;
        expect(within(header!).getByText(t('chat.agent')).getAttribute('title')).toBe(t('chat.agent_hint'));
        const history = screen.getByRole('list', { name: t('chat.history.label') });
        const fromAssistant = within(history).getByRole('listitem', {
            name: t('chat.message.from', { name: 'Assistant' }),
        });
        const fromGrace = within(history).getByRole('listitem', {
            name: t('chat.message.from', { name: 'Grace Hopper' }),
        });
        expect(within(fromAssistant).getByText(t('chat.agent'))).toBeTruthy();
        expect(within(fromGrace).queryByText(t('chat.agent'))).toBeNull();
    });
});
