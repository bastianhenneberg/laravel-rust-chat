import 'fake-indexeddb/auto';

import { http, router } from '@inertiajs/react';
import { cleanup } from '@testing-library/react';
import { afterEach, vi } from 'vite-plus/test';

import { answered } from '../vendor/chat/connection';
import { forgetChatInThisBrowser } from '../vendor/chat/offline';
import { subscription } from './subscription';

// The page reads its props through usePage, which a test hands in; the document head belongs to the app around it.
// Visits and toasts go through the one router and the chat's requests through Inertia's HTTP client, which a test
// watches and answers instead of a server. Echo hands each listener to the test, which plays the server's part.
vi.mock('@inertiajs/react', async (importOriginal) => ({
    ...(await importOriginal<typeof import('@inertiajs/react')>()),
    Head: () => null,
    usePage: vi.fn(),
    setLayoutProps: vi.fn(),
}));

vi.mock('@laravel/echo-react', async () => {
    const { subscription } = await import('./subscription');
    // The same function at every render, as Echo's: another one would subscribe the page again.
    const channel = () => ({ subscription });
    return { useEcho: vi.fn(), useChannel: vi.fn(() => ({ channel })) };
});

for (const method of [
    'visit',
    'get',
    'post',
    'put',
    'patch',
    'delete',
    'reload',
    'flash',
    'push',
    'replace',
] as const) {
    vi.spyOn(router, method).mockImplementation(() => undefined);
}

vi.spyOn(http, 'getClient');

// What a test kept in the browser, and that it lost the server, stays with that test.
afterEach(async () => {
    cleanup();
    // Before the clock is real again: what the browser keeps waits on timers, faked ones too.
    await forgetChatInThisBrowser();
    Object.defineProperty(navigator, 'onLine', { configurable: true, value: true });
    answered(200);
    subscription.forget();
    vi.clearAllMocks();
    vi.useRealTimers();
});
