# ZunPDF 122-Sample Differential Oracle Report

- **Total Samples:** `122` (`105.13 MB`)
- **MustRender Tier:** `109/109`
- **BestEffortRecover Tier:** `12/12`
- **MustRejectGracefully Tier:** `1/1`
- **Crashes / Uncaught Timeouts:** `0`

## 1. PDFium Performance & Memory Distribution

| Metric | p50 (Median) | p95 | Max |
|---|---:|---:|---:|
| Open Latency (ms) | 1.1 ms | 3.9 ms | 22.3 ms |
| Render p.1 @150 DPI (ms) | 7.9 ms | 178.4 ms | 1912.7 ms |
| Worker Peak RSS (MB) | 12.1 MB | 14.6 MB | 16.9 MB |

### Top 10 Slowest / Heaviest Samples

| Sample | Size | Pages | Open | Render @150 DPI | Proxy @72 DPI | Peak RSS |
|---|---:|---:|---:|---:|---:|---:|
| `cad-a1-architectural-plans.pdf` | 5.97 MB | 1 | 1.5 ms | 1912.7 ms | - | 12.5 MB |
| `paths-hairlines-and-curves.pdf` | 0.34 MB | 1 | 1.0 ms | 460.0 ms | - | 12.1 MB |
| `enormous-page-dimensions.pdf` | 0.30 MB | 1 | 0.8 ms | 382.0 ms | - | 11.5 MB |
| `codec-jpeg2000-jpx.pdf` | 0.50 MB | 1 | 1.2 ms | 282.4 ms | - | 12.2 MB |
| `vector-paths-map.pdf` | 0.38 MB | 1 | 1.1 ms | 196.8 ms | - | 11.9 MB |
| `transparency-blend-modes.pdf` | 0.26 MB | 1 | 1.2 ms | 179.0 ms | - | 12.4 MB |
| `vector-apple-artwork.pdf` | 1.01 MB | 1 | 3.4 ms | 178.4 ms | - | 12.9 MB |
| `transparency-soft-masks.pdf` | 0.13 MB | 1 | 0.9 ms | 156.3 ms | - | 12.3 MB |
| `pharmedic-cad-a3-27p-strips.pdf` | 36.53 MB | 27 | 0.7 ms | 120.6 ms | 89.7 ms | 13.2 MB |
| `scan-rotated-skew.pdf` | 0.07 MB | 1 | 1.5 ms | 107.9 ms | - | 11.8 MB |

## 2. `lopdf 0.48.0` Structural Pass Rate & Empirical QPDF Gate

- **MustRender Structural Pass:** `109/109` (0.0% failure rate)
- **Gate Ruling:** **PURE-RUST lopdf 0.48.0 CLEARED GATE (<= 5% failure rate on MustRender samples; keep QPDF optional)**

## 3. Special Corpus Assertions

| Check | Observed Evidence | Status |
|---|---|---|
| Encrypted detection (`trailer /Encrypt`) | `8` files detected | PASS |
| Vietnamese Unicode extraction | `Lời mở đầu  LATEX [1] là một hệ thống soạn thảo rất phù hợp với việc tạo ra các ` | PASS |
| User A3 CAD strips (`PHARMEDIC-261205`) | `strip_sliced=true`, `union_cov=96.39%`, `72dpi=89.7 ms`, `150dpi=120.6 ms` | PASS |
| Recursive `/Kids` attachments | `20 attachments` | PASS |
| OCG CAD/map layers | `6 layers` | PASS |
