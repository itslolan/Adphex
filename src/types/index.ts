export interface Statement {
  id: number;
  file_name: string;
  account_type: "checking" | "savings" | "credit_card";
  page_count: number;
  uploaded_at: string;
}

export interface Transaction {
  id: number;
  statement_id: number;
  date: string;
  description: string;
  amount: number;
  tx_type: "debit" | "credit";
  category: string | null;
  raw_ocr_text: string | null;
  created_at: string;
}

export interface FinancialSummary {
  total_income: number;
  total_expenses: number;
  savings: number;
}

export interface ServicesStatus {
  ollama_binary: boolean;
  ollama_running: boolean;
  ollama_model: boolean;
  mlx_venv: boolean;
  mlx_running: boolean;
  pdfium: boolean;
}

export interface ProcessFileResult {
  statement_id: number;
  transactions: Transaction[];
  summary: FinancialSummary;
}

export interface ProgressEvent {
  stage: string;
  message: string;
  progress: number | null;
}

export interface ChatStreamEvent {
  chunk: string;
  done: boolean;
  thinking: boolean;
  token_count?: number;
  tokens_per_sec?: number;
}

export type MessageRole = "assistant" | "user" | "system";
export type MessageType =
  | "text"
  | "progress"
  | "summary"
  | "advice"
  | "error"
  | "transactions";

export interface ChatMessage {
  id: string;
  role: MessageRole;
  content: string;
  timestamp: number;
  type: MessageType;
  data?: {
    summary?: FinancialSummary;
    transactions?: Transaction[];
    progress?: number;
    tokensPerSec?: number;
    tokenCount?: number;
  };
}
