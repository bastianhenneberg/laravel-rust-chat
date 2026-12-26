import { usePage } from '@inertiajs/react';
import { describe, expect, it, vi } from 'vite-plus/test';

import { ChatRefusal } from '../vendor/chat/api';
import { errorText, type MessageKey, messages, useTranslation } from '../vendor/chat/i18n';
import { toasts } from '../vendor/chat/toasts';
import serverGerman from '../../../lang/de.json';
import source from '../../../src/messages.rs?raw';

function translate(locale: string | undefined, translations?: object) {
    vi.mocked(usePage).mockReturnValue({ props: { locale, translations } } as unknown as ReturnType<typeof usePage>);
    return useTranslation().t;
}

/** The server's messages, by name, as `src/messages.rs` lists them; the tools' descriptions aren't shown here. */
function serverMessages(): [string, string][] {
    return [...source.matchAll(/^pub const ([A-Z_]+): &str =\s*"((?:[^"\\]|\\.)*)";/gm)]
        .filter(([, name]) => !name.startsWith('TOOL_'))
        .map(([, name, text]) => [
            name.toLowerCase(),
            text
                .replace(/\\\n\s*/g, '')
                .replaceAll('\\"', '"')
                .replaceAll('\\\\', '\\'),
        ]);
}

describe('the wording', () => {
    it('has every text in German and English, and no empty one', () => {
        expect(Object.keys(messages.de).sort()).toEqual(Object.keys(messages.en).sort());
        for (const locale of ['de', 'en']) {
            for (const [key, text] of Object.entries(messages[locale])) {
                expect(text.trim(), `${locale}: ${key}`).not.toBe('');
            }
        }
    });

    it('addresses the reader as “du” in German, never as “Sie”', () => {
        const german = [...Object.entries(messages.de), ...Object.entries(toasts.de), ...Object.entries(serverGerman)];
        // “Sie” before a verb of one person is a thing, such as a message, not the reader.
        const formal = /\bSie\b(?! (?:wird|geht|ist|hat)\b)|\b(?:Ihnen|Ihre?[mnrs]?)\b/;
        const informal = /\b(?:du|dich|dir|dein\w*)\b/i;

        for (const [key, text] of german) {
            expect(text, key).not.toMatch(formal);
        }
        expect(german.filter(([, text]) => informal.test(text)).length).toBeGreaterThan(20);
    });

    it('shows each error the server answers with in the reader’s language', () => {
        const de = translate('de');

        expect(serverMessages().length).toBeGreaterThan(15);
        for (const [name, text] of serverMessages()) {
            const key = `chat.errors.${name}` as MessageKey;
            expect(messages.en[key]?.replaceAll('’', "'"), name).toBe(text);
            expect(errorText(de, text), name).toBe(messages.de[key]);
        }
    });

    it('shows why the server refused a change as it came, in the language the server answered in', () => {
        const de = translate('de');
        const german: Record<string, string> = serverGerman;

        for (const [name, text] of serverMessages()) {
            expect(errorText(de, new ChatRefusal(403, {}, german[text])), name).toBe(german[text]);
        }
        expect(errorText(de, new ChatRefusal(403, {}, 'Nur im Büro.'))).toBe('Nur im Büro.');
    });

    it.each(['', 'Forbidden', 'This action is unauthorized.', 'Invalid signature.'])(
        'says in the reader’s language that it isn’t allowed when the refusal gives no reason but “%s”',
        (message) => {
            expect(errorText(translate('de'), new ChatRefusal(403, {}, message))).toBe(
                messages.de['chat.errors.forbidden'],
            );
        },
    );

    it('says what another status means, never the server’s own words for it', () => {
        expect(errorText(translate('de'), new ChatRefusal(500, {}, 'Server Error'))).toBe(
            messages.de['chat.errors.unknown'],
        );
    });

    it('shows an error the application translated already as it came, and a refusal without one by its status', () => {
        const de = translate('de-AT');

        expect(errorText(de, 'Schon übersetzt.')).toBe('Schon übersetzt.');
        expect(errorText(de, new ChatRefusal(0, {}, ''))).toBe(messages.de['chat.errors.network']);
        expect(errorText(de, new ChatRefusal(404, {}, ''))).toBe(messages.de['chat.errors.not_found']);
        expect(errorText(de, new ChatRefusal(429, {}, ''))).toBe(messages.de['chat.errors.too_many']);
    });

    it.each([
        [
            'by its whole key',
            {
                'chat.title': 'Nachrichten',
                'chat.members_one': ':count Kollege',
                'chat.errors.network': 'Kein Netz.',
            },
        ],
        [
            'in groups',
            { chat: { title: 'Nachrichten', members_one: ':count Kollege', errors: { network: 'Kein Netz.' } } },
        ],
    ])('takes the application’s wording, shared %s, over its own', (_, translations) => {
        const t = translate('de', translations);

        expect(t('chat.title')).toBe('Nachrichten');
        expect(t('chat.cancel')).toBe(messages.de['chat.cancel']);
        expect(useTranslation().tc('chat.members', 1)).toBe('1 Kollege');
        expect(errorText(t, new ChatRefusal(0, {}, ''))).toBe('Kein Netz.');
    });

    it('falls back to English for a language it lacks', () => {
        for (const locale of [undefined, 'fr', 'constructor', '__proto__']) {
            expect(translate(locale)('chat.cancel')).toBe('Cancel');
        }
    });
});
