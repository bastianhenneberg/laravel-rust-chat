import { router } from '@inertiajs/react';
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
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { type ChatOpened } from '@/wayfinder/pages';

import { toast, useApi } from './api';
import { useRefusalToast, useTranslation } from './i18n';
import { useChat } from './state';

/**
 * Archiving a group or a channel for everyone, as its owner or a moderator, and deleting it for everyone, as a
 * moderator. A direct conversation stays: each member archives it only for themselves.
 */
export function ManageConversation({ opened }: { opened: ChatOpened }) {
    const { t } = useTranslation();
    const api = useApi();
    const refused = useRefusalToast();
    const { state, dispatch, abilities } = useChat();
    const [deleting, setDeleting] = useState(false);
    const [busy, setBusy] = useState(false);
    const id = opened.conversation.id;
    const moderates = abilities.includes('moderate');
    const mayArchive = opened.membership.role === 'owner' || moderates;
    const isArchived = (state.open?.archivedAt ?? null) !== null;

    if (opened.conversation.kind === 'direct' || !mayArchive) {
        return null;
    }

    async function archive(on: boolean) {
        setBusy(true);
        try {
            const conversation = await api.archive(id, on);
            dispatch({ type: 'archived', conversation: id, at: conversation.archived_at });
            if (!on) {
                router.reload({ only: ['conversations'] });
            }
            toast('success', on ? 'chat.toasts.archived' : 'chat.toasts.unarchived');
        } catch (error) {
            refused(error);
        } finally {
            setBusy(false);
        }
    }

    async function destroy() {
        setBusy(true);
        try {
            await api.destroy(id);
            setDeleting(false);
            dispatch({ type: 'gone', conversation: id });
            toast('success', 'chat.toasts.conversation_deleted');
            router.visit(api.base);
        } catch (error) {
            refused(error);
        } finally {
            setBusy(false);
        }
    }

    return (
        <>
            <DropdownMenu>
                <DropdownMenuTrigger asChild>
                    <Button type="button" variant="outline" size="sm" aria-label={t('chat.manage.label')}>
                        …
                    </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end">
                    <DropdownMenuItem disabled={busy} onSelect={() => void archive(!isArchived)}>
                        {isArchived ? t('chat.manage.unarchive') : t('chat.manage.archive')}
                    </DropdownMenuItem>
                    {moderates && (
                        <DropdownMenuItem variant="destructive" onSelect={() => setDeleting(true)}>
                            {t('chat.manage.delete')}
                        </DropdownMenuItem>
                    )}
                </DropdownMenuContent>
            </DropdownMenu>
            <Dialog open={deleting} onOpenChange={setDeleting}>
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>{t('chat.manage.delete_title')}</DialogTitle>
                        <DialogDescription>{t('chat.manage.delete_description')}</DialogDescription>
                    </DialogHeader>
                    <DialogFooter>
                        <Button type="button" variant="outline" onClick={() => setDeleting(false)}>
                            {t('chat.cancel')}
                        </Button>
                        <Button type="button" variant="destructive" disabled={busy} onClick={() => void destroy()}>
                            {t('chat.manage.delete')}
                        </Button>
                    </DialogFooter>
                </DialogContent>
            </Dialog>
        </>
    );
}
