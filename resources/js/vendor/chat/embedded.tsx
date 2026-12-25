import { useMemo, useReducer, useState } from 'react';

import { type ChatMe, type ChatOpened } from '@/wayfinder/pages';

import { Api, chatApi } from './api';
import { History } from './history';
import { useRefusalToast, useTranslation } from './i18n';
import { useOutbox } from './keeping';
import { keepFor } from './offline';
import { panelUrl } from './panels';
import { catchUp, useChatEvents, useSubscribed } from './realtime';
import { type ChatEvent, type ChatState, byKey, completed, isAbridged, opening, reduce, Store } from './state';

/** A conversation for a page of the application's own, as `laravel_rust_chat::embedded` gives it. */
export interface EmbeddedConversation {
    me: ChatMe;
    opened: ChatOpened;
    base: string;
}

/**
 * The conversation `embedded`, to read and write in beside the application's own content, such as the chat of a
 * meeting. It hears the reader's channel itself, with the Echo the application configured; a thread opens on the
 * chat's page, in a tab of its own.
 */
export function ConversationPanel({ embedded }: { embedded: EmbeddedConversation }) {
    const { me, opened, base } = embedded;
    const { t } = useTranslation();
    const refused = useRefusalToast();
    const api = useMemo(() => chatApi(base), [base]);
    const [state, dispatch] = useReducer(reduce, null, (): ChatState => ({
        me: me.member,
        rows: [],
        people: byKey(opened.profiles),
        statuses: {},
        online: {},
        said: {},
        open: opening(opened),
        thread: null,
        queued: [],
    }));
    const [owned] = useState(() =>
        keepFor(me.member).then(
            () => true,
            () => false,
        ),
    );
    useOutbox(me.member, owned, api, dispatch, t);

    function heard(event: ChatEvent) {
        if (isAbridged(event)) {
            completed(api, state, event)
                .then((whole) => whole && dispatch({ type: 'event', event: whole, now: Date.now() }))
                .catch(refused);
        } else {
            dispatch({ type: 'event', event, now: Date.now() });
        }
    }
    useChatEvents(me.member, heard);
    useSubscribed(me.member, () => {
        if (state.open) {
            catchUp(api, dispatch, state.open.id, state.open.completeUpTo).catch(refused);
        }
    });

    const store = useMemo(() => ({ state, dispatch, abilities: me.abilities }), [state, me.abilities]);
    const online = useMemo(() => new Set<string>(), []);

    return (
        <Api.Provider value={api}>
            <Store.Provider value={store}>
                <History
                    opened={opened}
                    online={online}
                    embedded
                    onPanel={(panel) =>
                        window.open(panelUrl(api.conversationUrl(opened.conversation.id), panel), '_blank', 'noopener')
                    }
                />
            </Store.Provider>
        </Api.Provider>
    );
}
