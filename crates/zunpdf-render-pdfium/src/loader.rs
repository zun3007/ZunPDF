//! Environment-agnostic dynamic resolution and binding of Google `PDFium`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use pdfium_render::prelude::*;
use zunpdf_core::{ZunError, ZunResult};

static BIND_MUTEX: Mutex<()> = Mutex::new(());

const ENV_PDFIUM_PATH: &str = "ZUNPDF_PDFIUM_PATH";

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
