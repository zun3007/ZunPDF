<script lang="ts">
  import { i18n } from '../i18n/index.svelte';
  import {
    clientToPdfPoint,
    computeSelectionRects,
    computeSelectionUnionRect,
    extractSelectedText,
    hitTestTextPoint,
    isEmptySelection,
    lineRangeAt,
    wordRangeAt,
    type DocTextPoint,
    type DocTextSelection,
    type TextPoint,
    type TextSelectionRange,
  } from '../lib/text_selection';
  import type { PageMetrics, PdfLinkRegion, PdfRect, TextSpan } from '../lib/types';
  import { effectiveBox, nativeRotationDeg, projectPdfRectToNormalized } from '../lib/viewport_math';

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
    spans: TextSpan[];
    searchRects?: SearchHighlightRect[];
    links?: PdfLinkRegion[];
    selectionRange?: TextSelectionRange | null;
    selectionAnchor?: DocTextPoint | null;
    onSelectionUpdate?: (sel: DocTextSelection | null, anchor: DocTextPoint | null, dragging: boolean) => void;
    onAltSplit?: (pageIndex: number) => void;
    onJumpToPage?: (pageIndex: number) => void;
    onOpenExternalUrl?: (url: string) => void;
    onContextMenuRequest?: (payload: ContextMenuPayload) => void;
  }

  let {
    pageIndex, metric, viewRotation, spans, searchRects = [], links = [],
    selectionRange = null, selectionAnchor = null, onSelectionUpdate, onAltSplit, onJumpToPage,
    onOpenExternalUrl, onContextMenuRequest,
  }: Props = $props();

  let layerEl = $state<HTMLDivElement | null>(null);

  const box = $derived(effectiveBox(metric));
  const totalRot = $derived((nativeRotationDeg(metric.rotation) + viewRotation) % 360);
  const selectionRects = $derived(
    selectionRange && !isEmptySelection(selectionRange) && spans.length > 0
      ? computeSelectionRects(spans, selectionRange)
      : [],
  );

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

  function handlePointerDown(event: PointerEvent): void {
    if (event.button === 2) return;
    if (event.altKey) { onAltSplit?.(pageIndex); return; }
    const pt = pointFromEvent(event);
    if (!pt) { onSelectionUpdate?.(null, null, false); return; }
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
      }
      return;
    }
    onSelectionUpdate?.({ start: docPt, end: docPt }, docPt, true);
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

  function safeLinkUri(raw: string | null): string | null {
    if (!raw) return null;
    const trimmed = raw.trim();
    return /^(https?:\/\/|mailto:)/i.test(trimmed) ? trimmed : null;
  }

  function handleLinkClick(event: MouseEvent, link: PdfLinkRegion): void {
    event.preventDefault(); event.stopPropagation();
    if (link.dest_page !== null) {
      onJumpToPage?.(link.dest_page);
      return;
    }
    const safeUri = safeLinkUri(link.uri);
    if (safeUri) {
      if (onOpenExternalUrl) onOpenExternalUrl(safeUri);
      else window.open(safeUri, '_blank', 'noopener,noreferrer');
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
  bind:this={layerEl}
  role="presentation"
  onpointerdown={handlePointerDown}
  oncontextmenu={handleContextMenu}
>
  {#each links as link, idx (idx)}
    {@const s = clampNormPct(link.rect, 0.6, 0.6)}
    {@const safeUri = safeLinkUri(link.uri)}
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
  .pdf-link-hit { position: absolute; z-index: 4; border-radius: 2px; cursor: pointer; background: transparent; transition: background-color 120ms ease; }
  .pdf-link-hit:hover { background: color-mix(in srgb, var(--accent) 14%, transparent); outline: 1px solid color-mix(in srgb, var(--accent) 55%, transparent); }
</style>
