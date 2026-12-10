//! Direct PKCS#11 USB Token enumeration and signing via `cryptoki` (VNPT-CA, Viettel-CA, BKAV-CA, FPT-CA).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use cryptoki::context::{CInitializeArgs, CInitializeFlags, Pkcs11};
use cryptoki::mechanism::Mechanism;
use cryptoki::object::{Attribute, AttributeType, CertificateType, ObjectClass};
use cryptoki::session::{Session, UserType};
use cryptoki::slot::Slot;
use cryptoki::types::RawAuthPin;
use sha2::{Digest as _, Sha256, Sha384, Sha512};
use underskrift::error::CryptoError;
use underskrift::{CryptoSigner, DigestAlgorithm, SignatureAlgorithm};
use zeroize::Zeroizing;
use zunpdf_core::{
    AvailableCertificate, CertificateSourceKind, DigitalSignRequest, DigitalSignResult, ZunError,
    ZunResult,
};

use crate::pkcs12::run_pdf_signer_blocking;
use crate::verify::{detect_alg_from_cert, extract_cert_names, hex_encode};
use crate::windows_cng::p1363_to_asn1_der;

const ENV_PKCS11_MODULE: &str = "ZUNPDF_PKCS11_MODULE";

const DEFAULT_VN_PKCS11_NAMES: &[&str] = &[
    "vnpt-ca_v6_csp11.dll",
    "vnptca_p11_v6.dll",
    "viettel-ca_v6.dll",
    "viettel-ca_v4.dll",
    "bkavca_csp11.dll",
    "bkav_csp11.dll",
    "fptca_v3.dll",
    "eToken.dll",
    "eps2003csp11.dll",
];

/// ASN.1 DER `DigestInfo` prefix for SHA-256.
const SHA256_DIGEST_INFO_PREFIX: &[u8] = &[
    0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01, 0x05,
    0x00, 0x04, 0x20,
];

/// ASN.1 DER `DigestInfo` prefix for SHA-384.
const SHA384_DIGEST_INFO_PREFIX: &[u8] = &[
    0x30, 0x41, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x02, 0x05,
    0x00, 0x04, 0x30,
];

/// ASN.1 DER `DigestInfo` prefix for SHA-512.
const SHA512_DIGEST_INFO_PREFIX: &[u8] = &[
    0x30, 0x51, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x03, 0x05,
    0x00, 0x04, 0x40,
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct ModuleInitState {
    refcount: usize,
    initialized_by_us: bool,
}

/// Global lock serializing PKCS#11 `C_Initialize` / `C_Finalize` lifecycle calls and active
/// session-group reference counts per normalized module path across threads.
static PKCS11_INIT_LOCK: LazyLock<Mutex<HashMap<String, ModuleInitState>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn normalize_module_key(module_path: &Path) -> String {
    let canon = std::fs::canonicalize(module_path).unwrap_or_else(|_| module_path.to_path_buf());
    let raw = canon.to_string_lossy();
    if cfg!(windows) {
        raw.to_ascii_lowercase()
    } else {
        raw.into_owned()
    }
}

fn acquire_module_init_slot(
    map: &mut HashMap<String, ModuleInitState>,
    module_key: &str,
    init_fn: impl FnOnce() -> ZunResult<bool>,
) -> ZunResult<()> {
    let cur = map.get(module_key).copied().unwrap_or_default();
    if cur.refcount == 0 {
        let initialized_by_us = init_fn()?;
        map.insert(
            module_key.to_string(),
            ModuleInitState {
                refcount: 1,
                initialized_by_us,
            },
        );
    } else {
        map.insert(
            module_key.to_string(),
            ModuleInitState {
                refcount: cur.refcount.saturating_add(1),
                initialized_by_us: cur.initialized_by_us,
            },
        );
    }
    Ok(())
}

fn release_module_init_slot(map: &mut HashMap<String, ModuleInitState>, module_key: &str) -> bool {
    let Some(cur) = map.get_mut(module_key) else {
        return false;
    };
    if cur.refcount <= 1 {
        let should_finalize = cur.initialized_by_us;
        map.remove(module_key);
        should_finalize
    } else {
        cur.refcount -= 1;
        false
    }
}

fn validate_pkcs11_module_path(raw: &str) -> ZunResult<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("\\\\")
        || trimmed.starts_with("//")
        || trimmed.contains('\0')
    {
        return Err(ZunError::InvalidArgument(
            "Đường dẫn trình điều khiển PKCS#11 không hợp lệ".into(),
        ));
    }
    let canon = std::fs::canonicalize(Path::new(trimmed))
        .map_err(|e| ZunError::InvalidArgument(format!("Không tìm thấy thư viện PKCS#11: {e}")))?;
    if !canon.is_file() {
        return Err(ZunError::InvalidArgument(
            "Trình điều khiển PKCS#11 phải là tệp thư viện".into(),
        ));
    }
    let ext_ok = canon
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "dll" | "so" | "dylib"));
    if !ext_ok {
        return Err(ZunError::InvalidArgument(
            "Thư viện PKCS#11 phải có phần mở rộng .dll/.so/.dylib".into(),
        ));
    }
    let trusted_roots = trusted_driver_roots();
    if !trusted_roots.iter().any(|root| canon.starts_with(root)) {
        return Err(ZunError::InvalidArgument(
            "Chỉ cho phép nạp trình điều khiển PKCS#11 từ thư mục hệ thống hoặc Program Files"
                .into(),
        ));
    }
    Ok(canon)
}

fn trusted_driver_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if cfg!(windows) {
        let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
        for sub in [
            Path::new(&sys_root).join("System32"),
            Path::new(&sys_root).join("SysWOW64"),
        ] {
            if let Ok(c) = std::fs::canonicalize(sub) {
                roots.push(c);
            }
        }
        for env_k in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Ok(dir) = std::env::var(env_k)
                && let Ok(c) = std::fs::canonicalize(dir)
            {
                roots.push(c);
            }
        }
    } else {
        for dir in ["/usr/lib", "/usr/local/lib", "/opt"] {
            if let Ok(c) = std::fs::canonicalize(dir) {
                roots.push(c);
            }
        }
    }
    roots
}

fn probe_pkcs11_modules(explicit: Option<&str>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(p) = explicit.map(str::trim).filter(|s| !s.is_empty())
        && let Ok(valid) = validate_pkcs11_module_path(p)
    {
        paths.push(valid);
    }
    if let Ok(env_p) = std::env::var(ENV_PKCS11_MODULE)
        && let Ok(valid) = validate_pkcs11_module_path(&env_p)
        && !paths.contains(&valid)
    {
        paths.push(valid);
    }
    if cfg!(windows) {
        let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
        for dir in ["System32", "SysWOW64"] {
            for dll in DEFAULT_VN_PKCS11_NAMES {
                let candidate = Path::new(&sys_root).join(dir).join(dll);
                if candidate.is_file() && !paths.contains(&candidate) {
                    paths.push(candidate);
                }
            }
        }
    } else {
        for linux_so in [
            "/usr/lib/x86_64-linux-gnu/opensc-pkcs11.so",
            "/usr/lib/pkcs11/opensc-pkcs11.so",
            "/usr/local/lib/opensc-pkcs11.so",
        ] {
            let candidate = PathBuf::from(linux_so);
            if candidate.is_file() && !paths.contains(&candidate) {
                paths.push(candidate);
            }
        }
    }
    paths
}

struct Pkcs11ContextGuard {
    ctx: Pkcs11,
    module_key: String,
}

impl Pkcs11ContextGuard {
    fn open(module_path: &Path) -> ZunResult<Self> {
        let module_key = normalize_module_key(module_path);
        let mut init_map = PKCS11_INIT_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let ctx = Pkcs11::new(module_path)
            .map_err(|e| ZunError::InvalidArgument(format!("PKCS#11 load error: {e}")))?;
        acquire_module_init_slot(&mut init_map, &module_key, || {
            match ctx.initialize(CInitializeArgs::new(CInitializeFlags::OS_LOCKING_OK)) {
                Ok(()) => Ok(true),
                Err(cryptoki::error::Error::Pkcs11(
                    cryptoki::error::RvError::CryptokiAlreadyInitialized,
                    _,
                )) => Ok(false),
                Err(e) => Err(ZunError::InvalidArgument(format!(
                    "PKCS#11 initialize error: {e}"
                ))),
            }
        })?;
        Ok(Self { ctx, module_key })
    }
}

impl Drop for Pkcs11ContextGuard {
    fn drop(&mut self) {
        let mut init_map = PKCS11_INIT_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if release_module_init_slot(&mut init_map, &self.module_key)
            && let Err(err) = self.ctx.clone().finalize()
        {
            eprintln!("PKCS#11 C_Finalize warning: {err}");
        }
    }
}

/// Enumerate certificates stored inside attached PKCS#11 USB Tokens without failing if absent.
#[must_use]
pub fn list_pkcs11_token_certs(explicit_module: Option<&str>) -> Vec<AvailableCertificate> {
    let mut out = Vec::new();
    for mod_path in probe_pkcs11_modules(explicit_module) {
        let Ok(guard) = Pkcs11ContextGuard::open(&mod_path) else {
            continue;
        };
        let ctx = &guard.ctx;
        let Ok(slots) = ctx.get_slots_with_initialized_token() else {
            continue;
        };
        let mod_str = mod_path.to_string_lossy().into_owned();
        for slot in slots {
            let token_label = ctx.get_token_info(slot).map_or_else(
                |_| "USB Token".to_string(),
                |i| i.label().trim().to_string(),
            );
            let Ok(session) = ctx.open_ro_session(slot) else {
                continue;
            };
            let Ok(objs) = session.find_objects(&[
                Attribute::Class(ObjectClass::CERTIFICATE),
                Attribute::CertificateType(CertificateType::X_509),
            ]) else {
                continue;
            };
            for obj in objs {
                let Ok(attrs) =
                    session.get_attributes(obj, &[AttributeType::Value, AttributeType::Id])
                else {
                    continue;
                };
                let mut der_opt = None;
                let mut cka_id_hex = String::new();
                for attr in attrs {
                    match attr {
                        Attribute::Value(v) => der_opt = Some(v),
                        Attribute::Id(id) => cka_id_hex = hex_encode(&id),
                        _ => {}
                    }
                }
                if let Some(der) = der_opt {
                    let (cn, issuer, valid_to, thumbprint) = extract_cert_names(&der);
                    let id = if cka_id_hex.is_empty() {
                        thumbprint.clone()
                    } else {
                        cka_id_hex
                    };
                    out.push(AvailableCertificate {
                        source: CertificateSourceKind::Pkcs11Token,
                        id,
                        common_name: if cn.is_empty() {
                            token_label.clone()
                        } else {
                            cn
                        },
                        issuer,
                        valid_to,
                        serial_hex: thumbprint.chars().take(16).collect(),
                        provider_hint: token_label.clone(),
                        module_path: Some(mod_str.clone()),
                        slot_id: Some(slot.id()),
                    });
                }
            }
        }
    }
    out
}

struct SessionLogoutGuard<'a> {
    session: &'a Session,
    logged_in: bool,
}

impl Drop for SessionLogoutGuard<'_> {
    fn drop(&mut self) {
        if self.logged_in {
            let _ = self.session.logout();
        }
    }
}

struct Pkcs11Signer {
    ctx_guard: Pkcs11ContextGuard,
    slot: Slot,
    pin_bytes: Zeroizing<Vec<u8>>,
    cka_id: Vec<u8>,
    cka_label: Vec<u8>,
    cert_der: Vec<u8>,
    digest_alg: DigestAlgorithm,
    sig_alg: SignatureAlgorithm,
}

fn decode_hex_bytes(hex: &str) -> Option<Vec<u8>> {
    let clean = hex.trim();
    if clean.len() % 2 != 0 || clean.is_empty() {
        return None;
    }
    (0..clean.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&clean[i..i + 2], 16).ok())
        .collect()
}

impl Pkcs11Signer {
    fn open(
        module_path: &Path,
        slot_id: Option<u64>,
        cert_id_hex: &str,
        pin: &str,
    ) -> ZunResult<Self> {
        let ctx_guard = Pkcs11ContextGuard::open(module_path)?;
        let slots = ctx_guard
            .ctx
            .get_slots_with_initialized_token()
            .map_err(|e| {
                ZunError::InvalidArgument(format!("Không tìm thấy khe cắm USB Token: {e}"))
            })?;
        let slot = match slot_id {
            Some(wanted) => slots
                .into_iter()
                .find(|s| s.id() == wanted)
                .ok_or_else(|| {
                    ZunError::InvalidArgument("Không tìm thấy slot USB Token đã chọn".into())
                })?,
            None => slots
                .into_iter()
                .next()
                .ok_or_else(|| ZunError::InvalidArgument("Chưa cắm USB Token PKCS#11".into()))?,
        };

        let matched_cert = {
            let session = ctx_guard
                .ctx
                .open_ro_session(slot)
                .map_err(|e| ZunError::InvalidArgument(format!("Lỗi mở phiên PKCS#11: {e}")))?;
            let objs = session
                .find_objects(&[
                    Attribute::Class(ObjectClass::CERTIFICATE),
                    Attribute::CertificateType(CertificateType::X_509),
                ])
                .map_err(|e| {
                    ZunError::InvalidArgument(format!("Không đọc được chứng thư Token: {e}"))
                })?;

            let trimmed_id = cert_id_hex.trim();
            let wildcard = trimmed_id.is_empty();
            let wanted_id = if wildcard {
                None
            } else {
                Some(decode_hex_bytes(trimmed_id).ok_or_else(|| {
                    ZunError::InvalidArgument("Mã chứng thư Token phải là chuỗi hex hợp lệ".into())
                })?)
            };

            let mut found = None;
            for obj in objs {
                let Ok(attrs) = session.get_attributes(
                    obj,
                    &[
                        AttributeType::Value,
                        AttributeType::Id,
                        AttributeType::Label,
                    ],
                ) else {
                    continue;
                };
                let mut der_opt = None;
                let mut obj_id = Vec::new();
                let mut obj_label = Vec::new();
                for attr in attrs {
                    match attr {
                        Attribute::Value(v) => der_opt = Some(v),
                        Attribute::Id(id) => obj_id = id,
                        Attribute::Label(lbl) => obj_label = lbl,
                        _ => {}
                    }
                }
                if let Some(der) = der_opt {
                    let (_, _, _, fp) = extract_cert_names(&der);
                    let matched = wildcard
                        || wanted_id.as_ref().is_some_and(|w| *w == obj_id)
                        || fp.eq_ignore_ascii_case(trimmed_id);
                    if matched {
                        found = Some((der, obj_id, obj_label));
                        break;
                    }
                }
            }
            found
        };

        if let Some((der, obj_id, obj_label)) = matched_cert {
            let (digest_alg, sig_alg) = detect_alg_from_cert(&der);
            return Ok(Self {
                ctx_guard,
                slot,
                pin_bytes: Zeroizing::new(pin.as_bytes().to_vec()),
                cka_id: obj_id,
                cka_label: obj_label,
                cert_der: der,
                digest_alg,
                sig_alg,
            });
        }

        Err(ZunError::InvalidArgument(
            "Không tìm thấy chứng thư khớp trong USB Token".to_string(),
        ))
    }
}

impl CryptoSigner for Pkcs11Signer {
    fn sign_hash(&self, hash: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let session = self
            .ctx_guard
            .ctx
            .open_ro_session(self.slot)
            .map_err(|e| CryptoError::SigningFailed(format!("PKCS#11 session: {e}")))?;
        let raw_pin = RawAuthPin::new(Box::new((*self.pin_bytes).clone()));
        let logged_in = match session.login_with_raw(UserType::User, &raw_pin) {
            Ok(()) => true,
            Err(cryptoki::error::Error::Pkcs11(
                cryptoki::error::RvError::UserAlreadyLoggedIn,
                _,
            )) => false,
            Err(e) => {
                return Err(CryptoError::SigningFailed(format!(
                    "Đăng nhập PIN Token thất bại: {e}"
                )));
            }
        };
        let _logout_guard = SessionLogoutGuard {
            session: &session,
            logged_in,
        };

        let mut tmpl = vec![
            Attribute::Class(ObjectClass::PRIVATE_KEY),
            Attribute::Sign(true),
        ];
        if !self.cka_id.is_empty() {
            tmpl.push(Attribute::Id(self.cka_id.clone()));
        } else if !self.cka_label.is_empty() {
            tmpl.push(Attribute::Label(self.cka_label.clone()));
        }
        let keys = session.find_objects(&tmpl).map_err(|e| {
            CryptoError::SigningFailed(format!("Không tìm thấy khóa ký trên Token: {e}"))
        })?;
        let priv_key = keys
            .into_iter()
            .next()
            .ok_or_else(|| CryptoError::SigningFailed("Token không chứa Private Key".into()))?;

        if matches!(
            self.sig_alg,
            SignatureAlgorithm::EcdsaP256 | SignatureAlgorithm::EcdsaP384
        ) {
            let raw_sig = session
                .sign(&Mechanism::Ecdsa, priv_key, hash)
                .map_err(|e| CryptoError::SigningFailed(format!("PKCS#11 ECDSA sign: {e}")))?;
            return Ok(p1363_to_asn1_der(&raw_sig));
        }

        let prefix = match self.digest_alg {
            DigestAlgorithm::Sha384 => SHA384_DIGEST_INFO_PREFIX,
            DigestAlgorithm::Sha512 => SHA512_DIGEST_INFO_PREFIX,
            _ => SHA256_DIGEST_INFO_PREFIX,
        };
        let mut digest_info = Vec::with_capacity(prefix.len() + hash.len());
        digest_info.extend_from_slice(prefix);
        digest_info.extend_from_slice(hash);

        session
            .sign(&Mechanism::RsaPkcs, priv_key, &digest_info)
            .map_err(|e| CryptoError::SigningFailed(format!("PKCS#11 C_Sign thất bại: {e}")))
    }

    fn sign_data(&self, data: &[u8]) -> Result<Vec<u8>, CryptoError> {
        match self.digest_alg {
            DigestAlgorithm::Sha384 => self.sign_hash(&Sha384::digest(data)),
            DigestAlgorithm::Sha512 => self.sign_hash(&Sha512::digest(data)),
            _ => self.sign_hash(&Sha256::digest(data)),
        }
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

/// Sign a PDF document using an external PKCS#11 USB Token library and user PIN.
pub fn sign_pdf_with_pkcs11(
    input_path: &Path,
    out_path: &Path,
    req: &DigitalSignRequest,
) -> ZunResult<DigitalSignResult> {
    let signer = if let Some(explicit) = req
        .module_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let mod_path = validate_pkcs11_module_path(explicit)?;
        Pkcs11Signer::open(
            &mod_path,
            req.slot_id,
            &req.cert_path_or_id,
            &req.pin_or_password,
        )?
    } else {
        let candidates = probe_pkcs11_modules(None);
        if candidates.is_empty() {
            return Err(ZunError::InvalidArgument(
                "Không tìm thấy thư viện trình điều khiển PKCS#11 (.dll/.so) của USB Token"
                    .to_string(),
            ));
        }
        let mut last_err = None;
        let mut opened = None;
        for mod_path in candidates {
            match Pkcs11Signer::open(
                &mod_path,
                req.slot_id,
                &req.cert_path_or_id,
                &req.pin_or_password,
            ) {
                Ok(s) => {
                    opened = Some(s);
                    break;
                }
                Err(e) => last_err = Some(e),
            }
        }
        opened.ok_or_else(|| {
            last_err.unwrap_or_else(|| {
                ZunError::InvalidArgument(
                    "Không tìm thấy chứng thư khớp trong USB Token".to_string(),
                )
            })
        })?
    };
    run_pdf_signer_blocking(input_path, out_path, req, &signer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkcs11_refcount_defers_finalize_until_last_guard_drops() {
        let mut map: HashMap<String, ModuleInitState> = HashMap::new();
        let key = "c:\\windows\\system32\\token.dll";
        let mut init_calls = 0usize;

        acquire_module_init_slot(&mut map, key, || {
            init_calls += 1;
            Ok(true)
        })
        .unwrap();
        acquire_module_init_slot(&mut map, key, || {
            init_calls += 1;
            Ok(false)
        })
        .unwrap();
        assert_eq!(init_calls, 1);
        assert_eq!(map.get(key).unwrap().refcount, 2);
        assert!(!release_module_init_slot(&mut map, key));
        assert_eq!(map.get(key).unwrap().refcount, 1);
        assert!(release_module_init_slot(&mut map, key));
        assert!(!map.contains_key(key));

        let ext_key = "c:\\windows\\system32\\external.dll";
        acquire_module_init_slot(&mut map, ext_key, || Ok(false)).unwrap();
        assert!(!release_module_init_slot(&mut map, ext_key));
    }
}
