"""Download, validate, and profile the ZunPDF test PDF corpus."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor, as_completed
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import httpx
import pikepdf
import pymupdf

ROOT = Path(__file__).resolve().parent.parent
SAMPLES_DIR = ROOT / "samples"
MANIFEST_PATH = SAMPLES_DIR / "manifest.json"
CATALOG_PATH = SAMPLES_DIR / "CATALOG.md"

USER_AGENT = "Mozilla/5.0 ZunPDF-Corpus/1.0"
DEFAULT_PASSWORDS = ["", "foo", "bar", "user", "owner", "password", "test"]
HTML_ERROR_PREFIXES = (b"<!doctype", b"<html", b"<?xml")
PDF_VERSION_RE = re.compile(rb"%PDF-(\d+\.\d+)")


@dataclass(frozen=True)
class SampleSpec:
    """Declarative specification for one sample PDF."""

    category: str
    filename: str
    url: str
    description: str
    passwords: tuple[str, ...] = field(default_factory=tuple)
    allow_malformed: bool = False


SAMPLE_REGISTRY: tuple[SampleSpec, ...] = (
    # 01-basic-and-documents (11)
    SampleSpec("01-basic-and-documents", "minimal-document.pdf", "https://raw.githubusercontent.com/py-pdf/sample-files/main/001-trivial/minimal-document.pdf", "Minimal valid single-page PDF"),
    SampleSpec("01-basic-and-documents", "libreoffice-writer.pdf", "https://raw.githubusercontent.com/py-pdf/sample-files/main/002-trivial-libre-office-writer/002-trivial-libre-office-writer.pdf", "Simple LibreOffice Writer export"),
    SampleSpec("01-basic-and-documents", "google-doc-document.pdf", "https://raw.githubusercontent.com/py-pdf/sample-files/main/011-google-doc-document/google-doc-document.pdf", "Google Docs exported PDF"),
    SampleSpec("01-basic-and-documents", "latex-multicolumn.pdf", "https://raw.githubusercontent.com/py-pdf/sample-files/main/026-latex-multicolumn/multicolumn.pdf", "LaTeX multi-column academic layout"),
    SampleSpec("01-basic-and-documents", "bitcoin-whitepaper.pdf", "https://bitcoin.org/bitcoin.pdf", "Classic 9-page technical whitepaper"),
    SampleSpec("01-basic-and-documents", "arxiv-attention-is-all-you-need.pdf", "https://arxiv.org/pdf/1706.03762.pdf", "Dense arXiv ML paper with math and diagrams"),
    SampleSpec("01-basic-and-documents", "tracemonkey-paper.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/tracemonkey.pdf", "Multi-column academic paper (PDF.js baseline)"),
    SampleSpec("01-basic-and-documents", "bookmark-tree-dense.pdf", "https://raw.githubusercontent.com/pdfcpu/pdfcpu/master/pkg/testdata/bookmarks/bookmarkTree.pdf", "Deeply nested outline/bookmark tree"),
    SampleSpec("01-basic-and-documents", "page-labels-custom.pdf", "https://raw.githubusercontent.com/pdfminer/pdfminer.six/master/samples/contrib/pagelabels.pdf", "Custom Roman/prefix page numbering labels"),
    SampleSpec("01-basic-and-documents", "freeculture-book.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/freeculture.pdf", "Full-length e-book (300+ pages)"),
    SampleSpec("01-basic-and-documents", "iso32000-1-pdf17-spec-756p.pdf", "https://opensource.adobe.com/dc-acrobat-sdk-docs/pdfstandards/PDF32000_2008.pdf", "Large 756-page PDF 1.7 ISO 32000-1 specification"),

    # 02-forms-acroform-and-xfa (10)
    SampleSpec("02-forms-acroform-and-xfa", "irs-fw9-acroform.pdf", "https://www.irs.gov/pub/irs-pdf/fw9.pdf", "Official IRS Form W-9 AcroForm"),
    SampleSpec("02-forms-acroform-and-xfa", "irs-f1040-acroform.pdf", "https://www.irs.gov/pub/irs-pdf/f1040.pdf", "Official IRS Form 1040 complex tax AcroForm"),
    SampleSpec("02-forms-acroform-and-xfa", "libreoffice-form.pdf", "https://raw.githubusercontent.com/py-pdf/sample-files/main/012-libreoffice-form/libreoffice-form.pdf", "LibreOffice interactive form widgets"),
    SampleSpec("02-forms-acroform-and-xfa", "pdfjs-acroform-widgets.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/file_pdfjs_form.pdf", "AcroForm text, checkbox, radio, and choice widgets"),
    SampleSpec("02-forms-acroform-and-xfa", "acroform-calculation-order.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/acroform_calculation_order.pdf", "AcroForm with field calculation order /CO"),
    SampleSpec("02-forms-acroform-and-xfa", "interfield-calculation.pdf", "https://raw.githubusercontent.com/pymupdf/PyMuPDF/main/tests/resources/interfield-calculation.pdf", "Inter-field JavaScript calculation form"),
    SampleSpec("02-forms-acroform-and-xfa", "form-two-pages.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/form_two_pages.pdf", "Multi-page linked AcroForm fields"),
    SampleSpec("02-forms-acroform-and-xfa", "xfa-filled-imm1344e.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/xfa_filled_imm1344e.pdf", "Filled Adobe XFA dynamic XML form"),
    SampleSpec("02-forms-acroform-and-xfa", "xfa-govdocs.pdf", "https://raw.githubusercontent.com/apache/tika/main/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDF_XFA_govdocs1_258578.pdf", "Government XFA form sample"),
    SampleSpec("02-forms-acroform-and-xfa", "xfa-malformed.pdf", "https://raw.githubusercontent.com/apache/tika/main/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDF_malformedXFA.pdf", "Malformed XFA stream edge case", allow_malformed=True),

    # 03-annotations-and-comments (11)
    SampleSpec("03-annotations-and-comments", "annotated-pdf-mixed.pdf", "https://raw.githubusercontent.com/py-pdf/sample-files/main/024-annotations/annotated_pdf.pdf", "Mixed PDF annotation types"),
    SampleSpec("03-annotations-and-comments", "tracemonkey-with-annotations.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/tracemonkey_with_annotations.pdf", "Paper with review comments and highlights"),
    SampleSpec("03-annotations-and-comments", "tracemonkey-editable-annotations.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/tracemonkey_with_editable_annotations.pdf", "Paper with editable annotation layers"),
    SampleSpec("03-annotations-and-comments", "annotation-highlight.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/annotation-highlight.pdf", "Highlight markup annotations with appearance stream"),
    SampleSpec("03-annotations-and-comments", "annotation-highlight-no-ap.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/annotation-highlight-without-appearance.pdf", "Highlight annotation missing /AP stream"),
    SampleSpec("03-annotations-and-comments", "annotation-freetext.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/annotation-freetext.pdf", "FreeText callout and textbox annotations"),
    SampleSpec("03-annotations-and-comments", "annotation-caret-ink.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/annotation-caret-ink.pdf", "Caret and freehand ink annotations"),
    SampleSpec("03-annotations-and-comments", "annotation-stamp.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/annotation-stamp.pdf", "Rubber stamp annotations"),
    SampleSpec("03-annotations-and-comments", "annotation-link-text-popup.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/annotation-link-text-popup.pdf", "Sticky note popup and link annotations"),
    SampleSpec("03-annotations-and-comments", "annotation-polyline-polygon.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/annotation-polyline-polygon.pdf", "Geometric polyline and polygon markups"),
    SampleSpec("03-annotations-and-comments", "annotation-fileattachment.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/annotation-fileattachment.pdf", "Page-level FileAttachment annotation"),

    # 04-tables-invoices-and-structured (6)
    SampleSpec("04-tables-invoices-and-structured", "irs-i1040gi-tables-book.pdf", "https://www.irs.gov/pub/irs-pdf/i1040gi.pdf", "100+ page IRS tax tables and structured instructions"),
    SampleSpec("04-tables-invoices-and-structured", "facturx-einvoice-simple.pdf", "https://raw.githubusercontent.com/ZUGFeRD/corpus/master/XML-Rechnung/FX/EN16931_Einfach.pdf", "Factur-X / ZUGFeRD hybrid e-invoice with XML"),
    SampleSpec("04-tables-invoices-and-structured", "facturx-einvoice-multipage-table.pdf", "https://raw.githubusercontent.com/ZUGFeRD/corpus/master/XML-Rechnung/FX/EN16931_Betriebskostenabrechnung.pdf", "Multi-page Factur-X invoice with itemized tables"),
    SampleSpec("04-tables-invoices-and-structured", "chinese-tables.pdf", "https://raw.githubusercontent.com/pymupdf/PyMuPDF/main/tests/resources/chinese-tables.pdf", "Complex CJK bordered and merged-cell tables"),
    SampleSpec("04-tables-invoices-and-structured", "excel-export-table.pdf", "https://raw.githubusercontent.com/pdfminer/pdfminer.six/master/samples/contrib/issue-00369-excel.pdf", "Spreadsheet export table layout"),
    SampleSpec("04-tables-invoices-and-structured", "dotted-gridlines-table.pdf", "https://raw.githubusercontent.com/pymupdf/PyMuPDF/main/tests/resources/dotted-gridlines.pdf", "Table with dotted/dashed vector gridlines"),

    # 05-scanned-ocr-and-image-codecs (12)
    SampleSpec("05-scanned-ocr-and-image-codecs", "scan-bilevel.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/perf_images_scan_bilevel.pdf", "1-bit bi-level monochrome scanned pages"),
    SampleSpec("05-scanned-ocr-and-image-codecs", "scan-grayscale.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/perf_images_scan_gray.pdf", "Grayscale scanned document pages"),
    SampleSpec("05-scanned-ocr-and-image-codecs", "scan-multipage-epson.pdf", "https://raw.githubusercontent.com/ocrmypdf/OCRmyPDF/main/tests/resources/multipage.pdf", "Multi-page scanner output without text layer"),
    SampleSpec("05-scanned-ocr-and-image-codecs", "scan-before-ocr-graph.pdf", "https://raw.githubusercontent.com/ocrmypdf/OCRmyPDF/main/tests/resources/graph.pdf", "Image-only scan before OCR"),
    SampleSpec("05-scanned-ocr-and-image-codecs", "scan-after-ocr-searchable.pdf", "https://raw.githubusercontent.com/ocrmypdf/OCRmyPDF/main/tests/resources/graph_ocred.pdf", "Searchable OCR PDF with invisible text layer"),
    SampleSpec("05-scanned-ocr-and-image-codecs", "scan-skewed.pdf", "https://raw.githubusercontent.com/ocrmypdf/OCRmyPDF/main/tests/resources/skew.pdf", "Skewed scanned page needing deskew"),
    SampleSpec("05-scanned-ocr-and-image-codecs", "scan-rotated-skew.pdf", "https://raw.githubusercontent.com/ocrmypdf/OCRmyPDF/main/tests/resources/rotated_skew.pdf", "Rotated and skewed scan"),
    SampleSpec("05-scanned-ocr-and-image-codecs", "scan-2400dpi-extreme.pdf", "https://raw.githubusercontent.com/ocrmypdf/OCRmyPDF/main/tests/resources/2400dpi.pdf", "Extreme 2400 DPI high-resolution scan"),
    SampleSpec("05-scanned-ocr-and-image-codecs", "codec-jbig2.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/perf_codecs_jbig2.pdf", "JBIG2 bi-level image compression"),
    SampleSpec("05-scanned-ocr-and-image-codecs", "codec-jpeg2000-jpx.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/perf_codecs_jpx.pdf", "JPEG 2000 (JPXDecode) image codec"),
    SampleSpec("05-scanned-ocr-and-image-codecs", "codec-ccitt-fax.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/perf_codecs_ccitt.pdf", "CCITTFaxDecode monochrome fax scan"),
    SampleSpec("05-scanned-ocr-and-image-codecs", "images-16bit-and-smask.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/perf_images_smask.pdf", "Images with soft-mask (SMask) alpha channels"),

    # 06-multilingual-fonts-and-scripts (13)
    SampleSpec("06-multilingual-fonts-and-scripts", "vietnamese-lshort-vi.pdf", "https://mirrors.ctan.org/info/lshort/vietnamese/lshort-vi.pdf", "Vietnamese full technical manual with diacritics"),
    SampleSpec("06-multilingual-fonts-and-scripts", "vietnamese-phobert-arxiv.pdf", "https://arxiv.org/pdf/2003.00744.pdf", "PhoBERT paper containing Vietnamese NLP examples"),
    SampleSpec("06-multilingual-fonts-and-scripts", "chinese-lshort-zh-cn.pdf", "https://mirrors.ctan.org/info/lshort/chinese/lshort-zh-cn.pdf", "Simplified Chinese full manual"),
    SampleSpec("06-multilingual-fonts-and-scripts", "russian-lshort-ru.pdf", "https://mirrors.ctan.org/info/lshort/russian/lshortru.pdf", "Cyrillic / Russian full manual"),
    SampleSpec("06-multilingual-fonts-and-scripts", "arabic-rtl-habibi.pdf", "https://raw.githubusercontent.com/py-pdf/sample-files/main/015-arabic/habibi.pdf", "Arabic right-to-left (RTL) text layout"),
    SampleSpec("06-multilingual-fonts-and-scripts", "arabic-cid-truetype.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/ArabicCIDTrueType.pdf", "Arabic CIDTrueType font shaping"),
    SampleSpec("06-multilingual-fonts-and-scripts", "cjk-nonembedded-fonts.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/perf_text_cjk_nonembedded.pdf", "Non-embedded CJK CID fonts"),
    SampleSpec("06-multilingual-fonts-and-scripts", "cjk-vertical-writing.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/vertical-text-selection.pdf", "Vertical CJK text writing mode"),
    SampleSpec("06-multilingual-fonts-and-scripts", "japanese-vertical-issue449.pdf", "https://raw.githubusercontent.com/pdfminer/pdfminer.six/master/samples/contrib/issue-449-vertical.pdf", "Japanese vertical text column extraction"),
    SampleSpec("06-multilingual-fonts-and-scripts", "fonts-type3-vector.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/perf_text_type3_vector.pdf", "Custom Type3 vector glyph fonts"),
    SampleSpec("06-multilingual-fonts-and-scripts", "fonts-standard14-unembedded.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/perf_text_standard14.pdf", "Standard 14 unembedded PDF fonts"),
    SampleSpec("06-multilingual-fonts-and-scripts", "fonts-missing-tounicode-cmap.pdf", "https://raw.githubusercontent.com/ocrmypdf/OCRmyPDF/main/tests/resources/truetype_font_nomapping.pdf", "TrueType font without ToUnicode CMap"),
    SampleSpec("06-multilingual-fonts-and-scripts", "fonts-non-unicode-cmap.pdf", "https://raw.githubusercontent.com/pdfminer/pdfminer.six/master/samples/contrib/issue-791-non-unicode-cmap.pdf", "Font with non-Unicode CMap mapping"),

    # 07-cad-maps-layers-and-geometry (8)
    SampleSpec("07-cad-maps-layers-and-geometry", "cad-a1-architectural-plans.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/22060_A1_01_Plans.pdf", "Large A1 architectural CAD blueprint"),
    SampleSpec("07-cad-maps-layers-and-geometry", "ocg-map-layers.pdf", "https://raw.githubusercontent.com/py-pdf/sample-files/main/029-optional-content-groups/ocg_map_test.pdf", "Interactive map with OCG toggleable layers"),
    SampleSpec("07-cad-maps-layers-and-geometry", "ocg-optional-content-complex.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/perf_structure_optional_content.pdf", "Complex OCG layer visibility rules"),
    SampleSpec("07-cad-maps-layers-and-geometry", "enormous-page-dimensions.pdf", "https://raw.githubusercontent.com/ocrmypdf/OCRmyPDF/main/tests/resources/enormous.pdf", "Oversized engineering page MediaBox"),
    SampleSpec("07-cad-maps-layers-and-geometry", "cropped-rotated-scaled.pdf", "https://raw.githubusercontent.com/py-pdf/sample-files/main/027-cropped-rotated-scaled/cropped-rotated-scaled.pdf", "Mixed CropBox, rotation, and UserUnit scaling"),
    SampleSpec("07-cad-maps-layers-and-geometry", "rotated-pages.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/rotated.pdf", "Pages with 90/180/270 degree /Rotate attributes"),
    SampleSpec("07-cad-maps-layers-and-geometry", "vector-paths-map.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/perf_paths_map.pdf", "High-density vector cartography paths"),
    SampleSpec("07-cad-maps-layers-and-geometry", "vector-apple-artwork.pdf", "https://raw.githubusercontent.com/pdfcpu/pdfcpu/master/pkg/testdata/VectorApple.pdf", "Clean complex Bezier vector artwork"),

    # 08-graphics-color-and-transparency (8)
    SampleSpec("08-graphics-color-and-transparency", "cmyk-images.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/perf_images_cmyk.pdf", "Print-ready CMYK image streams"),
    SampleSpec("08-graphics-color-and-transparency", "colorspace-devicen-spot.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/devicen.pdf", "DeviceN / spot-color ink separations"),
    SampleSpec("08-graphics-color-and-transparency", "colorspace-calrgb.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/calrgb.pdf", "ICC / CalRGB calibrated colorspace"),
    SampleSpec("08-graphics-color-and-transparency", "transparency-blend-modes.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/perf_transparency_blend_modes.pdf", "Multiply/Screen/Overlay transparency blend modes"),
    SampleSpec("08-graphics-color-and-transparency", "transparency-soft-masks.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/perf_transparency_soft_masks.pdf", "Luminosity/Alpha soft-mask transparency groups"),
    SampleSpec("08-graphics-color-and-transparency", "shadings-mesh-triangles.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/perf_shadings_mesh_triangles.pdf", "Free-form Gouraud triangle mesh shadings"),
    SampleSpec("08-graphics-color-and-transparency", "patterns-tiling-colored.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/perf_patterns_tiling_colored.pdf", "Colored tiling vector patterns"),
    SampleSpec("08-graphics-color-and-transparency", "paths-hairlines-and-curves.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/perf_paths_curves.pdf", "Dense Bezier curves and thin strokes"),

    # 09-standards-pdfa-pdfua-pdf20 (11)
    SampleSpec("09-standards-pdfa-pdfua-pdf20", "pdfa-crazyones.pdf", "https://raw.githubusercontent.com/py-pdf/sample-files/main/021-pdfa/crazyones-pdfa.pdf", "PDF/A archival compliant sample"),
    SampleSpec("09-standards-pdfa-pdfua-pdf20", "pdfua-tagged-verapdf-pass.pdf", "https://raw.githubusercontent.com/veraPDF/veraPDF-corpus/staging/PDF_UA-1/7.1%20General/7.1-t01-pass-a.pdf", "PDF/UA-1 accessibility passing corpus file"),
    SampleSpec("09-standards-pdfa-pdfua-pdf20", "tagged-pdf-accessibility.pdf", "https://raw.githubusercontent.com/py-pdf/sample-files/main/030-tagged-pdf/tagged.pdf", "Tagged PDF with StructTreeRoot"),
    SampleSpec("09-standards-pdfa-pdfua-pdf20", "tracemonkey-a11y-tagged.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/tracemonkey_a11y.pdf", "Tagged academic PDF for screen-reader reading order"),
    SampleSpec("09-standards-pdfa-pdfua-pdf20", "pdf20-simple.pdf", "https://raw.githubusercontent.com/pdf-association/pdf20examples/master/Simple%20PDF%202.0%20file.pdf", "Official PDF 2.0 (ISO 32000-2) reference file"),
    SampleSpec("09-standards-pdfa-pdfua-pdf20", "pdf20-utf8-test.pdf", "https://raw.githubusercontent.com/pdf-association/pdf20examples/master/pdf20-utf8-test.pdf", "PDF 2.0 native UTF-8 string test"),
    SampleSpec("09-standards-pdfa-pdfua-pdf20", "pdf20-incremental-save.pdf", "https://raw.githubusercontent.com/pdf-association/pdf20examples/master/PDF%202.0%20via%20incremental%20save.pdf", "PDF 2.0 upgraded via incremental update"),
    SampleSpec("09-standards-pdfa-pdfua-pdf20", "pdf20-offset-start.pdf", "https://raw.githubusercontent.com/pdf-association/pdf20examples/master/PDF%202.0%20with%20offset%20start.pdf", "PDF 2.0 with non-zero %PDF- header offset"),
    SampleSpec("09-standards-pdfa-pdfua-pdf20", "pdf20-page-output-intent.pdf", "https://raw.githubusercontent.com/pdf-association/pdf20examples/master/PDF%202.0%20with%20page%20level%20output%20intent.pdf", "PDF 2.0 page-level OutputIntent"),
    SampleSpec("09-standards-pdfa-pdfua-pdf20", "linearized-fast-web-view.pdf", "https://raw.githubusercontent.com/qpdf/qpdf/main/qpdf/qtest/qpdf/c-linearized.pdf", "Linearized Fast Web View PDF"),
    SampleSpec("09-standards-pdfa-pdfua-pdf20", "object-streams-compressed.pdf", "https://raw.githubusercontent.com/qpdf/qpdf/main/qpdf/qtest/qpdf/c-object-streams.pdf", "PDF 1.5+ ObjStm compressed cross-reference streams"),

    # 10-security-encryption-and-signatures (12)
    SampleSpec("10-security-encryption-and-signatures", "enc-libreoffice-user-owner.pdf", "https://raw.githubusercontent.com/py-pdf/sample-files/main/005-libreoffice-writer-password/libreoffice-writer-password.pdf", "Encrypted LibreOffice PDF (user+owner password)", passwords=("openpassword", "permissionpassword")),
    SampleSpec("10-security-encryption-and-signatures", "enc-aes256-r6-user-view.pdf", "https://raw.githubusercontent.com/qpdf/qpdf/main/qpdf/qtest/qpdf/enc-XI-R6,V5,U=view,O=master.pdf", "AES-256 R6 V5 encrypted (user/owner password)", passwords=("view", "master")),
    SampleSpec("10-security-encryption-and-signatures", "enc-aes256-r6-owner-only.pdf", "https://raw.githubusercontent.com/qpdf/qpdf/main/qpdf/qtest/qpdf/enc-XI-R6,V5,O=master.pdf", "AES-256 R6 V5 owner-only restrictions (empty user pw)", passwords=("", "master")),
    SampleSpec("10-security-encryption-and-signatures", "enc-aes256-r6-encrypted-attachments.pdf", "https://raw.githubusercontent.com/qpdf/qpdf/main/qpdf/qtest/qpdf/enc-XI-R6,V5,U=attachment,encrypted-attachments.pdf", "AES-256 R6 with encrypted attachments only", passwords=("attachment",)),
    SampleSpec("10-security-encryption-and-signatures", "enc-aes128.pdf", "https://raw.githubusercontent.com/pdfminer/pdfminer.six/master/samples/encryption/aes-128.pdf", "AES-128 V4 encrypted sample", passwords=("foo", "bar", "")),
    SampleSpec("10-security-encryption-and-signatures", "enc-rc4-128.pdf", "https://raw.githubusercontent.com/pdfminer/pdfminer.six/master/samples/encryption/rc4-128.pdf", "RC4-128 encrypted sample", passwords=("foo", "bar", "")),
    SampleSpec("10-security-encryption-and-signatures", "enc-rc4-40.pdf", "https://raw.githubusercontent.com/pdfminer/pdfminer.six/master/samples/encryption/rc4-40.pdf", "Legacy RC4-40 encrypted sample", passwords=("foo", "bar", "")),
    SampleSpec("10-security-encryption-and-signatures", "sig-pades-blta.pdf", "https://raw.githubusercontent.com/pdfcpu/pdfcpu/master/pkg/testdata/signatures/ETSI.CAdES.detached/testPAdES_BLTA.pdf", "PAdES B-LTA ETSI.CAdES.detached signed PDF"),
    SampleSpec("10-security-encryption-and-signatures", "sig-pkcs7-detached.pdf", "https://raw.githubusercontent.com/pdfcpu/pdfcpu/master/pkg/testdata/signatures/adbe.pkcs7.detached/sample1.pdf", "PKCS#7 detached digital signature"),
    SampleSpec("10-security-encryption-and-signatures", "sig-usage-rights.pdf", "https://raw.githubusercontent.com/pdfcpu/pdfcpu/master/pkg/testdata/signatures/adbe.pkcs7.detached/usageRights.pdf", "Signed PDF with Adobe Usage Rights /UR3"),
    SampleSpec("10-security-encryption-and-signatures", "sig-x509-rsa-sha1.pdf", "https://raw.githubusercontent.com/pdfcpu/pdfcpu/master/pkg/testdata/signatures/adbe.x509.rsa_sha1/sample01.pdf", "Legacy adbe.x509.rsa_sha1 signature"),
    SampleSpec("10-security-encryption-and-signatures", "sig-pdfjs-verified.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/signed_verified.pdf", "Visible signature field with appearance stream"),

    # 11-attachments-portfolios-and-javascript (7)
    SampleSpec("11-attachments-portfolios-and-javascript", "attachment-basic.pdf", "https://raw.githubusercontent.com/py-pdf/sample-files/main/025-attachment/with-attachment.pdf", "PDF with embedded file attachment"),
    SampleSpec("11-attachments-portfolios-and-javascript", "portfolio-child-attachments.pdf", "https://raw.githubusercontent.com/apache/tika/main/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDF_childAttachments.pdf", "PDF Portfolio / Collection with child attachments"),
    SampleSpec("11-attachments-portfolios-and-javascript", "deeply-embedded-attachments.pdf", "https://raw.githubusercontent.com/apache/tika/main/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDF_deeplyEmbeddedAttachments.pdf", "Nested PDF inside PDF embedded attachments"),
    SampleSpec("11-attachments-portfolios-and-javascript", "hybrid-pdf-embedded-odf.pdf", "https://raw.githubusercontent.com/pdfcpu/pdfcpu/master/pkg/testdata/Hybrid-PDF.pdf", "Hybrid PDF embedding source LibreOffice ODF"),
    SampleSpec("11-attachments-portfolios-and-javascript", "javascript-clock.pdf", "https://raw.githubusercontent.com/py-pdf/sample-files/main/034-javascript-clock/javascript-clock.pdf", "Interactive JavaScript clock inside PDF"),
    SampleSpec("11-attachments-portfolios-and-javascript", "javascript-evaljs.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/evaljs.pdf", "PDF with document-level JavaScript actions"),
    SampleSpec("11-attachments-portfolios-and-javascript", "javascript-page-action.pdf", "https://raw.githubusercontent.com/apache/tika/main/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDF_jsActionOnPage.pdf", "PDF with page-open JavaScript trigger"),

    # 12-malformed-corrupt-and-adversarial (12)
    SampleSpec("12-malformed-corrupt-and-adversarial", "xref-command-missing.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/xref_command_missing.pdf", "Missing xref keyword requiring stream recovery", allow_malformed=True),
    SampleSpec("12-malformed-corrupt-and-adversarial", "bad-xref.pdf", "https://raw.githubusercontent.com/qpdf/qpdf/main/qpdf/qtest/qpdf/bad-xref.pdf", "Corrupted cross-reference table offsets", allow_malformed=True),
    SampleSpec("12-malformed-corrupt-and-adversarial", "append-xref-loop.pdf", "https://raw.githubusercontent.com/qpdf/qpdf/main/qpdf/qtest/qpdf/append-xref-loop.pdf", "Adversarial /Prev xref cycle DoS test", allow_malformed=True),
    SampleSpec("12-malformed-corrupt-and-adversarial", "damaged-stream.pdf", "https://raw.githubusercontent.com/qpdf/qpdf/main/qpdf/qtest/qpdf/damaged-stream.pdf", "Corrupted compressed stream payload", allow_malformed=True),
    SampleSpec("12-malformed-corrupt-and-adversarial", "circular-toc.pdf", "https://raw.githubusercontent.com/pymupdf/PyMuPDF/main/tests/resources/circular-toc.pdf", "Circular outline/bookmark parent-child loop", allow_malformed=True),
    SampleSpec("12-malformed-corrupt-and-adversarial", "evil-xobjects-recursion.pdf", "https://raw.githubusercontent.com/pdfminer/pdfminer.six/master/samples/contrib/issue-1113-evil-xobjects.pdf", "Self-referencing Form XObject recursion bomb", allow_malformed=True),
    SampleSpec("12-malformed-corrupt-and-adversarial", "evil-xrefs.pdf", "https://raw.githubusercontent.com/pdfminer/pdfminer.six/master/samples/contrib/issue-1249-evil-xrefs.pdf", "Malformed xref entry edge case", allow_malformed=True),
    SampleSpec("12-malformed-corrupt-and-adversarial", "zen-of-python-corrupted.pdf", "https://raw.githubusercontent.com/pdfminer/pdfminer.six/master/samples/zen_of_python_corrupted.pdf", "Truncated / corrupted PDF payload", allow_malformed=True),
    SampleSpec("12-malformed-corrupt-and-adversarial", "has-bad-fonts.pdf", "https://raw.githubusercontent.com/pymupdf/PyMuPDF/main/tests/resources/has-bad-fonts.pdf", "Broken font dictionary / missing glyphs", allow_malformed=True),
    SampleSpec("12-malformed-corrupt-and-adversarial", "bad-page-labels.pdf", "https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/bad-PageLabels.pdf", "Invalid /PageLabels number tree", allow_malformed=True),
    SampleSpec("12-malformed-corrupt-and-adversarial", "empty-document.pdf", "https://raw.githubusercontent.com/pdfcpu/pdfcpu/master/pkg/testdata/empty.pdf", "Blank 1-page valid minimal PDF", allow_malformed=True),
    SampleSpec("12-malformed-corrupt-and-adversarial", "no-contents-page.pdf", "https://raw.githubusercontent.com/ocrmypdf/OCRmyPDF/main/tests/resources/no_contents.pdf", "Page object lacking /Contents stream", allow_malformed=True),
)


def _is_valid_payload(head: bytes, allow_malformed: bool) -> bool:
    """Reject HTML/XML error payloads and verify %PDF- header when required."""
    stripped = head.lstrip()[:20].lower()
    if not stripped or any(stripped.startswith(p) for p in HTML_ERROR_PREFIXES):
        return False
    if allow_malformed:
        return True
    return b"%PDF-" in head[:2048]


def _download_one(spec: SampleSpec, client: httpx.Client) -> dict[str, Any]:
    """Download one sample PDF atomically with retries and payload validation."""
    dest = SAMPLES_DIR / spec.category / spec.filename
    dest.parent.mkdir(parents=True, exist_ok=True)
    if dest.exists() and dest.stat().st_size > 0:
        head = dest.read_bytes()[:2048]
        if _is_valid_payload(head, spec.allow_malformed):
            return {"status": "cached", "spec": spec, "path": dest}

    last_err = "unknown"
    tmp_path = dest.with_suffix(".pdf.tmp")
    for attempt in range(3):
        try:
            sha = hashlib.sha256()
            head_buf = bytearray()
            with client.stream("GET", spec.url) as resp:
                if resp.status_code != 200:
                    last_err = f"HTTP {resp.status_code}"
                    time.sleep(1.5 * (attempt + 1))
                    continue
                with tmp_path.open("wb") as fh:
                    for chunk in resp.iter_bytes(65536):
                        if len(head_buf) < 2048:
                            head_buf.extend(chunk[: 2048 - len(head_buf)])
                        sha.update(chunk)
                        fh.write(chunk)
            if tmp_path.stat().st_size == 0 or not _is_valid_payload(bytes(head_buf), spec.allow_malformed):
                last_err = f"Invalid payload (size={tmp_path.stat().st_size}, head={bytes(head_buf[:32])!r})"
                tmp_path.unlink(missing_ok=True)
                time.sleep(1.0 * (attempt + 1))
                continue
            tmp_path.replace(dest)
            return {"status": "downloaded", "spec": spec, "path": dest}
        except (httpx.HTTPError, OSError) as exc:
            last_err = str(exc)
            tmp_path.unlink(missing_ok=True)
            time.sleep(1.5 * (attempt + 1))
    return {"status": "failed", "spec": spec, "error": last_err}


def _sha256_file(path: Path) -> str:
    """Compute SHA-256 hex digest of a file."""
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def _detect_raw_signals(path: Path) -> dict[str, Any]:
    """Scan raw PDF bytes for header version, linearization, signatures, and JS."""
    raw = path.read_bytes()
    m = PDF_VERSION_RE.search(raw[:2048])
    version = m.group(1).decode("ascii", errors="replace") if m else None
    return {
        "pdf_version": version,
        "linearized_hint": b"/Linearized" in raw[:2048],
        "sig_hint": b"/ByteRange" in raw or b"/adbe.pkcs7" in raw or b"/ETSI.CAdES" in raw,
        "js_hint": b"/JavaScript" in raw or b"/JS " in raw or b"/JS(" in raw or b"/JS<" in raw,
    }


def _unlock_pymupdf(
    doc: pymupdf.Document, candidates: list[str], warnings: list[str]
) -> str | None:
    """Attempt unlocking an encrypted PyMuPDF document with candidate passwords."""
    if not doc.needs_pass:
        return None
    for pw in candidates:
        try:
            if doc.authenticate(pw) > 0:
                return pw
        except (RuntimeError, ValueError) as exc:
            warnings.append(f"pymupdf_auth:{type(exc).__name__}")
    return None


def _open_pikepdf_unlocked(
    path: Path, candidates: list[str], warnings: list[str]
) -> tuple[pikepdf.Pdf | None, str | None]:
    """Open a PDF with pikepdf, trying candidate passwords if encrypted."""
    try:
        return pikepdf.open(path), None
    except pikepdf.PasswordError:
        for pw in candidates:
            try:
                return pikepdf.open(path, password=pw), pw
            except pikepdf.PasswordError:
                continue
            except (pikepdf.PdfError, OSError, ValueError) as exc:
                warnings.append(f"pikepdf_pw_probe:{type(exc).__name__}")
    except (pikepdf.PdfError, OSError, ValueError) as exc:
        warnings.append(f"pikepdf_open:{type(exc).__name__}")
    return None, None


def _has_sig_field_in_acroform(acro: pikepdf.Dictionary, warnings: list[str]) -> bool:
    """Check whether any field in AcroForm has /FT == /Sig."""
    for field_obj in acro.get("/Fields", []):
        try:
            if str(field_obj.get("/FT", "")) == "/Sig":
                return True
        except (pikepdf.PdfError, AttributeError, KeyError, TypeError) as exc:
            warnings.append(f"acroform_field:{type(exc).__name__}")
    return False


def _inspect_pikepdf_tree(
    pdf: pikepdf.Pdf | None, signals: dict[str, Any], warnings: list[str]
) -> dict[str, Any]:
    """Inspect structural dictionary flags safely via pikepdf."""
    info = {
        "pdf_version": signals["pdf_version"],
        "is_linearized": signals["linearized_hint"],
        "has_trailer_encrypt": False,
        "is_tagged": False,
        "has_xfa": False,
        "has_acroform": False,
        "has_signatures": signals["sig_hint"],
        "has_javascript": signals["js_hint"],
        "has_attachments": False,
    }
    if pdf is None:
        return info
    try:
        info["pdf_version"] = str(pdf.pdf_version)
        info["is_linearized"] = bool(pdf.is_linearized) or info["is_linearized"]
        info["has_trailer_encrypt"] = "/Encrypt" in pdf.trailer
        root = pdf.Root
        info["is_tagged"] = "/StructTreeRoot" in root
        if "/AcroForm" in root:
            info["has_acroform"] = True
            acro = root["/AcroForm"]
            if isinstance(acro, pikepdf.Dictionary):
                info["has_xfa"] = "/XFA" in acro
                if _has_sig_field_in_acroform(acro, warnings):
                    info["has_signatures"] = True
        names = root.get("/Names")
        if isinstance(names, pikepdf.Dictionary):
            info["has_attachments"] = "/EmbeddedFiles" in names
            info["has_javascript"] = info["has_javascript"] or ("/JavaScript" in names)
        if "/Collection" in root:
            info["has_attachments"] = True
    except (pikepdf.PdfError, AttributeError, KeyError, TypeError, ValueError) as exc:
        warnings.append(f"pikepdf_tree:{type(exc).__name__}")
    return info


def _collect_page_content(
    page: pymupdf.Page, font_names: set[str], warnings: list[str]
) -> tuple[int, int]:
    """Extract character and image counts from one page safely."""
    try:
        chars = len(page.get_text("text").strip())
        imgs = len(page.get_images(full=False))
        for font_entry in page.get_fonts(full=False):
            font_names.add(str(font_entry[3]))
        return chars, imgs
    except (RuntimeError, ValueError, TypeError, AttributeError) as exc:
        warnings.append(f"page_content:{type(exc).__name__}")
        return 0, 0


def _collect_page_markups(
    page: pymupdf.Page, annot_types: set[str], warnings: list[str]
) -> int:
    """Collect annotation types and widget counts for one page safely."""
    fields = 0
    try:
        for annot in page.annots() or []:
            annot_types.add(str(annot.type[1]))
        for widget in page.widgets() or []:
            fields += 1
            if str(widget.field_type_string).lower() == "signature":
                annot_types.add("SignatureWidget")
    except (RuntimeError, ValueError, TypeError, AttributeError) as exc:
        warnings.append(f"page_markups:{type(exc).__name__}")
    return fields


def _rect_union_area(rects: list[tuple[float, float, float, float]]) -> float:
    """Compute exact 2D union area of axis-aligned rectangles via X sweep-line."""
    if not rects:
        return 0.0
    xs = sorted({x for r in rects for x in (r[0], r[2])})
    total = 0.0
    for idx in range(len(xs) - 1):
        x0, x1 = xs[idx], xs[idx + 1]
        dx = x1 - x0
        if dx <= 0:
            continue
        ys = sorted((r[1], r[3]) for r in rects if r[0] < x1 and r[2] > x0)
        if not ys:
            continue
        cur_y0, cur_y1 = ys[0]
        covered_y = 0.0
        for y0, y1 in ys[1:]:
            if y0 <= cur_y1:
                cur_y1 = max(cur_y1, y1)
            else:
                covered_y += cur_y1 - cur_y0
                cur_y0, cur_y1 = y0, y1
        covered_y += cur_y1 - cur_y0
        total += dx * covered_y
    return total


def _page_image_coverage(page: pymupdf.Page, warnings: list[str]) -> tuple[float, bool]:
    """Return (union_img_coverage, is_strip_sliced) for one page."""
    pr = page.rect
    page_area = max(float(pr.width * pr.height), 1.0)
    try:
        infos = page.get_image_info(xrefs=True)
    except (RuntimeError, ValueError, TypeError, AttributeError) as exc:
        warnings.append(f"image_info:{type(exc).__name__}")
        return 0.0, False

    clipped: list[tuple[float, float, float, float]] = []
    for info in infos:
        bb = info.get("bbox")
        if not bb:
            continue
        x0, y0 = max(float(bb[0]), float(pr.x0)), max(float(bb[1]), float(pr.y0))
        x1, y1 = min(float(bb[2]), float(pr.x1)), min(float(bb[3]), float(pr.y1))
        if x1 > x0 and y1 > y0:
            clipped.append((x0, y0, x1, y1))

    cov = min(1.0, _rect_union_area(clipped) / page_area)
    if len(clipped) < 4 or cov < 0.60:
        return cov, False

    widths = sorted(round(r[2] - r[0], 1) for r in clipped)
    heights = sorted(round(r[3] - r[1], 1) for r in clipped)
    med_w, med_h = widths[len(widths) // 2], heights[len(heights) // 2]
    same_w = sum(1 for w in widths if abs(w - med_w) < 2.0)
    same_h = sum(1 for h in heights if abs(h - med_h) < 2.0)
    return cov, (same_w >= 4 or same_h >= 4)


def _summarize_pages(
    doc: pymupdf.Document, allow_malformed: bool, warnings: list[str]
) -> dict[str, Any]:
    """Inspect page dimensions, text layer, annotations, fonts, and images."""
    page_count = doc.page_count
    dims: set[tuple[int, int]] = set()
    rotations: set[int] = set()
    annot_types: set[str] = set()
    font_names: set[str] = set()
    sample_chars = 0
    image_count = 0
    field_count = 0
    max_union_cov = 0.0
    any_strip_sliced = False

    limit_pages = min(page_count, 5 if allow_malformed else 10)
    for idx in range(limit_pages):
        page = doc[idx]
        dims.add((round(page.rect.width), round(page.rect.height)))
        rotations.add(int(page.rotation))
        if not allow_malformed and idx < 5:
            chars, imgs = _collect_page_content(page, font_names, warnings)
            sample_chars += chars
            image_count += imgs
            cov, sliced = _page_image_coverage(page, warnings)
            max_union_cov = max(max_union_cov, cov)
            any_strip_sliced = any_strip_sliced or sliced
        field_count += _collect_page_markups(page, annot_types, warnings)

    if page_count > limit_pages and not allow_malformed:
        for idx in range(limit_pages, min(page_count, 20)):
            try:
                field_count += sum(1 for _ in (doc[idx].widgets() or []))
            except (RuntimeError, ValueError, TypeError) as exc:
                warnings.append(f"extra_widgets:{type(exc).__name__}")
                break

    dim_str = ", ".join(f"{w}x{h}pt" for w, h in sorted(dims)[:4])
    if len(dims) > 4:
        dim_str += f" (+{len(dims) - 4} more)"
    is_scanned = image_count > 0 and sample_chars < 30 and (max_union_cov >= 0.70 or len(font_names) == 0)
    return {
        "page_count": page_count,
        "page_dimensions_summary": dim_str or "unknown",
        "rotations": sorted(rotations),
        "sample_chars": sample_chars,
        "has_text_layer": sample_chars > 0,
        "union_img_coverage": round(max_union_cov, 4),
        "is_strip_sliced": any_strip_sliced,
        "is_likely_scanned": is_scanned,
        "annot_types": sorted(annot_types),
        "has_annotations": len(annot_types) > 0,
        "field_count": field_count,
        "font_count": len(font_names),
        "image_count": image_count,
    }


def profile_pdf_direct(path: Path, passwords: list[str], allow_malformed: bool) -> dict[str, Any]:
    """Extract structural and feature telemetry from a single PDF."""
    pymupdf.TOOLS.mupdf_display_errors(False)
    size_bytes = path.stat().st_size
    signals = _detect_raw_signals(path)
    candidates = list(dict.fromkeys(passwords + DEFAULT_PASSWORDS))
    warnings: list[str] = []

    pike_pdf, pike_pw = _open_pikepdf_unlocked(path, candidates, warnings)
    pike_info = _inspect_pikepdf_tree(pike_pdf, signals, warnings)
    if pike_pdf is not None:
        pike_pdf.close()

    base: dict[str, Any] = {
        "size_bytes": size_bytes,
        "size_mb": round(size_bytes / (1024 * 1024), 4),
        "sha256": _sha256_file(path),
        "pdf_version": pike_info["pdf_version"],
        "page_count": 0,
        "page_dimensions_summary": "unknown",
        "rotations": [],
        "is_encrypted": False,
        "unlocked_with": pike_pw,
        "has_text_layer": False,
        "sample_chars": 0,
        "union_img_coverage": 0.0,
        "is_strip_sliced": False,
        "is_likely_scanned": False,
        "has_acroform": pike_info["has_acroform"],
        "field_count": 0,
        "has_xfa": pike_info["has_xfa"],
        "has_annotations": False,
        "annot_types": [],
        "has_outlines_toc": False,
        "toc_count": 0,
        "has_attachments": pike_info["has_attachments"],
        "attachment_count": 0,
        "has_ocg_layers": False,
        "ocg_count": 0,
        "has_signatures": pike_info["has_signatures"],
        "is_tagged": pike_info["is_tagged"],
        "is_linearized": pike_info["is_linearized"],
        "has_javascript": pike_info["has_javascript"],
        "font_count": 0,
        "image_count": 0,
        "parse_status": "ok",
        "warnings": warnings,
    }

    try:
        doc = pymupdf.open(path)
    except (RuntimeError, OSError, ValueError, pymupdf.FileDataError) as exc:
        base["parse_status"] = f"open_error: {type(exc).__name__}"
        return base

    try:
        base["is_encrypted"] = bool(pike_info["has_trailer_encrypt"] or doc.is_encrypted or doc.needs_pass)
        if doc.needs_pass:
            pw = _unlock_pymupdf(doc, candidates, warnings)
            if pw is None:
                base["parse_status"] = "locked_password_unknown"
                return base
            base["unlocked_with"] = pw

        page_info = _summarize_pages(doc, allow_malformed, warnings)
        base.update(page_info)
        base["has_acroform"] = bool(base["has_acroform"] or doc.is_form_pdf or page_info["field_count"] > 0)
        if "SignatureWidget" in page_info["annot_types"]:
            base["has_signatures"] = True

        if not allow_malformed:
            try:
                toc = doc.get_toc(simple=True)
                base["toc_count"] = len(toc)
                base["has_outlines_toc"] = len(toc) > 0
            except (RuntimeError, ValueError, TypeError) as exc:
                warnings.append(f"toc:{type(exc).__name__}")

        try:
            emb_count = doc.embfile_count()
            base["attachment_count"] = emb_count
            base["has_attachments"] = bool(base["has_attachments"] or emb_count > 0)
        except (RuntimeError, ValueError, TypeError) as exc:
            warnings.append(f"embfile:{type(exc).__name__}")

        try:
            ocgs = doc.get_ocgs()
            base["ocg_count"] = len(ocgs)
            base["has_ocg_layers"] = len(ocgs) > 0
        except (RuntimeError, ValueError, TypeError) as exc:
            warnings.append(f"ocg:{type(exc).__name__}")
    except (RuntimeError, ValueError, TypeError, KeyError, AttributeError) as exc:
        base["parse_status"] = f"inspect_error: {type(exc).__name__}"
    finally:
        doc.close()

    return base


def profile_pdf_safe(spec: SampleSpec, path: Path) -> dict[str, Any]:
    """Run inspection in a bounded subprocess for hostile/malformed PDFs."""
    if not spec.allow_malformed:
        data = profile_pdf_direct(path, list(spec.passwords), False)
    else:
        cmd = [sys.executable, str(Path(__file__).resolve()), "--inspect-one", str(path), "--malformed"]
        if spec.passwords:
            cmd.extend(["--passwords", json.dumps(list(spec.passwords))])
        try:
            proc = subprocess.run(cmd, capture_output=True, text=True, timeout=12, check=False)
            if proc.returncode == 0 and proc.stdout.strip():
                data = json.loads(proc.stdout)
            else:
                size_bytes = path.stat().st_size
                data = {
                    "size_bytes": size_bytes,
                    "size_mb": round(size_bytes / (1024 * 1024), 4),
                    "sha256": _sha256_file(path),
                    "parse_status": f"subprocess_error_{proc.returncode}",
                }
        except subprocess.TimeoutExpired:
            size_bytes = path.stat().st_size
            data = {
                "size_bytes": size_bytes,
                "size_mb": round(size_bytes / (1024 * 1024), 4),
                "sha256": _sha256_file(path),
                "parse_status": "timeout_adversarial_guard",
            }

    return {
        "relative_path": f"samples/{spec.category}/{spec.filename}",
        "category": spec.category,
        "filename": spec.filename,
        "source_url": spec.url,
        "description": spec.description,
        "known_passwords": list(spec.passwords),
        "allow_malformed": spec.allow_malformed,
        **data,
    }


def _format_mb(size_mb: float) -> str:
    """Format size in MB cleanly for Markdown tables."""
    return f"{size_mb:.3f} MB" if size_mb < 0.1 else f"{size_mb:.2f} MB"


def _build_feature_coverage(entries: list[dict[str, Any]]) -> list[tuple[str, int]]:
    """Count corpus samples satisfying each major PDF capability/edge case."""
    checks = [
        ("Text layer present", lambda e: e.get("has_text_layer")),
        ("Likely scanned / image-only", lambda e: e.get("is_likely_scanned")),
        ("AcroForm fields", lambda e: e.get("has_acroform")),
        ("XFA dynamic XML forms", lambda e: e.get("has_xfa")),
        ("Annotations & markups", lambda e: e.get("has_annotations")),
        ("Outlines / TOC bookmarks", lambda e: e.get("has_outlines_toc")),
        ("Attachments / Portfolios", lambda e: e.get("has_attachments")),
        ("OCG optional layers", lambda e: e.get("has_ocg_layers")),
        ("Digital signatures", lambda e: e.get("has_signatures")),
        ("Encrypted / password-protected", lambda e: e.get("is_encrypted")),
        ("Tagged / PDF-UA structure", lambda e: e.get("is_tagged")),
        ("Linearized (Fast Web View)", lambda e: e.get("is_linearized")),
        ("Embedded JavaScript", lambda e: e.get("has_javascript")),
        ("Non-zero page rotation", lambda e: any(r != 0 for r in e.get("rotations", []))),
        ("Adversarial / malformed fixture", lambda e: e.get("allow_malformed")),
    ]
    return [(label, sum(1 for e in entries if fn(e))) for label, fn in checks]


def write_catalog_markdown(entries: list[dict[str, Any]]) -> None:
    """Generate human-readable samples/CATALOG.md with MB sizes and links."""
    total_mb = sum(e.get("size_bytes", 0) for e in entries) / (1024 * 1024)
    cat_count = len({e["category"] for e in entries})
    lines = [
        "# ZunPDF Test Sample Corpus Catalog",
        "",
        f"- **Total Samples:** `{len(entries)}` PDFs across `{cat_count}` categories",
        f"- **Total Size:** `{total_mb:.2f} MB`",
        "- **Machine-Readable Ground Truth:** [manifest.json](manifest.json)",
        "",
        "## Feature Coverage Matrix",
        "",
        "| Capability / Edge Case | Sample Count |",
        "|---|---:|",
    ]
    for label, count in _build_feature_coverage(entries):
        lines.append(f"| {label} | {count} |")

    enc_entries = [e for e in entries if e.get("is_encrypted")]
    if enc_entries:
        lines.extend([
            "",
            "## Verified Passwords for Encrypted Samples",
            "",
            "| File | Verified Unlock Password | Candidate Passwords | Status |",
            "|---|---|---|---|",
        ])
        for e in enc_entries:
            pw_disp = "`\"\"` (empty)" if e.get("unlocked_with") == "" else f"`{e.get('unlocked_with')}`"
            cands = ", ".join(f"`{p or '<empty>'}`" for p in e.get("known_passwords", []))
            lines.append(f"| [{e['filename']}]({e['category']}/{e['filename']}) | {pw_disp} | {cands} | {e.get('parse_status')} |")

    by_cat: dict[str, list[dict[str, Any]]] = {}
    for e in entries:
        by_cat.setdefault(e["category"], []).append(e)

    for cat, items in by_cat.items():
        cat_mb = sum(i.get("size_bytes", 0) for i in items) / (1024 * 1024)
        lines.extend([
            "",
            f"## `{cat}` ({len(items)} files, {cat_mb:.2f} MB)",
            "",
            "| File | Size | Pages | Ver | Features | Notes |",
            "|---|---:|---:|---|---|---|",
        ])
        for i in items:
            flags = []
            if i.get("is_likely_scanned"):
                flags.append("scan")
            if i.get("has_acroform"):
                flags.append(f"form({i.get('field_count', 0)})")
            if i.get("has_xfa"):
                flags.append("XFA")
            if i.get("has_annotations"):
                flags.append("annot")
            if i.get("has_outlines_toc"):
                flags.append(f"toc({i.get('toc_count', 0)})")
            if i.get("has_attachments"):
                flags.append("attach")
            if i.get("has_ocg_layers"):
                flags.append(f"OCG({i.get('ocg_count', 0)})")
            if i.get("has_signatures"):
                flags.append("sig")
            if i.get("is_encrypted"):
                flags.append("enc")
            if i.get("is_tagged"):
                flags.append("tagged")
            if i.get("has_javascript"):
                flags.append("JS")
            flag_str = ", ".join(flags) if flags else i.get("parse_status", "ok")
            ver = i.get("pdf_version") or "-"
            pages = i.get("page_count", 0)
            link = f"[{i['filename']}]({cat}/{i['filename']})"
            lines.append(f"| {link} | {_format_mb(i.get('size_mb', 0.0))} | {pages} | {ver} | {flag_str} | {i['description']} |")

    CATALOG_PATH.write_text("\n".join(lines) + "\n", encoding="utf-8")


def main() -> int:
    """CLI entrypoint for downloading and profiling all sample PDFs."""
    parser = argparse.ArgumentParser(description="Fetch and profile ZunPDF sample corpus.")
    parser.add_argument("--inspect-one", type=Path, help="Internal: inspect single PDF safely.")
    parser.add_argument("--passwords", type=str, default="[]", help="JSON list of candidate passwords.")
    parser.add_argument("--malformed", action="store_true", help="Skip deep traversal on hostile files.")
    args = parser.parse_args()

    if args.inspect_one is not None:
        result = profile_pdf_direct(args.inspect_one, json.loads(args.passwords), args.malformed)
        print(json.dumps(result, ensure_ascii=False))
        return 0

    SAMPLES_DIR.mkdir(parents=True, exist_ok=True)
    timeout = httpx.Timeout(30.0, read=120.0)
    headers = {"User-Agent": USER_AGENT}
    results: list[dict[str, Any]] = []

    with (
        httpx.Client(headers=headers, timeout=timeout, follow_redirects=True) as client,
        ThreadPoolExecutor(max_workers=8) as pool,
    ):
        futures = {pool.submit(_download_one, spec, client): spec for spec in SAMPLE_REGISTRY}
        for fut in as_completed(futures):
            results.append(fut.result())

    failed = [r for r in results if r["status"] == "failed"]
    if failed:
        for f in failed:
            print(f"FAILED: {f['spec'].category}/{f['spec'].filename} -> {f['error']}", file=sys.stderr)
        return 1

    path_map = {(r["spec"].category, r["spec"].filename): r["path"] for r in results}
    all_specs: list[SampleSpec] = list(SAMPLE_REGISTRY)
    user_dir = SAMPLES_DIR / "13-real-world-user-corpus"
    if user_dir.exists():
        for local_pdf in sorted(user_dir.glob("*.pdf")):
            spec = SampleSpec(
                "13-real-world-user-corpus",
                local_pdf.name,
                "local://user-corpus",
                "Real-world user-supplied PDF stress sample",
            )
            all_specs.append(spec)
            path_map[(spec.category, spec.filename)] = local_pdf

    manifest_entries: list[dict[str, Any]] = []
    for spec in all_specs:
        entry = profile_pdf_safe(spec, path_map[(spec.category, spec.filename)])
        manifest_entries.append(entry)

    manifest_entries.sort(key=lambda x: (x["category"], x["filename"]))
    MANIFEST_PATH.write_text(json.dumps(manifest_entries, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    write_catalog_markdown(manifest_entries)

    total_mb = sum(e.get("size_bytes", 0) for e in manifest_entries) / (1024 * 1024)
    cached = sum(1 for r in results if r["status"] == "cached")
    downloaded = sum(1 for r in results if r["status"] == "downloaded")
    print(f"Corpus ready: {len(manifest_entries)} PDFs ({total_mb:.2f} MB) | downloaded={downloaded}, cached={cached}, failed=0")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
