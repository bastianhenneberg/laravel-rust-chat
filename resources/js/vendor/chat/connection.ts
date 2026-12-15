import { useSyncExternalStore } from 'react';

// Whether the chat reaches its server. The browser's `online` says only that there is a network; a request that gets
// no answer says more, and the next one that does says it is back.

let reachable = typeof navigator === 'undefined' || navigator.onLine;
const listeners = new Set<() => void>();

function told(now: boolean) {
    if (now !== reachable) {
        reachable = now;
        listeners.forEach((listener) => listener());
    }
}

if (typeof window !== 'undefined') {
    window.addEventListener('online', () => told(true));
    window.addEventListener('offline', () => told(false));
}

export function isReachable(): boolean {
    return reachable;
}

/** What the answer to a request, or its lack, says of the connection: no status means no answer. */
export function answered(status: number) {
    told(status !== 0);
}

/** Calls `listener` each time the chat's server is reached again or lost; returns what stops it. */
export function onReachability(listener: () => void): () => void {
    listeners.add(listener);
    return () => listeners.delete(listener);
}

export function useReachable(): boolean {
    return useSyncExternalStore(onReachability, isReachable, () => true);
}
