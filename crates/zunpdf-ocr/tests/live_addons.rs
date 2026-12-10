//! Live network smoke test (ignored by default for offline CI) verifying `addons-v1`
//! 302 redirect handling, SHA-256 verification, and `OcrRuntimeSession::load()` compatibility.

use std::path::PathBuf;

use image::{DynamicImage, Rgba, RgbaImage};
use zunpdf_core::{AddonId, PdfRect};
use zunpdf_ocr::{OcrRuntimeSession, TileWindow, install_addon_from_manifest};

#[allow(unsafe_code)]
#[test]
#[ignore = "requires live GitHub Release addons-v1 network access"]
fn live_addons_v1_download_and_onnx_session_boot() {
    let temp_root = std::env::temp_dir().join(format!("zunpdf-live-addons-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_root);
    std::fs::create_dir_all(&temp_root).expect("create temp addons dir");
    // SAFETY: ignored isolated integration test running sequentially via `--test-threads=1`.
    unsafe {
        std::env::set_var("ZUNPDF_ADDONS_DIR", &temp_root);
    }

    let v8 = install_addon_from_manifest(AddonId::InteractiveFormsV8, "")
        .expect("install default InteractiveFormsV8 pack");
    assert!(
        v8.installed,
        "V8 pack missing files: {:?}",
        v8.missing_files
    );
    assert!(PathBuf::from(&v8.install_dir).join("pdfium.dll").is_file());

    let ocr = install_addon_from_manifest(AddonId::OcrVietnamesePack, "")
        .expect("install default OcrVietnamesePack pack");
    assert!(
        ocr.installed,
        "OCR pack missing files: {:?}",
        ocr.missing_files
    );

    let mut sess = OcrRuntimeSession::load().expect("load downloaded ORT + PP-OCRv5 ONNX models");
    let blank =
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(256, 256, Rgba([255, 255, 255, 255])));
    let blocks = sess
        .infer_tile(
            &blank,
            TileWindow {
                x: 0,
                y: 0,
                width: 256,
                height: 256,
            },
            0,
            0.0,
            PdfRect::new(0.0, 0.0, 200.0, 200.0),
        )
        .expect("run det+rec ONNX inference");
    assert!(blocks.is_empty());

    let _ = std::fs::remove_dir_all(&temp_root);
}
