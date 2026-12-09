# ZunPDF Test Sample Corpus Catalog

- **Total Samples:** `122` PDFs across `13` categories
- **Total Size:** `105.13 MB`
- **Machine-Readable Ground Truth:** [manifest.json](manifest.json)

## Feature Coverage Matrix

| Capability / Edge Case | Sample Count |
|---|---:|
| Text layer present | 89 |
| Likely scanned / image-only | 14 |
| AcroForm fields | 29 |
| XFA dynamic XML forms | 6 |
| Annotations & markups | 14 |
| Outlines / TOC bookmarks | 25 |
| Attachments / Portfolios | 7 |
| OCG optional layers | 4 |
| Digital signatures | 9 |
| Encrypted / password-protected | 8 |
| Tagged / PDF-UA structure | 26 |
| Linearized (Fast Web View) | 16 |
| Embedded JavaScript | 9 |
| Non-zero page rotation | 3 |
| Adversarial / malformed fixture | 13 |

## Verified Passwords for Encrypted Samples

| File | Verified Unlock Password | Candidate Passwords | Status |
|---|---|---|---|
| [iso32000-1-pdf17-spec-756p.pdf](01-basic-and-documents/iso32000-1-pdf17-spec-756p.pdf) | `None` |  | ok |
| [enc-aes128.pdf](10-security-encryption-and-signatures/enc-aes128.pdf) | `foo` | `foo`, `bar`, `<empty>` | ok |
| [enc-aes256-r6-encrypted-attachments.pdf](10-security-encryption-and-signatures/enc-aes256-r6-encrypted-attachments.pdf) | `attachment` | `attachment` | ok |
| [enc-aes256-r6-owner-only.pdf](10-security-encryption-and-signatures/enc-aes256-r6-owner-only.pdf) | `None` | `<empty>`, `master` | ok |
| [enc-aes256-r6-user-view.pdf](10-security-encryption-and-signatures/enc-aes256-r6-user-view.pdf) | `view` | `view`, `master` | ok |
| [enc-libreoffice-user-owner.pdf](10-security-encryption-and-signatures/enc-libreoffice-user-owner.pdf) | `openpassword` | `openpassword`, `permissionpassword` | ok |
| [enc-rc4-128.pdf](10-security-encryption-and-signatures/enc-rc4-128.pdf) | `foo` | `foo`, `bar`, `<empty>` | ok |
| [enc-rc4-40.pdf](10-security-encryption-and-signatures/enc-rc4-40.pdf) | `foo` | `foo`, `bar`, `<empty>` | ok |

## `01-basic-and-documents` (11 files, 29.67 MB)

| File | Size | Pages | Ver | Features | Notes |
|---|---:|---:|---|---|---|
| [arxiv-attention-is-all-you-need.pdf](01-basic-and-documents/arxiv-attention-is-all-you-need.pdf) | 2.11 MB | 15 | 1.5 | toc(22) | Dense arXiv ML paper with math and diagrams |
| [bitcoin-whitepaper.pdf](01-basic-and-documents/bitcoin-whitepaper.pdf) | 0.18 MB | 9 | 1.4 | ok | Classic 9-page technical whitepaper |
| [bookmark-tree-dense.pdf](01-basic-and-documents/bookmark-tree-dense.pdf) | 2.26 MB | 25 | 1.7 | form(0), toc(8), OCG(1), tagged | Deeply nested outline/bookmark tree |
| [freeculture-book.pdf](01-basic-and-documents/freeculture-book.pdf) | 2.48 MB | 352 | 1.5 | form(0), toc(58) | Full-length e-book (300+ pages) |
| [google-doc-document.pdf](01-basic-and-documents/google-doc-document.pdf) | 0.076 MB | 1 | 1.4 | ok | Google Docs exported PDF |
| [iso32000-1-pdf17-spec-756p.pdf](01-basic-and-documents/iso32000-1-pdf17-spec-756p.pdf) | 21.45 MB | 756 | 1.6 | toc(823), enc, tagged | Large 756-page PDF 1.7 ISO 32000-1 specification |
| [latex-multicolumn.pdf](01-basic-and-documents/latex-multicolumn.pdf) | 0.075 MB | 3 | 1.5 | ok | LaTeX multi-column academic layout |
| [libreoffice-writer.pdf](01-basic-and-documents/libreoffice-writer.pdf) | 0.012 MB | 1 | 1.5 | ok | Simple LibreOffice Writer export |
| [minimal-document.pdf](01-basic-and-documents/minimal-document.pdf) | 0.016 MB | 1 | 1.5 | ok | Minimal valid single-page PDF |
| [page-labels-custom.pdf](01-basic-and-documents/page-labels-custom.pdf) | 0.038 MB | 5 | 1.5 | toc(4) | Custom Roman/prefix page numbering labels |
| [tracemonkey-paper.pdf](01-basic-and-documents/tracemonkey-paper.pdf) | 0.97 MB | 14 | 1.4 | ok | Multi-column academic paper (PDF.js baseline) |

## `02-forms-acroform-and-xfa` (10 files, 3.52 MB)

| File | Size | Pages | Ver | Features | Notes |
|---|---:|---:|---|---|---|
| [acroform-calculation-order.pdf](02-forms-acroform-and-xfa/acroform-calculation-order.pdf) | 0.001 MB | 1 | 1.7 | form(2) | AcroForm with field calculation order /CO |
| [form-two-pages.pdf](02-forms-acroform-and-xfa/form-two-pages.pdf) | 0.022 MB | 2 | 1.6 | form(6), toc(2) | Multi-page linked AcroForm fields |
| [interfield-calculation.pdf](02-forms-acroform-and-xfa/interfield-calculation.pdf) | 0.007 MB | 3 | 1.7 | form(9), JS | Inter-field JavaScript calculation form |
| [irs-f1040-acroform.pdf](02-forms-acroform-and-xfa/irs-f1040-acroform.pdf) | 0.27 MB | 2 | 1.7 | form(207), XFA, sig, tagged, JS | Official IRS Form 1040 complex tax AcroForm |
| [irs-fw9-acroform.pdf](02-forms-acroform-and-xfa/irs-fw9-acroform.pdf) | 0.13 MB | 6 | 1.7 | form(23), XFA, sig, tagged, JS | Official IRS Form W-9 AcroForm |
| [libreoffice-form.pdf](02-forms-acroform-and-xfa/libreoffice-form.pdf) | 0.033 MB | 1 | 1.5 | form(9) | LibreOffice interactive form widgets |
| [pdfjs-acroform-widgets.pdf](02-forms-acroform-and-xfa/pdfjs-acroform-widgets.pdf) | 0.008 MB | 1 | 1.7 | form(1) | AcroForm text, checkbox, radio, and choice widgets |
| [xfa-filled-imm1344e.pdf](02-forms-acroform-and-xfa/xfa-filled-imm1344e.pdf) | 2.88 MB | 1 | 1.7 | form(1), XFA, annot, toc(18), sig, tagged, JS | Filled Adobe XFA dynamic XML form |
| [xfa-govdocs.pdf](02-forms-acroform-and-xfa/xfa-govdocs.pdf) | 0.16 MB | 1 | 1.6 | form(27), XFA, sig, tagged, JS | Government XFA form sample |
| [xfa-malformed.pdf](02-forms-acroform-and-xfa/xfa-malformed.pdf) | 0.000 MB | 1 | 1.7 | form(0), XFA | Malformed XFA stream edge case |

## `03-annotations-and-comments` (11 files, 2.76 MB)

| File | Size | Pages | Ver | Features | Notes |
|---|---:|---:|---|---|---|
| [annotated-pdf-mixed.pdf](03-annotations-and-comments/annotated-pdf-mixed.pdf) | 0.002 MB | 1 | 1.6 | ok | Mixed PDF annotation types |
| [annotation-caret-ink.pdf](03-annotations-and-comments/annotation-caret-ink.pdf) | 0.089 MB | 1 | 1.5 | form(0), annot, tagged | Caret and freehand ink annotations |
| [annotation-fileattachment.pdf](03-annotations-and-comments/annotation-fileattachment.pdf) | 0.089 MB | 1 | 1.5 | form(0), annot, tagged | Page-level FileAttachment annotation |
| [annotation-freetext.pdf](03-annotations-and-comments/annotation-freetext.pdf) | 0.082 MB | 1 | 1.5 | form(0), annot, tagged | FreeText callout and textbox annotations |
| [annotation-highlight-no-ap.pdf](03-annotations-and-comments/annotation-highlight-no-ap.pdf) | 0.015 MB | 1 | 1.5 | annot | Highlight annotation missing /AP stream |
| [annotation-highlight.pdf](03-annotations-and-comments/annotation-highlight.pdf) | 0.088 MB | 1 | 1.5 | form(0), annot, tagged | Highlight markup annotations with appearance stream |
| [annotation-link-text-popup.pdf](03-annotations-and-comments/annotation-link-text-popup.pdf) | 0.094 MB | 1 | 1.5 | form(0), annot, tagged | Sticky note popup and link annotations |
| [annotation-polyline-polygon.pdf](03-annotations-and-comments/annotation-polyline-polygon.pdf) | 0.085 MB | 1 | 1.5 | form(0), annot, tagged | Geometric polyline and polygon markups |
| [annotation-stamp.pdf](03-annotations-and-comments/annotation-stamp.pdf) | 0.085 MB | 1 | 1.5 | form(0), annot, tagged | Rubber stamp annotations |
| [tracemonkey-editable-annotations.pdf](03-annotations-and-comments/tracemonkey-editable-annotations.pdf) | 1.16 MB | 14 | 1.6 | form(0), tagged | Paper with editable annotation layers |
| [tracemonkey-with-annotations.pdf](03-annotations-and-comments/tracemonkey-with-annotations.pdf) | 0.97 MB | 14 | 1.4 | annot, tagged | Paper with review comments and highlights |

## `04-tables-invoices-and-structured` (6 files, 5.21 MB)

| File | Size | Pages | Ver | Features | Notes |
|---|---:|---:|---|---|---|
| [chinese-tables.pdf](04-tables-invoices-and-structured/chinese-tables.pdf) | 0.36 MB | 1 | 1.7 | ok | Complex CJK bordered and merged-cell tables |
| [dotted-gridlines-table.pdf](04-tables-invoices-and-structured/dotted-gridlines-table.pdf) | 0.089 MB | 1 | 1.5 | ok | Table with dotted/dashed vector gridlines |
| [excel-export-table.pdf](04-tables-invoices-and-structured/excel-export-table.pdf) | 0.004 MB | 1 | 1.7 | ok | Spreadsheet export table layout |
| [facturx-einvoice-multipage-table.pdf](04-tables-invoices-and-structured/facturx-einvoice-multipage-table.pdf) | 0.38 MB | 2 | 1.4 | attach | Multi-page Factur-X invoice with itemized tables |
| [facturx-einvoice-simple.pdf](04-tables-invoices-and-structured/facturx-einvoice-simple.pdf) | 0.14 MB | 2 | 1.4 | attach | Factur-X / ZUGFeRD hybrid e-invoice with XML |
| [irs-i1040gi-tables-book.pdf](04-tables-invoices-and-structured/irs-i1040gi-tables-book.pdf) | 4.23 MB | 126 | 1.7 | toc(338), attach, tagged | 100+ page IRS tax tables and structured instructions |

## `05-scanned-ocr-and-image-codecs` (12 files, 5.97 MB)

| File | Size | Pages | Ver | Features | Notes |
|---|---:|---:|---|---|---|
| [codec-ccitt-fax.pdf](05-scanned-ocr-and-image-codecs/codec-ccitt-fax.pdf) | 0.036 MB | 1 | 1.7 | scan | CCITTFaxDecode monochrome fax scan |
| [codec-jbig2.pdf](05-scanned-ocr-and-image-codecs/codec-jbig2.pdf) | 0.009 MB | 1 | 1.7 | scan | JBIG2 bi-level image compression |
| [codec-jpeg2000-jpx.pdf](05-scanned-ocr-and-image-codecs/codec-jpeg2000-jpx.pdf) | 0.50 MB | 1 | 1.7 | scan | JPEG 2000 (JPXDecode) image codec |
| [images-16bit-and-smask.pdf](05-scanned-ocr-and-image-codecs/images-16bit-and-smask.pdf) | 2.20 MB | 1 | 1.7 | scan | Images with soft-mask (SMask) alpha channels |
| [scan-2400dpi-extreme.pdf](05-scanned-ocr-and-image-codecs/scan-2400dpi-extreme.pdf) | 0.16 MB | 1 | 1.3 | scan | Extreme 2400 DPI high-resolution scan |
| [scan-after-ocr-searchable.pdf](05-scanned-ocr-and-image-codecs/scan-after-ocr-searchable.pdf) | 0.036 MB | 1 | 1.7 | ok | Searchable OCR PDF with invisible text layer |
| [scan-before-ocr-graph.pdf](05-scanned-ocr-and-image-codecs/scan-before-ocr-graph.pdf) | 0.046 MB | 1 | 1.3 | scan | Image-only scan before OCR |
| [scan-bilevel.pdf](05-scanned-ocr-and-image-codecs/scan-bilevel.pdf) | 0.12 MB | 1 | 1.7 | ok | 1-bit bi-level monochrome scanned pages |
| [scan-grayscale.pdf](05-scanned-ocr-and-image-codecs/scan-grayscale.pdf) | 1.66 MB | 1 | 1.7 | ok | Grayscale scanned document pages |
| [scan-multipage-epson.pdf](05-scanned-ocr-and-image-codecs/scan-multipage-epson.pdf) | 1.07 MB | 6 | 1.7 | toc(4) | Multi-page scanner output without text layer |
| [scan-rotated-skew.pdf](05-scanned-ocr-and-image-codecs/scan-rotated-skew.pdf) | 0.073 MB | 1 | 1.7 | scan | Rotated and skewed scan |
| [scan-skewed.pdf](05-scanned-ocr-and-image-codecs/scan-skewed.pdf) | 0.072 MB | 1 | 1.7 | scan | Skewed scanned page needing deskew |

## `06-multilingual-fonts-and-scripts` (13 files, 5.71 MB)

| File | Size | Pages | Ver | Features | Notes |
|---|---:|---:|---|---|---|
| [arabic-cid-truetype.pdf](06-multilingual-fonts-and-scripts/arabic-cid-truetype.pdf) | 0.037 MB | 1 | 1.3 | ok | Arabic CIDTrueType font shaping |
| [arabic-rtl-habibi.pdf](06-multilingual-fonts-and-scripts/arabic-rtl-habibi.pdf) | 0.014 MB | 1 | 1.7 | ok | Arabic right-to-left (RTL) text layout |
| [chinese-lshort-zh-cn.pdf](06-multilingual-fonts-and-scripts/chinese-lshort-zh-cn.pdf) | 1.40 MB | 139 | 1.5 | toc(182) | Simplified Chinese full manual |
| [cjk-nonembedded-fonts.pdf](06-multilingual-fonts-and-scripts/cjk-nonembedded-fonts.pdf) | 0.007 MB | 1 | 1.7 | ok | Non-embedded CJK CID fonts |
| [cjk-vertical-writing.pdf](06-multilingual-fonts-and-scripts/cjk-vertical-writing.pdf) | 0.008 MB | 1 | 1.6 | ok | Vertical CJK text writing mode |
| [fonts-missing-tounicode-cmap.pdf](06-multilingual-fonts-and-scripts/fonts-missing-tounicode-cmap.pdf) | 0.007 MB | 1 | 1.7 | ok | TrueType font without ToUnicode CMap |
| [fonts-non-unicode-cmap.pdf](06-multilingual-fonts-and-scripts/fonts-non-unicode-cmap.pdf) | 0.091 MB | 1 | 1.6 | ok | Font with non-Unicode CMap mapping |
| [fonts-standard14-unembedded.pdf](06-multilingual-fonts-and-scripts/fonts-standard14-unembedded.pdf) | 0.006 MB | 1 | 1.7 | ok | Standard 14 unembedded PDF fonts |
| [fonts-type3-vector.pdf](06-multilingual-fonts-and-scripts/fonts-type3-vector.pdf) | 0.061 MB | 1 | 1.7 | ok | Custom Type3 vector glyph fonts |
| [japanese-vertical-issue449.pdf](06-multilingual-fonts-and-scripts/japanese-vertical-issue449.pdf) | 0.033 MB | 1 | 1.7 | tagged | Japanese vertical text column extraction |
| [russian-lshort-ru.pdf](06-multilingual-fonts-and-scripts/russian-lshort-ru.pdf) | 1.88 MB | 153 | 1.3 | toc(120) | Cyrillic / Russian full manual |
| [vietnamese-lshort-vi.pdf](06-multilingual-fonts-and-scripts/vietnamese-lshort-vi.pdf) | 1.96 MB | 169 | 1.4 | toc(120) | Vietnamese full technical manual with diacritics |
| [vietnamese-phobert-arxiv.pdf](06-multilingual-fonts-and-scripts/vietnamese-phobert-arxiv.pdf) | 0.21 MB | 6 | 1.5 | ok | PhoBERT paper containing Vietnamese NLP examples |

## `07-cad-maps-layers-and-geometry` (8 files, 8.57 MB)

| File | Size | Pages | Ver | Features | Notes |
|---|---:|---:|---|---|---|
| [cad-a1-architectural-plans.pdf](07-cad-maps-layers-and-geometry/cad-a1-architectural-plans.pdf) | 5.97 MB | 1 | 1.5 | scan | Large A1 architectural CAD blueprint |
| [cropped-rotated-scaled.pdf](07-cad-maps-layers-and-geometry/cropped-rotated-scaled.pdf) | 0.26 MB | 4 | 1.7 | form(96), annot | Mixed CropBox, rotation, and UserUnit scaling |
| [enormous-page-dimensions.pdf](07-cad-maps-layers-and-geometry/enormous-page-dimensions.pdf) | 0.30 MB | 1 | 1.3 | scan | Oversized engineering page MediaBox |
| [ocg-map-layers.pdf](07-cad-maps-layers-and-geometry/ocg-map-layers.pdf) | 0.30 MB | 1 | 1.7 | OCG(6) | Interactive map with OCG toggleable layers |
| [ocg-optional-content-complex.pdf](07-cad-maps-layers-and-geometry/ocg-optional-content-complex.pdf) | 0.33 MB | 1 | 1.7 | OCG(6) | Complex OCG layer visibility rules |
| [rotated-pages.pdf](07-cad-maps-layers-and-geometry/rotated-pages.pdf) | 0.012 MB | 1 | 1.4 | toc(1) | Pages with 90/180/270 degree /Rotate attributes |
| [vector-apple-artwork.pdf](07-cad-maps-layers-and-geometry/vector-apple-artwork.pdf) | 1.01 MB | 1 | 1.4 | scan | Clean complex Bezier vector artwork |
| [vector-paths-map.pdf](07-cad-maps-layers-and-geometry/vector-paths-map.pdf) | 0.38 MB | 1 | 1.7 | ok | High-density vector cartography paths |

## `08-graphics-color-and-transparency` (8 files, 3.19 MB)

| File | Size | Pages | Ver | Features | Notes |
|---|---:|---:|---|---|---|
| [cmyk-images.pdf](08-graphics-color-and-transparency/cmyk-images.pdf) | 1.95 MB | 1 | 1.7 | scan | Print-ready CMYK image streams |
| [colorspace-calrgb.pdf](08-graphics-color-and-transparency/colorspace-calrgb.pdf) | 0.31 MB | 17 | 1.7 | ok | ICC / CalRGB calibrated colorspace |
| [colorspace-devicen-spot.pdf](08-graphics-color-and-transparency/colorspace-devicen-spot.pdf) | 0.015 MB | 1 | 1.3 | form(0) | DeviceN / spot-color ink separations |
| [paths-hairlines-and-curves.pdf](08-graphics-color-and-transparency/paths-hairlines-and-curves.pdf) | 0.34 MB | 1 | 1.7 | ok | Dense Bezier curves and thin strokes |
| [patterns-tiling-colored.pdf](08-graphics-color-and-transparency/patterns-tiling-colored.pdf) | 0.093 MB | 1 | 1.7 | ok | Colored tiling vector patterns |
| [shadings-mesh-triangles.pdf](08-graphics-color-and-transparency/shadings-mesh-triangles.pdf) | 0.093 MB | 1 | 1.7 | ok | Free-form Gouraud triangle mesh shadings |
| [transparency-blend-modes.pdf](08-graphics-color-and-transparency/transparency-blend-modes.pdf) | 0.26 MB | 1 | 1.7 | scan | Multiply/Screen/Overlay transparency blend modes |
| [transparency-soft-masks.pdf](08-graphics-color-and-transparency/transparency-soft-masks.pdf) | 0.13 MB | 1 | 1.7 | ok | Luminosity/Alpha soft-mask transparency groups |

## `09-standards-pdfa-pdfua-pdf20` (11 files, 0.25 MB)

| File | Size | Pages | Ver | Features | Notes |
|---|---:|---:|---|---|---|
| [linearized-fast-web-view.pdf](09-standards-pdfa-pdfua-pdf20/linearized-fast-web-view.pdf) | 0.011 MB | 30 | 1.5 | toc(11) | Linearized Fast Web View PDF |
| [object-streams-compressed.pdf](09-standards-pdfa-pdfua-pdf20/object-streams-compressed.pdf) | 0.005 MB | 30 | 1.5 | toc(11) | PDF 1.5+ ObjStm compressed cross-reference streams |
| [pdf20-incremental-save.pdf](09-standards-pdfa-pdfua-pdf20/pdf20-incremental-save.pdf) | 0.005 MB | 1 | 1.7 | ok | PDF 2.0 upgraded via incremental update |
| [pdf20-offset-start.pdf](09-standards-pdfa-pdfua-pdf20/pdf20-offset-start.pdf) | 0.005 MB | 1 | 2.0 | ok | PDF 2.0 with non-zero %PDF- header offset |
| [pdf20-page-output-intent.pdf](09-standards-pdfa-pdfua-pdf20/pdf20-page-output-intent.pdf) | 0.010 MB | 2 | 2.0 | ok | PDF 2.0 page-level OutputIntent |
| [pdf20-simple.pdf](09-standards-pdfa-pdfua-pdf20/pdf20-simple.pdf) | 0.005 MB | 1 | 2.0 | ok | Official PDF 2.0 (ISO 32000-2) reference file |
| [pdf20-utf8-test.pdf](09-standards-pdfa-pdfua-pdf20/pdf20-utf8-test.pdf) | 0.013 MB | 1 | 2.0 | toc(3), OCG(2), tagged | PDF 2.0 native UTF-8 string test |
| [pdfa-crazyones.pdf](09-standards-pdfa-pdfua-pdf20/pdfa-crazyones.pdf) | 0.016 MB | 1 | 1.4 | ok | PDF/A archival compliant sample |
| [pdfua-tagged-verapdf-pass.pdf](09-standards-pdfa-pdfua-pdf20/pdfua-tagged-verapdf-pass.pdf) | 0.069 MB | 1 | 1.7 | toc(4), tagged | PDF/UA-1 accessibility passing corpus file |
| [tagged-pdf-accessibility.pdf](09-standards-pdfa-pdfua-pdf20/tagged-pdf-accessibility.pdf) | 0.006 MB | 3 | 2.0 | toc(2), tagged | Tagged PDF with StructTreeRoot |
| [tracemonkey-a11y-tagged.pdf](09-standards-pdfa-pdfua-pdf20/tracemonkey-a11y-tagged.pdf) | 0.10 MB | 1 | 1.4 | annot | Tagged academic PDF for screen-reader reading order |

## `10-security-encryption-and-signatures` (12 files, 0.85 MB)

| File | Size | Pages | Ver | Features | Notes |
|---|---:|---:|---|---|---|
| [enc-aes128.pdf](10-security-encryption-and-signatures/enc-aes128.pdf) | 0.013 MB | 1 | 1.6 | enc | AES-128 V4 encrypted sample |
| [enc-aes256-r6-encrypted-attachments.pdf](10-security-encryption-and-signatures/enc-aes256-r6-encrypted-attachments.pdf) | 0.017 MB | 30 | 1.7 | toc(11), attach, enc, JS | AES-256 R6 with encrypted attachments only |
| [enc-aes256-r6-owner-only.pdf](10-security-encryption-and-signatures/enc-aes256-r6-owner-only.pdf) | 0.010 MB | 30 | 1.7 | toc(11), enc | AES-256 R6 V5 owner-only restrictions (empty user pw) |
| [enc-aes256-r6-user-view.pdf](10-security-encryption-and-signatures/enc-aes256-r6-user-view.pdf) | 0.015 MB | 30 | 1.7 | toc(11), enc | AES-256 R6 V5 encrypted (user/owner password) |
| [enc-libreoffice-user-owner.pdf](10-security-encryption-and-signatures/enc-libreoffice-user-owner.pdf) | 0.012 MB | 1 | 1.5 | enc | Encrypted LibreOffice PDF (user+owner password) |
| [enc-rc4-128.pdf](10-security-encryption-and-signatures/enc-rc4-128.pdf) | 0.012 MB | 1 | 1.4 | enc | RC4-128 encrypted sample |
| [enc-rc4-40.pdf](10-security-encryption-and-signatures/enc-rc4-40.pdf) | 0.012 MB | 1 | 1.4 | enc | Legacy RC4-40 encrypted sample |
| [sig-pades-blta.pdf](10-security-encryption-and-signatures/sig-pades-blta.pdf) | 0.099 MB | 1 | 1.7 | form(0), sig, tagged | PAdES B-LTA ETSI.CAdES.detached signed PDF |
| [sig-pdfjs-verified.pdf](10-security-encryption-and-signatures/sig-pdfjs-verified.pdf) | 0.010 MB | 1 | 1.7 | form(0), sig | Visible signature field with appearance stream |
| [sig-pkcs7-detached.pdf](10-security-encryption-and-signatures/sig-pkcs7-detached.pdf) | 0.26 MB | 1 | 1.6 | form(1), annot, sig, tagged | PKCS#7 detached digital signature |
| [sig-usage-rights.pdf](10-security-encryption-and-signatures/sig-usage-rights.pdf) | 0.18 MB | 4 | 1.7 | form(29), XFA, sig, tagged, JS | Signed PDF with Adobe Usage Rights /UR3 |
| [sig-x509-rsa-sha1.pdf](10-security-encryption-and-signatures/sig-x509-rsa-sha1.pdf) | 0.21 MB | 3 | 1.6 | form(1), annot, toc(2), sig, tagged | Legacy adbe.x509.rsa_sha1 signature |

## `11-attachments-portfolios-and-javascript` (7 files, 2.77 MB)

| File | Size | Pages | Ver | Features | Notes |
|---|---:|---:|---|---|---|
| [attachment-basic.pdf](11-attachments-portfolios-and-javascript/attachment-basic.pdf) | 0.023 MB | 1 | 1.5 | attach | PDF with embedded file attachment |
| [deeply-embedded-attachments.pdf](11-attachments-portfolios-and-javascript/deeply-embedded-attachments.pdf) | 0.12 MB | 1 | 1.7 | attach | Nested PDF inside PDF embedded attachments |
| [hybrid-pdf-embedded-odf.pdf](11-attachments-portfolios-and-javascript/hybrid-pdf-embedded-odf.pdf) | 0.11 MB | 1 | 1.7 | toc(2), tagged | Hybrid PDF embedding source LibreOffice ODF |
| [javascript-clock.pdf](11-attachments-portfolios-and-javascript/javascript-clock.pdf) | 0.26 MB | 1 | 1.7 | form(158), JS | Interactive JavaScript clock inside PDF |
| [javascript-evaljs.pdf](11-attachments-portfolios-and-javascript/javascript-evaljs.pdf) | 0.053 MB | 2 | 1.6 | form(10), toc(2) | PDF with document-level JavaScript actions |
| [javascript-page-action.pdf](11-attachments-portfolios-and-javascript/javascript-page-action.pdf) | 0.000 MB | 1 | 1.4 | JS | PDF with page-open JavaScript trigger |
| [portfolio-child-attachments.pdf](11-attachments-portfolios-and-javascript/portfolio-child-attachments.pdf) | 2.21 MB | 67 | 1.7 | toc(57), attach, tagged | PDF Portfolio / Collection with child attachments |

## `12-malformed-corrupt-and-adversarial` (12 files, 0.13 MB)

| File | Size | Pages | Ver | Features | Notes |
|---|---:|---:|---|---|---|
| [append-xref-loop.pdf](12-malformed-corrupt-and-adversarial/append-xref-loop.pdf) | 0.017 MB | 0 | 1.3 | ok | Adversarial /Prev xref cycle DoS test |
| [bad-page-labels.pdf](12-malformed-corrupt-and-adversarial/bad-page-labels.pdf) | 0.001 MB | 1 | 1.7 | ok | Invalid /PageLabels number tree |
| [bad-xref.pdf](12-malformed-corrupt-and-adversarial/bad-xref.pdf) | 0.001 MB | 1 | 1.3 | ok | Corrupted cross-reference table offsets |
| [circular-toc.pdf](12-malformed-corrupt-and-adversarial/circular-toc.pdf) | 0.001 MB | 2 | 1.7 | ok | Circular outline/bookmark parent-child loop |
| [damaged-stream.pdf](12-malformed-corrupt-and-adversarial/damaged-stream.pdf) | 0.074 MB | 1 | 1.3 | ok | Corrupted compressed stream payload |
| [empty-document.pdf](12-malformed-corrupt-and-adversarial/empty-document.pdf) | 0.001 MB | 1 | 1.7 | ok | Blank 1-page valid minimal PDF |
| [evil-xobjects-recursion.pdf](12-malformed-corrupt-and-adversarial/evil-xobjects-recursion.pdf) | 0.001 MB | 1 | 1.4 | ok | Self-referencing Form XObject recursion bomb |
| [evil-xrefs.pdf](12-malformed-corrupt-and-adversarial/evil-xrefs.pdf) | 0.000 MB | 0 | 1.6 | open_error: FileDataError | Malformed xref entry edge case |
| [has-bad-fonts.pdf](12-malformed-corrupt-and-adversarial/has-bad-fonts.pdf) | 0.023 MB | 1 | 1.5 | ok | Broken font dictionary / missing glyphs |
| [no-contents-page.pdf](12-malformed-corrupt-and-adversarial/no-contents-page.pdf) | 0.000 MB | 1 | 1.3 | ok | Page object lacking /Contents stream |
| [xref-command-missing.pdf](12-malformed-corrupt-and-adversarial/xref-command-missing.pdf) | 0.001 MB | 1 | 1.7 | ok | Missing xref keyword requiring stream recovery |
| [zen-of-python-corrupted.pdf](12-malformed-corrupt-and-adversarial/zen-of-python-corrupted.pdf) | 0.012 MB | 1 | 1.4 | ok | Truncated / corrupted PDF payload |

## `13-real-world-user-corpus` (1 files, 36.53 MB)

| File | Size | Pages | Ver | Features | Notes |
|---|---:|---:|---|---|---|
| [pharmedic-cad-a3-27p-strips.pdf](13-real-world-user-corpus/pharmedic-cad-a3-27p-strips.pdf) | 36.53 MB | 27 | 1.7 | scan | Real-world user-supplied PDF stress sample |
