//! Environment-agnostic dynamic resolution and binding of Google `PDFium`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use pdfium_render::prelude::*;
use zunpdf_core::{ZunError, ZunResult};

static BIND_MUTEX: Mutex<()> = Mutex::new(());

const ENV_PDFIUM_PATH: &str = "ZUNPDF_PDFIUM_PATH";
const ENV_PDFIUM_V8_PATH: &str = "ZUNPDF_PDFIUM_V8_PATH";
const ENV_ADDONS_DIR: &str = "ZUNPDF_ADDONS_DIR";

fn platform_lib_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "pdfium.dll"
    } else if cfg!(target_os = "macos") {
        "libpdfium.dylib"
    } else {
        "libpdfium.so"
    }
}

fn resolve_v8_from_addons_root(root: &Path) -> Option<PathBuf> {
    let candidate = root.join("pdfium-v8").join(platform_lib_name());
    candidate.is_file().then_some(candidate)
}

fn resolve_v8_addon_library_path() -> Option<PathBuf> {
    if let Ok(raw) = std::env::var(ENV_PDFIUM_V8_PATH) {
        let p = PathBuf::from(raw.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    let root = if let Ok(over) = std::env::var(ENV_ADDONS_DIR)
        && !over.trim().is_empty()
    {
        PathBuf::from(over.trim())
    } else if cfg!(windows)
        && let Ok(local_app) = std::env::var("LOCALAPPDATA")
    {
        PathBuf::from(local_app).join("ZunPDF").join("addons")
    } else if !cfg!(windows)
        && let Ok(xdg) = std::env::var("XDG_DATA_HOME")
    {
        PathBuf::from(xdg).join("zunpdf").join("addons")
    } else if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        PathBuf::from(home).join(".zunpdf").join("addons")
    } else {
        return None;
    };
    resolve_v8_from_addons_root(&root)
}

fn platform_lib_rel_candidates() -> &'static [&'static str] {
    if cfg!(target_os = "windows") {
        &[
            "pdfium.dll",
            "bin/pdfium.dll",
            "vendor/pdfium/bin/pdfium.dll",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "libpdfium.dylib",
            "lib/libpdfium.dylib",
            "vendor/pdfium/lib/libpdfium.dylib",
        ]
    } else {
        &[
            "libpdfium.so",
            "lib/libpdfium.so",
            "vendor/pdfium/lib/libpdfium.so",
        ]
    }
}

fn search_ancestors(start: &Path) -> Option<PathBuf> {
    let mut cur = Some(start);
    while let Some(dir) = cur {
        for rel in platform_lib_rel_candidates() {
            let candidate = dir.join(rel);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        cur = dir.parent();
    }
    None
}

/// Locate `pdfium` shared library without hardcoded absolute paths (Boundary B1).
#[must_use]
pub fn resolve_pdfium_library_path() -> Option<PathBuf> {
    if let Ok(raw) = std::env::var(ENV_PDFIUM_PATH) {
        let p = PathBuf::from(raw);
        if p.is_file() {
            return Some(p);
        }
        if p.is_dir()
            && let Some(found) = search_ancestors(&p)
        {
            return Some(found);
        }
    }

    if let Some(v8_lib) = resolve_v8_addon_library_path() {
        return Some(v8_lib);
    }

    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && let Some(found) = search_ancestors(dir)
    {
        return Some(found);
    }

    if let Ok(cwd) = std::env::current_dir()
        && let Some(found) = search_ancestors(&cwd)
    {
        return Some(found);
    }

    None
}

/// Bind `PDFium` dynamically from the resolved local path or OS library search path.
pub fn bind_pdfium() -> ZunResult<Pdfium> {
    let _guard = BIND_MUTEX
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(lib_path) = resolve_pdfium_library_path() {
        return match Pdfium::bind_to_library(&lib_path) {
            Ok(bindings) => Ok(Pdfium::new(bindings)),
            Err(PdfiumError::PdfiumLibraryBindingsAlreadyInitialized) => Ok(Pdfium::default()),
            Err(err) => Err(ZunError::PdfiumLoad(format!(
                "Failed to bind {} ({err})",
                lib_path.display()
            ))),
        };
    }

    match Pdfium::bind_to_system_library() {
        Ok(bindings) => Ok(Pdfium::new(bindings)),
        Err(PdfiumError::PdfiumLibraryBindingsAlreadyInitialized) => Ok(Pdfium::default()),
        Err(err) => Err(ZunError::PdfiumLoad(format!(
            "Could not find PDFium via {ENV_PDFIUM_PATH}, vendor/pdfium, or system libs ({err})"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_v8_addon_library_from_addons_root() {
        let base = std::env::temp_dir().join(format!("zunpdf-v8-test-{}", std::process::id()));
        let v8_dir = base.join("pdfium-v8");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&v8_dir).expect("create temp v8 dir");
        assert!(resolve_v8_from_addons_root(&base).is_none());

        let fake_lib = v8_dir.join(platform_lib_name());
        std::fs::write(&fake_lib, b"stub").expect("write stub v8 lib");
        assert_eq!(
            resolve_v8_from_addons_root(&base).as_deref(),
            Some(fake_lib.as_path())
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
