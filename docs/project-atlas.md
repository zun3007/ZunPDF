# Living Project Atlas & Shared Mental Model — `ZunPDF`

## 1. Shared Mental Model 4-Chunk Sync (<= 10-Second Read)
1. **Business Intent:** **Primary Goal:** Deliver verified bounded-horizon increments (Verified scenarios: 0, Open: 2, Spec-to-Code MCI: PASS)
2. **Causal Data Flow (`UI -> API -> Data`):** fetch_pdfium.py -> fetch_samples.py -> fetch_samples_state | fetch_samples.py -> fetch_pdfium.py -> fetch_pdfium_state
3. **Untouched Blast-Radius Shield:** 100% untouched sibling modules: .env.example, apps/desktop/src/i18n/index.svelte.ts, apps/desktop/src/lib/canvas_action.ts, apps/desktop/src/lib/ipc.ts, apps/desktop/src/lib/ipc_office.ts, apps/desktop/src/lib/ipc_phase3.ts
4. **Boundary Risks & 10s Spot-Check:** Orphaned Read entities: 0 (none) | Complexity hotspots (cc>=15): 0 | 10s Spot-Check: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`
- **Snapshot Delta:** No prior baseline snapshot.

## 2. Review Spotlight (Top-3 Verification Questions)
1. **[UNTESTED_HIGH_IMPACT_SYMBOL] `scripts/fetch_samples.py:write_catalog_markdown (L666)`** — What verifies 'write_catalog_markdown' (CC=45, 1 caller(s), risk=90) when given malformed or boundary inputs?
2. **[UNTESTED_HIGH_IMPACT_SYMBOL] `scripts/fetch_samples.py:profile_pdf_direct (L499)`** — What verifies 'profile_pdf_direct' (CC=15, 2 caller(s), risk=45) when given malformed or boundary inputs?
3. **[UNTESTED_HIGH_IMPACT_SYMBOL] `scripts/fetch_samples.py:_summarize_pages (L441)`** — What verifies '_summarize_pages' (CC=18, 1 caller(s), risk=36) when given malformed or boundary inputs?

## 3. End-to-End Business & User Flows (`User Journey -> UI -> API -> Data`)
```mermaid
flowchart LR
    U1["UI: fetch_pdfium.py"] --> A1["Engine/API: fetch_samples.py"] --> D1["Data: fetch_samples_state (CLOSED_SSOT)"]
    U2["UI: fetch_samples.py"] --> A2["Engine/API: fetch_pdfium.py"] --> D2["Data: fetch_pdfium_state (CLOSED_SSOT)"]
```

| Flow ID | UI Surface / Entry | API / Domain Service | Data Entity / Table | Lifecycle Status |
|---|---|---|---|---|
| `FLOW-01` | `scripts/fetch_pdfium.py` | `scripts/fetch_samples.py` | `fetch_samples_state` | **CLOSED_SSOT** |
| `FLOW-02` | `scripts/fetch_samples.py` | `scripts/fetch_pdfium.py` | `fetch_pdfium_state` | **CLOSED_SSOT** |

## 4. 5-Layer Architecture Delta & Blast-Radius Map
```mermaid
flowchart LR
    S1["MODIFIED: commands_phase3.rs (Domain Engine)"]
    S2["MODIFIED: client.rs (Domain Engine)"]
    S3["MODIFIED: lib.rs (Domain Engine)"]
    S4["MODIFIED: lib.rs (Domain Engine)"]
    S5["MODIFIED: net_fs.rs (Domain Engine)"]
    S1 --> S2
    S2 --> S3
    S3 --> S4
    S4 --> S5
    U0["UNTOUCHED: .env.example, index.svelte.ts (100% Intact)"]
```

- **[MODIFIED] [apps/desktop/src-tauri/src/commands_phase3.rs](../apps/desktop/src-tauri/src/commands_phase3.rs)** (*Domain Engine*, max CC=0): `validate_ipc_file_path` (L22, CC:0, callers:0), `verify_signatures_cmd` (L46, CC:0, callers:0), `list_signing_certs_cmd` (L52, CC:0, callers:0), `sign_pdf_digital_cmd` (L59, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-ai/src/client.rs](../crates/zunpdf-ai/src/client.rs)** (*Domain Engine*, max CC=0): `default_base_url` (L18, CC:0, callers:0), `map_adapter_kind` (L31, CC:0, callers:0), `list_provider_models` (L45, CC:0, callers:0), `execute_ai_chat` (L120, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-ai/src/lib.rs](../crates/zunpdf-ai/src/lib.rs)** (*Domain Engine*, max CC=0): `list_provider_models_blocking` (L15, CC:0, callers:0), `execute_ai_chat_blocking` (L24, CC:0, callers:0), `masks_vietnamese_cccd_phone_email_mst_stk_and_custom_terms` (L40, CC:0, callers:0), `validates_urls_parses_openapi_spec_and_sse_deltas` (L57, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-ai/src/openapi.rs](../crates/zunpdf-ai/src/openapi.rs)** (*Api Wiring*, max CC=0): `OpenApiEndpointSpec` (L14, CC:0, callers:0), `validate_endpoint_url` (L21, CC:0, callers:0), `build_safe_http_client` (L28, CC:0, callers:0), `parse_openapi_spec` (L51, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-core/src/lib.rs](../crates/zunpdf-core/src/lib.rs)** (*Domain Engine*, max CC=0): module-level
- **[MODIFIED] [crates/zunpdf-core/src/net_fs.rs](../crates/zunpdf-core/src/net_fs.rs)** (*Domain Engine*, max CC=0): `is_blocked_ip` (L11, CC:0, callers:0), `is_blocked_ipv4` (L27, CC:0, callers:0), `is_ipv6_ula` (L42, CC:0, callers:0), `is_ipv6_unicast_link_local` (L46, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-ocr/src/addon.rs](../crates/zunpdf-ocr/src/addon.rs)** (*Domain Engine*, max CC=0): `AddonDownloadManifest` (L23, CC:0, callers:0), `AddonRemoteFile` (L28, CC:0, callers:0), `resolve_addons_root` (L36, CC:0, callers:0), `resolve_ort_library_path` (L57, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-ocr/src/lib.rs](../crates/zunpdf-ocr/src/lib.rs)** (*Domain Engine*, max CC=0): `detect_scanned_pages` (L31, CC:0, callers:0), `run_ocr_page` (L52, CC:0, callers:0), `run_ocr_document` (L150, CC:0, callers:0), `scan_heuristic_detects_strip_sliced_cad_and_skips_digital_text` (L209, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-ocr/src/preprocess.rs](../crates/zunpdf-ocr/src/preprocess.rs)** (*Domain Engine*, max CC=0): `TileWindow` (L9, CC:0, callers:0), `page_needs_ocr` (L18, CC:0, callers:0), `projection_variances` (L40, CC:0, callers:0), `slice_variance` (L90, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-ocr/src/runtime.rs](../crates/zunpdf-ocr/src/runtime.rs)** (*Domain Engine*, max CC=0): `ensure_ort_initialized` (L21, CC:0, callers:0), `ctc_greedy_decode` (L45, CC:0, callers:0), `load_ctc_dict` (L85, CC:0, callers:0), `image_to_nchw_tensor` (L93, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-render-pdfium/src/render.rs](../crates/zunpdf-render-pdfium/src/render.rs)** (*Domain Engine*, max CC=0): `PdfRectPdfium` (L12, CC:0, callers:0), `rect_from_pdfium` (L14, CC:0, callers:0), `rotation_from_pdfium` (L23, CC:0, callers:0), `clamp_render_dimensions` (L32, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-sign/src/pkcs11.rs](../crates/zunpdf-sign/src/pkcs11.rs)** (*Domain Engine*, max CC=0): `validate_pkcs11_module_path` (L49, CC:0, callers:0), `trusted_driver_roots` (L86, CC:0, callers:0), `probe_pkcs11_modules` (L115, CC:0, callers:0), `open_pkcs11_ctx` (L153, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-sign/src/pkcs12.rs](../crates/zunpdf-sign/src/pkcs12.rs)** (*Domain Engine*, max CC=0): `AtomicTmp` (L19, CC:0, callers:0), `Drop` (L24, CC:0, callers:0), `drop` (L25, CC:0, callers:0), `write_bytes_atomic` (L32, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-sign/src/windows_cng.rs](../crates/zunpdf-sign/src/windows_cng.rs)** (*Domain Engine*, max CC=0): `CertStoreGuard` (L26, CC:0, callers:0), `Drop` (L28, CC:0, callers:0), `drop` (L29, CC:0, callers:0), `CertCtxHolder` (L37, CC:0, callers:0)
- **[MODIFIED] [crates/zunpdf-struct/src/export_office.rs](../crates/zunpdf-struct/src/export_office.rs)** (*Domain Engine*, max CC=0): `AtomicTempGuard` (L15, CC:0, callers:0), `Drop` (L20, CC:0, callers:0), `drop` (L21, CC:0, callers:0), `temp_sibling_path` (L28, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/store.svelte.ts](../apps/desktop/src/lib/store.svelte.ts)** (*Api Wiring*, max CC=96): `StudioStore.readStored` (L61, CC:0, callers:1), `StudioStore.readStored` (L70, CC:0, callers:1), `StudioStore.addSavedStamp` (L107, CC:0, callers:1), `StudioStore.removeSavedStamp` (L119, CC:0, callers:1)
- **[UNTOUCHED] [scripts/fetch_samples.py](../scripts/fetch_samples.py)** (*Domain Engine*, max CC=45): `write_catalog_markdown` (L666, CC:45, callers:1), `profile_pdf_direct` (L499, CC:15, callers:2), `profile_pdf_safe` (L598, CC:10, callers:1), `SampleSpec` (L33, CC:0, callers:2)
- **[UNTOUCHED] [apps/desktop/src/lib/preview_mock.ts](../apps/desktop/src/lib/preview_mock.ts)** (*Surface Ui*, max CC=7): `previewSearch` (L320, CC:7, callers:1), `previewRenderPageBitmap` (L287, CC:6, callers:1), `renderCadCanvas` (L201, CC:5, callers:1), `previewToggleLayer` (L336, CC:2, callers:1)
- **[UNTOUCHED] [apps/desktop/src/lib/ipc.ts](../apps/desktop/src/lib/ipc.ts)** (*Domain Engine*, max CC=8): `decodeRgbaIpcPacket` (L32, CC:8, callers:2), `pickPdfFilesDialog` (L174, CC:3, callers:1), `openDocument` (L62, CC:2, callers:2), `closeDocument` (L71, CC:2, callers:2)
- **[UNTOUCHED] [scripts/fetch_pdfium.py](../scripts/fetch_pdfium.py)** (*Domain Engine*, max CC=8): `fetch_pdfium` (L84, CC:8, callers:1), `_resolve_asset_digest` (L49, CC:8, callers:1), `_detect_platform_slug` (L20, CC:4, callers:1), `_resolve_latest_tag` (L35, CC:2, callers:1)
- **[UNTOUCHED] [apps/desktop/src/lib/ipc_office.ts](../apps/desktop/src/lib/ipc_office.ts)** (*Domain Engine*, max CC=16): `readFileAsDataUrl` (L329, CC:0, callers:1), `loadHtmlImage` (L338, CC:0, callers:1), `cleanImageWhiteBackgroundDataUrl` (L275, CC:16, callers:0), `renderCompareDiffBitmap` (L236, CC:3, callers:0)
- **[UNTOUCHED] [apps/desktop/src/i18n/index.svelte.ts](../apps/desktop/src/i18n/index.svelte.ts)** (*Domain Engine*, max CC=11): `I18nState.setLocale` (L29, CC:0, callers:1), `I18nState.format` (L43, CC:0, callers:1), `I18nState` (L9, CC:11, callers:0), `Locale` (L4, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/canvas_action.ts](../apps/desktop/src/lib/canvas_action.ts)** (*Domain Engine*, max CC=11): `paint` (L29, CC:11, callers:0), `sameParams` (L12, CC:5, callers:0), `PageCanvasParams` (L3, CC:0, callers:0), `pageCanvasAction` (L23, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/ipc_phase3.ts](../apps/desktop/src/lib/ipc_phase3.ts)** (*Domain Engine*, max CC=4): `checkForAppUpdate` (L239, CC:4, callers:0), `signPdfDigital` (L96, CC:3, callers:0), `verifyPdfSignatures` (L48, CC:2, callers:0), `detectScannedPages` (L112, CC:2, callers:0)
- **[UNTOUCHED] [.env.example](../.env.example)** (*Foundation*, max CC=0): `ENV_CONTRACT` (L1, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/lib/types.ts](../apps/desktop/src/lib/types.ts)** (*Foundation*, max CC=0): `ThemeMode` (L1, CC:0, callers:0), `OfficeLens` (L2, CC:0, callers:0), `SideRailTab` (L3, CC:0, callers:0), `PrintScaleMode` (L4, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src/main.ts](../apps/desktop/src/main.ts)** (*Domain Engine*, max CC=0): module-level
- **[UNTOUCHED] [apps/desktop/src-tauri/build.rs](../apps/desktop/src-tauri/build.rs)** (*Domain Engine*, max CC=0): `main` (L1, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/commands.rs](../apps/desktop/src-tauri/src/commands.rs)** (*Domain Engine*, max CC=0): `OpenDocumentPayload` (L22, CC:0, callers:0), `RecoveryTabSnapshot` (L37, CC:0, callers:0), `RecoveryDraft` (L46, CC:0, callers:0), `lock_err` (L52, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/commands_office.rs](../apps/desktop/src-tauri/src/commands_office.rs)** (*Domain Engine*, max CC=0): `compress_document` (L19, CC:0, callers:0), `redact_document` (L38, CC:0, callers:0), `organize_document` (L57, CC:0, callers:0), `images_to_pdf_cmd` (L71, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/lib.rs](../apps/desktop/src-tauri/src/lib.rs)** (*Domain Engine*, max CC=0): `extract_pdf_args` (L17, CC:0, callers:0), `run` (L39, CC:0, callers:0), `extract_pdf_args_filters_flags_and_missing_files` (L151, CC:0, callers:0), `recovery_draft_round_trips_json` (L173, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/main.rs](../apps/desktop/src-tauri/src/main.rs)** (*Domain Engine*, max CC=0): `main` (L3, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/state.rs](../apps/desktop/src-tauri/src/state.rs)** (*Domain Engine*, max CC=0): `OpenDocMeta` (L11, CC:0, callers:0), `AppState` (L18, CC:0, callers:0), `AppState` (L26, CC:0, callers:0), `new` (L27, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/src-tauri/src/tray.rs](../apps/desktop/src-tauri/src/tray.rs)** (*Domain Engine*, max CC=0): `show_and_focus_main` (L12, CC:0, callers:0), `setup_tray` (L20, CC:0, callers:0)
- **[UNTOUCHED] [apps/desktop/svelte.config.js](../apps/desktop/svelte.config.js)** (*Foundation*, max CC=0): module-level
- **[UNTOUCHED] [apps/desktop/vite.config.ts](../apps/desktop/vite.config.ts)** (*Foundation*, max CC=0): module-level
- **[UNTOUCHED] [crates/zunpdf-ai/src/pii.rs](../crates/zunpdf-ai/src/pii.rs)** (*Domain Engine*, max CC=0): `ReplacementRule` (L8, CC:0, callers:0), `is_ascii_boundary` (L13, CC:0, callers:0), `find_email_spans` (L17, CC:0, callers:0), `find_vn_phone_spans` (L50, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-cli/src/commands.rs](../crates/zunpdf-cli/src/commands.rs)** (*Domain Engine*, max CC=0): `InfoReport` (L15, CC:0, callers:0), `spawn_actor` (L30, CC:0, callers:0), `print_json` (L34, CC:0, callers:0), `BenchOut` (L42, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-cli/src/commands_office.rs](../crates/zunpdf-cli/src/commands_office.rs)** (*Domain Engine*, max CC=0): `spawn_actor` (L14, CC:0, callers:0), `print_json` (L18, CC:0, callers:0), `run_compress` (L26, CC:0, callers:0), `parse_redact_rect_spec` (L56, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-cli/src/commands_phase3.rs](../crates/zunpdf-cli/src/commands_phase3.rs)** (*Domain Engine*, max CC=0): `spawn_actor` (L16, CC:0, callers:0), `print_json` (L20, CC:0, callers:0), `run_verify_sig` (L28, CC:0, callers:0), `run_sign` (L55, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-cli/src/main.rs](../crates/zunpdf-cli/src/main.rs)** (*Domain Engine*, max CC=0): `Cli` (L23, CC:0, callers:0), `ScaleArg` (L29, CC:0, callers:0), `From` (L36, CC:0, callers:0), `from` (L37, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-core/src/coords.rs](../crates/zunpdf-core/src/coords.rs)** (*Domain Engine*, max CC=0): `PdfRect` (L7, CC:0, callers:0), `PdfRect` (L14, CC:0, callers:0), `new` (L17, CC:0, callers:0), `width` (L28, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-core/src/error.rs](../crates/zunpdf-core/src/error.rs)** (*Domain Engine*, max CC=0): `ZunError` (L7, CC:0, callers:0), `ZunResult` (L46, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-core/src/layout.rs](../crates/zunpdf-core/src/layout.rs)** (*Domain Engine*, max CC=0): `PrefixSumLayout` (L9, CC:0, callers:0), `PrefixSumLayout` (L14, CC:0, callers:0), `new` (L17, CC:0, callers:0), `total_height` (L36, CC:0, callers:0)
- **[UNTOUCHED] [crates/zunpdf-core/src/models.rs](../crates/zunpdf-core/src/models.rs)** (*Foundation*, max CC=0): `DocumentId` (L10, CC:0, callers:0), `TileKey` (L14, CC:0, callers:0), `RenderPriority` (L27, CC:0, callers:0), `RgbaFrame` (L35, CC:0, callers:0)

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
- Never use `max_img_coverage` alone for scan detection — strip-sliced PDF24 CAD exports (`PHARMEDIC-261205.pdf`) yield `3.79%` per strip vs `96.39%` 2D union (`union_img_coverage`).
- Never use `createImageBitmap(new Blob([rawRgba]))` for IPC frames — send 12-byte `(w, h, stride)` header + `FPDF_REVERSE_BYTE_ORDER` RGBA into `ImageData` / WebGL2 `texImage2D`.
