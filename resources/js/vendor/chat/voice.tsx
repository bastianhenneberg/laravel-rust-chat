import { useEffect, useRef, useState } from 'react';

import { Button } from '@/components/ui/button';

import { useTranslation } from './i18n';
import { clock } from './player';

/** A recording ends by itself after this long, so a forgotten one doesn't grow without end. */
const LONGEST_MS = 5 * 60_000;

/**
 * Records a voice message from the microphone while it is shown. The browser picks the format it records in, WebM,
 * MP4 or Ogg; the server reads each and hands the recording to the application's speech-to-text.
 */
export default function VoiceRecorder({
    sending,
    onSend,
    onCancel,
}: {
    sending: boolean;
    onSend: (recording: Blob, type: string, durationMs: number) => void;
    onCancel: () => void;
}) {
    const { t } = useTranslation();
    const [seconds, setSeconds] = useState(0);
    const [refused, setRefused] = useState(false);
    const recorder = useRef<MediaRecorder | null>(null);
    const chunks = useRef<Blob[]>([]);
    const sendWhenStopped = useRef(false);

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
                        const lasted = Math.min(LONGEST_MS, Math.max(1, Math.round(performance.now() - startedAt)));
                        onSend(new Blob(chunks.current, { type: started.mimeType }), started.mimeType, lasted);
                    }
                };
                const startedAt = performance.now();
                started.start();
                recorder.current = started;
            })
            .catch(() => setRefused(true));
        const clock = window.setInterval(() => setSeconds((counted) => counted + 1), 1000);
        return () => {
            cancelled = true;
            window.clearInterval(clock);
            if (recorder.current?.state === 'recording') {
                recorder.current.stop();
            }
            stream?.getTracks().forEach((track) => track.stop());
        };
    }, []);

    function stop() {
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

    return (
        <div className="flex flex-wrap items-center justify-end gap-2">
            <span role="status" className="flex items-center gap-2 text-sm">
                <span aria-hidden className="size-2.5 animate-pulse rounded-full bg-red-500" />
                {t('chat.voice.recording', { time: clock(seconds * 1000) })}
            </span>
            <Button type="button" variant="outline" onClick={onCancel}>
                {t('chat.cancel')}
            </Button>
            <Button type="button" disabled={sending} onClick={stop}>
                {t('chat.voice.send')}
            </Button>
        </div>
    );
}
