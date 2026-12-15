import { act, fireEvent, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vite-plus/test';

import { ada, direct, grace, message, opened, server, show, words } from '../chat';

describe.each(['de', 'en'])('writing (%s)', (locale) => {
    const t = words(locale);
    const composer = () => screen.getByRole('textbox', { name: t('chat.composer.label') }) as HTMLTextAreaElement;

    it('starts a new line with Shift+Enter instead of sending', async () => {
        const requests = server();
        const row = direct(10, grace, null);
        show(locale, { conversations: [row], opened: opened(row, []) });

        await userEvent.type(composer(), 'First line{Shift>}{Enter}{/Shift}second');

        expect(composer().value).toBe('First line\nsecond');
        expect(requests.mock.calls.filter(([config]) => config.url.endsWith('/messages'))).toEqual([]);
    });

    it('sends a message only after the draft on its way arrived, and keeps what is written meanwhile only after it', async () => {
        vi.useFakeTimers({ shouldAdvanceTime: true });
        let draftArrives: (value: void) => void = () => undefined;
        let sentArrives: (value: void) => void = () => undefined;
        const order: string[] = [];
        const requests = server();
        requests.mockImplementation(async (config) => {
            if (config.url.endsWith('/draft') || config.url.endsWith('/messages')) {
                order.push(`${config.method} ${config.url}`);
            }
            if (config.url.endsWith('/draft')) {
                await new Promise((resolve) => (draftArrives = resolve));
                order.push('draft arrived');
                return { status: 204, data: '', headers: {} };
            }
            if (config.url.endsWith('/messages')) {
                await new Promise((resolve) => (sentArrives = resolve));
                order.push('message arrived');
                return { status: 201, data: JSON.stringify(message(9, ada, 'Ready')), headers: {} };
            }
            return { status: 204, data: '', headers: {} };
        });
        const row = direct(10, grace, null);
        show(locale, { conversations: [row], opened: opened(row, []) });

        fireEvent.change(composer(), { target: { value: 'Ready' } });
        await act(() => vi.advanceTimersByTimeAsync(1000));
        fireEvent.keyDown(composer(), { key: 'Enter' });
        await act(() => vi.advanceTimersByTimeAsync(10));
        expect(order).toEqual(['put /chat/conversations/10/draft']);

        await act(async () => draftArrives());
        await waitFor(() => expect(order.at(-1)).toBe('post /chat/conversations/10/messages'));
        fireEvent.change(composer(), { target: { value: 'Ready, and more' } });
        fireEvent.blur(composer());
        await act(async () => sentArrives());

        expect(order).toEqual([
            'put /chat/conversations/10/draft',
            'draft arrived',
            'post /chat/conversations/10/messages',
            'message arrived',
            'put /chat/conversations/10/draft',
        ]);
        expect(composer().value).toBe('Ready, and more');
    });

    it('sets a status without a note when the note is only spaces', async () => {
        const requests = server();
        show(locale);

        await userEvent.click(screen.getByRole('button', { name: t('chat.status.available') }));
        await userEvent.type(screen.getByLabelText(t('chat.status.note')), '   ');
        await userEvent.click(screen.getByRole('button', { name: t('chat.status.save') }));

        await waitFor(() =>
            expect(requests).toHaveBeenCalledWith(
                expect.objectContaining({
                    method: 'put',
                    url: '/chat/status',
                    data: { availability: 'available', note: null, until: null },
                }),
            ),
        );
    });
});
