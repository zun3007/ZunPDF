# Causal Change Digest & Mental-Model Map

## 1. Blast-Radius Shield (`[ADDED] / [MODIFIED] / [UNTOUCHED]`)
- **Summary:** 0 added, 15 modified, 40 untouched core module(s).
- **Untouched Modules (100% Intact):** `.env.example`, `apps/desktop/src/i18n/index.svelte.ts`, `apps/desktop/src/lib/canvas_action.ts`, `apps/desktop/src/lib/preview_mock.ts`, `apps/desktop/src/main.ts`, `apps/desktop/src-tauri/build.rs`, `apps/desktop/src-tauri/src/commands.rs`, `apps/desktop/src-tauri/src/main.rs`

## 2. Dual-Coding Architecture Delta
```mermaid
flowchart LR
    S1["MODIFIED: types.ts (Foundation)"]
    S2["MODIFIED: commands_office.rs (Domain Engine)"]
    S3["MODIFIED: lib.rs (Domain Engine)"]
    S4["MODIFIED: ipc.ts (Domain Engine)"]
    S5["MODIFIED: ipc_office.ts (Domain Engine)"]
    S1 --> S2
    S2 --> S3
    S3 --> S4
    S4 --> S5
    U0["UNTOUCHED: .env.example, index.svelte.ts (100% Intact)"]
```

## 3. Causal Reading Tour (Foundation -> Core Logic -> Surface -> Tests)
1. **[MODIFIED] `apps/desktop/src/lib/types.ts`** (*Stop 1 — Foundation (Schema / Config / Data Contracts)*) — Symbols: `ThemeMode` (apps/desktop/src/lib/types.ts#L1), `OfficeLens` (apps/desktop/src/lib/types.ts#L2), `SideRailTab` (apps/desktop/src/lib/types.ts#L3), `PrintScaleMode` (apps/desktop/src/lib/types.ts#L4)
2. **[MODIFIED] `apps/desktop/src-tauri/src/commands_office.rs`** (*Stop 2 — Core Engine (Business Logic & Invariants)*) — Symbols: `compress_document` (apps/desktop/src-tauri/src/commands_office.rs#L19), `redact_document` (apps/desktop/src-tauri/src/commands_office.rs#L38), `organize_document` (apps/desktop/src-tauri/src/commands_office.rs#L57), `images_to_pdf_cmd` (apps/desktop/src-tauri/src/commands_office.rs#L71)
3. **[MODIFIED] `apps/desktop/src-tauri/src/lib.rs`** (*Stop 2 — Core Engine (Business Logic & Invariants)*) — Symbols: `extract_pdf_args` (apps/desktop/src-tauri/src/lib.rs#L16), `run` (apps/desktop/src-tauri/src/lib.rs#L38), `extract_pdf_args_filters_flags_and_missing_files` (apps/desktop/src-tauri/src/lib.rs#L139), `recovery_draft_round_trips_json` (apps/desktop/src-tauri/src/lib.rs#L161)
4. **[MODIFIED] `apps/desktop/src/lib/ipc.ts`** (*Stop 2 — Core Engine (Business Logic & Invariants)*) — Symbols: `DecodedRgbaBitmap` (apps/desktop/src/lib/ipc.ts#L25-L29), `decodeRgbaIpcPacket` (apps/desktop/src/lib/ipc.ts#L32-L60), `openDocument` (apps/desktop/src/lib/ipc.ts#L62-L69), `closeDocument` (apps/desktop/src/lib/ipc.ts#L71-L78)
5. **[MODIFIED] `apps/desktop/src/lib/ipc_office.ts`** (*Stop 2 — Core Engine (Business Logic & Invariants)*) — Symbols: `pickSavePdfDialog` (apps/desktop/src/lib/ipc_office.ts#L16-L23), `pickImageFilesDialog` (apps/desktop/src/lib/ipc_office.ts#L25-L34), `compressDocument` (apps/desktop/src/lib/ipc_office.ts#L36-L65), `redactDocument` (apps/desktop/src/lib/ipc_office.ts#L67-L91)
6. **[MODIFIED] `crates/zunpdf-render-pdfium/src/actor_ops.rs`** (*Stop 2 — Core Engine (Business Logic & Invariants)*) — Symbols: `CompareReplyPayload` (crates/zunpdf-render-pdfium/src/actor_ops.rs#L21), `OfficeTask` (crates/zunpdf-render-pdfium/src/actor_ops.rs#L23), `execute_office_task` (crates/zunpdf-render-pdfium/src/actor_ops.rs#L95), `execute_stamp_and_compare_task` (crates/zunpdf-render-pdfium/src/actor_ops.rs#L153)
7. **[MODIFIED] `crates/zunpdf-render-pdfium/src/compress.rs`** (*Stop 2 — Core Engine (Business Logic & Invariants)*) — Symbols: `PresetTuning` (crates/zunpdf-render-pdfium/src/compress.rs#L24), `preset_tuning` (crates/zunpdf-render-pdfium/src/compress.rs#L30), `rgb_dist_sq` (crates/zunpdf-render-pdfium/src/compress.rs#L50), `try_exact_palette` (crates/zunpdf-render-pdfium/src/compress.rs#L58)
8. **[MODIFIED] `crates/zunpdf-render-pdfium/src/loader.rs`** (*Stop 2 — Core Engine (Business Logic & Invariants)*) — Symbols: `platform_lib_rel_candidates` (crates/zunpdf-render-pdfium/src/loader.rs#L13), `search_ancestors` (crates/zunpdf-render-pdfium/src/loader.rs#L35), `resolve_pdfium_library_path` (crates/zunpdf-render-pdfium/src/loader.rs#L51), `bind_pdfium` (crates/zunpdf-render-pdfium/src/loader.rs#L81)
9. **[MODIFIED] `crates/zunpdf-render-pdfium/src/office_ops.rs`** (*Stop 2 — Core Engine (Business Logic & Invariants)*) — Symbols: `PdfiumColor` (crates/zunpdf-render-pdfium/src/office_ops.rs#L20), `combine_rotation` (crates/zunpdf-render-pdfium/src/office_ops.rs#L22), `ensure_parent_dir` (crates/zunpdf-render-pdfium/src/office_ops.rs#L37), `write_bytes_atomic` (crates/zunpdf-render-pdfium/src/office_ops.rs#L46)
10. **[MODIFIED] `crates/zunpdf-render-pdfium/src/redact.rs`** (*Stop 2 — Core Engine (Business Logic & Invariants)*) — Symbols: `PdfiumColor` (crates/zunpdf-render-pdfium/src/redact.rs#L25), `PdfiumRect` (crates/zunpdf-render-pdfium/src/redact.rs#L26), `rects_intersect` (crates/zunpdf-render-pdfium/src/redact.rs#L28), `rect_contained_in_any` (crates/zunpdf-render-pdfium/src/redact.rs#L34)
11. **[MODIFIED] `crates/zunpdf-render-pdfium/src/render.rs`** (*Stop 2 — Core Engine (Business Logic & Invariants)*) — Symbols: `PdfRectPdfium` (crates/zunpdf-render-pdfium/src/render.rs#L12), `rect_from_pdfium` (crates/zunpdf-render-pdfium/src/render.rs#L14), `rotation_from_pdfium` (crates/zunpdf-render-pdfium/src/render.rs#L23), `clamp_render_dimensions` (crates/zunpdf-render-pdfium/src/render.rs#L32)
12. **[MODIFIED] `crates/zunpdf-struct/src/lib.rs`** (*Stop 2 — Core Engine (Business Logic & Invariants)*) — Symbols: `workspace_sample` (crates/zunpdf-struct/src/lib.rs#L31), `handles_pdf20_offset_utf8_ocg_attachments_encryption_and_signatures` (crates/zunpdf-struct/src/lib.rs#L45), `phase2_struct_compress_indexed_flate_redact_scrub_and_aes256_round_trip` (crates/zunpdf-struct/src/lib.rs#L114), `aes256_trailer_id_is_independent_random_and_encrypt_bytes_roundtrips` (crates/zunpdf-struct/src/lib.rs#L197)
13. **[MODIFIED] `crates/zunpdf-struct/src/security.rs`** (*Stop 2 — Core Engine (Business Logic & Invariants)*) — Symbols: `load_with_optional_password` (crates/zunpdf-struct/src/security.rs#L14), `build_permissions` (crates/zunpdf-struct/src/security.rs#L45), `TempPathGuard` (crates/zunpdf-struct/src/security.rs#L62), `TempPathGuard` (crates/zunpdf-struct/src/security.rs#L64)
14. **[MODIFIED] `apps/desktop/src/lib/store.svelte.ts`** (*Stop 3 — API & State Wiring (Routes / Hooks / Guards)*) — Symbols: `readStored` (apps/desktop/src/lib/store.svelte.ts#L22-L29), `StudioStore` (apps/desktop/src/lib/store.svelte.ts#L31-L380), `StudioStore.readStored` (apps/desktop/src/lib/store.svelte.ts#L54-L55), `StudioStore.addSavedStamp` (apps/desktop/src/lib/store.svelte.ts#L91-L101)
15. **[MODIFIED] `crates/zunpdf-render-pdfium/tests/phase2_sla.rs`** (*Stop 5 — Verification (Unit / Property / Integration Tests)*) — Symbols: `shared_actor` (crates/zunpdf-render-pdfium/tests/phase2_sla.rs#L13), `workspace_sample` (crates/zunpdf-render-pdfium/tests/phase2_sla.rs#L18), `compress_sla_pharmedic_cad_strips_and_vietnamese_vector_text` (crates/zunpdf-render-pdfium/tests/phase2_sla.rs#L32), `redaction_sla_four_real_world_stress_samples_zero_text_zero_pixel_leak` (crates/zunpdf-render-pdfium/tests/phase2_sla.rs#L117)

## 4. Proactive BA & Product/Session Partner Insights
- **[UNVERIFIED_PRODUCT_SCENARIO] Complete & Verify Open Acceptance Scenario (L14)** (docs/product-spec.md (L14: [REQ-01] WHEN user opens the primary screen -> THEN primary CTA and grouped controls render within 1 viewport with zero console/network errors)): Implement the scenario, add an assertion test, and run `project_memory_init.py --check`.
- **[UNVERIFIED_PRODUCT_SCENARIO] Complete & Verify Open Acceptance Scenario (L15)** (docs/product-spec.md (L15: [REQ-02] WHEN interactive toggles (Theme / Fullscreen / Modal) are clicked -> THEN active state label and reversible exit control update accurately)): Implement the scenario, add an assertion test, and run `project_memory_init.py --check`.
- **[COMPLEXITY_REFACTOR_OPPORTUNITY] Flatten Cognitive Complexity Hotspot `cleanImageWhiteBackgroundDataUrl` (score=16)** (apps/desktop/src/lib/ipc_office.ts#L271-L310): Extract nested branches into focused helpers.
- **[COMPLEXITY_REFACTOR_OPPORTUNITY] Flatten Cognitive Complexity Hotspot `StudioStore` (score=97)** (apps/desktop/src/lib/store.svelte.ts#L31-L380): Extract nested branches into focused helpers.
- **[BUSINESS_VALUE_AND_MONETIZATION_ADVISORY] Value-Driver Expansion for `Locale` (CORE_PLATFORM_AND_AUTOMATION)** (Domain surface: Locale): Keep `Locale` rules deterministic with adversarial boundary fixtures so false positives remain at 0%.

## 5. Team Handoff & 10-Second Spot Check
- **Reading Strategy:** Read in Causal Order (Foundation/Schema -> Core Domain Logic -> API/Wiring -> Surface UI -> Tests) instead of alphabetical git-diff order to stay within the 4-Chunk Working Memory limit.
- **10-Second Verification Command:** `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`
