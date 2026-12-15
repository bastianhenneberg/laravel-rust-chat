import { router } from '@inertiajs/react';
import { act, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vite-plus/test';

import { ada, alan, channel, direct, grace, message, network, opened, server, show, words } from '../chat';

const flash = vi.spyOn(router, 'flash');

function seen(state: DocumentVisibilityState) {
    Object.defineProperty(document, 'visibilityState', { configurable: true, value: state });
    act(() => {
        document.dispatchEvent(new Event('visibilitychange'));
    });
}

afterEach(() => seen('visible'));

function errors() {
    return flash.mock.calls.filter(([, toast]) => (toast as { type: string }).type === 'error');
}

describe.each(['de', 'en'])('who is online (%s)', (locale) => {
    const t = words(locale);

    it('shows who is online, hears who comes and goes, and lets them go when their time runs out', async () => {
        vi.useFakeTimers({ now: new Date('2026-12-15T10:00:00Z'), shouldAdvanceTime: true });
        server();
        show(locale, {
            conversations: [direct(10, grace, message(5, grace, 'Hello')), direct(11, alan, null)],
            online: [{ member: grace, until: '2026-12-15T10:02:00Z' }],
        });
        const dot = (row: number) =>
            within(within(screen.getByRole('navigation', { name: t('chat.list.label') })).getAllByRole('link')[row]);

        expect(dot(0).getByRole('img', { name: t('chat.status.available') })).toBeTruthy();
        expect(dot(1).getByRole('img', { name: t('chat.status.offline') })).toBeTruthy();

        channel().emit('PresenceChanged', { member: alan, until: '2026-12-15T10:01:00Z', at: '2026-12-15T10:00:00Z' });
        expect(dot(1).getByRole('img', { name: t('chat.status.available') })).toBeTruthy();

        await act(() => vi.advanceTimersByTimeAsync(60_000));
        expect(dot(1).getByRole('img', { name: t('chat.status.offline') })).toBeTruthy();
        expect(dot(0).getByRole('img', { name: t('chat.status.available') })).toBeTruthy();

        channel().emit('PresenceChanged', { member: grace, until: null, at: '2026-12-15T10:01:00Z' });
        expect(dot(0).getByRole('img', { name: t('chat.status.offline') })).toBeTruthy();
    });

    it('claims nobody’s presence without a connection, the reader’s own among it, and shows it again with one', () => {
        server();
        const row = direct(10, grace, message(5, grace, 'Hello'));
        show(locale, {
            conversations: [row],
            opened: opened(row, []),
            online: [{ member: grace, until: '2099-12-15T10:02:00Z' }],
        });
        expect(screen.getAllByRole('img', { name: t('chat.status.available') })).toHaveLength(2);

        network(false);

        expect(screen.queryAllByRole('img', { name: t('chat.status.available') })).toEqual([]);
        expect(screen.queryAllByRole('img', { name: t('chat.status.offline') })).toEqual([]);
        const status = screen.getByRole('button', { name: t('chat.status.offline') });
        expect(status).toHaveProperty('disabled', true);
        expect(screen.queryByRole('button', { name: t('chat.status.available') })).toBeNull();

        network(true);

        expect(screen.getAllByRole('img', { name: t('chat.status.available') })).toHaveLength(2);
        expect(screen.getByRole('button', { name: t('chat.status.available') })).toHaveProperty('disabled', false);
    });

    it('keeps what it heard last of someone by when their page said it, not by when it arrived', () => {
        vi.useFakeTimers({ now: new Date('2026-12-15T10:00:00Z'), shouldAdvanceTime: true });
        server();
        show(locale, { conversations: [direct(10, grace, null)] });
        const dot = () =>
            within(within(screen.getByRole('navigation', { name: t('chat.list.label') })).getAllByRole('link')[0]);
        const online = () => dot().queryByRole('img', { name: t('chat.status.available') }) !== null;

        channel().emit('PresenceChanged', {
            member: grace,
            until: '2026-12-15T10:02:00Z',
            at: '2026-12-15T10:00:00.500Z',
        });
        channel().emit('PresenceChanged', { member: grace, until: null, at: '2026-12-15T10:00:00.400Z' });
        expect(online()).toBe(true);
        channel().emit('PresenceChanged', { member: grace, until: null, at: '2026-12-15T10:00:00.500Z' });
        expect(online()).toBe(true);
        channel().emit('PresenceChanged', { member: grace, until: null, at: '2026-12-15T10:00:00.600Z' });
        expect(online()).toBe(false);
        channel().emit('PresenceChanged', {
            member: grace,
            until: '2026-12-15T10:02:00Z',
            at: '2026-12-15T10:00:00.600Z',
        });
        expect(online()).toBe(true);
    });
});

describe('the page’s beat', () => {
    it('says the reader is there while the page is seen, at once when it is seen again, and goodbye when closed', async () => {
        vi.useFakeTimers({ shouldAdvanceTime: true });
        const requests = server();
        const fetch = vi.spyOn(globalThis, 'fetch').mockResolvedValue(new Response(null, { status: 204 }));
        document.cookie = 'XSRF-TOKEN=a%3Db';
        show('en');
        const beats = () =>
            requests.mock.calls.filter(([{ method, url }]) => method === 'put' && url === '/chat/presence').length;

        expect(beats()).toBe(1);
        await act(() => vi.advanceTimersByTimeAsync(30_000));
        expect(beats()).toBe(2);

        seen('hidden');
        await act(() => vi.advanceTimersByTimeAsync(60_000));
        expect(beats()).toBe(2);
        seen('visible');
        expect(beats()).toBe(3);
        seen('hidden');
        seen('visible');
        expect(beats()).toBe(3);

        act(() => {
            window.dispatchEvent(new Event('pagehide'));
        });
        expect(fetch).toHaveBeenCalledWith('/chat/presence', {
            method: 'delete',
            keepalive: true,
            headers: { Accept: 'application/json', 'X-XSRF-TOKEN': 'a=b' },
        });
        fetch.mockRestore();
    });

    it('says in one toast for the page’s life that the beat fails, and nothing when another page of the reader beat already', async () => {
        vi.useFakeTimers({ shouldAdvanceTime: true });
        let status = 503;
        server(({ url }) =>
            url === '/chat/presence' && status !== 204 ? { status, body: { message: 'No' } } : undefined,
        );
        show('en');

        await waitFor(() => expect(errors()).toHaveLength(1));
        status = 204;
        await act(() => vi.advanceTimersByTimeAsync(30_000));
        status = 503;
        await act(() => vi.advanceTimersByTimeAsync(60_000));
        expect(errors()).toHaveLength(1);

        status = 429;
        flash.mockClear();
        const failing = show('en');
        await act(() => vi.advanceTimersByTimeAsync(30_000));
        expect(errors()).toHaveLength(0);
        failing.unmount();
    });

    it('says the reader is still there when another of their pages said goodbye, at once or once it is seen', async () => {
        vi.useFakeTimers({ shouldAdvanceTime: true });
        const requests = server();
        show('en');
        const beats = () =>
            requests.mock.calls.filter(([{ method, url }]) => method === 'put' && url === '/chat/presence').length;
        expect(beats()).toBe(1);

        channel().emit('PresenceChanged', { member: grace, until: null, at: '2026-12-15T10:00:00Z' });
        channel().emit('PresenceChanged', { member: ada, until: '2026-12-15T10:02:00Z', at: '2026-12-15T10:00:00Z' });
        expect(beats()).toBe(1);
        channel().emit('PresenceChanged', { member: ada, until: null, at: '2026-12-15T10:00:00Z' });
        expect(beats()).toBe(1);
        channel().emit('PresenceChanged', { member: ada, until: null, at: '2026-12-15T10:00:01Z' });
        expect(beats()).toBe(2);

        seen('hidden');
        channel().emit('PresenceChanged', { member: ada, until: null, at: '2026-12-15T10:00:30Z' });
        expect(beats()).toBe(2);
        seen('visible');
        expect(beats()).toBe(3);
    });
});
