import { screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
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

    it('carries its badge among the messages found, and a person carries none', async () => {
        server(({ url }) =>
            url.startsWith('/chat/search')
                ? {
                      body: {
                          messages: [message(5, assistant, 'The invoice is paid'), message(4, grace, 'Which invoice?')],
                          has_more: false,
                          authors: everyone,
                      },
                  }
                : undefined,
        );
        show(locale, { people: everyone, conversations: [direct(10, assistant, null)] });

        await userEvent.type(screen.getByRole('searchbox', { name: t('chat.search.label') }), 'invoice{Enter}');
        const panel = await screen.findByRole('dialog', { name: t('chat.search.title') });
        const fromAssistant = (await within(panel).findByText('The invoice is paid')).closest('li');
        const fromGrace = within(panel).getByText('Which invoice?').closest('li');
        expect(within(fromAssistant!).getByText(t('chat.agent'))).toBeTruthy();
        expect(within(fromGrace!).queryByText(t('chat.agent'))).toBeNull();
    });

    it('carries its badge among the people found to start a conversation with', async () => {
        server(({ url }) =>
            url.startsWith('/chat/people') ? { body: [everyone[everyone.length - 1], people[0]] } : undefined,
        );
        show(locale, { people: everyone });

        await userEvent.click(screen.getByRole('button', { name: t('chat.start.open') }));
        await userEvent.type(await screen.findByLabelText(t('chat.start.search')), 'As');
        const found = (await screen.findByText('Assistant')).closest('li');
        expect(within(found!).getByText(t('chat.agent'))).toBeTruthy();
        const person = screen.getByText(people[0].name).closest('li');
        expect(within(person!).queryByText(t('chat.agent'))).toBeNull();
    });
});
