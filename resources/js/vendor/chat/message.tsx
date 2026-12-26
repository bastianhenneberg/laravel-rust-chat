import { type ReactNode, useState } from 'react';

import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Textarea } from '@/components/ui/textarea';
import { type ChatAttachment, type ChatCall, type ChatMember, type ChatShownMessage } from '@/wayfinder/pages';

import { ChatRefusal, memberKey, sameMember, toast, useApi } from './api';
import { MessageDocument } from './document';
import { type Translate, errorText, useTranslation } from './i18n';
import { AgentBadge, MemberAvatar, useMentionNames, useNames } from './people';
import { useChat } from './state';
import { VoicePlayer } from './player';

/** The emoji a member reacts with in one click; any other they type. */
export const QUICK_REACTIONS = ['👍', '❤️', '😂', '🎉', '👀', '✅'];

function size(bytes: number, locale: string): string {
    const units = ['byte', 'kilobyte', 'megabyte', 'gigabyte'] as const;
    let value = bytes;
    let unit = 0;
    while (value >= 1000 && unit < units.length - 1) {
        value /= 1000;
        unit += 1;
    }
    return new Intl.NumberFormat(locale, { style: 'unit', unit: units[unit], maximumFractionDigits: 1 }).format(value);
}

function Attachment({ attachment, voice }: { attachment: ChatAttachment; voice: boolean }) {
    const { t, locale } = useTranslation();
    const api = useApi();
    const url = api.attachmentUrl(attachment.id);

    if (voice) {
        return (
            <figure className="grid gap-1">
                <VoicePlayer src={url} durationMs={attachment.duration_ms} />
                <figcaption className="text-sm text-muted-foreground">
                    {attachment.transcript ? <bdi>{attachment.transcript}</bdi> : t('chat.voice.no_transcript')}
                </figcaption>
            </figure>
        );
    }
    if (attachment.media_type.startsWith('image/')) {
        return (
            <a href={url} target="_blank" rel="noopener noreferrer">
                <img
                    src={url}
                    alt={attachment.name}
                    loading="lazy"
                    className="max-h-60 rounded-md border object-contain"
                />
            </a>
        );
    }
    return (
        <a href={url} className="flex min-w-0 items-center gap-2 rounded-md border p-2 text-sm hover:bg-accent">
            <bdi className="min-w-0 truncate font-medium">{attachment.name}</bdi>
            <span className="shrink-0 text-muted-foreground">{size(attachment.size, locale)}</span>
        </a>
    );
}

function time(value: string, locale: string): string {
    return new Intl.DateTimeFormat(locale, { dateStyle: 'short', timeStyle: 'short' }).format(new Date(value));
}

/** How the call went, as `reader` had it: they missed it, or nobody took theirs. */
export function callText(call: ChatCall, reader: ChatMember, t: Translate): string {
    return t(sameMember(call.caller, reader) ? 'chat.call.not_answered' : 'chat.call.missed');
}

/** A message, with what the reader may do with it in its menu. */
export function MessageItem({
    message,
    onThread,
    inThread = false,
    callBack,
}: {
    message: ChatShownMessage;
    onThread?: (message: ChatShownMessage) => void;
    inThread?: boolean;
    /** What calls back, beside a call the reader missed. */
    callBack?: ReactNode;
}) {
    const { t, tc, locale } = useTranslation();
    const api = useApi();
    const { state, dispatch, abilities } = useChat();
    const nameOf = useNames(state.people);
    const mentionedIn = useMentionNames(state.people);
    const [editing, setEditing] = useState<string | null>(null);
    const [deleting, setDeleting] = useState(false);
    const [busy, setBusy] = useState(false);
    // Only a system message has no author on its own; any other lost it with its author's account.
    const name =
        message.author === null && message.kind !== 'system'
            ? t('chat.message.deleted_account')
            : nameOf(message.author);
    const mine = sameMember(message.author, state.me);
    const isDeleted = message.deleted_at !== null;
    const pins = state.open?.pins ?? null;
    const isPinned = pins?.includes(message.id) ?? false;
    const mayDelete = mine || abilities.includes('moderate');

    async function run(change: () => Promise<unknown>, success?: Parameters<typeof toast>[1]) {
        setBusy(true);
        try {
            await change();
            if (success) {
                toast('success', success);
            }
            return true;
        } catch (error) {
            toast('error', 'chat.toasts.refused', {
                reason: errorText(t, error instanceof ChatRefusal ? error : new ChatRefusal(0, {}, '')),
            });
            return false;
        } finally {
            setBusy(false);
        }
    }

    async function react(emoji: string) {
        const on = !message.reactions.some(
            (reaction) => reaction.emoji === emoji && reaction.members.some((member) => sameMember(member, state.me)),
        );
        if (await run(() => api.react(message.id, emoji, on))) {
            dispatch({ type: 'reacted', message: message.id, emoji, on });
        }
    }

    async function saveEdit() {
        if (editing === null) {
            return;
        }
        await run(async () => {
            dispatch({ type: 'changed', message: await api.edit(message.id, editing) });
            setEditing(null);
        }, 'chat.toasts.edited');
    }

    if (message.kind === 'system') {
        return (
            <li className="py-1 text-center text-sm text-muted-foreground">
                {message.document ? (
                    <MessageDocument document={message.document} nameOf={mentionedIn(message)} />
                ) : null}
            </li>
        );
    }

    if (message.kind === 'call') {
        const missed = message.call !== null && !sameMember(message.call.caller, state.me);
        return (
            <li className="flex flex-wrap items-center justify-center gap-x-2 gap-y-1 py-1 text-sm text-muted-foreground">
                {message.call ? (
                    <>
                        <span>{callText(message.call, state.me, t)}</span>
                        <span aria-hidden>·</span>
                        <time dateTime={message.call.at}>{time(message.call.at, locale)}</time>
                        {missed && callBack}
                    </>
                ) : (
                    <span className="italic">{t('chat.message.deleted')}</span>
                )}
            </li>
        );
    }

    return (
        <li
            className="group flex gap-3 rounded-md px-2 py-1.5 hover:bg-accent/40"
            aria-label={t('chat.message.from', { name })}
        >
            <MemberAvatar profile={message.author ? state.people[memberKey(message.author)] : undefined} name={name} />
            <div className="grid min-w-0 flex-1 grid-cols-[minmax(0,1fr)] gap-1">
                <div className="flex flex-wrap items-baseline gap-x-2">
                    <span className="font-medium">
                        <bdi>{name}</bdi>
                    </span>
                    <AgentBadge member={message.author} />
                    <time dateTime={message.created_at} className="text-xs text-muted-foreground">
                        {time(message.created_at, locale)}
                    </time>
                    {message.edited_at && !isDeleted && (
                        <span className="text-xs text-muted-foreground">{t('chat.message.edited')}</span>
                    )}
                    {isPinned && <span className="text-xs text-muted-foreground">{t('chat.message.pinned')}</span>}
                </div>
                {isDeleted ? (
                    <p className="text-sm text-muted-foreground italic">{t('chat.message.deleted')}</p>
                ) : editing !== null ? (
                    <form
                        className="grid gap-2"
                        onSubmit={(event) => {
                            event.preventDefault();
                            void saveEdit();
                        }}
                    >
                        <Textarea
                            aria-label={t('chat.message.edit_label')}
                            value={editing}
                            onChange={(event) => setEditing(event.target.value)}
                        />
                        <div className="flex gap-2">
                            <Button type="submit" size="sm" disabled={busy}>
                                {t('chat.message.save')}
                            </Button>
                            <Button type="button" size="sm" variant="outline" onClick={() => setEditing(null)}>
                                {t('chat.cancel')}
                            </Button>
                        </div>
                    </form>
                ) : (
                    <>
                        {message.document && (
                            <MessageDocument document={message.document} nameOf={mentionedIn(message)} />
                        )}
                        {message.attachments.map((attachment) => (
                            <Attachment key={attachment.id} attachment={attachment} voice={message.kind === 'voice'} />
                        ))}
                    </>
                )}
                {message.reactions.length > 0 && (
                    <ul className="flex flex-wrap gap-1" aria-label={t('chat.reactions.label')}>
                        {message.reactions.map((reaction) => {
                            const reacted = reaction.members.some((member) => sameMember(member, state.me));
                            return (
                                <li key={reaction.emoji}>
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant={reacted ? 'secondary' : 'outline'}
                                        aria-pressed={reacted}
                                        aria-label={t('chat.reactions.toggle', {
                                            emoji: reaction.emoji,
                                            count: reaction.members.length,
                                        })}
                                        disabled={busy || isDeleted}
                                        onClick={() => void react(reaction.emoji)}
                                    >
                                        {reaction.emoji} {reaction.members.length}
                                    </Button>
                                </li>
                            );
                        })}
                    </ul>
                )}
                {!inThread && message.thread_reply_count > 0 && onThread && (
                    <Button
                        type="button"
                        variant="link"
                        size="sm"
                        className="justify-self-start px-0"
                        onClick={() => onThread(message)}
                    >
                        {tc('chat.thread.replies', message.thread_reply_count)}
                    </Button>
                )}
            </div>
            {!isDeleted && (
                <DropdownMenu>
                    <DropdownMenuTrigger asChild>
                        <Button
                            type="button"
                            size="sm"
                            variant="ghost"
                            aria-label={t('chat.message.actions', { name })}
                        >
                            …
                        </Button>
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end">
                        <div className="grid grid-cols-3 gap-1 p-1">
                            {QUICK_REACTIONS.map((emoji) => (
                                <DropdownMenuItem
                                    key={emoji}
                                    className="justify-center"
                                    aria-label={t('chat.reactions.add', { emoji })}
                                    onSelect={() => void react(emoji)}
                                >
                                    {emoji}
                                </DropdownMenuItem>
                            ))}
                        </div>
                        <DropdownMenuSeparator />
                        {!inThread && onThread && (
                            <DropdownMenuItem onSelect={() => onThread(message)}>
                                {t('chat.thread.reply')}
                            </DropdownMenuItem>
                        )}
                        {pins && (
                            <DropdownMenuItem
                                onSelect={() =>
                                    void run(
                                        async () => {
                                            await api.pin(message.id, !isPinned);
                                            dispatch({ type: 'pinned', message: message.id, on: !isPinned });
                                        },
                                        isPinned ? 'chat.toasts.unpinned' : 'chat.toasts.pinned',
                                    )
                                }
                            >
                                {isPinned ? t('chat.message.unpin') : t('chat.message.pin')}
                            </DropdownMenuItem>
                        )}
                        <DropdownMenuItem
                            onSelect={() => void run(() => api.bookmark(message.id, true), 'chat.toasts.bookmarked')}
                        >
                            {t('chat.message.bookmark')}
                        </DropdownMenuItem>
                        {mine && message.kind === 'text' && (
                            <DropdownMenuItem onSelect={() => setEditing(message.body ?? '')}>
                                {t('chat.message.edit')}
                            </DropdownMenuItem>
                        )}
                        {mayDelete && (
                            <DropdownMenuItem variant="destructive" onSelect={() => setDeleting(true)}>
                                {t('chat.message.delete')}
                            </DropdownMenuItem>
                        )}
                    </DropdownMenuContent>
                </DropdownMenu>
            )}
            <Dialog open={deleting} onOpenChange={setDeleting}>
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>{t('chat.message.delete_title')}</DialogTitle>
                        <DialogDescription>{t('chat.message.delete_description')}</DialogDescription>
                    </DialogHeader>
                    <DialogFooter>
                        <Button type="button" variant="outline" onClick={() => setDeleting(false)}>
                            {t('chat.cancel')}
                        </Button>
                        <Button
                            type="button"
                            variant="destructive"
                            disabled={busy}
                            onClick={() =>
                                void run(async () => {
                                    await api.remove(message.id);
                                    dispatch({ type: 'deleted', message: message.id, now: Date.now() });
                                    setDeleting(false);
                                }, 'chat.toasts.deleted')
                            }
                        >
                            {t('chat.message.delete')}
                        </Button>
                    </DialogFooter>
                </DialogContent>
            </Dialog>
        </li>
    );
}
