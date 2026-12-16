<script lang="ts">
  import { i18n } from '../i18n/index.svelte';
  import { openExternalSafeUrl, sanitizeExternalUrl } from '../lib/ipc_stage';
  import {
    clientToPdfPoint,
    collectMarqueeSelection,
    computeSelectionRects,
    computeSelectionUnionRect,
    extractSelectedText,
    hitTestTextPoint,
    isEmptySelection,
    lineRangeAt,
    wordRangeAt,
    type DocTextPoint,
    type DocTextSelection,
    type MarqueeSelection,
    type TextPoint,
    type TextSelectionRange,
  } from '../lib/text_selection';
  import type { PageMetrics, PdfLinkRegion, PdfRect, TextSpan } from '../lib/types';
  import {
    effectiveBox,
    nativeRotationDeg,
    normalizedBoxToPdfRect,
    projectPdfRectToNormalized,
  } from '../lib/viewport_math';

  interface SearchHighlightRect { rect: PdfRect; active: boolean; }
  interface ContextMenuPayload {
    pageIndex: number; clientX: number; clientY: number; selectedText: string; pdfRect?: PdfRect;
  }
  interface Props {
    pageIndex: number;
    metric: PageMetrics;
    viewRotation: number;
    widthPx?: number;
    heightPx?: number;
    handMode?: boolean;
    spans: TextSpan[];
    searchRects?: SearchHighlightRect[];
    links?: PdfLinkRegion[];
    selectionRange?: TextSelectionRange | null;
    extraSelectionRects?: PdfRect[];
    selectionAnchor?: DocTextPoint | null;
    onSelectionUpdate?: (sel: DocTextSelection | null, anchor: DocTextPoint | null, dragging: boolean) => void;
    onMarqueeSelection?: (sel: MarqueeSelection | null) => void;
    onAltSplit?: (pageIndex: number) => void;
    onJumpToPage?: (pageIndex: number) => void;
    onOpenExternalUrl?: (url: string) => void;
    onContextMenuRequest?: (payload: ContextMenuPayload) => void;
  }

  let {
    pageIndex, metric, viewRotation, handMode = false, spans, searchRects = [], links = [],
    selectionRange = null, extraSelectionRects = [], selectionAnchor = null,
    onSelectionUpdate, onMarqueeSelection, onAltSplit, onJumpToPage,
    onOpenExternalUrl, onContextMenuRequest,
  }: Props = $props();

  let layerEl = $state<HTMLDivElement | null>(null);
  let altDrag = $state<{ startX: number; startY: number; x0: number; y0: number; x1: number; y1: number; moved: boolean } | null>(null);

  const box = $derived(effectiveBox(metric));
  const totalRot = $derived((nativeRotationDeg(metric.rotation) + viewRotation) % 360);
  const selectionRects = $derived([
    ...(selectionRange && !isEmptySelection(selectionRange) && spans.length > 0
      ? computeSelectionRects(spans, selectionRange)
      : []),
    ...extraSelectionRects,
  ]);

  function clampNormPct(rect: PdfRect, minW = 0.4, minH = 0.5) {
    const n = projectPdfRectToNormalized(rect, box, totalRot);
    const left = Math.max(0, Math.min(1, n.left));
    const top = Math.max(0, Math.min(1, n.top));
    const right = Math.max(left, Math.min(1, n.right));
    const bottom = Math.max(top, Math.min(1, n.bottom));
    return {
      left: `${left * 100}%`, top: `${top * 100}%`,
      width: `${Math.max(minW, (right - left) * 100)}%`,
      height: `${Math.max(minH, (bottom - top) * 100)}%`,
    };
  }

  function pointFromEvent(event: MouseEvent): TextPoint | null {
    if (!layerEl || spans.length === 0) return null;
    const pdfPt = clientToPdfPoint(event.clientX, event.clientY, layerEl.getBoundingClientRect(), box, totalRot);
    return hitTestTextPoint(spans, pdfPt);
  }

  function normEventPos(event: PointerEvent): { fx: number; fy: number } {
    if (!layerEl) return { fx: 0, fy: 0 };
    const r = layerEl.getBoundingClientRect();
    return {
      fx: Math.max(0, Math.min(1, (event.clientX - r.left) / Math.max(1, r.width))),
      fy: Math.max(0, Math.min(1, (event.clientY - r.top) / Math.max(1, r.height))),
    };
  }

  function handlePointerDown(event: PointerEvent): void {
    if (handMode || event.button === 2) return;
    if (event.altKey && event.button === 0) {
      const { fx, fy } = normEventPos(event);
      layerEl?.setPointerCapture(event.pointerId);
      altDrag = { startX: event.clientX, startY: event.clientY, x0: fx, y0: fy, x1: fx, y1: fy, moved: false };
      return;
    }
    const pt = pointFromEvent(event);
    if (!pt) { onSelectionUpdate?.(null, null, false); onMarqueeSelection?.(null); return; }
    const docPt: DocTextPoint = { pageIndex, ...pt };
    if (event.shiftKey && selectionAnchor) {
      onSelectionUpdate?.({ start: selectionAnchor, end: docPt }, selectionAnchor, false);
      return;
    }
    if (event.detail >= 3) {
      const r = lineRangeAt(spans, pt);
      if (r) {
        const sAnchor: DocTextPoint = { pageIndex, ...r.start };
        onSelectionUpdate?.({ start: sAnchor, end: { pageIndex, ...r.end } }, sAnchor, false);
      }
      return;
    }
    if (event.detail === 2) {
      const r = wordRangeAt(spans, pt);
      if (r) {
        const sAnchor: DocTextPoint = { pageIndex, ...r.start };
        onSelectionUpdate?.({ start: sAnchor, end: { pageIndex, ...r.end } }, sAnchor, false);
      } else {
        onSelectionUpdate?.(null, null, false);
      }
      return;
    }
    onMarqueeSelection?.(null);
    onSelectionUpdate?.({ start: docPt, end: docPt }, docPt, true);
  }

  function handlePointerMove(event: PointerEvent): void {
    if (!altDrag) return;
    const { fx, fy } = normEventPos(event);
    const moved = altDrag.moved || Math.hypot(event.clientX - altDrag.startX, event.clientY - altDrag.startY) >= 5;
    altDrag = { ...altDrag, x1: fx, y1: fy, moved };
  }

  function handlePointerUp(event: PointerEvent): void {
    if (!altDrag) return;
    if (layerEl?.hasPointerCapture(event.pointerId)) layerEl.releasePointerCapture(event.pointerId);
    const drag = altDrag;
    altDrag = null;
    if (!drag.moved) {
      onAltSplit?.(pageIndex);
      return;
    }
    const pdfRect = normalizedBoxToPdfRect(
      {
        left: Math.min(drag.x0, drag.x1),
        top: Math.min(drag.y0, drag.y1),
        right: Math.max(drag.x0, drag.x1),
        bottom: Math.max(drag.y0, drag.y1),
      },
      box,
      totalRot,
    );
    const hit = collectMarqueeSelection(spans, pageIndex, pdfRect, totalRot);
    onMarqueeSelection?.(hit);
  }

  function handleContextMenu(event: MouseEvent): void {
    event.preventDefault();
    const hasSel = Boolean(selectionRange && !isEmptySelection(selectionRange));
    const selectedText = hasSel && selectionRange ? extractSelectedText(spans, selectionRange).trim() : '';
    const union = hasSel ? computeSelectionUnionRect(selectionRects) : undefined;
    const hitPt = !union ? pointFromEvent(event) : null;
    onContextMenuRequest?.({
      pageIndex, clientX: event.clientX, clientY: event.clientY, selectedText,
      pdfRect: union ?? (hitPt ? spans[hitPt.spanIdx]?.rect : undefined),
    });
  }

  function handleLinkClick(event: MouseEvent, link: PdfLinkRegion): void {
    event.preventDefault(); event.stopPropagation();
    if (link.dest_page !== null) {
      onJumpToPage?.(link.dest_page);
      return;
    }
    const safeUri = sanitizeExternalUrl(link.uri);
    if (safeUri) {
      if (onOpenExternalUrl) onOpenExternalUrl(safeUri);
      else void openExternalSafeUrl(safeUri);
    }
  }
</script>

{#if searchRects.length > 0}
  <div class="search-layer" aria-hidden="true">
    {#each searchRects as hit, idx (idx)}
      {@const s = clampNormPct(hit.rect)}
      <div class="search-hit" class:active={hit.active} style:left={s.left} style:top={s.top} style:width={s.width} style:height={s.height}></div>
    {/each}
  </div>
{/if}

{#if selectionRects.length > 0}
  <div class="selection-layer" aria-hidden="true">
    {#each selectionRects as rect, idx (idx)}
      {@const s = clampNormPct(rect, 0.2, 0.4)}
      <div class="selection-hit" style:left={s.left} style:top={s.top} style:width={s.width} style:height={s.height}></div>
    {/each}
  </div>
{/if}

<div
  class="text-layer"
  class:hand-mode={handMode}
  bind:this={layerEl}
  role="presentation"
  onpointerdown={handlePointerDown}
  onpointermove={handlePointerMove}
  onpointerup={handlePointerUp}
  onpointercancel={() => (altDrag = null)}
  oncontextmenu={handleContextMenu}
>
  {#if altDrag && altDrag.moved}
    <div
      class="marquee-box"
      style:left={`${Math.min(altDrag.x0, altDrag.x1) * 100}%`}
      style:top={`${Math.min(altDrag.y0, altDrag.y1) * 100}%`}
      style:width={`${Math.abs(altDrag.x1 - altDrag.x0) * 100}%`}
      style:height={`${Math.abs(altDrag.y1 - altDrag.y0) * 100}%`}
    ></div>
  {/if}
  {#each links as link, idx (idx)}
    {@const s = clampNormPct(link.rect, 0.6, 0.6)}
    {@const safeUri = sanitizeExternalUrl(link.uri)}
    <a
      class="pdf-link-hit"
      href={safeUri ?? (link.dest_page !== null ? `#page-${link.dest_page + 1}` : '#')}
      aria-label={safeUri ?? `${i18n.msg.pageLabel} ${(link.dest_page ?? 0) + 1}`}
      style:left={s.left} style:top={s.top} style:width={s.width} style:height={s.height}
      onpointerdown={(e) => e.stopPropagation()}
      onclick={(e) => handleLinkClick(e, link)}
    ></a>
  {/each}
</div>

<style>
  .search-layer, .selection-layer { position: absolute; inset: 0; pointer-events: none; z-index: 2; }
  .search-hit { position: absolute; background: rgba(250, 204, 21, 0.42); border-radius: 2px; }
  .search-hit.active { background: rgba(245, 158, 11, 0.62); outline: 2px solid var(--accent); }
  .selection-hit { position: absolute; background: color-mix(in srgb, var(--accent) 26%, transparent); border-radius: 2px; }
  .text-layer { position: absolute; inset: 0; z-index: 3; cursor: text; }
  .text-layer.hand-mode { pointer-events: none; cursor: grab; }
  .marquee-box {
    position: absolute; pointer-events: none; z-index: 5;
    border: 1.5px dashed var(--accent); background: color-mix(in srgb, var(--accent) 14%, transparent); border-radius: 2px;
  }
  .pdf-link-hit { position: absolute; z-index: 4; border-radius: 2px; cursor: pointer; background: transparent; transition: background-color 120ms ease; }
  .pdf-link-hit:hover { background: color-mix(in srgb, var(--accent) 14%, transparent); outline: 1px solid color-mix(in srgb, var(--accent) 55%, transparent); }
</style>
