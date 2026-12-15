import { router } from '@inertiajs/react';
import { useConnectionStatus, useEcho } from '@laravel/echo-react';
import { within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vite-plus/test';

import events from '../../../src/events.rs?raw';
import { channel, direct, grace, message, opened, server, show, words } from './chat';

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

    it('catches up once the connection is back after it was lost, and keeps the thread open', async () => {
        const reload = vi.spyOn(router, 'reload');
        const root = message(10, grace, 'Hallo');
        const missed = message(11, grace, 'Verpasst');
        const alsoMissed = message(13, grace, 'Auch verpasst');
        const reply = { ...message(12, grace, 'Im Faden verpasst'), thread_root_id: 10 };
        let threadReads = 0;
        const requests = server(({ url }) => {
            if (url === '/chat/conversations/10/messages?after=10') {
                return { body: { messages: [missed], has_more: true } };
            }
            if (url === '/chat/conversations/10/messages?after=11') {
                return { body: { messages: [alsoMissed], has_more: false } };
            }
            if (url === '/chat/messages/10/thread') {
                threadReads += 1;
                return { body: { root, replies: { messages: threadReads > 1 ? [reply] : [], has_more: false } } };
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
        expect(reload).not.toHaveBeenCalled();

        vi.mocked(useConnectionStatus).mockReturnValue('reconnecting');
        page.visit({});
        vi.mocked(useConnectionStatus).mockReturnValue('connected');
        page.visit({});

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
