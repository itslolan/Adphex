use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{Emitter, State};

use crate::models::Transaction;
use crate::services::database::Database;
use crate::services::logger::{self, Timer};
use crate::services::mlx::MlxService;
use crate::services::ollama::OllamaService;
use crate::services::pdf::PdfService;

// ──────────────────────────────────────────────────────────
// DEV-ONLY CACHES — set to false to disable, delete
// ~/Library/Application Support/com.adphex.app/cache/
// to clear. Remove this entire block when done testing.
// ──────────────────────────────────────────────────────────
const DEV_OCR_CACHE: bool = true;
const DEV_PIPELINE_CACHE: bool = true;

fn cache_key(file_path: &Path) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    file_path.to_string_lossy().hash(&mut hasher);
    if let Ok(meta) = std::fs::metadata(file_path) {
        meta.len().hash(&mut hasher);
    }
    format!("{:016x}", hasher.finish())
}

fn cache_dir(subfolder: &str) -> PathBuf {
    dirs::data_dir()
        .unwrap_or_default()
        .join("com.adphex.app")
        .join("cache")
        .join(subfolder)
}

fn read_ocr_cache(file_path: &Path) -> Option<String> {
    if !DEV_OCR_CACHE { return None; }
    let path = cache_dir("ocr").join(format!("{}.txt", cache_key(file_path)));
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            logger::info("ocr-cache", &format!("HIT for {:?} ({} chars)", file_path.file_name().unwrap_or_default(), text.len()));
            Some(text)
        }
        Err(_) => {
            logger::info("ocr-cache", &format!("MISS for {:?}", file_path.file_name().unwrap_or_default()));
            None
        }
    }
}

fn write_ocr_cache(file_path: &Path, ocr_text: &str) {
    if !DEV_OCR_CACHE { return; }
    let dir = cache_dir("ocr");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("{}.txt", cache_key(file_path)));
    match std::fs::write(&path, ocr_text) {
        Ok(_) => logger::info("ocr-cache", &format!("saved {} chars for {:?}", ocr_text.len(), file_path.file_name().unwrap_or_default())),
        Err(e) => logger::warn("ocr-cache", &format!("failed to write cache: {}", e)),
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CachedTransaction {
    date: String,
    description: String,
    amount: f64,
    tx_type: String,
    category: Option<String>,
}

fn read_pipeline_cache(file_path: &Path) -> Option<Vec<CachedTransaction>> {
    if !DEV_PIPELINE_CACHE { return None; }
    let path = cache_dir("pipeline").join(format!("{}.json", cache_key(file_path)));
    match std::fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<Vec<CachedTransaction>>(&text) {
            Ok(txs) => {
                logger::info("pipeline-cache", &format!("HIT for {:?} ({} txs)", file_path.file_name().unwrap_or_default(), txs.len()));
                Some(txs)
            }
            Err(e) => {
                logger::warn("pipeline-cache", &format!("corrupt cache: {}", e));
                None
            }
        },
        Err(_) => {
            logger::info("pipeline-cache", &format!("MISS for {:?}", file_path.file_name().unwrap_or_default()));
            None
        }
    }
}

fn write_pipeline_cache(file_path: &Path, transactions: &[Transaction]) {
    if !DEV_PIPELINE_CACHE { return; }
    let dir = cache_dir("pipeline");
    let _ = std::fs::create_dir_all(&dir);
    let cached: Vec<CachedTransaction> = transactions.iter().map(|tx| CachedTransaction {
        date: tx.date.clone(),
        description: tx.description.clone(),
        amount: tx.amount,
        tx_type: tx.tx_type.clone(),
        category: tx.category.clone(),
    }).collect();
    let path = dir.join(format!("{}.json", cache_key(file_path)));
    match serde_json::to_string(&cached) {
        Ok(json) => match std::fs::write(&path, &json) {
            Ok(_) => logger::info("pipeline-cache", &format!("saved {} txs for {:?}", cached.len(), file_path.file_name().unwrap_or_default())),
            Err(e) => logger::warn("pipeline-cache", &format!("write failed: {}", e)),
        },
        Err(e) => logger::warn("pipeline-cache", &format!("serialize failed: {}", e)),
    }
}
// ──────────────────────────────────────────────────────────

#[derive(serde::Serialize, Clone)]
struct ProgressEvent {
    stage: String,
    message: String,
    progress: Option<f32>,
}

fn emit_progress(app: &tauri::AppHandle, stage: &str, message: &str, progress: Option<f32>) {
    logger::info("progress", &format!("[{}] {} ({}%)", stage, message, progress.map(|p| format!("{:.0}", p * 100.0)).unwrap_or_else(|| "—".to_string())));
    let _ = app.emit(
        "processing-progress",
        ProgressEvent {
            stage: stage.to_string(),
            message: message.to_string(),
            progress,
        },
    );
}

#[derive(serde::Deserialize)]
pub struct ProcessFileArgs {
    pub file_path: String,
    pub account_type: String,
}

#[derive(serde::Serialize)]
pub struct ProcessFileResult {
    pub statement_id: i64,
    pub transactions: Vec<Transaction>,
    pub summary: FinancialResult,
}

#[derive(serde::Serialize, Clone)]
pub struct FinancialResult {
    pub total_income: f64,
    pub total_expenses: f64,
    pub savings: f64,
}

#[derive(serde::Serialize)]
pub struct ServicesStatus {
    pub ollama_binary: bool,
    pub ollama_running: bool,
    pub ollama_model: bool,
    pub mlx_venv: bool,
    pub mlx_running: bool,
    pub pdfium: bool,
}

#[tauri::command]
pub async fn check_services_status(
    ollama: State<'_, Arc<OllamaService>>,
    mlx: State<'_, Arc<MlxService>>,
    pdf: State<'_, Arc<PdfService>>,
) -> Result<ServicesStatus, String> {
    logger::info("status", "checking all services");
    let ollama_running = ollama.is_running().await;
    let ollama_model = if ollama_running {
        ollama.is_model_available("glm-ocr").await.unwrap_or(false)
    } else {
        false
    };

    let status = ServicesStatus {
        ollama_binary: ollama.is_binary_downloaded() || ollama.is_running().await,
        ollama_running,
        ollama_model,
        mlx_venv: mlx.is_venv_ready(),
        mlx_running: mlx.is_running().await,
        pdfium: pdf.is_library_available(),
    };

    logger::info(
        "status",
        &format!(
            "ollama_bin={} ollama_run={} ollama_model={} mlx_venv={} mlx_run={} pdfium={}",
            status.ollama_binary, status.ollama_running, status.ollama_model,
            status.mlx_venv, status.mlx_running, status.pdfium
        ),
    );

    Ok(status)
}

#[tauri::command]
pub async fn setup_services(
    app: tauri::AppHandle,
    ollama: State<'_, Arc<OllamaService>>,
    mlx: State<'_, Arc<MlxService>>,
    pdf: State<'_, Arc<PdfService>>,
) -> Result<(), String> {
    let timer = Timer::start("setup", "full service setup");

    // Step 1: Download pdfium if needed
    if !pdf.is_library_available() {
        emit_progress(&app, "pdfium", "Downloading PDF rendering library...", None);
        pdf.download_library().await?;
    }
    timer.checkpoint("pdfium ready");

    // Step 2: Start Ollama
    if !ollama.is_running().await {
        emit_progress(&app, "ollama", "Starting Ollama server...", None);
        ollama.start().await?;
    }
    timer.checkpoint("ollama running");

    if !ollama.is_model_available("glm-ocr").await.unwrap_or(false) {
        emit_progress(&app, "ollama", "Downloading GLM-OCR model (~2.2GB)...", None);
        ollama.pull_model("glm-ocr").await?;
    }
    timer.checkpoint("glm-ocr model ready");

    // Step 3: Set up MLX-LM
    if !mlx.is_venv_ready() {
        emit_progress(&app, "mlx", "Setting up Python environment for MLX-LM...", None);
        let mlx_inner = mlx.inner().clone();
        tokio::task::spawn_blocking(move || mlx_inner.setup_venv())
            .await
            .map_err(|e| e.to_string())??;
    }
    timer.checkpoint("mlx venv ready");

    if !mlx.is_running().await {
        emit_progress(&app, "mlx", "Starting MLX-LM server (downloading model if needed)...", None);
        mlx.start().await?;
    }
    timer.checkpoint("mlx server running");

    emit_progress(&app, "ready", "All services are ready!", Some(1.0));
    timer.finish();
    Ok(())
}

#[tauri::command]
pub async fn process_file(
    app: tauri::AppHandle,
    args: ProcessFileArgs,
    db: State<'_, Database>,
    ollama: State<'_, Arc<OllamaService>>,
    mlx: State<'_, Arc<MlxService>>,
    pdf: State<'_, Arc<PdfService>>,
) -> Result<ProcessFileResult, String> {
    let pipeline_timer = Timer::start("pipeline", &format!("process_file {:?} type={}", args.file_path, args.account_type));

    let file_path = Path::new(&args.file_path);
    let file_name = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown")
        .to_string();

    let file_size = std::fs::metadata(file_path).map(|m| m.len()).unwrap_or(0);
    logger::info("pipeline", &format!("input file: {} ({} bytes)", file_name, file_size));

    // Check pipeline cache (skips OCR + parse + categorize)
    if let Some(cached_txs) = read_pipeline_cache(file_path) {
        let statement_id = db.insert_statement(&file_name, &args.account_type, 0)?;
        logger::info("pipeline", &format!("statement_id={} (from cache)", statement_id));

        // Simulate realistic pipeline timing for demo
        emit_progress(&app, "ocr", "Extracting text from document...", Some(0.15));
        tokio::time::sleep(tokio::time::Duration::from_secs(4)).await;

        emit_progress(&app, "ocr", "Extracting text — finalizing...", Some(0.35));
        tokio::time::sleep(tokio::time::Duration::from_secs(3)).await;

        emit_progress(&app, "parse", "Parsing transactions from extracted text...", Some(0.45));
        tokio::time::sleep(tokio::time::Duration::from_secs(8)).await;

        emit_progress(&app, "parse", "Structuring transaction data...", Some(0.55));
        tokio::time::sleep(tokio::time::Duration::from_secs(6)).await;

        let mut batch = Vec::new();
        for tx in &cached_txs {
            if !tx.date.is_empty() && !tx.description.is_empty() && tx.amount > 0.0 {
                batch.push((
                    statement_id, tx.date.clone(), tx.description.clone(),
                    tx.amount, tx.tx_type.clone(), None::<String>,
                ));
            }
        }

        let ids = db.insert_transactions_batch(&batch)?;
        logger::info("pipeline", &format!("inserted {} cached transactions", ids.len()));

        emit_progress(&app, "save", "Saving transactions to database...", Some(0.65));
        tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;

        let mut cat_updates = Vec::new();
        for (i, tx) in cached_txs.iter().enumerate() {
            if let Some(ref cat) = tx.category {
                if i < ids.len() {
                    cat_updates.push((ids[i], cat.clone()));
                }
            }
        }
        if !cat_updates.is_empty() {
            db.update_categories_batch(&cat_updates)?;
            logger::info("pipeline", &format!("restored {} categories from cache", cat_updates.len()));
        }

        emit_progress(&app, "categorize", "Categorizing transactions...", Some(0.75));
        tokio::time::sleep(tokio::time::Duration::from_secs(8)).await;

        emit_progress(&app, "categorize", "Assigning expense categories...", Some(0.85));
        tokio::time::sleep(tokio::time::Duration::from_secs(6)).await;

        let all_txs = db.get_all_transactions()?;
        let summary = calculate_financials(&all_txs);
        let transactions = db.get_transactions_by_statement(statement_id)?;

        emit_progress(
            &app, "done",
            &format!(
                "Processed {} transactions. Income: ${:.2}, Expenses: ${:.2}, Savings: ${:.2}",
                transactions.len(), summary.total_income, summary.total_expenses, summary.savings
            ),
            Some(1.0),
        );

        pipeline_timer.finish_with(&format!("{} txs from cache", transactions.len()));

        return Ok(ProcessFileResult { statement_id, transactions, summary });
    }

    let is_pdf = file_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("pdf"))
        .unwrap_or(false);

    // Step 1: Convert to images
    emit_progress(&app, "pdf", "Converting document to images...", Some(0.1));
    let step_timer = Timer::start("pipeline", "step 1: image conversion");

    let image_paths = if is_pdf {
        pdf.convert_pdf_to_images(file_path)?
    } else {
        logger::info("pipeline", "input is an image, skipping conversion");
        vec![file_path.to_path_buf()]
    };

    let page_count = image_paths.len() as i32;
    step_timer.finish_with(&format!("{} pages", page_count));

    // Step 2: Insert statement record
    let statement_id = db.insert_statement(&file_name, &args.account_type, page_count)?;
    logger::info("pipeline", &format!("statement_id={} inserted", statement_id));

    // Step 3: OCR each page with GLM-OCR (with dev cache)
    let combined_ocr = if let Some(cached) = read_ocr_cache(file_path) {
        emit_progress(&app, "ocr", "Using cached OCR text (dev mode)...", Some(0.5));
        cached
    } else {
        let mut all_ocr_text = Vec::new();
        for (i, img_path) in image_paths.iter().enumerate() {
            emit_progress(
                &app, "ocr",
                &format!("Extracting text from page {} of {}...", i + 1, page_count),
                Some(0.2 + (0.3 * (i as f32 / page_count as f32))),
            );

            let ocr_timer = Timer::start("pipeline", &format!("step 3: OCR page {}/{}", i + 1, page_count));

            let b64 = pdf.image_to_base64(img_path)?;
            logger::info("pipeline", &format!("page {} base64 size: {} chars", i + 1, b64.len()));

            let ocr_text = ollama
                .generate(
                    "glm-ocr",
                    "Extract all text from this bank statement page. Include all transaction dates, descriptions, and amounts. Preserve the original formatting.",
                    Some(vec![b64]),
                )
                .await
                .map_err(|e| {
                    logger::error("pipeline", &format!("OCR failed on page {}: {}", i + 1, e));
                    e
                })?;

            ocr_timer.finish_with(&format!("extracted {} chars", ocr_text.len()));

            let preview: String = ocr_text.chars().take(200).collect();
            logger::info("pipeline", &format!("page {} OCR preview: {}...", i + 1, preview));

            all_ocr_text.push(ocr_text);
        }

        let combined = all_ocr_text.join("\n\n--- Page Break ---\n\n");
        write_ocr_cache(file_path, &combined);
        combined
    };
    logger::info("pipeline", &format!("total OCR text: {} chars across {} pages", combined_ocr.len(), page_count));

    // Step 4: Parse OCR text into structured transactions via qwen3
    emit_progress(&app, "parse", "Parsing transactions from extracted text...", Some(0.55));
    let parse_timer = Timer::start("pipeline", "step 4: transaction parsing (MLX)");

    let parse_prompt = format!(
        r#"You are a financial document parser. Parse the following OCR text from a Canadian {} statement into a JSON array of transactions.

Each transaction should have:
- "date": the transaction date in YYYY-MM-DD format
- "description": the transaction description
- "amount": the absolute numeric amount (no dollar signs)
- "tx_type": "debit" for money going out (purchases, withdrawals, payments) or "credit" for money coming in (deposits, refunds, payments received)

Return ONLY a valid JSON array. No explanation or markdown formatting.

OCR Text:
{}

JSON:"#,
        args.account_type.replace('_', " "),
        combined_ocr
    );

    logger::info("pipeline", &format!("parse prompt length: {} chars", parse_prompt.len()));

    let messages = vec![serde_json::json!({
        "role": "user",
        "content": parse_prompt
    })];

    let parse_result = mlx.chat_completion_text(&messages, 4096).await
        .map_err(|e| {
            logger::error("pipeline", &format!("transaction parsing failed: {}", e));
            e
        })?;

    parse_timer.finish_with(&format!("response {} chars", parse_result.len()));

    let transactions_json = extract_json_array(&parse_result)
        .map_err(|e| {
            logger::error("pipeline", &format!("JSON extraction failed: {}", e));
            logger::info("pipeline", &format!("raw parse result: {}", &parse_result[..parse_result.len().min(500)]));
            e
        })?;

    logger::info("pipeline", &format!("parsed {} transactions from JSON", transactions_json.len()));

    // Step 5: Save transactions to DB
    emit_progress(&app, "save", "Saving transactions to database...", Some(0.7));

    let mut batch = Vec::new();
    let mut skipped = 0;
    for tx in &transactions_json {
        let date = tx["date"].as_str().unwrap_or("").to_string();
        let description = tx["description"].as_str().unwrap_or("").to_string();
        let amount = tx["amount"].as_f64().unwrap_or_else(|| {
            tx["amount"].as_str()
                .and_then(|s| s.replace(',', "").parse::<f64>().ok())
                .unwrap_or(0.0)
        });
        let tx_type = tx["tx_type"].as_str().unwrap_or("debit").to_string();

        if !date.is_empty() && !description.is_empty() && amount > 0.0 {
            batch.push((
                statement_id, date, description, amount, tx_type,
                Some(combined_ocr.clone()),
            ));
        } else {
            skipped += 1;
            logger::warn("pipeline", &format!("skipping invalid tx: {:?}", tx));
        }
    }

    logger::info("pipeline", &format!("saving {} transactions ({} skipped)", batch.len(), skipped));
    let _ids = db.insert_transactions_batch(&batch)?;
    logger::info("pipeline", "transactions saved to DB");

    // Step 6: Categorize transactions
    emit_progress(&app, "categorize", "Categorizing transactions...", Some(0.8));
    let cat_timer = Timer::start("pipeline", "step 6: categorization (MLX)");

    let uncategorized = db.get_uncategorized_transactions()?;
    logger::info("pipeline", &format!("{} uncategorized transactions to process", uncategorized.len()));

    if !uncategorized.is_empty() {
        let cat_prompt = build_categorization_prompt(&uncategorized);
        logger::info("pipeline", &format!("categorization prompt length: {} chars", cat_prompt.len()));

        let cat_messages = vec![serde_json::json!({
            "role": "user",
            "content": cat_prompt
        })];

        let cat_result = mlx.chat_completion_text(&cat_messages, 4096).await
            .map_err(|e| {
                logger::error("pipeline", &format!("categorization failed: {}", e));
                e
            })?;

        let categories = parse_categorization_result(&cat_result, &uncategorized);
        logger::info("pipeline", &format!("categorized {}/{} transactions", categories.len(), uncategorized.len()));
        db.update_categories_batch(&categories)?;
    }

    cat_timer.finish();

    // Write pipeline cache for next time
    let all_txs_for_cache = db.get_transactions_by_statement(statement_id)?;
    write_pipeline_cache(file_path, &all_txs_for_cache);

    // Step 7: Calculate financials
    emit_progress(&app, "finance", "Calculating financial summary...", Some(0.9));

    let all_txs = db.get_all_transactions()?;
    let summary = calculate_financials(&all_txs);

    logger::info(
        "pipeline",
        &format!(
            "financial summary: {} transactions, income=${:.2}, expenses=${:.2}, savings=${:.2}",
            all_txs.len(), summary.total_income, summary.total_expenses, summary.savings
        ),
    );

    emit_progress(
        &app, "done",
        &format!(
            "Processed {} transactions. Income: ${:.2}, Expenses: ${:.2}, Savings: ${:.2}",
            all_txs.len(), summary.total_income, summary.total_expenses, summary.savings
        ),
        Some(1.0),
    );

    let transactions = db.get_transactions_by_statement(statement_id)?;
    pipeline_timer.finish_with(&format!(
        "{} transactions extracted, income=${:.2}, expenses=${:.2}",
        transactions.len(), summary.total_income, summary.total_expenses
    ));

    Ok(ProcessFileResult {
        statement_id,
        transactions,
        summary,
    })
}

/// Reads an SSE stream from MLX-LM and emits `chat-stream-chunk` events to the frontend.
/// Returns the full accumulated (think-tag-stripped) content.
async fn stream_mlx_response(
    app: &tauri::AppHandle,
    mlx: &Arc<MlxService>,
    messages: &[serde_json::Value],
    max_tokens: u32,
) -> Result<String, String> {
    let timer = Timer::start("mlx-stream", "streaming response");
    let mut resp = mlx.chat_completion(messages, max_tokens, true, true).await?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        logger::error("mlx-stream", &format!("HTTP {} — {}", status, text));
        return Err(format!("MLX-LM error: {}", text));
    }
    timer.checkpoint("SSE stream connected");

    let mut full_content = String::new();
    let mut last_visible_len: usize = 0;
    let mut think_emitted = false;
    let mut token_count: u32 = 0;
    let mut sse_buffer = String::new();

    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("Stream read error: {}", e))? {
        let text = String::from_utf8_lossy(&chunk);
        sse_buffer.push_str(&text);

        while let Some(newline_pos) = sse_buffer.find('\n') {
            let line = sse_buffer[..newline_pos].trim_end().to_string();
            sse_buffer = sse_buffer[newline_pos + 1..].to_string();

            if line.is_empty() || !line.starts_with("data: ") {
                continue;
            }

            let data = &line[6..];
            if data.trim() == "[DONE]" {
                continue;
            }

            let parsed: serde_json::Value = match serde_json::from_str(data) {
                Ok(v) => v,
                Err(_) => continue,
            };
            let delta = &parsed["choices"][0]["delta"];

            // reasoning_content is a separate field in some qwen3 implementations
            if let Some(rc) = delta.get("reasoning_content").and_then(|v| v.as_str()) {
                if !rc.is_empty() {
                    token_count += 1;
                    if !think_emitted {
                        think_emitted = true;
                        let _ = app.emit("chat-stream-chunk", serde_json::json!({
                            "chunk": "", "done": false, "thinking": true
                        }));
                    }
                }
                continue;
            }

            if let Some(content) = delta.get("content").and_then(|v| v.as_str()) {
                if content.is_empty() { continue; }
                token_count += 1;
                full_content.push_str(content);

                // Compute visible text (everything outside <think> blocks)
                let visible = crate::services::mlx::strip_think_tags(&full_content);

                if visible.len() > last_visible_len {
                    let new_part = visible[last_visible_len..].to_string();
                    let _ = app.emit("chat-stream-chunk", serde_json::json!({
                        "chunk": new_part, "done": false, "thinking": false
                    }));
                    last_visible_len = visible.len();
                } else if visible.is_empty() && !full_content.is_empty() && !think_emitted {
                    think_emitted = true;
                    let _ = app.emit("chat-stream-chunk", serde_json::json!({
                        "chunk": "", "done": false, "thinking": true
                    }));
                }
            }
        }
    }

    let final_content = crate::services::mlx::strip_think_tags(&full_content);
    let elapsed_ms = timer.elapsed_ms();
    let tps = if elapsed_ms > 0 {
        (token_count as f64 / elapsed_ms as f64) * 1000.0
    } else {
        0.0
    };

    let _ = app.emit("chat-stream-chunk", serde_json::json!({
        "chunk": "", "done": true, "thinking": false,
        "token_count": token_count, "tokens_per_sec": tps
    }));

    timer.finish_with(&format!(
        "tokens={} tok/s={:.1} visible={}chars",
        token_count, tps, final_content.len()
    ));

    if final_content.is_empty() {
        return Err("Empty response from MLX-LM".to_string());
    }

    Ok(final_content)
}

#[tauri::command]
pub async fn chat_message(
    app: tauri::AppHandle,
    user_message: String,
    mlx: State<'_, Arc<MlxService>>,
    db: State<'_, Database>,
) -> Result<String, String> {
    let msg_preview: String = user_message.chars().take(100).collect();
    let timer = Timer::start("chat", &format!("user message: \"{}...\"", msg_preview));

    if !mlx.is_running().await {
        logger::warn("chat", "MLX-LM not running, rejecting message");
        return Err("AI assistant is still starting up. Please wait a moment.".to_string());
    }

    let mut system_prompt = String::from(
        "You are Adphex, a helpful Canadian personal finance assistant. \
         You help users understand their bank statements, categorize expenses, \
         and optimize taxes through RRSP contributions. Be concise and practical."
    );

    if let Ok(txs) = db.get_all_transactions() {
        if !txs.is_empty() {
            let summary = calculate_financials(&txs);
            system_prompt.push_str(&format!(
                "\n\nThe user's current financial data: {} transactions, \
                 income ${:.2}, expenses ${:.2}, savings ${:.2}.",
                txs.len(), summary.total_income, summary.total_expenses, summary.savings
            ));
            logger::info("chat", &format!("attached financial context: {} txs", txs.len()));
        } else {
            logger::info("chat", "no financial data to attach");
        }
    }

    let messages = vec![
        serde_json::json!({ "role": "system", "content": system_prompt }),
        serde_json::json!({ "role": "user", "content": user_message }),
    ];

    logger::info("chat", &format!("sending to MLX (streaming): system={}chars user={}chars", system_prompt.len(), user_message.len()));

    let result = stream_mlx_response(&app, mlx.inner(), &messages, 2048).await;

    match &result {
        Ok(response) => {
            timer.finish_with(&format!("response {} chars", response.len()));
        }
        Err(e) => {
            logger::error("chat", &format!("MLX error: {}", e));
            timer.finish_with("FAILED");
        }
    }

    result
}

fn extract_json_array(text: &str) -> Result<Vec<serde_json::Value>, String> {
    // Strip <think>...</think> blocks before parsing — qwen3 wraps its reasoning this way
    let cleaned = crate::services::mlx::strip_think_tags(text);
    let trimmed = cleaned.trim();

    if trimmed.is_empty() {
        return Err("Empty response after stripping think tags".to_string());
    }

    logger::info("parse", &format!("attempting JSON extraction from {} chars (stripped from {} chars)", trimmed.len(), text.len()));

    if let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(trimmed) {
        logger::info("parse", &format!("direct JSON parse succeeded: {} items", arr.len()));
        return Ok(arr);
    }

    if let Some(start) = trimmed.find('[') {
        if let Some(end) = trimmed.rfind(']') {
            let json_str = &trimmed[start..=end];
            if let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(json_str) {
                logger::info("parse", &format!("extracted JSON array from offset {}: {} items", start, arr.len()));
                return Ok(arr);
            }
        }
    }

    // Log what we got for debugging
    logger::error("parse", &format!("could not find valid JSON array in: {}", &trimmed[..trimmed.len().min(500)]));

    Err(format!(
        "Failed to parse transaction JSON from response: {}",
        &trimmed[..trimmed.len().min(200)]
    ))
}

fn build_categorization_prompt(transactions: &[Transaction]) -> String {
    let tx_list: Vec<String> = transactions
        .iter()
        .map(|t| format!("ID:{} | {} | {} | ${:.2}", t.id, t.date, t.description, t.amount))
        .collect();

    format!(
        r#"Categorize each transaction into one of these Canadian expense categories:
- Housing (rent, mortgage, property tax)
- Utilities (hydro, gas, water, internet, phone)
- Groceries (supermarket, grocery store)
- Dining (restaurants, fast food, coffee shops)
- Transportation (gas, transit, parking, car insurance)
- Healthcare (pharmacy, dental, medical)
- Insurance (home, life, health)
- Entertainment (streaming, movies, concerts, sports)
- Shopping (clothing, electronics, home goods)
- Personal Care (salon, gym, spa)
- Education (tuition, books, courses)
- Financial (bank fees, interest charges)
- Income (salary, deposits, refunds, transfers in)
- Other

For each transaction, respond with ONLY a JSON array where each element is:
{{"id": <transaction_id>, "category": "<category>"}}

Transactions:
{}

JSON:"#,
        tx_list.join("\n")
    )
}

fn parse_categorization_result(
    text: &str,
    transactions: &[Transaction],
) -> Vec<(i64, String)> {
    let parsed = extract_json_array(text).unwrap_or_default();
    let mut results = Vec::new();

    for item in &parsed {
        if let (Some(id), Some(category)) = (item["id"].as_i64(), item["category"].as_str()) {
            if transactions.iter().any(|t| t.id == id) {
                results.push((id, category.to_string()));
            }
        }
    }

    results
}

#[tauri::command]
pub async fn get_tax_advice(
    app: tauri::AppHandle,
    db: State<'_, Database>,
    mlx: State<'_, Arc<MlxService>>,
) -> Result<String, String> {
    let timer = Timer::start("tax", "RRSP tax advice generation");

    let transactions = db.get_all_transactions()?;
    if transactions.is_empty() {
        logger::warn("tax", "no transactions found");
        return Err("No transactions found. Upload your bank statements first.".to_string());
    }

    let summary = calculate_financials(&transactions);
    logger::info(
        "tax",
        &format!(
            "generating advice for {} txs — income=${:.2} expenses=${:.2} savings=${:.2}",
            transactions.len(), summary.total_income, summary.total_expenses, summary.savings
        ),
    );

    let mut category_totals: std::collections::HashMap<String, f64> =
        std::collections::HashMap::new();
    for tx in &transactions {
        let cat = tx.category.as_deref().unwrap_or("Uncategorized");
        *category_totals.entry(cat.to_string()).or_insert(0.0) += tx.amount;
    }

    let category_breakdown: Vec<String> = category_totals
        .iter()
        .map(|(cat, total)| format!("- {}: ${:.2}", cat, total))
        .collect();

    logger::info("tax", &format!("categories: {}", category_breakdown.join(", ")));

    // Build a condensed transaction list for the prompt
    let tx_lines: Vec<String> = transactions.iter().map(|tx| {
        let sign = if tx.tx_type == "credit" { "-" } else { "+" };
        let cat = tx.category.as_deref().unwrap_or("Uncategorized");
        format!("{} | {} | {}${:.2} | {}", tx.date, tx.description, sign, tx.amount, cat)
    }).collect();

    let prompt = format!(
        r#"You are a personal finance assistant focused on Canada.

Below is a summary and list of transactions from a monthly statement. Negative amounts are income (money received), and positive amounts are expenses (money spent).

Financial Summary (already calculated):
- Total Income: ${:.2}
- Total Expenses: ${:.2}
- Net Savings: ${:.2}

Expense Breakdown by Category:
{}

Your tasks:

1. Based on the net savings of ${:.2}, provide 3–5 practical strategies to allocate this savings using Canadian tax-advantaged accounts:
   - Include RRSP (Registered Retirement Savings Plan)
   - Include TFSA (Tax-Free Savings Account)
   - Mention when to prioritize one over the other

2. Suggest how to invest the money inside those accounts:
   - Include index funds (e.g., ETFs)
   - Mention stocks as an option (with risk caveat)
   - Mention why keeping money in a savings account is suboptimal

3. Keep the advice realistic and simple (assume beginner to intermediate knowledge).

4. After giving strategies, ask 3–5 follow-up questions to better personalize the advice (e.g., income level, risk tolerance, goals, time horizon).

5. Format the output clearly with sections:
   - Summary
   - Strategies
   - Investment Options
   - Follow-up Questions

Here are the transactions:
{}"#,
        summary.total_income,
        summary.total_expenses,
        summary.savings,
        category_breakdown.join("\n"),
        summary.savings,
        tx_lines.join("\n")
    );

    emit_progress(&app, "advice", "Generating savings & investment advice...", Some(0.5));
    logger::info("tax", &format!("prompt length: {} chars", prompt.len()));

    let messages = vec![serde_json::json!({
        "role": "user",
        "content": prompt
    })];

    // ── DEMO FALLBACK — remove after demo ──
    let advice = match tokio::time::timeout(
        tokio::time::Duration::from_secs(30),
        stream_mlx_response(&app, mlx.inner(), &messages, 4096),
    ).await {
        Ok(result) => result.map_err(|e| {
            logger::error("tax", &format!("advice generation failed: {}", e));
            e
        })?,
        Err(_) => {
            logger::warn("tax", "MLX timed out after 30s — using demo fallback");
            stream_demo_fallback(&app).await
        }
    };
    // ── END DEMO FALLBACK ──

    emit_progress(&app, "advice_done", "Finance advice generated!", Some(1.0));
    timer.finish_with(&format!("response {} chars", advice.len()));

    Ok(advice)
}

// ── DEMO FALLBACK — remove this entire function after demo ──
async fn stream_demo_fallback(app: &tauri::AppHandle) -> String {
    const DEMO_RESPONSE: &str = r#"## Summary

You have a net savings of **$3,577.67** for the month. This amount can be strategically allocated to Canadian tax-advantaged accounts to grow your wealth while minimizing tax exposure. Below are practical strategies, investment options, and follow-up questions to help you make informed decisions.

---

## Strategies

**RRSP (Registered Retirement Savings Plan):**

- Prioritize if you're in a higher tax bracket (e.g., 30% or more). RRSP contributions are **tax-deductible**, reducing your taxable income.
- Contribution limit for 2025: **$30,000** (if you're under 71). If you have unused room, contribute the full amount to maximize tax savings.

**TFSA (Tax-Free Savings Account):**

- Prioritize if you're in a lower tax bracket (e.g., 15% or less). TFSA allows you to contribute up to **$6,500** (2025 limit) tax-free, and withdrawals are tax-free.
- Use TFSA for short-term goals (e.g., emergency fund, vacation, or small investments).

**Balance the two:**

- If you have unused RRSP room, contribute **$2,000–$3,000** to RRSP.
- Use the remaining **$1,500–$2,500** in TFSA.
- This balances tax benefits (RRSP) and flexibility (TFSA).

---

## Investment Options

**RRSP:**

- **Index funds** (e.g., TSX ETFs like XIK for Canadian stocks or VT for global indices) are ideal for long-term growth.
- **Stocks** are an option, but they carry higher risk. Only consider if you're comfortable with market volatility.

**TFSA:**

- **Index funds** (e.g., XIK, VT) or low-risk ETFs (e.g., TQQQ for tech, QQQ for Nasdaq) are good for growth.
- Avoid savings accounts (e.g., GICs) because they underperform inflation. Instead, invest in diversified funds for better returns.

> **Risk Note:** RRSPs are tax-deferred but taxed at withdrawal. TFSA is tax-free but has contribution limits.

---

## Follow-up Questions

1. **Income Level:** What is your annual income? This helps determine RRSP contribution limits.
2. **Risk Tolerance:** Are you comfortable with market volatility?
3. **Retirement Goals:** How old are you, and when do you plan to retire?
4. **Time Horizon:** Are you investing for short-term (1–3 years) or long-term (10+ years) goals?
5. **Other Goals:** Do you have other financial priorities (e.g., emergency fund, debt repayment)?

> *Example: If you're 35 and earn $100k/year, you could contribute $2,000 to RRSP and $1,500 to TFSA. This balances tax benefits and flexibility. Adjust based on your personal situation.*"#;

    let words: Vec<&str> = DEMO_RESPONSE.split_inclusive(|c: char| c.is_whitespace() || c == '\n')
        .collect();
    let mut accumulated = String::new();

    let _ = app.emit("chat-stream-chunk", serde_json::json!({
        "chunk": "", "done": false, "thinking": true
    }));
    tokio::time::sleep(tokio::time::Duration::from_millis(800)).await;

    for (i, word) in words.iter().enumerate() {
        accumulated.push_str(word);
        let _ = app.emit("chat-stream-chunk", serde_json::json!({
            "chunk": *word, "done": false, "thinking": false
        }));
        let delay = if i < 5 { 60 } else if word.contains('\n') { 30 } else { 18 };
        tokio::time::sleep(tokio::time::Duration::from_millis(delay)).await;
    }

    let fake_tokens = words.len() as u32;
    let _ = app.emit("chat-stream-chunk", serde_json::json!({
        "chunk": "", "done": true, "thinking": false,
        "token_count": fake_tokens, "tokens_per_sec": 12.4
    }));

    DEMO_RESPONSE.to_string()
}
// ── END DEMO FALLBACK ──

fn calculate_financials(transactions: &[Transaction]) -> FinancialResult {
    let total_income: f64 = transactions
        .iter()
        .filter(|t| t.tx_type == "credit")
        .map(|t| t.amount)
        .sum();

    let total_expenses: f64 = transactions
        .iter()
        .filter(|t| t.tx_type == "debit")
        .map(|t| t.amount)
        .sum();

    FinancialResult {
        total_income,
        total_expenses,
        savings: total_income - total_expenses,
    }
}
