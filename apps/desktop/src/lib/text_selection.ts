import { effectiveBox, nativeRotationDeg, normalizedBoxToPdfRect } from './viewport_math';
import type { DocumentTabState, PdfRect, TextSpan } from './types';

export interface TextPoint {
  spanIdx: number;
  charIdx: number;
}

export interface TextSelectionRange {
  start: TextPoint;
  end: TextPoint;
}

export interface DocTextPoint extends TextPoint {
  pageIndex: number;
}

export interface DocTextSelection {
  start: DocTextPoint;
  end: DocTextPoint;
}

export interface TableGridSelection {
  pageIndex: number;
  tableId: number;
  r0: number;
  r1: number;
  c0: number;
  c1: number;
  cellRects: PdfRect[];
  tsv: string;
  text: string;
  unionRect: PdfRect;
}

export interface MarqueeSelection {
  pageIndex: number;
  rect: PdfRect;
  lineRects: PdfRect[];
  text: string;
}

export interface DocSelectionPageRectItem {
  pageIndex: number;
  text: string;
  rect: PdfRect;
  lineRects: PdfRect[];
}

const WORD_CHAR_RE = /[\p{L}\p{N}]/u;

export function clientToPdfPoint(
  clientX: number,
  clientY: number,
  hostRect: DOMRect,
  box: PdfRect,
  totalRot: number,
): { x: number; y: number } {
  const fx = Math.max(0, Math.min(1, (clientX - hostRect.left) / Math.max(1, hostRect.width)));
  const fy = Math.max(0, Math.min(1, (clientY - hostRect.top) / Math.max(1, hostRect.height)));
  const pt = normalizedBoxToPdfRect({ left: fx, top: fy, right: fx, bottom: fy }, box, totalRot);
  return { x: pt.left, y: pt.top };
}

export function spanCharBoxes(span: TextSpan): PdfRect[] {
  const chars = Array.from(span.text);
  const count = chars.length;
  if (count === 0) return [];
  const raw = span.char_boxes;
  if (raw && raw.length >= count) {
    return raw.slice(0, count);
  }
  const boxes: PdfRect[] = [];
  if (raw && raw.length > 0) {
    for (let i = 0; i < raw.length; i += 1) {
      boxes.push(raw[i]);
    }
    const last = raw[raw.length - 1];
    const rem = count - raw.length;
    const step = Math.max(0.5, (span.rect.right - last.right) / Math.max(1, rem));
    for (let i = 0; i < rem; i += 1) {
      boxes.push({
        left: last.right + i * step,
        bottom: span.rect.bottom,
        right: last.right + (i + 1) * step,
        top: span.rect.top,
      });
    }
    return boxes;
  }
  const step = Math.max(0.2, (span.rect.right - span.rect.left) / count);
  for (let i = 0; i < count; i += 1) {
    boxes.push({
      left: span.rect.left + i * step,
      bottom: span.rect.bottom,
      right: span.rect.left + (i + 1) * step,
      top: span.rect.top,
    });
  }
  return boxes;
}

function findBestSpanIndex(spans: TextSpan[], x: number, y: number): number {
  let hitIdx = -1;
  let hitDist = Number.POSITIVE_INFINITY;
  for (let i = 0; i < spans.length; i += 1) {
    const r = spans[i].rect;
    if (x >= r.left - 2 && x <= r.right + 2 && y >= r.bottom - 2 && y <= r.top + 2) {
      const cx = (r.left + r.right) * 0.5;
      const cy = (r.bottom + r.top) * 0.5;
      const d = Math.hypot(x - cx, y - cy);
      if (d < hitDist) {
        hitDist = d;
        hitIdx = i;
      }
    }
  }
  if (hitIdx >= 0) return hitIdx;

  let bestIdx = 0;
  let bestScore = Number.POSITIVE_INFINITY;
  for (let i = 0; i < spans.length; i += 1) {
    const s = spans[i];
    const r = s.rect;
    const vertical = Math.abs((s.angle_deg || 0) % 180) > 45;
    const dx = Math.max(0, r.left - x, x - r.right);
    const dy = Math.max(0, r.bottom - y, y - r.top);
    const along = vertical ? dy : dx;
    const rawCross = vertical ? dx : dy;
    const cross = rawCross <= 1.5 ? 0 : rawCross;
    const score = cross * 16 + along;
    if (score < bestScore) {
      bestScore = score;
      bestIdx = i;
    }
  }
  return bestIdx;
}

export function hitTestTextPoint(
  spans: TextSpan[],
  pdfPt: { x: number; y: number },
): TextPoint | null {
  if (spans.length === 0) return null;
  const spanIdx = findBestSpanIndex(spans, pdfPt.x, pdfPt.y);
  const span = spans[spanIdx];
  const boxes = spanCharBoxes(span);
  if (boxes.length === 0) return { spanIdx, charIdx: 0 };

  const first = boxes[0];
  const last = boxes[boxes.length - 1];
  let vx = (last.left + last.right) * 0.5 - (first.left + first.right) * 0.5;
  let vy = (last.bottom + last.top) * 0.5 - (first.bottom + first.top) * 0.5;
  if (Math.hypot(vx, vy) < 0.01) {
    vx = 1;
    vy = 0;
  }

  for (let i = 0; i < boxes.length; i += 1) {
    const midX = (boxes[i].left + boxes[i].right) * 0.5;
    const midY = (boxes[i].bottom + boxes[i].top) * 0.5;
    const proj = (pdfPt.x - midX) * vx + (pdfPt.y - midY) * vy;
    if (proj < 0) {
      return { spanIdx, charIdx: i };
    }
  }
  return { spanIdx, charIdx: boxes.length };
}

export function compareTextPoints(a: TextPoint, b: TextPoint): number {
  if (a.spanIdx !== b.spanIdx) return a.spanIdx - b.spanIdx;
  return a.charIdx - b.charIdx;
}

export function normalizeRange(range: TextSelectionRange): TextSelectionRange {
  return compareTextPoints(range.start, range.end) <= 0
    ? range
    : { start: range.end, end: range.start };
}

export function isEmptySelection(range: TextSelectionRange | null): boolean {
  return range === null || compareTextPoints(range.start, range.end) === 0;
}

export function wordRangeAt(spans: TextSpan[], point: TextPoint): TextSelectionRange | null {
  const span = spans[point.spanIdx];
  if (!span) return null;
  const chars = Array.from(span.text);
  if (chars.length === 0) return null;
  let idx = Math.min(Math.max(0, point.charIdx), chars.length - 1);
  if (!WORD_CHAR_RE.test(chars[idx]) && point.charIdx > 0 && WORD_CHAR_RE.test(chars[point.charIdx - 1])) {
    idx = point.charIdx - 1;
  }
  if (!WORD_CHAR_RE.test(chars[idx])) {
    return {
      start: { spanIdx: point.spanIdx, charIdx: idx },
      end: { spanIdx: point.spanIdx, charIdx: idx + 1 },
    };
  }
  let lo = idx;
  let hi = idx + 1;
  while (lo > 0 && WORD_CHAR_RE.test(chars[lo - 1])) lo -= 1;
  while (hi < chars.length && WORD_CHAR_RE.test(chars[hi])) hi += 1;
  return {
    start: { spanIdx: point.spanIdx, charIdx: lo },
    end: { spanIdx: point.spanIdx, charIdx: hi },
  };
}

export function lineRangeAt(spans: TextSpan[], point: TextPoint): TextSelectionRange | null {
  const ref = spans[point.spanIdx];
  if (!ref) return null;
  const vertical = Math.abs((ref.angle_deg || 0) % 180) > 45;
  const crossMid = (r: PdfRect) => (vertical ? (r.left + r.right) * 0.5 : (r.bottom + r.top) * 0.5);
  const refCross = crossMid(ref.rect);
  const tol = Math.max(4, (vertical ? ref.rect.right - ref.rect.left : ref.rect.top - ref.rect.bottom) * 0.55);

  let firstIdx = point.spanIdx;
  while (firstIdx > 0) {
    if (Math.abs(crossMid(spans[firstIdx - 1].rect) - refCross) > tol) break;
    firstIdx -= 1;
  }
  let lastIdx = point.spanIdx;
  while (lastIdx + 1 < spans.length) {
    if (Math.abs(crossMid(spans[lastIdx + 1].rect) - refCross) > tol) break;
    lastIdx += 1;
  }
  return {
    start: { spanIdx: firstIdx, charIdx: 0 },
    end: { spanIdx: lastIdx, charIdx: Array.from(spans[lastIdx].text).length },
  };
}

export function selectAllRange(spans: TextSpan[]): TextSelectionRange | null {
  if (spans.length === 0) return null;
  const lastIdx = spans.length - 1;
  return {
    start: { spanIdx: 0, charIdx: 0 },
    end: { spanIdx: lastIdx, charIdx: Array.from(spans[lastIdx].text).length },
  };
}

export function extractSelectedText(spans: TextSpan[], range: TextSelectionRange): string {
  const norm = normalizeRange(range);
  const parts: string[] = [];
  let prevRect: PdfRect | null = null;
  let prevText = '';

  for (let sIdx = norm.start.spanIdx; sIdx <= norm.end.spanIdx; sIdx += 1) {
    const span = spans[sIdx];
    if (!span) continue;
    const chars = Array.from(span.text);
    const lo = sIdx === norm.start.spanIdx ? Math.max(0, norm.start.charIdx) : 0;
    const hi = sIdx === norm.end.spanIdx ? Math.min(chars.length, norm.end.charIdx) : chars.length;
    if (hi <= lo) continue;
    const segment = chars.slice(lo, hi).join('');
    if (!segment) continue;

    if (prevRect) {
      const vertical = Math.abs((span.angle_deg || 0) % 180) > 45;
      const prevCross = vertical ? (prevRect.left + prevRect.right) * 0.5 : (prevRect.bottom + prevRect.top) * 0.5;
      const curCross = vertical ? (span.rect.left + span.rect.right) * 0.5 : (span.rect.bottom + span.rect.top) * 0.5;
      const lineH = Math.max(4, vertical ? span.rect.right - span.rect.left : span.rect.top - span.rect.bottom);
      if (Math.abs(prevCross - curCross) > lineH * 0.55) {
        parts.push('\n');
      } else {
        const gap = vertical ? Math.abs(span.rect.bottom - prevRect.top) : span.rect.left - prevRect.right;
        const needsSpace =
          gap > Math.max(1.2, (span.font_size_pt || 12) * 0.18) &&
          !/\s$/.test(prevText) &&
          !/^\s/.test(segment);
        if (needsSpace) parts.push(' ');
      }
    }
    parts.push(segment);
    prevRect = span.rect;
    prevText = segment;
  }
  return parts.join('');
}

function unionRectPair(a: PdfRect, b: PdfRect): PdfRect {
  return {
    left: Math.min(a.left, b.left),
    bottom: Math.min(a.bottom, b.bottom),
    right: Math.max(a.right, b.right),
    top: Math.max(a.top, b.top),
  };
}

export function computeSelectionRects(spans: TextSpan[], range: TextSelectionRange): PdfRect[] {
  const norm = normalizeRange(range);
  const rawRects: Array<{ rect: PdfRect; span: TextSpan }> = [];

  for (let sIdx = norm.start.spanIdx; sIdx <= norm.end.spanIdx; sIdx += 1) {
    const span = spans[sIdx];
    if (!span) continue;
    const boxes = spanCharBoxes(span);
    if (boxes.length === 0) continue;
    const lo = sIdx === norm.start.spanIdx ? Math.max(0, norm.start.charIdx) : 0;
    const hi = sIdx === norm.end.spanIdx ? Math.min(boxes.length, norm.end.charIdx) : boxes.length;
    if (hi <= lo) continue;
    let merged = boxes[lo];
    for (let i = lo + 1; i < hi; i += 1) {
      merged = unionRectPair(merged, boxes[i]);
    }
    rawRects.push({ rect: merged, span });
  }

  const lineRects: PdfRect[] = [];
  let prevSpan: TextSpan | null = null;
  for (const item of rawRects) {
    const r = item.rect;
    const prev = lineRects[lineRects.length - 1];
    if (!prev || !prevSpan) {
      lineRects.push(r);
      prevSpan = item.span;
      continue;
    }
    const vertical = Math.abs((item.span.angle_deg || 0) % 180) > 45;
    const prevCross = vertical ? (prev.left + prev.right) * 0.5 : (prev.bottom + prev.top) * 0.5;
    const curCross = vertical ? (r.left + r.right) * 0.5 : (r.bottom + r.top) * 0.5;
    const lineH = Math.max(4, vertical ? Math.max(prev.right - prev.left, r.right - r.left) : Math.max(prev.top - prev.bottom, r.top - r.bottom));
    const sameLine = Math.abs(prevCross - curCross) <= lineH * 0.45;
    const sameGroup =
      (prevSpan.column_id ?? 0) === (item.span.column_id ?? 0) &&
      (prevSpan.table_id ?? null) === (item.span.table_id ?? null) &&
      (prevSpan.cell_col ?? null) === (item.span.cell_col ?? null);
    const alongGap = vertical
      ? Math.max(0, r.bottom - prev.top, prev.bottom - r.top)
      : Math.max(0, r.left - prev.right, prev.left - r.right);
    if (sameLine && sameGroup && alongGap <= Math.max(8, lineH * 0.85)) {
      lineRects[lineRects.length - 1] = unionRectPair(prev, r);
    } else {
      lineRects.push(r);
    }
    prevSpan = item.span;
  }
  return lineRects;
}

export function computeSelectionUnionRect(rects: PdfRect[]): PdfRect | undefined {
  if (rects.length === 0) return undefined;
  let acc = rects[0];
  for (let i = 1; i < rects.length; i += 1) {
    acc = unionRectPair(acc, rects[i]);
  }
  return acc;
}

export function compareDocTextPoints(a: DocTextPoint, b: DocTextPoint): number {
  if (a.pageIndex !== b.pageIndex) return a.pageIndex - b.pageIndex;
  return compareTextPoints(a, b);
}

export function normalizeDocSelection(sel: DocTextSelection): DocTextSelection {
  return compareDocTextPoints(sel.start, sel.end) <= 0
    ? sel
    : { start: sel.end, end: sel.start };
}

export function isEmptyDocSelection(sel: DocTextSelection | null): boolean {
  return sel === null || compareDocTextPoints(sel.start, sel.end) === 0;
}

export function sliceRangeForPage(
  sel: DocTextSelection | null,
  pageIndex: number,
  spans: TextSpan[],
): TextSelectionRange | null {
  if (!sel || spans.length === 0 || isEmptyDocSelection(sel)) return null;
  const norm = normalizeDocSelection(sel);
  if (pageIndex < norm.start.pageIndex || pageIndex > norm.end.pageIndex) return null;
  const lastIdx = spans.length - 1;
  const start: TextPoint =
    pageIndex === norm.start.pageIndex
      ? { spanIdx: norm.start.spanIdx, charIdx: norm.start.charIdx }
      : { spanIdx: 0, charIdx: 0 };
  const end: TextPoint =
    pageIndex === norm.end.pageIndex
      ? { spanIdx: norm.end.spanIdx, charIdx: norm.end.charIdx }
      : { spanIdx: lastIdx, charIdx: Array.from(spans[lastIdx].text).length };
  return compareTextPoints(start, end) < 0 ? { start, end } : null;
}

export function extractMultiPageText(
  sel: DocTextSelection,
  getSpans: (pageIndex: number) => TextSpan[],
): string {
  const norm = normalizeDocSelection(sel);
  const chunks: string[] = [];
  for (let p = norm.start.pageIndex; p <= norm.end.pageIndex; p += 1) {
    const spans = getSpans(p);
    const range = sliceRangeForPage(norm, p, spans);
    if (!range) continue;
    const text = extractSelectedText(spans, range).trim();
    if (text) chunks.push(text);
  }
  return chunks.join('\n\n');
}

export function collectDocSelectionPageRects(
  sel: DocTextSelection,
  getSpans: (pageIndex: number) => TextSpan[],
): DocSelectionPageRectItem[] {
  const norm = normalizeDocSelection(sel);
  const out: DocSelectionPageRectItem[] = [];
  for (let p = norm.start.pageIndex; p <= norm.end.pageIndex; p += 1) {
    const spans = getSpans(p);
    const range = sliceRangeForPage(norm, p, spans);
    if (!range) continue;
    const text = extractSelectedText(spans, range).trim();
    const lineRects = computeSelectionRects(spans, range);
    const rect = computeSelectionUnionRect(lineRects);
    if (text && rect) out.push({ pageIndex: p, text, rect, lineRects });
  }
  return out;
}

export function summarizeDocSelection(
  sel: DocTextSelection | null,
  getSpans: (pageIndex: number) => TextSpan[],
): {
  text: string;
  pageIndex: number | null;
  rect: PdfRect | undefined;
  pageRects: DocSelectionPageRectItem[];
} {
  if (!sel || isEmptyDocSelection(sel)) {
    return { text: '', pageIndex: null, rect: undefined, pageRects: [] };
  }
  const pageRects = collectDocSelectionPageRects(sel, getSpans);
  return {
    text: extractMultiPageText(sel, getSpans),
    pageIndex: pageRects[0]?.pageIndex ?? normalizeDocSelection(sel).start.pageIndex,
    rect: pageRects[0]?.rect,
    pageRects,
  };
}

export function hitTestViewportPagePoint(
  viewportEl: HTMLElement,
  clientX: number,
  clientY: number,
  doc: Pick<DocumentTabState, 'docId' | 'versionBump' | 'metrics' | 'viewRotation'>,
  spansCache: Record<string, TextSpan[]>,
): DocTextPoint | null {
  const hit = resolveViewportPdfPoint(viewportEl, clientX, clientY, doc, spansCache);
  if (!hit) return null;
  const pt = hitTestTextPoint(hit.spans, hit.pdfPt);
  return pt ? { pageIndex: hit.pageIndex, spanIdx: pt.spanIdx, charIdx: pt.charIdx } : null;
}

export function resolveViewportPdfPoint(
  viewportEl: HTMLElement,
  clientX: number,
  clientY: number,
  doc: Pick<DocumentTabState, 'docId' | 'versionBump' | 'metrics' | 'viewRotation'>,
  spansCache: Record<string, TextSpan[]>,
): { pageIndex: number; pdfPt: { x: number; y: number }; spans: TextSpan[] } | null {
  const sheets = viewportEl.querySelectorAll<HTMLElement>('.paper-sheet[data-page-index]');
  let bestSheet: HTMLElement | null = null;
  let bestPageIdx = -1;
  let bestDist = Number.POSITIVE_INFINITY;
  for (const sheet of sheets) {
    const idx = Number(sheet.dataset.pageIndex);
    if (!Number.isInteger(idx)) continue;
    const r = sheet.getBoundingClientRect();
    const dx = Math.max(0, r.left - clientX, clientX - r.right);
    const dy = Math.max(0, r.top - clientY, clientY - r.bottom);
    const dist = dy * 8 + dx;
    if (dist < bestDist) {
      bestDist = dist;
      bestSheet = sheet;
      bestPageIdx = idx;
    }
  }
  if (!bestSheet || bestPageIdx < 0) return null;
  const spans = spansCache[`${doc.docId}:${doc.versionBump}:${bestPageIdx}`];
  const metric = doc.metrics[bestPageIdx];
  if (!spans || spans.length === 0 || !metric) return null;
  const box = effectiveBox(metric);
  const totalRot = (nativeRotationDeg(metric.rotation) + doc.viewRotation) % 360;
  const pdfPt = clientToPdfPoint(clientX, clientY, bestSheet.getBoundingClientRect(), box, totalRot);
  return { pageIndex: bestPageIdx, pdfPt, spans };
}

function hitTestSubsetIndices(spans: TextSpan[], indices: number[], pdfPt: { x: number; y: number }): TextPoint | null {
  if (indices.length === 0) return null;
  const sub = indices.map((i) => spans[i]);
  const pt = hitTestTextPoint(sub, pdfPt);
  return pt ? { spanIdx: indices[pt.spanIdx], charIdx: pt.charIdx } : null;
}

function rectPaddingDistance(r: PdfRect, x: number, y: number): { dx: number; dy: number } {
  return {
    dx: Math.max(0, r.left - x, x - r.right),
    dy: Math.max(0, r.bottom - y, y - r.top),
  };
}

export function hitTestConstrainedDragPoint(
  spans: TextSpan[],
  pdfPt: { x: number; y: number },
  anchorSpanIdx: number,
  ctrlKey: boolean,
): { mode: 'flow'; point: TextPoint } | { mode: 'table-grid'; targetSpanIdx: number } | null {
  const anchor = spans[anchorSpanIdx];
  if (!anchor) return null;

  if (anchor.table_id != null && anchor.cell_row != null && anchor.cell_col != null) {
    const cellIndices: number[] = [];
    const tableIndices: number[] = [];
    let cellBounds = anchor.cell_rect ?? anchor.rect;
    let tableBounds = cellBounds;
    for (let i = 0; i < spans.length; i += 1) {
      const s = spans[i];
      if (s.table_id === anchor.table_id) {
        tableIndices.push(i);
        tableBounds = unionRectPair(tableBounds, s.cell_rect ?? s.rect);
        if (s.cell_row === anchor.cell_row && s.cell_col === anchor.cell_col) {
          cellIndices.push(i);
          cellBounds = unionRectPair(cellBounds, s.cell_rect ?? s.rect);
        }
      }
    }
    const tDist = rectPaddingDistance(tableBounds, pdfPt.x, pdfPt.y);
    if (tDist.dx > 18 || tDist.dy > 14) {
      const pt = hitTestTextPoint(spans, pdfPt);
      return pt ? { mode: 'flow', point: pt } : null;
    }
    const { dx, dy } = rectPaddingDistance(cellBounds, pdfPt.x, pdfPt.y);
    if (!ctrlKey && dx <= 14 && dy <= 10) {
      const pt = hitTestSubsetIndices(spans, cellIndices, pdfPt);
      return pt ? { mode: 'flow', point: pt } : null;
    }
    const tblHit = hitTestSubsetIndices(spans, tableIndices, pdfPt);
    if (tblHit) {
      const target = spans[tblHit.spanIdx];
      if (ctrlKey || target.cell_row !== anchor.cell_row || target.cell_col !== anchor.cell_col) {
        return { mode: 'table-grid', targetSpanIdx: tblHit.spanIdx };
      }
      return { mode: 'flow', point: tblHit };
    }
    const fallback = hitTestSubsetIndices(spans, cellIndices, pdfPt);
    return fallback ? { mode: 'flow', point: fallback } : null;
  }

  if (!ctrlKey && anchor.column_id != null) {
    const colIndices: number[] = [];
    let colMinX = anchor.rect.left;
    let colMaxX = anchor.rect.right;
    for (let i = 0; i < spans.length; i += 1) {
      const s = spans[i];
      if (s.table_id == null && s.column_id === anchor.column_id) {
        colIndices.push(i);
        colMinX = Math.min(colMinX, s.rect.left);
        colMaxX = Math.max(colMaxX, s.rect.right);
      }
    }
    if (colIndices.length > 0 && pdfPt.x >= colMinX - 24 && pdfPt.x <= colMaxX + 24) {
      const pt = hitTestSubsetIndices(spans, colIndices, pdfPt);
      if (pt) return { mode: 'flow', point: pt };
    }
  }

  const pt = hitTestTextPoint(spans, pdfPt);
  return pt ? { mode: 'flow', point: pt } : null;
}

function quoteTsvCell(value: string): string {
  const cleaned = value.replace(/\s+/g, ' ').trim();
  if (/[\t\n\r"]/.test(cleaned)) {
    return `"${cleaned.replace(/"/g, '""')}"`;
  }
  return cleaned;
}

export function buildTableGridSelection(
  spans: TextSpan[],
  pageIndex: number,
  anchorSpanIdx: number,
  targetSpanIdx: number,
): TableGridSelection | null {
  const a = spans[anchorSpanIdx];
  const b = spans[targetSpanIdx];
  if (!a || !b || a.table_id == null || a.table_id !== b.table_id) return null;
  if (a.cell_row == null || a.cell_col == null || b.cell_row == null || b.cell_col == null) return null;
  const r0 = Math.min(a.cell_row, b.cell_row);
  const r1 = Math.max(a.cell_row, b.cell_row);
  const c0 = Math.min(a.cell_col, b.cell_col);
  const c1 = Math.max(a.cell_col, b.cell_col);

  const cellText = new Map<string, string[]>();
  const cellBox = new Map<string, PdfRect>();
  for (const s of spans) {
    if (s.table_id !== a.table_id || s.cell_row == null || s.cell_col == null) continue;
    if (s.cell_row < r0 || s.cell_row > r1 || s.cell_col < c0 || s.cell_col > c1) continue;
    const key = `${s.cell_row}:${s.cell_col}`;
    const arr = cellText.get(key) ?? [];
    if (s.text.trim()) arr.push(s.text.trim());
    cellText.set(key, arr);
    const box = s.cell_rect ?? s.rect;
    const prev = cellBox.get(key);
    cellBox.set(key, prev ? unionRectPair(prev, box) : box);
  }

  const rowsOut: string[] = [];
  for (let r = r0; r <= r1; r += 1) {
    const colsOut: string[] = [];
    for (let c = c0; c <= c1; c += 1) {
      colsOut.push(quoteTsvCell((cellText.get(`${r}:${c}`) ?? []).join(' ')));
    }
    rowsOut.push(colsOut.join('\t'));
  }
  const cellRects = Array.from(cellBox.values());
  const unionRect = computeSelectionUnionRect(cellRects);
  if (!unionRect) return null;
  const tsv = rowsOut.join('\n');
  return { pageIndex, tableId: a.table_id, r0, r1, c0, c1, cellRects, tsv, text: tsv, unionRect };
}

function rectsIntersect(a: PdfRect, b: PdfRect): boolean {
  return a.left <= b.right && a.right >= b.left && a.bottom <= b.top && a.top >= b.bottom;
}

function marqueeScreenPos(r: PdfRect, totalRot: number): { sx0: number; sx1: number; sy: number; h: number } {
  const cx = (r.left + r.right) * 0.5;
  const cy = (r.bottom + r.top) * 0.5;
  if (totalRot === 90) return { sx0: r.bottom, sx1: r.top, sy: cx, h: Math.max(4, r.right - r.left) };
  if (totalRot === 180) return { sx0: -r.right, sx1: -r.left, sy: cy, h: Math.max(4, r.top - r.bottom) };
  if (totalRot === 270) return { sx0: -r.top, sx1: -r.bottom, sy: -cx, h: Math.max(4, r.right - r.left) };
  return { sx0: r.left, sx1: r.right, sy: -cy, h: Math.max(4, r.top - r.bottom) };
}

export function collectMarqueeSelection(
  spans: TextSpan[],
  pageIndex: number,
  marqueeRect: PdfRect,
  totalRot = 0,
): MarqueeSelection | null {
  const hits: Array<{ rect: PdfRect; text: string; span: TextSpan }> = [];
  for (const span of spans) {
    if (!rectsIntersect(span.rect, marqueeRect)) continue;
    const chars = Array.from(span.text);
    const boxes = spanCharBoxes(span);
    let keptText = '';
    let keptRect: PdfRect | null = null;
    for (let i = 0; i < chars.length; i += 1) {
      const b = boxes[i] ?? span.rect;
      if (rectsIntersect(b, marqueeRect)) {
        keptText += chars[i];
        keptRect = keptRect ? unionRectPair(keptRect, b) : b;
      }
    }
    if (keptText.trim() && keptRect) {
      hits.push({ rect: keptRect, text: keptText, span });
    }
  }
  if (hits.length === 0) return null;
  hits.sort((u, v) => {
    const a = marqueeScreenPos(u.rect, totalRot);
    const b = marqueeScreenPos(v.rect, totalRot);
    if (Math.abs(a.sy - b.sy) > 4) return a.sy - b.sy;
    return a.sx0 - b.sx0;
  });
  const lineRects: PdfRect[] = [];
  const textParts: string[] = [];
  let prev: { rect: PdfRect; text: string } | null = null;
  for (const item of hits) {
    if (!prev) {
      lineRects.push(item.rect);
      textParts.push(item.text);
      prev = item;
      continue;
    }
    const pPos = marqueeScreenPos(prev.rect, totalRot);
    const cPos = marqueeScreenPos(item.rect, totalRot);
    const lineH = Math.max(4, cPos.h);
    if (Math.abs(pPos.sy - cPos.sy) > lineH * 0.5) {
      lineRects.push(item.rect);
      textParts.push('\n', item.text);
    } else {
      const gap = cPos.sx0 - pPos.sx1;
      if (gap > Math.max(1.2, (item.span.font_size_pt || 12) * 0.18) && !/\s$/.test(prev.text) && !/^\s/.test(item.text)) {
        textParts.push(' ');
      }
      const last = lineRects[lineRects.length - 1];
      if (gap <= Math.max(12, lineH)) {
        lineRects[lineRects.length - 1] = unionRectPair(last, item.rect);
      } else {
        lineRects.push(item.rect);
      }
      textParts.push(item.text);
    }
    prev = item;
  }
  return {
    pageIndex,
    rect: computeSelectionUnionRect(lineRects) ?? marqueeRect,
    lineRects,
    text: textParts.join('').trim(),
  };
}
