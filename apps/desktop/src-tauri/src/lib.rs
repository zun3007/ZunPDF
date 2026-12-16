//! Tauri v2 application runtime: Single-Instance, System Tray standby, and PDF IPC.

mod commands;
mod commands_edit;
mod commands_office;
mod commands_phase3;
mod commands_stage;
mod ocr_cache;
mod ocr_scheduler;
mod state;
mod tray;
#[cfg(test)]
mod wave5_tests;
mod win_default_app;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use tauri::{Emitter, Manager, RunEvent, WindowEvent};

use crate::ocr_scheduler::OcrScheduler;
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

#[allow(clippy::too_many_lines)]
fn build_tauri_app(app_state: AppState) -> tauri::Result<tauri::App> {
    tauri::Builder::default()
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
            commands_edit::search_document_v2,
            commands_edit::extract_page_links_cmd,
            commands_edit::inspect_editable_blocks_cmd,
            commands_edit::ocr_page_editable_blocks_cmd,
            commands_edit::apply_inline_text_edit_cmd,
            commands_edit::stage_annotations_cmd,
            commands_edit::stage_stamp_bytes_cmd,
            commands_edit::stage_form_fields_cmd,
            commands_edit::stage_organize_cmd,
            commands_edit::list_doc_form_fields_cmd,
            commands_edit::undo_document_cmd,
            commands_edit::redo_document_cmd,
            commands_edit::export_staged_organize_cmd,
            commands_edit::export_staged_forms_cmd,
            commands_edit::save_document_cmd,
            commands_stage::stage_watermark_cmd,
            commands_stage::stage_page_numbers_cmd,
            commands_stage::stage_redactions_cmd,
            commands_stage::stage_compress_cmd,
            commands_stage::stage_protect_pdf_cmd,
            commands_stage::stage_unlock_pdf_cmd,
            commands_stage::stage_deskew_page_cmd,
            commands_stage::list_page_annotations_cmd,
            commands_stage::mutate_annotation_cmd,
            commands_stage::extract_attachment_cmd,
            commands_stage::list_system_fonts_cmd,
            commands_stage::render_preview_png_cmd,
            commands_stage::render_page_preview_data_url_cmd,
            commands_stage::sync_doc_wal_cmd,
            commands_stage::restore_doc_wal_cmd,
            commands_stage::discard_doc_wal_cmd,
            commands_stage::list_wal_recoveries_cmd,
            commands_stage::is_default_pdf_handler_cmd,
            commands_stage::open_default_pdf_picker_cmd,
            commands_stage::schedule_live_auto_ocr_cmd,
            commands_stage::reprioritize_ocr_cmd,
            commands_stage::cancel_doc_ocr_cmd,
            commands_stage::ensure_ocr_pack_cmd,
            commands_stage::get_ocr_cache_stats_cmd,
            commands_stage::clear_ocr_cache_cmd,
        ])
        .setup(|app| {
            let local_data = app.path().app_local_data_dir().ok();
            app.manage(Arc::new(OcrScheduler::new(local_data.as_deref())));
            std::thread::spawn(|| {
                let _ = win_default_app::register_current_exe();
            });
            setup_tray(app.handle())?;
            Ok(())
        })
        .on_window_event(handle_window_event)
        .build(tauri::generate_context!())
}

/// Boot the Tauri desktop shell with single-instance file routing and tray standby.
pub fn run() {
    let initial_files = extract_pdf_args(std::env::args());
    let app_state = AppState::new(initial_files).unwrap_or_else(|err| {
        eprintln!("Failed to initialize ZunPDF runtime: {err}");
        std::process::exit(1);
    });

    match build_tauri_app(app_state) {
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

    #[test]
    fn wave3_stage_undo_redo_and_save_roundtrip_on_app_state() {
        let dir = std::env::temp_dir();
        let seq = zunpdf_core::next_temp_seq();
        let src_pdf = dir.join(format!("zunpdf_w3_src_{seq}.pdf"));
        let out_pdf = dir.join(format!("zunpdf_w3_out_{seq}.pdf"));
        let pdf_bytes = zunpdf_struct::build_raster_pdf(&[zunpdf_struct::RasterPagePayload {
            width_pt: 400.0,
            height_pt: 300.0,
            image: zunpdf_struct::EncodedPageImage::Jpeg {
                width: 4,
                height: 4,
                jpeg_bytes: vec![0xFF, 0xD8, 0xFF, 0xD9],
            },
        }])
        .expect("build raster pdf");
        std::fs::write(&src_pdf, &pdf_bytes).expect("write src");

        let state = AppState::new(vec![]).expect("spawn app state");
        let opened = state
            .actor
            .open_path(src_pdf.clone(), None)
            .expect("open src");
        state.docs.lock().expect("lock docs").insert(
            opened.doc_id,
            crate::state::OpenDocMeta {
                path: src_pdf.clone(),
                password: None,
                ocg_overrides: std::collections::HashMap::new(),
                layers: Vec::new(),
                ocg_lock: std::sync::Arc::new(std::sync::Mutex::new(())),
                ocg_seq: 0,
            },
        );

        let staged = commands_edit::stage_op(&state, opened.doc_id.0, "test_annot", |a, i, o| {
            a.apply_annotations(
                i,
                None,
                vec![zunpdf_core::AnnotationSpec {
                    page_index: 0,
                    kind: zunpdf_core::AnnotationKind::Highlight,
                    rect: [20.0, 20.0, 120.0, 40.0],
                    color_rgb: [255, 235, 59],
                    opacity: 0.5,
                    contents: "Wave3".to_string(),
                    author: "QA".to_string(),
                }],
                o,
            )
        })
        .expect("stage annot");
        assert!(staged.status.is_dirty);
        assert!(staged.status.can_undo);
        assert!(!staged.status.can_redo);

        let undone = state.actor.undo_document(opened.doc_id).expect("undo");
        assert!(!undone.0.is_dirty);
        assert!(undone.0.can_redo);

        let redone = state.actor.redo_document(opened.doc_id).expect("redo");
        assert!(redone.0.is_dirty);
        assert!(redone.0.can_undo);

        let saved = commands_edit::save_document_inner(
            &state,
            opened.doc_id.0,
            Some(out_pdf.to_string_lossy().into_owned()),
        )
        .expect("save_as");
        assert!(!saved.is_dirty);
        assert!(out_pdf.is_file());
        let saved_meta_path = state
            .docs
            .lock()
            .expect("lock docs")
            .get(&opened.doc_id)
            .map(|m| m.path.clone());
        assert_eq!(saved_meta_path, Some(out_pdf.clone()));

        let _ = state.actor.close_doc(opened.doc_id);
        let _ = std::fs::remove_file(&src_pdf);
        let _ = std::fs::remove_file(&out_pdf);
    }

    #[test]
    fn wave3_rotated_ocr_font_size_and_validation_guards_hold() {
        let box_pt = zunpdf_core::PdfRect::new(0.0, 0.0, 595.0, 842.0);
        let tx90 = zunpdf_core::PageTransform::new(
            box_pt,
            box_pt,
            zunpdf_core::PageRotation::Deg90,
            1.0,
            72.0,
        );
        let rgba = image::RgbaImage::new(8, 8);
        let blk = commands_edit::ocr_block_to_editable(
            0,
            0,
            zunpdf_core::OcrTextBlock {
                text: "Xoay 90".to_string(),
                bbox_pt: [100.0, 100.0, 114.0, 320.0],
                confidence: 0.95,
                angle_deg: 0.0,
                tight_bbox_pt: None,
                word_boxes_pt: Vec::new(),
            },
            &rgba,
            tx90,
            box_pt,
        );
        assert!(
            blk.font_size_pt < 20.0,
            "Deg90 font_size_pt should derive from rect.width() (~10.9pt), got {}",
            blk.font_size_pt
        );

        assert!(commands_edit::validate_stamp_rect([f32::NAN, 0.0, 10.0, 10.0]).is_err());
        assert!(
            commands_edit::validate_organize_ops(vec![zunpdf_core::PageOpSpec {
                source_path: Some(r"\\.\PhysicalDrive0\bad.pdf".to_string()),
                source_page_index: 0,
                rotate_delta: 0,
            }])
            .is_err()
        );
    }
}
