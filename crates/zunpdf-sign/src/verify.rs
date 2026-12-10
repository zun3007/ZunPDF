//! Cryptographic & 4-class digital signature verification powered by `underskrift` + `zunpdf-struct`.

use std::path::Path;

use sha2::{Digest as _, Sha256};
use underskrift::SignatureVerifier;
use underskrift::trust::TrustStoreSet;
use underskrift::verify::{CryptoValidity, SignatureType};
use underskrift::{DigestAlgorithm, SignatureAlgorithm};
use x509_cert::Certificate;
use x509_cert::der::Decode as _;
use zunpdf_core::{
    SignatureClass, SignatureVerificationReport, VerifiedSignatureEntry, ZunError, ZunResult,
};
use zunpdf_struct::inspect_structure_bytes;

/// Detect signature and digest algorithm from a DER-encoded X.509 certificate.
pub(crate) fn detect_alg_from_cert(cert_der: &[u8]) -> (DigestAlgorithm, SignatureAlgorithm) {
    let Ok(cert) = Certificate::from_der(cert_der) else {
        return (DigestAlgorithm::Sha256, SignatureAlgorithm::RsaPkcs1v15);
    };
    let oid = cert
        .tbs_certificate
        .subject_public_key_info
        .algorithm
        .oid
        .to_string();
    if oid == "1.2.840.10045.2.1" {
        let curve_oid = cert
            .tbs_certificate
            .subject_public_key_info
            .algorithm
            .parameters
            .as_ref()
            .and_then(|p| p.decode_as::<x509_cert::der::oid::ObjectIdentifier>().ok())
            .map(|o| o.to_string());
        return match curve_oid.as_deref() {
            Some("1.3.132.0.34") => (DigestAlgorithm::Sha384, SignatureAlgorithm::EcdsaP384),
            Some("1.3.132.0.35") => (DigestAlgorithm::Sha512, SignatureAlgorithm::EcdsaP384),
            _ => (DigestAlgorithm::Sha256, SignatureAlgorithm::EcdsaP256),
        };
    }
    (DigestAlgorithm::Sha256, SignatureAlgorithm::RsaPkcs1v15)
}

/// Extract friendly Subject CN & Issuer CN strings from a DER-encoded X.509 certificate.
pub(crate) fn extract_cert_names(cert_der: &[u8]) -> (String, String, String, String) {
    let thumbprint = hex_encode(&Sha256::digest(cert_der));
    let Ok(cert) = Certificate::from_der(cert_der) else {
        return (String::new(), String::new(), String::new(), thumbprint);
    };
    let subject = pick_cn(&cert.tbs_certificate.subject.to_string());
    let issuer = pick_cn(&cert.tbs_certificate.issuer.to_string());
    let valid_to = cert.tbs_certificate.validity.not_after.to_string();
    (subject, issuer, valid_to, thumbprint)
}

pub(crate) fn pick_cn(dn: &str) -> String {
    for part in dn.split(',') {
        let trimmed = part.trim();
        if let Some(rest) = trimmed.strip_prefix("CN=") {
            return rest.trim().to_string();
        }
    }
    dn.trim().to_string()
}

pub(crate) fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02X}");
    }
    out
}

fn map_sig_class(sig_type: &SignatureType, oid: Option<&str>) -> SignatureClass {
    match sig_type {
        SignatureType::Pades | SignatureType::Pkcs7Detached => SignatureClass::PadesCms {
            subfilter: oid.unwrap_or("ETSI.CAdES.detached").to_string(),
        },
        SignatureType::DocTimestamp => SignatureClass::DocTimestamp,
        SignatureType::Pkcs7Sha1 => SignatureClass::LegacyPkcs1 {
            subfilter: "adbe.pkcs7.sha1".to_string(),
        },
        SignatureType::Unknown(raw) => {
            if raw.contains("sha1") || oid == Some("1.2.840.113549.1.1.5") {
                SignatureClass::LegacyPkcs1 {
                    subfilter: raw.clone(),
                }
            } else {
                SignatureClass::PadesCms {
                    subfilter: raw.clone(),
                }
            }
        }
    }
}

fn friendly_alg_name(oid: Option<&str>, sig_type: &SignatureType) -> (String, bool) {
    let is_sha1 = matches!(sig_type, SignatureType::Pkcs7Sha1)
        || matches!(oid, Some("1.2.840.113549.1.1.5" | "1.2.840.10045.4.1"));
    let label = match oid {
        Some("1.2.840.113549.1.1.11") => "RSA SHA-256",
        Some("1.2.840.113549.1.1.12") => "RSA SHA-384",
        Some("1.2.840.113549.1.1.13") => "RSA SHA-512",
        Some("1.2.840.113549.1.1.10") => "RSA-PSS",
        Some("1.2.840.113549.1.1.5") => "RSA SHA-1",
        Some("1.2.840.10045.4.3.2") => "ECDSA P-256",
        Some("1.2.840.10045.4.3.3") => "ECDSA P-384",
        Some("1.2.840.10045.4.3.4") => "ECDSA P-521",
        Some("1.3.101.112") => "Ed25519",
        Some(other) => other,
        None => "PKCS#7 / CMS",
    };
    (label.to_string(), is_sha1)
}

fn build_verified_entry(
    sig: &underskrift::verify::SignatureVerificationResult,
) -> VerifiedSignatureEntry {
    let (cert_subject, cert_issuer, _, _) = sig
        .signer_cert_der
        .as_deref()
        .map_or_else(Default::default, extract_cert_names);
    let signer_name = sig
        .signer_name
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            if cert_subject.is_empty() {
                "Người ký số".to_string()
            } else {
                cert_subject
            }
        });
    let oid = sig.signature_algorithm_oid.as_deref();
    let (algorithm, is_sha1) = friendly_alg_name(oid, &sig.signature_type);
    let crypto_ok = matches!(sig.cryptographic_validity, CryptoValidity::Valid);
    let integrity_valid =
        sig.integrity_ok && sig.digest_matches && crypto_ok && !sig.modifications_after_signing;
    let is_ts = matches!(sig.signature_type, SignatureType::DocTimestamp);
    let signing_time = sig
        .timestamp_time
        .clone()
        .or_else(|| sig.cms_signing_time.map(|dt| dt.to_rfc3339()))
        .or_else(|| sig.signing_time.clone());

    VerifiedSignatureEntry {
        field_name: sig.field_name.clone(),
        class: map_sig_class(&sig.signature_type, oid),
        signer_name,
        issuer_name: cert_issuer,
        signing_time,
        algorithm,
        covers_whole_document: sig.covers_whole_document,
        integrity_valid,
        is_timestamp_only: is_ts,
        is_usage_rights_only: false,
        legacy_sha1_warning: is_sha1,
        summary_note: sig.summary.clone(),
    }
}

/// Verify all digital signatures and separate informational `/UR3` usage-rights entries cleanly.
///
/// Validates CMS and signature cryptographic integrity in offline mode
/// (`TrustStoreSet::new()` without an external root trust store or online revocation lookup).
pub fn verify_pdf_signatures(path: &Path) -> ZunResult<SignatureVerificationReport> {
    let pdf_bytes = std::fs::read(path)?;
    let label = path.display().to_string();
    let structural = inspect_structure_bytes(&pdf_bytes, &label, &[]).ok();
    let has_ur3 = structural.as_ref().is_some_and(|s| {
        s.signatures
            .iter()
            .any(|cls| matches!(cls, SignatureClass::UsageRightsUr3))
    });

    let trust = TrustStoreSet::new();
    let verifier = SignatureVerifier::new(&trust);
    let mut entries = Vec::new();

    match verifier.verify_pdf(&pdf_bytes) {
        Ok(report) => entries.extend(report.signatures.iter().map(build_verified_entry)),
        Err(err) => {
            let Some(st) = &structural else {
                return Err(ZunError::InvalidArgument(format!(
                    "Không xác minh được chữ ký số: {err}"
                )));
            };
            for (idx, cls) in st.signatures.iter().enumerate() {
                if !matches!(cls, SignatureClass::UsageRightsUr3) {
                    entries.push(VerifiedSignatureEntry {
                        field_name: format!("Signature{}", idx + 1),
                        class: cls.clone(),
                        signer_name: "Chứng thư số".to_string(),
                        issuer_name: String::new(),
                        signing_time: None,
                        algorithm: "Không đọc được chi tiết CMS".to_string(),
                        covers_whole_document: false,
                        integrity_valid: false,
                        is_timestamp_only: matches!(cls, SignatureClass::DocTimestamp),
                        is_usage_rights_only: false,
                        legacy_sha1_warning: matches!(cls, SignatureClass::LegacyPkcs1 { .. }),
                        summary_note: err.to_string(),
                    });
                }
            }
        }
    }

    if has_ur3 {
        entries.push(VerifiedSignatureEntry {
            field_name: "ReaderUsageRights".to_string(),
            class: SignatureClass::UsageRightsUr3,
            signer_name: "Cấp quyền điền biểu mẫu (/UR3)".to_string(),
            issuer_name: String::new(),
            signing_time: None,
            algorithm: "PDF Usage Rights".to_string(),
            covers_whole_document: true,
            integrity_valid: true,
            is_timestamp_only: false,
            is_usage_rights_only: true,
            legacy_sha1_warning: false,
            summary_note: "Quyền mở rộng điền mẫu trên trình đọc, không phải chữ ký pháp lý."
                .to_string(),
        });
    }

    let crypto_entries: Vec<&VerifiedSignatureEntry> =
        entries.iter().filter(|e| !e.is_usage_rights_only).collect();
    let has_tampered = crypto_entries.iter().any(|e| !e.integrity_valid);
    let has_legacy_sha1 = crypto_entries.iter().any(|e| e.legacy_sha1_warning);
    let all_cryptographic_valid = !crypto_entries.is_empty() && !has_tampered;

    Ok(SignatureVerificationReport {
        total_signatures: entries.len(),
        all_cryptographic_valid,
        has_legacy_sha1,
        has_tampered,
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_ecdsa_p521_friendly_name_and_digest_info() {
        let (label, is_sha1) =
            friendly_alg_name(Some("1.2.840.10045.4.3.4"), &SignatureType::Pades);
        assert_eq!(label, "ECDSA P-521");
        assert!(!is_sha1);
    }

    #[test]
    fn detects_ecdsa_p521_curve_oid_from_der_spki() {
        use std::str::FromStr as _;
        use x509_cert::der::Encode as _;
        use x509_cert::der::asn1::BitString;
        use x509_cert::name::Name;
        use x509_cert::serial_number::SerialNumber;
        use x509_cert::spki::{AlgorithmIdentifierOwned, SubjectPublicKeyInfoOwned};
        use x509_cert::time::Validity;
        use x509_cert::{Certificate, TbsCertificate, Version};

        let ec_oid = x509_cert::der::oid::ObjectIdentifier::new_unwrap("1.2.840.10045.2.1");
        let p521_oid = x509_cert::der::oid::ObjectIdentifier::new_unwrap("1.3.132.0.35");
        let params = x509_cert::der::Any::encode_from(&p521_oid).expect("p521 oid any");
        let spki = SubjectPublicKeyInfoOwned {
            algorithm: AlgorithmIdentifierOwned {
                oid: ec_oid,
                parameters: Some(params),
            },
            subject_public_key: BitString::from_bytes(&[0x04, 0x01, 0x02]).expect("bitstring"),
        };
        let name = Name::from_str("CN=P521 Test").expect("name");
        let tbs = TbsCertificate {
            version: Version::V3,
            serial_number: SerialNumber::from(1u32),
            signature: AlgorithmIdentifierOwned {
                oid: x509_cert::der::oid::ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.4"),
                parameters: None,
            },
            issuer: name.clone(),
            validity: Validity::from_now(std::time::Duration::from_secs(3600)).expect("validity"),
            subject: name,
            subject_public_key_info: spki,
            issuer_unique_id: None,
            subject_unique_id: None,
            extensions: None,
        };
        let cert = Certificate {
            tbs_certificate: tbs,
            signature_algorithm: AlgorithmIdentifierOwned {
                oid: x509_cert::der::oid::ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.4"),
                parameters: None,
            },
            signature: BitString::from_bytes(&[0x30, 0x00]).expect("sig"),
        };
        let der = cert.to_der().expect("cert der");
        let (digest, sig) = detect_alg_from_cert(&der);
        assert_eq!(digest, DigestAlgorithm::Sha512);
        assert_eq!(sig, SignatureAlgorithm::EcdsaP384);
    }
}
