# Living Project Atlas & Shared Mental Model — `ZunPDF`

## 1. Shared Mental Model 4-Chunk Sync (<= 10-Second Read)
1. **Business Intent:** **Primary Goal:** Deliver verified bounded-horizon increments (Verified scenarios: 0, Open: 2, Spec-to-Code MCI: FAIL (1 MCI))
2. **Causal Data Flow (`UI -> API -> Data`):** AiAssistantDrawer.svelte -> AiAssistantDrawer.svelte -> AiAssistantDrawer_state | AnnotatePanel.svelte -> AnnotatePanel.svelte -> AnnotatePanel_state | CommandPalette.svelte -> CommandPalette.svelte -> CommandPalette_state
3. **Untouched Blast-Radius Shield:** 100% untouched sibling modules: .env.example, apps/desktop/src/i18n/index.svelte.ts, apps/desktop/src/lib/a11y.ts, apps/desktop/src/lib/canvas_action.ts, apps/desktop/src/lib/ipc_office.ts, apps/desktop/src/lib/ipc_phase3.ts
4. **Boundary Risks & 10s Spot-Check:** Orphaned Read entities: 0 (none) | Complexity hotspots (cc>=15): 4 | 10s Spot-Check: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`
- **Snapshot Delta:** No prior baseline snapshot.

## 2. Review Spotlight (Top-3 Verification Questions)
1. **[UNTESTED_HIGH_IMPACT_SYMBOL] `apps/desktop/src/lib/text_selection.ts:extractSelectedText (L214)`** — What verifies 'extractSelectedText' (CC=19, 2 caller(s), risk=171) when given malformed or boundary inputs?
2. **[UNTESTED_HIGH_IMPACT_SYMBOL] `apps/desktop/src/lib/text_selection.ts:computeSelectionRects (L261)`** — What verifies 'computeSelectionRects' (CC=15, 1 caller(s), risk=90) when given malformed or boundary inputs?
3. **[UNTESTED_HIGH_IMPACT_SYMBOL] `apps/desktop/src/lib/text_selection.ts:spanCharBoxes (L38)`** — What verifies 'spanCharBoxes' (CC=10, 2 caller(s), risk=90) when given malformed or boundary inputs?

## 3. End-to-End Business & User Flows (`User Journey -> UI -> API -> Data`)
```mermaid
flowchart LR
    U1["UI: AiAssistantDrawer.svelte"] --> A1["Engine/API: AiAssistantDrawer.svelte"] --> D1["Data: AiAssistantDrawer_state (CLOSED_SSOT)"]
    U2["UI: AnnotatePanel.svelte"] --> A2["Engine/API: AnnotatePanel.svelte"] --> D2["Data: AnnotatePanel_state (CLOSED_SSOT)"]
```

| Flow ID | UI Surface / Entry | API / Domain Service | Data Entity / Table | Lifecycle Status |
|---|---|---|---|---|
| `FLOW-01` | `apps/desktop/src/components/AiAssistantDrawer.svelte` | `apps/desktop/src/components/AiAssistantDrawer.svelte` | `AiAssistantDrawer_state` | **CLOSED_SSOT** |
| `FLOW-02` | `apps/desktop/src/components/AnnotatePanel.svelte` | `apps/desktop/src/components/AnnotatePanel.svelte` | `AnnotatePanel_state` | **CLOSED_SSOT** |
| `FLOW-03` | `apps/desktop/src/components/CommandPalette.svelte` | `apps/desktop/src/components/CommandPalette.svelte` | `CommandPalette_state` | **CLOSED_SSOT** |
| `FLOW-04` | `apps/desktop/src/components/CompressModal.svelte` | `apps/desktop/src/components/CompressModal.svelte` | `CompressModal_state` | **CLOSED_SSOT** |

## 4. 5-Layer Architecture Delta & Blast-Radius Map
```mermaid
flowchart LR
    S1["MODIFIED: Cargo.toml (Foundation)"]
    S2["MODIFIED: package.json (Foundation)"]
    S3["MODIFIED: Cargo.toml (Foundation)"]
    S4["MODIFIED: tauri.conf.json (Foundation)"]
    S5["MODIFIED: en.json (Foundation)"]
    S1 --> S2
    S2 --> S3
    S3 --> S4
    S4 --> S5
    U0["UNTOUCHED: .env.example, index.svelte.ts (100% Intact)"]
```

- **[MODIFIED] [apps/desktop/src/lib/preview_mock.ts](../apps/desktop/src/lib/preview_mock.ts)** (*Surface Ui*, max CC=7): `previewSearch` (L363, CC:7, callers:1), `previewRenderPageBitmap` (L330, CC:6, callers:1), `renderCadCanvas` (L244, CC:5, callers:1), `previewApplyInlineTextEdit` (L478, CC:3, callers:1)
- **[ADDED] [apps/desktop/src/lib/text_selection.ts](../apps/desktop/src/lib/text_selection.ts)** (*Domain Engine*, max CC=19): `extractSelectedText` (L214, CC:19, callers:2), `computeSelectionRects` (L261, CC:15, callers:1), `findBestSpanIndex` (L76, CC:13, callers:1), `hitTestTextPoint` (L109, CC:11, callers:1)
- **[MODIFIED] [apps/desktop/src/lib/store.svelte.ts](../apps/desktop/src/lib/store.svelte.ts)** (*Api Wiring*, max CC=91): `StudioStore.readStored` (L86, CC:0, callers:1), `StudioStore.readStored` (L96, CC:0, callers:1), `StudioStore.registerInlineEditFlusher` (L120, CC:0, callers:1), `StudioStore.guardWindowClose` (L138, CC:0, callers:1)
- **[MODIFIED] [apps/desktop/src/lib/viewport_math.ts](../apps/desktop/src/lib/viewport_math.ts)** (*Surface Ui*, max CC=24): `computePageDisplaySize` (L73, CC:6, callers:2), `nativeRotationDeg` (L10, CC:3, callers:3), `projectPdfRectToNormalized` (L108, CC:3, callers:1), `normalizedBoxToPdfRect` (L132, CC:3, callers:1)
- **[ADDED] [apps/desktop/src/lib/ipc_edit.ts](../apps/desktop/src/lib/ipc_edit.ts)** (*Domain Engine*, max CC=2): `useTauriDoc` (L28, CC:1, callers:15), `extractPageLinks` (L49, CC:1, callers:1), `detectScannedPages` (L203, CC:2, callers:0), `searchDocumentV2` (L32, CC:1, callers:0)
- **[MODIFIED] [apps/desktop/src/lib/ipc.ts](../apps/desktop/src/lib/ipc.ts)** (*Domain Engine*, max CC=8): `decodeRgbaIpcPacket` (L52, CC:8, callers:2), `normalizeBinaryBuffer` (L38, CC:3, callers:1), `pickPdfFilesDialog` (L229, CC:3, callers:1), `openDocument` (L83, CC:2, callers:2)
- **[ADDED] [apps/desktop/src/lib/doc_mutations.ts](../apps/desktop/src/lib/doc_mutations.ts)** (*Domain Engine*, max CC=12): `writeStored` (L26, CC:1, callers:2), `writeStoredJson` (L47, CC:1, callers:2), `basenameFromPath` (L71, CC:1, callers:1), `omitTabRecord` (L160, CC:1, callers:1)
- **[MODIFIED] [apps/desktop/src/lib/organize_dnd.ts](../apps/desktop/src/lib/organize_dnd.ts)** (*Domain Engine*, max CC=5): `selectCardRange` (L96, CC:0, callers:1), `nextSelectionAfterClick` (L113, CC:5, callers:0), `findCardUidUnderPointer` (L48, CC:4, callers:0), `loadTabOrganizeCards` (L19, CC:2, callers:0)
- **[ADDED] [apps/desktop/src/lib/viewport_nav.ts](../apps/desktop/src/lib/viewport_nav.ts)** (*Surface Ui*, max CC=11): `handleViewportNavKey` (L177, CC:11, callers:0), `getPageSearchRects` (L219, CC:11, callers:0), `buildViewportLayout` (L58, CC:9, callers:0), `loadPageLinksCached` (L149, CC:6, callers:0)
- **[MODIFIED] [apps/desktop/src/lib/types.ts](../apps/desktop/src/lib/types.ts)** (*Foundation*, max CC=0): `ThemeMode` (L1, CC:0, callers:0), `ViewMode` (L2, CC:0, callers:0), `OfficeLens` (L3, CC:0, callers:0), `SideRailTab` (L4, CC:0, callers:0)
- **[ADDED] [apps/desktop/src-tauri/src/commands_edit.rs](../apps/desktop/src-tauri/src/commands_edit.rs)** (*Domain Engine*, max CC=0): `EditMutationPayload` (L28, CC:0, callers:0), `TempFileGuard` (L33, CC:0, callers:0), `Drop` (L34, CC:0, callers:0), `drop` (L35, CC:0, callers:0)
- **[MODIFIED] [apps/desktop/src-tauri/src/commands_office.rs](../apps/desktop/src-tauri/src/commands_office.rs)** (*Domain Engine*, max CC=0): `compress_document` (L20, CC:0, callers:0), `redact_document` (L36, CC:0, callers:0), `organize_document` (L52, CC:0, callers:0), `images_to_pdf_cmd` (L69, CC:0, callers:0)
- **[MODIFIED] [apps/desktop/src-tauri/src/commands_phase3.rs](../apps/desktop/src-tauri/src/commands_phase3.rs)** (*Domain Engine*, max CC=0): `validate_ipc_file_path` (L25, CC:0, callers:0), `validate_ipc_image_path` (L29, CC:0, callers:0), `verify_signatures_cmd` (L34, CC:0, callers:0), `list_signing_certs_cmd` (L40, CC:0, callers:0)
- **[MODIFIED] [apps/desktop/src-tauri/src/lib.rs](../apps/desktop/src-tauri/src/lib.rs)** (*Domain Engine*, max CC=0): `extract_pdf_args` (L19, CC:0, callers:0), `handle_window_event` (L40, CC:0, callers:0), `build_tauri_app` (L53, CC:0, callers:0), `run` (L141, CC:0, callers:0)
- **[ADDED] [crates/zunpdf-core/src/edit_models.rs](../crates/zunpdf-core/src/edit_models.rs)** (*Foundation*, max CC=0): `SearchOptions` (L10, CC:0, callers:0), `Default` (L16, CC:0, callers:0), `default` (L17, CC:0, callers:0), `SearchDocumentResponse` (L28, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-core/src/lib.rs](../crates/zunpdf-core/src/lib.rs)** (*Domain Engine*, max CC=0): module-level
- **[MODIFIED] [crates/zunpdf-core/src/models.rs](../crates/zunpdf-core/src/models.rs)** (*Foundation*, max CC=0): `DocumentId` (L10, CC:0, callers:0), `TileKey` (L14, CC:0, callers:0), `RenderPriority` (L27, CC:0, callers:0), `RgbaFrame` (L36, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-core/src/net_fs.rs](../crates/zunpdf-core/src/net_fs.rs)** (*Domain Engine*, max CC=0): `next_temp_seq` (L13, CC:0, callers:0), `is_blocked_ip` (L20, CC:0, callers:0), `is_blocked_ipv4` (L65, CC:0, callers:0), `is_ipv6_ula` (L80, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-core/src/print_layout.rs](../crates/zunpdf-core/src/print_layout.rs)** (*Domain Engine*, max CC=0): `parse_one_based_page` (L8, CC:0, callers:0), `push_unique_index` (L21, CC:0, callers:0), `filter_subset` (L27, CC:0, callers:0), `parse_page_ranges` (L36, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-ocr/src/lib.rs](../crates/zunpdf-ocr/src/lib.rs)** (*Domain Engine*, max CC=0): `detect_scanned_pages_open_doc` (L35, CC:0, callers:0), `detect_scanned_pages` (L53, CC:0, callers:0), `ocr_target_box` (L65, CC:0, callers:0), `effective_ocr_rot` (L71, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-ocr/src/preprocess.rs](../crates/zunpdf-ocr/src/preprocess.rs)** (*Domain Engine*, max CC=0): `TileWindow` (L9, CC:0, callers:0), `page_needs_ocr` (L18, CC:0, callers:0), `projection_variances` (L42, CC:0, callers:0), `slice_variance` (L92, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-ocr/tests/small_text_accuracy.rs](../crates/zunpdf-ocr/tests/small_text_accuracy.rs)** (*Verification*, max CC=0): `det_bgr_channels_unclip_micro_boxes_and_reading_order_work` (L15, CC:0, callers:0), `tr3_embedded_bbox_stays_anchored_on_right_half_of_page` (L75, CC:0, callers:0), `RestoreAddonsEnv` (L124, CC:0, callers:0), `Drop` (L125, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-render-pdfium/src/actor.rs](../crates/zunpdf-render-pdfium/src/actor.rs)** (*Domain Engine*, max CC=0): `PrioritizedJob` (L24, CC:0, callers:0), `PartialEq` (L32, CC:0, callers:0), `eq` (L33, CC:0, callers:0), `Eq` (L38, CC:0, callers:0)
- **[ADDED] [crates/zunpdf-render-pdfium/src/actor_edit.rs](../crates/zunpdf-render-pdfium/src/actor_edit.rs)** (*Domain Engine*, max CC=0): `Reply` (L23, CC:0, callers:0), `DocBytesPayload` (L24, CC:0, callers:0), `MutationReply` (L25, CC:0, callers:0), `EditTask` (L27, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-render-pdfium/src/actor_state.rs](../crates/zunpdf-render-pdfium/src/actor_state.rs)** (*Domain Engine*, max CC=0): `OpenedSummary` (L28, CC:0, callers:0), `OpenedFullSummary` (L35, CC:0, callers:0), `DocEntry` (L41, CC:0, callers:0), `DocEntry` (L54, CC:0, callers:0)
- **[ADDED] [crates/zunpdf-render-pdfium/src/edit_engine.rs](../crates/zunpdf-render-pdfium/src/edit_engine.rs)** (*Domain Engine*, max CC=0): `PdfiumColor` (L26, CC:0, callers:0), `TextLineStyle` (L28, CC:0, callers:0), `ScanCtx` (L36, CC:0, callers:0), `find_scan_image` (L47, CC:0, callers:0)
- **[ADDED] [crates/zunpdf-render-pdfium/src/edit_layout.rs](../crates/zunpdf-render-pdfium/src/edit_layout.rs)** (*Domain Engine*, max CC=0): `ObjTextPiece` (L10, CC:0, callers:0), `rect_along_span` (L25, CC:0, callers:0), `angle_diff_deg` (L41, CC:0, callers:0), `LineCluster` (L46, CC:0, callers:0)
- **[ADDED] [crates/zunpdf-render-pdfium/src/font_match.rs](../crates/zunpdf-render-pdfium/src/font_match.rs)** (*Domain Engine*, max CC=0): `FontMatchSpec` (L10, CC:0, callers:0), `WinQuad` (L19, CC:0, callers:0), `WinQuad` (L21, CC:0, callers:0), `strip_subset_prefix` (L66, CC:0, callers:0)
- **[ADDED] [crates/zunpdf-render-pdfium/src/legacy_vn.rs](../crates/zunpdf-render-pdfium/src/legacy_vn.rs)** (*Domain Engine*, max CC=0): `LegacyVnEncoding` (L5, CC:0, callers:0), `strip_subset_prefix` (L12, CC:0, callers:0), `detect_legacy_vn_font` (L23, CC:0, callers:0), `is_legacy_vn_font` (L44, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-render-pdfium/src/lib.rs](../crates/zunpdf-render-pdfium/src/lib.rs)** (*Domain Engine*, max CC=0): `workspace_sample` (L68, CC:0, callers:0), `actor_renders_vietnamese_encrypted_rotated_and_pharmedic_samples` (L82, CC:0, callers:0), `search_table_tsv_split_poster_a3_and_ocg_patch_work_end_to_end` (L140, CC:0, callers:0), `print_modes_booklet_nup_grayscale_shrink_a4_and_subset_work` (L199, CC:0, callers:0)
- **[ADDED] [crates/zunpdf-render-pdfium/src/scan_inpaint.rs](../crates/zunpdf-render-pdfium/src/scan_inpaint.rs)** (*Domain Engine*, max CC=0): `RasterTextStyle` (L9, CC:0, callers:0), `image_px_to_pdf_point` (L20, CC:0, callers:0), `pdf_rect_to_image_px_box` (L37, CC:0, callers:0), `luma_rgb` (L79, CC:0, callers:0)
- **[ADDED] [crates/zunpdf-render-pdfium/src/search.rs](../crates/zunpdf-render-pdfium/src/search.rs)** (*Domain Engine*, max CC=0): `SearchPageStats` (L17, CC:0, callers:0), `SearchPageStats` (L23, CC:0, callers:0), `unicode_map_error_ratio` (L26, CC:0, callers:0), `RawIndexedChar` (L36, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-render-pdfium/src/text.rs](../crates/zunpdf-render-pdfium/src/text.rs)** (*Domain Engine*, max CC=0): `PdfiumRect` (L18, CC:0, callers:0), `to_core_rect` (L20, CC:0, callers:0), `union_rects` (L29, CC:0, callers:0), `rects_overlap_or_center_inside` (L42, CC:0, callers:0)
- **[ADDED] [crates/zunpdf-render-pdfium/tests/v050_edit_qa_regressions.rs](../crates/zunpdf-render-pdfium/tests/v050_edit_qa_regressions.rs)** (*Verification*, max CC=0): `commit_from_block` (L15, CC:0, callers:0), `build_scan_pdf` (L36, CC:0, callers:0), `qa_wave5_rotated_vector_and_rawscan_fallback` (L127, CC:0, callers:0), `qa_wave5_explicit_black_vs_sampled_scan_ink` (L204, CC:0, callers:0)
- **[ADDED] [crates/zunpdf-render-pdfium/tests/v050_edit_search_selection.rs](../crates/zunpdf-render-pdfium/tests/v050_edit_search_selection.rs)** (*Verification*, max CC=0): `workspace_sample` (L20, CC:0, callers:0), `scratch_proof_path` (L33, CC:0, callers:0), `commit_from_block` (L39, CC:0, callers:0), `build_sample_vector_pdf` (L60, CC:0, callers:0)
- **[UNTOUCHED] [scripts/fetch_samples.py](../scripts/fetch_samples.py)** (*Domain Engine*, max CC=45): `write_catalog_markdown` (L666, CC:45, callers:1), `profile_pdf_direct` (L499, CC:15, callers:2), `profile_pdf_safe` (L598, CC:10, callers:1), `SampleSpec` (L33, CC:0, callers:2)
- **[UNTOUCHED] [scripts/fetch_pdfium.py](../scripts/fetch_pdfium.py)** (*Domain Engine*, max CC=8): `fetch_pdfium` (L84, CC:8, callers:1), `_resolve_asset_digest` (L49, CC:8, callers:1), `_detect_platform_slug` (L20, CC:4, callers:1), `_resolve_latest_tag` (L35, CC:2, callers:1)
- **[UNTOUCHED] [apps/desktop/src/lib/a11y.ts](../apps/desktop/src/lib/a11y.ts)** (*Domain Engine*, max CC=19): `handleKeydown` (L54, CC:12, callers:1), `getFocusable` (L15, CC:1, callers:2), `rovingTabs` (L114, CC:19, callers:0), `activate` (L27, CC:7, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/ipc_office.ts](../apps/desktop/src/lib/ipc_office.ts)** (*Domain Engine*, max CC=16): `readFileAsDataUrl` (L338, CC:0, callers:1), `loadHtmlImage` (L347, CC:0, callers:1), `cleanImageWhiteBackgroundDataUrl` (L284, CC:16, callers:0), `pickImageFilesDialog` (L30, CC:3, callers:0)
- **[UNTOUCHED] [apps/desktop/src/i18n/index.svelte.ts](../apps/desktop/src/i18n/index.svelte.ts)** (*Domain Engine*, max CC=11): `I18nState.setLocale` (L29, CC:0, callers:1), `I18nState.format` (L43, CC:0, callers:1), `I18nState` (L9, CC:11, callers:0), `Locale` (L4, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/canvas_action.ts](../apps/desktop/src/lib/canvas_action.ts)** (*Domain Engine*, max CC=19): `paint` (L30, CC:19, callers:0), `sameParams` (L13, CC:5, callers:0), `PageCanvasParams` (L4, CC:0, callers:0), `pageCanvasAction` (L24, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/ipc_phase3.ts](../apps/desktop/src/lib/ipc_phase3.ts)** (*Domain Engine*, max CC=4): `checkForAppUpdate` (L239, CC:4, callers:0), `signPdfDigital` (L96, CC:3, callers:0), `verifyPdfSignatures` (L48, CC:2, callers:0), `detectScannedPages` (L112, CC:2, callers:0)
- **[UNTOUCHED] [.env.example](../.env.example)** (*Foundation*, max CC=0): `ENV_CONTRACT` (L1, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/main.ts](../apps/desktop/src/main.ts)** (*Domain Engine*, max CC=0): module-level
- **[UNTOUCHED] [apps/desktop/src-tauri/build.rs](../apps/desktop/src-tauri/build.rs)** (*Domain Engine*, max CC=0): `main` (L1, CC:0, callers:0)

## 5. Decision Ledger & Falsified Dead-End Hypotheses
### Architectural Decisions
- **Layer 0 (`crates/zunpdf-core`):** Engine-agnostic `PageTransform(MediaBox, CropBox, Rotate, UserUnit, DPI)`, `SafetyPolicy` + `CycleGuard`, `PrefixSumLayout`, `compute_union_coverage` / `detect_strip_slicing`, `RgbaFrame` 12-byte binary IPC framing, core models (`OcgLayer`, `SignatureClass`, `EncryptionInfo`, `OracleTier`), and Phase 2 `office_models` (`CompressOptions`, `CompressReport`, `RedactionRegion`, `RedactionReceipt`, `PageOpSpec`, `WatermarkOptions`, `PageNumberOptions`, `StampPlacement`, `ProtectOptions`, `CompareReport`). Zero C/C++ dependencies.
- **Layer 1A (`crates/zunpdf-render-pdfium`):** Dedicated single-threaded `PdfiumActor` (`std::thread`) with priority queue (`VisibleViewport > Adjacent > Thumbnail`), `BoundedTileCache` (`96 MB` LRU cap), dynamic `PDFium` loader (`ZUNPDF_PDFIUM_PATH` -> `vendor/pdfium`), cycle-guarded TOC walker, `FPDF_ImportPages` lossless merge, Phase 2 4-stage CAD Indexed Flate + SSIM guardrail compressor (`compress.rs`), irreversible surgical + high-DPI raster wipe redactor with triple verification (`redact.rs`), CropBox/rotation-aware watermark/stamp/numbering & O(1)-RAM compare (`office_ops.rs`, `actor_ops.rs`), and RAII `TempFileGuard` atomic replacement (`render.rs`).
- **Layer 1B (`crates/zunpdf-struct`):** Pure-Rust `lopdf 0.48.0` structural engine with offset pre-stripping (`pdf20-offset-start.pdf`), PDF 2.0 UTF-8 BOM decoding, `/OCProperties` parser & in-memory visibility patcher, recursive `/Names/EmbeddedFiles/Kids` + `/AF` + `/Annot` attachment walker, trailer `/Encrypt` detection (`was_encrypted()`), 4-class signature taxonomy, Phase 2 full-dict stream deduplication & PNG-Up Indexed Flate PDF assembly (`compress.rs`), AES-256 `V=5, R=6` lock/unlock (`security.rs`), and indirect + inline `/Annots` COS metadata scrubber (`redact_scrub.rs`).
- **Layer 2 (`crates/zunpdf-oracle`):** Killable subprocess harness running all 122 corpus samples (`105.13 MB`) with `sysinfo` RSS telemetry -> writes `docs/benchmarks/oracle-report.md`.
- **Layer 3 (`crates/zunpdf-cli`):** Cross-platform `clap` CLI exposing `info`, `render`, `text`, `search`, `toc`, `layers`, `table-tsv`, `merge`, `split`, `print` (`--dry-run`, `--scale poster-a3`, `--n-up`, `--booklet`, `--grayscale`), `bench`, and Phase 2 `compress`, `redact`, `organize`, `images-to-pdf`, `watermark`, `page-numbers`, `stamp`, `protect`, `unlock`, `compare`.
- **Layer 4 (`apps/desktop` — Tauri v2.13 + Svelte 5 + Tailwind v4):**
- `src-tauri`: Single-Instance plugin (registered first), System Tray standby (`keep_warm_in_tray`), `.pdf` Explorer association, Ed25519 GitHub Releases updater config (`.github/workflows/release.yml`), Zero-JSON binary RGBA IPC (`12-byte LE (w, h, stride) + raw RGBA`), and Phase 2 async office commands (`commands_office.rs`, including streaming `compare_documents_cmd` & single-page `render_compare_diff_rgba`).
- `src`: Swiss Mineral Archival UI (`Be Vietnam Pro` + `IBM Plex Mono`, `light` / `sepia` / `dark` + Night Paper Tint, `vi.json`/`en.json` i18n, 4 Calm Office Lenses, `HomeHub`, GPU Crisp Swap `PdfViewport` + `SplitReferencePane` + `Sao chép bảng vào Excel`, conditional `Lớp bản vẽ` SideRail, IME-safe Search & `CommandPalette`, Windows GDI `PrintDialog`, plus Phase 2 `OrganizeGrid`, `RedactionPanel`, `SignSealDrawer`, `CompressModal`, `CompareView`, `DocumentToolsModal`, `ViewportToolOverlay`, per-tab `pendingRedactions` + password forwarding & `reloadTabsForPath`).
- **Empirical QPDF Gate (`Phase 0`):** `lopdf 0.48.0` + offset pre-pass achieved **`109/109` (`0.0%` failure)** on `MustRender` corpus samples -> pure-Rust structural path cleared gate without requiring QPDF C++ bindings.
- **Boundary B1 (Environment Hygiene):** Zero hardcoded user paths; `scripts/fetch_pdfium.py` resolves OS/arch dynamically and `loader.rs` searches `ZUNPDF_PDFIUM_PATH`, exe directory, and ancestor `vendor/pdfium/`.
- **Atomic File Writes & SSIM Guardrail (`Phase 2`):** Office mutators serialize via sibling `.<name>.<pid>.<nanos>.zunpdf.tmp` guarded by RAII `TempFileGuard`, drop open `PdfDocument` handles before `rename` (preventing Windows sharing violations when `input == output`), and enforce worst-patch windowed SSIM (`180 DPI` ref, `64 MB` tile cap) before committing compressed outputs.

### Falsified Dead-Ends (Do Not Repeat)
- Never use `addons-v1/dict_vi.txt` (`latin_PP-OCRv5`, 836 lines) for Vietnamese: 100% lacks `U+1E00..U+1EFF` extended vowels and lacks `' '` token at class `837`.
- Never treat `asternet.onnx` output as `[0,1]` probs or `[B, T, C]`: it outputs `log_probs` shaped `[T, B, 227]` (`<= 0`, convert via `.exp()`) and requires `rgb_minus1_1` (`[-1, 1]`).
