# Product Specification & OpenSpec Delta — ZunPDF
*Created: 2026-12-09 14:34 UTC*

## 1. Core Goal & Value Proposition
- **Primary Goal:** Deliver verified bounded-horizon increments
- **First 10-Second Experience:** User immediately sees one clear primary action without visual clutter.

## 2. OpenSpec Delta Scope (`ADDED` / `MODIFIED` / `UNTOUCHED`)
- [ADDED] `v0.6.0` Zero-Click Auto-OCR Scheduler, 128 MB SHA-256 disk cache, Table Lattice + XY-Cut++ segmentation, 2D `Tr 3` calibration, Vector/Raster ruling lines, Interactive Stamp/Annotation canvas, Windows Root CA trust verification, `.staging.pdf` WAL crash recovery
- [MODIFIED] `zunpdf-core` models, `zunpdf-ocr` pipeline, `zunpdf-render-pdfium` actor/text/search/edit/print, `zunpdf-struct` office exports, `zunpdf-sign` verify/seal, Tauri IPC & Svelte 5 frontend studio
- [UNTOUCHED] Existing unrelated modules, `.agents/ui-wiring-snapshots/` baseline snapshots, and verified `v0.5.0` safety invariants must remain intact

## 3. Testable Acceptance Scenarios (`WHEN ... THEN ...`)
- [x] [REQ-01] WHEN user opens the primary screen -> THEN primary CTA and grouped controls render within 1 viewport with zero console/network errors (`verify_ui_pair.py`: `states=2, layout_errors=0, anti_slop=0, ux_blocking=0`)
- [x] [REQ-02] WHEN interactive toggles (Theme / Fullscreen / Modal) are clicked -> THEN active state label and reversible exit control update accurately (`AppearanceMenu.svelte`, `TopToolbar.svelte`, `UnsavedChangesModal.svelte`, `Design Critic CONVERGED`)
- [x] [REQ-03] WHEN user opens a scanned or skewed Vietnamese PDF -> THEN `OcrVietnamesePack` auto-downloads once silently (with `StatusBar` progress), viewport-first Live Auto-OCR populates searchable/selectable `DocEntry.ocr_blocks` in `< 1s` for visible page (with `0.0pt` 2D glyph alignment, no `isDirty` prompt), and auto-orients upside-down scans cleanly (`ocr_scheduler.rs`, `ocr_cache.rs`, `runtime.rs`, `preprocess.rs`, `wave2_calibration`, `small_text_accuracy` 2/2)
- [x] [REQ-04] WHEN user drags to select text inside a table cell (including multi-line skewed Vietnamese cells) or uses `Alt+Drag` marquee -> THEN selection stays bounded inside the table cell (`table_lattice` + `xy_cut`) with zero cross-column spill and `Copy Table` copies RFC 4180 TSV (`table_lattice.rs`, `xy_cut.rs`, `vector_rules.rs`, `raster_lines.rs`, `text_selection.ts`, `v060_layout_geometry_and_live_ocr`)
- [x] [REQ-05] WHEN user edits text, fills forms, adds highlights/stamps/signatures/watermarks, organizes pages, or draws ink -> THEN edits flush into unified RAM `docId` state (`isDirty = true`), stamps/annotations move/resize/delete interactively and rotate upright, `Ctrl+S` saves cleanly (embedding `Tr 3` OCR if not yet saved), and crash `.staging.pdf` recovers on reopen (`actor_wal.rs`, `commands_stage.rs`, `PdfObjectCanvas.svelte`, `store.svelte.ts`, `wave5_tests`)
- [x] [REQ-06] WHEN user exports `.xlsx`/`.docx`, verifies digital signatures, prints on Windows, sets default PDF app on Win11, or installs an update -> THEN VN accounting numbers (`14.500`) stay numeric with `#,##0` & wrapped cells, `.docx` preserves `<w:tbl>`, `verify.rs` distinguishes CA-trusted vs self-signed, `DEVMODEW` prints exact copies/duplex, `SHOpenWithDialog` opens Win11 Default Apps safely, and update triggers `relaunch()` (`export_xlsx.rs`, `export_docx.rs`, `win_trust.rs`, `print_win32.rs`, `win_default_app.rs`, `StatusBar.svelte`)

## 4. Open Clarifications (Max 3 — Resolve Before Coding)
- None (record `[NEEDS CLARIFICATION: question]` here if any domain invariant is open; must be resolved before shipping).

## 5. Audience, Density Budget & Zero Spec-Leak
- **Audience expertise:** mixed (office staff & admins) (decides density: novices need progressive disclosure, experts benefit from dense, well-grouped data).
- **Density budget (heuristic, validate on the rendered screen):** visual groups per view: <= 4; data points per card: <= 6; simultaneous actions: <= 8 (mirror in `.agents/ux-audit.json` → `max_actions_per_view`).
- **Zero Spec-Leak Copy:** internal IDs, algorithm/architecture names, and raw LaTeX never reach visible text. List this project's internal terms in `.agents/ux-audit.json` → `banned_terms` so `ux_copy_auditor.py` enforces them.
