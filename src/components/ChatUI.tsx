import { useEffect, useRef, useState, useCallback } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import {
  Sparkles,
  Loader2,
  ArrowUp,
  Paperclip,
  ShieldCheck,
  WifiOff,
} from "lucide-react";
import { DropOverlay, AccountTypeSelector } from "./DropZone";
import MessageBubble from "./MessageBubble";
import { useChat } from "../hooks/useChat";
import {
  checkServicesStatus,
  setupServices,
  processFile,
  getTaxAdvice,
  chatMessage,
} from "../lib/tauri";
import type { ProgressEvent, ChatStreamEvent } from "../types";

const VALID_EXTENSIONS = ["pdf", "png", "jpg", "jpeg"];

export default function ChatUI() {
  const {
    messages,
    isProcessing,
    setIsProcessing,
    addMessage,
    updateMessage,
    addProgressMessage,
    addSummaryMessage,
    addTransactionsMessage,
    addErrorMessage,
  } = useChat();

  const [servicesReady, setServicesReady] = useState(false);
  const [isSettingUp, setIsSettingUp] = useState(false);
  const [pendingFilePath, setPendingFilePath] = useState<string | null>(null);
  const [isDragging, setIsDragging] = useState(false);
  const [inputValue, setInputValue] = useState("");
  const [isSending, setIsSending] = useState(false);
  const messagesEndRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const progressMsgRef = useRef<string | null>(null);

  const scrollToBottom = useCallback(() => {
    messagesEndRef.current?.scrollIntoView({ behavior: "smooth" });
  }, []);

  useEffect(() => {
    scrollToBottom();
  }, [messages, scrollToBottom]);

  useEffect(() => {
    const el = inputRef.current;
    if (el) {
      el.style.height = "auto";
      el.style.height = Math.min(el.scrollHeight, 150) + "px";
    }
  }, [inputValue]);

  useEffect(() => {
    const appWindow = getCurrentWebviewWindow();
    let unlisten: (() => void) | undefined;

    appWindow
      .onDragDropEvent((event) => {
        if (event.payload.type === "over") {
          setIsDragging(true);
        } else if (event.payload.type === "leave") {
          setIsDragging(false);
        } else if (event.payload.type === "drop") {
          setIsDragging(false);
          if (event.payload.paths.length > 0 && !isProcessing) {
            const path = event.payload.paths[0];
            const ext = path.split(".").pop()?.toLowerCase();
            if (ext && VALID_EXTENSIONS.includes(ext)) {
              setPendingFilePath(path);
            }
          }
        }
      })
      .then((fn) => {
        unlisten = fn;
      });

    return () => unlisten?.();
  }, [isProcessing]);

  useEffect(() => {
    const unlistenPromise = listen<ProgressEvent>(
      "processing-progress",
      (event) => {
        const { message, progress } = event.payload;
        if (progressMsgRef.current) {
          updateMessage(progressMsgRef.current, message, {
            progress: progress ?? undefined,
          });
        } else {
          progressMsgRef.current = addProgressMessage(
            message,
            progress ?? undefined,
          );
        }
      },
    );

    return () => {
      unlistenPromise.then((fn) => fn());
    };
  }, [addProgressMessage, updateMessage]);

  useEffect(() => {
    let cancelled = false;

    async function checkAndSetup() {
      try {
        const status = await checkServicesStatus();
        if (cancelled) return;

        const allReady =
          status.ollama_running &&
          status.ollama_model &&
          status.mlx_running &&
          status.pdfium;

        if (allReady) {
          setServicesReady(true);
        } else {
          setIsSettingUp(true);
          progressMsgRef.current = addProgressMessage(
            "Setting up services for first use...",
          );

          try {
            await setupServices();
            if (cancelled) return;
            setServicesReady(true);
            addMessage(
              "assistant",
              "All set. Drop bank statements anywhere on this window, or ask me anything about Canadian finances.",
            );
          } catch (err) {
            if (cancelled) return;
            addErrorMessage(
              `Setup failed: ${err}. Please restart the app and try again.`,
            );
          } finally {
            progressMsgRef.current = null;
            setIsSettingUp(false);
          }
        }
      } catch (err) {
        if (cancelled) return;
        addErrorMessage(`Failed to check services: ${err}`);
      }
    }

    checkAndSetup();
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const streamingMsgRef = useRef<string | null>(null);

  async function handleSendMessage() {
    const text = inputValue.trim();
    if (!text || isSending) return;

    setInputValue("");
    setIsSending(true);
    addMessage("user", text);

    if (
      text.toLowerCase().includes("rrsp") ||
      text.toLowerCase().includes("tax advice") ||
      text.toLowerCase().includes("tax saving")
    ) {
      await handleGetAdvice();
      setIsSending(false);
      return;
    }

    const msgId = addMessage("assistant", "");
    streamingMsgRef.current = msgId;
    let accumulated = "";

    const unlisten = await listen<ChatStreamEvent>(
      "chat-stream-chunk",
      (event) => {
        const { chunk, done, thinking, tokens_per_sec, token_count } =
          event.payload;

        if (done) {
          if (tokens_per_sec != null && token_count != null) {
            updateMessage(msgId, accumulated, {
              tokensPerSec: tokens_per_sec,
              tokenCount: token_count,
            });
          }
          return;
        }

        if (thinking) {
          updateMessage(msgId, "Thinking...");
          return;
        }

        if (chunk) {
          accumulated += chunk;
          updateMessage(msgId, accumulated);
        }
      },
    );

    try {
      const fullText = await chatMessage(text);
      if (fullText && fullText !== accumulated) {
        updateMessage(msgId, fullText);
      }
    } catch (err) {
      if (!accumulated) {
        updateMessage(msgId, `${err}`, undefined, "error");
      } else {
        addErrorMessage(`${err}`);
      }
    } finally {
      unlisten();
      streamingMsgRef.current = null;
      setIsSending(false);
    }
  }

  function handleKeyDown(e: React.KeyboardEvent) {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      handleSendMessage();
    }
  }

  async function handleAccountSelected(accountType: string) {
    if (!servicesReady || isProcessing || !pendingFilePath) return;

    const filePath = pendingFilePath;
    setPendingFilePath(null);
    setIsProcessing(true);
    progressMsgRef.current = null;

    const fileName = filePath.split("/").pop() || filePath;
    addMessage(
      "user",
      `Processing ${fileName} (${accountType.replace("_", " ")})`,
    );

    try {
      const result = await processFile(filePath, accountType);
      progressMsgRef.current = null;

      addTransactionsMessage(result.transactions);
      addSummaryMessage(result.summary);

      const adviceMsgId = addMessage("assistant", "", "advice");
      streamingMsgRef.current = adviceMsgId;
      let adviceAccumulated = "";

      const unlistenAdvice = await listen<ChatStreamEvent>(
        "chat-stream-chunk",
        (event) => {
          const { chunk, done, thinking, tokens_per_sec, token_count } =
            event.payload;

          if (done) {
            if (tokens_per_sec != null && token_count != null) {
              updateMessage(adviceMsgId, adviceAccumulated, {
                tokensPerSec: tokens_per_sec,
                tokenCount: token_count,
              });
            }
            return;
          }

          if (thinking) {
            updateMessage(adviceMsgId, "Thinking...");
            return;
          }

          if (chunk) {
            adviceAccumulated += chunk;
            updateMessage(adviceMsgId, adviceAccumulated);
          }
        },
      );

      try {
        const fullAdvice = await getTaxAdvice();
        if (fullAdvice && fullAdvice !== adviceAccumulated) {
          updateMessage(adviceMsgId, fullAdvice);
        }
      } catch (err) {
        if (!adviceAccumulated) {
          updateMessage(
            adviceMsgId,
            `Failed to generate advice: ${err}`,
            undefined,
            "error",
          );
        } else {
          addErrorMessage(`Advice generation error: ${err}`);
        }
      } finally {
        unlistenAdvice();
        streamingMsgRef.current = null;
      }
    } catch (err) {
      addErrorMessage(`Failed to process file: ${err}`);
    } finally {
      setIsProcessing(false);
      progressMsgRef.current = null;
    }
  }

  async function handleGetAdvice() {
    if (!servicesReady) {
      addErrorMessage("Services are still setting up. Please wait a moment.");
      return;
    }
    if (isProcessing) return;

    setIsProcessing(true);
    progressMsgRef.current = null;

    const adviceMsgId = addMessage("assistant", "", "advice");
    streamingMsgRef.current = adviceMsgId;
    let accumulated = "";

    const unlisten = await listen<ChatStreamEvent>(
      "chat-stream-chunk",
      (event) => {
        const { chunk, done, thinking, tokens_per_sec, token_count } =
          event.payload;

        if (done) {
          if (tokens_per_sec != null && token_count != null) {
            updateMessage(adviceMsgId, accumulated, {
              tokensPerSec: tokens_per_sec,
              tokenCount: token_count,
            });
          }
          return;
        }

        if (thinking) {
          updateMessage(adviceMsgId, "Thinking...");
          return;
        }

        if (chunk) {
          accumulated += chunk;
          updateMessage(adviceMsgId, accumulated);
        }
      },
    );

    try {
      const fullAdvice = await getTaxAdvice();
      progressMsgRef.current = null;
      if (fullAdvice && fullAdvice !== accumulated) {
        updateMessage(adviceMsgId, fullAdvice);
      }
    } catch (err) {
      if (!accumulated) {
        updateMessage(adviceMsgId, `${err}`, undefined, "error");
      } else {
        addErrorMessage(`${err}`);
      }
    } finally {
      unlisten();
      streamingMsgRef.current = null;
      setIsProcessing(false);
      progressMsgRef.current = null;
    }
  }

  const showSpinner =
    (isProcessing || isSending) &&
    !progressMsgRef.current &&
    !streamingMsgRef.current;

  return (
    <div className="relative flex h-screen flex-col bg-[#f6f5f2]">
      <DropOverlay visible={isDragging} />

      {/* Title bar */}
      <header
        data-tauri-drag-region
        className="select-none border-b border-stone-200 bg-white px-5 py-2.5"
      >
        <div
          className="flex items-center justify-between"
          data-tauri-drag-region
        >
          <div
            className="flex items-center gap-2.5"
            data-tauri-drag-region
          >
            <span className="text-[15px]" data-tauri-drag-region>
              🍁
            </span>
            <h1
              className="font-mono text-[13px] font-semibold tracking-[0.2em] text-stone-800"
              data-tauri-drag-region
            >
              ADPHEX
            </h1>
            <span
              className="font-mono text-[10px] text-stone-400"
              data-tauri-drag-region
            >
              v0.1
            </span>
          </div>
          <div
            className="flex items-center gap-2"
            data-tauri-drag-region
          >
            <div
              className={`h-1.5 w-1.5 rounded-full ${
                servicesReady
                  ? "bg-teal-500 shadow-[0_0_4px_rgba(13,148,136,0.4)]"
                  : "animate-pulse bg-amber-400"
              }`}
            />
            <span className="font-mono text-[10px] text-stone-400">
              {servicesReady
                ? "local"
                : isSettingUp
                  ? "init"
                  : "offline"}
            </span>
          </div>
        </div>
        <div
          className="mt-1 flex items-center gap-3"
          data-tauri-drag-region
        >
          <div
            className="flex items-center gap-1 text-stone-400"
            data-tauri-drag-region
          >
            <ShieldCheck className="h-3 w-3" />
            <span className="font-mono text-[9px] uppercase tracking-widest">
              100% private
            </span>
          </div>
          <span className="text-stone-300" data-tauri-drag-region>
            ·
          </span>
          <div
            className="flex items-center gap-1 text-stone-400"
            data-tauri-drag-region
          >
            <WifiOff className="h-3 w-3" />
            <span className="font-mono text-[9px] uppercase tracking-widest">
              runs offline
            </span>
          </div>
          <span className="text-stone-300" data-tauri-drag-region>
            ·
          </span>
          <span
            className="font-mono text-[9px] uppercase tracking-widest text-stone-400"
            data-tauri-drag-region
          >
            Canadian AI finance assistant
          </span>
        </div>
      </header>

      {/* Messages */}
      <div className="flex-1 overflow-y-auto">
        <div className="mx-auto max-w-2xl space-y-5 px-5 py-5">
          {messages.map((msg) => (
            <MessageBubble key={msg.id} message={msg} />
          ))}

          {showSpinner && (
            <div className="flex items-center gap-2">
              <Loader2 className="h-3.5 w-3.5 animate-spin text-teal-500" />
              <span className="font-mono text-[11px] text-stone-400">
                processing...
              </span>
            </div>
          )}

          <div ref={messagesEndRef} />
        </div>
      </div>

      {/* Account type selector */}
      {pendingFilePath && (
        <AccountTypeSelector
          filePath={pendingFilePath}
          onSelect={handleAccountSelected}
          onCancel={() => setPendingFilePath(null)}
        />
      )}

      {/* Input bar */}
      <div className="border-t border-stone-200 bg-white px-5 py-3">
        <div className="mx-auto max-w-2xl">
          <div className="flex items-end gap-2 rounded-xl border border-stone-200 bg-stone-50 px-3.5 py-2.5 transition-all duration-200 focus-within:border-teal-400 focus-within:bg-white focus-within:shadow-sm">
            {/* Attachment hint */}
            <div className="group relative mb-0.5">
              <Paperclip className="h-4 w-4 shrink-0 cursor-default text-stone-300 transition-colors group-hover:text-stone-500" />
              <div className="pointer-events-none absolute bottom-full left-1/2 mb-2 -translate-x-1/2 whitespace-nowrap rounded-lg border border-stone-200 bg-white px-3 py-1.5 text-[11px] text-stone-500 opacity-0 shadow-lg transition-opacity group-hover:opacity-100">
                Drop files anywhere on this window
                <div className="absolute left-1/2 top-full -translate-x-1/2 border-4 border-transparent border-t-white" />
              </div>
            </div>

            {/* Text input */}
            <textarea
              ref={inputRef}
              value={inputValue}
              onChange={(e) => setInputValue(e.target.value)}
              onKeyDown={handleKeyDown}
              placeholder="Ask about your finances..."
              rows={1}
              className="max-h-[150px] min-h-[24px] flex-1 resize-none bg-transparent text-[13px] text-stone-800 outline-none placeholder:text-stone-400"
            />

            {/* Action buttons */}
            <div className="mb-0.5 flex shrink-0 items-center gap-1">
              {servicesReady && (
                <button
                  onClick={handleGetAdvice}
                  disabled={isProcessing || isSending}
                  title="Generate finance advice"
                  className="rounded-lg p-1.5 text-stone-400 transition-colors hover:bg-teal-50 hover:text-teal-600 disabled:opacity-30"
                >
                  <Sparkles className="h-3.5 w-3.5" />
                </button>
              )}

              <button
                onClick={handleSendMessage}
                disabled={!inputValue.trim() || isSending}
                className="rounded-lg bg-teal-600 p-1.5 text-white transition-all duration-200 hover:bg-teal-700 disabled:opacity-20"
              >
                {isSending ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <ArrowUp className="h-3.5 w-3.5" />
                )}
              </button>
            </div>
          </div>

          <p className="mt-1.5 text-center font-mono text-[10px] text-stone-300">
            drop · pdf · png · jpg
          </p>
        </div>
      </div>
    </div>
  );
}
