import { router } from '@inertiajs/react';
import { screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vite-plus/test';

import { type ChatAbility, type ChatRole, type ChatRow } from '@/wayfinder/pages';

import { channel, direct, grace, message, opened, server, show, words } from '../chat';

const flash = vi.spyOn(router, 'flash');
const visit = vi.spyOn(router, 'visit');

/** The group 10 of Ada and Grace, in which Ada is `role`, archived for everyone at `archivedAt`. */
function group(role: ChatRole, archivedAt: string | null = null): ChatRow {
    const row = direct(10, grace, null);
    return {
        ...row,
        counterpart: null,
        conversation: { ...row.conversation, kind: 'group', title: 'Launch', archived_at: archivedAt },
        membership: { ...row.membership, role },
    };
}

function shown(locale: string, row: ChatRow, abilities: ChatAbility[] = []) {
    return show(locale, {
        me: { member: { kind: 'person', id: 1 }, abilities },
        conversations: [row],
        opened: opened(row, [message(5, grace, 'Plan?')]),
    });
}

describe.each(['de', 'en'])('managing a conversation for everyone (%s)', (locale) => {
    const t = words(locale);
    const manage = () => screen.queryByRole('button', { name: t('chat.manage.label') });

    it('lets an owner archive a group: it leaves the list, and nobody writes in it any more', async () => {
        const requests = server(({ url, method }) =>
            url === '/chat/conversations/10/archive' && method === 'put'
                ? { body: { ...group('owner').conversation, archived_at: '2026-12-21T10:00:00Z' } }
                : undefined,
        );
        shown(locale, group('owner'));
        expect(screen.getByRole('textbox', { name: t('chat.composer.label') })).toBeTruthy();

        await userEvent.click(manage()!);
        await userEvent.click(await screen.findByRole('menuitem', { name: t('chat.manage.archive') }));

        expect(requests).toHaveBeenCalledWith(
            expect.objectContaining({ method: 'put', url: '/chat/conversations/10/archive' }),
        );
        expect(await screen.findByText(t('chat.manage.archived'))).toBeTruthy();
        expect(screen.queryByRole('textbox', { name: t('chat.composer.label') })).toBeNull();
        expect(flash).toHaveBeenCalledWith('toast', { type: 'success', message: 'chat.toasts.archived', replace: {} });
        expect(screen.getByText(t('chat.list.empty'))).toBeTruthy();
    });

    it('brings an archived group back for everyone', async () => {
        const requests = server(({ url, method }) =>
            url === '/chat/conversations/10/archive' && method === 'delete'
                ? { body: { ...group('owner').conversation, archived_at: null } }
                : undefined,
        );
        shown(locale, group('owner', '2026-12-21T10:00:00Z'));
        expect(screen.getByText(t('chat.manage.archived'))).toBeTruthy();

        await userEvent.click(manage()!);
        await userEvent.click(await screen.findByRole('menuitem', { name: t('chat.manage.unarchive') }));

        expect(requests).toHaveBeenCalledWith(
            expect.objectContaining({ method: 'delete', url: '/chat/conversations/10/archive' }),
        );
        expect(await screen.findByRole('textbox', { name: t('chat.composer.label') })).toBeTruthy();
        expect(flash).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'chat.toasts.unarchived',
            replace: {},
        });
    });

    it('offers nothing to a member who neither owns nor moderates, nor in a direct conversation', () => {
        server();
        shown(locale, group('member'));
        expect(manage()).toBeNull();

        const row = direct(11, grace, null);
        show(locale, {
            me: { member: { kind: 'person', id: 1 }, abilities: ['moderate'] },
            conversations: [row],
            opened: opened(row, []),
        });
        expect(manage()).toBeNull();
    });

    it('lets a moderator delete a group for everyone after asking, with a toast', async () => {
        const requests = server();
        shown(locale, group('member'), ['moderate']);

        await userEvent.click(manage()!);
        await userEvent.click(await screen.findByRole('menuitem', { name: t('chat.manage.delete') }));
        const dialog = await screen.findByRole('dialog', { name: t('chat.manage.delete_title') });
        await userEvent.click(within(dialog).getByRole('button', { name: t('chat.manage.delete') }));

        expect(requests).toHaveBeenCalledWith(
            expect.objectContaining({ method: 'delete', url: '/chat/conversations/10' }),
        );
        expect(flash).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'chat.toasts.conversation_deleted',
            replace: {},
        });
        expect(visit).toHaveBeenCalledWith('/chat');
    });

    it('says in a toast why archiving was refused', async () => {
        server(() => ({ status: 403, body: { message: 'Only an owner of the conversation can archive it.' } }));
        shown(locale, group('owner'));

        await userEvent.click(manage()!);
        await userEvent.click(await screen.findByRole('menuitem', { name: t('chat.manage.archive') }));

        expect(flash).toHaveBeenCalledWith('toast', {
            type: 'error',
            message: 'chat.toasts.refused',
            replace: { reason: t('chat.errors.only_owners_archive') },
        });
        expect(screen.getByRole('textbox', { name: t('chat.composer.label') })).toBeTruthy();
    });

    it('hears a group archived, brought back and deleted elsewhere', () => {
        server();
        shown(locale, group('member'));

        channel().emit('ConversationArchived', { conversation_id: 10, kind: 'group', by: grace });
        expect(screen.getByText(t('chat.manage.archived'))).toBeTruthy();

        channel().emit('ConversationUnarchived', { conversation_id: 10, kind: 'group', by: grace });
        expect(screen.queryByText(t('chat.manage.archived'))).toBeNull();

        channel().emit('ConversationDeleted', { conversation_id: 10, kind: 'group', by: grace, messages: 1, files: 0 });
        expect(visit).toHaveBeenCalledWith('/chat');
    });

    it('shows the messages of a deleted account as its tombstones', () => {
        server();
        shown(locale, group('member'));

        channel().emit('MessagesForgotten', { conversation_id: 10, message_ids: [5] });

        const item = screen.getByRole('listitem', {
            name: t('chat.message.from', { name: t('chat.message.deleted_account') }),
        });
        expect(within(item).getByText(t('chat.message.deleted'))).toBeTruthy();
        expect(screen.queryByText('Plan?')).toBeNull();
    });

    it('names a member mentioned whose account is gone since as a deleted account', () => {
        server();
        const row = group('member');
        const gone = { kind: 'person' as const, id: 3 };
        const mentioning = {
            ...message(6, grace, 'Ask Alan'),
            document: {
                blocks: [
                    {
                        type: 'paragraph' as const,
                        content: [
                            { type: 'text' as const, text: 'Ask ' },
                            { type: 'mention' as const, member: gone },
                        ],
                    },
                ],
            },
            forgotten: [gone],
        };
        show(locale, {
            me: { member: { kind: 'person', id: 1 }, abilities: [] },
            conversations: [row],
            opened: opened(row, [mentioning]),
        });

        const item = screen.getByRole('listitem', { name: t('chat.message.from', { name: 'Grace Hopper' }) });
        expect(within(item).getByText(t('chat.message.deleted_account'))).toBeTruthy();
    });

    it('offers the export of one’s own data to who may, with a toast', async () => {
        server();
        show(locale, { me: { member: { kind: 'person', id: 1 }, abilities: ['export'] } });

        const link = screen.getByRole('link', { name: t('chat.export') });
        expect(link.getAttribute('href')).toBe('/chat/export');
        link.addEventListener('click', (event) => event.preventDefault());
        await userEvent.click(link);
        expect(flash).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'chat.toasts.export_started',
            replace: {},
        });

        show(locale, { me: { member: { kind: 'person', id: 1 }, abilities: [] } });
        expect(screen.getAllByRole('link', { name: t('chat.export') })).toHaveLength(1);
    });
});
