import { useConnectionStatus, useEcho, usePresenceChannel } from '@laravel/echo-react';
import { useEffect, useRef, useState } from 'react';

import { type ChatMember } from '@/wayfinder/pages';

import { memberKey } from './api';
import { type ChatEvent, type ChatEvents } from './state';

// What the page hears: every change in the reader's conversations on their own channel, and who is online on the
// chat's presence channel. The application configures Echo once for all its pages, in `app.tsx`; the names start with
// a dot, so they are heard as the server broadcasts them, whatever namespace the application gives Echo.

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

/** Who is online now, by `memberKey`. */
export function useOnline(): Set<string> {
    const [online, setOnline] = useState<Set<string>>(() => new Set());
    const { channel } = usePresenceChannel('chat.presence');

    useEffect(() => {
        const presence = channel();
        presence
            ?.here((members: ChatMember[]) => setOnline(new Set(members.map(memberKey))))
            .joining((member: ChatMember) => setOnline((known) => new Set(known).add(memberKey(member))))
            .leaving((member: ChatMember) =>
                setOnline((known) => {
                    const left = new Set(known);
                    left.delete(memberKey(member));
                    return left;
                }),
            );
    }, [channel]);

    return online;
}
