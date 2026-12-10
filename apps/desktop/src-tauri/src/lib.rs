//! Tauri v2 application runtime: Single-Instance, System Tray standby, and PDF IPC.

mod commands;
mod commands_office;
mod commands_phase3;
mod state;
mod tray;
mod win_default_app;

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use tauri::{Emitter, Manager, RunEvent, WindowEvent};

use crate::state::AppState;
use crate::tray::{setup_tray, show_and_focus_main};

fn extract_pdf_args<I, S>(args: I) -> Vec<PathBuf>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter()
        .skip(1)
        .filter_map(|raw| {
            let s = raw.as_ref().trim();
            if s.is_empty() || s.starts_with('-') {
                return None;
            }
            let p = PathBuf::from(s);
            let is_pdf = p
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));
            (is_pdf && p.is_file()).then_some(p)
        })
        .collect()
}

fn handle_window_event(window: &tauri::Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        let app = window.app_handle();
        let state = app.state::<AppState>();
        if state.keep_warm_in_tray.load(Ordering::Relaxed)
            && !state.explicit_quit.load(Ordering::Relaxed)
        {
            api.prevent_close();
            let _ = window.hide();
        }
    }
}

/// Boot the Tauri desktop shell with single-instance file routing and tray standby.
pub fn run() {
    let initial_files = extract_pdf_args(std::env::args());
    let app_state = AppState::new(initial_files).unwrap_or_else(|err| {
        eprintln!("Failed to initialize ZunPDF runtime: {err}");
        std::process::exit(1);
    });

    let app = tauri::Builder::default()
        // MUST be registered FIRST so Explorer double-clicks route cleanly into the running tab bar.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            show_and_focus_main(app);
            for path in extract_pdf_args(argv) {
                let _ = app.emit("open-file", path.to_string_lossy().into_owned());
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            commands::open_document,
            commands::close_document,
            commands::render_page_rgba,
            commands::cancel_stale_renders_cmd,
            commands::extract_text_spans,
            commands::extract_table_tsv,
            commands::search_document,
            commands::toggle_ocg_layer,
            commands::merge_documents,
            commands::split_document,
            commands::list_printers,
            commands::print_document,
            commands::open_default_apps_settings,
            commands::get_initial_files,
            commands::get_tray_preference,
            commands::set_tray_preference,
            commands::save_recovery_draft,
            commands::load_recovery_draft,
            commands_office::compress_document,
            commands_office::redact_document,
            commands_office::organize_document,
            commands_office::images_to_pdf_cmd,
            commands_office::images_to_temp_pdf_cmd,
            commands_office::cleanup_temp_pdf_cmd,
            commands_office::apply_watermark_cmd,
            commands_office::apply_page_numbers_cmd,
            commands_office::apply_stamp_bytes_cmd,
            commands_office::apply_annotations_cmd,
            commands_office::list_form_fields_cmd,
            commands_office::fill_form_fields_cmd,
            commands_office::protect_document,
            commands_office::unlock_document,
            commands_office::compare_documents_cmd,
            commands_office::render_compare_diff_rgba,
            commands_phase3::verify_signatures_cmd,
            commands_phase3::list_signing_certs_cmd,
            commands_phase3::sign_pdf_digital_cmd,
            commands_phase3::detect_scanned_pages_cmd,
            commands_phase3::ocr_document_cmd,
            commands_phase3::list_addons_cmd,
            commands_phase3::install_addon_cmd,
            commands_phase3::export_office_cmd,
            commands_phase3::ai_preview_pii_cmd,
            commands_phase3::ai_list_models_cmd,
            commands_phase3::ai_run_chat_cmd,
        ])
        .setup(|app| {
            std::thread::spawn(|| {
                let _ = win_default_app::register_current_exe();
            });
            setup_tray(app.handle())?;
            Ok(())
        })
        .on_window_event(handle_window_event)
        .build(tauri::generate_context!());

    match app {
        Ok(built) => {
            built.run(|app_handle, event| {
                if let RunEvent::ExitRequested { api, code, .. } = event {
                    let state = app_handle.state::<AppState>();
                    // Allow explicit exits (`code.is_some()` e.g. updater restart or `app.exit(0)`),
                    // preventing exit only when OS window close keeps tray standby alive.
                    if code.is_none()
                        && state.keep_warm_in_tray.load(Ordering::Relaxed)
                        && !state.explicit_quit.load(Ordering::Relaxed)
                    {
                        api.prevent_exit();
                    }
                }
            });
        }
        Err(err) => {
            eprintln!("Failed to build Tauri app: {err}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{RecoveryDraft, RecoveryTabSnapshot};

    #[test]
    fn extract_pdf_args_filters_flags_and_missing_files() {
        let dir = std::env::temp_dir();
        let valid_pdf = dir.join("zunpdf_cli_arg_test.pdf");
        let txt_file = dir.join("zunpdf_cli_arg_test.txt");
        let _ = std::fs::write(&valid_pdf, b"%PDF-1.7\n");
        let _ = std::fs::write(&txt_file, b"hello");

        let args = vec![
            "zunpdf-desktop.exe".to_string(),
            "--minimized".to_string(),
            txt_file.to_string_lossy().into_owned(),
            valid_pdf.to_string_lossy().into_owned(),
            dir.join("missing.pdf").to_string_lossy().into_owned(),
        ];
        let parsed = extract_pdf_args(args);
        assert_eq!(parsed, vec![valid_pdf.clone()]);

        let _ = std::fs::remove_file(&valid_pdf);
        let _ = std::fs::remove_file(&txt_file);
    }

    #[test]
    fn recovery_draft_round_trips_json() {
        let draft = RecoveryDraft {
            tabs: vec![RecoveryTabSnapshot {
                path: "C:\\docs\\sample.pdf".to_string(),
                title: "sample.pdf".to_string(),
                page_index: 2,
                zoom: 1.25,
                rotation: 90,
            }],
            active_path: Some("C:\\docs\\sample.pdf".to_string()),
            theme: "dark".to_string(),
        };
        let encoded = serde_json::to_string(&draft).expect("serialize");
        let decoded: RecoveryDraft = serde_json::from_str(&encoded).expect("deserialize");
        assert_eq!(decoded.active_path, draft.active_path);
        assert_eq!(decoded.theme, "dark");
        assert_eq!(decoded.tabs.len(), 1);
        assert_eq!(decoded.tabs[0].page_index, 2);
        assert_eq!(decoded.tabs[0].rotation, 90);
    }
}
