# Execution Progress Ledger — ZunPDF
*Last Synced: 2026-12-14 05:23 UTC*

## Step-by-Step Plan (v0.5.0 Realtime Edit, 0px Selection, VN Search & Office UX Overhaul)
- [x] Wave 1: Canonical per-char `char_boxes` (`text.rs`), TCVN3/VNI decoder (`legacy_vn.rs`), Rust Unicode NFC + IME search & URI allowlist (`search.rs`), UNC LAN safety (`net_fs.rs`), partial scan detection (`preprocess.rs`)
- [x] Wave 2: Realtime inline edit engine (`font_match.rs`, `scan_inpaint.rs`, `edit_layout.rs`, `edit_engine.rs`) + bounded `64 MiB` `Ctrl+Z/Y` & atomic `Ctrl+S` (`actor_edit.rs`) + `v050_edit_search_selection` (`6/6`) + `v050_edit_qa_regressions` (`2/2`)
- [x] Wave 3: Tauri IPC commands (`commands_edit.rs` incl. `export_staged_organize_cmd`, `export_staged_forms_cmd`), lock-safe overwrite (`commands_office.rs`, `commands_phase3.rs`), `0.5.0` version bump
- [x] Wave 4: Frontend `0px` multi-page selection (`text_selection.ts`, `PdfTextLayer.svelte`, `PdfViewport.svelte`), `PdfEditLayer.svelte` (IME guard + mini-toolbar + scan/vector auto-fallback), `PdfFormOverlay.svelte`, `PdfContextMenu.svelte`, `UnsavedChangesModal.svelte`, `SideRail.svelte` & `TopToolbar.svelte` responsive overhaul
- [x] Wave 5: Dual Critics (`Design Critic` + `Adversarial QA & Cognitive Critic`) converged to `0` findings, `verify_ui_pair.py` (`DYAD-01: PASS`), `docs/acceptance-matrix.md` closed (`8/8`), signed `v0.5.0` bundles published (`a3468c6`)

## Step-by-Step Plan (v0.4.0 Deep Audit & Optimization)
- [x] Step 1: Empirical AsterNet ONNX probe on small-text VI/EN/CAD crops (227 classes, 0.994–0.999 conf)
- [x] Step 2: Upgrade `zunpdf-core` models (`RenderPriority::Control`, `TextSpan` font/angle, Annotations & AcroForm DTOs, `next_temp_seq`)
- [x] Step 3: Upgrade `render.rs`, `text.rs`, `ocr_embed.rs`, `office_ops.rs` (char-run text, in-place `Tr 3` scaling, atomic IO, encryption)
- [x] Step 4: Upgrade `zunpdf-ocr` SOTA small-text pipeline (BGR det, DBNet unclip, aspect-preserving padding, `addons-v2`) & benchmark tests
- [x] Step 5: Upgrade `PdfiumActor` zero-reopen cache, fix Rust UB, security, streaming print, USB Token signing & AI PII
- [x] Step 6: Add native ISO Annotations (`Highlight`/`Underline`/`StickyNote`/`FreeText`), `AcroForm` filling, Tauri commands & CLI parity
- [x] Step 7: Implement WCAG 2.2 AA contrast/a11y, HiDPI DPR `PdfTextLayer`, search highlights, navigation, View Modes & Office UX
- [x] Step 8: Run full test/audit/visual verification, publish `addons-v2` & signed `v0.4.0` release, Dual Critics to 0 findings

## Completed Milestones & Verification Evidence
- **Step 1**: Probed `asterxlabs/asternet-vietnamese-ocr` (`MIT`, `40.76 MiB` ONNX, `[batch, 3, 32, W]` `rgb_minus1_1` -> `[T, B, 227]` `log_probs`) on synthetic 300-DPI-equivalent VI/EN/CAD strips: `conf=0.999` exact VI (`U+1E00..U+1EFF` + space), `conf=0.994` exact EN, `conf=0.997` exact CAD (`VNĐ`).
- **Step 2–6**: Full Rust workspace verified with `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` (`zunpdf-ai` 6/6, `zunpdf-cli` 1/1, `zunpdf-core` 13/13, `zunpdf-desktop` 5/5, `zunpdf-ocr` 6/6 + `small_text_accuracy` 2/2 + ignored `live_addons` 1/1 + `benchmark_small_text_a4_end_to_end` 1/1, `zunpdf-render-pdfium` 11/11 + `phase2_sla` 4/4, `zunpdf-sign` 5/5, `zunpdf-struct` 7/7); `zunpdf-oracle` passed 122/122 corpus samples (`passed=true`).
- **Step 7–8**: `npm.cmd run check` (`0 errors, 0 warnings`), `npm.cmd run build`, `ux_copy_auditor.py --strict` (`PASS (43 files, 0 errors, 0 warnings)`), `verify_ui_pair.py` & `layout_audit.py` (`0` layout/anti-slop/WCAG errors), independent Design/A11y & Security/QA Critics resolved to `0` findings (`CONVERGED`), published `addons-v2` and signed `v0.4.0` installers (`10.37 MiB` NSIS, `15.79 MiB` MSI).

## Falsified Hypotheses & Dead-Ends (Do Not Repeat)
- Never use `addons-v1/dict_vi.txt` (`latin_PP-OCRv5`, 836 lines) for Vietnamese: 100% lacks `U+1E00..U+1EFF` extended vowels and lacks `' '` token at class `837`.
- Never treat `asternet.onnx` output as `[0,1]` probs or `[B, T, C]`: it outputs `log_probs` shaped `[T, B, 227]` (`<= 0`, convert via `.exp()`) and requires `rgb_minus1_1` (`[-1, 1]`).
