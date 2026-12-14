import { http } from '@inertiajs/react';
import { act, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';

import { ada, channel, direct, grace, message, opened, server, show, words } from '../chat';

// A microphone that records two chunks of sound until it is stopped.
class Recorder {
    static started = 0;
    mimeType = 'audio/webm;codecs=opus';
    state: 'inactive' | 'recording' = 'inactive';
    ondataavailable: ((event: { data: Blob }) => void) | null = null;
    onstop: (() => void) | null = null;

    start() {
        Recorder.started += 1;
        this.state = 'recording';
    }

    stop() {
        this.state = 'inactive';
        this.ondataavailable?.({ data: new Blob(['sound'], { type: this.mimeType }) });
        this.ondataavailable?.({ data: new Blob([' more'], { type: this.mimeType }) });
        this.onstop?.();
    }
}

beforeEach(() => {
    vi.stubGlobal('MediaRecorder', Recorder);
    Object.defineProperty(navigator, 'mediaDevices', {
        configurable: true,
        value: { getUserMedia: vi.fn(async () => ({ getTracks: () => [{ stop: vi.fn() }] })) },
    });
});

afterEach(() => vi.unstubAllGlobals());

describe.each(['de', 'en'])('a voice message (%s)', (locale) => {
    const t = words(locale);

    it('is recorded and sent as one recording, and shows with its player and transcript', async () => {
        const voice = {
            ...message(9, ada, ''),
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
                    transcript: 'Die Rechnungen sind bezahlt',
                    created_at: '2026-12-14T09:00:00Z',
                },
            ],
        };
        const requests = server(({ method }) => (method === 'post' ? { status: 201, body: voice } : undefined));
        const row = direct(10, grace, null);
        show(locale, { me: { member: ada, abilities: ['use_voice'] }, conversations: [row], opened: opened(row, []) });

        await userEvent.click(screen.getByRole('button', { name: t('chat.voice.record') }));
        await waitFor(() => expect(Recorder.started).toBeGreaterThan(0));
        await userEvent.click(await screen.findByRole('button', { name: t('chat.voice.send') }));

        expect(await screen.findByText('Die Rechnungen sind bezahlt')).toBeTruthy();
        expect(screen.getByLabelText(t('chat.voice.message')).getAttribute('src')).toBe('/chat/attachments/4');
        const sent = requests.mock.calls.find(([config]) => config.method === 'post')?.[0].data as FormData;
        expect(sent.get('voice')).toBe('1');
        expect(sent.getAll('files[]')).toHaveLength(1);
        expect((sent.get('files[]') as File).name).toBe('voice.webm');
        expect(sent.get('body')).toBeNull();
    });

    it('keeps a transcript that is heard before the answer to sending arrives', async () => {
        const voice = {
            ...message(9, ada, ''),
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
        let answer: (response: { status: number; data: string; headers: object }) => void = () => undefined;
        const request = vi.fn((config: { method: string }) =>
            config.method === 'post'
                ? new Promise((resolve) => (answer = resolve))
                : Promise.resolve({ status: 204, data: '', headers: {} }),
        );
        vi.spyOn(http, 'getClient').mockReturnValue({ request } as unknown as ReturnType<typeof http.getClient>);
        const row = direct(10, grace, null);
        show(locale, { me: { member: ada, abilities: ['use_voice'] }, conversations: [row], opened: opened(row, []) });

        await userEvent.click(screen.getByRole('button', { name: t('chat.voice.record') }));
        await waitFor(() => expect(Recorder.started).toBeGreaterThan(0));
        await userEvent.click(await screen.findByRole('button', { name: t('chat.voice.send') }));
        channel().emit('MessageSent', { conversation_id: 10, message: voice, document: null });
        const transcript = 'Die Rechnungen sind bezahlt';
        channel().emit('MessageTranscribed', { conversation_id: 10, message_id: 9, attachment_id: 4, transcript });
        await act(async () => answer({ status: 201, data: JSON.stringify(voice), headers: {} }));

        expect(screen.getByText(transcript)).toBeTruthy();
    });

    it('is offered only to whom may send one', () => {
        server();
        const row = direct(10, grace, null);
        show(locale, { conversations: [row], opened: opened(row, []) });

        expect(screen.queryByRole('button', { name: t('chat.voice.record') })).toBeNull();
    });
});
