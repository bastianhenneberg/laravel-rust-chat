import { type ChatMember, type ChatOpened, type ChatProfiled, type ChatRow } from '@/wayfinder/pages';

// What the chat keeps in the browser, to be read without a connection: the newest conversations of the list, the
// newest messages of those opened last, and what was written while the server couldn't be reached. It belongs to one
// member: before it is read or written for another, or for nobody, all of it goes. Files and sound stay on the server.

const DATABASE = 'laravel-rust-chat';

/** How many conversations of the list are kept. */
export const KEPT_ROWS = 30;
/** How many of the conversations opened last are kept, with their newest messages. */
export const KEPT_CONVERSATIONS = 10;
/** How many of a conversation's newest messages are kept. */
export const KEPT_MESSAGES = 50;
/** After how long without the chat's page what was kept goes, written messages that weren't sent among it. */
export const KEPT_FOR_MS = 14 * 86_400_000;

/** A message written while the server couldn't be reached, sent once it can, under its key. */
export interface Queued {
    /** Who wrote it, as the owner of what is kept is named: it is sent for them alone. */
    member: string;
    client_ref: string;
    conversation: number;
    thread_root: number | null;
    body: string;
    written_at: string;
    /**
     * Its place in the order it was written, in this browser: two written in the same millisecond keep it too. None in
     * what an earlier version kept, which goes first.
     */
    sequence?: number;
    /** Why the server refused it, in the reader's words; it waits to be discarded then. */
    refusal: string | null;
    /** Refused as its thread's first message is gone: it waits to be discarded, or sent into the conversation. */
    thread_gone?: true;
}

/** A conversation as it is kept. */
export type KeptOpened = ChatOpened & {
    /** The message up to which none is missing, if the page knew. */
    completeUpTo?: number;
    /** The unbroken stretch of hearing the reader's channel in which each message after `completeUpTo` was kept. */
    heardSince?: string;
};

interface KeptConversation {
    id: number;
    opened: KeptOpened;
    kept_at: number;
}

interface Owner {
    member: string;
    seen_at: number;
}

let connection: Promise<IDBDatabase> | null = null;
const outboxChanged = new Set<() => void>();
const otherTabs = typeof BroadcastChannel === 'undefined' ? null : new BroadcastChannel(DATABASE);
otherTabs?.addEventListener('message', () => outboxChanged.forEach((listener) => listener()));

function done<T>(request: IDBRequest<T>): Promise<T> {
    return new Promise((resolve, reject) => {
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
    });
}

function committed(transaction: IDBTransaction): Promise<void> {
    return new Promise((resolve, reject) => {
        transaction.oncomplete = () => resolve();
        transaction.onerror = () => reject(transaction.error);
        transaction.onabort = () => reject(transaction.error);
    });
}

function database(): Promise<IDBDatabase> {
    connection ??= new Promise((resolve, reject) => {
        const opening = indexedDB.open(DATABASE, 1);
        opening.onupgradeneeded = () => {
            const created = opening.result;
            created.createObjectStore('about');
            created.createObjectStore('conversations', { keyPath: 'id' });
            created.createObjectStore('outbox', { keyPath: 'client_ref' });
        };
        opening.onsuccess = () => {
            const opened = opening.result;
            // Another tab deletes it, on signing out: this one lets go, so that it can.
            opened.onversionchange = () => {
                opened.close();
                connection = null;
            };
            resolve(opened);
        };
        opening.onerror = () => {
            connection = null;
            reject(opening.error);
        };
    });
    return connection;
}

async function exists(): Promise<boolean> {
    if (typeof indexedDB === 'undefined') {
        return false;
    }
    return (await indexedDB.databases()).some((known) => known.name === DATABASE);
}

/** How what is kept names a member: its owner, and who wrote what waits. */
export function ownerKey(member: ChatMember): string {
    return `${member.kind === 'person' ? 'p' : 'a'}:${member.id}`;
}

/**
 * Writes into `stores` only while what is kept is `me`'s, checked in the same transaction: a tab left open after its
 * member signed out, or after someone else took the browser over, keeps nothing more. Returns whether it wrote.
 */
async function writeAs(
    me: ChatMember,
    stores: string[],
    write: (transaction: IDBTransaction) => void | Promise<void>,
): Promise<boolean> {
    const transaction = (await database()).transaction(['about', ...stores], 'readwrite');
    const owner = (await done(transaction.objectStore('about').get('owner'))) as Owner | undefined;
    if (owner?.member !== ownerKey(me)) {
        return false;
    }
    await write(transaction);
    await committed(transaction);
    return true;
}

async function emptied(stores: IDBDatabase) {
    const transaction = stores.transaction(['about', 'conversations', 'outbox'], 'readwrite');
    ['about', 'conversations', 'outbox'].forEach((name) => transaction.objectStore(name).clear());
    await committed(transaction);
}

/** Whether what `owner` kept may stay for `member` at `now`: kept for them, and not too long ago. */
function keptFor(owner: Owner | undefined, member: ChatMember, now: number): owner is Owner {
    return owner?.member === ownerKey(member) && now - owner.seen_at <= KEPT_FOR_MS;
}

/**
 * Makes what is kept `me`'s: what another member, nobody known, or `me` too long ago, kept goes first. A tab still
 * open after its member signed out may have kept something again, without an owner. The chat's page calls it before
 * it reads, keeps or sends anything.
 */
export async function keepFor(me: ChatMember, now = Date.now()): Promise<void> {
    const stores = await database();
    const owner = (await done(stores.transaction('about').objectStore('about').get('owner'))) as Owner | undefined;
    if (!keptFor(owner, me, now)) {
        await emptied(stores);
        notifyOutbox();
    }
    const transaction = stores.transaction('about', 'readwrite');
    transaction.objectStore('about').put({ member: ownerKey(me), seen_at: now } satisfies Owner, 'owner');
    await committed(transaction);
}

/**
 * Lets the chat keep what it kept only for `member`, the one signed in now, and not longer than it keeps anything: for
 * anyone else, or nobody, the browser forgets all of it. The application calls it with every page, the sign-in page
 * among them. Returns whether it forgot.
 */
export async function keepChatOnlyFor(member: ChatMember | null, now = Date.now()): Promise<boolean> {
    if (!(await exists())) {
        return false;
    }
    const owner = (await done((await database()).transaction('about').objectStore('about').get('owner'))) as
        | Owner
        | undefined;
    if (member && keptFor(owner, member, now)) {
        return false;
    }
    await forgetChatInThisBrowser();
    return true;
}

/** Forgets all the chat kept in this browser, what wasn't sent among it: for signing out. */
export async function forgetChatInThisBrowser(): Promise<void> {
    if (typeof indexedDB === 'undefined') {
        return;
    }
    (await connection?.catch(() => null))?.close();
    connection = null;
    await done(indexedDB.deleteDatabase(DATABASE));
    notifyOutbox();
}

export async function keptList(): Promise<{ rows: ChatRow[]; people: ChatProfiled[] } | null> {
    const stores = await database();
    return ((await done(stores.transaction('about').objectStore('about').get('list'))) ?? null) as {
        rows: ChatRow[];
        people: ChatProfiled[];
    } | null;
}

/** Keeps the list's newest conversations for `me`, and who is named in them. */
export async function keepList(me: ChatMember, rows: ChatRow[], people: ChatProfiled[]): Promise<void> {
    const kept = rows.slice(0, KEPT_ROWS);
    const named = new Set(
        kept.flatMap((row) =>
            [row.counterpart, row.last_message?.author].flatMap((member) => (member ? [ownerKey(member)] : [])),
        ),
    );
    await writeAs(me, [], (transaction) => {
        transaction
            .objectStore('about')
            .put({ rows: kept, people: people.filter((person) => named.has(ownerKey(person.member))) }, 'list');
    });
}

export async function keptConversation(id: number): Promise<KeptOpened | null> {
    const stores = await database();
    const kept = (await done(stores.transaction('conversations').objectStore('conversations').get(id))) as
        | KeptConversation
        | undefined;
    return kept?.opened ?? null;
}

export async function keptConversations(): Promise<KeptOpened[]> {
    const stores = await database();
    const kept = (await done(
        stores.transaction('conversations').objectStore('conversations').getAll(),
    )) as KeptConversation[];
    return kept.map((conversation) => conversation.opened);
}

/** The conversation with only as many of its newest messages as are kept. */
function trimmed(opened: KeptOpened): KeptOpened {
    const messages = opened.messages.messages.slice(-KEPT_MESSAGES);
    return {
        ...opened,
        messages: { messages, has_more: opened.messages.has_more || messages.length < opened.messages.messages.length },
    };
}

/**
 * Keeps the conversation for `me` with its newest messages, as opened last: of the others, only the ones opened last
 * stay.
 */
export async function keepConversation(me: ChatMember, opened: KeptOpened, now = Date.now()): Promise<void> {
    await writeAs(me, ['conversations'], async (transaction) => {
        const store = transaction.objectStore('conversations');
        const all = (await done(store.getAll())) as KeptConversation[];
        store.put({ id: opened.conversation.id, opened: trimmed(opened), kept_at: now } satisfies KeptConversation);
        all.filter((known) => known.id !== opened.conversation.id)
            .sort((one, other) => other.kept_at - one.kept_at)
            .slice(KEPT_CONVERSATIONS - 1)
            .forEach((old) => store.delete(old.id));
    });
}

/**
 * Changes what is kept of conversation `id` for `me`, in its place among those opened last; one that isn't kept stays
 * so. It is read and written in one transaction, so that of two changes at the same time neither is lost.
 */
export async function changeConversation(
    me: ChatMember,
    id: number,
    change: (kept: KeptOpened) => KeptOpened,
): Promise<void> {
    await writeAs(me, ['conversations'], async (transaction) => {
        const store = transaction.objectStore('conversations');
        const kept = (await done(store.get(id))) as KeptConversation | undefined;
        if (kept) {
            store.put({ ...kept, opened: trimmed(change(kept.opened)) } satisfies KeptConversation);
        }
    });
}

export async function forgetConversation(id: number): Promise<void> {
    const transaction = (await database()).transaction('conversations', 'readwrite');
    transaction.objectStore('conversations').delete(id);
    await committed(transaction);
}

function notifyOutbox() {
    outboxChanged.forEach((listener) => listener());
    otherTabs?.postMessage('outbox');
}

/** Calls `listener` each time what waits to be sent changes, in this tab or another; returns what stops it. */
export function onOutboxChange(listener: () => void): () => void {
    outboxChanged.add(listener);
    return () => outboxChanged.delete(listener);
}

/** What waits to be sent, the oldest first. */
export async function queued(): Promise<Queued[]> {
    const stores = await database();
    const all = (await done(stores.transaction('outbox').objectStore('outbox').getAll())) as Queued[];
    return all.sort(
        (one, other) => (one.sequence ?? 0) - (other.sequence ?? 0) || one.written_at.localeCompare(other.written_at),
    );
}

/** How many messages wait to be sent, without opening what was never kept. */
export async function unsentCount(): Promise<number> {
    if (!(await exists())) {
        return 0;
    }
    return done((await database()).transaction('outbox').objectStore('outbox').count());
}

/** Lets `message`, written by `me`, wait to be sent; returns whether it waits, which it doesn't in another's browser. */
export async function queue(me: ChatMember, message: Omit<Queued, 'member' | 'sequence'>): Promise<boolean> {
    const waits = await writeAs(me, ['outbox'], async (transaction) => {
        const outbox = transaction.objectStore('outbox');
        const before = (await done(outbox.getAll())) as Queued[];
        const sequence = Math.max(0, ...before.map((waiting) => waiting.sequence ?? 0)) + 1;
        outbox.put({ ...message, member: ownerKey(me), sequence } satisfies Queued);
    });
    notifyOutbox();
    return waits;
}

export async function unqueue(clientRef: string): Promise<void> {
    const transaction = (await database()).transaction('outbox', 'readwrite');
    transaction.objectStore('outbox').delete(clientRef);
    await committed(transaction);
    notifyOutbox();
}

/**
 * Lets `message` wait with why the server refused it, for `me`, who wrote it; `threadGone` when it was refused as its
 * thread's first message is gone.
 */
export async function refuse(me: ChatMember, message: Queued, refusal: string, threadGone = false): Promise<void> {
    await writeAs(me, ['outbox'], (transaction) => {
        transaction
            .objectStore('outbox')
            .put({ ...message, refusal, ...(threadGone ? { thread_gone: true } : {}) } satisfies Queued);
    });
    notifyOutbox();
}

/** Lets `message`, refused as its thread is gone, wait to be sent into the conversation instead, for `me`. */
export async function intoConversation(me: ChatMember, message: Queued): Promise<void> {
    const { thread_gone: _gone, ...rest } = message;
    await writeAs(me, ['outbox'], (transaction) => {
        transaction.objectStore('outbox').put({ ...rest, thread_root: null, refusal: null } satisfies Queued);
    });
    notifyOutbox();
}
