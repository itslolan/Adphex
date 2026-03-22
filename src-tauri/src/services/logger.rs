use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

static LOGGER: std::sync::OnceLock<AppLogger> = std::sync::OnceLock::new();

pub struct AppLogger {
    log_path: PathBuf,
    lock: Mutex<()>,
}

impl AppLogger {
    pub fn init(app_data_dir: &PathBuf) {
        let log_dir = app_data_dir.join("logs");
        let _ = fs::create_dir_all(&log_dir);
        let log_path = log_dir.join("adphex.log");

        // Rotate if > 5MB
        if let Ok(meta) = fs::metadata(&log_path) {
            if meta.len() > 5_000_000 {
                let backup = log_dir.join("adphex.log.1");
                let _ = fs::rename(&log_path, &backup);
            }
        }

        let _ = LOGGER.set(AppLogger {
            log_path,
            lock: Mutex::new(()),
        });
    }

    fn write(&self, level: &str, module: &str, message: &str) {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let timestamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let line = format!("[{}] {} [{}] {}\n", timestamp, level, module, message);

        // Always print to stderr for dev console
        eprint!("{}", line);

        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log_path)
        {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

pub fn info(module: &str, message: &str) {
    if let Some(logger) = LOGGER.get() {
        logger.write("INFO", module, message);
    } else {
        eprintln!("[INFO] [{}] {}", module, message);
    }
}

pub fn warn(module: &str, message: &str) {
    if let Some(logger) = LOGGER.get() {
        logger.write("WARN", module, message);
    } else {
        eprintln!("[WARN] [{}] {}", module, message);
    }
}

pub fn error(module: &str, message: &str) {
    if let Some(logger) = LOGGER.get() {
        logger.write("ERROR", module, message);
    } else {
        eprintln!("[ERROR] [{}] {}", module, message);
    }
}

/// Measures elapsed time from creation. Call `.finish(msg)` to log the duration.
pub struct Timer {
    start: Instant,
    module: String,
    label: String,
}

impl Timer {
    pub fn start(module: &str, label: &str) -> Self {
        info(module, &format!("{} started", label));
        Self {
            start: Instant::now(),
            module: module.to_string(),
            label: label.to_string(),
        }
    }

    pub fn elapsed_ms(&self) -> u128 {
        self.start.elapsed().as_millis()
    }

    pub fn checkpoint(&self, detail: &str) {
        info(
            &self.module,
            &format!("{} — {} ({}ms elapsed)", self.label, detail, self.elapsed_ms()),
        );
    }

    pub fn finish(self) -> u128 {
        let ms = self.elapsed_ms();
        info(
            &self.module,
            &format!("{} completed in {}ms", self.label, ms),
        );
        ms
    }

    pub fn finish_with(self, detail: &str) -> u128 {
        let ms = self.elapsed_ms();
        info(
            &self.module,
            &format!("{} completed in {}ms — {}", self.label, ms, detail),
        );
        ms
    }
}
