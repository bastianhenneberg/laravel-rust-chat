import { lazy, Suspense, useEffect, useRef, useState } from 'react';

import { Button } from '@/components/ui/button';
import { Field, FieldError } from '@/components/ui/field';
import { Textarea } from '@/components/ui/textarea';
import { type ChatShownMessage } from '@/wayfinder/pages';

import { ChatRefusal, toast, useApi } from './api';
import { errorText, useTranslation } from './i18n';
import { useChat } from './state';

// The recorder loads only when someone records: most messages are typed.
const VoiceRecorder = lazy(() => import('./voice'));

const DRAFT_PAUSE_MS = 800;
const TYPING_EVERY_MS = 4000;

/** A key of the message, so sending it again after a lost answer doesn't send it twice. */
function clientRef(): string {
    return `web:${crypto.randomUUID()}`;
}

/**
 * Where a member writes: Enter sends, Shift+Enter starts a new line. In a conversation, not a thread, what they write
 * is kept as their draft on the server after each pause, and when they leave the conversation.
 */
export function Composer({
    conversation,
    threadRoot = null,
    draft = null,
    onSent,
}: {
    conversation: number;
    threadRoot?: number | null;
    draft?: string | null;
    onSent: (message: ChatShownMessage) => void;
}) {
    const { t } = useTranslation();
    const api = useApi();
    const { dispatch, abilities } = useChat();
    const [text, setText] = useState(draft ?? '');
    const [files, setFiles] = useState<File[]>([]);
    const [error, setError] = useState<string | null>(null);
    const [sending, setSending] = useState(false);
    const [recording, setRecording] = useState(false);
    const saved = useRef(draft ?? '');
    const pending = useRef<string | null>(null);
    const inFlight = useRef(false);
    const lastTyping = useRef(0);
    const keepsDraft = threadRoot === null;
    const fileInput = useRef<HTMLInputElement>(null);

    function keep(value: string) {
        if (!keepsDraft || inFlight.current || value === saved.current) {
            return;
        }
        saved.current = value;
        const kept = value.trim() === '' ? null : value;
        dispatch({ type: 'draft', conversation, draft: kept });
        api.draft(conversation, kept).catch((refusal: unknown) => {
            if (refusal instanceof ChatRefusal) {
                setError(errorText(t, refusal));
            }
        });
    }

    useEffect(() => {
        if (!keepsDraft) {
            return;
        }
        pending.current = text;
        const pause = window.setTimeout(() => keep(text), DRAFT_PAUSE_MS);
        return () => window.clearTimeout(pause);
    }, [text]);

    useEffect(
        () => () => {
            if (pending.current !== null) {
                keep(pending.current);
            }
        },
        [],
    );

    function typed(value: string) {
        setText(value);
        setError(null);
        const now = Date.now();
        if (value !== '' && now - lastTyping.current > TYPING_EVERY_MS) {
            lastTyping.current = now;
            api.typing(conversation).catch(() => undefined);
        }
    }

    async function send(data: FormData | Record<string, unknown>) {
        setSending(true);
        inFlight.current = true;
        try {
            const message = await api.send(conversation, data);
            onSent(message);
            setText('');
            setFiles([]);
            setError(null);
            pending.current = '';
            saved.current = '';
            if (keepsDraft) {
                dispatch({ type: 'draft', conversation, draft: null });
            }
            return true;
        } catch (refusal) {
            const reason = errorText(t, refusal instanceof ChatRefusal ? refusal : new ChatRefusal(0, {}, ''));
            setError(reason);
            toast('error', 'chat.toasts.refused', { reason });
            return false;
        } finally {
            inFlight.current = false;
            setSending(false);
        }
    }

    function submit() {
        if (sending || (text.trim() === '' && files.length === 0)) {
            return;
        }
        const ref = clientRef();
        if (files.length === 0) {
            void send({ body: text, thread_root: threadRoot, client_ref: ref });
            return;
        }
        const data = new FormData();
        if (text.trim() !== '') {
            data.append('body', text);
        }
        files.forEach((file) => data.append('files[]', file));
        if (threadRoot !== null) {
            data.append('thread_root', String(threadRoot));
        }
        data.append('client_ref', ref);
        void send(data);
    }

    async function sendVoice(recording: Blob, type: string) {
        const data = new FormData();
        const extension = type.includes('mp4') ? 'm4a' : type.includes('ogg') ? 'ogg' : 'webm';
        data.append('files[]', new File([recording], `voice.${extension}`, { type }));
        data.append('voice', '1');
        if (threadRoot !== null) {
            data.append('thread_root', String(threadRoot));
        }
        data.append('client_ref', clientRef());
        if (await send(data)) {
            setRecording(false);
        }
    }

    const id = `chat-composer-${conversation}-${threadRoot ?? 'main'}`;
    const mayRecord = abilities.includes('use_voice') && typeof MediaRecorder !== 'undefined';

    return (
        <form
            className="grid gap-2 border-t p-3"
            onSubmit={(event) => {
                event.preventDefault();
                submit();
            }}
        >
            <Field data-invalid={error !== null}>
                <Textarea
                    id={id}
                    aria-label={threadRoot === null ? t('chat.composer.label') : t('chat.thread.composer')}
                    placeholder={t('chat.composer.placeholder')}
                    value={text}
                    rows={2}
                    aria-invalid={error !== null}
                    aria-describedby={error !== null ? `${id}-error` : undefined}
                    onChange={(event) => typed(event.target.value)}
                    onBlur={(event) => {
                        if (!event.currentTarget.form?.contains(event.relatedTarget)) {
                            keep(text);
                        }
                    }}
                    onKeyDown={(event) => {
                        if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
                            event.preventDefault();
                            submit();
                        }
                    }}
                />
                {error !== null && <FieldError id={`${id}-error`}>{error}</FieldError>}
            </Field>
            {files.length > 0 && (
                <ul className="flex flex-wrap gap-2 text-sm" aria-label={t('chat.composer.files')}>
                    {files.map((file, index) => (
                        <li
                            key={`${file.name}-${index}`}
                            className="flex items-center gap-1 rounded-md border px-2 py-1"
                        >
                            <bdi className="truncate">{file.name}</bdi>
                            <Button
                                type="button"
                                size="sm"
                                variant="ghost"
                                aria-label={t('chat.composer.remove_file', { name: file.name })}
                                onClick={() => setFiles(files.filter((_, other) => other !== index))}
                            >
                                ×
                            </Button>
                        </li>
                    ))}
                </ul>
            )}
            {recording ? (
                <Suspense fallback={null}>
                    <VoiceRecorder sending={sending} onSend={sendVoice} onCancel={() => setRecording(false)} />
                </Suspense>
            ) : (
                <div className="flex flex-wrap items-center justify-end gap-2">
                    <input
                        ref={fileInput}
                        type="file"
                        multiple
                        hidden
                        onChange={(event) => setFiles([...files, ...Array.from(event.target.files ?? [])])}
                    />
                    <Button type="button" variant="outline" onClick={() => fileInput.current?.click()}>
                        {t('chat.composer.attach')}
                    </Button>
                    {mayRecord && (
                        <Button type="button" variant="outline" onClick={() => setRecording(true)}>
                            {t('chat.voice.record')}
                        </Button>
                    )}
                    <Button type="submit" disabled={sending}>
                        {t('chat.composer.send')}
                    </Button>
                </div>
            )}
        </form>
    );
}
