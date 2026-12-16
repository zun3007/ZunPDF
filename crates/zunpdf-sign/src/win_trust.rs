//! Windows System Root CA (`ROOT`) & Intermediate (`CA`) trust store loader
//! with RAII `HCERTSTORE` cleanup and cross-platform extra-root test injection.

use underskrift::trust::{TrustStore, TrustStoreSet};
use x509_cert::Certificate;
use x509_cert::der::Decode as _;

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    use windows::Win32::Security::Cryptography::{
        CERT_CONTEXT, CertCloseStore, CertEnumCertificatesInStore, CertOpenSystemStoreW, HCERTSTORE,
    };
    use windows::core::{PCWSTR, w};

    struct CertStoreGuard(HCERTSTORE);

    impl Drop for CertStoreGuard {
        fn drop(&mut self) {
            // SAFETY: `self.0` was opened via `CertOpenSystemStoreW` and is closed once here.
            unsafe {
                let _ = CertCloseStore(Some(self.0), 0);
            }
        }
    }

    pub(super) fn load_store_der_certs(store_name: PCWSTR) -> Vec<Vec<u8>> {
        // SAFETY: Opening a standard Windows read-only certificate store by static wide name.
        let Ok(handle) = (unsafe { CertOpenSystemStoreW(None, store_name) }) else {
            return Vec::new();
        };
        let guard = CertStoreGuard(handle);
        let mut out = Vec::new();
        let mut prev: *const CERT_CONTEXT = std::ptr::null();

        loop {
            // SAFETY: `guard.0` is an open `HCERTSTORE`; `CertEnumCertificatesInStore` frees `prev`.
            let ctx = unsafe { CertEnumCertificatesInStore(guard.0, Some(prev)) };
            if ctx.is_null() {
                break;
            }
            // SAFETY: `ctx` is non-null and valid until the next `CertEnumCertificatesInStore` call.
            let deref = unsafe { &*ctx };
            if !deref.pbCertEncoded.is_null() && deref.cbCertEncoded > 0 {
                // SAFETY: `pbCertEncoded` points to `cbCertEncoded` valid DER bytes.
                let bytes = unsafe {
                    std::slice::from_raw_parts(deref.pbCertEncoded, deref.cbCertEncoded as usize)
                };
                out.push(bytes.to_vec());
            }
            prev = ctx;
        }
        out
    }

    pub(super) fn load_windows_root_and_ca_der() -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
        (
            load_store_der_certs(w!("ROOT")),
            load_store_der_certs(w!("CA")),
        )
    }
}

#[cfg(not(windows))]
mod imp {
    pub(super) fn load_windows_root_and_ca_der() -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
        (Vec::new(), Vec::new())
    }
}

use zunpdf_core::{ZunError, ZunResult};

/// Build a `TrustStoreSet` populated from Windows `"ROOT"` (plus validated `extra_roots_der`),
/// alongside parsed `"CA"` intermediate certificates for local chain bridging.
pub(crate) fn build_trust_store_set(
    extra_roots_der: &[Vec<u8>],
) -> ZunResult<(TrustStoreSet, Vec<Certificate>)> {
    let (win_roots, win_cas) = imp::load_windows_root_and_ca_der();

    let mut sig_store = TrustStore::new();
    let mut tsa_store = TrustStore::new();

    for der in &win_roots {
        let _ = sig_store.add_der_certificate(der);
        let _ = tsa_store.add_der_certificate(der);
    }
    for (idx, der) in extra_roots_der.iter().enumerate() {
        sig_store.add_der_certificate(der).map_err(|e| {
            ZunError::InvalidArgument(format!("Chứng thư gốc bổ sung #{idx} không hợp lệ: {e}"))
        })?;
        tsa_store.add_der_certificate(der).map_err(|e| {
            ZunError::InvalidArgument(format!(
                "Chứng thư TSA gốc bổ sung #{idx} không hợp lệ: {e}"
            ))
        })?;
    }

    let ca_certs: Vec<Certificate> = win_cas
        .iter()
        .filter_map(|der| Certificate::from_der(der).ok())
        .collect();

    let trust_set = TrustStoreSet::new()
        .with_sig_store(sig_store)
        .with_tsa_store(tsa_store);
    Ok((trust_set, ca_certs))
}
