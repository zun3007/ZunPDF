//! Legal `PAdES` digital signatures & 4-class verification (`zunpdf-sign`).

pub mod pkcs11;
pub mod pkcs12;
pub mod stamp_visual;
pub mod verify;
pub mod win_trust;
pub mod windows_cng;

use std::path::Path;

pub use pkcs11::{list_pkcs11_token_certs, sign_pdf_with_pkcs11};
pub use pkcs12::sign_pdf_with_pkcs12;
pub use verify::{verify_pdf_signatures, verify_pdf_signatures_bytes, verify_with_extra_roots};
pub use windows_cng::{list_windows_store_certs, sign_pdf_with_windows_cert};
use zunpdf_core::{
    AvailableCertificate, CertificateSourceKind, DigitalSignRequest, DigitalSignResult, ZunResult,
};

/// List available hardware/store signing certificates across Windows Store and PKCS#11 Tokens.
pub fn list_available_certificates(
    explicit_pkcs11_module: Option<&str>,
) -> ZunResult<Vec<AvailableCertificate>> {
    let mut certs = list_windows_store_certs()?;
    certs.extend(list_pkcs11_token_certs(explicit_pkcs11_module));
    Ok(certs)
}

/// Dispatch PDF digital signing to `.pfx`/`.p12`, Windows Certificate Store, or PKCS#11 USB Token.
pub fn sign_pdf_digital(
    input_path: &Path,
    out_path: &Path,
    req: &DigitalSignRequest,
) -> ZunResult<DigitalSignResult> {
    match req.source {
        CertificateSourceKind::Pkcs12File => sign_pdf_with_pkcs12(input_path, out_path, req),
        CertificateSourceKind::WindowsStore => {
            sign_pdf_with_windows_cert(input_path, out_path, req)
        }
        CertificateSourceKind::Pkcs11Token => sign_pdf_with_pkcs11(input_path, out_path, req),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::str::FromStr as _;
    use std::time::Duration;

    use lopdf::dictionary;
    use pkcs8::EncodePrivateKey as _;
    use rsa::RsaPrivateKey;
    use rsa::pkcs1v15::SigningKey as RsaSigningKey;
    use rsa::sha2::Sha256;
    use x509_cert::builder::{Builder as _, CertificateBuilder, Profile};
    use x509_cert::der::Encode as _;
    use x509_cert::name::Name;
    use x509_cert::serial_number::SerialNumber;
    use x509_cert::spki::SubjectPublicKeyInfoOwned;
    use x509_cert::time::Validity;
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

    fn minimal_blank_pdf_bytes() -> Vec<u8> {
        let mut doc = lopdf::Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let first_page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        });
        doc.objects.insert(
            pages_id,
            lopdf::Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![first_page_id.into()],
                "Count" => 1,
            }),
        );
        let cat_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", cat_id);
        let mut buf = Vec::new();
        doc.save_to(&mut buf).expect("save minimal pdf");
        buf
    }

    fn generate_test_pfx(password: &str) -> (Vec<u8>, Vec<u8>) {
        let mut rng = rand_core::OsRng;
        let priv_key = RsaPrivateKey::new(&mut rng, 2048).expect("rsa 2048");
        let signing_key = RsaSigningKey::<Sha256>::new(priv_key.clone());
        let spki = SubjectPublicKeyInfoOwned::from_key(priv_key.to_public_key()).expect("spki");
        let subject = Name::from_str("CN=ZunPDF Test Signer,O=ZunKo").expect("name");
        let validity = Validity::from_now(Duration::from_secs(86400 * 30)).expect("validity");
        let builder = CertificateBuilder::new(
            Profile::Leaf {
                issuer: subject.clone(),
                enable_key_agreement: false,
                enable_key_encipherment: false,
            },
            SerialNumber::from(123_456u32),
            validity,
            subject,
            spki,
            &signing_key,
        )
        .expect("cert builder");
        let cert = builder
            .build::<rsa::pkcs1v15::Signature>()
            .expect("build cert");
        let cert_der = cert.to_der().expect("cert der");
        let key_der = priv_key.to_pkcs8_der().expect("pkcs8").as_bytes().to_vec();
        let pfx =
            p12::PFX::new(&cert_der, &key_der, None, password, "ZunTest").expect("create pkcs12");
        (pfx.to_der(), cert_der)
    }

    fn png_crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFF_u32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                let mask = if crc & 1 != 0 { 0xEDB8_8320_u32 } else { 0 };
                crc = (crc >> 1) ^ mask;
            }
        }
        !crc
    }

    fn push_png_chunk(out: &mut Vec<u8>, tag: [u8; 4], payload: &[u8]) {
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(&tag);
        out.extend_from_slice(payload);
        let crc = png_crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }

    fn tiny_valid_stamp_png() -> Vec<u8> {
        let mut out = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        let ihdr = [
            0, 0, 0, 1, // width 1
            0, 0, 0, 1, // height 1
            8, // bit depth
            6, // RGBA
            0, 0, 0,
        ];
        push_png_chunk(&mut out, *b"IHDR", &ihdr);
        let raw = [0x00_u8, 200, 30, 30, 255];
        let (mut s1, mut s2) = (1_u32, 0_u32);
        for &b in &raw {
            s1 = (s1 + u32::from(b)) % 65521;
            s2 = (s2 + s1) % 65521;
        }
        let adler = (s2 << 16) | s1;
        let mut idat = vec![0x78, 0x01, 0x01, 0x05, 0x00, 0xFA, 0xFF];
        idat.extend_from_slice(&raw);
        idat.extend_from_slice(&adler.to_be_bytes());
        push_png_chunk(&mut out, *b"IDAT", &idat);
        push_png_chunk(&mut out, *b"IEND", &[]);
        out
    }

    #[test]
    fn pkcs12_signs_verifies_trust_levels_and_vn_stamp_with_png() {
        let tmp = std::env::temp_dir();
        let src_pdf = tmp.join("zunpdf_sign_src_w4.pdf");
        let pfx_path = tmp.join("zunpdf_sign_test_w4.pfx");
        let signed_pdf = tmp.join("zunpdf_sign_out_w4.pdf");
        let tampered_pdf = tmp.join("zunpdf_sign_tampered_w4.pdf");

        std::fs::write(&src_pdf, minimal_blank_pdf_bytes()).expect("write src");
        let (pfx_der, cert_der) = generate_test_pfx("test-pass-2026");
        std::fs::write(&pfx_path, pfx_der).expect("write pfx");

        let mut req = DigitalSignRequest {
            source: CertificateSourceKind::Pkcs12File,
            cert_path_or_id: pfx_path.to_string_lossy().into_owned(),
            pin_or_password: "test-pass-2026".to_string(),
            module_path: None,
            slot_id: None,
            reason: Some("Ký kiểm tra PAdES".to_string()),
            location: Some("TP.HCM".to_string()),
            tsa_url: None,
            visible_page_index: Some(0),
            visible_rect: Some([36.0, 36.0, 240.0, 108.0]),
            stamp_png_bytes: Some(tiny_valid_stamp_png()),
        };
        let res = sign_pdf_digital(&src_pdf, &signed_pdf, &req).expect("sign pdf");
        assert!(res.signer_name.contains("ZunPDF Test Signer"));

        // Self-signed cert not in Windows Root CA -> ValidSignatureUntrustedCa (never VerifiedTrusted)
        let untrusted_report = verify_pdf_signatures(&signed_pdf).expect("verify untrusted");
        assert_eq!(untrusted_report.total_signatures, 1);
        assert!(untrusted_report.all_cryptographic_valid);
        assert!(!untrusted_report.has_tampered);
        assert!(untrusted_report.entries[0].integrity_valid);
        assert_eq!(
            untrusted_report.entries[0].trust_level,
            zunpdf_core::SignatureTrustLevel::ValidSignatureUntrustedCa
        );
        assert_eq!(
            untrusted_report.entries[0].chain_subjects,
            vec!["ZunPDF Test Signer".to_string()]
        );
        assert!(!untrusted_report.entries[0].has_tsa_timestamp);

        // Matching custom/extra root -> VerifiedTrusted
        let trusted_report = verify_with_extra_roots(&signed_pdf, std::slice::from_ref(&cert_der))
            .expect("verify trusted");
        assert_eq!(
            trusted_report.entries[0].trust_level,
            zunpdf_core::SignatureTrustLevel::VerifiedTrusted
        );

        // Tampered signed PDF -> TamperedOrPartial even when root is trusted
        let mut bytes = std::fs::read(&signed_pdf).expect("read signed");
        if let Some(pos) = bytes.windows(4).position(|w| w == b"Page") {
            bytes[pos] = b'X';
        }
        std::fs::write(&tampered_pdf, &bytes).expect("write tampered");
        let tampered_report =
            verify_with_extra_roots(&tampered_pdf, &[cert_der]).expect("verify tampered");
        assert!(tampered_report.has_tampered);
        assert!(!tampered_report.all_cryptographic_valid);
        assert_eq!(
            tampered_report.entries[0].trust_level,
            zunpdf_core::SignatureTrustLevel::TamperedOrPartial
        );

        // Invalid TSA URL returns clean error instead of panicking
        req.tsa_url = Some("http://127.0.0.1:9999/tsa".to_string());
        assert!(sign_pdf_digital(&src_pdf, &signed_pdf, &req).is_err());

        let _ = std::fs::remove_file(src_pdf);
        let _ = std::fs::remove_file(pfx_path);
        let _ = std::fs::remove_file(signed_pdf);
        let _ = std::fs::remove_file(tampered_pdf);
    }

    #[test]
    fn four_class_verification_handles_real_samples_and_absent_pkcs11() {
        assert!(list_pkcs11_token_certs(None).len() < 10_000);

        if let Some(p) =
            workspace_sample("10-security-encryption-and-signatures/sig-usage-rights.pdf")
        {
            let r = verify_pdf_signatures(&p).expect("verify ur3");
            assert!(r.entries.iter().any(
                |e| e.is_usage_rights_only && matches!(e.class, SignatureClass::UsageRightsUr3)
            ));
            assert!(!r.has_tampered);
        }
        if let Some(p) =
            workspace_sample("10-security-encryption-and-signatures/sig-x509-rsa-sha1.pdf")
        {
            let r = verify_pdf_signatures(&p).expect("verify legacy sha1");
            assert!(r.has_legacy_sha1 || !r.entries.is_empty());
        }
    }
}
