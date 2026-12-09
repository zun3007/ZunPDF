# ZunPDF 122-Sample Differential Oracle Report

- **Total Samples:** `122` (`105.13 MB`)
- **MustRender Tier:** `109/109`
- **BestEffortRecover Tier:** `12/12`
- **MustRejectGracefully Tier:** `1/1`
- **Crashes / Uncaught Timeouts:** `0`

## 1. PDFium Performance & Memory Distribution

| Metric | p50 (Median) | p95 | Max |
|---|---:|---:|---:|
| Open Latency (ms) | 1.0 ms | 3.1 ms | 21.7 ms |
| Render p.1 @150 DPI (ms) | 6.9 ms | 187.0 ms | 1902.4 ms |
| Worker Peak RSS (MB) | 12.1 MB | 14.6 MB | 16.8 MB |

### Top 10 Slowest / Heaviest Samples

| Sample | Size | Pages | Open | Render @150 DPI | Proxy @72 DPI | Peak RSS |
|---|---:|---:|---:|---:|---:|---:|
| `cad-a1-architectural-plans.pdf` | 5.97 MB | 1 | 1.2 ms | 1902.4 ms | - | 12.5 MB |
| `paths-hairlines-and-curves.pdf` | 0.34 MB | 1 | 1.3 ms | 430.2 ms | - | 12.1 MB |
| `enormous-page-dimensions.pdf` | 0.30 MB | 1 | 0.9 ms | 348.8 ms | - | 11.5 MB |
| `codec-jpeg2000-jpx.pdf` | 0.50 MB | 1 | 0.9 ms | 251.0 ms | - | 12.2 MB |
| `transparency-soft-masks.pdf` | 0.13 MB | 1 | 1.0 ms | 228.1 ms | - | 12.3 MB |
| `vector-apple-artwork.pdf` | 1.01 MB | 1 | 3.1 ms | 206.0 ms | - | 13.3 MB |
| `vector-paths-map.pdf` | 0.38 MB | 1 | 1.0 ms | 187.0 ms | - | 11.9 MB |
| `transparency-blend-modes.pdf` | 0.26 MB | 1 | 1.1 ms | 181.7 ms | - | 12.8 MB |
| `pharmedic-cad-a3-27p-strips.pdf` | 36.53 MB | 27 | 0.4 ms | 121.3 ms | 89.1 ms | 13.4 MB |
| `scan-skewed.pdf` | 0.07 MB | 1 | 1.4 ms | 101.5 ms | - | 11.4 MB |

## 2. `lopdf 0.48.0` Structural Pass Rate & Empirical QPDF Gate

- **MustRender Structural Pass:** `109/109` (0.0% failure rate)
- **Gate Ruling:** **PURE-RUST lopdf 0.48.0 CLEARED GATE (<= 5% failure rate on MustRender samples; keep QPDF optional)**

## 3. Special Corpus Assertions

| Check | Observed Evidence | Status |
|---|---|---|
| Encrypted detection (`trailer /Encrypt`) | `8` files detected | PASS |
| Vietnamese Unicode extraction | `Lời mở đầu  LATEX [1] là một hệ thống soạn thảo rất phù hợp với việc tạo ra các ` | PASS |
| User A3 CAD strips (`PHARMEDIC-261205`) | `strip_sliced=true`, `union_cov=96.39%`, `72dpi=89.1 ms`, `150dpi=121.3 ms` | PASS |
| Recursive `/Kids` attachments | `20 attachments` | PASS |
| OCG CAD/map layers | `6 layers` | PASS |
