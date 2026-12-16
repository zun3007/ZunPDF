# Causal Change Digest & Mental-Model Map

## 1. Blast-Radius Shield (`[ADDED] / [MODIFIED] / [UNTOUCHED]`)
- **Summary:** 0 added, 15 modified, 131 untouched core module(s).
- **Untouched Modules (100% Intact):** `.env.example`, `apps/desktop/src/i18n/index.svelte.ts`, `apps/desktop/src/lib/a11y.ts`, `apps/desktop/src/lib/canvas_action.ts`, `apps/desktop/src/lib/doc_mutations.ts`, `apps/desktop/src/lib/edit_helpers.ts`, `apps/desktop/src/lib/ipc.ts`, `apps/desktop/src/lib/ipc_edit.ts`

## 2. Dual-Coding Architecture Delta
```mermaid
flowchart LR
    S1["MODIFIED: DESIGN_TOKENS.md (Domain Engine)"]
    S2["MODIFIED: App.svelte (Domain Engine)"]
    S3["MODIFIED: edit_layout.rs (Domain Engine)"]
    S4["MODIFIED: AppearanceMenu.svelte (Surface Ui)"]
    S5["MODIFIED: CompressModal.svelte (Surface Ui)"]
    S1 --> S2
    S2 --> S3
    S3 --> S4
    S4 --> S5
    U0["UNTOUCHED: .env.example, index.svelte.ts (100% Intact)"]
```

## 3. Causal Reading Tour (Foundation -> Core Logic -> Surface -> Tests)
1. **[MODIFIED] `apps/desktop/DESIGN_TOKENS.md`** (*Stop 2 — Core Engine (Business Logic & Invariants)*) — Symbols: module-level
2. **[MODIFIED] `apps/desktop/src/App.svelte`** (*Stop 2 — Core Engine (Business Logic & Invariants)*) — Symbols: module-level
3. **[MODIFIED] `crates/zunpdf-render-pdfium/src/edit_layout.rs`** (*Stop 2 — Core Engine (Business Logic & Invariants)*) — Symbols: `ObjTextPiece` (crates/zunpdf-render-pdfium/src/edit_layout.rs#L13), `rect_along_span` (crates/zunpdf-render-pdfium/src/edit_layout.rs#L28), `angle_diff_deg` (crates/zunpdf-render-pdfium/src/edit_layout.rs#L44), `LineCluster` (crates/zunpdf-render-pdfium/src/edit_layout.rs#L49)
4. **[MODIFIED] `apps/desktop/src/components/AppearanceMenu.svelte`** (*Stop 4 — Surface & UX (Components / Views / Docs)*) — Symbols: module-level
5. **[MODIFIED] `apps/desktop/src/components/CompressModal.svelte`** (*Stop 4 — Surface & UX (Components / Views / Docs)*) — Symbols: module-level
6. **[MODIFIED] `apps/desktop/src/components/DocumentToolsModal.svelte`** (*Stop 4 — Surface & UX (Components / Views / Docs)*) — Symbols: module-level
7. **[MODIFIED] `apps/desktop/src/components/EditMiniToolbar.svelte`** (*Stop 4 — Surface & UX (Components / Views / Docs)*) — Symbols: module-level
8. **[MODIFIED] `apps/desktop/src/components/MergeModal.svelte`** (*Stop 4 — Surface & UX (Components / Views / Docs)*) — Symbols: module-level
9. **[MODIFIED] `apps/desktop/src/components/PasswordPromptModal.svelte`** (*Stop 4 — Surface & UX (Components / Views / Docs)*) — Symbols: module-level
10. **[MODIFIED] `apps/desktop/src/components/PdfEditLayer.svelte`** (*Stop 4 — Surface & UX (Components / Views / Docs)*) — Symbols: module-level
11. **[MODIFIED] `apps/desktop/src/components/PrintDialog.svelte`** (*Stop 4 — Surface & UX (Components / Views / Docs)*) — Symbols: module-level
12. **[MODIFIED] `apps/desktop/src/components/TopToolbar.svelte`** (*Stop 4 — Surface & UX (Components / Views / Docs)*) — Symbols: module-level
13. **[MODIFIED] `docs/acceptance-matrix.md`** (*Stop 4 — Surface & UX (Components / Views / Docs)*) — Symbols: module-level
14. **[MODIFIED] `docs/progress.md`** (*Stop 4 — Surface & UX (Components / Views / Docs)*) — Symbols: module-level
15. **[MODIFIED] `crates/zunpdf-render-pdfium/tests/v060_qa_regressions.rs`** (*Stop 5 — Verification (Unit / Property / Integration Tests)*) — Symbols: `temp_dir` (crates/zunpdf-render-pdfium/tests/v060_qa_regressions.rs#L20), `build_two_band_stamp_png` (crates/zunpdf-render-pdfium/tests/v060_qa_regressions.rs#L30), `staging_wal_is_aes256_encrypted_when_password_or_protect_options_set` (crates/zunpdf-render-pdfium/tests/v060_qa_regressions.rs#L50), `stamp_total_rotation_deg_lands_upright_for_view_rotations` (crates/zunpdf-render-pdfium/tests/v060_qa_regressions.rs#L111)

## 4. Proactive BA & Product/Session Partner Insights
- **[BUSINESS_VALUE_AND_MONETIZATION_ADVISORY] Value-Driver Expansion for `Locale` (CORE_PLATFORM_AND_AUTOMATION)** (Domain surface: Locale): Keep `Locale` rules deterministic with adversarial boundary fixtures so false positives remain at 0%.
- **[CROSS_SURFACE_WORKFLOW_EXPANSION] Audit-Trail & Idempotency Guard for `Locale`** (Domain surface: Locale): Add structured state-transition audit logging and idempotent mutation guards around `Locale`.

## 5. Team Handoff & 10-Second Spot Check
- **Reading Strategy:** Read in Causal Order (Foundation/Schema -> Core Domain Logic -> API/Wiring -> Surface UI -> Tests) instead of alphabetical git-diff order to stay within the 4-Chunk Working Memory limit.
- **10-Second Verification Command:** `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`
