#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod domain;
mod infra;

use commands::AppController;
use domain::state::{parse_cli_mode, CliMode};
use infra::{env, patcher};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = match parse_cli_mode(&args) {
        Ok(m) => m,
        Err(_) => std::process::exit(2),
    };

    if mode == CliMode::Background {
        if !env::query_snapshot().elevated {
            std::process::exit(1);
        }
        let (ok, _) = patcher::background();
        std::process::exit(if ok { 0 } else { 1 });
    }

    let auto_uninstall = matches!(
        mode,
        CliMode::Gui {
            auto_uninstall: true
        }
    );

    tauri::Builder::default()
        .manage(AppController::new(auto_uninstall))
        .invoke_handler(tauri::generate_handler![
            commands::get_app_state,
            commands::install_patch,
            commands::uninstall_patch,
            commands::open_author_profile
        ])
        .run(tauri::generate_context!())
        .expect("error while running WGC Borderless");
}
