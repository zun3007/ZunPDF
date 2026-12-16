//! Layer 1A `PDFium` rendering actor, bounded LRU cache, and native merge backend.

pub mod actor;
pub mod actor_edit;
pub(crate) mod actor_ops;
pub mod actor_state;
pub mod actor_wal;
pub mod annotations;
pub mod annotations_crud;
pub mod cache;
pub mod compress;
mod compress_palette;
pub mod edit_engine;
mod edit_layout;
pub mod font_match;
pub mod forms;
pub mod legacy_vn;
pub mod loader;
pub mod ocr_embed;
mod office_compare;
pub mod office_ops;
pub mod print;
#[cfg(target_os = "windows")]
mod print_win32;
pub mod redact;
pub mod render;
pub mod scan_inpaint;
pub mod search;
pub mod text;
pub mod vector_rules;

pub use actor::PdfiumActor;
pub use actor_edit::MAX_UNDO_REDO_BYTES;
pub use actor_state::{OpenedFullSummary, OpenedSummary};
pub use actor_wal::{read_staging_wal, remove_staging_wal, staging_wal_path, write_staging_wal};
pub use annotations::apply_annotations_native;
pub use annotations_crud::{list_page_annotations_from_bytes, mutate_annotation_in_bytes};
pub use cache::{BoundedTileCache, DEFAULT_TILE_CACHE_BYTES, TileCacheStats};
pub use compress::{
    classify_is_cad_or_lineart, compress_pdf_safe, compute_worst_patch_ssim, quantize_cad_indexed,
};
pub use edit_engine::{
    apply_inline_text_edit, editable_blocks_from_ocr, inspect_page_editable_blocks,
};
pub use font_match::{FontMatchSpec, load_matched_vietnamese_font};
pub use forms::{fill_form_fields, list_form_fields};
pub use loader::{bind_pdfium, resolve_pdfium_library_path};
pub use ocr_embed::{embed_invisible_text_layer, embed_ocr_blocks_on_doc};
pub use office_ops::{
    apply_page_numbers, apply_stamp_image, apply_watermark, compare_documents,
    deskew_scanned_page_in_doc, images_to_pdf, organize_pages, place_stamp_or_signature,
    remove_white_background,
};
pub use print::{
    dispatch_print_job, list_system_printers, prepare_print_frames, print_document_streaming,
};
pub use redact::apply_redactions;
pub use scan_inpaint::{
    RasterTextStyle, composite_optical_glyphs, estimate_raster_text_style, inpaint_paper_patch,
    pdf_rect_to_image_px_box,
};
pub use search::{
    SearchPageStats, extract_page_links, search_document_unicode, search_document_unicode_with_ocr,
    search_page_unicode, search_page_unicode_with_ocr,
};
pub use text::{
    extract_page_text_spans, extract_page_text_spans_with_lines, extract_table_tsv,
    extract_table_tsv_with_ocr, merge_live_ocr_spans, save_frame_png, search_page_matches,
    split_pdf_native,
};
pub use vector_rules::{
    clamp_bounds_against_ruling_walls, extract_page_ruling_lines, segment_crosses_vertical_wall,
};

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use zunpdf_core::{RenderPriority, SafetyPolicy};

    use super::*;

    fn workspace_sample(rel: &str) -> Option<PathBuf> {
        let mut cur = std::env::current_dir().ok()?;
        loop {
            let candidate = cur.join("samples").join(rel);
            if candidate.is_file() {
                return Some(candidate);
            }
            if !cur.pop() {
                return None;
            }
        }
    }

    #[test]
    fn actor_renders_vietnamese_encrypted_rotated_and_pharmedic_samples() {
        let Some(min_path) = workspace_sample("01-basic-and-documents/minimal-document.pdf") else {
            return;
        };
        let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("spawn actor");
        let opened = actor.open_path(min_path, None).expect("open minimal");
        assert_eq!(opened.page_count, 1);

        // Vietnamese diacritic extraction
        if let Some(vi) =
            workspace_sample("06-multilingual-fonts-and-scripts/vietnamese-lshort-vi.pdf")
        {
            let doc = actor.open_path(vi, None).expect("open lshort-vi");
            let text = actor.extract_text(doc.doc_id, 4).expect("extract p5");
            assert!(text.contains("Lời mở"), "missing Vietnamese text: {text}");
            let _ = actor.close_doc(doc.doc_id);
        }

        // AES-256 R6 password unlock
        if let Some(enc) =
            workspace_sample("10-security-encryption-and-signatures/enc-aes256-r6-user-view.pdf")
        {
            assert!(actor.open_path(enc.clone(), None).is_err());
            let doc = actor
                .open_path(enc, Some("view".to_string()))
                .expect("unlock aes256");
            assert!(doc.page_count > 0);
            let _ = actor.close_doc(doc.doc_id);
        }

        // User real-world strip-sliced A3 PCCC drawing (72 DPI proxy render + strip metric)
        if let Some(cad) =
            workspace_sample("13-real-world-user-corpus/pharmedic-cad-a3-27p-strips.pdf")
        {
            let doc = actor.open_path(cad, None).expect("open pharmedic");
            assert_eq!(doc.page_count, 27);
            let metrics = actor.page_metrics(doc.doc_id, 0).expect("p1 metrics");
            assert!(metrics.is_strip_sliced);
            assert!(metrics.union_img_coverage > 0.90);
            let proxy = actor
                .render_page(doc.doc_id, 0, 72.0, RenderPriority::VisibleViewport, None)
                .expect("72 dpi proxy");
            assert!(proxy.width >= 800 && proxy.height >= 1100);
            let _ = actor.close_doc(doc.doc_id);
        }

        // Circular TOC does not infinite loop
        if let Some(circ) =
            workspace_sample("12-malformed-corrupt-and-adversarial/circular-toc.pdf")
        {
            let doc = actor.open_path(circ, None).expect("open circular-toc");
            let toc = actor.extract_toc(doc.doc_id).expect("toc safe");
            assert!(toc.len() <= 64 * 160);
            let _ = actor.close_doc(doc.doc_id);
        }
    }

    #[test]
    fn search_table_tsv_split_poster_a3_and_ocg_patch_work_end_to_end() {
        let Some(vi) =
            workspace_sample("06-multilingual-fonts-and-scripts/vietnamese-lshort-vi.pdf")
        else {
            return;
        };
        let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("spawn actor");
        let doc = actor.open_path(vi, None).expect("open lshort-vi");
        let hits = actor
            .search_document(doc.doc_id, "Lời mở".to_string(), false, 10)
            .expect("search Vietnamese");
        assert!(!hits.is_empty(), "expected Vietnamese match");
        let _ = actor.close_doc(doc.doc_id);

        if let Some(tbl) = workspace_sample("04-tables-invoices-and-structured/chinese-tables.pdf")
        {
            let doc = actor.open_path(tbl, None).expect("open chinese-tables");
            let tsv = actor
                .extract_table_tsv(doc.doc_id, 0, None)
                .expect("extract tsv");
            assert!(tsv.contains('\t'), "expected tabbed columns in TSV: {tsv}");
            let _ = actor.close_doc(doc.doc_id);
        } else {
            panic!("missing chinese-tables.pdf");
        }

        if let Some(cad) =
            workspace_sample("13-real-world-user-corpus/pharmedic-cad-a3-27p-strips.pdf")
        {
            let tmp = std::env::temp_dir().join("zunpdf_split_test.pdf");
            let extracted = actor
                .split_file(cad.clone(), None, "1-2".to_string(), tmp.clone())
                .expect("split pages");
            assert_eq!(extracted, 2);
            let split_doc = actor.open_path(tmp.clone(), None).expect("reopen split");
            assert_eq!(split_doc.page_count, 2);
            let _ = actor.close_doc(split_doc.doc_id);
            let _ = std::fs::remove_file(&tmp);

            let doc = actor.open_path(cad, None).expect("open pharmedic");
            let sheets = actor
                .print_document(
                    doc.doc_id,
                    zunpdf_core::PrintOptions {
                        page_ranges: "1".to_string(),
                        grayscale: true,
                        scale: zunpdf_core::PrintScaleMode::PosterA3To2A4,
                        ..Default::default()
                    },
                    72.0,
                    true,
                )
                .expect("poster a3 dry run");
            assert_eq!(sheets, 2);
            let _ = actor.close_doc(doc.doc_id);
        }
    }

    #[test]
    fn print_modes_booklet_nup_grayscale_shrink_a4_and_subset_work() {
        let Some(vi) =
            workspace_sample("06-multilingual-fonts-and-scripts/vietnamese-lshort-vi.pdf")
        else {
            return;
        };
        let pdfium = bind_pdfium().expect("bind pdfium");
        let doc = render::open_document_path(&pdfium, &vi, None).expect("open lshort-vi");

        let booklet_sheets = print::prepare_print_frames(
            &doc,
            &zunpdf_core::PrintOptions {
                page_ranges: "1-4".to_string(),
                grayscale: true,
                booklet: true,
                ..Default::default()
            },
            72.0,
            &SafetyPolicy::default(),
        )
        .expect("booklet");
        assert_eq!(booklet_sheets.len(), 2);
        assert!(booklet_sheets[0].width > booklet_sheets[0].height);
        for px in booklet_sheets[0].pixels.chunks_exact(4).take(64) {
            assert_eq!(px[0], px[1]);
            assert_eq!(px[1], px[2]);
        }

        let nup4 = print::prepare_print_frames(
            &doc,
            &zunpdf_core::PrintOptions {
                page_ranges: "1-8".to_string(),
                subset: zunpdf_core::PrintPageSubset::Odd,
                n_up: zunpdf_core::PrintNUp::Four,
                ..Default::default()
            },
            72.0,
            &SafetyPolicy::default(),
        )
        .expect("odd 4-up");
        assert_eq!(nup4.len(), 1);

        let shrink = print::prepare_print_frames(
            &doc,
            &zunpdf_core::PrintOptions {
                page_ranges: "1".to_string(),
                scale: zunpdf_core::PrintScaleMode::ShrinkToA4,
                ..Default::default()
            },
            72.0,
            &SafetyPolicy::default(),
        )
        .expect("shrink a4");
        assert_eq!(shrink.len(), 1);
    }

    #[test]
    fn wave1_char_boxes_unicode_search_and_links_work_on_vietnamese_pdf() {
        let Some(vi) =
            workspace_sample("06-multilingual-fonts-and-scripts/vietnamese-lshort-vi.pdf")
        else {
            return;
        };
        let pdfium = bind_pdfium().expect("bind pdfium");
        let doc = render::open_document_path(&pdfium, &vi, None).expect("open lshort-vi");
        let p5 = doc.pages().get(4).expect("p5");
        let spans = extract_page_text_spans(&p5, None).expect("spans p5");
        assert_ne!(spans, [] as [zunpdf_core::TextSpan; 0]);
        for span in &spans {
            assert_eq!(span.text.chars().count(), span.char_boxes.len());
        }

        // Case-insensitive Vietnamese uppercase/lowercase + accent-insensitive fallback
        let resp_ci = search_document_unicode(
            &doc,
            "LỜI MỞ ĐẦU",
            &zunpdf_core::SearchOptions {
                match_case: false,
                match_diacritics: true,
                max_matches: 10,
            },
        )
        .expect("unicode ci search");
        assert_ne!(resp_ci.matches, [] as [zunpdf_core::SearchMatch; 0]);
        assert!(
            resp_ci.unicode_map_error_ratio < 0.05,
            "unexpected CMap error ratio on valid Unicode PDF: {}",
            resp_ci.unicode_map_error_ratio
        );
        assert!(!resp_ci.has_legacy_encoding);

        let resp_plain = search_document_unicode(
            &doc,
            "loi mo dau",
            &zunpdf_core::SearchOptions {
                match_case: false,
                match_diacritics: false,
                max_matches: 10,
            },
        )
        .expect("accent-insensitive search");
        assert_ne!(resp_plain.matches, [] as [zunpdf_core::SearchMatch; 0]);

        // Scan pages for clickable internal destination or URI links
        let mut all_links = Vec::new();
        for idx in 0..doc.pages().len().min(16) {
            if let Ok(pg) = doc.pages().get(idx)
                && let Ok(page_links) = extract_page_links(&pg)
            {
                all_links.extend(page_links);
            }
        }
        assert_ne!(all_links, [] as [zunpdf_core::PdfLinkRegion; 0]);
    }
}
