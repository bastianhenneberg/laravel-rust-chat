import { useState } from 'react';

import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Field, FieldError, FieldGroup, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { type ChatAvailability, type ChatStatused } from '@/wayfinder/pages';

import { ChatRefusal, toast, useApi } from './api';
import { useReachable } from './connection';
import { errorText, useTranslation } from './i18n';
import { useChat } from './state';

const AVAILABILITIES: ChatAvailability[] = ['available', 'busy', 'away', 'do_not_disturb'];

// Only the theme's tokens, so each theme colors them; the shape tells the availabilities apart without color too.
const DOT: Record<ChatAvailability | 'offline', string> = {
    available: 'bg-primary',
    busy: 'bg-destructive',
    away: 'bg-background border-2 border-primary',
    do_not_disturb:
        'bg-destructive after:absolute after:inset-x-0.5 after:top-1/2 after:h-0.5 after:-translate-y-1/2 after:bg-background',
    offline: 'bg-background border-2 border-muted-foreground/60',
};

/** What a member shows as: the availability they set, or available while online and offline otherwise. */
export function shownAvailability(status: ChatStatused | undefined, online: boolean): ChatAvailability | 'offline' {
    if (!online) {
        return 'offline';
    }
    return status?.availability ?? 'available';
}

/**
 * A small dot in the color of an availability, which a reader of the screen hears in words; `decorative` beside the
 * same words in text. `className` places it and keeps it positioned, `relative` unless it says otherwise: do not
 * disturb draws its bar inside the dot.
 */
export function StatusDot({
    availability,
    className = 'relative',
    decorative = false,
}: {
    availability: ChatAvailability | 'offline';
    className?: string;
    decorative?: boolean;
}) {
    const { t } = useTranslation();

    return (
        <span
            role={decorative ? undefined : 'img'}
            aria-hidden={decorative || undefined}
            aria-label={decorative ? undefined : t(`chat.status.${availability}`)}
            className={`inline-block size-2.5 shrink-0 rounded-full ring-2 ring-background ${DOT[availability]} ${className}`}
        />
    );
}

const ENDS = ['never', 'hour', 'four_hours', 'midnight'] as const;
type End = (typeof ENDS)[number];

function endOf(end: End, now: Date): string | null {
    switch (end) {
        case 'never':
            return null;
        case 'hour':
            return new Date(now.getTime() + 3_600_000).toISOString();
        case 'four_hours':
            return new Date(now.getTime() + 4 * 3_600_000).toISOString();
        case 'midnight': {
            const midnight = new Date(now);
            midnight.setHours(24, 0, 0, 0);
            return midnight.toISOString();
        }
    }
}

/** The reader's own status: a button that shows it, and a dialog that sets or clears it. */
export function StatusSetting({ status }: { status: ChatStatused | undefined }) {
    const { t } = useTranslation();
    const api = useApi();
    const reachable = useReachable();
    const { state, dispatch } = useChat();
    const [open, setOpen] = useState(false);
    const [availability, setAvailability] = useState<ChatAvailability>(status?.availability ?? 'available');
    const [note, setNote] = useState(status?.note ?? '');
    const [end, setEnd] = useState<End>('never');
    const [errors, setErrors] = useState<Record<string, string[]>>({});
    const [processing, setProcessing] = useState(false);

    async function save(input: Parameters<typeof api.status>[0]) {
        setProcessing(true);
        try {
            // The answer shows the status at once, without waiting for the broadcast, which may not come.
            const set = await api.status(input);
            dispatch({
                type: 'event',
                event: { name: 'StatusChanged', payload: { member: state.me, status: set } },
                now: Date.now(),
            });
            toast('success', input ? 'chat.toasts.status_set' : 'chat.toasts.status_cleared');
            setErrors({});
            setOpen(false);
        } catch (error) {
            const refusal = error instanceof ChatRefusal ? error : new ChatRefusal(0, {}, '');
            setErrors(refusal.errors);
            toast('error', 'chat.toasts.refused', { reason: errorText(t, refusal) });
        } finally {
            setProcessing(false);
        }
    }

    // Without the server, nobody sees the reader's status: the button says so and sets none.
    const shown = reachable ? (status?.availability ?? 'available') : 'offline';

    return (
        <>
            <Button
                type="button"
                variant="outline"
                disabled={!reachable}
                onClick={() => {
                    setAvailability(status?.availability ?? 'available');
                    setNote(status?.note ?? '');
                    setEnd('never');
                    setErrors({});
                    setOpen(true);
                }}
            >
                <StatusDot availability={shown} decorative />
                <span className="truncate">
                    {status?.note && reachable ? <bdi>{status.note}</bdi> : t(`chat.status.${shown}`)}
                </span>
            </Button>
            <Dialog open={open} onOpenChange={setOpen}>
                <DialogContent>
                    <form
                        className="flex flex-col gap-6"
                        onSubmit={(event) => {
                            event.preventDefault();
                            void save({
                                availability,
                                note: note.trim() === '' ? null : note,
                                until: endOf(end, new Date()),
                            });
                        }}
                    >
                        <DialogHeader>
                            <DialogTitle>{t('chat.status.title')}</DialogTitle>
                            <DialogDescription>{t('chat.status.description')}</DialogDescription>
                        </DialogHeader>
                        <FieldGroup>
                            <Field>
                                <FieldLabel htmlFor="chat-availability">{t('chat.status.availability')}</FieldLabel>
                                <Select
                                    value={availability}
                                    onValueChange={(value) => setAvailability(value as ChatAvailability)}
                                >
                                    <SelectTrigger id="chat-availability">
                                        <SelectValue />
                                    </SelectTrigger>
                                    <SelectContent>
                                        {AVAILABILITIES.map((option) => (
                                            <SelectItem key={option} value={option}>
                                                {t(`chat.status.${option}`)}
                                            </SelectItem>
                                        ))}
                                    </SelectContent>
                                </Select>
                            </Field>
                            <Field data-invalid={!!errors.note}>
                                <FieldLabel htmlFor="chat-status-note">{t('chat.status.note')}</FieldLabel>
                                <Input
                                    id="chat-status-note"
                                    value={note}
                                    aria-invalid={!!errors.note}
                                    onChange={(event) => setNote(event.target.value)}
                                />
                                {errors.note && <FieldError>{errorText(t, errors.note[0])}</FieldError>}
                            </Field>
                            <Field data-invalid={!!errors.until}>
                                <FieldLabel htmlFor="chat-status-end">{t('chat.status.ends')}</FieldLabel>
                                <Select value={end} onValueChange={(value) => setEnd(value as End)}>
                                    <SelectTrigger id="chat-status-end">
                                        <SelectValue />
                                    </SelectTrigger>
                                    <SelectContent>
                                        {ENDS.map((option) => (
                                            <SelectItem key={option} value={option}>
                                                {t(`chat.status.end.${option}`)}
                                            </SelectItem>
                                        ))}
                                    </SelectContent>
                                </Select>
                                {errors.until && <FieldError>{errorText(t, errors.until[0])}</FieldError>}
                            </Field>
                        </FieldGroup>
                        <DialogFooter>
                            {status && (
                                <Button
                                    type="button"
                                    variant="outline"
                                    disabled={processing}
                                    onClick={() => void save(null)}
                                >
                                    {t('chat.status.clear')}
                                </Button>
                            )}
                            <Button type="submit" disabled={processing}>
                                {t('chat.status.save')}
                            </Button>
                        </DialogFooter>
                    </form>
                </DialogContent>
            </Dialog>
        </>
    );
}
