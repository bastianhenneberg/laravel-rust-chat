import { http, router } from '@inertiajs/react';
import { act, screen, waitFor, within } from '@testing-library/react';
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

    it('is recorded and sent as one recording beside what is written, and shows with its player and transcript', async () => {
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
                    duration_ms: 7250,
                    created_at: '2026-12-14T09:00:00Z',
                },
            ],
        };
        const requests = server(({ url }) => (url.endsWith('/messages') ? { status: 201, body: voice } : undefined));
        const row = direct(10, grace, null);
        show(locale, { me: { member: ada, abilities: ['use_voice'] }, conversations: [row], opened: opened(row, []) });
        const composer = screen.getByRole('textbox', { name: t('chat.composer.label') });

        await userEvent.type(composer, 'Die Zahlen folgen');
        await userEvent.click(screen.getByRole('button', { name: t('chat.voice.record') }));
        await waitFor(() => expect(Recorder.started).toBeGreaterThan(0));
        await userEvent.click(await screen.findByRole('button', { name: t('chat.voice.send') }));

        expect(await screen.findByText('Die Rechnungen sind bezahlt')).toBeTruthy();
        const player = screen.getByRole('group', { name: t('chat.voice.message') });
        expect(player.querySelector('audio')?.getAttribute('src')).toBe('/chat/attachments/4');
        expect(player.textContent).toContain('0:07');
        expect((composer as HTMLTextAreaElement).value).toBe('Die Zahlen folgen');
        const sent = requests.mock.calls.find(([config]) => config.url.endsWith('/messages'))?.[0].data as FormData;
        expect(sent.get('voice')).toBe('1');
        expect(Number(sent.get('duration_ms'))).toBeGreaterThan(0);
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
                    duration_ms: 7250,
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

    it('plays in its own player, which shows how long it is', async () => {
        const play = vi.spyOn(HTMLMediaElement.prototype, 'play').mockImplementation(function (this: HTMLMediaElement) {
            this.dispatchEvent(new Event('play'));
            return Promise.resolve();
        });
        vi.spyOn(HTMLMediaElement.prototype, 'pause').mockImplementation(function (this: HTMLMediaElement) {
            this.dispatchEvent(new Event('pause'));
        });
        const flash = vi.spyOn(router, 'flash');
        server();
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
                    duration_ms: 65_000,
                    created_at: '2026-12-14T09:00:00Z',
                },
            ],
        };
        const row = direct(10, grace, voice);
        show(locale, { conversations: [row], opened: opened(row, [voice]) });

        const player = screen.getByRole('group', { name: t('chat.voice.message') });
        expect(player.textContent).toContain('1:05');
        await userEvent.click(within(player).getByRole('button', { name: t('chat.voice.play') }));

        expect(play).toHaveBeenCalledOnce();
        expect(within(player).getByRole('button', { name: t('chat.voice.pause') })).toBeTruthy();

        play.mockRejectedValueOnce(new Error('NotSupportedError'));
        await userEvent.click(within(player).getByRole('button', { name: t('chat.voice.pause') }));
        await userEvent.click(within(player).getByRole('button', { name: t('chat.voice.play') }));
        await waitFor(() =>
            expect(flash).toHaveBeenLastCalledWith('toast', {
                type: 'error',
                message: 'chat.toasts.refused',
                replace: { reason: t('chat.voice.unplayable') },
            }),
        );
    });

    it('is offered only to whom may send one', () => {
        server();
        const row = direct(10, grace, null);
        show(locale, { conversations: [row], opened: opened(row, []) });

        expect(screen.queryByRole('button', { name: t('chat.voice.record') })).toBeNull();
    });
});
