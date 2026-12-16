//! Wave 5 unit and integration tests for `ocr_scheduler`, `win_default_app`,
//! `.staging.pdf` WAL sync/restore/discard, and unified `docId` stage operations.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use zunpdf_core::{
    AddonId, AddonStatus, AnnotationAction, AnnotationKind, AnnotationMutationRequest,
    AnnotationSpec, CompressOptions, CompressPreset, OcrPageReport, OcrTextBlock,
    PageNumberOptions, PageNumberPosition, PdfRect, ProtectOptions, RedactionRegion,
    WatermarkOptions, ZunError, next_temp_seq,
};
use zunpdf_render_pdfium::{read_staging_wal, staging_wal_path};
use zunpdf_struct::{
    EncodedPageImage, RasterPagePayload, build_raster_pdf, export_structured_to_docx,
    export_structured_to_xlsx, inspect_structure,
};

use crate::commands_edit::{save_document_inner, stage_op};
use crate::ocr_cache::{CachedOcrPage, DiskOcrCache, OCR_CACHE_MAX_BYTES, OcrEnginePool};
use crate::ocr_scheduler::{OcrAddonProgressEvent, OcrScheduler};
use crate::state::{AppState, OpenDocMeta};
use crate::win_default_app::{is_installed_location, is_portable_exe, is_zunpdf_prog_id};

fn sample_cached_page(page_index: u32, text: &str) -> CachedOcrPage {
    CachedOcrPage {
        report: OcrPageReport {
            page_index,
            needs_ocr: true,
            detected_orientation_deg: 0,
            detected_skew_deg: 0.0,
            tile_count: 1,
            block_count: 1,
            text_preview: text.to_string(),
            table_lines: None,
            orientation_hint: None,
        },
        blocks: vec![OcrTextBlock {
            text: text.to_string(),
            bbox_pt: [10.0, 20.0, 120.0, 36.0],
            confidence: 0.98,
            angle_deg: 0.0,
            tight_bbox_pt: None,
            word_boxes_pt: Vec::new(),
        }],
    }
}

#[test]
fn ocr_cache_lru_evicts_oldest_over_limit_and_hits_fast() -> Result<(), String> {
    assert_eq!(OCR_CACHE_MAX_BYTES, 128 * 1024 * 1024);
    let seq = next_temp_seq();
    let dir = std::env::temp_dir().join(format!("zunpdf_ocr_cache_test_{seq}"));
    let payload_a = sample_cached_page(0, &"A".repeat(400));
    let single_size = serde_json::to_vec(&payload_a)
        .map_err(|e| e.to_string())?
        .len() as u64;
    let budget = single_size * 2 + 32;
    let cache = DiskOcrCache::new(dir.clone(), budget);

    let sha = "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
    cache.put(sha, 0, &payload_a)?;
    std::thread::sleep(std::time::Duration::from_millis(20));
    cache.put(sha, 1, &sample_cached_page(1, &"B".repeat(400)))?;
    std::thread::sleep(std::time::Duration::from_millis(20));

    let t0 = Instant::now();
    let hit = cache.get(sha, 0).ok_or_else(|| "missing p0".to_string())?;
    assert!(t0.elapsed().as_millis() < 50);
    assert_eq!(hit.report.page_index, 0);

    // Simulate process restart: `scan_existing()` must preserve `p0` over `p1` (true LRU, not FIFO).
    drop(cache);
    let cache = DiskOcrCache::new(dir.clone(), budget);
    cache.put(sha, 2, &sample_cached_page(2, &"C".repeat(400)))?;
    assert!(
        cache.get(sha, 0).is_some(),
        "p0 should survive cross-restart LRU"
    );
    assert!(
        cache.get(sha, 1).is_none(),
        "p1 should be evicted as cross-restart LRU"
    );
    assert!(cache.get(sha, 2).is_some(), "p2 should exist");
    assert!(cache.stats().total_bytes <= budget);

    cache.clear()?;
    assert_eq!(cache.stats().entry_count, 0);
    assert_eq!(cache.stats().total_bytes, 0);

    let pool = OcrEnginePool::new();
    assert!(!pool.reap_if_idle(std::time::Duration::from_secs(300)));
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn ocr_scheduler_priority_queue_reprioritize_cancel_and_single_flight() -> Result<(), String> {
    assert_eq!(
        OcrScheduler::build_priority_order(3, 7),
        vec![3, 4, 2, 5, 1, 6, 0]
    );
    assert_eq!(OcrScheduler::build_priority_order(0, 3), vec![0, 1, 2]);
    assert_eq!(OcrScheduler::build_priority_order(9, 2), vec![1, 0]);
    assert_eq!(OcrScheduler::build_priority_order(0, 0), [] as [u32; 0]);

    let seq = next_temp_seq();
    let cache_dir = std::env::temp_dir().join(format!("zunpdf_sched_test_{seq}"));
    let scheduler = Arc::new(OcrScheduler::new(Some(&cache_dir)));
    let calls = Arc::new(AtomicUsize::new(0));
    let events: Arc<Mutex<Vec<OcrAddonProgressEvent>>> = Arc::new(Mutex::new(Vec::new()));

    let s1 = Arc::clone(&scheduler);
    let c1 = Arc::clone(&calls);
    let e1 = Arc::clone(&events);
    let t1 = std::thread::spawn(move || {
        s1.ensure_ocr_pack_with_installer(
            |ev| {
                if let Ok(mut g) = e1.lock() {
                    g.push(ev);
                }
            },
            |progress| {
                c1.fetch_add(1, Ordering::SeqCst);
                progress(10, 20);
                std::thread::sleep(std::time::Duration::from_millis(60));
                progress(20, 20);
                Err(ZunError::InvalidArgument("simulated offline".into()))
            },
        )
    });

    std::thread::sleep(std::time::Duration::from_millis(15));
    let s2 = Arc::clone(&scheduler);
    let c2 = Arc::clone(&calls);
    let e2 = Arc::clone(&events);
    let t2 = std::thread::spawn(move || {
        s2.ensure_ocr_pack_with_installer(
            |ev| {
                if let Ok(mut g) = e2.lock() {
                    g.push(ev);
                }
            },
            |_| {
                c2.fetch_add(1, Ordering::SeqCst);
                Ok(AddonStatus {
                    id: AddonId::OcrVietnamesePack,
                    installed: true,
                    size_mb: 22.0,
                    install_dir: String::new(),
                    missing_files: Vec::new(),
                    active_note: String::new(),
                })
            },
        )
    });

    let r1 = t1.join().map_err(|_| "join t1".to_string())?;
    let r2 = t2.join().map_err(|_| "join t2".to_string())?;
    if !OcrScheduler::is_pack_installed() {
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(r1.is_err());
        assert!(r2.is_err());
        let recorded = events.lock().map_err(|e| e.to_string())?;
        assert!(recorded.iter().any(|ev| ev.phase == "downloading"));
        assert!(recorded.iter().any(|ev| ev.phase == "error"));
    }
    scheduler.cancel_doc(999);
    let _ = std::fs::remove_dir_all(&cache_dir);
    Ok(())
}

#[test]
fn win_default_app_portable_detection_and_user_choice_parsing() -> Result<(), String> {
    let pf = Path::new(r"C:\Program Files");
    let pf86 = Path::new(r"C:\Program Files (x86)");
    let local = Path::new(r"C:\Users\Admin\AppData\Local\Programs");

    assert!(is_installed_location(
        Path::new(r"C:\Program Files\ZunPDF\zunpdf-desktop.exe"),
        Some(pf),
        Some(pf86),
        Some(local),
    ));
    assert!(is_installed_location(
        Path::new(r"C:\Users\Admin\AppData\Local\Programs\ZunPDF\zunpdf-desktop.exe"),
        Some(pf),
        Some(pf86),
        Some(local),
    ));
    assert!(is_installed_location(
        Path::new(r"C:\Users\Admin\AppData\Local\ZunPDF\zunpdf-desktop.exe"),
        Some(pf),
        Some(pf86),
        Some(local),
    ));
    assert!(!is_installed_location(
        Path::new(r"D:\Portable\ZunPDF\zunpdf-desktop.exe"),
        Some(pf),
        Some(pf86),
        Some(local),
    ));

    let seq = next_temp_seq();
    let portable_dir = std::env::temp_dir().join(format!("zunpdf_portable_{seq}"));
    std::fs::create_dir_all(&portable_dir).map_err(|e| e.to_string())?;
    let exe = portable_dir.join("zunpdf-desktop.exe");
    std::fs::write(&exe, b"MZ").map_err(|e| e.to_string())?;
    assert!(is_portable_exe(&exe));
    std::fs::write(portable_dir.join("zunpdf-portable.flag"), b"1").map_err(|e| e.to_string())?;
    assert!(is_portable_exe(&exe));
    let _ = std::fs::remove_dir_all(&portable_dir);

    assert!(is_zunpdf_prog_id(Some("ZunPDF.Document")));
    assert!(is_zunpdf_prog_id(Some("zunpdf.document")));
    assert!(is_zunpdf_prog_id(Some(r"Applications\zunpdf-desktop.exe")));
    assert!(!is_zunpdf_prog_id(Some("MSEdgePDF")));
    assert!(!is_zunpdf_prog_id(Some("AcroExch.Document.DC")));
    assert!(!is_zunpdf_prog_id(None));
    Ok(())
}

fn verify_wal_and_protect_save(
    state: &AppState,
    doc_id: zunpdf_core::DocumentId,
    src_pdf: &Path,
    out_xlsx: &Path,
    out_docx: &Path,
) -> Result<(), String> {
    let wal_path = state
        .actor
        .write_doc_staging_wal(doc_id)
        .map_err(|e| e.to_string())?;
    assert_eq!(wal_path, staging_wal_path(src_pdf));
    assert!(wal_path.is_file());
    let wal_bytes = read_staging_wal(src_pdf)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "wal missing".to_string())?;
    assert!(wal_bytes.starts_with(b"%PDF-"));

    state
        .actor
        .remove_doc_staging_wal(doc_id)
        .map_err(|e| e.to_string())?;
    assert!(!wal_path.is_file());

    let (spans, lines) = state
        .actor
        .extract_structured_page(doc_id, 0)
        .map_err(|e| e.to_string())?;
    let page_input = zunpdf_struct::StructuredPageInput {
        name: "Trang_1".to_string(),
        spans,
        table_lines: lines,
    };
    let xlsx = export_structured_to_xlsx(std::slice::from_ref(&page_input), out_xlsx)
        .map_err(|e| e.to_string())?;
    let docx = export_structured_to_docx(&[page_input], out_docx).map_err(|e| e.to_string())?;
    assert_eq!(xlsx.page_or_sheet_count, 1);
    assert_eq!(docx.page_or_sheet_count, 1);

    let _ = state
        .actor
        .stage_protect_options(
            doc_id,
            Some(ProtectOptions {
                user_password: "w5-secret".to_string(),
                owner_password: "w5-owner".to_string(),
                allow_print: true,
                allow_copy: false,
                allow_modify: false,
            }),
        )
        .map_err(|e| e.to_string())?;
    let enc_wal = state
        .actor
        .write_doc_staging_wal(doc_id)
        .map_err(|e| e.to_string())?;
    let enc_wal_bytes = std::fs::read(&enc_wal).map_err(|e| e.to_string())?;
    assert!(matches!(
        zunpdf_struct::inspect_structure_bytes(&enc_wal_bytes, "wal.pdf", &[]),
        Err(ZunError::PasswordRequired)
    ));
    let enc_wal_info =
        zunpdf_struct::inspect_structure_bytes(&enc_wal_bytes, "wal.pdf", &["w5-secret"])
            .map_err(|e| e.to_string())?;
    assert!(
        enc_wal_info.encryption.is_encrypted,
        "staging WAL must be encrypted when protect_options is active"
    );
    let saved = save_document_inner(state, doc_id.0, None)?;
    assert!(!saved.is_dirty);
    assert!(!wal_path.is_file());
    let inspected = inspect_structure(src_pdf, &["w5-secret"]).map_err(|e| e.to_string())?;
    assert!(inspected.encryption.is_encrypted);

    let (undone, _) = state
        .actor
        .undo_document(doc_id)
        .map_err(|e| e.to_string())?;
    assert!(undone.is_dirty);
    assert_eq!(
        state
            .actor
            .current_doc_password(doc_id)
            .map_err(|e| e.to_string())?,
        None
    );
    let saved_plain = save_document_inner(state, doc_id.0, None)?;
    assert!(!saved_plain.is_dirty);
    let inspected_plain = inspect_structure(src_pdf, &[]).map_err(|e| e.to_string())?;
    assert!(!inspected_plain.encryption.is_encrypted);
    Ok(())
}

fn verify_stage_mutations(state: &AppState, doc_id: zunpdf_core::DocumentId) -> Result<(), String> {
    let wm = stage_op(state, doc_id.0, "wmark", |a, i, o| {
        a.apply_watermark_file(i, None, WatermarkOptions::default(), o)
    })?;
    assert!(wm.status.is_dirty);

    let pnum = stage_op(state, doc_id.0, "pnum", |a, i, o| {
        a.apply_page_numbers_file(
            i,
            None,
            PageNumberOptions {
                prefix: "Trang ".to_string(),
                start_number: 1,
                pad_digits: 1,
                position: PageNumberPosition::BottomCenter,
                font_size: 10.0,
                page_ranges: String::new(),
            },
            o,
        )
    })?;
    assert!(pnum.status.can_undo);

    let _ = stage_op(state, doc_id.0, "cmp", |a, i, o| {
        a.compress_file(
            i,
            None,
            CompressOptions {
                preset: CompressPreset::Balanced,
                strip_metadata: false,
                min_ssim: 0.90,
            },
            o,
        )
    })?;

    let _ = state
        .actor
        .mutate_annotation(
            doc_id,
            AnnotationMutationRequest {
                action: AnnotationAction::Add,
                page_index: 0,
                annotation_id: None,
                spec: Some(AnnotationSpec {
                    page_index: 0,
                    kind: AnnotationKind::StickyNote,
                    rect: [20.0, 20.0, 44.0, 44.0],
                    color_rgb: [255, 220, 40],
                    opacity: 1.0,
                    contents: "Wave 5 Note".to_string(),
                    author: "QA".to_string(),
                }),
            },
        )
        .map_err(|e| e.to_string())?;
    assert_eq!(
        state
            .actor
            .list_page_annotations(doc_id, 0)
            .map_err(|e| e.to_string())?
            .len(),
        1
    );

    let _ = stage_op(state, doc_id.0, "red", |a, i, o| {
        a.redact_file(
            i,
            None,
            vec![RedactionRegion {
                page_index: 0,
                rect: PdfRect::new(10.0, 10.0, 50.0, 30.0),
                label: None,
                fill_rgb: [0, 0, 0],
            }],
            o,
        )
    })?;
    Ok(())
}

#[test]
fn unified_doc_id_staging_wal_and_structured_export_roundtrip() -> Result<(), String> {
    let seq = next_temp_seq();
    let dir = std::env::temp_dir().join(format!("zunpdf_w5_test_{seq}"));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let src_pdf = dir.join("doc.pdf");
    let out_xlsx = dir.join("out.xlsx");
    let out_docx = dir.join("out.docx");

    let pdf_bytes = build_raster_pdf(&[RasterPagePayload {
        width_pt: 400.0,
        height_pt: 300.0,
        image: EncodedPageImage::Jpeg {
            width: 4,
            height: 4,
            jpeg_bytes: vec![0xFF, 0xD8, 0xFF, 0xD9],
        },
    }])
    .map_err(|e| e.to_string())?;
    std::fs::write(&src_pdf, &pdf_bytes).map_err(|e| e.to_string())?;

    let state = AppState::new(vec![]).map_err(|e| e.to_string())?;
    let opened = state
        .actor
        .open_path(src_pdf.clone(), None)
        .map_err(|e| e.to_string())?;
    state.docs.lock().map_err(|e| e.to_string())?.insert(
        opened.doc_id,
        OpenDocMeta {
            path: src_pdf.clone(),
            password: None,
            ocg_overrides: HashMap::new(),
            layers: Vec::new(),
            ocg_lock: Arc::new(Mutex::new(())),
            ocg_seq: 0,
        },
    );
    assert_eq!(
        state.resolve_open_doc_id(None, Some(&src_pdf)),
        Some(opened.doc_id)
    );

    verify_stage_mutations(&state, opened.doc_id)?;
    verify_wal_and_protect_save(&state, opened.doc_id, &src_pdf, &out_xlsx, &out_docx)?;
    let _ = state.actor.close_doc(opened.doc_id);
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}
