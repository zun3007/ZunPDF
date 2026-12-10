//! Windows CNG (`MY` certificate store) signing backend — supports USB Tokens with Windows CSP/KSP.

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    use std::ffi::c_void;

    use sha2::{Digest as _, Sha256, Sha384, Sha512};
    use underskrift::error::CryptoError;
    use underskrift::{CryptoSigner, DigestAlgorithm, SignatureAlgorithm};
    use windows::Win32::Security::Cryptography::{
        BCRYPT_PKCS1_PADDING_INFO, BCRYPT_SHA256_ALGORITHM, BCRYPT_SHA384_ALGORITHM,
        BCRYPT_SHA512_ALGORITHM, CALG_SHA_256, CALG_SHA_384, CALG_SHA_512, CERT_CONTEXT,
        CERT_KEY_PROV_INFO_PROP_ID, CERT_KEY_SPEC, CERT_NCRYPT_KEY_HANDLE_PROP_ID,
        CERT_NCRYPT_KEY_SPEC, CRYPT_ACQUIRE_PREFER_NCRYPT_KEY_FLAG, CertCloseStore,
        CertEnumCertificatesInStore, CertFreeCertificateContext, CertGetCertificateContextProperty,
        CertOpenSystemStoreW, CryptAcquireCertificatePrivateKey, CryptCreateHash, CryptDestroyHash,
        CryptReleaseContext, CryptSetHashParam, CryptSignHashW, HCERTSTORE,
        HCRYPTPROV_OR_NCRYPT_KEY_HANDLE, HP_HASHVAL, NCRYPT_FLAGS, NCRYPT_HANDLE,
        NCRYPT_KEY_HANDLE, NCRYPT_PAD_PKCS1_FLAG, NCryptFreeObject, NCryptSignHash,
    };
    use windows::core::{BOOL, PCWSTR, w};
    use zunpdf_core::{AvailableCertificate, CertificateSourceKind, ZunError, ZunResult};

    use crate::verify::{detect_alg_from_cert, extract_cert_names};

    struct CertStoreGuard(HCERTSTORE);

    impl Drop for CertStoreGuard {
        fn drop(&mut self) {
            // SAFETY: `self.0` was obtained from `CertOpenSystemStoreW` and is closed once here.
            unsafe {
                let _ = CertCloseStore(Some(self.0), 0);
            }
        }
    }

    struct CertCtxHolder(*const CERT_CONTEXT);

    impl Drop for CertCtxHolder {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was enumerated/retained in `CertEnumCertificatesInStore`.
                unsafe {
                    let _ = CertFreeCertificateContext(Some(self.0));
                }
            }
        }
    }

    struct NCryptGuard(NCRYPT_KEY_HANDLE, bool);

    impl Drop for NCryptGuard {
        fn drop(&mut self) {
            if self.1 {
                // SAFETY: `self.0` is an owned NCRYPT key handle flagged by `caller_free = TRUE`.
                unsafe {
                    let _ = NCryptFreeObject(NCRYPT_HANDLE(self.0.0));
                }
            }
        }
    }

    struct CspGuard(usize, bool);

    impl Drop for CspGuard {
        fn drop(&mut self) {
            if self.1 && self.0 != 0 {
                // SAFETY: `self.0` is an owned `HCRYPTPROV` flagged by `caller_free = TRUE`.
                unsafe {
                    let _ = CryptReleaseContext(self.0, 0);
                }
            }
        }
    }

    struct HashGuard(usize);

    impl Drop for HashGuard {
        fn drop(&mut self) {
            if self.0 != 0 {
                // SAFETY: `self.0` was created by `CryptCreateHash`.
                unsafe {
                    let _ = CryptDestroyHash(self.0);
                }
            }
        }
    }

    fn cert_der_slice(ctx: *const CERT_CONTEXT) -> Option<Vec<u8>> {
        if ctx.is_null() {
            return None;
        }
        // SAFETY: `ctx` is a valid non-null `CERT_CONTEXT` pointer owned by current iteration/holder.
        let deref = unsafe { &*ctx };
        if deref.pbCertEncoded.is_null() || deref.cbCertEncoded == 0 {
            return None;
        }
        // SAFETY: `pbCertEncoded` points to `cbCertEncoded` valid bytes inside Windows cert store buffer.
        let bytes = unsafe {
            std::slice::from_raw_parts(deref.pbCertEncoded, deref.cbCertEncoded as usize)
        };
        Some(bytes.to_vec())
    }

    fn cert_has_private_key_metadata(ctx: *const CERT_CONTEXT) -> bool {
        let mut prov_len: u32 = 0;
        // SAFETY: Query key-provider metadata size without triggering PIN prompt on USB Tokens.
        let has_prov_info = unsafe {
            CertGetCertificateContextProperty(
                ctx,
                CERT_KEY_PROV_INFO_PROP_ID,
                None,
                &raw mut prov_len,
            )
        }
        .is_ok()
            && prov_len > 0;
        if has_prov_info {
            return true;
        }
        let mut key_len: u32 = 0;
        // SAFETY: Query ephemeral/KSP key-handle property size when provider info isn't present.
        unsafe {
            CertGetCertificateContextProperty(
                ctx,
                CERT_NCRYPT_KEY_HANDLE_PROP_ID,
                None,
                &raw mut key_len,
            )
        }
        .is_ok()
            && key_len > 0
    }

    /// List signing certificates in the current user's Windows `"MY"` store that have a private key.
    pub fn list_windows_store_certs() -> ZunResult<Vec<AvailableCertificate>> {
        // SAFETY: Opening `"MY"` current user store read-only is standard Win32 API usage.
        let store = unsafe { CertOpenSystemStoreW(None, w!("MY")) }.map_err(|e| {
            ZunError::InvalidArgument(format!("Không mở được Windows MY store: {e}"))
        })?;
        let _store_guard = CertStoreGuard(store);

        let mut out = Vec::new();
        let mut prev: Option<*const CERT_CONTEXT> = None;
        loop {
            // SAFETY: `store` is valid until `_store_guard` drops; `prev` came from previous iteration.
            let ctx = unsafe { CertEnumCertificatesInStore(store, prev) };
            if ctx.is_null() {
                break;
            }
            prev = Some(ctx);

            if !cert_has_private_key_metadata(ctx) {
                continue;
            }

            if let Some(der) = cert_der_slice(ctx) {
                let (cn, issuer, valid_to, thumbprint) = extract_cert_names(&der);
                let serial_hex = thumbprint.chars().take(16).collect();
                out.push(AvailableCertificate {
                    source: CertificateSourceKind::WindowsStore,
                    id: thumbprint,
                    common_name: if cn.is_empty() {
                        "Chứng thư Windows".to_string()
                    } else {
                        cn
                    },
                    issuer,
                    valid_to,
                    serial_hex,
                    provider_hint: "Windows Certificate Store (USB Token / CNG)".to_string(),
                    module_path: None,
                    slot_id: None,
                });
            }
        }
        Ok(out)
    }

    pub struct WindowsStoreSigner {
        cert_der: Vec<u8>,
        thumbprint: String,
        digest_alg: DigestAlgorithm,
        sig_alg: SignatureAlgorithm,
    }

    impl WindowsStoreSigner {
        pub fn from_thumbprint(thumbprint_hex: &str) -> ZunResult<Self> {
            let needle = thumbprint_hex.trim().to_ascii_uppercase();
            // SAFETY: Read-only lookup inside Windows Personal `"MY"` certificate store.
            let store = unsafe { CertOpenSystemStoreW(None, w!("MY")) }
                .map_err(|e| ZunError::InvalidArgument(format!("Windows MY store error: {e}")))?;
            let _store_guard = CertStoreGuard(store);

            let mut prev: Option<*const CERT_CONTEXT> = None;
            loop {
                // SAFETY: Valid store handle while `_store_guard` lives.
                let ctx = unsafe { CertEnumCertificatesInStore(store, prev) };
                if ctx.is_null() {
                    break;
                }
                prev = Some(ctx);
                if let Some(der) = cert_der_slice(ctx) {
                    let (_, _, _, fp) = extract_cert_names(&der);
                    if fp == needle {
                        let _ctx_guard = CertCtxHolder(ctx);
                        let (digest_alg, sig_alg) = detect_alg_from_cert(&der);
                        return Ok(Self {
                            cert_der: der,
                            thumbprint: fp,
                            digest_alg,
                            sig_alg,
                        });
                    }
                }
            }

            Err(ZunError::InvalidArgument(format!(
                "Không tìm thấy chứng thư Windows với thumbprint: {thumbprint_hex}"
            )))
        }

        fn sign_digest_internal(&self, hash: &[u8]) -> Result<Vec<u8>, CryptoError> {
            // SAFETY: Open Windows `"MY"` store and locate matching certificate by SHA-256 thumbprint.
            let store = unsafe { CertOpenSystemStoreW(None, w!("MY")) }
                .map_err(|e| CryptoError::SigningFailed(format!("Windows store error: {e}")))?;
            let _store_guard = CertStoreGuard(store);

            let mut target_ctx: Option<CertCtxHolder> = None;
            let mut prev: Option<*const CERT_CONTEXT> = None;
            loop {
                // SAFETY: Valid store handle until `_store_guard` drops.
                let ctx = unsafe { CertEnumCertificatesInStore(store, prev) };
                if ctx.is_null() {
                    break;
                }
                if let Some(der) = cert_der_slice(ctx)
                    && extract_cert_names(&der).3 == self.thumbprint
                {
                    target_ctx = Some(CertCtxHolder(ctx));
                    break;
                }
                prev = Some(ctx);
            }

            let holder = target_ctx.ok_or_else(|| {
                CryptoError::Certificate("Certificate disappeared from store".into())
            })?;
            let mut handle = HCRYPTPROV_OR_NCRYPT_KEY_HANDLE::default();
            let mut key_spec = CERT_KEY_SPEC::default();
            let mut caller_free = BOOL::default();

            // SAFETY: Acquire CNG or legacy CSP private key handle (allows PIN UI for USB Token).
            unsafe {
                CryptAcquireCertificatePrivateKey(
                    holder.0,
                    CRYPT_ACQUIRE_PREFER_NCRYPT_KEY_FLAG,
                    None,
                    &raw mut handle,
                    Some(&raw mut key_spec),
                    Some(&raw mut caller_free),
                )
            }
            .map_err(|e| {
                CryptoError::SigningFailed(format!("Không truy cập được khóa riêng: {e}"))
            })?;

            if key_spec == CERT_NCRYPT_KEY_SPEC {
                let _key_guard = NCryptGuard(NCRYPT_KEY_HANDLE(handle.0), caller_free.as_bool());
                return sign_via_ncrypt(
                    NCRYPT_KEY_HANDLE(handle.0),
                    self.sig_alg,
                    self.digest_alg,
                    hash,
                );
            }

            let _csp_guard = CspGuard(handle.0, caller_free.as_bool());
            sign_via_legacy_csp(handle.0, key_spec.0, self.digest_alg, hash)
        }
    }

    fn sign_via_ncrypt(
        key: NCRYPT_KEY_HANDLE,
        sig_alg: SignatureAlgorithm,
        digest_alg: DigestAlgorithm,
        hash: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        let alg_pwstr: PCWSTR = match digest_alg {
            DigestAlgorithm::Sha384 => BCRYPT_SHA384_ALGORITHM,
            DigestAlgorithm::Sha512 => BCRYPT_SHA512_ALGORITHM,
            _ => BCRYPT_SHA256_ALGORITHM,
        };
        let pkcs1_pad = BCRYPT_PKCS1_PADDING_INFO {
            pszAlgId: alg_pwstr,
        };
        let (pad_ptr, flags) = match sig_alg {
            SignatureAlgorithm::RsaPkcs1v15 => (
                Some((&raw const pkcs1_pad).cast::<c_void>()),
                NCRYPT_PAD_PKCS1_FLAG,
            ),
            _ => (None, NCRYPT_FLAGS(0)),
        };

        let mut needed: u32 = 0;
        // SAFETY: Query required signature buffer size cleanly.
        unsafe { NCryptSignHash(key, pad_ptr, hash, None, &raw mut needed, flags) }
            .map_err(|e| CryptoError::SigningFailed(format!("NCrypt size query: {e}")))?;
        let mut sig = vec![0u8; needed as usize];
        // SAFETY: `sig` has exact `needed` bytes allocated.
        unsafe {
            NCryptSignHash(
                key,
                pad_ptr,
                hash,
                Some(sig.as_mut_slice()),
                &raw mut needed,
                flags,
            )
        }
        .map_err(|e| CryptoError::SigningFailed(format!("NCryptSignHash failed: {e}")))?;
        sig.truncate(needed as usize);
        if matches!(
            sig_alg,
            SignatureAlgorithm::EcdsaP256 | SignatureAlgorithm::EcdsaP384
        ) {
            return Ok(super::p1363_to_asn1_der(&sig));
        }
        Ok(sig)
    }

    fn sign_via_legacy_csp(
        hprov: usize,
        key_spec: u32,
        digest_alg: DigestAlgorithm,
        hash: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        let (alg_id, expected_len) = match digest_alg {
            DigestAlgorithm::Sha384 => (CALG_SHA_384, 48),
            DigestAlgorithm::Sha512 => (CALG_SHA_512, 64),
            _ => (CALG_SHA_256, 32),
        };
        if hash.len() != expected_len {
            return Err(CryptoError::SigningFailed(format!(
                "Độ dài digest không khớp ({} != {expected_len})",
                hash.len()
            )));
        }
        let mut csp_hash: usize = 0;
        // SAFETY: Legacy CryptoAPI hash creation on acquired CSP provider.
        unsafe { CryptCreateHash(hprov, alg_id, 0, 0, &raw mut csp_hash) }
            .map_err(|e| CryptoError::SigningFailed(format!("CryptCreateHash: {e}")))?;
        let _hash_guard = HashGuard(csp_hash);

        // SAFETY: Set pre-computed digest directly into `HP_HASHVAL`.
        unsafe { CryptSetHashParam(csp_hash, HP_HASHVAL, hash.as_ptr(), 0) }
            .map_err(|e| CryptoError::SigningFailed(format!("CryptSetHashParam: {e}")))?;

        let mut sig_len: u32 = 0;
        // SAFETY: Query signature length.
        unsafe { CryptSignHashW(csp_hash, key_spec, None, 0, None, &raw mut sig_len) }
            .map_err(|e| CryptoError::SigningFailed(format!("CryptSignHashW size: {e}")))?;
        let mut sig = vec![0u8; sig_len as usize];
        // SAFETY: Write signature bytes; CryptoAPI returns RSA signature in little-endian byte order.
        unsafe {
            CryptSignHashW(
                csp_hash,
                key_spec,
                None,
                0,
                Some(sig.as_mut_ptr()),
                &raw mut sig_len,
            )
        }
        .map_err(|e| CryptoError::SigningFailed(format!("CryptSignHashW: {e}")))?;
        sig.truncate(sig_len as usize);
        sig.reverse();
        Ok(sig)
    }

    impl CryptoSigner for WindowsStoreSigner {
        fn sign_hash(&self, hash: &[u8]) -> Result<Vec<u8>, CryptoError> {
            self.sign_digest_internal(hash)
        }

        fn sign_data(&self, data: &[u8]) -> Result<Vec<u8>, CryptoError> {
            let digest = match self.digest_alg {
                DigestAlgorithm::Sha384 => Sha384::digest(data).to_vec(),
                DigestAlgorithm::Sha512 => Sha512::digest(data).to_vec(),
                _ => Sha256::digest(data).to_vec(),
            };
            self.sign_digest_internal(&digest)
        }

        fn certificate_der(&self) -> &[u8] {
            &self.cert_der
        }

        fn certificate_chain_der(&self) -> Vec<&[u8]> {
            vec![&self.cert_der]
        }

        fn digest_algorithm(&self) -> DigestAlgorithm {
            self.digest_alg
        }

        fn signature_algorithm(&self) -> SignatureAlgorithm {
            self.sig_alg
        }
    }
}

use std::path::Path;

use zunpdf_core::{AvailableCertificate, DigitalSignRequest, DigitalSignResult, ZunResult};

/// Enumerate Windows Personal `"MY"` store certificates with private keys (empty on non-Windows).
pub fn list_windows_store_certs() -> ZunResult<Vec<AvailableCertificate>> {
    #[cfg(windows)]
    {
        imp::list_windows_store_certs()
    }
    #[cfg(not(windows))]
    {
        Ok(Vec::new())
    }
}

/// Sign a PDF using a certificate selected from Windows Personal store (CNG / USB Token CSP).
pub fn sign_pdf_with_windows_cert(
    input_path: &Path,
    out_path: &Path,
    req: &DigitalSignRequest,
) -> ZunResult<DigitalSignResult> {
    #[cfg(windows)]
    {
        let signer = imp::WindowsStoreSigner::from_thumbprint(&req.cert_path_or_id)?;
        crate::pkcs12::run_pdf_signer_blocking(input_path, out_path, req, &signer)
    }
    #[cfg(not(windows))]
    {
        let _ = (input_path, out_path, req);
        Err(zunpdf_core::ZunError::InvalidArgument(
            "Windows Certificate Store chỉ hỗ trợ trên Windows".to_string(),
        ))
    }
}

fn encode_der_integer(raw: &[u8]) -> Vec<u8> {
    let stripped = raw
        .iter()
        .position(|&b| b != 0)
        .map_or(&raw[raw.len().saturating_sub(1)..], |idx| &raw[idx..]);
    let needs_pad = stripped.first().is_some_and(|&b| b & 0x80 != 0);
    let len = stripped.len() + usize::from(needs_pad);
    let mut out = Vec::with_capacity(2 + len);
    out.push(0x02);
    out.push(len as u8);
    if needs_pad {
        out.push(0x00);
    }
    out.extend_from_slice(stripped);
    out
}

/// Convert raw fixed-width IEEE P1363 `(r || s)` ECDSA signature into ASN.1 DER `SEQUENCE`.
#[must_use]
pub fn p1363_to_asn1_der(p1363: &[u8]) -> Vec<u8> {
    if p1363.is_empty() || p1363.len() % 2 != 0 {
        return p1363.to_vec();
    }
    let half = p1363.len() / 2;
    let r_der = encode_der_integer(&p1363[..half]);
    let s_der = encode_der_integer(&p1363[half..]);
    let seq_len = r_der.len() + s_der.len();
    let mut out = Vec::with_capacity(3 + seq_len);
    out.push(0x30);
    if seq_len >= 128 {
        out.push(0x81);
    }
    out.push(seq_len as u8);
    out.extend_from_slice(&r_der);
    out.extend_from_slice(&s_der);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_p1363_ecdsa_signature_to_asn1_der() {
        let mut raw = [0u8; 64];
        raw[0] = 0x80; // needs leading 0x00 sign pad
        raw[32] = 0x00;
        raw[33] = 0x42; // leading zero stripped
        let der = p1363_to_asn1_der(&raw);
        assert_eq!(der[0], 0x30);
        // r: 0x02 0x21 0x00 0x80 ... (35 bytes); s: 0x02 0x1F 0x42 ... (33 bytes)
        assert_eq!(der[1], 68);
        assert_eq!(&der[2..5], &[0x02, 0x21, 0x00]);
    }
}
