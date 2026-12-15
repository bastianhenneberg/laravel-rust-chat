import { Button } from '@/components/ui/button';

import { memberKey, toast } from './api';
import { useRefusalToast, useTranslation } from './i18n';
import { ClockIcon } from './icons';
import { intoConversation, unqueue } from './offline';
import { MemberAvatar, useNames } from './people';
import { useChat } from './state';

/**
 * What the reader wrote in the conversation, or in the thread of `threadRoot`, that waits to be sent: after its
 * messages, each with why it waits, and a button that takes it back. What was written in a thread that is gone since
 * waits in the conversation, where it can be sent instead.
 */
export function QueuedMessages({
    conversation,
    threadRoot = null,
}: {
    conversation: number;
    threadRoot?: number | null;
}) {
    const { t } = useTranslation();
    const refused = useRefusalToast();
    const { state } = useChat();
    const name = useNames(state.people)(state.me);
    const waiting = state.queued.filter(
        (message) =>
            message.conversation === conversation &&
            (message.thread_gone ? threadRoot === null : message.thread_root === threadRoot),
    );

    if (waiting.length === 0) {
        return null;
    }

    return (
        <ol aria-label={t('chat.offline.queued')} className="grid gap-1">
            {waiting.map((message) => (
                <li
                    key={message.client_ref}
                    className="flex gap-3 rounded-md px-2 py-1.5 opacity-75"
                    aria-label={t('chat.message.from', { name })}
                >
                    <MemberAvatar profile={state.people[memberKey(state.me)]} name={name} />
                    <div className="grid min-w-0 flex-1 gap-1">
                        <p className="text-sm break-words whitespace-pre-wrap">
                            <bdi>{message.body}</bdi>
                        </p>
                        <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                            <span className={`flex items-center gap-1 ${message.refusal ? 'text-destructive' : ''}`}>
                                <ClockIcon />
                                {message.refusal
                                    ? t('chat.offline.not_sent', { reason: message.refusal })
                                    : t('chat.offline.waiting')}
                            </span>
                            {message.thread_gone && (
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="ghost"
                                    onClick={() =>
                                        intoConversation(state.me, message)
                                            .then(() => toast('success', 'chat.toasts.into_conversation'))
                                            .catch(refused)
                                    }
                                >
                                    {t('chat.offline.into_conversation')}
                                </Button>
                            )}
                            <Button
                                type="button"
                                size="sm"
                                variant="ghost"
                                onClick={() =>
                                    unqueue(message.client_ref)
                                        .then(() => toast('success', 'chat.toasts.withdrawn'))
                                        .catch(refused)
                                }
                            >
                                {message.refusal ? t('chat.offline.discard') : t('chat.offline.withdraw')}
                            </Button>
                        </div>
                    </div>
                </li>
            ))}
        </ol>
    );
}
