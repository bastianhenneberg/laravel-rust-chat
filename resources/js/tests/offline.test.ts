import { describe, expect, it } from 'vite-plus/test';

import {
    KEPT_CONVERSATIONS,
    KEPT_FOR_MS,
    KEPT_MESSAGES,
    KEPT_ROWS,
    type KeptOpened,
    type Queued,
    changeConversation,
    forgetChatInThisBrowser,
    keepChatOnlyFor,
    keepConversation,
    keepFor,
    keepList,
    keptConversation,
    keptConversations,
    keptList,
    onOutboxChange,
    ownerKey,
    queue,
    queued,
    refuse,
    unqueue,
    unsentCount,
} from '../vendor/chat/offline';
import { ada, alan, direct, grace, message, opened, people } from './chat';

function waiting(ref: string, writtenAt: string): Omit<Queued, 'member' | 'sequence'> {
    return {
        client_ref: ref,
        conversation: 10,
        thread_root: null,
        body: `Text of ${ref}`,
        written_at: writtenAt,
        refusal: null,
    };
}

async function keptSomething() {
    await keepFor(ada);
    await keepList(ada, [direct(10, grace, message(1, grace, 'Hello'))], people);
    await keepConversation(ada, opened(direct(10, grace, null), [message(1, grace, 'Hello')]));
    await queue(ada, waiting('web:1', '2026-12-15T10:00:00Z'));
}

describe('what the chat keeps in the browser', () => {
    it('keeps the newest rows of the list, and only the people they name', async () => {
        await keepFor(ada);
        const rows = Array.from({ length: KEPT_ROWS + 5 }, (_, index) => direct(100 + index, grace, null));
        rows[0] = direct(100, alan, message(1, alan, 'Hi'));

        await keepList(ada, rows, people);

        const kept = await keptList();
        expect(kept?.rows).toHaveLength(KEPT_ROWS);
        expect(kept?.rows[0].conversation.id).toBe(100);
        expect(kept?.people.map((person) => person.member)).toEqual([grace, alan]);
    });

    it('keeps the newest messages of the conversations opened last', async () => {
        await keepFor(ada);
        const many = Array.from({ length: KEPT_MESSAGES + 10 }, (_, index) => message(index + 1, grace, `${index}`));

        for (let id = 1; id <= KEPT_CONVERSATIONS + 2; id += 1) {
            await keepConversation(ada, opened(direct(id, grace, null), many), id);
        }

        const kept = await keptConversations();
        expect(kept.map((conversation) => conversation.conversation.id).sort((a, b) => a - b)).toEqual(
            Array.from({ length: KEPT_CONVERSATIONS }, (_, index) => index + 3),
        );
        const newest = await keptConversation(KEPT_CONVERSATIONS + 2);
        expect(newest?.messages.messages).toHaveLength(KEPT_MESSAGES);
        expect(newest?.messages.messages[0].id).toBe(11);
        expect(newest?.messages.has_more).toBe(true);
        expect(await keptConversation(1)).toBeNull();
    });

    it('changes a conversation in its place, and doesn’t keep one it didn’t keep for a change', async () => {
        await keepFor(ada);
        await keepConversation(ada, opened(direct(1, grace, null), []), 1);
        await keepConversation(ada, opened(direct(2, grace, null), []), 2);

        const withLater = (kept: KeptOpened) => ({
            ...kept,
            messages: { messages: [...kept.messages.messages, message(5, grace, 'Later')], has_more: false },
        });
        await changeConversation(ada, 1, withLater);
        await changeConversation(ada, 3, withLater);

        expect((await keptConversation(1))?.messages.messages.map((kept) => kept.id)).toEqual([5]);
        expect(await keptConversation(3)).toBeNull();
        for (let id = 3; id <= KEPT_CONVERSATIONS + 1; id += 1) {
            await keepConversation(ada, opened(direct(id, grace, null), []), id);
        }
        expect(await keptConversation(1), 'opened the longest ago').toBeNull();
        expect(await keptConversation(2)).not.toBeNull();
    });

    it('loses none of two changes at the same time', async () => {
        await keepFor(ada);
        await keepConversation(ada, opened(direct(1, grace, null), []));
        const adding = (id: number) => (kept: KeptOpened) => ({
            ...kept,
            messages: { messages: [...kept.messages.messages, message(id, grace, `${id}`)], has_more: false },
        });

        await Promise.all([changeConversation(ada, 1, adding(5)), changeConversation(ada, 1, adding(6))]);

        expect((await keptConversation(1))?.messages.messages.map(({ id }) => id)).toEqual([5, 6]);
    });

    it('forgets all of it for another member, and after two weeks without the chat', async () => {
        await keptSomething();

        await keepFor(grace);
        expect(await keptList()).toBeNull();
        expect(await queued()).toEqual([]);

        await keptSomething();
        await keepFor(ada, Date.now() + KEPT_FOR_MS - 1000);
        expect(await keptList()).not.toBeNull();
        await keepFor(ada, Date.now() + 2 * KEPT_FOR_MS);
        expect(await keptList()).toBeNull();
        expect(await keptConversation(10)).toBeNull();
    });

    it('keeps nothing more for a tab left open after its member signed out in another', async () => {
        const forGrace = opened(direct(10, ada, null), [message(1, ada, 'For Grace only')]);
        await keepFor(grace);
        await forgetChatInThisBrowser();

        await keepConversation(grace, forGrace);
        await keepList(grace, [direct(10, ada, null)], people);
        expect(await queue(grace, waiting('web:1', '2026-12-15T10:00:00Z'))).toBe(false);

        expect(await keptConversations()).toEqual([]);
        expect(await keptList()).toBeNull();
        expect(await queued()).toEqual([]);

        // ...nor for one whose member was replaced by another meanwhile.
        await keepFor(ada);
        await keepConversation(grace, forGrace);
        expect(await keptConversations()).toEqual([]);
    });

    it('forgets what was kept without an owner before keeping it for anyone', async () => {
        await keptConversations();
        const stores = await new Promise<IDBDatabase>((resolve) => {
            const opening = indexedDB.open('laravel-rust-chat');
            opening.onsuccess = () => resolve(opening.result);
        });
        await new Promise((resolve) => {
            const transaction = stores.transaction('conversations', 'readwrite');
            transaction.objectStore('conversations').put({ id: 10, opened: {}, kept_at: Date.now() });
            transaction.oncomplete = resolve;
        });
        stores.close();

        await keepFor(ada);

        expect(await keptConversations()).toEqual([]);
    });

    it('lets the application keep it for the one signed in, and forget it for anyone else or nobody', async () => {
        expect(await keepChatOnlyFor(null)).toBe(false);
        expect(await unsentCount()).toBe(0);
        expect((await indexedDB.databases()).map((database) => database.name)).toEqual([]);

        await keptSomething();
        expect(await keepChatOnlyFor(ada)).toBe(false);
        expect(await unsentCount()).toBe(1);
        expect(await keepChatOnlyFor(grace)).toBe(true);
        expect((await indexedDB.databases()).map((database) => database.name)).toEqual([]);

        await keptSomething();
        expect(await keepChatOnlyFor(null)).toBe(true);
        expect(await unsentCount()).toBe(0);

        // ...and after two weeks without the chat, even for the one it was kept for.
        await keptSomething();
        expect(await keepChatOnlyFor(ada, Date.now() + KEPT_FOR_MS - 1000)).toBe(false);
        expect(await keepChatOnlyFor(ada, Date.now() + 2 * KEPT_FOR_MS)).toBe(true);
        expect(await unsentCount()).toBe(0);
    });

    it('forgets everything on signing out', async () => {
        await keptSomething();

        await forgetChatInThisBrowser();

        expect((await indexedDB.databases()).map((database) => database.name)).toEqual([]);
    });
});

describe('what waits to be sent', () => {
    it('comes out in the order it was written, waits with why it was refused, and goes when taken back', async () => {
        await keepFor(ada);
        let changes = 0;
        const stop = onOutboxChange(() => (changes += 1));

        await queue(ada, waiting('web:2', '2026-12-15T10:05:00Z'));
        await queue(ada, waiting('web:1', '2026-12-15T10:05:01Z'));
        const [second] = await queued();
        await refuse(ada, second, 'Archived');
        await unqueue('web:1');
        stop();
        await queue(ada, waiting('web:3', '2026-12-15T10:10:00Z'));

        expect(await queued()).toEqual([
            { ...waiting('web:2', '2026-12-15T10:05:00Z'), member: ownerKey(ada), sequence: 1, refusal: 'Archived' },
            { ...waiting('web:3', '2026-12-15T10:10:00Z'), member: ownerKey(ada), sequence: 2 },
        ]);
        expect(changes).toBe(4);
    });

    it('keeps the order of two written in the same millisecond, after what an earlier version kept', async () => {
        await keepFor(ada);
        await queue(ada, waiting('web:z', '2026-12-15T10:00:00.000Z'));
        await queue(ada, waiting('web:a', '2026-12-15T10:00:00.000Z'));
        const stores = await new Promise<IDBDatabase>((resolve) => {
            const opening = indexedDB.open('laravel-rust-chat');
            opening.onsuccess = () => resolve(opening.result);
        });
        await new Promise((resolve) => {
            const transaction = stores.transaction('outbox', 'readwrite');
            transaction
                .objectStore('outbox')
                .put({ ...waiting('web:old', '2026-12-15T11:00:00Z'), member: ownerKey(ada) });
            transaction.oncomplete = resolve;
        });
        stores.close();

        expect((await queued()).map(({ client_ref }) => client_ref)).toEqual(['web:old', 'web:z', 'web:a']);
    });
});
