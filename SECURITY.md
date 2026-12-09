# Security Policy

## Supported Versions
Only the latest `0.3.x` release line receives security updates.

## Reporting a Vulnerability
Please do **not** open a public GitHub issue for security vulnerabilities (especially parser memory corruption, path traversal, redaction leaks, signature bypass, or SSRF in connectors).

Report privately via GitHub Security Advisories (`Security -> Advisories -> New draft security advisory`) on `zun3007/ZunPDF`, including:
- Reproduction steps or a minimal proof-of-concept PDF/OpenAPI spec
- Expected vs. observed behavior
- Affected ZunPDF version and OS

We acknowledge reports within 72 hours and ship coordinated fixes + signed updater releases once verified.

## Privacy & Security Guarantees
- **100% Offline Core**: Opening, rendering, editing, organizing, compressing, redacting, OCR, Office export, and digital signing never make outbound network calls unless you explicitly click *Check for Updates*, install an Add-on from a URL you provide, or enable and send text via the opt-in Document Assistant.
- **Physical Redaction**: Confirmed redactions strip underlying content operators/text objects and verify zero leftover bytes via PDFium + raw stream inspection.
- **SSRF & Secret Hygiene**: Custom OpenAPI connectors only permit `https://` or loopback `http://`, never store secrets in the repository, and apply local PII masking before user review.
