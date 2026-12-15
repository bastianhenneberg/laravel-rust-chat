import { useConnectionStatus, useEcho } from '@laravel/echo-react';
import { useEffect, useRef } from 'react';

import { type ChatMember } from '@/wayfinder/pages';

import { type ChatApi, ChatRefusal } from './api';
import { type ChatEvent, type ChatEvents } from './state';

// What the page hears: every change in the reader's conversations, and who among the people they share a conversation
// with is online, on their own channel. The application configures Echo once for all its pages, in `app.tsx`; the
// names start with a dot, so they are heard as the server broadcasts them, whatever namespace the application gives
// Echo.

/** How often a page that is seen says so; the server writes it at most once a minute. */
export const BEAT_MS = 30_000;

function useEvent<Name extends keyof ChatEvents>(
    channel: string,
    name: Name,
    heard: { current: (event: ChatEvent) => void },
) {
    useEcho<ChatEvents[Name]>(channel, `.${name}`, (payload) => heard.current({ name, payload } as ChatEvent), [
        channel,
    ]);
}

/** Hands each event of `me`'s own channel to `on`. */
export function useChatEvents(me: ChatMember, on: (event: ChatEvent) => void) {
    const heard = useRef(on);
    useEffect(() => {
        heard.current = on;
    });
    const channel = `chat.members.person.${me.id}`;

    useEvent(channel, 'MessageSent', heard);
    useEvent(channel, 'MessageEdited', heard);
    useEvent(channel, 'MessageAppended', heard);
    useEvent(channel, 'MessageDeleted', heard);
    useEvent(channel, 'MessageTranscribed', heard);
    useEvent(channel, 'ReactionChanged', heard);
    useEvent(channel, 'PinChanged', heard);
    useEvent(channel, 'ReadUpTo', heard);
    useEvent(channel, 'MembersChanged', heard);
    useEvent(channel, 'Typing', heard);
    useEvent(channel, 'StatusChanged', heard);
    useEvent(channel, 'PresenceChanged', heard);
}

/**
 * Calls `on` each time the connection to Reverb is back after it was lost: a channel keeps nothing for who wasn't
 * listening, so the page reads again what it shows.
 */
export function useReconnected(on: () => void) {
    const status = useConnectionStatus();
    const lost = useRef(false);
    useEffect(() => {
        if (status === 'connected' && lost.current) {
            on();
        }
        lost.current = status !== 'connected' && (lost.current || status !== 'connecting');
    }, [status]);
}

/**
 * Says the reader is there while the page is seen, at once when it is seen again, and that they went when it is
 * closed. A page that is hidden says nothing, and its reader goes offline when their time runs out.
 */
export function usePresence(api: Pick<ChatApi, 'beat' | 'leave'>, refused: (error: unknown) => void) {
    const told = useRef(refused);
    useEffect(() => {
        told.current = refused;
    });
    useEffect(() => {
        let last = 0;
        let failing = false;
        function beat() {
            if (document.visibilityState !== 'visible' || Date.now() - last < BEAT_MS / 2) {
                return;
            }
            last = Date.now();
            api.beat().then(
                () => (failing = false),
                (error: unknown) => {
                    // Another of the reader's pages beats as well: theirs said it already.
                    const throttled = error instanceof ChatRefusal && error.status === 429;
                    if (!failing && !throttled) {
                        told.current(error);
                    }
                    failing = true;
                },
            );
        }
        beat();
        const beating = window.setInterval(beat, BEAT_MS);
        document.addEventListener('visibilitychange', beat);
        window.addEventListener('pagehide', api.leave);
        return () => {
            window.clearInterval(beating);
            document.removeEventListener('visibilitychange', beat);
            window.removeEventListener('pagehide', api.leave);
        };
    }, [api]);
}
