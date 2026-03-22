import { useState, useCallback } from "react";
import type { ChatMessage, MessageType, FinancialSummary, Transaction } from "../types";

let messageCounter = 0;

function createMessage(
  role: ChatMessage["role"],
  content: string,
  type: MessageType = "text",
  data?: ChatMessage["data"],
): ChatMessage {
  messageCounter++;
  return {
    id: `msg-${Date.now()}-${messageCounter}`,
    role,
    content,
    timestamp: Date.now(),
    type,
    data,
  };
}

export function useChat() {
  const [messages, setMessages] = useState<ChatMessage[]>([
    createMessage(
      "assistant",
      "Welcome to Adphex! I help you manage your Canadian finances.\n\nDrop your bank statements (PDF or image) below, and I'll extract your transactions, categorize them, and help you optimize your taxes.",
    ),
  ]);
  const [isProcessing, setIsProcessing] = useState(false);

  const addMessage = useCallback(
    (
      role: ChatMessage["role"],
      content: string,
      type: MessageType = "text",
      data?: ChatMessage["data"],
    ) => {
      const msg = createMessage(role, content, type, data);
      setMessages((prev) => [...prev, msg]);
      return msg.id;
    },
    [],
  );

  const updateMessage = useCallback(
    (id: string, content: string, data?: ChatMessage["data"], type?: MessageType) => {
      setMessages((prev) =>
        prev.map((msg) =>
          msg.id === id
            ? { ...msg, content, ...(data ? { data } : {}), ...(type ? { type } : {}) }
            : msg,
        ),
      );
    },
    [],
  );

  const addProgressMessage = useCallback(
    (content: string, progress?: number) => {
      return addMessage("assistant", content, "progress", {
        progress: progress ?? undefined,
      });
    },
    [addMessage],
  );

  const addSummaryMessage = useCallback(
    (summary: FinancialSummary) => {
      return addMessage(
        "assistant",
        "Here's your financial summary:",
        "summary",
        { summary },
      );
    },
    [addMessage],
  );

  const addTransactionsMessage = useCallback(
    (transactions: Transaction[]) => {
      return addMessage(
        "assistant",
        `Found ${transactions.length} transactions:`,
        "transactions",
        { transactions },
      );
    },
    [addMessage],
  );

  const addAdviceMessage = useCallback(
    (content: string) => {
      return addMessage("assistant", content, "advice");
    },
    [addMessage],
  );

  const addErrorMessage = useCallback(
    (content: string) => {
      return addMessage("assistant", content, "error");
    },
    [addMessage],
  );

  return {
    messages,
    isProcessing,
    setIsProcessing,
    addMessage,
    updateMessage,
    addProgressMessage,
    addSummaryMessage,
    addTransactionsMessage,
    addAdviceMessage,
    addErrorMessage,
  };
}
