mod commands;
mod models;
mod services;

use services::database::Database;
use services::mlx::MlxService;
use services::ollama::OllamaService;
use services::pdf::PdfService;
use std::sync::Arc;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app_data_dir = dirs::data_dir()
        .expect("could not resolve app data directory")
        .join("com.adphex.app");

    services::logger::AppLogger::init(&app_data_dir);
    services::logger::info("app", &format!("Adphex starting — data dir: {:?}", app_data_dir));

    let db = Database::new(&app_data_dir).expect("failed to initialize database");
    let ollama = Arc::new(OllamaService::new(&app_data_dir));
    let mlx = Arc::new(MlxService::new(&app_data_dir));
    let pdf = Arc::new(PdfService::new(&app_data_dir));

    let ollama_cleanup = ollama.clone();
    let mlx_cleanup = mlx.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .manage(db)
        .manage(ollama)
        .manage(mlx)
        .manage(pdf)
        .invoke_handler(tauri::generate_handler![
            commands::db::get_transactions,
            commands::db::get_statements,
            commands::db::get_financial_summaries,
            commands::db::get_logs,
            commands::db::get_log_path,
            commands::upload::process_file,
            commands::upload::setup_services,
            commands::upload::check_services_status,
            commands::upload::get_tax_advice,
            commands::upload::chat_message,
        ])
        .on_window_event(move |_window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                ollama_cleanup.stop();
                mlx_cleanup.stop();
            }
        })
        .setup(|app| {
            // Set up logging directory
            let app_data = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| dirs::data_dir().unwrap().join("com.adphex.app"));
            let log_dir = app_data.join("logs");
            let _ = std::fs::create_dir_all(&log_dir);

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
