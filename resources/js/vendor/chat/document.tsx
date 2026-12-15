import { type ReactNode } from 'react';

import { type ChatBlock, type ChatDocument, type ChatInline, type ChatMember } from '@/wayfinder/pages';

import { useTranslation } from './i18n';

// A message as the server parsed it: React elements built from its blocks and inlines, never HTML from the text, so
// nothing a member writes runs or styles the page. Each run of text is isolated, so a direction it takes ends with it.

export function MessageDocument({
    document,
    nameOf,
}: {
    document: ChatDocument;
    nameOf: (member: ChatMember) => string;
}) {
    return <div className="grid gap-2 wrap-anywhere">{blocks(document.blocks, nameOf)}</div>;
}

function blocks(list: ChatBlock[], nameOf: (member: ChatMember) => string): ReactNode[] {
    return list.map((block, index) => <Block key={index} block={block} nameOf={nameOf} />);
}

function Block({ block, nameOf }: { block: ChatBlock; nameOf: (member: ChatMember) => string }) {
    switch (block.type) {
        case 'paragraph':
            return <p className="whitespace-pre-wrap">{inlines(block.content, nameOf)}</p>;
        case 'quote':
            return (
                <blockquote className="border-l-2 pl-3 text-muted-foreground">
                    {blocks(block.blocks, nameOf)}
                </blockquote>
            );
        case 'code':
            return (
                <pre className="overflow-x-auto rounded-md bg-muted p-3 text-sm">
                    <code dir="ltr">{block.text}</code>
                </pre>
            );
        case 'list': {
            const items = block.items.map((item, index) => <li key={index}>{blocks(item, nameOf)}</li>);
            return block.start === null ? (
                <ul className="list-disc pl-6">{items}</ul>
            ) : (
                <ol start={block.start} className="list-decimal pl-6">
                    {items}
                </ol>
            );
        }
        case 'rule':
            return <hr />;
    }
}

function inlines(list: ChatInline[], nameOf: (member: ChatMember) => string): ReactNode[] {
    return list.map((inline, index) => <Inline key={index} inline={inline} nameOf={nameOf} />);
}

function Inline({ inline, nameOf }: { inline: ChatInline; nameOf: (member: ChatMember) => string }) {
    const { t } = useTranslation();

    switch (inline.type) {
        case 'text':
            return <bdi>{inline.text}</bdi>;
        case 'code':
            return (
                <code dir="ltr" className="rounded bg-muted px-1 text-sm">
                    {inline.text}
                </code>
            );
        case 'emphasis':
            return <em>{inlines(inline.content, nameOf)}</em>;
        case 'strong':
            return <strong>{inlines(inline.content, nameOf)}</strong>;
        case 'strikethrough':
            return <s>{inlines(inline.content, nameOf)}</s>;
        case 'link':
            return (
                <a
                    href={inline.href}
                    target="_blank"
                    rel="noopener noreferrer nofollow"
                    className="text-primary underline underline-offset-4"
                >
                    {inlines(inline.content, nameOf)}
                </a>
            );
        case 'mention':
            return (
                <span className="rounded bg-primary/10 px-1 font-medium text-primary">
                    @<bdi>{nameOf(inline.member)}</bdi>
                </span>
            );
        case 'everyone':
            return <span className="rounded bg-primary/10 px-1 font-medium text-primary">@{t('chat.everyone')}</span>;
        case 'line_break':
            return <br />;
    }
}

/** A message's text in one line, as a list shows it: members by name, without the marks it was written with. */
export function plainText(document: ChatDocument, nameOf: (member: ChatMember) => string, everyone: string): string {
    const ofInlines = (list: ChatInline[]): string =>
        list
            .map((inline) => {
                switch (inline.type) {
                    case 'text':
                    case 'code':
                        return inline.text;
                    case 'emphasis':
                    case 'strong':
                    case 'strikethrough':
                    case 'link':
                        return ofInlines(inline.content);
                    case 'mention':
                        return `@${nameOf(inline.member)}`;
                    case 'everyone':
                        return `@${everyone}`;
                    case 'line_break':
                        return ' ';
                }
            })
            .join('');
    const ofBlocks = (list: ChatBlock[]): string[] =>
        list.flatMap((block) => {
            switch (block.type) {
                case 'paragraph':
                    return [ofInlines(block.content)];
                case 'quote':
                    return ofBlocks(block.blocks);
                case 'code':
                    return [block.text];
                case 'list':
                    return block.items.flatMap(ofBlocks);
                case 'rule':
                    return [];
            }
        });
    return ofBlocks(document.blocks).join(' ').replace(/\s+/g, ' ').trim();
}
