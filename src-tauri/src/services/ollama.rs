use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::Mutex;
use std::io::Write;

use super::logger::{self, Timer};

const OLLAMA_HOST: &str = "127.0.0.1";
const OLLAMA_PORT: u16 = 11434;
const OLLAMA_DOWNLOAD_URL: &str =
    "https://github.com/ollama/ollama/releases/latest/download/ollama-darwin";

pub struct OllamaService {
    process: Mutex<Option<Child>>,
    app_data_dir: PathBuf,
    using_external: Mutex<bool>,
}

impl OllamaService {
    pub fn new(app_data_dir: &PathBuf) -> Self {
        Self {
            process: Mutex::new(None),
            app_data_dir: app_data_dir.clone(),
            using_external: Mutex::new(false),
        }
    }

    fn binary_path(&self) -> PathBuf {
        self.app_data_dir.join("bin").join("ollama")
    }

    fn log_dir(&self) -> PathBuf {
        self.app_data_dir.join("logs")
    }

    pub fn base_url(&self) -> String {
        format!("http://{}:{}", OLLAMA_HOST, OLLAMA_PORT)
    }

    pub fn is_binary_downloaded(&self) -> bool {
        self.binary_path().exists()
    }

    pub async fn is_running(&self) -> bool {
        let client = reqwest::Client::new();
        client
            .get(format!("{}/api/version", self.base_url()))
            .timeout(std::time::Duration::from_secs(2))
            .send()
            .await
            .is_ok()
    }

    pub async fn download_binary(&self) -> Result<(), String> {
        let timer = Timer::start("ollama", "binary download");
        let bin_dir = self.app_data_dir.join("bin");
        std::fs::create_dir_all(&bin_dir).map_err(|e| e.to_string())?;

        let binary_path = self.binary_path();
        let client = reqwest::Client::new();
        let response = client
            .get(OLLAMA_DOWNLOAD_URL)
            .send()
            .await
            .map_err(|e| format!("Failed to download Ollama: {}", e))?;

        if !response.status().is_success() {
            logger::error("ollama", &format!("Download failed: HTTP {}", response.status()));
            return Err(format!("Failed to download Ollama: HTTP {}", response.status()));
        }

        let bytes = response.bytes().await
            .map_err(|e| format!("Failed to read Ollama binary: {}", e))?;

        timer.checkpoint(&format!("downloaded {} bytes", bytes.len()));

        let mut file = std::fs::File::create(&binary_path)
            .map_err(|e| format!("Failed to create binary file: {}", e))?;
        file.write_all(&bytes)
            .map_err(|e| format!("Failed to write binary: {}", e))?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&binary_path, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| format!("Failed to set binary permissions: {}", e))?;
        }

        timer.finish();
        Ok(())
    }

    fn find_ollama_binary(&self) -> Option<PathBuf> {
        let app_binary = self.binary_path();
        if app_binary.exists() {
            logger::info("ollama", &format!("found app binary at {:?}", app_binary));
            return Some(app_binary);
        }

        if let Ok(output) = Command::new("which").arg("ollama").output() {
            if output.status.success() {
                let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !path_str.is_empty() {
                    logger::info("ollama", &format!("found system binary at {}", path_str));
                    return Some(PathBuf::from(path_str));
                }
            }
        }

        logger::warn("ollama", "no ollama binary found");
        None
    }

    pub async fn start(&self) -> Result<(), String> {
        if self.is_running().await {
            let mut using_ext = self.using_external.lock().map_err(|e| e.to_string())?;
            *using_ext = true;
            logger::info("ollama", &format!("reusing existing instance on port {}", OLLAMA_PORT));
            return Ok(());
        }

        let binary_path = self.find_ollama_binary().ok_or_else(|| {
            "Ollama not found. Please install Ollama from https://ollama.com".to_string()
        })?;

        let timer = Timer::start("ollama", &format!("server start (binary: {:?})", binary_path));

        let log_dir = self.log_dir();
        std::fs::create_dir_all(&log_dir).map_err(|e| e.to_string())?;

        let stdout_log = std::fs::File::create(log_dir.join("ollama-stdout.log"))
            .map_err(|e| format!("Failed to create log file: {}", e))?;
        let stderr_log = std::fs::File::create(log_dir.join("ollama-stderr.log"))
            .map_err(|e| format!("Failed to create log file: {}", e))?;

        let child = Command::new(&binary_path)
            .arg("serve")
            .env("OLLAMA_HOST", format!("{}:{}", OLLAMA_HOST, OLLAMA_PORT))
            .stdout(stdout_log)
            .stderr(stderr_log)
            .spawn()
            .map_err(|e| format!("Failed to start Ollama: {}", e))?;

        logger::info("ollama", &format!("spawned process pid={}", child.id()));

        {
            let mut proc = self.process.lock().map_err(|e| e.to_string())?;
            *proc = Some(child);
        }

        for i in 0..30 {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            if self.is_running().await {
                timer.finish_with(&format!("ready after {}s", i + 1));
                return Ok(());
            }
        }

        logger::error("ollama", "server failed to start within 30s");
        Err("Ollama failed to start within 30 seconds".to_string())
    }

    pub fn stop(&self) {
        let using_ext = self.using_external.lock().unwrap_or_else(|e| e.into_inner());
        if *using_ext {
            logger::info("ollama", "skipping stop — using external instance");
            return;
        }

        let mut proc = self.process.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref mut child) = *proc {
            logger::info("ollama", &format!("killing process pid={}", child.id()));
            let _ = child.kill();
            let _ = child.wait();
        }
        *proc = None;
    }

    pub async fn is_model_available(&self, model: &str) -> Result<bool, String> {
        let client = reqwest::Client::new();
        let resp = client
            .get(format!("{}/api/tags", self.base_url()))
            .send()
            .await
            .map_err(|e| format!("Failed to list models: {}", e))?;

        let body: serde_json::Value = resp.json().await
            .map_err(|e| format!("Failed to parse model list: {}", e))?;

        if let Some(models) = body.get("models").and_then(|m| m.as_array()) {
            let names: Vec<&str> = models.iter()
                .filter_map(|m| m.get("name").and_then(|n| n.as_str()))
                .collect();
            logger::info("ollama", &format!("available models: {:?}", names));
            return Ok(names.iter().any(|n| n.starts_with(model)));
        }

        Ok(false)
    }

    pub async fn pull_model(&self, model: &str) -> Result<(), String> {
        let timer = Timer::start("ollama", &format!("model pull '{}'", model));
        let client = reqwest::Client::new();
        let resp = client
            .post(format!("{}/api/pull", self.base_url()))
            .json(&serde_json::json!({ "name": model, "stream": false }))
            .timeout(std::time::Duration::from_secs(600))
            .send()
            .await
            .map_err(|e| format!("Failed to pull model: {}", e))?;

        if !resp.status().is_success() {
            let text = resp.text().await.unwrap_or_default();
            logger::error("ollama", &format!("pull failed: {}", text));
            return Err(format!("Failed to pull model: {}", text));
        }

        timer.finish();
        Ok(())
    }

    pub async fn generate(
        &self,
        model: &str,
        prompt: &str,
        images: Option<Vec<String>>,
    ) -> Result<String, String> {
        let has_images = images.as_ref().map(|v| v.len()).unwrap_or(0);
        let prompt_preview = if prompt.len() > 80 { &prompt[..80] } else { prompt };
        let timer = Timer::start(
            "ollama",
            &format!("generate model={} images={} prompt=\"{}...\"", model, has_images, prompt_preview),
        );

        let client = reqwest::Client::new();
        let mut body = serde_json::json!({
            "model": model,
            "prompt": prompt,
            "stream": false,
            "options": {
                "num_predict": 8192,
                "num_ctx": 16384
            }
        });

        if let Some(imgs) = &images {
            body["images"] = serde_json::json!(imgs);
            logger::info("ollama", &format!(
                "vision request: {} images, total base64 size={}chars, num_ctx=16384",
                imgs.len(), imgs.iter().map(|s| s.len()).sum::<usize>()
            ));
        }

        let resp = client
            .post(format!("{}/api/generate", self.base_url()))
            .json(&body)
            .timeout(std::time::Duration::from_secs(300))
            .send()
            .await
            .map_err(|e| {
                logger::error("ollama", &format!("generate request failed: {}", e));
                format!("Ollama generate failed: {}", e)
            })?;

        if !resp.status().is_success() {
            let text = resp.text().await.unwrap_or_default();
            logger::error("ollama", &format!("generate error: {}", text));
            return Err(format!("Ollama generate error: {}", text));
        }

        let result: serde_json::Value = resp.json().await
            .map_err(|e| format!("Failed to parse Ollama response: {}", e))?;

        // Extract performance metrics from Ollama response
        let eval_count = result.get("eval_count").and_then(|v| v.as_u64()).unwrap_or(0);
        let eval_duration_ns = result.get("eval_duration").and_then(|v| v.as_u64()).unwrap_or(1);
        let total_duration_ns = result.get("total_duration").and_then(|v| v.as_u64()).unwrap_or(0);
        let tokens_per_sec = if eval_duration_ns > 0 {
            (eval_count as f64 / eval_duration_ns as f64) * 1_000_000_000.0
        } else {
            0.0
        };

        let response_text = result.get("response").and_then(|r| r.as_str()).unwrap_or("");

        timer.finish_with(&format!(
            "tokens={} tok/s={:.1} total_dur={}ms response_len={}chars",
            eval_count, tokens_per_sec, total_duration_ns / 1_000_000, response_text.len()
        ));

        if response_text.is_empty() {
            logger::warn("ollama", "empty response from generate");
            return Err("No response field in Ollama output".to_string());
        }

        Ok(response_text.to_string())
    }
}

impl Drop for OllamaService {
    fn drop(&mut self) {
        self.stop();
    }
}
