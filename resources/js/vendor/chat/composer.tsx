import { router } from '@inertiajs/react';
import { lazy, Suspense, useEffect, useRef, useState } from 'react';

import { Button } from '@/components/ui/button';
import { Field, FieldError } from '@/components/ui/field';
import { Textarea } from '@/components/ui/textarea';
import { type ChatShownMessage } from '@/wayfinder/pages';

import { ChatRefusal, toast, useApi } from './api';
import { isReachable, useReachable } from './connection';
import { errorText, useRefusalToast, useTranslation } from './i18n';
import { queue } from './offline';
import { useChat } from './state';
import { MicrophoneIcon, PaperclipIcon } from './icons';
import type { Recording } from './voice';

// The recorder loads only when someone records: most messages are typed.
const VoiceRecorder = lazy(() => import('./voice'));

const DRAFT_PAUSE_MS = 800;
const TYPING_EVERY_MS = 4000;

/** What is about to be sent: sent again unchanged after a lost answer, it keeps its key and is sent once. */
interface Unsent {
    text: string;
    files: File[];
    ref: string;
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
    const { state, dispatch, abilities } = useChat();
    const refused = useRefusalToast();
    const [text, setText] = useState(draft ?? '');
    const [files, setFiles] = useState<File[]>([]);
    const [error, setError] = useState<string | null>(null);
    const [sending, setSending] = useState(false);
    const [recording, setRecording] = useState(false);
    const saved = useRef(draft ?? '');
    const pending = useRef<string | null>(null);
    const inFlight = useRef(false);
    const written = useRef(text);
    const unsent = useRef<Unsent | null>(null);
    const keeping = useRef<Promise<unknown>>(Promise.resolve());
    const lastTyping = useRef(0);
    const typingRefused = useRef(false);
    const keepsDraft = threadRoot === null;
    const fileInput = useRef<HTMLInputElement>(null);
    const reachable = useReachable();

    function keep(value: string) {
        if (!keepsDraft || inFlight.current || value === saved.current || !isReachable()) {
            return;
        }
        saved.current = value;
        const kept = value.trim() === '' ? null : value;
        dispatch({ type: 'draft', conversation, draft: kept });
        keeping.current = api.draft(conversation, kept).catch((refusal: unknown) => {
            if (refusal instanceof ChatRefusal && refusal.status === 422) {
                setError(errorText(t, refusal));
            }
            refused(refusal);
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
        written.current = value;
        setText(value);
        setError(null);
        const now = Date.now();
        if (value !== '' && now - lastTyping.current > TYPING_EVERY_MS && isReachable()) {
            lastTyping.current = now;
            api.typing(conversation)
                .then(() => (typingRefused.current = false))
                .catch((refusal: unknown) => {
                    // Typing is told every few seconds: one toast says it fails, not one each time.
                    if (!typingRefused.current) {
                        typingRefused.current = true;
                        refused(refusal);
                    }
                });
        }
    }

    async function send(data: FormData | Record<string, unknown>, written: Unsent | null) {
        setSending(true);
        inFlight.current = true;
        try {
            // A draft still on its way would otherwise arrive after the message, and stand again as the draft.
            await keeping.current;
            const message = await api.send(conversation, data);
            inFlight.current = false;
            onSent(message);
            if (written !== null) {
                setError(null);
                unsent.current = null;
                sentWritten(written);
            }
            return null;
        } catch (refusal) {
            if (refusal instanceof ChatRefusal && refusal.status === 0 && written?.files.length === 0) {
                await waitForConnection(written).catch(refused);
                return null;
            }
            const reason = errorText(t, refusal instanceof ChatRefusal ? refusal : new ChatRefusal(0, {}, ''));
            if (written !== null) {
                setError(reason);
            }
            toast('error', 'chat.toasts.refused', { reason });
            return reason;
        } finally {
            inFlight.current = false;
            setSending(false);
        }
    }

    /** Takes what was sent out of the field and the files, and keeps what was written meanwhile as the draft. */
    function sentWritten(sent: Unsent) {
        setFiles((attached) => attached.filter((file) => !sent.files.includes(file)));
        const rest = written.current === sent.text ? '' : written.current;
        written.current = rest;
        setText(rest);
        pending.current = rest;
        if (keepsDraft && sent.text.trim() !== '') {
            saved.current = '';
            dispatch({ type: 'draft', conversation, draft: null });
            keep(rest);
        }
    }

    /**
     * Keeps a text written without a connection, to be sent under its key once there is one. In a tab whose reader no
     * longer owns what the browser keeps, signed out elsewhere or since another signed in, it stays in the field, and
     * the page, visited again, leads to the sign-in or to the chat of who is signed in now.
     */
    async function waitForConnection(writing: Unsent) {
        const waits = await queue(state.me, {
            client_ref: writing.ref,
            conversation,
            thread_root: threadRoot,
            body: writing.text,
            written_at: new Date().toISOString(),
            refusal: null,
        });
        if (!waits) {
            toast('error', 'chat.toasts.signed_out');
            router.reload();
            return;
        }
        unsent.current = null;
        setError(null);
        sentWritten(writing);
        toast('success', 'chat.toasts.queued');
    }

    function submit() {
        if (sending || (text.trim() === '' && files.length === 0)) {
            return;
        }
        const before = unsent.current;
        const same =
            before?.text === text &&
            before.files.length === files.length &&
            before.files.every((file, index) => file === files[index]);
        const writing: Unsent = same ? before : { text, files, ref: `web:${crypto.randomUUID()}` };
        unsent.current = writing;
        const ref = writing.ref;
        if (files.length === 0 && !isReachable()) {
            waitForConnection(writing).catch(refused);
            return;
        }
        if (files.length === 0) {
            void send({ body: text, thread_root: threadRoot, client_ref: ref }, writing);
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
        void send(data, writing);
    }

    async function sendVoice({ sound, type, durationMs, ref }: Recording) {
        const data = new FormData();
        const extension = type.includes('mp4') ? 'm4a' : type.includes('ogg') ? 'ogg' : 'webm';
        data.append('files[]', new File([sound], `voice.${extension}`, { type }));
        data.append('voice', '1');
        data.append('duration_ms', String(durationMs));
        if (threadRoot !== null) {
            data.append('thread_root', String(threadRoot));
        }
        data.append('client_ref', ref);
        const refusal = await send(data, null);
        if (refusal === null) {
            setRecording(false);
        }
        return refusal;
    }

    const id = `chat-composer-${conversation}-${threadRoot ?? 'main'}`;
    const mayRecord = abilities.includes('use_voice') && typeof MediaRecorder !== 'undefined';

    return (
        <form
            className="@container grid gap-2 border-t p-3"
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
                    aria-describedby={error !== null ? `${id}-hint ${id}-error` : `${id}-hint`}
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
                <div className="flex items-center justify-end gap-2">
                    <p id={`${id}-hint`} className="mr-auto hidden text-xs text-muted-foreground @md:block">
                        {t('chat.composer.hint')}
                    </p>
                    <input
                        ref={fileInput}
                        type="file"
                        multiple
                        hidden
                        onChange={(event) => setFiles([...files, ...Array.from(event.target.files ?? [])])}
                    />
                    {!reachable && (
                        <p id={`${id}-offline`} className="text-xs text-muted-foreground">
                            {t('chat.offline.files')}
                        </p>
                    )}
                    <Button
                        type="button"
                        variant="outline"
                        disabled={!reachable}
                        aria-describedby={reachable ? undefined : `${id}-offline`}
                        onClick={() => fileInput.current?.click()}
                    >
                        <PaperclipIcon />
                        <span className="sr-only @2xl:not-sr-only">{t('chat.composer.attach')}</span>
                    </Button>
                    {mayRecord && (
                        <Button
                            type="button"
                            variant="outline"
                            disabled={!reachable}
                            aria-describedby={reachable ? undefined : `${id}-offline`}
                            onClick={() => setRecording(true)}
                        >
                            <MicrophoneIcon />
                            <span className="sr-only @2xl:not-sr-only">{t('chat.voice.record')}</span>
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
