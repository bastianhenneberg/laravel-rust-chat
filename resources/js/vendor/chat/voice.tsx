import { useEffect, useRef, useState } from 'react';

import { Button } from '@/components/ui/button';

import { useTranslation } from './i18n';
import { clock } from './player';

/** A recording ends by itself after this long, so a forgotten one doesn't grow without end. */
const LONGEST_MS = 5 * 60_000;

/** A finished recording, with the reference that makes sending it again arrive once. */
export interface Recording {
    sound: Blob;
    type: string;
    durationMs: number;
    ref: string;
}

/**
 * Records a voice message from the microphone while it is shown. The browser picks the format it records in, WebM,
 * MP4 or Ogg; the server reads each and hands the recording to the application's speech-to-text. A recording that
 * isn't sent stays, with the reason beside it, until it is sent again or cancelled.
 */
export default function VoiceRecorder({
    sending,
    onSend,
    onCancel,
}: {
    sending: boolean;
    onSend: (recording: Recording) => Promise<string | null>;
    onCancel: () => void;
}) {
    const { t } = useTranslation();
    const [seconds, setSeconds] = useState(0);
    const [refused, setRefused] = useState(false);
    const [taken, setTaken] = useState<Recording | null>(null);
    const [error, setError] = useState<string | null>(null);
    const recorder = useRef<MediaRecorder | null>(null);
    const ticking = useRef<number | undefined>(undefined);
    const chunks = useRef<Blob[]>([]);
    const sendWhenStopped = useRef(false);

    async function deliver(recording: Recording) {
        setError(await onSend(recording));
    }

    useEffect(() => {
        let stream: MediaStream | null = null;
        let cancelled = false;
        navigator.mediaDevices
            .getUserMedia({ audio: true })
            .then((granted) => {
                if (cancelled) {
                    granted.getTracks().forEach((track) => track.stop());
                    return;
                }
                stream = granted;
                const started = new MediaRecorder(granted);
                started.ondataavailable = (event) => chunks.current.push(event.data);
                started.onstop = () => {
                    granted.getTracks().forEach((track) => track.stop());
                    if (sendWhenStopped.current) {
                        const recording = {
                            sound: new Blob(chunks.current, { type: started.mimeType }),
                            type: started.mimeType,
                            durationMs: Math.min(LONGEST_MS, Math.max(1, Math.round(performance.now() - startedAt))),
                            ref: `web:${crypto.randomUUID()}`,
                        };
                        setTaken(recording);
                        void deliver(recording);
                    }
                };
                const startedAt = performance.now();
                started.start();
                recorder.current = started;
            })
            .catch(() => setRefused(true));
        ticking.current = window.setInterval(() => setSeconds((counted) => counted + 1), 1000);
        return () => {
            cancelled = true;
            window.clearInterval(ticking.current);
            if (recorder.current?.state === 'recording') {
                recorder.current.stop();
            }
            stream?.getTracks().forEach((track) => track.stop());
        };
    }, []);

    function stop() {
        window.clearInterval(ticking.current);
        sendWhenStopped.current = true;
        recorder.current?.stop();
    }

    useEffect(() => {
        if (seconds * 1000 >= LONGEST_MS) {
            stop();
        }
    }, [seconds]);

    if (refused) {
        return (
            <div className="flex flex-wrap items-center justify-end gap-2 text-sm">
                <span role="alert">{t('chat.voice.no_microphone')}</span>
                <Button type="button" variant="outline" onClick={onCancel}>
                    {t('chat.cancel')}
                </Button>
            </div>
        );
    }

    const shownTime = clock(taken === null ? seconds * 1000 : taken.durationMs);

    return (
        <div className="grid gap-2">
            <div className="flex flex-wrap items-center justify-end gap-2">
                <span role="status" className="mr-auto flex items-center gap-2 text-sm">
                    {taken === null ? (
                        <span aria-hidden className="size-2.5 animate-pulse rounded-full bg-destructive" />
                    ) : (
                        <span aria-hidden className="size-2.5 rounded-full bg-muted-foreground" />
                    )}
                    {taken === null
                        ? t('chat.voice.recording', { time: shownTime })
                        : t('chat.voice.recorded', { time: shownTime })}
                </span>
                <Button type="button" variant="outline" onClick={onCancel}>
                    {t('chat.cancel')}
                </Button>
                <Button
                    type="button"
                    disabled={sending}
                    onClick={() => (taken === null ? stop() : void deliver(taken))}
                >
                    {t('chat.voice.send')}
                </Button>
            </div>
            {error !== null && (
                <p role="alert" className="text-right text-sm text-destructive">
                    {error}
                </p>
            )}
        </div>
    );
}
