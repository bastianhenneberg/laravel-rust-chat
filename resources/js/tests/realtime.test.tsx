import { useEcho } from '@laravel/echo-react';
import { describe, expect, it, vi } from 'vite-plus/test';

import events from '../../../src/events.rs?raw';
import { channel, direct, grace, message, opened, server, show, words } from './chat';

/** The events the server broadcasts on a member's own channel, as `src/events.rs` lists them, and how far they read. */
function broadcast(): string[] {
    const list = /heard_by_their_recipients!\(([^)]*)\)/.exec(events)?.[1] ?? '';
    return [...list.split(',').map((name) => name.trim()), 'ReadUpTo'].filter(Boolean).sort();
}

describe('the page’s channel', () => {
    it('listens for every event the server broadcasts on the reader’s own channel, and only there', () => {
        server();
        show('en');

        const heard = vi.mocked(useEcho).mock.calls.map(([name, event]) => [name, event]);
        expect([...new Set(heard.map(([, event]) => String(event).slice(1)))].sort()).toEqual(broadcast());
        expect(new Set(heard.map(([name]) => name))).toEqual(new Set(['chat.members.person.1']));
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
