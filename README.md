<div align="center">
  <img src="docs/assets/zunpdf-logo.png" alt="ZunPDF Logo" width="108" height="108" />
  <h1>ZunPDF — High-Speed Open-Source PDF Studio &amp; CLI</h1>
  <p>
    <strong>Built in Rust + PDFium + Tauri v2 + Svelte 5.</strong><br />
    Fast office PDF viewer, strip-sliced MRC compressor, physical redactor, PAdES digital signer, offline Vietnamese OCR, pure-Rust Word/Excel exporter, and privacy-first opt-in AI assistant.
  </p>
  <p>
    <a href="https://github.com/zun3007/ZunPDF/releases/latest">Download v0.3.0</a> ·
    <a href="#features">Features</a> ·
    <a href="#benchmarks">Benchmarks</a> ·
    <a href="#cli-quickstart">CLI Quickstart</a> ·
    <a href="SECURITY.md">Privacy &amp; Security</a> ·
    <a href="#license">License (Apache-2.0 OR MIT)</a>
  </p>
</div>

---

<div align="center">
  <img src="docs/assets/zunpdf-studio-preview.png" alt="ZunPDF v0.3.0 Desktop Studio Preview" width="90%" />
</div>

## Download (`v0.3.0` — Windows x64)

Every core binary ships completely offline with `pdfium.dll` bundled inside—no bloated runtimes, no forced telemetry, and under `20 MB` for the installer.

| Package | Approx. Size | Best For | Link |
| :--- | :--- | :--- | :--- |
| **Desktop Installer (`.exe`, NSIS)** | ~10.2 MiB | Standard current-user Windows install + Ed25519 auto-updates + default `.pdf` file association | [Download ZunPDF_0.3.0_x64-setup.exe](https://github.com/zun3007/ZunPDF/releases/download/v0.3.0/ZunPDF_0.3.0_x64-setup.exe) |
| **Enterprise MSI Installer (`.msi`)** | ~15.8 MiB | Group Policy / quiet MSI deployment | [Download ZunPDF_0.3.0_x64_en-US.msi](https://github.com/zun3007/ZunPDF/releases/download/v0.3.0/ZunPDF_0.3.0_x64_en-US.msi) |
| **Portable Desktop Bundle (`.zip`)** | ~14.9 MiB | Zero-install execution (`ZunPDF.exe` + `pdfium.dll`) | [Download ZunPDF-v0.3.0-windows-x64-portable.zip](https://github.com/zun3007/ZunPDF/releases/download/v0.3.0/ZunPDF-v0.3.0-windows-x64-portable.zip) |
| **Standalone CLI (`zunpdf.exe`)** | ~11.7 MiB | Batch automation, CI pipelines, headless compression, OCR &amp; export | [Download zunpdf-cli-v0.3.0-windows-x64.zip](https://github.com/zun3007/ZunPDF/releases/download/v0.3.0/zunpdf-cli-v0.3.0-windows-x64.zip) |
| **Checksums (`SHA256SUMS.txt`)** | — | Verify integrity of every downloaded file | [View SHA256SUMS.txt](https://github.com/zun3007/ZunPDF/releases/download/v0.3.0/SHA256SUMS.txt) |

---

<h2 id="features">Features</h2>

### 1. High-Speed Studio &amp; Contextual Office Lenses
- **4 Contextual Lenses**: Switch cleanly between **Read**, **Annotate**, **Organize**, and **Sign** while keeping `>= 85%` of the viewport dedicated to the document canvas (`<= 108px` combined chrome).
- **Multi-Tab, Single-Instance &amp; System Tray Standby**: Double-clicking any PDF in Windows Explorer routes straight into an existing window tab bar (`tauri-plugin-single-instance`), with optional warm standby in the system tray.
- **Comfortable Reading Modes**: Instant **Light**, **Sepia**, and **Dark** themes plus adaptive **Night Paper** page inversion and side-by-side split reference pane.
- **O(1) Coordinate Transforms &amp; Spatial Table Copy**: Drag-select tabular regions directly into Excel-ready TSV, inspect bookmarks/TOC, toggle CAD/map OCG layers, search Unicode text, and print crisply via native Windows GDI.

### 2. Strip-Sliced Compression &amp; True Physical Redaction
- **Mixed-Raster Content (MRC) Compression**: Detects text/drawings, strip-sliced CAD sheets, and scanned images; recompresses with deterministic `min_patch_ssim >= 0.999` verification before accepting output.
- **Physical Redaction Scrubbing**: Removing text or regions strips underlying PDF content operators and verifies **zero leftover secret bytes** across both PDFium text extraction and raw object streams.

### 3. Document Utilities, Organize &amp; AES-256 Security
- Drag-and-drop **Page Organizer** (reorder, rotate `90/180/270`, delete, extract/split, merge).
- Translucent **Watermarks**, **Sequential / Bates Page Numbers**, and **Images-to-PDF** conversion.
- **AES-256 PDF 2.0 Password Protection &amp; Unlock** plus side-by-side **Visual &amp; Text Document Compare** (including inline unlock for encrypted comparison targets).
- **Handwritten Signature &amp; Red Seal Vault**: Clean white-paper backgrounds with alpha transparency preservation and direct page placement.

### 4. Digital Signatures (`zunpdf-sign`)
- **4-Class Verification**: Inspects **PAdES / CMS**, **DocTimestamp**, **Legacy SHA-1** (with trust warnings), and classic **Usage Rights (UR3)** signatures with byte-range tamper detection.
- **Signing Sources**: `.pfx` / `.p12` certificate files, **Windows Certificate Store (`MY` CNG / `NCryptSignHash` + legacy CSP fallback)**, and **USB Tokens via PKCS#11** (`cryptoki`) with optional RFC 3161 TSA timestamping.

### 5. Offline Scan OCR &amp; Pure-Rust Office Export
- **Scan Detection &amp; Embedded Searchable Text (`zunpdf-ocr`)**: Detects full-page and strip-sliced scans automatically, runs 4-way orientation detection, `-12°..+12°` deskew, `1536x1536` sliding-window tiling with NMS deduplication, and embeds an invisible searchable Unicode text layer (`PdfPageTextRenderMode::Invisible`) while preserving PDF encryption. Optional `OcrVietnamesePack` &amp; `InteractiveFormsV8` add-ons download only when requested and verify SHA-256 checksums.
- **Zero-Dependency Office Export (`zunpdf-struct`)**: Exports Unicode text pages directly to Word (`.docx`) and extracted spatial tables directly to Excel (`.xlsx`) via atomic streaming writes—even with custom Unicode fonts and full Vietnamese diacritics.

### 6. Privacy-First Opt-In AI Assistant (`zunpdf-ai`)
- **Off by Default**: Zero outbound network requests until you enable the assistant in **Settings**.
- **Bring Any Provider**: OpenAI, Anthropic Claude, Google Gemini, DeepSeek, Groq, Ollama / LM Studio (local), OpenRouter, or custom OpenAPI 3.x HTTP/SSE specs (with strict `https://` or loopback `http://` SSRF guard and live model discovery).
- **Local Vietnamese PII Masking + Review Step**: Automatically masks **CCCD/CMND**, **+84 / 0x phone numbers**, **Emails**, **Tax IDs (MST)**, **Bank Accounts (STK)**, and custom user terms with clickable **Review Before Send** diff inspection.

---

<h2 id="benchmarks">Verified Performance &amp; Corpus Accuracy</h2>

Measured with `zunpdf-oracle` and release SLA tests across **122 adversarial &amp; real-world PDFs** (CAD drawings, corrupt xrefs, CJK/Vietnamese fonts, UR3/PAdES signatures, AES-256, XObjects, portfolios):

| Metric | Measured Result |
| :--- | :--- |
| **122-Sample Corpus Oracle** | **`122 / 122 PASS`** (`109/109 MustRender`, `12/12 BestEffortRecover`, `1/1 MustRejectGracefully`) |
| **Document Open Latency (`p50`)** | **`1.0 ms`** |
| **Page Render @150 DPI (`p50`)** | **`6.9 ms`** |
| **Peak Working Set RSS** | **`16.8 MB`** (`12.1 MB` p50) |
| **A3 27-Page Strip-Sliced CAD Compression** | **`36.53 MB -> 9.04 MB (-75.26%)`** (`min_patch_ssim = 0.9991`, 27/27 clean render) |
| **Windows NSIS Core Installer Size** | **`10.17 MiB`** (including bundled `pdfium.dll`) |

---

<h2 id="cli-quickstart">CLI Quickstart (`zunpdf.exe`)</h2>

Place `zunpdf.exe` and `pdfium.dll` side-by-side (as packaged in `zunpdf-cli-v0.3.0-windows-x64.zip`):

```powershell
# Inspect page geometry, encryption, layers, strip slicing, and signatures
zunpdf.exe info contract.pdf

# Compress a large scanned/CAD PDF cleanly with visual similarity checks
zunpdf.exe compress blueprint.pdf -o blueprint-compact.pdf --preset balanced

# Permanently scrub sensitive regions (pages: 1-based l,b,r,t in points)
zunpdf.exe redact contract.pdf --rect "1:72,500,320,540" -o contract-redacted.pdf

# Verify or sign with PKCS#12 / Windows Store / USB Token
zunpdf.exe verify-sig signed.pdf
zunpdf.exe sign contract.pdf --pfx cert.pfx --password "$env:CERT_PASS" -o signed.pdf

# Convert scanned pages to searchable PDF or export to Word / Excel
zunpdf.exe ocr scan.pdf -o scan-searchable.pdf
zunpdf.exe export-docx report.pdf -o report.docx
zunpdf.exe export-xlsx invoice.pdf -o tables.xlsx

# Dry-run Vietnamese PII masking preview before optional AI query
zunpdf.exe ai --dry-run --prompt "Summarize key obligations" contract.pdf
```

---

## Architecture

```text
ZunPDF/
├── crates/
│   ├── zunpdf-core/           # Shared models, PDF coordinate transforms, error types
│   ├── zunpdf-render-pdfium/  # Single-thread PdfiumActor, RGBA packets, compress, redact, OCR embed
│   ├── zunpdf-struct/         # Spatial TSV tables + pure-Rust .docx / .xlsx OOXML export
│   ├── zunpdf-sign/           # PAdES/CMS, DocTimestamp, UR3 verify; .pfx, Windows CNG & PKCS#11 sign
│   ├── zunpdf-ocr/            # Scan detector, deskew, tiling + NMS, ORT dynamic runtime, SHA-256 add-ons
│   ├── zunpdf-ai/             # Opt-in multi-provider client, OpenAPI parser/SSRF guard & PII masker
│   ├── zunpdf-cli/            # Cross-platform CLI (`zunpdf`)
│   └── zunpdf-oracle/         # Automated 122-sample correctness & latency harness
└── apps/desktop/              # Tauri v2 host + Svelte 5 UI (vi / en i18n, Light / Sepia / Dark)
```

---

## Building from Source (Windows)

```powershell
# 1. Fetch Apache-2.0 PDFium runtime into vendor/pdfium/
python scripts/fetch_pdfium.py

# 2. Verify Rust workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 3. Verify & run Svelte desktop shell
npm.cmd --prefix apps/desktop ci
npm.cmd --prefix apps/desktop run check
npm.cmd --prefix apps/desktop run tauri dev
```

See [CONTRIBUTING.md](CONTRIBUTING.md) and [CHANGELOG.md](CHANGELOG.md) for guidelines and version history.

---

<h2 id="license">License</h2>

Dual-licensed under either of:
- [Apache License, Version 2.0](LICENSE-APACHE)
- [MIT License](LICENSE-MIT)

at your option. PDFium binaries fetched at build time are licensed under Apache-2.0.
