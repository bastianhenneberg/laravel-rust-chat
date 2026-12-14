import { router } from '@inertiajs/react';
import { useEffect, useMemo, useReducer, useState } from 'react';

import { Button } from '@/components/ui/button';
import { Empty, EmptyDescription, EmptyHeader, EmptyTitle } from '@/components/ui/empty';
import { Input } from '@/components/ui/input';
import { type PageProps } from '@/wayfinder/pages';

import { Api, chatApi, memberKey, sameMember } from '../../../vendor/chat/api';
import { PageHeader } from '../../../vendor/chat/frame';
import { History } from '../../../vendor/chat/history';
import { useRefusalToast, useTranslation } from '../../../vendor/chat/i18n';
import { ConversationList } from '../../../vendor/chat/list';
import { type Panel, SidePanel } from '../../../vendor/chat/panels';
import { useChatEvents, useOnline, useReconnected } from '../../../vendor/chat/realtime';
import { StartConversation } from '../../../vendor/chat/start';
import {
    type ChatEvent,
    byKey,
    completed,
    isAbridged,
    nextStatusEnd,
    opening,
    reduce,
    Store,
} from '../../../vendor/chat/state';
import { StatusSetting } from '../../../vendor/chat/status';

/** The longest a page waits at once for a status to end; a timer of the browser runs out after about 24 days. */
const A_DAY_MS = 86_400_000;

export default function Index({ me, conversations, people, statuses, opened, base }: PageProps<'vendor/chat/Index'>) {
    const { t } = useTranslation();
    const api = useMemo(() => chatApi(base), [base]);
    const refused = useRefusalToast();
    const [state, dispatch] = useReducer(reduce, null, () => ({
        me: me.member,
        rows: conversations,
        people: byKey(people),
        statuses: byKey(statuses),
        open: opening(opened),
        thread: null,
    }));
    const [panel, setPanel] = useState<Panel | null>(null);
    const [q, setQ] = useState('');
    const online = useOnline();

    useEffect(() => dispatch({ type: 'rows', rows: conversations }), [conversations]);
    useEffect(() => dispatch({ type: 'profiles', profiles: people }), [people]);
    useEffect(() => dispatch({ type: 'statuses', statuses }), [statuses]);
    useEffect(() => {
        const end = nextStatusEnd(state.statuses);
        if (end === null) {
            return;
        }
        const ending = window.setTimeout(
            () => dispatch({ type: 'statuses ended', now: Date.now() }),
            Math.min(Math.max(0, end - Date.now()), A_DAY_MS),
        );
        return () => window.clearTimeout(ending);
    }, [state.statuses]);
    useEffect(() => {
        dispatch({ type: 'opened', opened });
        if (opened) {
            dispatch({ type: 'profiles', profiles: opened.profiles });
        }
        setPanel((shown) => (shown?.kind === 'thread' || shown?.kind === 'pins' ? null : shown));
    }, [opened]);

    function heard(event: ChatEvent) {
        if (isAbridged(event)) {
            completed(api, state, event)
                .then((whole) => whole && apply(whole))
                .catch(refused);
        } else {
            apply(event);
        }
    }

    function apply(event: ChatEvent) {
        dispatch({ type: 'event', event, now: Date.now() });
        switch (event.name) {
            case 'MessageSent': {
                const { conversation_id, message } = event.payload;
                if (!state.rows.some((row) => row.conversation.id === conversation_id)) {
                    router.reload({ only: ['conversations', 'people', 'statuses'] });
                } else if (message.author && !state.people[memberKey(message.author)]) {
                    api.shown(conversation_id)
                        .then(({ profiles }) => dispatch({ type: 'profiles', profiles }))
                        .catch(refused);
                }
                break;
            }
            case 'MembersChanged': {
                const { conversation_id, removed, added } = event.payload;
                if (removed.some((member) => sameMember(member, me.member)) && state.open?.id === conversation_id) {
                    router.visit(base);
                } else if (added.length > 0) {
                    router.reload({ only: ['conversations', 'people', 'statuses'] });
                }
                break;
            }
            default:
                break;
        }
    }

    useChatEvents(me.member, heard);
    useReconnected(() => router.reload({ only: ['conversations', 'people', 'statuses', 'opened'] }));

    const store = useMemo(() => ({ state, dispatch, abilities: me.abilities }), [state, me.abilities]);

    return (
        <Api.Provider value={api}>
            <Store.Provider value={store}>
                <div className="flex flex-col gap-4">
                    <PageHeader
                        title={t('chat.title')}
                        actions={
                            // On a phone an open conversation takes the screen; its back link leads to these.
                            <div className={`flex-wrap items-center gap-2 ${state.open ? 'hidden md:flex' : 'flex'}`}>
                                <form
                                    role="search"
                                    className="flex w-full gap-2 sm:w-auto"
                                    onSubmit={(event) => {
                                        event.preventDefault();
                                        if (q.trim() !== '') {
                                            setPanel({ kind: 'search', q: q.trim() });
                                        }
                                    }}
                                >
                                    <Input
                                        type="search"
                                        aria-label={t('chat.search.label')}
                                        placeholder={t('chat.search.placeholder')}
                                        value={q}
                                        onChange={(event) => setQ(event.target.value)}
                                    />
                                    <Button type="submit" variant="outline">
                                        {t('chat.search.submit')}
                                    </Button>
                                </form>
                                <Button type="button" variant="outline" onClick={() => setPanel({ kind: 'bookmarks' })}>
                                    {t('chat.panels.bookmarks')}
                                </Button>
                                <StatusSetting status={state.statuses[memberKey(me.member)]} />
                                <StartConversation />
                            </div>
                        }
                    />
                    <div
                        className={`grid min-h-[28rem] overflow-hidden rounded-lg border md:h-[calc(100dvh-14rem)] md:grid-cols-[18rem_minmax(0,1fr)] xl:grid-cols-[22rem_minmax(0,1fr)] ${state.open ? 'h-[calc(100dvh-11rem)]' : ''}`}
                    >
                        <div className={`min-h-0 flex-col border-r ${state.open ? 'hidden md:flex' : 'flex'}`}>
                            <ConversationList
                                rows={state.rows}
                                people={state.people}
                                statuses={state.statuses}
                                online={online}
                                opened={state.open?.id ?? null}
                            />
                        </div>
                        <div className={`min-h-0 flex-col ${state.open ? 'flex' : 'hidden md:flex'}`}>
                            {opened && state.open ? (
                                <History
                                    key={opened.conversation.id}
                                    opened={opened}
                                    online={online}
                                    onPanel={setPanel}
                                />
                            ) : (
                                <Empty>
                                    <EmptyHeader>
                                        <EmptyTitle>{t('chat.none_open')}</EmptyTitle>
                                        <EmptyDescription>{t('chat.none_open_description')}</EmptyDescription>
                                    </EmptyHeader>
                                </Empty>
                            )}
                        </div>
                    </div>
                </div>
                <SidePanel panel={panel} onClose={() => setPanel(null)} />
            </Store.Provider>
        </Api.Provider>
    );
}
