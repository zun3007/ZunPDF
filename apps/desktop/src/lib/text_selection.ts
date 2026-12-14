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
    const r = spans[i].rect;
    const dx = Math.max(0, r.left - x, x - r.right);
    const rawDy = Math.max(0, r.bottom - y, y - r.top);
    const dy = rawDy <= 1.5 ? 0 : rawDy;
    const score = dy * 16 + dx;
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
  const refMidY = (ref.rect.bottom + ref.rect.top) * 0.5;
  const tol = Math.max(4, (ref.rect.top - ref.rect.bottom) * 0.55);

  let firstIdx = point.spanIdx;
  while (firstIdx > 0) {
    const prev = spans[firstIdx - 1].rect;
    const prevMidY = (prev.bottom + prev.top) * 0.5;
    if (Math.abs(prevMidY - refMidY) > tol) break;
    firstIdx -= 1;
  }
  let lastIdx = point.spanIdx;
  while (lastIdx + 1 < spans.length) {
    const next = spans[lastIdx + 1].rect;
    const nextMidY = (next.bottom + next.top) * 0.5;
    if (Math.abs(nextMidY - refMidY) > tol) break;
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
      const prevMidY = (prevRect.bottom + prevRect.top) * 0.5;
      const curMidY = (span.rect.bottom + span.rect.top) * 0.5;
      const lineH = Math.max(4, span.rect.top - span.rect.bottom);
      if (Math.abs(prevMidY - curMidY) > lineH * 0.55) {
        parts.push('\n');
      } else {
        const gap = span.rect.left - prevRect.right;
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
  const rawRects: PdfRect[] = [];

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
    rawRects.push(merged);
  }

  const lineRects: PdfRect[] = [];
  for (const r of rawRects) {
    const prev = lineRects[lineRects.length - 1];
    if (!prev) {
      lineRects.push(r);
      continue;
    }
    const prevMidY = (prev.bottom + prev.top) * 0.5;
    const curMidY = (r.bottom + r.top) * 0.5;
    const lineH = Math.max(4, prev.top - prev.bottom, r.top - r.bottom);
    const sameLine = Math.abs(prevMidY - curMidY) <= lineH * 0.5;
    const hGap = Math.max(0, r.left - prev.right, prev.left - r.right);
    if (sameLine && hGap <= Math.max(8, lineH * 0.85)) {
      lineRects[lineRects.length - 1] = unionRectPair(prev, r);
    } else {
      lineRects.push(r);
    }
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
): Array<{ pageIndex: number; text: string; rect: PdfRect }> {
  const norm = normalizeDocSelection(sel);
  const out: Array<{ pageIndex: number; text: string; rect: PdfRect }> = [];
  for (let p = norm.start.pageIndex; p <= norm.end.pageIndex; p += 1) {
    const spans = getSpans(p);
    const range = sliceRangeForPage(norm, p, spans);
    if (!range) continue;
    const text = extractSelectedText(spans, range).trim();
    const rect = computeSelectionUnionRect(computeSelectionRects(spans, range));
    if (text && rect) out.push({ pageIndex: p, text, rect });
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
  pageRects: Array<{ pageIndex: number; text: string; rect: PdfRect }>;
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
  const pt = hitTestTextPoint(spans, pdfPt);
  return pt ? { pageIndex: bestPageIdx, spanIdx: pt.spanIdx, charIdx: pt.charIdx } : null;
}
