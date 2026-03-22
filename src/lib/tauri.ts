import { invoke } from "@tauri-apps/api/core";
import type {
  ProcessFileResult,
  ServicesStatus,
  Transaction,
  Statement,
} from "../types";

export async function checkServicesStatus(): Promise<ServicesStatus> {
  return invoke("check_services_status");
}

export async function setupServices(): Promise<void> {
  return invoke("setup_services");
}

export async function processFile(
  filePath: string,
  accountType: string,
): Promise<ProcessFileResult> {
  return invoke("process_file", {
    args: { file_path: filePath, account_type: accountType },
  });
}

export async function getTaxAdvice(): Promise<string> {
  return invoke("get_tax_advice");
}

export async function getTransactions(): Promise<Transaction[]> {
  return invoke("get_transactions");
}

export async function getStatements(): Promise<Statement[]> {
  return invoke("get_statements");
}

export async function chatMessage(userMessage: string): Promise<string> {
  return invoke("chat_message", { userMessage });
}

export async function getLogs(tailLines?: number): Promise<string> {
  return invoke("get_logs", { tailLines });
}

export async function getLogPath(): Promise<string> {
  return invoke("get_log_path");
}
