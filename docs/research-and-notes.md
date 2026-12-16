# Research, SOTA Gap Matrix & Zettelkasten Notes — ZunPDF
*Last Synced: 2026-12-16 07:45 UTC*

**Core Goal:** Deliver verified bounded-horizon increments

## 1. 5-Axis SOTA Research & Gap Closure Matrix
| Gap ID | Research Axis | Status | Mapped Spec REQ | Residual Counts |
|---|---|---|---|---|
| [GAP-01] | PSYCHOLOGY_HUMAN_FACTORS | CLOSED | [[REQ-01]], [[REQ-02]], [[REQ-03]], [[REQ-04]], [[REQ-05]], [[REQ-06]] | critical: 0, high: 0, medium: 0, low: 0, nice_to_have: 0 |
| [GAP-02] | ALGORITHMIC_HARDWARE_OPTIMALITY | CLOSED | [[REQ-03]], [[REQ-04]], [[REQ-06]] | critical: 0, high: 0, medium: 0, low: 0, nice_to_have: 0 |
| [GAP-03] | EXHAUSTIVE_EDGE_CASE_CALCULUS | CLOSED | [[REQ-03]], [[REQ-04]], [[REQ-05]], [[REQ-06]] | critical: 0, high: 0, medium: 0, low: 0, nice_to_have: 0 |
| [GAP-04] | FORMAL_SECURITY_INVARIANTS | CLOSED | [[REQ-05]], [[REQ-06]] | critical: 0, high: 0, medium: 0, low: 0, nice_to_have: 0 |
| [GAP-05] | ZETTELKASTEN_MEMORY_CONTINUITY | CLOSED | [[REQ-01]], [[REQ-02]], [[REQ-03]], [[REQ-04]], [[REQ-05]], [[REQ-06]] | critical: 0, high: 0, medium: 0, low: 0, nice_to_have: 0 |

## 2. 360-Degree Exhaustive Edge-Case Calculus Ledger
- [x] Unicode NFC/NFD & zero-width boundary normalization
- [x] None / NaN / Inf / -0.0 / division-by-zero & empty/singleton/max-cap collection guards
- [x] Decimal / integer minor units for money & sub-quadratic O(N)/O(N log N) hot loops
- [x] UTC timestamps, idempotency keys, observer/resource teardown & CC <= 14

## 3. Atomic Zettelkasten Notes (Bidirectional Wiki-Links)

### [[ZK-01]] ZunPDF Architecture & Zero-Residual Verification Contract
- **Tags**: zettelkasten, gap-closure, zero-residual, edge-calculus
- **Links**: [[REQ-01]], [[GAP-01]], [[GAP-03]]
- **Insight**: Unify literature research gaps, exhaustive boundary math, and Critical-to-Nice-to-Have=0 verification.
- **Verification**: `project_memory_init.py --root . --audit-zettelkasten`

### [[ZK-02]] Phase 0 122-Sample Empirical Oracle & lopdf Auto-Decryption Finding
- **Tags**: pdfium, lopdf, oracle, strip-slicing, encryption
- **Links**: [[REQ-01]], [[GAP-02]], [[GAP-03]], [[ZK-01]]
- **Insight**: `lopdf 0.48.0` auto-decrypts empty-password PDFs (`enc-aes256-r6-owner-only.pdf`, `iso32000-1`) and strips `/Encrypt` from `doc.trailer`, moving state to `doc.was_encrypted()` / `encryption_state`; `/EmbeddedFiles` and `/Kids` B-tree nodes can be inline `Object::Dictionary` rather than `Object::Reference` (`deeply-embedded-attachments.pdf`). Across 122 samples (`105.13 MB`), `PDFium` + `lopdf 0.48.0` achieved `109/109` `MustRender`, `12/12` `BestEffortRecover`, `1/1` `MustRejectGracefully`, `0` crashes, open p50 `1.1 ms`, render@150 p50 `7.9 ms`, max RSS `16.9 MB`.
- **Verification**: `cargo run --release -p zunpdf-oracle -- --corpus samples/manifest.json --out docs/benchmarks/oracle-report.md`

### [[ZK-03]] Phase 2 CAD Indexed Flate SSIM Reference & Textless Vector Guard
- **Tags**: compression, cad, indexed-flate, ssim, pdfium
- **Links**: [[REQ-01]], [[GAP-02]], [[GAP-03]], [[ZK-02]]
- **Insight**: Strip-sliced CAD pages (`is_strip_sliced`) and pure scans (`union_img_coverage >= 0.65 && text.trim().is_empty()`) must be separated explicitly so textless vector CAD drawings are never rasterized. On A3 `PrintQuality` (`240 DPI`), `SafetyPolicy::default().max_tile_bytes` (`32 MB`) silently downscaled A3 bitmaps (`1190x842 pt`) and `120 DPI` nearest-neighbor SSIM sampling dropped 1px lines; raising compressor tile ceiling to `64 MB`, setting `/Interpolate true` on `/Indexed` images, and evaluating worst-patch SSIM at `180 DPI` unlocked `36.53 MB -> 9.04 MB (-75.26%, SSIM=0.9991)` on Balanced and `36.53 MB -> 13.38 MB (-63.38%, SSIM=0.9464)` on PrintQuality.
- **Verification**: `cargo test --release -p zunpdf-render-pdfium --test phase2_sla -- --nocapture`

### [[ZK-04]] Phase 2 Fail-Closed Redaction, Atomic Saves & AES-256 Re-Encryption
- **Tags**: redaction, security, atomic-io, compare, ui-state
- **Links**: [[REQ-01]], [[GAP-01]], [[GAP-04]], [[ZK-01]]
- **Insight**: AES-256 trailer `/ID` uses an independent 32-byte random CSPRNG token (`doc_id`, never `file_key`); mutators receiving an open password normalize via `open_mutable_doc` (`create_new_pdf` copy) and re-encrypt serialized output (`maybe_reencrypt_bytes` / `encrypt_pdf_bytes_aes256` with `LoadOptions::with_password`) so encrypted inputs never lose protection on disk. Surgical redaction verifies CTM axis-alignment (`|b|,|c| <= 1e-4, a>0, d>0`) and text bounds containment before deleting objects, followed by adaptive inset pixel verification, COS `/Annots` scrub, and RAII `TempFileGuard` atomic rename; `OrganizeGrid` retains unsaved edits across lens switches, `CompareView` pins `leftDoc` to `compareLeftPath`, and `PasswordPromptModal` retries locked PDFs interactively.
- **Verification**: `cargo test --workspace && npm.cmd --prefix apps/desktop run check`

### [[ZK-05]] Phase 3 SSRF Pinning, Mandatory SHA-256 Add-Ons & Char-Safe PII Masking
- **Tags**: security, ssrf, pkcs11, ocr, pii, utf8
- **Links**: [[REQ-01]], [[GAP-03]], [[GAP-04]], [[ZK-04]]
- **Insight**: Remote URL validation must use strict authority/scheme parsing (`net_fs::validate_safe_url_str`), reject trailing-dot hostnames so `reqwest::ClientBuilder::resolve` pins the exact `url.host_str()`, disable redirects (`Policy::none()`), block IPv6 ULA/link-local/IPv4-mapped/CGNAT, pass Gemini keys via `x-goog-api-key` header (stripping URLs via `e.without_url()`), enforce 64-hex SHA-256 + allowlisted filenames on optional `onnxruntime` add-on loads, validate PKCS#11 native paths to trusted OS/driver directories with RAII `SessionLogoutGuard`, use `chars[idx.saturating_sub(24)].0` instead of byte offsets in Vietnamese PII lookback, rotate/deskew OCR bitmaps before tiling with inverse `MediaBox` projection, and preserve owner-locked PDF encryption via `maybe_reencrypt_source`.
- **Verification**: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (`39/39 PASS`) + isolated CLI smoke test + offline `'self'` CSP `layout_audit.py --anti-slop` (`0 errors, 0 warnings`).

### [[ZK-06]] v0.6.0 4-Cause Geometry Forensics, Lattice XY-Cut++ & Unified RAM Studio
- **Tags**: ocr-geometry, table-lattice, xy-cut, auto-ocr, wal, win32-ca, office-export
- **Links**: [[REQ-03]], [[REQ-04]], [[REQ-05]], [[REQ-06]], [[GAP-01]], [[GAP-02]], [[GAP-03]], [[GAP-04]], [[ZK-05]]
- **Insight**: (1) Skewed OBB height (`H cos θ + W |sin θ|`), fixed `0.16*box_h` / `0.85*box_h` baseline + 1D-only `sx` scaling, `unclip` dilation conflated with tight ink bounds, and raw `loose_bounds.top` caused compound vertical/horizontal glyph drift; separating `rec_crop_box`, `tight_bbox_pt`, `word_boxes_pt`, `angle_deg`, and calibrated 2D `(ascent, descent)` aligns overlays to `0.0pt`. (2) Table cross-cell spill came from full-width Y-band sorting (`preprocess.rs`, `ocr_embed.rs`, `text.rs`) and 1D `spanIdx` slicing (`text_selection.ts`); adding `table_lattice` + `xy_cut` + vector/raster ruling detection bounds intra-cell drag cleanly. (3) Removing `OnceLock<Result>` poisoning and running viewport-first resident Auto-OCR into `DocEntry.ocr_blocks` + `128 MB` SHA-256 disk cache eliminates manual OCR clicks while keeping `isDirty=false` until edited/saved.
- **Verification**: `cargo fmt --all -- --check` + `cargo clippy --workspace --all-targets -- -D warnings` + `cargo test --workspace -q` (all crates 0 failures) + `cargo test -p zunpdf-ocr --test small_text_accuracy -- --ignored --test-threads=1` (`2/2`) + `npm run check/build` + `ux_copy_auditor --strict` (`0` errors/warnings) + `verify_ui_pair.py`.
