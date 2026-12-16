import { createContext, type ReactNode, useContext } from 'react';

import { type ChatConversation } from '@/wayfinder/pages';

/**
 * What the application puts into the chat's page: its own actions in the header of the conversation that is open, such
 * as starting a call in it. The application provides it around the page, in a layout; without it the page shows only
 * its own.
 */
export interface ChatSlotsValue {
    conversationActions?: (conversation: ChatConversation) => ReactNode;
}

export const ChatSlots = createContext<ChatSlotsValue>({});

export function useChatSlots(): ChatSlotsValue {
    return useContext(ChatSlots);
}
