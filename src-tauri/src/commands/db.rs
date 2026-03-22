use tauri::State;

use crate::models::{FinancialSummary, Statement, Transaction};
use crate::services::database::Database;

#[tauri::command]
pub fn get_transactions(db: State<'_, Database>) -> Result<Vec<Transaction>, String> {
    db.get_all_transactions()
}

#[tauri::command]
pub fn get_statements(db: State<'_, Database>) -> Result<Vec<Statement>, String> {
    db.get_all_statements()
}

#[tauri::command]
pub fn get_financial_summaries(db: State<'_, Database>) -> Result<Vec<FinancialSummary>, String> {
    db.get_financial_summaries()
}

#[tauri::command]
pub fn get_logs(tail_lines: Option<usize>) -> Result<String, String> {
    let log_path = dirs::data_dir()
        .ok_or("Cannot resolve data dir")?
        .join("com.adphex.app")
        .join("logs")
        .join("adphex.log");

    if !log_path.exists() {
        return Ok("No log file found yet.".to_string());
    }

    let content = std::fs::read_to_string(&log_path)
        .map_err(|e| format!("Failed to read log file: {}", e))?;

    let limit = tail_lines.unwrap_or(200);
    let lines: Vec<&str> = content.lines().collect();
    let start = if lines.len() > limit { lines.len() - limit } else { 0 };
    Ok(lines[start..].join("\n"))
}

#[tauri::command]
pub fn get_log_path() -> Result<String, String> {
    let log_path = dirs::data_dir()
        .ok_or("Cannot resolve data dir")?
        .join("com.adphex.app")
        .join("logs")
        .join("adphex.log");
    Ok(log_path.to_string_lossy().to_string())
}
