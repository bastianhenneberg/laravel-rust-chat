import { router } from '@inertiajs/react';
import { useConnectionStatus, useEcho } from '@laravel/echo-react';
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

    it('reads again what the page shows once the connection is back after it was lost', () => {
        const reload = vi.spyOn(router, 'reload');
        server();
        const page = show('en');
        expect(reload).not.toHaveBeenCalled();

        vi.mocked(useConnectionStatus).mockReturnValue('reconnecting');
        page.visit({});
        vi.mocked(useConnectionStatus).mockReturnValue('connected');
        page.visit({});

        expect(reload).toHaveBeenCalledWith({ only: ['conversations', 'people', 'statuses', 'opened'] });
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
});
