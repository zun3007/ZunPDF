//! Pure-Rust structural PDF repair, UTF-8 BOM decoding, OCG trailer patching, and inspection.

pub mod attachments;
pub mod compress;
pub mod export_docx;
pub mod export_office;
pub mod export_xlsx;
pub mod inspect;
pub mod ocg;
pub mod redact_scrub;
pub mod repair;
pub mod security;
pub mod strings;

pub use attachments::{
    ExtractedAttachment, extract_all_attachments, extract_attachment_by_index,
    extract_attachment_by_name, extract_attachment_from_file, guess_attachment_mime,
};
pub use compress::{
    EncodedPageImage, RasterPagePayload, StructuralCompressStats, build_raster_pdf,
    compress_structural_doc, encode_png_up_flate, save_compact_pdf,
};
pub use export_office::{
    ParsedOfficeNumber, StructuredPageInput, export_pages_to_docx, export_structured_to_docx,
    export_structured_to_xlsx, export_tables_to_xlsx, parse_office_number, parse_rfc4180_tsv,
};
pub use inspect::{StructuralReport, inspect_structure, inspect_structure_bytes};
pub use ocg::{parse_ocg_layers, patch_ocg_visibility};
pub use redact_scrub::scrub_redacted_cos;
pub use repair::{
    LoadedStructDoc, load_document_tolerant, load_document_tolerant_bytes, preprocess_pdf_bytes,
};
pub use security::{decrypt_pdf_file, encrypt_pdf_aes256, encrypt_pdf_bytes_aes256};
pub use strings::decode_pdf_string;

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use zunpdf_core::SignatureClass;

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
    fn handles_pdf20_offset_utf8_ocg_attachments_encryption_and_signatures() {
        if let Some(p) = workspace_sample("09-standards-pdfa-pdfua-pdf20/pdf20-offset-start.pdf") {
            let r = inspect_structure(&p, &[]).expect("offset start opens");
            assert_eq!(r.effective_version, "2.0");
        }
        if let Some(p) =
            workspace_sample("09-standards-pdfa-pdfua-pdf20/pdf20-incremental-save.pdf")
        {
            let r = inspect_structure(&p, &[]).expect("incremental save opens");
            assert_eq!(r.effective_version, "2.0");
        }
        if let Some(p) = workspace_sample("09-standards-pdfa-pdfua-pdf20/pdf20-utf8-test.pdf") {
            let r = inspect_structure(&p, &[]).expect("pdf20 utf8 opens");
            assert_ne!(r.ocg_layers.len(), 0);
        }
        if let Some(p) = workspace_sample("07-cad-maps-layers-and-geometry/ocg-map-layers.pdf") {
            let loaded = load_document_tolerant(&p, &[]).expect("load ocg-map-layers");
            let layers = parse_ocg_layers(&loaded.doc);
            assert_eq!(layers.len(), 6);
            let mut overrides = HashMap::new();
            overrides.insert(layers[0].object_id, !layers[0].visible);
            let patched = patch_ocg_visibility(&loaded.doc, &overrides).expect("patch ocg");
            assert!(patched.starts_with(b"%PDF-"));
        }
        if let Some(p) = workspace_sample(
            "11-attachments-portfolios-and-javascript/deeply-embedded-attachments.pdf",
        ) {
            let r = inspect_structure(&p, &[]).expect("deeply embedded");
            assert!(r.attachments.len() >= 10, "got {}", r.attachments.len());
        }
        if let Some(p) =
            workspace_sample("10-security-encryption-and-signatures/enc-aes256-r6-owner-only.pdf")
        {
            let r = inspect_structure(&p, &[]).expect("owner-only aes256 r6");
            assert!(r.encryption.is_encrypted);
        }
        if let Some(p) =
            workspace_sample("10-security-encryption-and-signatures/sig-pades-blta.pdf")
        {
            let r = inspect_structure(&p, &[]).expect("sig pades");
            assert!(
                r.signatures
                    .iter()
                    .any(|s| matches!(s, SignatureClass::PadesCms { .. }))
            );
        }
        if let Some(p) =
            workspace_sample("10-security-encryption-and-signatures/sig-x509-rsa-sha1.pdf")
        {
            let r = inspect_structure(&p, &[]).expect("sig legacy pkcs1");
            assert!(
                r.signatures
                    .iter()
                    .any(|s| matches!(s, SignatureClass::LegacyPkcs1 { .. }))
            );
        }
        if let Some(p) =
            workspace_sample("10-security-encryption-and-signatures/sig-usage-rights.pdf")
        {
            let r = inspect_structure(&p, &[]).expect("sig usage rights");
            assert!(
                r.signatures
                    .iter()
                    .any(|s| matches!(s, SignatureClass::UsageRightsUr3))
            );
        }
    }

    #[test]
    fn phase2_struct_compress_indexed_flate_redact_scrub_and_aes256_round_trip() {
        let palette = vec![255, 255, 255, 210, 25, 25, 15, 60, 140];
        let mut indices = vec![0u8; 32 * 32];
        for px in indices.iter_mut().step_by(7) {
            *px = 1;
        }
        for px in indices.iter_mut().step_by(11) {
            *px = 2;
        }
        let encoded = encode_png_up_flate(&indices, 32, 32).expect("png up flate");
        let pdf_bytes = build_raster_pdf(&[RasterPagePayload {
            width_pt: 200.0,
            height_pt: 200.0,
            image: EncodedPageImage::IndexedFlate {
                width: 32,
                height: 32,
                palette_rgb: palette,
                flate_png_up: encoded,
            },
        }])
        .expect("build raster pdf");
        assert!(pdf_bytes.starts_with(b"%PDF-"));

        // Structural dedup + metadata scrub
        let mut doc = lopdf::Document::load_mem(&pdf_bytes).expect("reload raster pdf");
        let stream_payload = vec![b'A'; 400];
        let s1 = doc.add_object(lopdf::Object::Stream(lopdf::Stream::new(
            lopdf::dictionary! {},
            stream_payload.clone(),
        )));
        let s2 = doc.add_object(lopdf::Object::Stream(lopdf::Stream::new(
            lopdf::dictionary! {},
            stream_payload,
        )));
        let page_id = *doc.get_pages().values().next().expect("first page");
        if let Ok(pdict) = doc.get_dictionary_mut(page_id) {
            pdict.set("ZunExtraA", s1);
            pdict.set("ZunExtraB", s2);
        }
        let stats = compress_structural_doc(&mut doc, true).expect("structural compress");
        assert_eq!(stats.duplicate_streams_removed, 1);

        // COS scrub
        let info_id = doc.add_object(lopdf::dictionary! { "Author" => "Secret Author" });
        doc.trailer.set("Info", info_id);
        let mut raw_with_info = Vec::new();
        doc.save_to(&mut raw_with_info).expect("save with info");
        let scrubbed = scrub_redacted_cos(&raw_with_info, &[]).expect("scrub cos");
        let scrubbed_doc = lopdf::Document::load_mem(&scrubbed).expect("load scrubbed");
        assert!(!scrubbed_doc.trailer.has(b"Info"));

        // AES-256 lock + wrong password reject + unlock round-trip
        let tmp = std::env::temp_dir();
        let src_pdf = tmp.join("zunpdf_sec_src.pdf");
        let enc_pdf = tmp.join("zunpdf_sec_enc.pdf");
        let dec_pdf = tmp.join("zunpdf_sec_dec.pdf");
        std::fs::write(&src_pdf, &pdf_bytes).expect("write src");

        encrypt_pdf_aes256(
            &src_pdf,
            None,
            &zunpdf_core::ProtectOptions {
                user_password: "office-user-2026".to_string(),
                owner_password: "office-owner-2026".to_string(),
                allow_print: true,
                allow_copy: false,
                allow_modify: false,
            },
            &enc_pdf,
        )
        .expect("encrypt aes256");

        assert!(decrypt_pdf_file(&enc_pdf, "wrong-pw", &dec_pdf).is_err());
        decrypt_pdf_file(&enc_pdf, "office-user-2026", &dec_pdf).expect("decrypt aes256");
        let reopened = inspect_structure(&dec_pdf, &[]).expect("reopen unlocked");
        assert!(!reopened.encryption.is_encrypted);

        let _ = std::fs::remove_file(src_pdf);
        let _ = std::fs::remove_file(enc_pdf);
        let _ = std::fs::remove_file(dec_pdf);
    }

    #[test]
    fn aes256_trailer_id_is_independent_random_and_encrypt_bytes_roundtrips() {
        let mut pixels = vec![0u8; 8 * 8 * 4];
        for px in pixels.chunks_exact_mut(4) {
            px.copy_from_slice(&[240, 240, 240, 255]);
        }
        let pdf_bytes = build_raster_pdf(&[RasterPagePayload {
            width_pt: 72.0,
            height_pt: 72.0,
            image: EncodedPageImage::Jpeg {
                width: 8,
                height: 8,
                jpeg_bytes: vec![0xFF, 0xD8, 0xFF, 0xD9],
            },
        }])
        .expect("build raster pdf");
        let opts = zunpdf_core::ProtectOptions {
            user_password: "office-user-2026".to_string(),
            owner_password: "office-owner-2026".to_string(),
            allow_print: true,
            allow_copy: false,
            allow_modify: false,
        };
        let enc_1 = encrypt_pdf_bytes_aes256(&pdf_bytes, &opts).expect("enc bytes 1");
        let enc_2 = encrypt_pdf_bytes_aes256(&pdf_bytes, &opts).expect("enc bytes 2");
        let doc_1 = lopdf::Document::load_mem_with_options(
            &enc_1,
            lopdf::LoadOptions::with_password("office-user-2026"),
        )
        .expect("reload 1");
        let doc_2 = lopdf::Document::load_mem_with_options(
            &enc_2,
            lopdf::LoadOptions::with_password("office-user-2026"),
        )
        .expect("reload 2");
        assert!(doc_1.was_encrypted());
        let id_1 = doc_1
            .trailer
            .get(b"ID")
            .and_then(lopdf::Object::as_array)
            .expect("trailer /ID 1");
        let id_2 = doc_2
            .trailer
            .get(b"ID")
            .and_then(lopdf::Object::as_array)
            .expect("trailer /ID 2");
        assert_eq!(id_1.len(), 2);
        assert_ne!(id_1, id_2, "trailer /ID must be freshly randomized");
    }
}
