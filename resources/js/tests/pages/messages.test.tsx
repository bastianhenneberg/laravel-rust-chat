import { screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vite-plus/test';

import { QUICK_REACTIONS } from '../../vendor/chat/message';

import { ada, direct, grace, message, opened, server, show, words } from '../chat';

const vendor = import.meta.glob(['../../vendor/chat/*.{ts,tsx}', '../../pages/vendor/chat/*.tsx'], {
    query: '?raw',
    import: 'default',
    eager: true,
});

describe.each(['de', 'en'])('a message (%s)', (locale) => {
    const t = words(locale);

    it('opens a link in a new tab that learns nothing of the chat, and isolates each run of text', () => {
        server();
        const linked = {
            ...message(5, grace, ''),
            document: {
                blocks: [
                    {
                        type: 'paragraph' as const,
                        content: [
                            { type: 'text' as const, text: 'See ' },
                            {
                                type: 'link' as const,
                                href: 'https://example.com/',
                                content: [{ type: 'text' as const, text: 'the plan' }],
                            },
                        ],
                    },
                ],
            },
        };
        const row = direct(10, grace, linked);
        show(locale, { conversations: [row], opened: opened(row, [linked]) });

        const history = screen.getByRole('list', { name: t('chat.history.label') });
        const link = within(history).getByRole('link', { name: 'the plan' });
        expect(link.getAttribute('href')).toBe('https://example.com/');
        expect(link.getAttribute('target')).toBe('_blank');
        expect(link.getAttribute('rel')).toBe('noopener noreferrer nofollow');
        expect(within(history).getByText('See').tagName).toBe('BDI');
    });

    it('names the channel of a context after the context, which its header links to, before its own title', () => {
        server();
        const said = message(5, grace, 'Kick-off on Monday');
        const project = { title: 'Website relaunch', href: '/projects/7' };
        const untitled = {
            ...direct(10, grace, said),
            counterpart: null,
            conversation: { ...direct(10, grace, said).conversation, kind: 'channel' as const },
            context_link: project,
        };
        const titled = { ...untitled, conversation: { ...untitled.conversation, id: 11, title: 'Launch crew' } };
        show(locale, { conversations: [untitled, titled], opened: opened(untitled, [said]) });

        const list = screen.getByRole('navigation', { name: t('chat.list.label') });
        expect(within(list).getByText('Website relaunch')).toBeTruthy();
        expect(within(list).getByText('Launch crew')).toBeTruthy();
        expect(list.textContent).not.toContain(t('chat.kinds.channel'));
        const header = screen.getByRole('heading', { level: 2, name: 'Website relaunch' });
        expect(within(header).getByRole('link').getAttribute('href')).toBe('/projects/7');
        expect(screen.getAllByText('Website relaunch')).toHaveLength(2);
    });

    it('shows its text in the list without the marks it was written with, and members by name', () => {
        server();
        const written = {
            ...message(5, ada, ''),
            body: '**Ready**, <@p:2>?',
            document: {
                blocks: [
                    {
                        type: 'paragraph' as const,
                        content: [
                            { type: 'strong' as const, content: [{ type: 'text' as const, text: 'Ready' }] },
                            { type: 'text' as const, text: ', ' },
                            { type: 'mention' as const, member: grace },
                            { type: 'text' as const, text: '?' },
                        ],
                    },
                ],
            },
        };
        show(locale, { conversations: [direct(10, grace, written)] });

        const list = screen.getByRole('navigation', { name: t('chat.list.label') });
        expect(within(list).getByText('Ready, @Grace Hopper?')).toBeTruthy();
        expect(list.textContent).not.toContain('<@p:2>');
        expect(list.textContent).not.toContain('**');
    });

    it('keeps a long file name within the message, cut off at its end', () => {
        server();
        const name = `${'Quartalsbericht-'.repeat(8)}final.pdf`;
        const filed = {
            ...message(5, grace, ''),
            body: null,
            document: null,
            attachments: [
                {
                    id: 4,
                    message_id: 5,
                    name,
                    media_type: 'application/pdf',
                    size: 2048,
                    transcript: null,
                    duration_ms: null,
                    created_at: '2026-12-14T09:00:00Z',
                },
            ],
        };
        const row = direct(10, grace, filed);
        show(locale, { conversations: [row], opened: opened(row, [filed]) });

        const shown = within(screen.getByRole('list', { name: t('chat.history.label') })).getByText(name);
        const link = shown.closest('a');
        expect(shown.className.split(' ')).toEqual(expect.arrayContaining(['min-w-0', 'truncate']));
        expect(link?.className.split(' ')).toContain('min-w-0');
        expect(link?.getAttribute('href')).toBe('/chat/attachments/4');
    });

    it('offers every quick reaction in its menu, in rows that fit a phone', async () => {
        server();
        const said = message(5, grace, 'Ship it');
        const row = direct(10, grace, said);
        show(locale, { conversations: [row], opened: opened(row, [said]) });

        await userEvent.click(
            screen.getByRole('button', { name: t('chat.message.actions', { name: 'Grace Hopper' }) }),
        );

        const reactions = QUICK_REACTIONS.map((emoji) =>
            screen.getByRole('menuitem', { name: t('chat.reactions.add', { emoji }) }),
        );
        expect(reactions).toHaveLength(6);
        expect(reactions[0].parentElement?.className.split(' ')).toContain('grid-cols-3');
    });
});

describe('the chat’s colours', () => {
    it('come from the theme’s tokens, not from a fixed palette', () => {
        const palette =
            /\b(?:bg|text|border|ring|fill|stroke|from|to|via)-(?:slate|gray|zinc|neutral|stone|red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose)-\d{2,3}\b/;

        const fixed = Object.entries(vendor).filter(([, source]) => palette.test(source));

        expect(Object.keys(vendor).length).toBeGreaterThan(10);
        expect(fixed.map(([file]) => file)).toEqual([]);
    });
});
