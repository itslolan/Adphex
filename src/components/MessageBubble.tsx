import {
  TrendingUp,
  TrendingDown,
  PiggyBank,
  AlertCircle,
  Terminal,
} from "lucide-react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import type { ChatMessage } from "../types";

interface MessageBubbleProps {
  message: ChatMessage;
}

export default function MessageBubble({ message }: MessageBubbleProps) {
  const isUser = message.role === "user";

  if (isUser) {
    return (
      <div className="flex justify-end pl-16">
        <div className="rounded-2xl rounded-br-sm bg-teal-700 px-4 py-2.5 shadow-sm">
          <p className="text-[13px] leading-relaxed text-white">
            {message.content}
          </p>
        </div>
      </div>
    );
  }

  return (
    <div className="pr-10">
      {message.type === "text" && <TextContent message={message} />}
      {message.type === "progress" && <ProgressContent message={message} />}
      {message.type === "summary" && <SummaryContent message={message} />}
      {message.type === "transactions" && (
        <TransactionsContent message={message} />
      )}
      {message.type === "advice" && <AdviceContent message={message} />}
      {message.type === "error" && <ErrorContent message={message} />}
    </div>
  );
}

function TokenStats({ message }: { message: ChatMessage }) {
  if (message.data?.tokensPerSec == null) return null;
  return (
    <div className="mt-2.5 inline-flex items-center gap-1.5 rounded-md bg-stone-100 px-2 py-1 font-mono text-[10px] tabular-nums text-stone-500">
      <Terminal className="h-2.5 w-2.5" />
      {message.data.tokenCount} tok · {message.data.tokensPerSec.toFixed(1)}/s
    </div>
  );
}

function TextContent({ message }: { message: ChatMessage }) {
  return (
    <div>
      <div className="prose-chat text-[13px] leading-relaxed text-stone-700">
        <ReactMarkdown remarkPlugins={[remarkGfm]}>
          {message.content}
        </ReactMarkdown>
      </div>
      <TokenStats message={message} />
    </div>
  );
}

function ProgressContent({ message }: { message: ChatMessage }) {
  const progress = message.data?.progress;
  const pct = progress != null ? Math.round(progress * 100) : null;

  return (
    <div className="rounded-xl border border-stone-200 bg-white p-3.5 shadow-sm">
      <div className="flex items-center gap-3">
        <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-stone-100">
          {pct != null && (
            <div
              className="h-full rounded-full bg-gradient-to-r from-teal-500 to-teal-400 transition-all duration-700 ease-out"
              style={{ width: `${pct}%` }}
            />
          )}
        </div>
        {pct != null && (
          <span className="shrink-0 font-mono text-[11px] tabular-nums text-stone-500">
            {pct}%
          </span>
        )}
      </div>
      <p className="mt-2 text-[12px] text-stone-500">{message.content}</p>
    </div>
  );
}

function SummaryContent({ message }: { message: ChatMessage }) {
  const s = message.data?.summary;
  if (!s)
    return <p className="text-[13px] text-stone-500">{message.content}</p>;

  const cards = [
    {
      label: "Income",
      value: s.total_income,
      textColor: "text-emerald-700",
      borderColor: "border-emerald-200",
      bgColor: "bg-emerald-50",
      icon: TrendingUp,
      iconColor: "text-emerald-500",
    },
    {
      label: "Expenses",
      value: s.total_expenses,
      textColor: "text-rose-700",
      borderColor: "border-rose-200",
      bgColor: "bg-rose-50",
      icon: TrendingDown,
      iconColor: "text-rose-500",
    },
    {
      label: "Net Savings",
      value: s.savings,
      textColor: s.savings >= 0 ? "text-indigo-700" : "text-rose-700",
      borderColor: s.savings >= 0 ? "border-indigo-200" : "border-rose-200",
      bgColor: s.savings >= 0 ? "bg-indigo-50" : "bg-rose-50",
      icon: PiggyBank,
      iconColor: s.savings >= 0 ? "text-indigo-500" : "text-rose-500",
    },
  ];

  return (
    <div>
      <p className="mb-3 font-mono text-[10px] uppercase tracking-widest text-stone-400">
        Financial Summary
      </p>
      <div className="grid grid-cols-3 gap-2.5">
        {cards.map(
          ({
            label,
            value,
            textColor,
            borderColor,
            bgColor,
            icon: Icon,
            iconColor,
          }) => (
            <div
              key={label}
              className={`rounded-xl border ${borderColor} ${bgColor} p-3.5 shadow-sm transition-shadow duration-200 hover:shadow-md`}
            >
              <div className="mb-2 flex items-center gap-1.5">
                <Icon className={`h-3 w-3 ${iconColor}`} />
                <span className="font-mono text-[9px] uppercase tracking-widest text-stone-400">
                  {label}
                </span>
              </div>
              <p
                className={`font-mono text-[18px] font-semibold tabular-nums leading-tight ${textColor}`}
              >
                $
                {Math.abs(value).toLocaleString("en-CA", {
                  minimumFractionDigits: 2,
                })}
              </p>
            </div>
          ),
        )}
      </div>
    </div>
  );
}

function TransactionsContent({ message }: { message: ChatMessage }) {
  const txs = message.data?.transactions;
  if (!txs?.length)
    return <p className="text-[13px] text-stone-500">{message.content}</p>;

  const displayed = txs.slice(0, 8);
  const remaining = txs.length - displayed.length;

  return (
    <div className="overflow-hidden rounded-xl border border-stone-200 bg-white shadow-sm">
      <div className="flex items-center gap-4 border-b border-stone-100 bg-stone-50 px-3.5 py-2">
        <span className="w-[72px] font-mono text-[9px] uppercase tracking-widest text-stone-400">
          Date
        </span>
        <span className="flex-1 font-mono text-[9px] uppercase tracking-widest text-stone-400">
          Description
        </span>
        <span className="w-[80px] text-right font-mono text-[9px] uppercase tracking-widest text-stone-400">
          Amount
        </span>
      </div>
      <div className="divide-y divide-stone-100">
        {displayed.map((tx) => (
          <div
            key={tx.id}
            className="flex items-center gap-4 px-3.5 py-2 transition-colors duration-150 hover:bg-stone-50/60"
          >
            <span className="w-[72px] shrink-0 font-mono text-[11px] tabular-nums text-stone-400">
              {tx.date}
            </span>
            <div className="flex min-w-0 flex-1 items-center gap-2">
              <span className="truncate text-[12px] text-stone-600">
                {tx.description}
              </span>
              {tx.category && (
                <span className="shrink-0 rounded-full bg-stone-100 px-1.5 py-0.5 font-mono text-[9px] text-stone-500">
                  {tx.category}
                </span>
              )}
            </div>
            <span
              className={`w-[80px] text-right font-mono text-[12px] font-medium tabular-nums ${
                tx.tx_type === "credit"
                  ? "text-emerald-600"
                  : "text-rose-600"
              }`}
            >
              {tx.tx_type === "credit" ? "+" : "\u2212"}$
              {tx.amount.toFixed(2)}
            </span>
          </div>
        ))}
      </div>
      {remaining > 0 && (
        <div className="border-t border-stone-100 bg-stone-50/50 px-3.5 py-2">
          <span className="font-mono text-[10px] text-stone-400">
            +{remaining} more
          </span>
        </div>
      )}
    </div>
  );
}

function AdviceContent({ message }: { message: ChatMessage }) {
  if (!message.content) {
    return (
      <div className="flex items-center gap-2.5 rounded-xl border border-teal-200 bg-teal-50 px-4 py-3 shadow-sm">
        <div className="h-1.5 w-1.5 animate-pulse rounded-full bg-teal-500" />
        <span className="font-mono text-[11px] text-teal-600/70">
          generating advice...
        </span>
      </div>
    );
  }

  return (
    <div className="rounded-xl border border-stone-200 border-l-[3px] border-l-teal-500 bg-white py-3.5 pl-4 pr-4 shadow-sm">
      <div className="mb-2.5">
        <span className="font-mono text-[9px] uppercase tracking-[0.15em] text-teal-600/70">
          Finance Advice
        </span>
      </div>
      <div className="prose-chat text-[13px] leading-relaxed text-stone-700">
        <ReactMarkdown remarkPlugins={[remarkGfm]}>
          {message.content}
        </ReactMarkdown>
      </div>
      <TokenStats message={message} />
    </div>
  );
}

function ErrorContent({ message }: { message: ChatMessage }) {
  return (
    <div className="flex items-start gap-2.5 rounded-xl border border-rose-200 border-l-[3px] border-l-rose-500 bg-rose-50 px-4 py-3 shadow-sm">
      <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-rose-500" />
      <p className="text-[12px] leading-relaxed text-rose-700">
        {message.content}
      </p>
    </div>
  );
}
