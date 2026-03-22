use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Statement {
    pub id: i64,
    pub file_name: String,
    pub account_type: String,
    pub page_count: i32,
    pub uploaded_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transaction {
    pub id: i64,
    pub statement_id: i64,
    pub date: String,
    pub description: String,
    pub amount: f64,
    pub tx_type: String,
    pub category: Option<String>,
    pub raw_ocr_text: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FinancialSummary {
    pub id: i64,
    pub period: String,
    pub total_income: f64,
    pub total_expenses: f64,
    pub savings: f64,
    pub computed_at: String,
}
