//! Layer 0 foundational traits, geometry, safety guards, and models for `ZunPDF`.

pub mod coords;
pub mod edit_models;
pub mod error;
pub mod layout;
pub mod models;
pub mod net_fs;
pub mod office_models;
pub mod phase3_models;
pub mod print_layout;
pub mod safety;
pub mod table_lattice;
pub mod xy_cut;

pub use coords::{PageRotation, PageTransform, PdfRect, Point2D, PxRect};
pub use edit_models::{
    DocMutationStatus, EditBackdropKind, EditableTextBlock, PdfLinkRegion, SearchDocumentResponse,
    SearchOptions, TextEditCommit,
};
pub use error::{ZunError, ZunResult};
pub use layout::{PrefixSumLayout, SpatialBookmark, compute_union_coverage, detect_strip_slicing};
pub use models::{
    AttachmentInfo, DocumentId, EncryptionInfo, OcgLayer, OracleTier, PageMetrics, PrintDuplexMode,
    PrintNUp, PrintOptions, PrintPageSubset, PrintScaleMode, PrinterInfo, RenderPriority,
    RgbaFrame, SearchMatch, SignatureClass, TextSpan, TileKey, TocEntry,
};
pub use net_fs::{
    atomic_replace_file, is_blocked_ip, next_temp_seq, resolve_verified_socket_addr,
    resolve_verified_socket_addrs, validate_local_or_unc_file_path, validate_safe_url_str,
};
pub use office_models::{
    CompareReport, CompressOptions, CompressPreset, CompressReport, PageDiffSummary,
    PageNumberOptions, PageNumberPosition, PageOpSpec, ProtectOptions, RedactionReceipt,
    RedactionRegion, StampPlacement, WatermarkOptions,
};
pub use phase3_models::{
    AddonId, AddonStatus, AiChatRequest, AiChatResponse, AiPrivacyPreview, AiProviderConfig,
    AiProviderKind, AnnotationAction, AnnotationKind, AnnotationMutationRequest, AnnotationReceipt,
    AnnotationSpec, AvailableCertificate, CertificateSourceKind, DigitalSignRequest,
    DigitalSignResult, FormFieldInfo, FormFieldKind, FormFieldUpdate, FormFillReport,
    OcrDocumentReport, OcrOptions, OcrPageReport, OcrTextBlock, OfficeExportFormat,
    OfficeExportReport, PageAnnotationItem, PageOrientationHint, PiiCategoryCount,
    SignatureTrustLevel, SignatureVerificationReport, StructuredTable, TableCell,
    TableLineSegments, VerifiedSignatureEntry,
};
pub use print_layout::{
    cluster_spans_to_tsv, cluster_spans_to_tsv_with_lines, order_booklet_pages, parse_page_ranges,
};
pub use safety::{CycleGuard, SafetyPolicy};
pub use table_lattice::detect_tables;
pub use xy_cut::order_spans_xy_cut;
