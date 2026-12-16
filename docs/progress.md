# Execution Progress Ledger — ZunPDF
*Last Synced: 2026-12-16 13:35 UTC+7*

## Step-by-Step Plan (ZunPDF v0.6.0 — Autonomous Office PDF Studio)
- [x] Wave 1: Version bump (`0.6.0`), core layout/table/XY-Cut++ & Phase 3 data models (`crates/zunpdf-core`)
- [x] Wave 2: Precision OCR 2D calibration, raster table lines, `0°/180°` probe & streaming addon (`crates/zunpdf-ocr`)
- [x] Wave 3: Pdfium 2D Tr 3 embed, vector rules, live `DocEntry.ocr_blocks`, annotations, Win32 print (`crates/zunpdf-render-pdfium`)
- [x] Wave 4: Locale-safe `.xlsx` / `.docx`, attachment extract & Windows Root CA `verify.rs` (`crates/zunpdf-struct`, `crates/zunpdf-sign`)
- [x] Wave 5: Tauri resident Auto-OCR scheduler, WAL `.staging.pdf`, unified `docId` tools & Win11 `UserChoice` (`apps/desktop/src-tauri`, `crates/zunpdf-cli`)
- [x] Wave 6: Frontend table/marquee selection, interactive object canvas, Auto-OCR progress, live previews & locale i18n (`apps/desktop/src`)
- [x] Wave 7: Full Rust/Svelte/E2E verification, Dual Critics (`CONVERGED — 0 findings`), signed `v0.6.0` GitHub Release & `walkthrough.md`

## Completed Milestones & Verification Evidence
- **Waves 1–7 (`v0.6.0`)**: `cargo fmt --all -- --check` (exit 0), `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), `cargo test --workspace -q` (109 passed, 0 failed), `cargo test -p zunpdf-ocr --test small_text_accuracy -- --ignored --test-threads=1` (`2/2` pass), `npm run check` (`0` errors/warnings), `npm run build` (`3.56s`), `ux_copy_auditor.py --strict` (`65 files, 0 errors, 0 warnings`), `verify_ui_pair.py` (`states=2, layout_errors=0, anti_slop=0, ux_blocking=0`), Dual Critics (`CONVERGED — 0 findings`), signed `v0.6.0` release bundles staged (`NSIS 10.23 MiB`, `MSI 15.86 MiB`, `Portable 15.70 MiB`, `CLI 12.37 MiB`).

## Falsified Hypotheses & Dead-Ends (Do Not Repeat)
- *(Record tried hypotheses that failed verification so subsequent turns/subagents never repeat dead-ends)*
