import { type ChatProfiled, type ChatShownMessage, type ChatShownMessages } from '@/wayfinder/pages';

// What the routes answer as JSON, beside the page's props.

export type ChatShownThread = { root: ChatShownMessage; replies: ChatShownMessages };

export type ChatFound = {
    /**
     * The authors, each once.
     */
    authors: Array<ChatProfiled>;
    messages: Array<ChatShownMessage>;
    /**
     * Whether there are more in the direction the page was read in.
     */
    has_more: boolean;
};
