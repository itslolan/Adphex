use rusqlite::{Connection, params};
use std::path::PathBuf;
use std::sync::Mutex;

use crate::models::{FinancialSummary, Statement, Transaction};
use super::logger;

pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    pub fn new(app_data_dir: &PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(app_data_dir).map_err(|e| e.to_string())?;
        let db_path = app_data_dir.join("adphex.db");
        logger::info("db", &format!("opening database at {:?}", db_path));
        let conn = Connection::open(&db_path).map_err(|e| e.to_string())?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.run_migrations()?;
        logger::info("db", "migrations complete");
        Ok(db)
    }

    fn run_migrations(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS statements (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                file_name TEXT NOT NULL,
                account_type TEXT NOT NULL CHECK(account_type IN ('checking', 'savings', 'credit_card')),
                page_count INTEGER NOT NULL,
                uploaded_at DATETIME DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS transactions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                statement_id INTEGER NOT NULL REFERENCES statements(id),
                date TEXT NOT NULL,
                description TEXT NOT NULL,
                amount REAL NOT NULL,
                tx_type TEXT NOT NULL CHECK(tx_type IN ('debit', 'credit')),
                category TEXT,
                raw_ocr_text TEXT,
                created_at DATETIME DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS financial_summaries (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                period TEXT NOT NULL,
                total_income REAL NOT NULL,
                total_expenses REAL NOT NULL,
                savings REAL NOT NULL,
                computed_at DATETIME DEFAULT CURRENT_TIMESTAMP
            );
            ",
        )
        .map_err(|e| e.to_string())
    }

    pub fn insert_statement(
        &self,
        file_name: &str,
        account_type: &str,
        page_count: i32,
    ) -> Result<i64, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO statements (file_name, account_type, page_count) VALUES (?1, ?2, ?3)",
            params![file_name, account_type, page_count],
        )
        .map_err(|e| e.to_string())?;
        Ok(conn.last_insert_rowid())
    }

    pub fn insert_transaction(
        &self,
        statement_id: i64,
        date: &str,
        description: &str,
        amount: f64,
        tx_type: &str,
        raw_ocr_text: Option<&str>,
    ) -> Result<i64, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO transactions (statement_id, date, description, amount, tx_type, raw_ocr_text) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![statement_id, date, description, amount, tx_type, raw_ocr_text],
        )
        .map_err(|e| e.to_string())?;
        Ok(conn.last_insert_rowid())
    }

    pub fn insert_transactions_batch(
        &self,
        transactions: &[(i64, String, String, f64, String, Option<String>)],
    ) -> Result<Vec<i64>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut ids = Vec::new();
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        for (statement_id, date, description, amount, tx_type, raw_ocr_text) in transactions {
            tx.execute(
                "INSERT INTO transactions (statement_id, date, description, amount, tx_type, raw_ocr_text) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![statement_id, date, description, amount, tx_type, raw_ocr_text],
            )
            .map_err(|e| e.to_string())?;
            ids.push(tx.last_insert_rowid());
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(ids)
    }

    pub fn update_transaction_category(
        &self,
        transaction_id: i64,
        category: &str,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE transactions SET category = ?1 WHERE id = ?2",
            params![category, transaction_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn update_categories_batch(
        &self,
        updates: &[(i64, String)],
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        for (id, category) in updates {
            tx.execute(
                "UPDATE transactions SET category = ?1 WHERE id = ?2",
                params![category, id],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_all_transactions(&self) -> Result<Vec<Transaction>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT id, statement_id, date, description, amount, tx_type, category, raw_ocr_text, created_at FROM transactions ORDER BY date")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Transaction {
                    id: row.get(0)?,
                    statement_id: row.get(1)?,
                    date: row.get(2)?,
                    description: row.get(3)?,
                    amount: row.get(4)?,
                    tx_type: row.get(5)?,
                    category: row.get(6)?,
                    raw_ocr_text: row.get(7)?,
                    created_at: row.get(8)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn get_uncategorized_transactions(&self) -> Result<Vec<Transaction>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT id, statement_id, date, description, amount, tx_type, category, raw_ocr_text, created_at FROM transactions WHERE category IS NULL ORDER BY date")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Transaction {
                    id: row.get(0)?,
                    statement_id: row.get(1)?,
                    date: row.get(2)?,
                    description: row.get(3)?,
                    amount: row.get(4)?,
                    tx_type: row.get(5)?,
                    category: row.get(6)?,
                    raw_ocr_text: row.get(7)?,
                    created_at: row.get(8)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn get_all_statements(&self) -> Result<Vec<Statement>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT id, file_name, account_type, page_count, uploaded_at FROM statements ORDER BY uploaded_at DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Statement {
                    id: row.get(0)?,
                    file_name: row.get(1)?,
                    account_type: row.get(2)?,
                    page_count: row.get(3)?,
                    uploaded_at: row.get(4)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn insert_financial_summary(
        &self,
        period: &str,
        total_income: f64,
        total_expenses: f64,
        savings: f64,
    ) -> Result<i64, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO financial_summaries (period, total_income, total_expenses, savings) VALUES (?1, ?2, ?3, ?4)",
            params![period, total_income, total_expenses, savings],
        )
        .map_err(|e| e.to_string())?;
        Ok(conn.last_insert_rowid())
    }

    pub fn get_financial_summaries(&self) -> Result<Vec<FinancialSummary>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT id, period, total_income, total_expenses, savings, computed_at FROM financial_summaries ORDER BY period")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(FinancialSummary {
                    id: row.get(0)?,
                    period: row.get(1)?,
                    total_income: row.get(2)?,
                    total_expenses: row.get(3)?,
                    savings: row.get(4)?,
                    computed_at: row.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn get_transactions_by_statement(
        &self,
        statement_id: i64,
    ) -> Result<Vec<Transaction>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT id, statement_id, date, description, amount, tx_type, category, raw_ocr_text, created_at FROM transactions WHERE statement_id = ?1 ORDER BY date")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![statement_id], |row| {
                Ok(Transaction {
                    id: row.get(0)?,
                    statement_id: row.get(1)?,
                    date: row.get(2)?,
                    description: row.get(3)?,
                    amount: row.get(4)?,
                    tx_type: row.get(5)?,
                    category: row.get(6)?,
                    raw_ocr_text: row.get(7)?,
                    created_at: row.get(8)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }
}
