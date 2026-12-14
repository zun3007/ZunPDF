# Living Project Atlas & Shared Mental Model — `ZunPDF`

## 1. Shared Mental Model 4-Chunk Sync (<= 10-Second Read)
1. **Business Intent:** **Primary Goal:** Deliver verified bounded-horizon increments (Verified scenarios: 0, Open: 2, Spec-to-Code MCI: FAIL (1 MCI))
2. **Causal Data Flow (`UI -> API -> Data`):** PdfEditLayer.svelte -> PdfEditLayer.svelte -> PdfEditLayer_state | PdfTextLayer.svelte -> PdfTextLayer.svelte -> PdfTextLayer_state | UnsavedChangesModal.svelte -> UnsavedChangesModal.svelte -> UnsavedChangesModal_state
3. **Untouched Blast-Radius Shield:** 100% untouched sibling modules: .env.example, apps/desktop/src/i18n/index.svelte.ts, apps/desktop/src/lib/a11y.ts, apps/desktop/src/lib/canvas_action.ts, apps/desktop/src/lib/doc_mutations.ts, apps/desktop/src/lib/ipc.ts
4. **Boundary Risks & 10s Spot-Check:** Orphaned Read entities: 0 (none) | Complexity hotspots (cc>=15): 1 | 10s Spot-Check: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`
- **Snapshot Delta:** No prior baseline snapshot.

## 2. Review Spotlight (Top-3 Verification Questions)
1. **[UNTESTED_HIGH_IMPACT_SYMBOL] `scripts/fetch_samples.py:write_catalog_markdown (L666)`** — What verifies 'write_catalog_markdown' (CC=45, 1 caller(s), risk=90) when given malformed or boundary inputs?
2. **[UNTESTED_HIGH_IMPACT_SYMBOL] `apps/desktop/src/lib/text_selection.ts:extractSelectedText (L214)`** — What verifies 'extractSelectedText' (CC=19, 2 caller(s), risk=57) when given malformed or boundary inputs?
3. **[UNTESTED_HIGH_IMPACT_SYMBOL] `scripts/fetch_samples.py:profile_pdf_direct (L499)`** — What verifies 'profile_pdf_direct' (CC=15, 2 caller(s), risk=45) when given malformed or boundary inputs?

## 3. End-to-End Business & User Flows (`User Journey -> UI -> API -> Data`)
```mermaid
flowchart LR
    U1["UI: PdfEditLayer.svelte"] --> A1["Engine/API: PdfEditLayer.svelte"] --> D1["Data: PdfEditLayer_state (CLOSED_SSOT)"]
    U2["UI: PdfTextLayer.svelte"] --> A2["Engine/API: PdfTextLayer.svelte"] --> D2["Data: PdfTextLayer_state (CLOSED_SSOT)"]
```

| Flow ID | UI Surface / Entry | API / Domain Service | Data Entity / Table | Lifecycle Status |
|---|---|---|---|---|
| `FLOW-01` | `apps/desktop/src/components/PdfEditLayer.svelte` | `apps/desktop/src/components/PdfEditLayer.svelte` | `PdfEditLayer_state` | **CLOSED_SSOT** |
| `FLOW-02` | `apps/desktop/src/components/PdfTextLayer.svelte` | `apps/desktop/src/components/PdfTextLayer.svelte` | `PdfTextLayer_state` | **CLOSED_SSOT** |
| `FLOW-03` | `apps/desktop/src/components/UnsavedChangesModal.svelte` | `apps/desktop/src/components/UnsavedChangesModal.svelte` | `UnsavedChangesModal_state` | **CLOSED_SSOT** |

## 4. 5-Layer Architecture Delta & Blast-Radius Map
```mermaid
flowchart LR
    S1["MODIFIED: search.rs (Domain Engine)"]
    S2["MODIFIED: store.svelte.ts (Api Wiring)"]
    S3["MODIFIED: PdfEditLayer.svelte (Surface Ui)"]
    S4["MODIFIED: PdfTextLayer.svelte (Surface Ui)"]
    S5["MODIFIED: UnsavedChangesModal.svelte (Surface Ui)"]
    S1 --> S2
    S2 --> S3
    S3 --> S4
    S4 --> S5
    U0["UNTOUCHED: .env.example, index.svelte.ts (100% Intact)"]
```

- **[MODIFIED] [apps/desktop/src/lib/store.svelte.ts](../apps/desktop/src/lib/store.svelte.ts)** (*Api Wiring*, max CC=95): `StudioStore.registerInlineEditFlusher` (L119, CC:0, callers:1), `StudioStore.guardWindowClose` (L137, CC:0, callers:1), `StudioStore.addSavedStamp` (L156, CC:0, callers:1), `StudioStore.removeSavedStamp` (L162, CC:0, callers:1)
- **[MODIFIED] [crates/zunpdf-render-pdfium/src/search.rs](../crates/zunpdf-render-pdfium/src/search.rs)** (*Domain Engine*, max CC=0): `SearchPageStats` (L17, CC:0, callers:0), `SearchPageStats` (L23, CC:0, callers:0), `unicode_map_error_ratio` (L26, CC:0, callers:0), `RawIndexedChar` (L36, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/preview_mock.ts](../apps/desktop/src/lib/preview_mock.ts)** (*Surface Ui*, max CC=7): `previewSearch` (L363, CC:7, callers:1), `previewRenderPageBitmap` (L330, CC:6, callers:1), `renderCadCanvas` (L244, CC:5, callers:1), `previewApplyInlineTextEdit` (L478, CC:3, callers:1)
- **[UNTOUCHED] [apps/desktop/src/lib/text_selection.ts](../apps/desktop/src/lib/text_selection.ts)** (*Domain Engine*, max CC=19): `extractSelectedText` (L214, CC:19, callers:2), `computeSelectionRects` (L261, CC:15, callers:1), `findBestSpanIndex` (L76, CC:13, callers:1), `hitTestTextPoint` (L109, CC:11, callers:1)
- **[UNTOUCHED] [scripts/fetch_samples.py](../scripts/fetch_samples.py)** (*Domain Engine*, max CC=45): `write_catalog_markdown` (L666, CC:45, callers:1), `profile_pdf_direct` (L499, CC:15, callers:2), `profile_pdf_safe` (L598, CC:10, callers:1), `SampleSpec` (L33, CC:0, callers:2)
- **[UNTOUCHED] [apps/desktop/src/lib/viewport_math.ts](../apps/desktop/src/lib/viewport_math.ts)** (*Surface Ui*, max CC=24): `computePageDisplaySize` (L73, CC:6, callers:2), `nativeRotationDeg` (L10, CC:3, callers:3), `projectPdfRectToNormalized` (L108, CC:3, callers:1), `normalizedBoxToPdfRect` (L132, CC:3, callers:1)
- **[UNTOUCHED] [apps/desktop/src/lib/ipc_edit.ts](../apps/desktop/src/lib/ipc_edit.ts)** (*Domain Engine*, max CC=2): `useTauriDoc` (L28, CC:1, callers:15), `extractPageLinks` (L49, CC:1, callers:1), `detectScannedPages` (L203, CC:2, callers:0), `searchDocumentV2` (L32, CC:1, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/ipc.ts](../apps/desktop/src/lib/ipc.ts)** (*Domain Engine*, max CC=8): `decodeRgbaIpcPacket` (L52, CC:8, callers:2), `normalizeBinaryBuffer` (L38, CC:3, callers:1), `pickPdfFilesDialog` (L229, CC:3, callers:1), `openDocument` (L83, CC:2, callers:2)
- **[UNTOUCHED] [apps/desktop/src/lib/doc_mutations.ts](../apps/desktop/src/lib/doc_mutations.ts)** (*Domain Engine*, max CC=12): `writeStored` (L26, CC:1, callers:2), `writeStoredJson` (L47, CC:1, callers:2), `basenameFromPath` (L71, CC:1, callers:1), `omitTabRecord` (L160, CC:1, callers:1)
- **[UNTOUCHED] [scripts/fetch_pdfium.py](../scripts/fetch_pdfium.py)** (*Domain Engine*, max CC=8): `fetch_pdfium` (L84, CC:8, callers:1), `_resolve_asset_digest` (L49, CC:8, callers:1), `_detect_platform_slug` (L20, CC:4, callers:1), `_resolve_latest_tag` (L35, CC:2, callers:1)
- **[UNTOUCHED] [apps/desktop/src/lib/a11y.ts](../apps/desktop/src/lib/a11y.ts)** (*Domain Engine*, max CC=19): `handleKeydown` (L54, CC:12, callers:1), `getFocusable` (L15, CC:1, callers:2), `rovingTabs` (L114, CC:19, callers:0), `activate` (L27, CC:7, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/ipc_office.ts](../apps/desktop/src/lib/ipc_office.ts)** (*Domain Engine*, max CC=16): `readFileAsDataUrl` (L338, CC:0, callers:1), `loadHtmlImage` (L347, CC:0, callers:1), `cleanImageWhiteBackgroundDataUrl` (L284, CC:16, callers:0), `pickImageFilesDialog` (L30, CC:3, callers:0)
- **[UNTOUCHED] [apps/desktop/src/i18n/index.svelte.ts](../apps/desktop/src/i18n/index.svelte.ts)** (*Domain Engine*, max CC=11): `I18nState.setLocale` (L29, CC:0, callers:1), `I18nState.format` (L43, CC:0, callers:1), `I18nState` (L9, CC:11, callers:0), `Locale` (L4, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/organize_dnd.ts](../apps/desktop/src/lib/organize_dnd.ts)** (*Domain Engine*, max CC=5): `selectCardRange` (L96, CC:0, callers:1), `nextSelectionAfterClick` (L113, CC:5, callers:0), `findCardUidUnderPointer` (L48, CC:4, callers:0), `loadTabOrganizeCards` (L19, CC:2, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/canvas_action.ts](../apps/desktop/src/lib/canvas_action.ts)** (*Domain Engine*, max CC=19): `paint` (L30, CC:19, callers:0), `sameParams` (L13, CC:5, callers:0), `PageCanvasParams` (L4, CC:0, callers:0), `pageCanvasAction` (L24, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/viewport_nav.ts](../apps/desktop/src/lib/viewport_nav.ts)** (*Surface Ui*, max CC=11): `handleViewportNavKey` (L177, CC:11, callers:0), `getPageSearchRects` (L219, CC:11, callers:0), `buildViewportLayout` (L58, CC:9, callers:0), `loadPageLinksCached` (L149, CC:6, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/ipc_phase3.ts](../apps/desktop/src/lib/ipc_phase3.ts)** (*Domain Engine*, max CC=4): `checkForAppUpdate` (L239, CC:4, callers:0), `signPdfDigital` (L96, CC:3, callers:0), `verifyPdfSignatures` (L48, CC:2, callers:0), `detectScannedPages` (L112, CC:2, callers:0)
- **[UNTOUCHED] [.env.example](../.env.example)** (*Foundation*, max CC=0): `ENV_CONTRACT` (L1, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/types.ts](../apps/desktop/src/lib/types.ts)** (*Foundation*, max CC=0): `ThemeMode` (L1, CC:0, callers:0), `ViewMode` (L2, CC:0, callers:0), `OfficeLens` (L3, CC:0, callers:0), `SideRailTab` (L4, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/main.ts](../apps/desktop/src/main.ts)** (*Domain Engine*, max CC=0): module-level
- **[UNTOUCHED] [apps/desktop/src-tauri/build.rs](../apps/desktop/src-tauri/build.rs)** (*Domain Engine*, max CC=0): `main` (L1, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/commands.rs](../apps/desktop/src-tauri/src/commands.rs)** (*Domain Engine*, max CC=0): `OpenDocumentPayload` (L25, CC:0, callers:0), `RecoveryTabSnapshot` (L40, CC:0, callers:0), `RecoveryDraft` (L49, CC:0, callers:0), `lock_err` (L55, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/commands_edit.rs](../apps/desktop/src-tauri/src/commands_edit.rs)** (*Domain Engine*, max CC=0): `EditMutationPayload` (L28, CC:0, callers:0), `TempFileGuard` (L33, CC:0, callers:0), `Drop` (L34, CC:0, callers:0), `drop` (L35, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/commands_office.rs](../apps/desktop/src-tauri/src/commands_office.rs)** (*Domain Engine*, max CC=0): `compress_document` (L20, CC:0, callers:0), `redact_document` (L36, CC:0, callers:0), `organize_document` (L52, CC:0, callers:0), `images_to_pdf_cmd` (L69, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/commands_phase3.rs](../apps/desktop/src-tauri/src/commands_phase3.rs)** (*Domain Engine*, max CC=0): `validate_ipc_file_path` (L25, CC:0, callers:0), `validate_ipc_image_path` (L29, CC:0, callers:0), `verify_signatures_cmd` (L34, CC:0, callers:0), `list_signing_certs_cmd` (L40, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/lib.rs](../apps/desktop/src-tauri/src/lib.rs)** (*Domain Engine*, max CC=0): `extract_pdf_args` (L19, CC:0, callers:0), `handle_window_event` (L40, CC:0, callers:0), `build_tauri_app` (L53, CC:0, callers:0), `run` (L141, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/main.rs](../apps/desktop/src-tauri/src/main.rs)** (*Domain Engine*, max CC=0): `main` (L3, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/state.rs](../apps/desktop/src-tauri/src/state.rs)** (*Domain Engine*, max CC=0): `OpenDocMeta` (L13, CC:0, callers:0), `AppState` (L22, CC:0, callers:0), `AppState` (L31, CC:0, callers:0), `new` (L32, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/tray.rs](../apps/desktop/src-tauri/src/tray.rs)** (*Domain Engine*, max CC=0): `show_and_focus_main` (L12, CC:0, callers:0), `setup_tray` (L20, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/win_default_app.rs](../apps/desktop/src-tauri/src/win_default_app.rs)** (*Domain Engine*, max CC=0): `build_open_command` (L7, CC:0, callers:0), `build_icon_value` (L13, CC:0, callers:0), `build_app_paths_key` (L19, CC:0, callers:0), `is_legacy_zunpdf_command` (L25, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/svelte.config.js](../apps/desktop/svelte.config.js)** (*Foundation*, max CC=0): module-level
- **[UNTOUCHED] [apps/desktop/vite.config.ts](../apps/desktop/vite.config.ts)** (*Foundation*, max CC=0): module-level
- **[UNTOUCHED] [crates/zunpdf-ai/src/client.rs](../crates/zunpdf-ai/src/client.rs)** (*Domain Engine*, max CC=0): `sanitize_error_urls` (L20, CC:0, callers:0), `default_base_url` (L42, CC:0, callers:0), `map_adapter_kind` (L55, CC:0, callers:0), `list_provider_models` (L69, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-ai/src/lib.rs](../crates/zunpdf-ai/src/lib.rs)** (*Domain Engine*, max CC=0): `list_provider_models_blocking` (L15, CC:0, callers:0), `execute_ai_chat_blocking` (L24, CC:0, callers:0), `masks_vietnamese_cccd_phone_email_mst_stk_and_custom_terms` (L40, CC:0, callers:0), `validates_urls_parses_openapi_spec_and_sse_deltas` (L58, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-ai/src/openapi.rs](../crates/zunpdf-ai/src/openapi.rs)** (*Api Wiring*, max CC=0): `read_bounded_response_bytes` (L16, CC:0, callers:0), `OpenApiEndpointSpec` (L47, CC:0, callers:0), `validate_endpoint_url` (L54, CC:0, callers:0), `build_safe_http_client` (L61, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-ai/src/pii.rs](../crates/zunpdf-ai/src/pii.rs)** (*Domain Engine*, max CC=0): `ReplacementRule` (L9, CC:0, callers:0), `is_ascii_boundary` (L14, CC:0, callers:0), `find_email_spans` (L18, CC:0, callers:0), `starts_vn_phone_at` (L51, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-cli/src/cli.rs](../crates/zunpdf-cli/src/cli.rs)** (*Domain Engine*, max CC=0): `Cli` (L16, CC:0, callers:0), `ScaleArg` (L22, CC:0, callers:0), `From` (L29, CC:0, callers:0), `from` (L30, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-cli/src/commands.rs](../crates/zunpdf-cli/src/commands.rs)** (*Domain Engine*, max CC=0): `InfoReport` (L15, CC:0, callers:0), `spawn_actor` (L30, CC:0, callers:0), `print_json` (L34, CC:0, callers:0), `BenchOut` (L42, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-cli/src/commands_office.rs](../crates/zunpdf-cli/src/commands_office.rs)** (*Domain Engine*, max CC=0): `spawn_actor` (L15, CC:0, callers:0), `print_json` (L19, CC:0, callers:0), `run_compress` (L27, CC:0, callers:0), `parse_redact_rect_spec` (L57, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-cli/src/commands_phase3.rs](../crates/zunpdf-cli/src/commands_phase3.rs)** (*Domain Engine*, max CC=0): `spawn_actor` (L18, CC:0, callers:0), `print_json` (L22, CC:0, callers:0), `run_verify_sig` (L30, CC:0, callers:0), `run_sign` (L57, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-cli/src/main.rs](../crates/zunpdf-cli/src/main.rs)** (*Domain Engine*, max CC=0): `dispatch` (L18, CC:0, callers:0), `dispatch_office` (L110, CC:0, callers:0), `dispatch_office_tools` (L141, CC:0, callers:0), `dispatch_office_security_compare` (L219, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-core/src/coords.rs](../crates/zunpdf-core/src/coords.rs)** (*Domain Engine*, max CC=0): `PdfRect` (L7, CC:0, callers:0), `PdfRect` (L14, CC:0, callers:0), `new` (L17, CC:0, callers:0), `width` (L28, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-core/src/edit_models.rs](../crates/zunpdf-core/src/edit_models.rs)** (*Foundation*, max CC=0): `SearchOptions` (L10, CC:0, callers:0), `Default` (L16, CC:0, callers:0), `default` (L17, CC:0, callers:0), `SearchDocumentResponse` (L28, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-core/src/error.rs](../crates/zunpdf-core/src/error.rs)** (*Domain Engine*, max CC=0): `ZunError` (L7, CC:0, callers:0), `ZunResult` (L46, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-core/src/layout.rs](../crates/zunpdf-core/src/layout.rs)** (*Domain Engine*, max CC=0): `PrefixSumLayout` (L9, CC:0, callers:0), `PrefixSumLayout` (L14, CC:0, callers:0), `new` (L17, CC:0, callers:0), `total_height` (L36, CC:0, callers:0)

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
