import { act } from '@testing-library/react';

const SUCCEEDED = 'pusher:subscription_succeeded';

/**
 * The reader's channel as Reverb holds it, which a test subscribes when it plays the server: a page mounts before its
 * subscription succeeds, and a lost connection subscribes it again.
 */
export const subscription = {
    subscribed: false,
    waiting: new Set<() => void>(),
    bind(event: string, callback: () => void) {
        if (event === SUCCEEDED) {
            this.waiting.add(callback);
        }
    },
    unbind(event: string, callback: () => void) {
        if (event === SUCCEEDED) {
            this.waiting.delete(callback);
        }
    },
    /** Reverb confirms the subscription, the first time or again after a lost connection. */
    succeed() {
        this.subscribed = true;
        act(() => this.waiting.forEach((callback) => callback()));
    },
    /** The connection is lost: the channel waits to be subscribed again. */
    lose() {
        this.subscribed = false;
    },
    forget() {
        this.subscribed = false;
        this.waiting.clear();
    },
};
