import { Avatar, AvatarFallback, AvatarImage } from '@/components/ui/avatar';
import { type ChatMember, type ChatProfiled } from '@/wayfinder/pages';

import { memberKey } from './api';
import { useTranslation } from './i18n';

/** How the page names a member: as the application shows them, or as someone it doesn't know yet. */
export function useNames(people: Record<string, ChatProfiled>) {
    const { t } = useTranslation();
    return (member: ChatMember | null) =>
        member ? (people[memberKey(member)]?.name ?? t('chat.someone')) : t('chat.system');
}

function initials(name: string): string {
    return name
        .split(/\s+/)
        .filter(Boolean)
        .slice(0, 2)
        .map((part) => part[0]?.toUpperCase() ?? '')
        .join('');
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
