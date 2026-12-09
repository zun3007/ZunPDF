//! Phase 2 SLA & office workflow integration tests against the real 122-sample corpus.

use std::path::PathBuf;
use std::sync::OnceLock;

use zunpdf_core::{
    CompressOptions, CompressPreset, PageNumberOptions, PageOpSpec, PdfRect, ProtectOptions,
    RedactionRegion, RenderPriority, SafetyPolicy, StampPlacement, WatermarkOptions,
};
use zunpdf_render_pdfium::{PdfiumActor, remove_white_background};
use zunpdf_struct::{decrypt_pdf_file, encrypt_pdf_aes256};

fn shared_actor() -> &'static PdfiumActor {
    static ACTOR: OnceLock<PdfiumActor> = OnceLock::new();
    ACTOR.get_or_init(|| PdfiumActor::spawn(SafetyPolicy::default(), None).expect("spawn actor"))
}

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
fn compress_sla_pharmedic_cad_strips_and_vietnamese_vector_text() {
    let Some(cad) = workspace_sample("13-real-world-user-corpus/pharmedic-cad-a3-27p-strips.pdf")
    else {
        return;
    };
    let actor = shared_actor();
    let out_cad = std::env::temp_dir().join("zunpdf_sla_pharmedic_compressed.pdf");
    let report = actor
        .compress_file(
            cad,
            None,
            CompressOptions {
                preset: CompressPreset::Balanced,
                strip_metadata: true,
                min_ssim: 0.90,
            },
            out_cad.clone(),
        )
        .expect("compress pharmedic");
    assert!(
        report.compressed_mb <= 12.0,
        "expected <= 12 MB, got {:.2} MB",
        report.compressed_mb
    );
    assert!(
        report.reduction_pct >= 65.0,
        "expected >= 65% reduction, got {:.1}%",
        report.reduction_pct
    );
    assert!(
        report.min_patch_ssim >= 0.90,
        "expected SSIM >= 0.90, got {:.3}",
        report.min_patch_ssim
    );

    // Verify red PCCC accents survived compression intact using existing actor
    eprintln!(
        "PHARMEDIC compress report: {:.2} MB -> {:.2} MB (-{:.1}%), min_patch_ssim={:.4}, indexed_pages={}",
        report.original_mb,
        report.compressed_mb,
        report.reduction_pct,
        report.min_patch_ssim,
        report.pages_stitched_indexed
    );
    let comp_doc = actor
        .open_path(out_cad.clone(), None)
        .expect("reopen compressed cad");
    for check_page in [1_u32, 25] {
        let frame = actor
            .render_page(
                comp_doc.doc_id,
                check_page,
                96.0,
                RenderPriority::VisibleViewport,
                None,
            )
            .expect("render compressed");
        let has_red = frame.pixels.chunks_exact(4).any(|px| {
            px[0] > 150 && px[0].saturating_sub(px[1]) > 45 && px[0].saturating_sub(px[2]) > 45
        });
        assert!(
            has_red,
            "compressed CAD page {} lost red PCCC accents",
            check_page + 1
        );
    }
    let _ = actor.close_doc(comp_doc.doc_id);
    let _ = std::fs::remove_file(out_cad);

    if let Some(vi) = workspace_sample("06-multilingual-fonts-and-scripts/vietnamese-lshort-vi.pdf")
    {
        let out_vi = std::env::temp_dir().join("zunpdf_sla_lshort_compressed.pdf");
        let vi_rep = actor
            .compress_file(vi, None, CompressOptions::default(), out_vi.clone())
            .expect("compress lshort-vi");
        assert!(vi_rep.preserved_vector_text);
        let opened = actor.open_path(out_vi.clone(), None).expect("reopen vi");
        let p5 = actor.extract_text(opened.doc_id, 4).expect("p5 text");
        assert!(p5.contains("Lời mở"), "Vietnamese text lost: {p5}");
        let _ = actor.close_doc(opened.doc_id);
        let _ = std::fs::remove_file(out_vi);
    }
}

#[test]
fn redaction_sla_four_real_world_stress_samples_zero_text_zero_pixel_leak() {
    let actor = shared_actor();
    let targets = [
        (
            "06-multilingual-fonts-and-scripts/vietnamese-lshort-vi.pdf",
            4_u32,
            PdfRect::new(80.0, 560.0, 320.0, 680.0),
        ),
        (
            "07-cad-maps-layers-and-geometry/cropped-rotated-scaled.pdf",
            0_u32,
            PdfRect::new(160.0, 200.0, 380.0, 360.0),
        ),
        (
            "08-scanned-ocr-and-compression/scan-after-ocr-searchable.pdf",
            0_u32,
            PdfRect::new(60.0, 540.0, 300.0, 660.0),
        ),
        (
            "13-real-world-user-corpus/pharmedic-cad-a3-27p-strips.pdf",
            0_u32,
            PdfRect::new(120.0, 120.0, 460.0, 360.0),
        ),
    ];

    for (idx, (rel, page_idx, rect)) in targets.iter().enumerate() {
        let Some(sample) = workspace_sample(rel) else {
            continue;
        };
        let out_path = std::env::temp_dir().join(format!("zunpdf_sla_redact_{idx}.pdf"));
        let receipt = actor
            .redact_file(
                sample,
                None,
                vec![RedactionRegion {
                    page_index: *page_idx,
                    rect: *rect,
                    label: None,
                    fill_rgb: [20, 24, 30],
                }],
                out_path.clone(),
            )
            .expect(rel);
        assert!(receipt.verified_zero_text, "{rel}");
        assert!(receipt.verified_zero_pixel_leak, "{rel}");
        assert!(receipt.metadata_scrubbed, "{rel}");
        assert_eq!(receipt.sha256_hex.len(), 64, "{rel}");
        let _ = std::fs::remove_file(out_path);
    }
}

#[test]
fn office_ops_organize_stamp_watermark_numbers_compare_and_aes256_pdfium_roundtrip() {
    let Some(min_doc) = workspace_sample("01-basic-and-documents/minimal-document.pdf") else {
        return;
    };
    let Some(vi_doc) =
        workspace_sample("06-multilingual-fonts-and-scripts/vietnamese-lshort-vi.pdf")
    else {
        return;
    };
    let actor = shared_actor();
    let tmp = std::env::temp_dir();

    // Organize: pick page 4 rotated 90 + page 0
    let org_out = tmp.join("zunpdf_ops_organize.pdf");
    let count = actor
        .organize_file(
            vi_doc.clone(),
            None,
            vec![
                PageOpSpec {
                    source_path: None,
                    source_page_index: 4,
                    rotate_delta: 90,
                },
                PageOpSpec {
                    source_path: Some(min_doc.to_string_lossy().into_owned()),
                    source_page_index: 0,
                    rotate_delta: 0,
                },
            ],
            org_out.clone(),
        )
        .expect("organize");
    assert_eq!(count, 2);
    let _ = std::fs::remove_file(&org_out);

    // Stamp with white background removal
    let mut seal_img = image::RgbaImage::from_pixel(64, 64, image::Rgba([255, 255, 255, 255]));
    seal_img.put_pixel(32, 32, image::Rgba([205, 25, 25, 255]));
    let cleaned = remove_white_background(&seal_img, 235, 1.0);
    assert_eq!(cleaned.get_pixel(0, 0).0[3], 0);
    assert_eq!(cleaned.get_pixel(32, 32).0[3], 255);

    let mut png_bytes = Vec::new();
    image::DynamicImage::ImageRgba8(seal_img)
        .write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            image::ImageFormat::Png,
        )
        .expect("encode seal png");
    let stamped_out = tmp.join("zunpdf_ops_stamped.pdf");
    actor
        .apply_stamp_file(
            min_doc.clone(),
            None,
            png_bytes,
            StampPlacement {
                page_index: 0,
                rect: PdfRect::new(40.0, 40.0, 140.0, 140.0),
                remove_white_bg: true,
                white_threshold: 235,
                opacity: 0.9,
            },
            stamped_out.clone(),
        )
        .expect("apply stamp");
    assert!(stamped_out.is_file());

    // Watermark + Page Numbers
    let wm_out = tmp.join("zunpdf_ops_watermark.pdf");
    let wm_pages = actor
        .apply_watermark_file(
            min_doc.clone(),
            None,
            WatermarkOptions::default(),
            wm_out.clone(),
        )
        .expect("watermark");
    assert_eq!(wm_pages, 1);

    let num_out = tmp.join("zunpdf_ops_numbered.pdf");
    let num_pages = actor
        .apply_page_numbers_file(
            wm_out.clone(),
            None,
            PageNumberOptions::default(),
            num_out.clone(),
        )
        .expect("page numbers");
    assert_eq!(num_pages, 1);

    // Compare identical vs modified
    let (same_rep, _) = actor
        .compare_files(min_doc.clone(), min_doc.clone(), 72.0)
        .expect("compare identical");
    assert_eq!(same_rep.changed_pages, 0);

    let (diff_rep, frames) = actor
        .compare_files(min_doc.clone(), num_out.clone(), 72.0)
        .expect("compare modified");
    assert!(diff_rep.changed_pages >= 1);
    assert_ne!(frames.len(), 0);

    let _ = std::fs::remove_file(stamped_out);
    let _ = std::fs::remove_file(wm_out);
    let _ = std::fs::remove_file(num_out);
}

#[test]
fn aes256_encrypt_decrypt_pdfium_roundtrip() {
    let Some(min_doc) = workspace_sample("01-basic-and-documents/minimal-document.pdf") else {
        return;
    };
    let actor = shared_actor();
    let tmp = std::env::temp_dir();
    let enc_out = tmp.join("zunpdf_ops_aes256.pdf");
    let dec_out = tmp.join("zunpdf_ops_unlocked.pdf");
    encrypt_pdf_aes256(
        &min_doc,
        None,
        &ProtectOptions {
            user_password: "zunpdf-pass".to_string(),
            owner_password: "zunpdf-owner".to_string(),
            allow_print: true,
            allow_copy: false,
            allow_modify: false,
        },
        &enc_out,
    )
    .expect("encrypt aes256");
    assert!(actor.open_path(enc_out.clone(), None).is_err());
    let unlocked = actor
        .open_path(enc_out.clone(), Some("zunpdf-pass".to_string()))
        .expect("pdfium opens zunpdf aes256");
    assert_eq!(unlocked.page_count, 1);
    let _ = actor.close_doc(unlocked.doc_id);

    // Mutators on an encrypted PDF must preserve AES-256 protection on outputs.
    let redact_enc_out = tmp.join("zunpdf_ops_aes256_redacted.pdf");
    let receipt = actor
        .redact_file(
            enc_out.clone(),
            Some("zunpdf-pass".to_string()),
            vec![RedactionRegion {
                page_index: 0,
                rect: PdfRect::new(40.0, 40.0, 140.0, 100.0),
                label: None,
                fill_rgb: [20, 24, 30],
            }],
            redact_enc_out.clone(),
        )
        .expect("redact encrypted pdf");
    assert!(receipt.verified_zero_text);
    assert!(actor.open_path(redact_enc_out.clone(), None).is_err());
    let red_ok = actor
        .open_path(redact_enc_out.clone(), Some("zunpdf-pass".to_string()))
        .expect("reopen redacted encrypted");
    let _ = actor.close_doc(red_ok.doc_id);

    let wm_enc_out = tmp.join("zunpdf_ops_aes256_wm.pdf");
    actor
        .apply_watermark_file(
            enc_out.clone(),
            Some("zunpdf-pass".to_string()),
            WatermarkOptions::default(),
            wm_enc_out.clone(),
        )
        .expect("watermark encrypted pdf");
    assert!(actor.open_path(wm_enc_out.clone(), None).is_err());
    let wm_ok = actor
        .open_path(wm_enc_out.clone(), Some("zunpdf-pass".to_string()))
        .expect("reopen watermarked encrypted");
    let _ = actor.close_doc(wm_ok.doc_id);

    decrypt_pdf_file(&enc_out, "zunpdf-pass", &dec_out).expect("decrypt");
    let plain = actor
        .open_path(dec_out.clone(), None)
        .expect("open unlocked");
    assert_eq!(plain.page_count, 1);
    let _ = actor.close_doc(plain.doc_id);

    let _ = std::fs::remove_file(redact_enc_out);
    let _ = std::fs::remove_file(wm_enc_out);
    let _ = std::fs::remove_file(enc_out);
    let _ = std::fs::remove_file(dec_out);
}
