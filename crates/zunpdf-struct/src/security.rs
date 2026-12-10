//! AES-256 PDF 2.0 encryption (V5/R6) and password removal using `lopdf`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::encryption::{EncryptionState, EncryptionVersion, Permissions};
use lopdf::{Document, LoadOptions, Object};
use zunpdf_core::{ProtectOptions, ZunError, ZunResult, atomic_replace_file, next_temp_seq};

use crate::repair::preprocess_pdf_bytes;

fn load_with_optional_password(input: &Path, password: Option<&str>) -> ZunResult<Document> {
    let raw = std::fs::read(input)?;
    let sliced = preprocess_pdf_bytes(&raw);
    let mut doc = match password {
        Some(pw) => Document::load_mem_with_options(sliced, LoadOptions::with_password(pw)),
        None => Document::load_mem(sliced),
    }
    .map_err(|err| {
        let msg = err.to_string().to_ascii_lowercase();
        if msg.contains("password") || msg.contains("decrypt") {
            ZunError::PasswordRequired
        } else {
            ZunError::Structural(format!("{}: {err}", input.display()))
        }
    })?;

    if doc.is_encrypted() && doc.encryption_state.is_none() {
        let Some(pw) = password else {
            return Err(ZunError::PasswordRequired);
        };
        doc.decrypt(pw).map_err(|_| ZunError::PasswordRequired)?;
    }
    if doc.get_pages().is_empty() {
        return Err(ZunError::Structural(format!(
            "No readable pages found in {}",
            input.display()
        )));
    }
    Ok(doc)
}

fn build_permissions(options: &ProtectOptions) -> Permissions {
    let mut perms = Permissions::COPYABLE_FOR_ACCESSIBILITY;
    if options.allow_print {
        perms |= Permissions::PRINTABLE | Permissions::PRINTABLE_IN_HIGH_QUALITY;
    }
    if options.allow_copy {
        perms |= Permissions::COPYABLE;
    }
    if options.allow_modify {
        perms |= Permissions::MODIFIABLE
            | Permissions::ANNOTABLE
            | Permissions::FILLABLE
            | Permissions::ASSEMBLABLE;
    }
    perms
}

struct TempPathGuard(Option<PathBuf>);

impl TempPathGuard {
    fn new(path: PathBuf) -> Self {
        Self(Some(path))
    }

    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for TempPathGuard {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn write_doc_atomic(doc: &mut Document, output: &Path, err_label: &str) -> ZunResult<()> {
    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes)
        .map_err(|err| ZunError::Structural(format!("{err_label}: {err}")))?;
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let seq = next_temp_seq();
    let name = output
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("output.pdf");
    let tmp = output.with_file_name(format!(".{name}.{pid}.{nanos}.{seq}.zunpdf.tmp"));
    let mut guard = TempPathGuard::new(tmp.clone());
    std::fs::write(&tmp, &bytes)?;
    atomic_replace_file(&tmp, output)?;
    guard.disarm();
    Ok(())
}

fn apply_aes256_to_doc(doc: &mut Document, options: &ProtectOptions) -> ZunResult<()> {
    if options.user_password.is_empty() && options.owner_password.is_empty() {
        return Err(ZunError::InvalidArgument(
            "At least a user or owner password must be provided".to_string(),
        ));
    }
    doc.trailer.remove(b"Encrypt");
    doc.encryption_state = None;
    doc.version = "2.0".to_string();

    let mut file_key = [0u8; 32];
    getrandom::fill(&mut file_key)
        .map_err(|err| ZunError::Structural(format!("OS RNG unavailable: {err}")))?;

    let mut crypt_filters: BTreeMap<Vec<u8>, Arc<dyn CryptFilter>> = BTreeMap::new();
    crypt_filters.insert(b"StdCF".to_vec(), Arc::new(Aes256CryptFilter));

    let owner_pw = if options.owner_password.is_empty() {
        options.user_password.as_str()
    } else {
        options.owner_password.as_str()
    };

    let state = EncryptionState::try_from(EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters,
        file_encryption_key: &file_key,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: owner_pw,
        user_password: &options.user_password,
        permissions: build_permissions(options),
    })
    .map_err(|err| ZunError::Structural(format!("Failed to build AES-256 state: {err}")))?;

    doc.encrypt(&state)
        .map_err(|err| ZunError::Structural(format!("PDF AES-256 encryption failed: {err}")))?;

    // Standard xref rewrite ensures readers open trailer /Encrypt deterministically.
    if doc.trailer.get(b"ID").is_err() {
        let mut doc_id = [0u8; 32];
        getrandom::fill(&mut doc_id)
            .map_err(|err| ZunError::Structural(format!("OS RNG unavailable: {err}")))?;
        doc.trailer.set(
            "ID",
            vec![
                Object::string_literal(&doc_id[..16]),
                Object::string_literal(&doc_id[16..]),
            ],
        );
    }
    Ok(())
}

/// Encrypt serialized in-memory PDF bytes with AES-256 (`V=5, R=6`).
pub fn encrypt_pdf_bytes_aes256(bytes: &[u8], options: &ProtectOptions) -> ZunResult<Vec<u8>> {
    let sliced = preprocess_pdf_bytes(bytes);
    let mut doc = if options.user_password.is_empty() {
        Document::load_mem(sliced)
    } else {
        Document::load_mem_with_options(sliced, LoadOptions::with_password(&options.user_password))
            .or_else(|_| Document::load_mem(sliced))
    }
    .map_err(|err| ZunError::Structural(format!("Re-encrypt load failed: {err}")))?;

    if doc.is_encrypted() && doc.encryption_state.is_none() && !options.user_password.is_empty() {
        doc.decrypt(&options.user_password)
            .map_err(|_| ZunError::PasswordRequired)?;
    }
    if doc.get_pages().is_empty() {
        return Err(ZunError::Structural(
            "Re-encrypt produced zero readable pages".to_string(),
        ));
    }
    apply_aes256_to_doc(&mut doc, options)?;
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|err| ZunError::Structural(format!("Re-encrypt save failed: {err}")))?;
    Ok(out)
}

/// Encrypt a PDF with AES-256 (PDF 2.0 `V=5, R=6`) and write atomically to `output`.
pub fn encrypt_pdf_aes256(
    input: &Path,
    existing_password: Option<&str>,
    options: &ProtectOptions,
    output: &Path,
) -> ZunResult<()> {
    let mut doc = load_with_optional_password(input, existing_password)?;
    apply_aes256_to_doc(&mut doc, options)?;
    write_doc_atomic(&mut doc, output, "Failed writing encrypted PDF")
}

/// Decrypt a password-protected PDF and save an unlocked copy atomically to `output`.
pub fn decrypt_pdf_file(input: &Path, password: &str, output: &Path) -> ZunResult<()> {
    let mut doc = load_with_optional_password(input, Some(password))?;
    if doc.is_encrypted() {
        return Err(ZunError::PasswordRequired);
    }
    doc.trailer.remove(b"Encrypt");
    doc.encryption_state = None;
    write_doc_atomic(&mut doc, output, "Failed writing unlocked PDF")
}
