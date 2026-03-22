use pdfium_render::prelude::*;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::logger::{self, Timer};

const PDFIUM_TGZ_URL: &str = "https://github.com/bblanchon/pdfium-binaries/releases/latest/download/pdfium-mac-arm64.tgz";

pub struct PdfService {
    app_data_dir: PathBuf,
}

impl PdfService {
    pub fn new(app_data_dir: &PathBuf) -> Self {
        Self {
            app_data_dir: app_data_dir.clone(),
        }
    }

    fn lib_path(&self) -> PathBuf {
        self.app_data_dir.join("lib").join("libpdfium.dylib")
    }

    pub fn is_library_available(&self) -> bool {
        let available = self.lib_path().exists();
        logger::info("pdf", &format!("pdfium library available: {}", available));
        available
    }

    pub async fn download_library(&self) -> Result<(), String> {
        let timer = Timer::start("pdf", "pdfium download");
        let lib_dir = self.app_data_dir.join("lib");
        std::fs::create_dir_all(&lib_dir).map_err(|e| e.to_string())?;

        let lib_path = self.lib_path();

        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::limited(10))
            .build()
            .map_err(|e| format!("Failed to create HTTP client: {}", e))?;

        logger::info("pdf", &format!("downloading from {}", PDFIUM_TGZ_URL));
        let response = client.get(PDFIUM_TGZ_URL).send().await
            .map_err(|e| format!("Failed to download pdfium: {}", e))?;

        if !response.status().is_success() {
            logger::error("pdf", &format!("download failed: HTTP {}", response.status()));
            return Err(format!("Failed to download pdfium: HTTP {}", response.status()));
        }

        let bytes = response.bytes().await
            .map_err(|e| format!("Failed to read pdfium archive: {}", e))?;

        timer.checkpoint(&format!("downloaded {} bytes", bytes.len()));

        let tgz_path = lib_dir.join("pdfium-mac-arm64.tgz");
        let mut file = std::fs::File::create(&tgz_path)
            .map_err(|e| format!("Failed to create temp archive: {}", e))?;
        file.write_all(&bytes)
            .map_err(|e| format!("Failed to write temp archive: {}", e))?;

        let extract_dir = lib_dir.join("pdfium-extract");
        std::fs::create_dir_all(&extract_dir).map_err(|e| e.to_string())?;

        logger::info("pdf", "extracting archive with tar");
        let output = Command::new("tar")
            .args(["xzf", tgz_path.to_str().unwrap(), "-C", extract_dir.to_str().unwrap()])
            .output()
            .map_err(|e| format!("Failed to extract pdfium archive: {}", e))?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            logger::error("pdf", &format!("tar extraction failed: {}", err));
            return Err(format!("Failed to extract pdfium: {}", err));
        }

        let extracted_dylib = extract_dir.join("lib").join("libpdfium.dylib");
        if extracted_dylib.exists() {
            std::fs::copy(&extracted_dylib, &lib_path)
                .map_err(|e| format!("Failed to copy libpdfium.dylib: {}", e))?;
        } else {
            let alt_path = extract_dir.join("libpdfium.dylib");
            if alt_path.exists() {
                std::fs::copy(&alt_path, &lib_path)
                    .map_err(|e| format!("Failed to copy libpdfium.dylib: {}", e))?;
            } else {
                logger::error("pdf", "libpdfium.dylib not found in archive");
                return Err("libpdfium.dylib not found in downloaded archive".to_string());
            }
        }

        let _ = std::fs::remove_file(&tgz_path);
        let _ = std::fs::remove_dir_all(&extract_dir);

        timer.finish();
        Ok(())
    }

    pub fn convert_pdf_to_images(&self, pdf_path: &Path) -> Result<Vec<PathBuf>, String> {
        let timer = Timer::start("pdf", &format!("convert {:?}", pdf_path.file_name().unwrap_or_default()));

        let lib_path = self.lib_path();
        if !lib_path.exists() {
            return Err("pdfium library not available. Download required.".to_string());
        }

        let pdfium = Pdfium::new(
            Pdfium::bind_to_library(lib_path.to_str().unwrap())
                .map_err(|e| format!("Failed to load pdfium: {}", e))?,
        );

        let document = pdfium
            .load_pdf_from_file(pdf_path.to_str().unwrap(), None)
            .map_err(|e| format!("Failed to load PDF: {}", e))?;

        let page_count = document.pages().len();
        logger::info("pdf", &format!("loaded PDF with {} pages", page_count));

        let temp_dir = self.app_data_dir.join("temp");
        std::fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;

        let stem = pdf_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("document");

        // 150 DPI (8.5x11") — keeps vision token count within glm-ocr's context window
        // while remaining sharp enough for OCR. 300 DPI produces ~6k tokens which
        // exceeds the default 4096 context and crashes MRoPE truncation.
        let render_config = PdfRenderConfig::new()
            .set_target_width(1275)
            .set_maximum_height(1650);

        let mut image_paths = Vec::new();

        for (i, page) in document.pages().iter().enumerate() {
            let page_timer = std::time::Instant::now();
            let bitmap = page
                .render_with_config(&render_config)
                .map_err(|e| format!("Failed to render page {}: {}", i + 1, e))?;

            let image = bitmap.as_image();
            let image_path = temp_dir.join(format!("{}_page_{}.png", stem, i + 1));
            image.save(&image_path)
                .map_err(|e| format!("Failed to save page {} image: {}", i + 1, e))?;

            let file_size = std::fs::metadata(&image_path).map(|m| m.len()).unwrap_or(0);
            logger::info(
                "pdf",
                &format!(
                    "page {}/{} rendered in {}ms — {}x{} — {} bytes",
                    i + 1, page_count, page_timer.elapsed().as_millis(),
                    image.width(), image.height(), file_size
                ),
            );

            image_paths.push(image_path);
        }

        timer.finish_with(&format!("{} pages rendered", page_count));
        Ok(image_paths)
    }

    pub fn image_to_base64(&self, image_path: &Path) -> Result<String, String> {
        let bytes = std::fs::read(image_path).map_err(|e| e.to_string())?;
        let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &bytes);
        logger::info(
            "pdf",
            &format!(
                "base64 encoded {:?} — input={}bytes output={}chars",
                image_path.file_name().unwrap_or_default(),
                bytes.len(),
                b64.len()
            ),
        );
        Ok(b64)
    }

    pub fn page_count(&self, pdf_path: &Path) -> Result<usize, String> {
        let lib_path = self.lib_path();
        if !lib_path.exists() {
            return Err("pdfium library not available".to_string());
        }

        let pdfium = Pdfium::new(
            Pdfium::bind_to_library(lib_path.to_str().unwrap())
                .map_err(|e| format!("Failed to load pdfium: {}", e))?,
        );

        let document = pdfium
            .load_pdf_from_file(pdf_path.to_str().unwrap(), None)
            .map_err(|e| format!("Failed to load PDF: {}", e))?;

        let count = document.pages().len() as usize;
        logger::info("pdf", &format!("{:?}: {} pages", pdf_path.file_name().unwrap_or_default(), count));
        Ok(count)
    }
}
