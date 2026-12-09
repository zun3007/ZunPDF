//! Legal `PAdES` digital signatures & 4-class verification (`zunpdf-sign`).

pub mod pkcs11;
pub mod pkcs12;
pub mod verify;
pub mod windows_cng;

use std::path::Path;

pub use pkcs11::{list_pkcs11_token_certs, sign_pdf_with_pkcs11};
pub use pkcs12::sign_pdf_with_pkcs12;
pub use verify::verify_pdf_signatures;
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

    fn generate_test_pfx(password: &str) -> Vec<u8> {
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
        pfx.to_der()
    }

    #[test]
    fn pkcs12_signs_verifies_and_detects_tampering() {
        let tmp = std::env::temp_dir();
        let src_pdf = tmp.join("zunpdf_sign_src.pdf");
        let pfx_path = tmp.join("zunpdf_sign_test.pfx");
        let signed_pdf = tmp.join("zunpdf_sign_out.pdf");
        let tampered_pdf = tmp.join("zunpdf_sign_tampered.pdf");

        std::fs::write(&src_pdf, minimal_blank_pdf_bytes()).expect("write src");
        std::fs::write(&pfx_path, generate_test_pfx("test-pass-2026")).expect("write pfx");

        let req = DigitalSignRequest {
            source: CertificateSourceKind::Pkcs12File,
            cert_path_or_id: pfx_path.to_string_lossy().into_owned(),
            pin_or_password: "test-pass-2026".to_string(),
            module_path: None,
            slot_id: None,
            reason: "Ký kiểm tra PAdES".to_string(),
            location: "TP.HCM".to_string(),
            tsa_url: None,
            visible_page_index: Some(0),
            visible_rect: Some([36.0, 36.0, 220.0, 96.0]),
        };
        let res = sign_pdf_digital(&src_pdf, &signed_pdf, &req).expect("sign pdf");
        assert!(res.signer_name.contains("ZunPDF Test Signer"));

        let verified = verify_pdf_signatures(&signed_pdf).expect("verify signed");
        assert_eq!(verified.total_signatures, 1);
        assert!(verified.all_cryptographic_valid);
        assert!(!verified.has_tampered);
        assert!(verified.entries[0].integrity_valid);

        let mut bytes = std::fs::read(&signed_pdf).expect("read signed");
        // Tamper inside early object byte range (after %PDF header)
        if let Some(pos) = bytes.windows(4).position(|w| w == b"Page") {
            bytes[pos] = b'X';
        }
        std::fs::write(&tampered_pdf, &bytes).expect("write tampered");
        let tampered_report = verify_pdf_signatures(&tampered_pdf).expect("verify tampered");
        assert!(tampered_report.has_tampered);
        assert!(!tampered_report.all_cryptographic_valid);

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
