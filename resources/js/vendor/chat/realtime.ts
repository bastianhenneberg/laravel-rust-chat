import { useChannel, useEcho } from '@laravel/echo-react';
import { type Dispatch, useCallback, useEffect, useRef } from 'react';

import { type ChatMember } from '@/wayfinder/pages';

import { type ChatApi, ChatRefusal } from './api';
import { type Action, type ChatEvent, type ChatEvents } from './state';

// What the page hears: every change in the reader's conversations, and who among the people they share a conversation
// with is online, on their own channel. The application configures Echo once for all its pages, in `app.tsx`; the
// names start with a dot, so they are heard as the server broadcasts them, whatever namespace the application gives
// Echo.

/** How often a page that is seen says so; the server writes it at most once a minute. */
export const BEAT_MS = 30_000;

/** How many pages of missed messages a page reads; after more, the conversation starts again from its newest page. */
const MOST_PAGES_MISSED = 10;

/** Reverb speaks Pusher's protocol: it confirms each subscription of a channel with this event. */
const SUBSCRIBED = 'pusher:subscription_succeeded';

/** The part of a Pusher channel the page waits on. */
type Subscription = {
    subscribed: boolean;
    bind(event: string, callback: () => void): unknown;
    unbind(event: string, callback: () => void): unknown;
};

function channelOf(me: ChatMember): string {
    return `chat.members.person.${me.id}`;
}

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
    const channel = channelOf(me);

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
    useEvent(channel, 'ConversationArchived', heard);
    useEvent(channel, 'ConversationUnarchived', heard);
    useEvent(channel, 'ConversationDeleted', heard);
    useEvent(channel, 'MessagesForgotten', heard);
}

/**
 * Calls `on` each time `me`'s channel is subscribed: once the page listens, and again after a lost connection. A
 * channel keeps nothing for who wasn't listening, so the page reads again what it shows: what was sent between the
 * server rendering the page and the subscription, or while the connection was lost.
 */
export function useSubscribed(me: ChatMember, on: () => void) {
    const latest = useRef(on);
    useEffect(() => {
        latest.current = on;
    });
    const { channel } = useChannel<'reverb'>(channelOf(me));
    useEffect(() => {
        const subscription: Subscription | undefined = channel()?.subscription;
        if (!subscription) {
            return;
        }
        const subscribed = () => latest.current();
        // Subscribed already, as another page left it: what came before this page listened went past it.
        if (subscription.subscribed) {
            subscribed();
        }
        subscription.bind(SUBSCRIBED, subscribed);
        return () => {
            subscription.unbind(SUBSCRIBED, subscribed);
        };
    }, [channel]);
}

/**
 * Brings the messages of `conversation` after the message `after` to the page, page by page: `after` is the last one
 * the server brought it up to without a gap, so the reader's own message, sent while the channel was lost, skips
 * nothing that others sent before it.
 */
export async function catchUp(
    api: Pick<ChatApi, 'after' | 'newest'>,
    dispatch: Dispatch<Action>,
    conversation: number,
    after: number,
) {
    for (let read = 0; read < MOST_PAGES_MISSED; read++) {
        const { messages, has_more } = await api.after(conversation, after);
        dispatch({ type: 'caught up', conversation, messages });
        if (!has_more) {
            return;
        }
        after = messages.at(-1)?.id ?? after;
    }
    dispatch({ type: 'newest', conversation, page: await api.newest(conversation) });
}

/**
 * Says the reader is there while the page is seen, at once when it is seen again, and that they went when it is
 * closed. A page that is hidden says nothing, and its reader goes offline when their time runs out. The function it
 * returns says it at once, if the page is seen, or else as soon as it is.
 *
 * A beat that fails says so in one toast for the page's life: the reader can do nothing about it, and one that keeps
 * failing, such as every written beat while Reverb is down and the queue runs at once, would toast every minute.
 */
export function usePresence(api: Pick<ChatApi, 'beat' | 'leave'>, refused: (error: unknown) => void): () => void {
    const told = useRef(refused);
    const beatAtOnce = useRef(() => {});
    useEffect(() => {
        told.current = refused;
    });
    useEffect(() => {
        let last = 0;
        let toasted = false;
        function beat() {
            if (document.visibilityState !== 'visible' || Date.now() - last < BEAT_MS / 2) {
                return;
            }
            last = Date.now();
            api.beat().catch((error: unknown) => {
                // Another of the reader's pages beats as well: theirs said it already.
                const throttled = error instanceof ChatRefusal && error.status === 429;
                if (!toasted && !throttled) {
                    toasted = true;
                    told.current(error);
                }
            });
        }
        beatAtOnce.current = () => {
            last = 0;
            beat();
        };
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
    return useCallback(() => beatAtOnce.current(), []);
}
