//! Tolerant PDF pre-pass repair, trailer `/Encrypt` detection, and PDF 2.0 versioning.

use std::path::Path;

use lopdf::{Dictionary, Document, Object};
use zunpdf_core::{EncryptionInfo, ZunError, ZunResult};

use crate::strings::decode_pdf_string;

/// Loaded `lopdf` document paired with structural pre-pass telemetry.
pub struct LoadedStructDoc {
    pub doc: Document,
    pub effective_version: String,
    pub encryption: EncryptionInfo,
    pub is_linearized: bool,
}

/// Strip leading garbage bytes before `%PDF-` within the first 2048 bytes (`pdf20-offset-start.pdf`).
#[must_use]
pub fn preprocess_pdf_bytes(raw: &[u8]) -> &[u8] {
    let scan_len = raw.len().min(2048);
    if let Some(offset) = raw[..scan_len]
        .windows(5)
        .position(|window| window == b"%PDF-")
    {
        return &raw[offset..];
    }
    raw
}

fn parse_version_tuple(ver: &str) -> (u32, u32) {
    let mut parts = ver.trim().split('.');
    let major = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1);
    let minor = parts.next().and_then(|s| s.parse().ok()).unwrap_or(4);
    (major, minor)
}

fn read_catalog_version(doc: &Document) -> Option<String> {
    let catalog = doc.catalog().ok()?;
    let ver_obj = catalog.get(b"Version").ok()?;
    match ver_obj {
        Object::Name(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
        Object::String(bytes, _) => Some(decode_pdf_string(bytes)),
        _ => None,
    }
}

fn resolve_dict<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Dictionary> {
    match obj {
        Object::Dictionary(d) => Some(d),
        Object::Reference(id) => doc.get_dictionary(*id).ok(),
        _ => None,
    }
}

fn find_encrypt_dict(doc: &Document) -> Option<&Dictionary> {
    if let Some(d) = doc
        .trailer
        .get(b"Encrypt")
        .ok()
        .and_then(|obj| resolve_dict(doc, obj))
    {
        return Some(d);
    }
    doc.objects.values().find_map(|obj| {
        if let Object::Dictionary(d) = obj
            && d.get(b"Filter")
                .is_ok_and(|f| matches!(f, Object::Name(n) if n == b"Standard"))
            && d.has(b"V")
        {
            Some(d)
        } else {
            None
        }
    })
}

fn read_encryption_info(doc: &Document, empty_pw_unlocked: bool) -> EncryptionInfo {
    let has_encrypt = doc.trailer.has(b"Encrypt") || doc.is_encrypted() || doc.was_encrypted();
    if !has_encrypt {
        return EncryptionInfo {
            is_encrypted: false,
            version: None,
            revision: None,
            has_eff_filter: false,
            unlocked_with_empty_password: false,
        };
    }

    let enc_dict = find_encrypt_dict(doc);

    let version = enc_dict
        .and_then(|d| d.get(b"V").ok())
        .and_then(|o| o.as_i64().ok());
    let revision = enc_dict
        .and_then(|d| d.get(b"R").ok())
        .and_then(|o| o.as_i64().ok());
    let has_eff_filter = enc_dict.is_some_and(|d| d.has(b"EFF"));

    EncryptionInfo {
        is_encrypted: true,
        version,
        revision,
        has_eff_filter,
        unlocked_with_empty_password: empty_pw_unlocked,
    }
}

/// Load PDF bytes from memory with offset pre-stripping, trailer `/Encrypt` detection, and password probing.
pub fn load_document_tolerant_bytes(
    raw: &[u8],
    label: &str,
    passwords: &[&str],
) -> ZunResult<LoadedStructDoc> {
    let sliced = preprocess_pdf_bytes(raw);
    let head = &sliced[..sliced.len().min(2048)];
    let is_linearized = head.windows(10).any(|w| w == b"Linearized");

    let mut doc = Document::load_mem(sliced)
        .map_err(|err| ZunError::Structural(format!("{label}: {err}")))?;

    let was_encrypted = doc.trailer.has(b"Encrypt") || doc.is_encrypted() || doc.was_encrypted();
    let unlocked_empty = was_encrypted && doc.encryption_state.is_some();
    let enc_info = read_encryption_info(&doc, unlocked_empty);

    if doc.is_encrypted() && doc.encryption_state.is_none() {
        let mut decrypted = false;
        for pw in passwords {
            if doc.decrypt(pw).is_ok() {
                decrypted = true;
                break;
            }
        }
        if !decrypted {
            return Err(ZunError::PasswordRequired);
        }
    }

    let mut effective_version = doc.version.clone();
    if let Some(cat_ver) = read_catalog_version(&doc)
        && parse_version_tuple(&cat_ver) > parse_version_tuple(&effective_version)
    {
        effective_version = cat_ver;
    }

    Ok(LoadedStructDoc {
        doc,
        effective_version,
        encryption: enc_info,
        is_linearized,
    })
}

/// Load a PDF from disk with offset pre-stripping, trailer `/Encrypt` detection, and password probing.
pub fn load_document_tolerant(path: &Path, passwords: &[&str]) -> ZunResult<LoadedStructDoc> {
    let raw = std::fs::read(path)?;
    load_document_tolerant_bytes(&raw, &path.display().to_string(), passwords)
}
