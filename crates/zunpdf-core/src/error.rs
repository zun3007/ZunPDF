//! Unified error taxonomy for `ZunPDF` core and engine crates.

use thiserror::Error;

/// Canonical error type shared across all `ZunPDF` layers.
#[derive(Debug, Error)]
pub enum ZunError {
    /// Underlying filesystem or stream I/O failure.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// Failed to locate or dynamically bind the `PDFium` shared library.
    #[error("PDFium load error: {0}")]
    PdfiumLoad(String),

    /// Document could not be opened or parsed by the backend.
    #[error("Failed to open PDF: {0}")]
    PdfOpen(String),

    /// Document requires a valid user or owner password to unlock.
    #[error("Password required or incorrect for encrypted PDF")]
    PasswordRequired,

    /// Graph or stream cycle detected (e.g., circular outlines or xref loop).
    #[error("Adversarial cycle detected in {0}")]
    CycleDetected(String),

    /// Operation exceeded the configured per-document timeout.
    #[error("Operation timed out after {0} ms")]
    Timeout(u64),

    /// Resource budget exceeded (tile bytes, recursion depth, or raster pixels).
    #[error("Safety limit exceeded: {0}")]
    LimitExceeded(String),

    /// Structural PDF dictionary or object manipulation failure.
    #[error("Structural PDF error: {0}")]
    Structural(String),

    /// Invalid coordinate, page index, or API argument.
    #[error("Invalid argument: {0}")]
    InvalidArgument(String),
}

/// Convenience result alias for `ZunPDF` APIs.
pub type ZunResult<T> = Result<T, ZunError>;
