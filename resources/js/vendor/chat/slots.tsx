import { createContext, type ReactNode, useContext } from 'react';

import { type ChatConversation } from '@/wayfinder/pages';

/**
 * What the application puts into the chat's page. The application provides it around the page, in a layout; without it
 * the page shows only its own.
 */
export interface ChatSlotsValue {
    /** Its own actions in the header of the conversation that is open, such as starting a call in it. */
    conversationActions?: (conversation: ChatConversation) => ReactNode;
    /** What calls back, beside a call the reader missed in the conversation that is open. */
    callBack?: (conversation: ChatConversation) => ReactNode;
}

export const ChatSlots = createContext<ChatSlotsValue>({});

export function useChatSlots(): ChatSlotsValue {
    return useContext(ChatSlots);
}
