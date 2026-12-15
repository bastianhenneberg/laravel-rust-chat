import 'fake-indexeddb/auto';

import { http, router } from '@inertiajs/react';
import { cleanup } from '@testing-library/react';
import { afterEach, vi } from 'vite-plus/test';

import { answered } from '../vendor/chat/connection';
import { forgetChatInThisBrowser } from '../vendor/chat/offline';

// The page reads its props through usePage, which a test hands in; the document head belongs to the app around it.
// Visits and toasts go through the one router and the chat's requests through Inertia's HTTP client, which a test
// watches and answers instead of a server. Echo hands each listener to the test, which plays the server's part.
vi.mock('@inertiajs/react', async (importOriginal) => ({
    ...(await importOriginal<typeof import('@inertiajs/react')>()),
    Head: () => null,
    usePage: vi.fn(),
    setLayoutProps: vi.fn(),
}));

vi.mock('@laravel/echo-react', () => ({
    useEcho: vi.fn(),
    useConnectionStatus: vi.fn(() => 'connected'),
}));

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
    vi.clearAllMocks();
    vi.useRealTimers();
});
