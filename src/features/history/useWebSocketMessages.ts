import { useEffect, useRef, useState } from "react";
import type { FlowSummary, WebSocketMessageId, WebSocketMessageSummary } from "../../domain/types";
import { listWebSocketMessages } from "../../ipc/flows";

export interface WebSocketConversation {
  readonly messages: readonly WebSocketMessageSummary[];
  readonly loaded: boolean;
}

const EMPTY_CONVERSATION: WebSocketConversation = { messages: [], loaded: false };

/** Mount once per flow. Every new `flow` object means there may be newer messages. */
export function useWebSocketMessages(
  flow: FlowSummary,
  onError: (message: string) => void,
): WebSocketConversation {
  const [conversation, setConversation] = useState(EMPTY_CONVERSATION);
  const newestMessageIdRef = useRef<WebSocketMessageId | null>(null);
  const mountedRef = useRef(false);
  const loadingRef = useRef(false);
  const reloadRequestedRef = useRef(false);

  const onErrorRef = useRef(onError);
  onErrorRef.current = onError;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    async function loadNewerMessages(): Promise<void> {
      reloadRequestedRef.current = true;
      if (loadingRef.current) {
        return;
      }

      loadingRef.current = true;
      while (reloadRequestedRef.current && mountedRef.current) {
        reloadRequestedRef.current = false;
        const result = await listWebSocketMessages(flow.id, newestMessageIdRef.current);
        if (!mountedRef.current) {
          break;
        }
        if (!result.ok) {
          onErrorRef.current(result.error.message);
          break;
        }

        const { messages: newerMessages, hasMore } = result.value;
        const newestMessage = newerMessages[newerMessages.length - 1];
        if (newestMessage !== undefined) {
          newestMessageIdRef.current = newestMessage.id;
        }
        setConversation((previous) => ({
          messages: [...previous.messages, ...newerMessages],
          loaded: true,
        }));
        if (hasMore) {
          reloadRequestedRef.current = true;
        }
      }
      loadingRef.current = false;
    }

    void loadNewerMessages();
  }, [flow]);

  return conversation;
}
