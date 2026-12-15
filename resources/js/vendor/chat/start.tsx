import { router } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Field, FieldError, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { type ChatProfiled } from '@/wayfinder/pages';

import { ChatRefusal, memberKey, toast, useApi } from './api';
import { errorText, useRefusalToast, useTranslation } from './i18n';
import { AgentBadge, MemberAvatar } from './people';
import { useChat } from './state';

const SEARCH_PAUSE_MS = 250;

/**
 * Starts a conversation: with one person a direct one, which opens the one there is; with several, for whom may
 * create groups, a group.
 */
export function StartConversation() {
    const { t } = useTranslation();
    const refused = useRefusalToast();
    const api = useApi();
    const { abilities } = useChat();
    const [open, setOpen] = useState(false);
    const [q, setQ] = useState('');
    const [found, setFound] = useState<ChatProfiled[]>([]);
    const [chosen, setChosen] = useState<ChatProfiled[]>([]);
    const [title, setTitle] = useState('');
    const [errors, setErrors] = useState<Record<string, string[]>>({});
    const [processing, setProcessing] = useState(false);
    const mayGroup = abilities.includes('create_groups');

    useEffect(() => {
        if (q.trim() === '') {
            setFound([]);
            return;
        }
        let current = true;
        const pause = window.setTimeout(() => {
            api.people(q)
                .then((people) => current && setFound(people))
                .catch((error: unknown) => {
                    if (current) {
                        setFound([]);
                        refused(error);
                    }
                });
        }, SEARCH_PAUSE_MS);
        return () => {
            current = false;
            window.clearTimeout(pause);
        };
    }, [q]);

    function choose(person: ChatProfiled, on: boolean) {
        const others = chosen.filter((known) => memberKey(known.member) !== memberKey(person.member));
        setChosen(on ? [...(mayGroup ? others : []), person] : others);
    }

    async function start() {
        setProcessing(true);
        try {
            const conversation =
                chosen.length === 1
                    ? await api.direct(chosen[0].member)
                    : await api.group(
                          title.trim() === '' ? null : title,
                          chosen.map((person) => person.member),
                      );
            toast('success', 'chat.toasts.created');
            setOpen(false);
            router.visit(api.conversationUrl(conversation.id));
        } catch (error) {
            const refusal = error instanceof ChatRefusal ? error : new ChatRefusal(0, {}, '');
            setErrors(refusal.errors);
            toast('error', 'chat.toasts.refused', { reason: errorText(t, refusal) });
        } finally {
            setProcessing(false);
        }
    }

    return (
        <>
            <Button type="button" onClick={() => setOpen(true)}>
                {t('chat.start.open')}
            </Button>
            <Dialog open={open} onOpenChange={setOpen}>
                <DialogContent>
                    <form
                        className="flex flex-col gap-4"
                        onSubmit={(event) => {
                            event.preventDefault();
                            if (chosen.length > 0) {
                                void start();
                            }
                        }}
                    >
                        <DialogHeader>
                            <DialogTitle>{t('chat.start.title')}</DialogTitle>
                            <DialogDescription>
                                {mayGroup ? t('chat.start.description_group') : t('chat.start.description')}
                            </DialogDescription>
                        </DialogHeader>
                        <Field>
                            <FieldLabel htmlFor="chat-start-search">{t('chat.start.search')}</FieldLabel>
                            <Input
                                id="chat-start-search"
                                type="search"
                                value={q}
                                onChange={(event) => setQ(event.target.value)}
                            />
                        </Field>
                        <ul className="grid max-h-64 gap-1 overflow-y-auto" aria-label={t('chat.start.found')}>
                            {[
                                ...chosen,
                                ...found.filter(
                                    (person) =>
                                        !chosen.some((known) => memberKey(known.member) === memberKey(person.member)),
                                ),
                            ].map((person) => {
                                const key = memberKey(person.member);
                                const checked = chosen.some((known) => memberKey(known.member) === key);
                                return (
                                    <li key={key}>
                                        <label className="flex items-center gap-3 rounded-md p-2 hover:bg-accent">
                                            <Checkbox
                                                checked={checked}
                                                onCheckedChange={(on) => choose(person, on === true)}
                                            />
                                            <MemberAvatar profile={person} name={person.name} />
                                            <bdi className="truncate">{person.name}</bdi>
                                            <AgentBadge member={person.member} />
                                        </label>
                                    </li>
                                );
                            })}
                        </ul>
                        {errors.member && <FieldError>{errorText(t, errors.member[0])}</FieldError>}
                        {errors.members && <FieldError>{errorText(t, errors.members[0])}</FieldError>}
                        {chosen.length > 1 && (
                            <Field data-invalid={!!errors.title}>
                                <FieldLabel htmlFor="chat-start-title">{t('chat.start.group_title')}</FieldLabel>
                                <Input
                                    id="chat-start-title"
                                    value={title}
                                    maxLength={120}
                                    onChange={(event) => setTitle(event.target.value)}
                                />
                                {errors.title && <FieldError>{errorText(t, errors.title[0])}</FieldError>}
                            </Field>
                        )}
                        <DialogFooter>
                            <Button type="button" variant="outline" onClick={() => setOpen(false)}>
                                {t('chat.cancel')}
                            </Button>
                            <Button type="submit" disabled={processing || chosen.length === 0}>
                                {chosen.length > 1 ? t('chat.start.group') : t('chat.start.direct')}
                            </Button>
                        </DialogFooter>
                    </form>
                </DialogContent>
            </Dialog>
        </>
    );
}
