import { Avatar, AvatarFallback, AvatarImage } from '@/components/ui/avatar';
import { Badge } from '@/components/ui/badge';
import { type ChatMember, type ChatProfiled, type ChatShownMessage } from '@/wayfinder/pages';

import { memberKey } from './api';
import { useTranslation } from './i18n';

/** How the page names a member: as the application shows them, or as someone it doesn't know yet. */
export function useNames(people: Record<string, ChatProfiled>) {
    const { t } = useTranslation();
    return (member: ChatMember | null) =>
        member ? (people[memberKey(member)]?.name ?? t('chat.someone')) : t('chat.system');
}

/** How a message names the members it mentions: one whose account is gone since as a deleted account. */
export function useMentionNames(people: Record<string, ChatProfiled>) {
    const { t } = useTranslation();
    const nameOf = useNames(people);
    return (message: Pick<ChatShownMessage, 'forgotten'>) => {
        const gone = new Set(message.forgotten.map(memberKey));
        return (member: ChatMember) =>
            gone.has(memberKey(member)) ? t('chat.message.deleted_account') : nameOf(member);
    };
}

/** Tells an AI agent from a person wherever the chat names a member: an agent writes as itself, not as someone. */
export function AgentBadge({ member }: { member: ChatMember | null | undefined }) {
    const { t } = useTranslation();
    if (member?.kind !== 'agent') {
        return null;
    }
    return (
        <Badge variant="secondary" className="shrink-0" title={t('chat.agent_hint')}>
            {t('chat.agent')}
        </Badge>
    );
}

// The first and the last word give their first letter or digit, as the application's own avatars do: "Ada (Test)" is
// "AT", not "A(", and a word of signs gives none.
function initials(name: string): string {
    const firsts = name
        .split(/\s+/)
        .map((word) => word.match(/[\p{L}\p{N}]/u)?.[0])
        .filter((first) => first !== undefined);

    if (firsts.length === 0) {
        return '';
    }

    return (firsts[0] + (firsts.length > 1 ? firsts[firsts.length - 1] : '')).toUpperCase();
}

export function MemberAvatar({
    profile,
    name,
    className = 'size-8',
}: {
    profile?: ChatProfiled;
    name: string;
    className?: string;
}) {
    return (
        <Avatar className={className}>
            {profile?.avatar_url && <AvatarImage src={profile.avatar_url} alt="" />}
            <AvatarFallback aria-hidden>{initials(name)}</AvatarFallback>
        </Avatar>
    );
}
