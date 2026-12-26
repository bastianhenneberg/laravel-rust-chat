import { Link } from '@inertiajs/react';

import { Badge } from '@/components/ui/badge';
import { Empty, EmptyDescription, EmptyHeader, EmptyTitle } from '@/components/ui/empty';
import {
    type ChatMember,
    type ChatProfiled,
    type ChatRow,
    type ChatShownMessage,
    type ChatStatused,
} from '@/wayfinder/pages';

import { memberKey, useApi } from './api';
import { useReachable } from './connection';
import { plainText } from './document';
import { useTranslation } from './i18n';
import { ClockIcon } from './icons';
import { callText } from './message';
import { AgentBadge, MemberAvatar, useMentionNames, useNames } from './people';
import { StatusDot, shownAvailability } from './status';

/** The name of a conversation: its title, the title of its context, or the other member of a direct one. */
export function useTitle(people: Record<string, ChatProfiled>) {
    const { t } = useTranslation();
    const nameOf = useNames(people);
    return (row: Pick<ChatRow, 'conversation' | 'counterpart' | 'context_link'>) =>
        row.conversation.title ??
        row.context_link?.title ??
        (row.counterpart ? nameOf(row.counterpart) : t(`chat.kinds.${row.conversation.kind}`));
}

function preview(
    row: ChatRow,
    { t, tc }: ReturnType<typeof useTranslation>,
    mentionedIn: (message: ChatShownMessage) => (member: ChatMember) => string,
): string {
    if (row.membership.draft) {
        return t('chat.list.draft', { text: row.membership.draft });
    }
    const message = row.last_message;
    if (!message) {
        return t('chat.list.no_messages');
    }
    if (message.deleted_at) {
        return t('chat.message.deleted');
    }
    if (message.kind === 'voice') {
        return t('chat.voice.message');
    }
    if (message.call) {
        return callText(message.call, row.membership.member, t);
    }
    if (message.document) {
        return plainText(message.document, mentionedIn(message), t('chat.everyone'));
    }
    return message.body ?? tc('chat.list.files', message.attachments.length);
}

export function ConversationList({
    rows,
    people,
    statuses,
    online,
    opened,
    unsent,
}: {
    rows: ChatRow[];
    people: Record<string, ChatProfiled>;
    statuses: Record<string, ChatStatused>;
    online: Set<string>;
    opened: number | null;
    /** How many messages wait to be sent, by conversation. */
    unsent: Record<number, number>;
}) {
    const translation = useTranslation();
    const { t, tc } = translation;
    const api = useApi();
    // Without the server, who is there now is unknown: the list claims nothing.
    const presenceKnown = useReachable();
    const titleOf = useTitle(people);
    const mentionedIn = useMentionNames(people);

    if (rows.length === 0) {
        return (
            <Empty>
                <EmptyHeader>
                    <EmptyTitle>{t('chat.list.empty')}</EmptyTitle>
                    <EmptyDescription>{t('chat.list.empty_description')}</EmptyDescription>
                </EmptyHeader>
            </Empty>
        );
    }

    return (
        <nav aria-label={t('chat.list.label')} className="min-h-0 overflow-y-auto">
            <ul className="grid gap-1 p-1">
                {rows.map((row) => {
                    const title = titleOf(row);
                    const counterpart = row.counterpart ? memberKey(row.counterpart) : null;
                    const unread = row.membership.unread_count;
                    const current = row.conversation.id === opened;
                    return (
                        <li key={row.conversation.id}>
                            <Link
                                href={api.conversationUrl(row.conversation.id)}
                                aria-current={current ? 'page' : undefined}
                                className={`flex items-center gap-3 rounded-md p-2 hover:bg-accent focus-visible:outline-2 ${current ? 'bg-accent' : ''}`}
                            >
                                <span className="relative">
                                    <MemberAvatar
                                        profile={counterpart ? people[counterpart] : undefined}
                                        name={title}
                                    />
                                    {counterpart && presenceKnown && (
                                        <StatusDot
                                            availability={shownAvailability(
                                                statuses[counterpart],
                                                online.has(counterpart),
                                            )}
                                            className="absolute -right-0.5 -bottom-0.5"
                                        />
                                    )}
                                </span>
                                <span className="grid min-w-0 flex-1">
                                    <span className="flex min-w-0 items-center gap-2">
                                        <span className={`truncate ${unread > 0 ? 'font-semibold' : 'font-medium'}`}>
                                            <bdi>{title}</bdi>
                                        </span>
                                        <AgentBadge member={row.counterpart} />
                                    </span>
                                    <span className="truncate text-sm text-muted-foreground">
                                        <bdi>{preview(row, translation, mentionedIn)}</bdi>
                                    </span>
                                </span>
                                {(unsent[row.conversation.id] ?? 0) > 0 && (
                                    <Badge
                                        variant="outline"
                                        aria-label={tc('chat.list.unsent', unsent[row.conversation.id])}
                                    >
                                        <ClockIcon />
                                        {unsent[row.conversation.id]}
                                    </Badge>
                                )}
                                {unread > 0 && (
                                    <Badge aria-label={t('chat.list.unread', { count: unread })}>{unread}</Badge>
                                )}
                            </Link>
                        </li>
                    );
                })}
            </ul>
        </nav>
    );
}
