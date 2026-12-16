//! Cryptographic & 4-class digital signature verification powered by `underskrift` + `zunpdf-struct`.

use std::path::Path;

use sha2::{Digest as _, Sha256};
use underskrift::SignatureVerifier;
use underskrift::trust::{TrustStore, build_chain_from_pool, trust_anchor_subjects};
use underskrift::verify::{CertValidity, CryptoValidity, SignatureType};
use underskrift::{DigestAlgorithm, SignatureAlgorithm};
use x509_cert::Certificate;
use x509_cert::der::Decode as _;
use zunpdf_core::{
    SignatureClass, SignatureTrustLevel, SignatureVerificationReport, VerifiedSignatureEntry,
    ZunError, ZunResult,
};
use zunpdf_struct::inspect_structure_bytes;

use crate::win_trust::build_trust_store_set;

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

fn split_dn_components(dn: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut escaped = false;
    for ch in dn.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' if !in_quotes => escaped = true,
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => {
                parts.push(std::mem::take(&mut cur));
            }
            other => cur.push(other),
        }
    }
    if !cur.is_empty() {
        parts.push(cur);
    }
    parts
}

pub(crate) fn pick_cn(dn: &str) -> String {
    for part in split_dn_components(dn) {
        let trimmed = part.trim();
        if trimmed.len() >= 3 && trimmed[..3].eq_ignore_ascii_case("CN=") {
            return trimmed[3..].trim().to_string();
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

fn push_unique_subject(out: &mut Vec<String>, label: &str) {
    let trimmed = label.trim();
    if !trimmed.is_empty() && out.last().is_none_or(|prev| prev != trimmed) {
        out.push(trimmed.to_string());
    }
}

fn try_bridge_with_windows_ca(
    signer_der: Option<&[u8]>,
    embedded_der: &[Vec<u8>],
    ca_intermediates: &[Certificate],
    sig_store: Option<&TrustStore>,
    validation_time: Option<der::DateTime>,
) -> Option<(Vec<Certificate>, String)> {
    let store = sig_store?;
    let signer = Certificate::from_der(signer_der?).ok()?;
    let mut pool: Vec<Certificate> = embedded_der
        .iter()
        .filter_map(|d| Certificate::from_der(d).ok())
        .collect();
    pool.extend(ca_intermediates.iter().cloned());
    let anchor_subjects = trust_anchor_subjects(store);
    let chain = build_chain_from_pool(&signer, &pool, &anchor_subjects, None).ok()?;
    let anchor = store.verify_chain(&chain, validation_time).ok()?;
    let anchor_name = anchor.tbs_certificate.subject.to_string();
    Some((chain, anchor_name))
}

fn collect_chain_subjects(
    signer_der: Option<&[u8]>,
    embedded_der: &[Vec<u8>],
    bridged_chain: Option<&[Certificate]>,
    trust_anchor: Option<&str>,
) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(chain) = bridged_chain {
        for cert in chain {
            let label = pick_cn(&cert.tbs_certificate.subject.to_string());
            push_unique_subject(&mut out, &label);
        }
    } else {
        if let Some(der) = signer_der {
            let (subj, _, _, _) = extract_cert_names(der);
            push_unique_subject(&mut out, &subj);
        }
        for der in embedded_der {
            let (subj, _, _, _) = extract_cert_names(der);
            push_unique_subject(&mut out, &subj);
        }
    }
    if let Some(anchor) = trust_anchor {
        push_unique_subject(&mut out, &pick_cn(anchor));
    }
    out
}

fn parse_rfc3339_to_der_time(rfc3339: Option<&str>) -> Option<der::DateTime> {
    let s = rfc3339?;
    if s.len() < 19 {
        return None;
    }
    der::DateTime::new(
        s[0..4].parse().ok()?,
        s[5..7].parse().ok()?,
        s[8..10].parse().ok()?,
        s[11..13].parse().ok()?,
        s[14..16].parse().ok()?,
        s[17..19].parse().ok()?,
    )
    .ok()
}

fn resolve_chain_trust(
    sig: &underskrift::verify::SignatureVerificationResult,
    integrity_valid: bool,
    sig_store: Option<&TrustStore>,
    ca_intermediates: &[Certificate],
) -> (
    SignatureTrustLevel,
    Option<Vec<Certificate>>,
    Option<String>,
) {
    if !integrity_valid || !sig.covers_whole_document {
        return (
            SignatureTrustLevel::TamperedOrPartial,
            None,
            sig.trust_anchor.clone(),
        );
    }
    let cert_time_or_revocation_bad = matches!(
        sig.certificate_validity,
        CertValidity::Expired | CertValidity::NotYetValid | CertValidity::Revoked(_)
    );
    if cert_time_or_revocation_bad {
        return (SignatureTrustLevel::ValidSignatureUntrustedCa, None, None);
    }
    if sig.chain_trusted {
        return (
            SignatureTrustLevel::VerifiedTrusted,
            None,
            sig.trust_anchor.clone(),
        );
    }
    let can_bridge = !ca_intermediates.is_empty()
        && matches!(
            sig.certificate_validity,
            CertValidity::ChainIncomplete | CertValidity::UntrustedRoot
        );
    let val_time = sig.validation_time_used.map(|dt| dt.to_rfc3339());
    if can_bridge
        && let Some((chain, anchor)) = try_bridge_with_windows_ca(
            sig.signer_cert_der.as_deref(),
            &sig.chain_certs_der,
            ca_intermediates,
            sig_store,
            parse_rfc3339_to_der_time(val_time.as_deref()),
        )
    {
        return (
            SignatureTrustLevel::VerifiedTrusted,
            Some(chain),
            Some(anchor),
        );
    }
    (SignatureTrustLevel::ValidSignatureUntrustedCa, None, None)
}

fn build_verified_entry(
    sig: &underskrift::verify::SignatureVerificationResult,
    sig_store: Option<&TrustStore>,
    ca_intermediates: &[Certificate],
) -> VerifiedSignatureEntry {
    let (cert_subject, cert_issuer, _, _) = sig
        .signer_cert_der
        .as_deref()
        .map_or_else(Default::default, extract_cert_names);
    let signer_name = sig
        .signer_name
        .clone()
        .filter(|s| !s.trim().is_empty())
        .map(|s| pick_cn(&s))
        .filter(|s| !s.is_empty())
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

    let (trust_level, bridged_chain, trust_anchor) =
        resolve_chain_trust(sig, integrity_valid, sig_store, ca_intermediates);

    let has_tsa_timestamp = is_ts
        || sig.timestamp_token_der.is_some()
        || sig
            .timestamp_time
            .as_deref()
            .is_some_and(|t| !t.trim().is_empty());

    let chain_subjects = collect_chain_subjects(
        sig.signer_cert_der.as_deref(),
        &sig.chain_certs_der,
        bridged_chain.as_deref(),
        trust_anchor.as_deref(),
    );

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
        trust_level,
        chain_subjects,
        has_tsa_timestamp,
    }
}

/// Verify all digital signatures inside raw PDF bytes against the Windows System Root CA store.
pub fn verify_pdf_signatures_bytes(
    pdf_bytes: &[u8],
    label: &str,
    extra_roots_der: &[Vec<u8>],
) -> ZunResult<SignatureVerificationReport> {
    let structural = inspect_structure_bytes(pdf_bytes, label, &[]).ok();
    let has_ur3 = structural.as_ref().is_some_and(|s| {
        s.signatures
            .iter()
            .any(|cls| matches!(cls, SignatureClass::UsageRightsUr3))
    });

    let (trust, ca_intermediates) = build_trust_store_set(extra_roots_der)?;
    let verifier = SignatureVerifier::new(&trust);
    let mut entries = Vec::new();

    match verifier.verify_pdf(pdf_bytes) {
        Ok(report) => entries.extend(
            report
                .signatures
                .iter()
                .map(|sig| build_verified_entry(sig, trust.sig(), &ca_intermediates)),
        ),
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
                        trust_level: SignatureTrustLevel::Unknown,
                        chain_subjects: Vec::new(),
                        has_tsa_timestamp: matches!(cls, SignatureClass::DocTimestamp),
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
            trust_level: SignatureTrustLevel::Unknown,
            chain_subjects: Vec::new(),
            has_tsa_timestamp: false,
        });
    }

    let crypto_entries: Vec<&VerifiedSignatureEntry> =
        entries.iter().filter(|e| !e.is_usage_rights_only).collect();
    let has_tampered = crypto_entries.iter().any(|e| {
        !e.integrity_valid || matches!(e.trust_level, SignatureTrustLevel::TamperedOrPartial)
    });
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

/// Verify all digital signatures against the Windows System Root CA store (plus any extra roots).
pub fn verify_with_extra_roots(
    path: &Path,
    extra_roots_der: &[Vec<u8>],
) -> ZunResult<SignatureVerificationReport> {
    let pdf_bytes = std::fs::read(path)?;
    let label = path.display().to_string();
    verify_pdf_signatures_bytes(&pdf_bytes, &label, extra_roots_der)
}

/// Verify all digital signatures against the Windows System Root CA store and separate `/UR3`.
pub fn verify_pdf_signatures(path: &Path) -> ZunResult<SignatureVerificationReport> {
    verify_with_extra_roots(path, &[])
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
