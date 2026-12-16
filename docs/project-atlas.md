# Living Project Atlas & Shared Mental Model — `ZunPDF`

## 1. Shared Mental Model 4-Chunk Sync (<= 10-Second Read)
1. **Business Intent:** **Primary Goal:** Deliver verified bounded-horizon increments (Verified scenarios: 6, Open: 0, Spec-to-Code MCI: FAIL (11 MCI))
2. **Causal Data Flow (`UI -> API -> Data`):** AppearanceMenu.svelte -> AppearanceMenu.svelte -> AppearanceMenu_state | CompressModal.svelte -> CompressModal.svelte -> CompressModal_state | DocumentToolsModal.svelte -> DocumentToolsModal.svelte -> DocumentToolsModal_state
3. **Untouched Blast-Radius Shield:** 100% untouched sibling modules: .env.example, apps/desktop/src/i18n/index.svelte.ts, apps/desktop/src/lib/a11y.ts, apps/desktop/src/lib/canvas_action.ts, apps/desktop/src/lib/doc_mutations.ts, apps/desktop/src/lib/edit_helpers.ts
4. **Boundary Risks & 10s Spot-Check:** Orphaned Read entities: 0 (none) | Complexity hotspots (cc>=15): 0 | 10s Spot-Check: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`
- **Snapshot Delta:** No prior baseline snapshot.

## 2. Review Spotlight (Top-3 Verification Questions)
1. **[UNTESTED_HIGH_IMPACT_SYMBOL] `apps/desktop/src/lib/text_selection.ts:hitTestConstrainedDragPoint (L502)`** — What verifies 'hitTestConstrainedDragPoint' (CC=57, 1 caller(s), risk=114) when given malformed or boundary inputs?
2. **[UNTESTED_HIGH_IMPACT_SYMBOL] `scripts/fetch_samples.py:write_catalog_markdown (L666)`** — What verifies 'write_catalog_markdown' (CC=45, 1 caller(s), risk=90) when given malformed or boundary inputs?
3. **[UNTESTED_HIGH_IMPACT_SYMBOL] `apps/desktop/src/lib/text_selection.ts:extractSelectedText (L243)`** — What verifies 'extractSelectedText' (CC=20, 2 caller(s), risk=60) when given malformed or boundary inputs?

## 3. End-to-End Business & User Flows (`User Journey -> UI -> API -> Data`)
```mermaid
flowchart LR
    U1["UI: AppearanceMenu.svelte"] --> A1["Engine/API: AppearanceMenu.svelte"] --> D1["Data: AppearanceMenu_state (CLOSED_SSOT)"]
    U2["UI: CompressModal.svelte"] --> A2["Engine/API: CompressModal.svelte"] --> D2["Data: CompressModal_state (CLOSED_SSOT)"]
```

| Flow ID | UI Surface / Entry | API / Domain Service | Data Entity / Table | Lifecycle Status |
|---|---|---|---|---|
| `FLOW-01` | `apps/desktop/src/components/AppearanceMenu.svelte` | `apps/desktop/src/components/AppearanceMenu.svelte` | `AppearanceMenu_state` | **CLOSED_SSOT** |
| `FLOW-02` | `apps/desktop/src/components/CompressModal.svelte` | `apps/desktop/src/components/CompressModal.svelte` | `CompressModal_state` | **CLOSED_SSOT** |
| `FLOW-03` | `apps/desktop/src/components/DocumentToolsModal.svelte` | `apps/desktop/src/components/DocumentToolsModal.svelte` | `DocumentToolsModal_state` | **CLOSED_SSOT** |
| `FLOW-04` | `apps/desktop/src/components/EditMiniToolbar.svelte` | `apps/desktop/src/components/EditMiniToolbar.svelte` | `EditMiniToolbar_state` | **CLOSED_SSOT** |

## 4. 5-Layer Architecture Delta & Blast-Radius Map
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

- **[MODIFIED] [crates/zunpdf-render-pdfium/src/edit_layout.rs](../crates/zunpdf-render-pdfium/src/edit_layout.rs)** (*Domain Engine*, max CC=0): `ObjTextPiece` (L13, CC:0, callers:0), `rect_along_span` (L28, CC:0, callers:0), `angle_diff_deg` (L44, CC:0, callers:0), `LineCluster` (L49, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-render-pdfium/tests/v060_qa_regressions.rs](../crates/zunpdf-render-pdfium/tests/v060_qa_regressions.rs)** (*Verification*, max CC=0): `temp_dir` (L20, CC:0, callers:0), `build_two_band_stamp_png` (L30, CC:0, callers:0), `staging_wal_is_aes256_encrypted_when_password_or_protect_options_set` (L50, CC:0, callers:0), `stamp_total_rotation_deg_lands_upright_for_view_rotations` (L111, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/text_selection.ts](../apps/desktop/src/lib/text_selection.ts)** (*Domain Engine*, max CC=57): `hitTestConstrainedDragPoint` (L502, CC:57, callers:1), `buildTableGridSelection` (L579, CC:24, callers:1), `extractSelectedText` (L243, CC:20, callers:2), `computeSelectionRects` (L291, CC:20, callers:1)
- **[UNTOUCHED] [apps/desktop/src/lib/preview_mock.ts](../apps/desktop/src/lib/preview_mock.ts)** (*Surface Ui*, max CC=7): `previewSearch` (L363, CC:7, callers:1), `previewRenderPageBitmap` (L330, CC:6, callers:1), `renderCadCanvas` (L244, CC:5, callers:1), `previewApplyInlineTextEdit` (L478, CC:3, callers:1)
- **[UNTOUCHED] [apps/desktop/src/lib/store.svelte.ts](../apps/desktop/src/lib/store.svelte.ts)** (*Api Wiring*, max CC=110): `StudioStore.initRuntimeListeners` (L101, CC:0, callers:1), `StudioStore.registerInlineEditFlusher` (L112, CC:0, callers:1), `StudioStore.guardWindowClose` (L127, CC:0, callers:1), `StudioStore.handleTrayRequestQuit` (L137, CC:0, callers:1)
- **[UNTOUCHED] [apps/desktop/src/lib/ipc_stage.ts](../apps/desktop/src/lib/ipc_stage.ts)** (*Domain Engine*, max CC=6): `extractAttachment` (L124, CC:6, callers:1), `discardDocWal` (L203, CC:3, callers:3), `sanitizeExternalUrl` (L289, CC:2, callers:1), `useTauriDoc` (L19, CC:1, callers:16)
- **[UNTOUCHED] [apps/desktop/src/lib/viewport_math.ts](../apps/desktop/src/lib/viewport_math.ts)** (*Surface Ui*, max CC=24): `computePageDisplaySize` (L73, CC:6, callers:2), `nativeRotationDeg` (L10, CC:3, callers:4), `projectPdfRectToNormalized` (L108, CC:3, callers:4), `normalizedBoxToPdfRect` (L132, CC:3, callers:4)
- **[UNTOUCHED] [scripts/fetch_samples.py](../scripts/fetch_samples.py)** (*Domain Engine*, max CC=45): `write_catalog_markdown` (L666, CC:45, callers:1), `profile_pdf_direct` (L499, CC:15, callers:2), `profile_pdf_safe` (L598, CC:10, callers:1), `SampleSpec` (L33, CC:0, callers:2)
- **[UNTOUCHED] [apps/desktop/src/lib/doc_mutations.ts](../apps/desktop/src/lib/doc_mutations.ts)** (*Domain Engine*, max CC=12): `readStored` (L19, CC:2, callers:1), `writeStored` (L28, CC:1, callers:2), `writeStoredJson` (L49, CC:1, callers:3), `basenameFromPath` (L73, CC:1, callers:1)
- **[UNTOUCHED] [apps/desktop/src/lib/ipc.ts](../apps/desktop/src/lib/ipc.ts)** (*Domain Engine*, max CC=8): `decodeRgbaIpcPacket` (L52, CC:8, callers:2), `normalizeBinaryBuffer` (L38, CC:3, callers:1), `pickPdfFilesDialog` (L229, CC:3, callers:1), `openDocument` (L83, CC:2, callers:2)
- **[UNTOUCHED] [apps/desktop/src/lib/ipc_edit.ts](../apps/desktop/src/lib/ipc_edit.ts)** (*Domain Engine*, max CC=2): `useTauriDoc` (L28, CC:1, callers:15), `extractPageLinks` (L49, CC:1, callers:1), `exportStagedOrganize` (L143, CC:1, callers:1), `listDocFormFields` (L171, CC:1, callers:1)
- **[UNTOUCHED] [apps/desktop/src/lib/studio_caches.svelte.ts](../apps/desktop/src/lib/studio_caches.svelte.ts)** (*Domain Engine*, max CC=12): `StudioCaches.clearTab` (L43, CC:0, callers:1), `StudioCaches.bumpOcrPage` (L49, CC:0, callers:1), `StudioCaches.getDocOcrProgress` (L54, CC:0, callers:1), `StudioCaches.setDocOcrProgress` (L63, CC:0, callers:1)
- **[UNTOUCHED] [apps/desktop/src/lib/studio_ocr_wal.ts](../apps/desktop/src/lib/studio_ocr_wal.ts)** (*Domain Engine*, max CC=18): `applyOcrPageReadyEvent` (L68, CC:14, callers:1), `checkStartupWalRecoveries` (L110, CC:13, callers:2), `initStudioRuntimeListeners` (L194, CC:8, callers:1), `resolveAutoRotationDeg` (L39, CC:6, callers:1)
- **[UNTOUCHED] [apps/desktop/src/lib/studio_helpers.ts](../apps/desktop/src/lib/studio_helpers.ts)** (*Domain Engine*, max CC=19): `hasOrganizeDraftChanges` (L73, CC:4, callers:1), `fetchDocFormFieldsCached` (L111, CC:2, callers:1), `fetchPageAnnotationsCached` (L132, CC:2, callers:1), `fetchSystemFontsOnce` (L155, CC:2, callers:1)
- **[UNTOUCHED] [apps/desktop/src/lib/object_canvas_math.ts](../apps/desktop/src/lib/object_canvas_math.ts)** (*Domain Engine*, max CC=17): `applyNormalizedResize` (L40, CC:17, callers:1), `rotateRectAroundCenter90` (L108, CC:2, callers:1), `tupleToPdfRect` (L12, CC:0, callers:1), `pdfRectToTuple` (L16, CC:0, callers:1)
- **[UNTOUCHED] [scripts/fetch_pdfium.py](../scripts/fetch_pdfium.py)** (*Domain Engine*, max CC=8): `fetch_pdfium` (L84, CC:8, callers:1), `_resolve_asset_digest` (L49, CC:8, callers:1), `_detect_platform_slug` (L20, CC:4, callers:1), `_resolve_latest_tag` (L35, CC:2, callers:1)
- **[UNTOUCHED] [apps/desktop/src/lib/ipc_office.ts](../apps/desktop/src/lib/ipc_office.ts)** (*Domain Engine*, max CC=16): `dataUrlToPngBytes` (L325, CC:2, callers:1), `pickSavePdfDialog` (L21, CC:1, callers:1), `readFileAsDataUrl` (L338, CC:0, callers:1), `loadHtmlImage` (L347, CC:0, callers:1)
- **[UNTOUCHED] [apps/desktop/src/lib/a11y.ts](../apps/desktop/src/lib/a11y.ts)** (*Domain Engine*, max CC=19): `handleKeydown` (L54, CC:12, callers:1), `getFocusable` (L15, CC:1, callers:2), `rovingTabs` (L114, CC:19, callers:0), `activate` (L27, CC:7, callers:0)
- **[UNTOUCHED] [apps/desktop/src/i18n/index.svelte.ts](../apps/desktop/src/i18n/index.svelte.ts)** (*Domain Engine*, max CC=11): `I18nState.setLocale` (L29, CC:0, callers:1), `I18nState.format` (L43, CC:0, callers:1), `I18nState` (L9, CC:11, callers:0), `Locale` (L4, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/viewport_nav.ts](../apps/desktop/src/lib/viewport_nav.ts)** (*Surface Ui*, max CC=11): `loadPageLinksCached` (L149, CC:6, callers:1), `computePostZoomScroll` (L139, CC:2, callers:1), `handleViewportNavKey` (L177, CC:11, callers:0), `getPageSearchRects` (L219, CC:11, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/organize_dnd.ts](../apps/desktop/src/lib/organize_dnd.ts)** (*Domain Engine*, max CC=5): `clearTabOrganizeCards` (L25, CC:0, callers:1), `selectCardRange` (L96, CC:0, callers:1), `nextSelectionAfterClick` (L113, CC:5, callers:0), `findCardUidUnderPointer` (L48, CC:4, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/canvas_action.ts](../apps/desktop/src/lib/canvas_action.ts)** (*Domain Engine*, max CC=19): `paint` (L30, CC:19, callers:0), `sameParams` (L13, CC:5, callers:0), `PageCanvasParams` (L4, CC:0, callers:0), `pageCanvasAction` (L24, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/viewport_controller.ts](../apps/desktop/src/lib/viewport_controller.ts)** (*Surface Ui*, max CC=14): `computeViewportDragSelection` (L55, CC:14, callers:0), `loadVisibleSlotsAssets` (L113, CC:8, callers:0), `isViewportModalOpen` (L217, CC:8, callers:0), `applyWheelZoomAnchor` (L139, CC:6, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/rail_helpers.ts](../apps/desktop/src/lib/rail_helpers.ts)** (*Domain Engine*, max CC=10): `computeVisibleTocRows` (L14, CC:10, callers:0), `extractDocAttachment` (L70, CC:10, callers:0), `buildSinglePageOrganizeOps` (L34, CC:4, callers:0), `formatAttachmentSizeMb` (L104, CC:2, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/edit_helpers.ts](../apps/desktop/src/lib/edit_helpers.ts)** (*Domain Engine*, max CC=4): `mergeFontChoices` (L16, CC:4, callers:0), `computeMaxBoundWidthPct` (L42, CC:4, callers:0), `widenBlockMaxRightPt` (L91, CC:3, callers:0), `TextAlignMode` (L5, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/ipc_phase3.ts](../apps/desktop/src/lib/ipc_phase3.ts)** (*Domain Engine*, max CC=4): `checkForAppUpdate` (L242, CC:4, callers:0), `signPdfDigital` (L102, CC:3, callers:0), `verifyPdfSignatures` (L48, CC:2, callers:0), `detectScannedPages` (L118, CC:2, callers:0)
- **[UNTOUCHED] [.env.example](../.env.example)** (*Foundation*, max CC=0): `ENV_CONTRACT` (L1, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/types.ts](../apps/desktop/src/lib/types.ts)** (*Foundation*, max CC=0): `ThemeMode` (L1, CC:0, callers:0), `ViewMode` (L2, CC:0, callers:0), `OfficeLens` (L3, CC:0, callers:0), `SideRailTab` (L4, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/main.ts](../apps/desktop/src/main.ts)** (*Domain Engine*, max CC=0): module-level
- **[UNTOUCHED] [apps/desktop/src-tauri/build.rs](../apps/desktop/src-tauri/build.rs)** (*Domain Engine*, max CC=0): `main` (L1, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/commands.rs](../apps/desktop/src-tauri/src/commands.rs)** (*Domain Engine*, max CC=0): `OpenDocumentPayload` (L25, CC:0, callers:0), `RecoveryTabSnapshot` (L40, CC:0, callers:0), `RecoveryDraft` (L49, CC:0, callers:0), `lock_err` (L55, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/commands_edit.rs](../apps/desktop/src-tauri/src/commands_edit.rs)** (*Domain Engine*, max CC=0): `EditMutationPayload` (L29, CC:0, callers:0), `TempFileGuard` (L34, CC:0, callers:0), `Drop` (L35, CC:0, callers:0), `drop` (L36, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/commands_office.rs](../apps/desktop/src-tauri/src/commands_office.rs)** (*Domain Engine*, max CC=0): `compress_document` (L21, CC:0, callers:0), `redact_document` (L39, CC:0, callers:0), `organize_document` (L57, CC:0, callers:0), `images_to_pdf_cmd` (L76, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/commands_phase3.rs](../apps/desktop/src-tauri/src/commands_phase3.rs)** (*Domain Engine*, max CC=0): `validate_ipc_file_path` (L29, CC:0, callers:0), `validate_ipc_image_path` (L33, CC:0, callers:0), `verify_signatures_cmd` (L38, CC:0, callers:0), `list_signing_certs_cmd` (L73, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/commands_stage.rs](../apps/desktop/src-tauri/src/commands_stage.rs)** (*Domain Engine*, max CC=0): `TempFileGuard` (L31, CC:0, callers:0), `Drop` (L33, CC:0, callers:0), `drop` (L34, CC:0, callers:0), `temp_stage_path` (L39, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/lib.rs](../apps/desktop/src-tauri/src/lib.rs)** (*Domain Engine*, max CC=0): `extract_pdf_args` (L26, CC:0, callers:0), `handle_window_event` (L47, CC:0, callers:0), `build_tauri_app` (L61, CC:0, callers:0), `run` (L176, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/main.rs](../apps/desktop/src-tauri/src/main.rs)** (*Domain Engine*, max CC=0): `main` (L3, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/ocr_cache.rs](../apps/desktop/src-tauri/src/ocr_cache.rs)** (*Domain Engine*, max CC=0): `OcrAddonProgressEvent` (L17, CC:0, callers:0), `OcrPageReadyEvent` (L27, CC:0, callers:0), `SingleFlightState` (L35, CC:0, callers:0), `SingleFlightGuard` (L40, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/ocr_scheduler.rs](../apps/desktop/src-tauri/src/ocr_scheduler.rs)** (*Domain Engine*, max CC=0): `JobQueueState` (L26, CC:0, callers:0), `DocOcrJob` (L31, CC:0, callers:0), `OcrScheduler` (L40, CC:0, callers:0), `OcrScheduler` (L48, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/state.rs](../apps/desktop/src-tauri/src/state.rs)** (*Domain Engine*, max CC=0): `OpenDocMeta` (L13, CC:0, callers:0), `AppState` (L22, CC:0, callers:0), `AppState` (L31, CC:0, callers:0), `new` (L32, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/tray.rs](../apps/desktop/src-tauri/src/tray.rs)** (*Domain Engine*, max CC=0): `show_and_focus_main` (L12, CC:0, callers:0), `handle_tray_menu_event` (L20, CC:0, callers:0), `setup_tray` (L53, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/wave5_tests.rs](../apps/desktop/src-tauri/src/wave5_tests.rs)** (*Domain Engine*, max CC=0): `sample_cached_page` (L28, CC:0, callers:0), `ocr_cache_lru_evicts_oldest_over_limit_and_hits_fast` (L53, CC:0, callers:0), `ocr_scheduler_priority_queue_reprioritize_cancel_and_single_flight` (L101, CC:0, callers:0), `win_default_app_portable_detection_and_user_choice_parsing` (L177, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/win_default_app.rs](../apps/desktop/src-tauri/src/win_default_app.rs)** (*Domain Engine*, max CC=0): `build_open_command` (L7, CC:0, callers:0), `build_icon_value` (L13, CC:0, callers:0), `build_app_paths_key` (L19, CC:0, callers:0), `is_legacy_zunpdf_command` (L25, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/svelte.config.js](../apps/desktop/svelte.config.js)** (*Foundation*, max CC=0): module-level
- **[UNTOUCHED] [apps/desktop/vite.config.ts](../apps/desktop/vite.config.ts)** (*Foundation*, max CC=0): module-level

## 5. Decision Ledger & Falsified Dead-End Hypotheses
### Architectural Decisions
- **Layer 0 (`crates/zunpdf-core`):** Engine-agnostic `PageTransform(MediaBox, CropBox, Rotate, UserUnit, DPI)`, `SafetyPolicy` + `CycleGuard`, `PrefixSumLayout`, `compute_union_coverage` / `detect_strip_slicing`, `RgbaFrame` 12-byte binary IPC framing, core models (`OcgLayer`, `SignatureClass`, `EncryptionInfo`, `OracleTier`), and Phase 2 `office_models` (`CompressOptions`, `CompressReport`, `RedactionRegion`, `RedactionReceipt`, `PageOpSpec`, `WatermarkOptions`, `PageNumberOptions`, `StampPlacement`, `ProtectOptions`, `CompareReport`). Zero C/C++ dependencies.
- **Layer 1A (`crates/zunpdf-render-pdfium`):** Dedicated single-threaded `PdfiumActor` (`std::thread`) with priority queue (`VisibleViewport > Adjacent > Thumbnail`), `BoundedTileCache` (`96 MB` LRU cap), dynamic `PDFium` loader (`ZUNPDF_PDFIUM_PATH` -> `vendor/pdfium`), cycle-guarded TOC walker, `FPDF_ImportPages` lossless merge, Phase 2 4-stage CAD Indexed Flate + SSIM guardrail compressor (`compress.rs`), irreversible surgical + high-DPI raster wipe redactor with triple verification (`redact.rs`), CropBox/rotation-aware watermark/stamp/numbering & O(1)-RAM compare (`office_ops.rs`, `actor_ops.rs`), and RAII `TempFileGuard` atomic replacement (`render.rs`).
- **Layer 1B (`crates/zunpdf-struct`):** Pure-Rust `lopdf 0.48.0` structural engine with offset pre-stripping (`pdf20-offset-start.pdf`), PDF 2.0 UTF-8 BOM decoding, `/OCProperties` parser & in-memory visibility patcher, recursive `/Names/EmbeddedFiles/Kids` + `/AF` + `/Annot` attachment walker, trailer `/Encrypt` detection (`was_encrypted()`), 4-class signature taxonomy, Phase 2 full-dict stream deduplication & PNG-Up Indexed Flate PDF assembly (`compress.rs`), AES-256 `V=5, R=6` lock/unlock (`security.rs`), and indirect + inline `/Annots` COS metadata scrubber (`redact_scrub.rs`).
- **Layer 2 (`crates/zunpdf-oracle`):** Killable subprocess harness running all 122 corpus samples (`105.13 MB`) with `sysinfo` RSS telemetry -> writes `docs/benchmarks/oracle-report.md`.
- **Layer 3 (`crates/zunpdf-cli`):** Cross-platform `clap` CLI exposing `info`, `render`, `text`, `search`, `toc`, `layers`, `table-tsv`, `merge`, `split`, `print` (`--dry-run`, `--scale poster-a3`, `--n-up`, `--booklet`, `--grayscale`), `bench`, and Phase 2 `compress`, `redact`, `organize`, `images-to-pdf`, `watermark`, `page-numbers`, `stamp`, `protect`, `unlock`, `compare`.
- **Layer 4 (`apps/desktop` — Tauri v2.13 + Svelte 5 + Tailwind v4):**
- `src-tauri`: Single-Instance plugin (registered first), System Tray standby (`keep_warm_in_tray`), `.pdf` Explorer association, Ed25519 GitHub Releases updater config (`.github/workflows/release.yml`), Zero-JSON binary RGBA IPC (`12-byte LE (w, h, stride) + raw RGBA`), and Phase 2 async office commands (`commands_office.rs`, including streaming `compare_documents_cmd` & single-page `render_compare_diff_rgba`).
- `src`: Swiss Mineral Archival UI (`Be Vietnam Pro` + `IBM Plex Mono`, `light` / `sepia` / `dark` + Night Paper Tint, `vi.json`/`en.json` i18n, 5 Contextual Lenses, `HomeHub`, GPU Crisp Swap `PdfViewport` + `SplitReferencePane` + `Sao chép bảng vào Excel`, conditional `Lớp bản vẽ` SideRail, IME-safe Search & `CommandPalette`, Windows GDI `PrintDialog`, plus Phase 2 `OrganizeGrid`, `RedactionPanel`, `SignSealDrawer`, `CompressModal`, `CompareView`, `DocumentToolsModal`, `ViewportToolOverlay`, per-tab `pendingRedactions` + password forwarding & `reloadTabsForPath`).
- **Empirical QPDF Gate (`Phase 0`):** `lopdf 0.48.0` + offset pre-pass achieved **`109/109` (`0.0%` failure)** on `MustRender` corpus samples -> pure-Rust structural path cleared gate without requiring QPDF C++ bindings.
- **Boundary B1 (Environment Hygiene):** Zero hardcoded user paths; `scripts/fetch_pdfium.py` resolves OS/arch dynamically and `loader.rs` searches `ZUNPDF_PDFIUM_PATH`, exe directory, and ancestor `vendor/pdfium/`.
- **Atomic File Writes & SSIM Guardrail (`Phase 2`):** Office mutators serialize via sibling `.<name>.<pid>.<nanos>.zunpdf.tmp` guarded by RAII `TempFileGuard`, drop open `PdfDocument` handles before `rename` (preventing Windows sharing violations when `input == output`), and enforce worst-patch windowed SSIM (`180 DPI` ref, `64 MB` tile cap) before committing compressed outputs.

### Falsified Dead-Ends (Do Not Repeat)
- *(Record tried hypotheses that failed verification so subsequent turns/subagents never repeat dead-ends)*
