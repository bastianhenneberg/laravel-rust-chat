import { useRef, useState } from 'react';

import { Button } from '@/components/ui/button';

import { toast } from './api';
import { useTranslation } from './i18n';
import { PauseIcon, PlayIcon } from './icons';

/** A length in milliseconds as minutes and seconds, such as `1:05`. */
export function clock(milliseconds: number): string {
    const seconds = Math.floor(milliseconds / 1000);
    return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}

/**
 * A voice message's player, in the theme's colours: play and pause, how far it played and how long it is. The
 * browser's own player shows no length for a recording a browser made, which doesn't say it itself, so the length is
 * the one measured while recording, or else what the browser reads from the file.
 */
export function VoicePlayer({ src, durationMs }: { src: string; durationMs: number | null }) {
    const { t } = useTranslation();
    const audio = useRef<HTMLAudioElement>(null);
    const [playing, setPlaying] = useState(false);
    const [played, setPlayed] = useState(0);
    const [read, setRead] = useState<number | null>(null);
    const length = durationMs ?? read;

    function toggle() {
        const element = audio.current;
        if (!element) {
            return;
        }
        if (playing) {
            element.pause();
        } else {
            element.play().catch(() => toast('error', 'chat.toasts.refused', { reason: t('chat.voice.unplayable') }));
        }
    }

    const share = length ? Math.min(100, (played / length) * 100) : 0;

    return (
        <div
            role="group"
            aria-label={t('chat.voice.message')}
            className="flex items-center gap-3 rounded-full bg-muted p-1 pr-4"
        >
            <audio
                ref={audio}
                preload="none"
                src={src}
                onPlay={() => setPlaying(true)}
                onPause={() => setPlaying(false)}
                onEnded={() => setPlayed(0)}
                onTimeUpdate={(event) => setPlayed(event.currentTarget.currentTime * 1000)}
                onLoadedMetadata={(event) => {
                    const seconds = event.currentTarget.duration;
                    setRead(Number.isFinite(seconds) ? seconds * 1000 : null);
                }}
            />
            <Button
                type="button"
                size="icon"
                variant="ghost"
                className="rounded-full"
                aria-label={playing ? t('chat.voice.pause') : t('chat.voice.play')}
                onClick={toggle}
            >
                {playing ? <PauseIcon /> : <PlayIcon />}
            </Button>
            <div
                role="progressbar"
                aria-label={t('chat.voice.played')}
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round(share)}
                className="h-1.5 flex-1 overflow-hidden rounded-full bg-background"
            >
                <div className="h-full bg-primary" style={{ width: `${share}%` }} />
            </div>
            <span className="text-xs text-muted-foreground tabular-nums">
                {played > 0 && `${clock(played)} / `}
                {length === null ? '–:––' : clock(length)}
            </span>
        </div>
    );
}
