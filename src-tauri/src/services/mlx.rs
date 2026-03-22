use std::error::Error;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::Mutex;

use super::logger::{self, Timer};

const MLX_HOST: &str = "127.0.0.1";
const MLX_PORT: u16 = 8079;
const MLX_MODEL: &str = "mlx-community/Qwen3-4B-4bit";

/// Strips `<think>...</think>` blocks from qwen3 model output.
/// Handles multiple blocks and unclosed tags (removes from `<think>` to end).
pub fn strip_think_tags(text: &str) -> String {
    let mut result = text.to_string();
    while let Some(start) = result.find("<think>") {
        if let Some(end_offset) = result[start..].find("</think>") {
            let end_pos = start + end_offset + "</think>".len();
            result = format!("{}{}", &result[..start], &result[end_pos..]);
        } else {
            result = result[..start].to_string();
            break;
        }
    }
    result.trim().to_string()
}

pub struct MlxService {
    process: Mutex<Option<Child>>,
    app_data_dir: PathBuf,
}

impl MlxService {
    pub fn new(app_data_dir: &PathBuf) -> Self {
        Self {
            process: Mutex::new(None),
            app_data_dir: app_data_dir.clone(),
        }
    }

    fn venv_dir(&self) -> PathBuf {
        self.app_data_dir.join("mlx-env")
    }

    fn venv_python(&self) -> PathBuf {
        self.venv_dir().join("bin").join("python3")
    }

    fn log_dir(&self) -> PathBuf {
        self.app_data_dir.join("logs")
    }

    pub fn base_url(&self) -> String {
        format!("http://{}:{}", MLX_HOST, MLX_PORT)
    }

    pub fn is_venv_ready(&self) -> bool {
        let python = self.venv_python();
        if !python.exists() {
            logger::info("mlx", "venv python not found");
            return false;
        }
        let ready = Command::new(&python)
            .args(["-c", "import mlx_lm"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        logger::info("mlx", &format!("venv ready: {}", ready));
        ready
    }

    pub fn setup_venv(&self) -> Result<(), String> {
        let timer = Timer::start("mlx", "venv setup");
        let venv_dir = self.venv_dir();
        std::fs::create_dir_all(&self.app_data_dir).map_err(|e| e.to_string())?;

        if !venv_dir.exists() {
            logger::info("mlx", "creating new venv");
            let output = Command::new("python3")
                .args(["-m", "venv", venv_dir.to_str().unwrap()])
                .output()
                .map_err(|e| format!("Failed to create venv: {}", e))?;

            if !output.status.success() {
                let err = String::from_utf8_lossy(&output.stderr);
                logger::error("mlx", &format!("venv creation failed: {}", err));
                return Err(format!("Failed to create venv: {}", err));
            }
            timer.checkpoint("venv created");
        } else {
            timer.checkpoint("venv already exists");
        }

        let python = self.venv_python();
        logger::info("mlx", "upgrading pip");
        let output = Command::new(&python)
            .args(["-m", "pip", "install", "--upgrade", "pip"])
            .output()
            .map_err(|e| format!("Failed to upgrade pip: {}", e))?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            logger::error("mlx", &format!("pip upgrade failed: {}", err));
            return Err(format!("Failed to upgrade pip: {}", err));
        }
        timer.checkpoint("pip upgraded");

        logger::info("mlx", "installing mlx-lm");
        let output = Command::new(&python)
            .args(["-m", "pip", "install", "mlx-lm"])
            .output()
            .map_err(|e| format!("Failed to install mlx-lm: {}", e))?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            logger::error("mlx", &format!("mlx-lm install failed: {}", err));
            return Err(format!("Failed to install mlx-lm: {}", err));
        }

        timer.finish();
        Ok(())
    }

    pub async fn is_running(&self) -> bool {
        let client = reqwest::Client::new();
        client
            .get(format!("{}/v1/models", self.base_url()))
            .timeout(std::time::Duration::from_secs(2))
            .send()
            .await
            .map(|r| r.status().is_success())
            .unwrap_or(false)
    }

    pub async fn start(&self) -> Result<(), String> {
        if self.is_running().await {
            logger::info("mlx", &format!("already running on port {}", MLX_PORT));
            return Ok(());
        }

        let python = self.venv_python();
        if !python.exists() {
            return Err("MLX-LM venv not set up. Setup required.".to_string());
        }

        let timer = Timer::start("mlx", &format!("server start (model: {})", MLX_MODEL));

        let log_dir = self.log_dir();
        std::fs::create_dir_all(&log_dir).map_err(|e| e.to_string())?;

        let stdout_log = std::fs::File::create(log_dir.join("mlx-stdout.log"))
            .map_err(|e| format!("Failed to create log file: {}", e))?;
        let stderr_log = std::fs::File::create(log_dir.join("mlx-stderr.log"))
            .map_err(|e| format!("Failed to create log file: {}", e))?;

        let child = Command::new(&python)
            .args([
                "-m", "mlx_lm.server",
                "--model", MLX_MODEL,
                "--host", MLX_HOST,
                "--port", &MLX_PORT.to_string(),
            ])
            .stdout(stdout_log)
            .stderr(stderr_log)
            .spawn()
            .map_err(|e| format!("Failed to start MLX-LM server: {}", e))?;

        logger::info("mlx", &format!("spawned process pid={}", child.id()));

        {
            let mut proc = self.process.lock().map_err(|e| e.to_string())?;
            *proc = Some(child);
        }

        for i in 0..120 {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            if self.is_running().await {
                timer.finish_with(&format!("ready after {}s", i + 1));
                return Ok(());
            }
            {
                let mut p = self.process.lock().map_err(|e| e.to_string())?;
                if let Some(ref mut child) = *p {
                    if let Ok(Some(status)) = child.try_wait() {
                        logger::error("mlx", &format!("process exited prematurely: {}", status));
                        return Err(format!("MLX-LM server exited with status: {}", status));
                    }
                }
            }
            if i > 0 && i % 15 == 0 {
                timer.checkpoint(&format!("still waiting ({}s elapsed)", i));
            }
        }

        logger::error("mlx", "server failed to start within 120s");
        Err("MLX-LM server failed to start within 120 seconds".to_string())
    }

    pub fn stop(&self) {
        let mut proc = self.process.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref mut child) = *proc {
            logger::info("mlx", &format!("killing process pid={}", child.id()));
            let _ = child.kill();
            let _ = child.wait();
        }
        *proc = None;
    }

    /// `think`: if true, sends thinking_budget=512 so the model reasons before
    /// answering (good for chat). If false, appends `/no_think` to the last user
    /// message — qwen3's prompt-level instruction to skip chain-of-thought and
    /// output directly.
    pub async fn chat_completion(
        &self,
        messages: &[serde_json::Value],
        max_tokens: u32,
        stream: bool,
        think: bool,
    ) -> Result<reqwest::Response, String> {
        // When thinking is disabled, append /no_think to the last user message.
        // This is the only reliable way to disable qwen3 thinking — the
        // chat_template_kwargs thinking_budget param is ignored by some MLX-LM versions.
        let final_messages = if !think {
            let mut msgs = messages.to_vec();
            for msg in msgs.iter_mut().rev() {
                if msg.get("role").and_then(|r| r.as_str()) == Some("user") {
                    if let Some(content) = msg.get("content").and_then(|c| c.as_str()) {
                        msg["content"] = serde_json::Value::String(
                            format!("{} /no_think", content)
                        );
                    }
                    break;
                }
            }
            msgs
        } else {
            messages.to_vec()
        };

        let msg_count = final_messages.len();
        let total_chars: usize = final_messages.iter()
            .filter_map(|m| m.get("content").and_then(|c| c.as_str()))
            .map(|s| s.len())
            .sum();
        let thinking_budget = if think { 512 } else { 0 };
        logger::info(
            "mlx",
            &format!(
                "chat_completion request: messages={} input_chars={} max_tokens={} stream={} think={} no_think_tag={}",
                msg_count, total_chars, max_tokens, stream, think, !think
            ),
        );

        let client = reqwest::Client::new();
        let body = serde_json::json!({
            "model": MLX_MODEL,
            "messages": final_messages,
            "max_tokens": max_tokens,
            "stream": stream,
            "chat_template_kwargs": { "thinking_budget": thinking_budget }
        });

        let result = client
            .post(format!("{}/v1/chat/completions", self.base_url()))
            .json(&body)
            .timeout(std::time::Duration::from_secs(300))
            .send()
            .await;

        match result {
            Ok(resp) => Ok(resp),
            Err(e) => {
                // Log detailed error chain for debugging
                let is_timeout = e.is_timeout();
                let is_connect = e.is_connect();
                let is_request = e.is_request();
                let source = e.source().map(|s| format!("{}", s)).unwrap_or_default();
                logger::error("mlx", &format!(
                    "request failed: {} | timeout={} connect={} request={} source=[{}]",
                    e, is_timeout, is_connect, is_request, source
                ));

                // Check if the server is still alive
                let still_alive = self.is_running().await;
                logger::error("mlx", &format!("server still alive after failure: {}", still_alive));

                // Dump recent MLX-LM stderr for crash diagnostics
                self.log_server_stderr();

                if !still_alive {
                    Err(format!(
                        "MLX-LM server crashed during request. Check logs at {:?}. Error: {}",
                        self.log_dir().join("mlx-stderr.log"), e
                    ))
                } else if is_timeout {
                    Err(format!("MLX-LM request timed out after 300s: {}", e))
                } else {
                    Err(format!("MLX-LM request failed: {}", e))
                }
            }
        }
    }

    /// Reads the last 50 lines of mlx-stderr.log and writes them to the app log.
    fn log_server_stderr(&self) {
        let stderr_path = self.log_dir().join("mlx-stderr.log");
        if let Ok(content) = std::fs::read_to_string(&stderr_path) {
            let lines: Vec<&str> = content.lines().collect();
            let start = if lines.len() > 50 { lines.len() - 50 } else { 0 };
            let tail = lines[start..].join("\n");
            logger::error("mlx", &format!("--- mlx-stderr.log (last {} lines) ---\n{}\n--- end ---", lines.len() - start, tail));
        }
    }

    /// Non-streaming completion with thinking disabled — ideal for structured
    /// output like JSON parsing and categorization.
    pub async fn chat_completion_text(
        &self,
        messages: &[serde_json::Value],
        max_tokens: u32,
    ) -> Result<String, String> {
        let timer = Timer::start("mlx", "chat_completion_text");

        // Verify server is up before sending (catches stale crashes from prior requests)
        if !self.is_running().await {
            logger::error("mlx", "server is not running before chat_completion_text, attempting restart");
            self.log_server_stderr();
            self.start().await?;
        }

        let resp = self.chat_completion(messages, max_tokens, false, false).await?;
        timer.checkpoint("HTTP response received");

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            logger::error("mlx", &format!("HTTP {} — {}", status, text));
            return Err(format!("MLX-LM error: {}", text));
        }

        let body: serde_json::Value = resp.json().await
            .map_err(|e| format!("Failed to parse MLX-LM response: {}", e))?;

        // Extract usage stats
        let usage = &body["usage"];
        let prompt_tokens = usage["prompt_tokens"].as_u64().unwrap_or(0);
        let completion_tokens = usage["completion_tokens"].as_u64().unwrap_or(0);
        let elapsed_ms = timer.elapsed_ms();
        let tokens_per_sec = if elapsed_ms > 0 {
            (completion_tokens as f64 / elapsed_ms as f64) * 1000.0
        } else {
            0.0
        };

        let raw_content = body["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or("");

        let content = strip_think_tags(raw_content);
        if raw_content.len() != content.len() {
            logger::info("mlx", &format!(
                "stripped think tags: {}chars raw → {}chars clean",
                raw_content.len(), content.len()
            ));
        }

        if !content.is_empty() {
            timer.finish_with(&format!(
                "prompt_tok={} completion_tok={} tok/s={:.1} response_len={}chars",
                prompt_tokens, completion_tokens, tokens_per_sec, content.len()
            ));
            return Ok(content);
        }

        // Fallback: use reasoning_content with <think> tags stripped
        if let Some(reasoning) = body["choices"][0]["message"]["reasoning_content"].as_str() {
            let stripped = strip_think_tags(reasoning);
            if !stripped.is_empty() {
                timer.finish_with(&format!(
                    "used reasoning_content fallback — prompt_tok={} completion_tok={} tok/s={:.1} len={}chars",
                    prompt_tokens, completion_tokens, tokens_per_sec, stripped.len()
                ));
                return Ok(stripped);
            }
        }

        logger::error("mlx", &format!("empty response body: {}", body));
        Err("Empty response from MLX-LM".to_string())
    }
}

impl Drop for MlxService {
    fn drop(&mut self) {
        self.stop();
    }
}
