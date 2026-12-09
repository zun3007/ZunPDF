# Contributing to ZunPDF

Thank you for helping make **ZunPDF** the fastest, cleanest open-source PDF studio.

## Prerequisites (Windows)
- **Rust** stable toolchain (`rustup` / `cargo`)
- **Node.js 22+** and `npm.cmd`
- **Python 3.11+** (only for helper scripts and audit tooling)
- Download the Apache-2.0 PDFium runtime into `vendor/pdfium/`:
  ```powershell
  python scripts/fetch_pdfium.py
  ```

## Development Workflow
1. Install desktop frontend dependencies:
   ```powershell
   npm.cmd --prefix apps/desktop ci
   ```
2. Run the full verification suite before opening a PR:
   ```powershell
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   npm.cmd --prefix apps/desktop run check
   npm.cmd --prefix apps/desktop run build
   ```
3. Run `npm.cmd --prefix apps/desktop run tauri dev` to launch the desktop studio locally.

## Coding Standards
- Zero hardcoded local paths, secrets, API keys, or model IDs (`Scalable by Default` Boundaries B1–B5).
- Keep cryptographic/redaction changes covered by adversarial roundtrip tests (e.g., byte verification of redaction scrubbing and PAdES tamper checks).
- Never commit private test PDFs (`Sample/`, `samples/*/*.pdf`), signing keys (`*.key`, `*.pfx`, `*.p12`), or `vendor/`.
- Keep desktop UI components crisp, under 450 lines, localized in both `apps/desktop/src/i18n/vi.json` and `en.json`, and free of technical jargon in user-facing copy.

## Licensing
Contributions are dual-licensed under `Apache-2.0 OR MIT`.
