# Changelog

All notable changes to **ZunPDF** are documented in this file.

## [0.6.0] - 2026-12-16
### Added & Improved
- **Zero-Click Live Auto-OCR & SHA-256 Disk Cache**: Silently auto-installs `OcrVietnamesePack` once on demand with `StatusBar` progress (removing manual manifest URLs and unused V8 form downloads), lazily manages ONNX sessions (`5-min` idle auto-release, non-poisoning `ORT_ENV` init), prioritizes visible pages (`< 1s`), caches results in `%LOCALAPPDATA%/ZunPDF/ocr-cache/` (`128 MB` LRU), and supports `0° vs 180°` + `90°/270°` non-destructive auto-orientation plus 1-click **"Làm thẳng trang"**.
- **2D Precision Geometry (`0.0pt` Fit)**: Fixes skew AABB height inflation, calibrates 2D `(ascent, descent)` `PdfFont` `Tr 3` embedding with `word_boxes_pt` and `angle_deg`, clamps internal leading (`char_effective_rect`), preserves Vietnamese underdots (`+0.32 * h`), ignores interior table borders during background inversion, and caches pristine `base_scan_rasters` against multi-generation JPEG loss.
- **2D Table Lattice, XY-Cut++ & 3-Mode Selection**: Adds vector/raster ruling-line detectors (`vector_rules.rs`, `raster_lines.rs`), `table_lattice` + `xy_cut` canonical reading order, cell-locked & column-aware selection (preventing Row-8 cross-column spill), 2D Table Grid selection with RFC 4180 TSV *"Sao chép dạng bảng"*, `Alt+Drag` free marquee, per-line `lineRects` highlights, and clickable safe links.
- **Unified In-Memory Studio & `.staging.pdf` WAL**: Routes Watermark, Page Numbers, Redact, Compress, Protect, OCR, Forms, Annotations, Sign, Office Export, and Compare cleanly through live RAM `docId` state (`isDirty = true`, `1.5s` `.staging.pdf` crash-recovery WAL, dirty-tab Tray Quit guard, and auto-`Tr 3` embed on save). Adds `"Lưu bản sao..."` (`Ctrl+Shift+S`), interactive drag/resize/rotate/delete `PdfObjectCanvas`, Bezier handwritten signature pad with white-paper removal, single-click `11pt` inline edit, and cached Form fields.
- **Office Ecosystem Polish**: Vietnamese accounting `.xlsx` export (`14.500 -> 14500`, `#,##0`, `wrapText`, `<mergeCells>`), genuine `.docx` `<w:tbl>` + reflow, Windows Root CA (`ROOT`/`CA`) 3-tier `SignatureTrustLevel` verification, Win32 `DEVMODEW` copies/duplex printing, `SHOpenWithDialog` + `UserChoice` Win11 default-app detection (portable-safe), synced `CompareView`, live previews, multi-folder `MergeModal`, `.xml` attachment extraction, and 1-click `relaunch()` updater pill.

## [0.5.0] - 2026-12-14
### Added
- Realtime inline Word-like PDF editing (digital vector + warm-paper scanned JPEG inpainting & `Tr 3` sync), per-char glyph selection & copy, full Vietnamese Unicode NFC/NFD/TCVN3/VNI search (`Ctrl+F`), `Ctrl+S` in-place atomic save with signed guard, `64 MiB` Undo/Redo, SMB/UNC LAN share support, and AcroForm filling.

## [0.3.0] - 2026-12-10
### Added
- **Bespoke Brand Identity**: Swiss Paper Craft logo, transparent squircle icon suite, multi-size Windows `.ico`, and desktop home hub branding.
- **`zunpdf-sign` Digital Signature Suite**:
  - 4-class verification (`PAdES / CMS`, `DocTimestamp`, `Legacy PKCS#1`, classic `UsageRights / UR3`) with byte-range integrity checking.
  - `.pfx` / `.p12` PAdES signing, Windows Certificate Store (`MY` CNG / `NCryptSignHash` + legacy CSP fallback), and Vietnam USB Token (`PKCS#11` via `cryptoki`).
- **`zunpdf-ocr` Offline Scan Recognition & PDF/A Embedding**:
  - Auto scan detection including strip-sliced CAD exports (`union_img_coverage >= 0.70 || is_strip_sliced`), 4-way orientation estimation, `-12..+12 deg` deskew, `1536x1536` sliding-window tiling + NMS dedup, and SHA-256 verified optional pack downloads.
  - Invisible searchable Unicode text layer embedding (`PdfPageTextRenderMode::Invisible`) preserving AES-256 encryption.
- **Pure-Rust Office Export (`zunpdf-struct`)**:
  - Atomic streaming `.docx` (Word) and `.xlsx` (Excel) export preserving Vietnamese UTF-8 and detected table structures.
- **Opt-In Multi-Provider AI Assistant (`zunpdf-ai`)**:
  - Disabled by default (`Settings -> Enable Document Assistant`).
  - Supports OpenAI, Anthropic, Gemini, Ollama, Custom Base URL (`genai`), plus custom OpenAPI 3.x spec parsing with strict HTTPS/loopback SSRF guard, live `/models` discovery (no hardcoded models), and local Vietnamese PII masking (CCCD, phone, email, tax code, bank account) with pre-send user review.
- **Side-by-Side Protected Compare**: Inline password prompt for locked right-side comparison PDFs.
- **Signed Release Pipeline**: Ed25519 Tauri updater keys, `latest.json` update manifest, Windows NSIS installer, MSI package, portable bundle, and standalone CLI zip.

## [0.2.0] - 2026-12-08
### Added
- Phase 2 Office PDF Studio: Multi-document workspaces, 4 contextual lenses (`Read`, `Annotate`, `Organize`, `Sign`), Light/Sepia/Dark themes, Night Paper invert, physical redaction scrubbing, strip-sliced MRC compression (`-75.26%` on CAD samples with `min SSIM >= 0.999`), page organize grid, watermarks, Bates/page numbers, AES-256 protect/unlock, images-to-PDF, printing, Windows default-app registration, and tray warm-up.

## [0.1.0] - 2026-12-06
### Added
- Phase 1 Hybrid Core (`zunpdf-core`, `zunpdf-render-pdfium`, `zunpdf-struct`, `zunpdf-compress`, `zunpdf-oracle`, `zunpdf-cli`) with `122/122` oracle corpus pass (`1.0 ms` open p50, `7.8 ms` render@150 p50, `17.7 MB` max RSS).
