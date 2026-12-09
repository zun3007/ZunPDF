# Changelog

All notable changes to **ZunPDF** are documented in this file.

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
