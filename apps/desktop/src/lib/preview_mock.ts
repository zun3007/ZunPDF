import type {
  DocMutationStatus,
  EditMutationPayload,
  EditableTextBlock,
  FormFieldInfo,
  OcgLayer,
  OpenDocumentPayload,
  PageMetrics,
  PdfLinkRegion,
  PdfRect,
  PrintOptions,
  SearchDocumentResponse,
  SearchMatch,
  TextEditCommit,
  TextSpan,
} from './types';

interface PreviewDocModel {
  payload: OpenDocumentPayload;
  spansByPage: TextSpan[][];
  undoStack: TextSpan[][][];
  redoStack: TextSpan[][][];
  isDirty: boolean;
}

const previewDocs = new Map<number, PreviewDocModel>();
let nextPreviewDocId = 1000;

function makePageMetrics(
  count: number,
  widthPt: number,
  heightPt: number,
  stripSliced: boolean,
): PageMetrics[] {
  return Array.from({ length: count }, (_, idx) => ({
    page_index: idx,
    media_box: { left: 0, bottom: 0, right: widthPt, top: heightPt },
    crop_box: { left: 0, bottom: 0, right: widthPt, top: heightPt },
    rotation: 'Deg0',
    user_unit: 1,
    union_img_coverage: stripSliced ? 0.964 : 0.04,
    is_strip_sliced: stripSliced,
  }));
}

function buildContractPreview(path: string): PreviewDocModel {
  const docId = ++nextPreviewDocId;
  const rawSpans = [
    {
      text: 'CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM',
      rect: { left: 120, bottom: 760, right: 475, top: 778 },
    },
    {
      text: 'HỢP ĐỒNG DỊCH VỤ VĂN PHÒNG 2026',
      rect: { left: 135, bottom: 710, right: 460, top: 730 },
    },
    { text: 'STT', rect: { left: 60, bottom: 560, right: 95, top: 576 } },
    { text: 'Hạng mục công việc', rect: { left: 115, bottom: 560, right: 270, top: 576 } },
    { text: 'Số lượng', rect: { left: 325, bottom: 560, right: 390, top: 576 } },
    { text: 'Thành tiền (VNĐ)', rect: { left: 430, bottom: 560, right: 540, top: 576 } },
    { text: '1', rect: { left: 60, bottom: 530, right: 85, top: 545 } },
    { text: 'Giấy in A4 Double A 80gsm', rect: { left: 115, bottom: 530, right: 290, top: 545 } },
    { text: '20 thùng', rect: { left: 325, bottom: 530, right: 395, top: 545 } },
    { text: '14.500.000', rect: { left: 430, bottom: 530, right: 520, top: 545 } },
    { text: '2', rect: { left: 60, bottom: 502, right: 85, top: 517 } },
    { text: 'Bảo trì hệ thống PCCC tầng 3', rect: { left: 115, bottom: 502, right: 300, top: 517 } },
    { text: '1 gói', rect: { left: 325, bottom: 502, right: 380, top: 517 } },
    { text: '8.200.000', rect: { left: 430, bottom: 502, right: 520, top: 517 } },
  ];
  const spansP0: TextSpan[] = rawSpans.map((s) => {
    const chars = Array.from(s.text);
    const step = (s.rect.right - s.rect.left) / Math.max(1, chars.length);
    const char_boxes: PdfRect[] = chars.map((_, idx) => ({
      left: Number((s.rect.left + idx * step).toFixed(2)),
      bottom: s.rect.bottom,
      right: Number((s.rect.left + (idx + 1) * step).toFixed(2)),
      top: s.rect.top,
    }));
    return {
      ...s,
      font_size_pt: Number((s.rect.top - s.rect.bottom).toFixed(1)),
      angle_deg: 0,
      char_boxes,
    };
  });
  return {
    payload: {
      doc_id: docId,
      title: 'Hợp đồng Dịch vụ Văn phòng 2026.pdf',
      path,
      page_count: 4,
      metrics: makePageMetrics(4, 595, 842, false),
      toc: [
        { title: 'Điều 1. Phạm vi dịch vụ & Bảng giá', level: 0, page_index: 0 },
        { title: 'Điều 2. Thời hạn bàn giao & Nghiệm thu', level: 0, page_index: 1 },
        { title: 'Điều 3. Điều khoản thanh toán & Bảo mật', level: 0, page_index: 2 },
        { title: 'Phụ lục chữ ký đại diện', level: 0, page_index: 3 },
      ],
      layers: [],
      encryption: {
        is_encrypted: false,
        version: null,
        revision: null,
        has_eff_filter: false,
        unlocked_with_empty_password: false,
      },
      signatures: [],
      attachments: [],
      file_size_mb: 1.42,
    },
    spansByPage: [spansP0, [], [], []],
    undoStack: [],
    redoStack: [],
    isDirty: false,
  };
}

function buildCadPreview(path: string): PreviewDocModel {
  const docId = ++nextPreviewDocId;
  return {
    payload: {
      doc_id: docId,
      title: 'Bản vẽ PCCC A3 — PHARMEDIC.pdf',
      path,
      page_count: 3,
      metrics: makePageMetrics(3, 1191, 842, true),
      toc: [
        { title: 'MB-01: Mặt bằng chữa cháy vách tường Tầng 1', level: 0, page_index: 0 },
        { title: 'MB-02: Mặt bằng đầu phun Sprinkler Tầng 2', level: 0, page_index: 1 },
        { title: 'SD-03: Sơ đồ nguyên lý bơm PCCC & Chữ ký', level: 0, page_index: 2 },
      ],
      layers: [
        { object_id: [14, 0], name: 'Kiến trúc tường & cửa', visible: true, locked: false },
        {
          object_id: [17, 0],
          name: 'Tuyến ống PCCC & Bình chữa cháy (Đỏ)',
          visible: true,
          locked: false,
        },
        { object_id: [21, 0], name: 'Kích thước & Ghi chú A3', visible: true, locked: false },
      ],
      encryption: {
        is_encrypted: false,
        version: null,
        revision: null,
        has_eff_filter: false,
        unlocked_with_empty_password: false,
      },
      signatures: [],
      attachments: [],
      file_size_mb: 36.53,
    },
    spansByPage: [[], [], []],
    undoStack: [],
    redoStack: [],
    isDirty: false,
  };
}

function renderContractCanvas(
  ctx: CanvasRenderingContext2D,
  w: number,
  pageIndex: number,
): void {
  const s = w / 595;
  ctx.save();
  ctx.scale(s, s);
  ctx.fillStyle = '#FFFFFF';
  ctx.fillRect(0, 0, 595, 842);

  ctx.save();
  ctx.textAlign = 'center';
  ctx.fillStyle = '#1B1D1E';
  ctx.font = '600 13px "Be Vietnam Pro", sans-serif';
  ctx.fillText('CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM', 297.5, 72);
  ctx.font = '400 11px "Be Vietnam Pro", sans-serif';
  ctx.fillStyle = '#5A6065';
  ctx.fillText('Độc lập - Tự do - Hạnh phúc', 297.5, 92);

  ctx.fillStyle = '#0F6E6E';
  ctx.fillRect(215, 102, 165, 2);

  ctx.fillStyle = '#1B1D1E';
  ctx.font = '700 16px "Be Vietnam Pro", sans-serif';
  ctx.fillText('HỢP ĐỒNG DỊCH VỤ VĂN PHÒNG 2026', 297.5, 134);
  ctx.restore();

  ctx.font = '400 11.5px "Be Vietnam Pro", sans-serif';
  ctx.fillStyle = '#2A2E31';
  const lines = [
    `Trang ${pageIndex + 1} / 4 — Mã hồ sơ: HĐ-2026/VP-018`,
    'Bên A: Công ty Cổ phần Dược phẩm Trung Ương · Đại diện: Nguyễn Văn An',
    'Hai bên thống nhất phạm vi cung cấp vật tư văn phòng & bảo trì thiết bị định kỳ:',
  ];
  lines.forEach((line, i) => ctx.fillText(line, 56, 178 + i * 22));

  const tableTop = 260;
  ctx.strokeStyle = '#C9C4B8';
  ctx.lineWidth = 1;
  ctx.fillStyle = '#F3F1EB';
  ctx.fillRect(56, tableTop, 483, 30);
  ctx.strokeRect(56, tableTop, 483, 120);
  [98, 315, 415].forEach((x) => {
    ctx.beginPath();
    ctx.moveTo(x, tableTop);
    ctx.lineTo(x, tableTop + 120);
    ctx.stroke();
  });
  [30, 60, 90].forEach((dy) => {
    ctx.beginPath();
    ctx.moveTo(56, tableTop + dy);
    ctx.lineTo(539, tableTop + dy);
    ctx.stroke();
  });

  ctx.fillStyle = '#1B1D1E';
  ctx.font = '600 11px "Be Vietnam Pro", sans-serif';
  ctx.fillText('STT', 66, tableTop + 19);
  ctx.fillText('Hạng mục công việc', 112, tableTop + 19);
  ctx.fillText('Số lượng', 328, tableTop + 19);
  ctx.fillText('Thành tiền (VNĐ)', 430, tableTop + 19);

  ctx.font = '400 11px "Be Vietnam Pro", sans-serif';
  const rows = [
    ['1', 'Giấy in A4 Double A 80gsm', '20 thùng', '14.500.000'],
    ['2', 'Bảo trì hệ thống PCCC tầng 3', '1 gói', '8.200.000'],
    ['3', 'Mực in laser chính hãng', '6 hộp', '4.800.000'],
  ];
  rows.forEach((r, idx) => {
    const y = tableTop + 49 + idx * 30;
    ctx.fillText(r[0], 70, y);
    ctx.fillText(r[1], 112, y);
    ctx.fillText(r[2], 328, y);
    ctx.fillText(r[3], 448, y);
  });

  ctx.fillStyle = '#5A6065';
  ctx.font = '400 10px "Be Vietnam Pro", sans-serif';
  ctx.fillText('Ghi chú: Bôi chọn vùng chữ bất kỳ để sao chép thẳng bảng sang Excel.', 56, 418);
  ctx.fillText(`Trang ${pageIndex + 1}`, 280, 804);
  ctx.restore();
}

function renderCadCanvas(
  ctx: CanvasRenderingContext2D,
  w: number,
  pageIndex: number,
  layers: OcgLayer[],
): void {
  const s = w / 1191;
  ctx.save();
  ctx.scale(s, s);
  ctx.fillStyle = '#FFFFFF';
  ctx.fillRect(0, 0, 1191, 842);

  ctx.strokeStyle = '#1B1D1E';
  ctx.lineWidth = 2;
  ctx.strokeRect(28, 28, 1135, 786);

  const showArch = layers[0]?.visible ?? true;
  const showFire = layers[1]?.visible ?? true;
  const showNotes = layers[2]?.visible ?? true;

  if (showArch) {
    ctx.strokeStyle = '#2B3035';
    ctx.lineWidth = 3;
    ctx.strokeRect(90, 90, 740, 560);
    ctx.strokeRect(90, 90, 340, 260);
    ctx.strokeRect(430, 350, 400, 300);
    ctx.lineWidth = 1.2;
    ctx.strokeStyle = '#8B9299';
    for (let x = 130; x < 810; x += 60) {
      ctx.beginPath();
      ctx.moveTo(x, 90);
      ctx.lineTo(x, 650);
      ctx.stroke();
    }
  }

  if (showFire) {
    ctx.strokeStyle = '#D92D20';
    ctx.fillStyle = '#D92D20';
    ctx.lineWidth = 3.2;
    ctx.beginPath();
    ctx.moveTo(140, 160);
    ctx.lineTo(760, 160);
    ctx.lineTo(760, 580);
    ctx.stroke();
    [180, 360, 560, 740].forEach((cx) => {
      ctx.beginPath();
      ctx.arc(cx, 160, 10, 0, Math.PI * 2);
      ctx.fill();
    });
    ctx.font = '700 14px "Be Vietnam Pro", sans-serif';
    ctx.fillText('TỦ BƠM PCCC + HỌNG NƯỚC D50', 460, 140);
  }

  if (showNotes) {
    ctx.strokeStyle = '#1B1D1E';
    ctx.fillStyle = '#1B1D1E';
    ctx.lineWidth = 1.5;
    ctx.strokeRect(860, 560, 285, 235);
    ctx.font = '700 16px "Be Vietnam Pro", sans-serif';
    ctx.fillText('PHARMEDIC — BẢN VẼ PCCC A3', 878, 600);
    ctx.font = '400 13px "Be Vietnam Pro", sans-serif';
    ctx.fillText(`Bản số: MB-0${pageIndex + 1} · Tỷ lệ 1:100`, 878, 634);
    ctx.fillText('Đạt thẩm duyệt PCCC', 878, 668);

    ctx.strokeStyle = '#1D4ED8';
    ctx.fillStyle = '#1D4ED8';
    ctx.font = 'italic 16px "Be Vietnam Pro", sans-serif';
    ctx.fillText('Ký xác nhận: Trần Minh Đức', 882, 745);
  }
  ctx.restore();
}

export function previewOpenDocument(path: string): OpenDocumentPayload {
  const model =
    path.includes('cad') || path.includes('pharmedic')
      ? buildCadPreview(path)
      : buildContractPreview(path);
  previewDocs.set(model.payload.doc_id, model);
  return structuredClone(model.payload);
}

export function previewCloseDocument(docId: number): void {
  previewDocs.delete(docId);
}

export async function previewRenderPageBitmap(
  docId: number,
  pageIndex: number,
  dpi: number,
): Promise<{ bitmap: ImageBitmap; width: number; height: number }> {
  const model = previewDocs.get(docId);
  const metric = model?.payload.metrics[pageIndex];
  const wPt = metric ? metric.media_box.right - metric.media_box.left : 595;
  const hPt = metric ? metric.media_box.top - metric.media_box.bottom : 842;
  const scale = dpi / 72;
  const w = Math.max(120, Math.round(wPt * scale));
  const h = Math.max(120, Math.round(hPt * scale));

  const canvas = document.createElement('canvas');
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext('2d');
  if (ctx) {
    if (model && model.payload.layers.length > 0) {
      renderCadCanvas(ctx, w, pageIndex, model.payload.layers);
    } else {
      renderContractCanvas(ctx, w, pageIndex);
    }
  }
  const imgData = ctx?.getImageData(0, 0, w, h) ?? new ImageData(w, h);
  const bitmap = await createImageBitmap(imgData);
  return { bitmap, width: w, height: h };
}

export function previewTextSpans(docId: number, pageIndex: number): TextSpan[] {
  return previewDocs.get(docId)?.spansByPage[pageIndex] ?? [];
}

export function previewSearch(docId: number, query: string): SearchMatch[] {
  const q = query.trim().toLowerCase();
  if (!q) return [];
  const doc = previewDocs.get(docId);
  if (!doc) return [];
  const hits: SearchMatch[] = [];
  doc.spansByPage.forEach((spans, pageIndex) => {
    for (const s of spans) {
      if (s.text.toLowerCase().includes(q)) {
        hits.push({ page_index: pageIndex, snippet: s.text, rects: [s.rect] });
      }
    }
  });
  return hits;
}

export function previewToggleLayer(
  docId: number,
  objNum: number,
  objGen: number,
  visible: boolean,
): OcgLayer[] {
  const doc = previewDocs.get(docId);
  if (!doc) return [];
  doc.payload.layers = doc.payload.layers.map((layer) =>
    layer.object_id[0] === objNum && layer.object_id[1] === objGen
      ? { ...layer, visible }
      : layer,
  );
  return structuredClone(doc.payload.layers);
}

export function previewPrintCount(options: PrintOptions): number {
  return Math.max(1, options.copies);
}

function previewStatus(model: PreviewDocModel): DocMutationStatus {
  return {
    is_dirty: model.isDirty,
    can_undo: model.undoStack.length > 0,
    can_redo: model.redoStack.length > 0,
    page_count: model.payload.page_count,
  };
}

function previewPayload(model: PreviewDocModel): EditMutationPayload {
  return { status: previewStatus(model), metrics: structuredClone(model.payload.metrics) };
}

function stripDiacritics(text: string): string {
  return text.normalize('NFD').replace(/\p{M}/gu, '').replace(/đ/g, 'd').replace(/Đ/g, 'D');
}

export function previewSearchV2(
  docId: number,
  query: string,
  matchCase = false,
  matchDiacritics = true,
): SearchDocumentResponse {
  const doc = previewDocs.get(docId);
  const rawQ = query.trim();
  if (!doc || !rawQ) {
    return { matches: [], truncated: false, total_doc_chars: 0, unicode_map_error_ratio: 0, has_legacy_encoding: false };
  }
  const norm = (s: string) => {
    const folded = matchDiacritics ? s : stripDiacritics(s);
    return matchCase ? folded : folded.toLowerCase();
  };
  const q = norm(rawQ);
  const matches: SearchMatch[] = [];
  let totalChars = 0;
  doc.spansByPage.forEach((spans, pageIndex) => {
    for (const s of spans) {
      totalChars += s.text.length;
      if (norm(s.text).includes(q)) {
        matches.push({ page_index: pageIndex, snippet: s.text, rects: [s.rect] });
      }
    }
  });
  return { matches, truncated: false, total_doc_chars: totalChars, unicode_map_error_ratio: 0, has_legacy_encoding: false };
}

export function previewPageLinks(_docId: number, pageIndex: number): PdfLinkRegion[] {
  if (pageIndex !== 0) return [];
  return [
    { rect: { left: 135, bottom: 710, right: 460, top: 730 }, dest_page: 1, uri: null },
  ];
}

export function previewInspectEditableBlocks(docId: number, pageIndex: number): EditableTextBlock[] {
  const doc = previewDocs.get(docId);
  const spans = doc?.spansByPage[pageIndex] ?? [];
  const box = doc?.payload.metrics[pageIndex]?.media_box ?? { left: 0, bottom: 0, right: 595, top: 842 };
  return spans.map((s, idx) => ({
    block_id: `p${pageIndex}_vec_${idx}`,
    page_index: pageIndex,
    rect: s.rect,
    max_right_pt: box.right - 24,
    max_bottom_pt: box.bottom + 24,
    text: s.text,
    font_family: 'Arial',
    font_size_pt: s.font_size_pt || 12,
    line_height_pt: Math.max(14, (s.rect.top - s.rect.bottom) * 1.15),
    is_bold: idx < 2,
    is_italic: false,
    is_serif: false,
    is_monospace: false,
    text_color_rgb: [24, 24, 28],
    sampled_bg_rgb: [255, 255, 255],
    angle_deg: s.angle_deg,
    backdrop: 'VectorDigital',
    source_object_indices: [idx],
  }));
}

export function previewApplyInlineTextEdit(docId: number, commit: TextEditCommit): EditMutationPayload {
  const doc = previewDocs.get(docId);
  if (!doc) throw new Error('Preview document not found');
  doc.undoStack.push(structuredClone(doc.spansByPage));
  doc.redoStack = [];
  const spans = doc.spansByPage[commit.page_index] ?? [];
  const idx = commit.source_object_indices[0];
  if (idx !== undefined && spans[idx]) {
    spans[idx] = { ...spans[idx], text: commit.new_text, font_size_pt: commit.font_size_pt };
  } else {
    spans.push({
      text: commit.new_text,
      rect: commit.orig_rect,
      font_size_pt: commit.font_size_pt,
      angle_deg: 0,
    });
    doc.spansByPage[commit.page_index] = spans;
  }
  doc.isDirty = true;
  return previewPayload(doc);
}

export function previewStageMutation(docId: number): EditMutationPayload {
  const doc = previewDocs.get(docId);
  if (!doc) throw new Error('Preview document not found');
  doc.undoStack.push(structuredClone(doc.spansByPage));
  doc.redoStack = [];
  doc.isDirty = true;
  return previewPayload(doc);
}

export function previewUndoDocument(docId: number): EditMutationPayload {
  const doc = previewDocs.get(docId);
  if (!doc) throw new Error('Preview document not found');
  const prev = doc.undoStack.pop();
  if (prev) {
    doc.redoStack.push(structuredClone(doc.spansByPage));
    doc.spansByPage = prev;
    doc.isDirty = doc.undoStack.length > 0;
  }
  return previewPayload(doc);
}

export function previewRedoDocument(docId: number): EditMutationPayload {
  const doc = previewDocs.get(docId);
  if (!doc) throw new Error('Preview document not found');
  const next = doc.redoStack.pop();
  if (next) {
    doc.undoStack.push(structuredClone(doc.spansByPage));
    doc.spansByPage = next;
    doc.isDirty = true;
  }
  return previewPayload(doc);
}

export function previewSaveDocument(docId: number): DocMutationStatus {
  const doc = previewDocs.get(docId);
  if (!doc) throw new Error('Preview document not found');
  doc.isDirty = false;
  return previewStatus(doc);
}

export function previewListDocFormFields(docId: number): FormFieldInfo[] {
  const doc = previewDocs.get(docId);
  if (!doc || doc.payload.layers.length > 0) return [];
  return [
    {
      name: 'DaiDienBenA',
      kind: 'Text',
      page_index: 0,
      rect: [120, 420, 380, 444],
      value: 'Nguyễn Văn An',
      options: [],
      checked: false,
      read_only: false,
    },
    {
      name: 'DaNghiemThu',
      kind: 'Checkbox',
      page_index: 0,
      rect: [120, 380, 140, 400],
      value: 'Yes',
      options: [],
      checked: true,
      read_only: false,
    },
  ];
}
