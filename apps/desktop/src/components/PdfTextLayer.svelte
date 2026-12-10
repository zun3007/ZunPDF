<script lang="ts">
  import {
    effectiveBox,
    nativeRotationDeg,
    normalizedBoxToPdfRect,
    projectPdfRectToNormalized,
  } from '../lib/viewport_math';
  import type { PageMetrics, PdfRect, TextSpan } from '../lib/types';

  interface SearchHighlightRect {
    rect: PdfRect;
    active: boolean;
  }

  interface Props {
    pageIndex: number;
    metric: PageMetrics;
    viewRotation: number;
    widthPx: number;
    heightPx: number;
    spans: TextSpan[];
    searchRects?: SearchHighlightRect[];
    onSelectionChange?: (pageIndex: number, text: string, rect?: PdfRect) => void;
    onAltSplit?: (pageIndex: number) => void;
  }

  let {
    pageIndex,
    metric,
    viewRotation,
    widthPx,
    heightPx,
    spans,
    searchRects = [],
    onSelectionChange,
    onAltSplit,
  }: Props = $props();

  let layerEl = $state<HTMLDivElement | null>(null);

  const box = $derived(effectiveBox(metric));
  const totalRot = $derived((nativeRotationDeg(metric.rotation) + viewRotation) % 360);
  const pageHeightPt = $derived(Math.max(1, box.top - box.bottom));

  function fitSpanScaleX(
    node: HTMLElement,
    opts: { text: string; widthPct: number; pageWidthPx: number },
  ) {
    let lastKey = '';
    function applyScale(next: { text: string; widthPct: number; pageWidthPx: number }): void {
      node.style.transform = '';
      const parentW = node.parentElement?.clientWidth || next.pageWidthPx;
      const targetW = (next.widthPct * 0.01) * parentW;
      const naturalW = node.scrollWidth;
      if (targetW > 2 && naturalW > 2) {
        const sx = Math.max(0.35, Math.min(2.8, targetW / naturalW));
        node.style.transform = `scaleX(${sx.toFixed(4)})`;
      }
    }
    lastKey = `${opts.text}:${opts.widthPct.toFixed(3)}:${opts.pageWidthPx}`;
    queueMicrotask(() => applyScale(opts));
    return {
      update(nextOpts: { text: string; widthPct: number; pageWidthPx: number }) {
        const key = `${nextOpts.text}:${nextOpts.widthPct.toFixed(3)}:${nextOpts.pageWidthPx}`;
        if (key !== lastKey) {
          lastKey = key;
          queueMicrotask(() => applyScale(nextOpts));
        }
      },
    };
  }

  function handleMouseUp(event: MouseEvent): void {
    if (event.altKey) {
      onAltSplit?.(pageIndex);
      return;
    }
    const sel = window.getSelection();
    const domText = sel?.toString().trim() ?? '';
    if (!domText || !layerEl || !sel || sel.rangeCount === 0) {
      onSelectionChange?.(pageIndex, '');
      return;
    }
    const range = sel.getRangeAt(0);
    const bounds = range.getBoundingClientRect();
    const hostRect = layerEl.getBoundingClientRect();
    let pdfRect: PdfRect | undefined;
    if (hostRect.width > 0 && hostRect.height > 0 && bounds.width > 1 && bounds.height > 1) {
      pdfRect = normalizedBoxToPdfRect(
        {
          left: Math.max(0, (bounds.left - hostRect.left) / hostRect.width),
          top: Math.max(0, (bounds.top - hostRect.top) / hostRect.height),
          right: Math.min(1, (bounds.right - hostRect.left) / hostRect.width),
          bottom: Math.min(1, (bounds.bottom - hostRect.top) / hostRect.height),
        },
        box,
        totalRot,
      );
    }
    onSelectionChange?.(pageIndex, domText, pdfRect);
  }
</script>

{#if searchRects.length > 0}
  <div class="search-layer" aria-hidden="true">
    {#each searchRects as hit, idx (idx)}
      {@const n = projectPdfRectToNormalized(hit.rect, box, totalRot)}
      <div
        class="search-hit"
        class:active={hit.active}
        style:left={`${Math.max(0, n.left * 100)}%`}
        style:top={`${Math.max(0, n.top * 100)}%`}
        style:width={`${Math.max(0.4, (n.right - n.left) * 100)}%`}
        style:height={`${Math.max(0.5, (n.bottom - n.top) * 100)}%`}
      ></div>
    {/each}
  </div>
{/if}

<div class="text-layer" bind:this={layerEl} role="presentation" onmouseup={handleMouseUp}>
  {#each spans as span, idx (idx)}
    {@const p = projectPdfRectToNormalized(span.rect, box, totalRot)}
    {@const hPct = Math.max(0.4, (p.bottom - p.top) * 100)}
    {@const isQuarter = totalRot === 90 || totalRot === 270}
    {@const spanHeightPx = isQuarter ? (p.right - p.left) * widthPx : hPct * 0.01 * heightPx}
    {@const ptHeightPx = span.font_size_pt > 0 ? (span.font_size_pt / pageHeightPt) * heightPx : spanHeightPx}
    {@const fontPx = Math.max(5, Math.round(Math.min(spanHeightPx * 1.15, ptHeightPx * 0.92)))}
    <span
      class="text-span"
      class:vertical={isQuarter}
      use:fitSpanScaleX={{
        text: span.text,
        widthPct: Math.max(0.5, (p.right - p.left) * 100),
        pageWidthPx: widthPx,
      }}
      style:left={`${Math.max(0, p.left * 100)}%`}
      style:top={`${Math.max(0, p.top * 100)}%`}
      style:height={`${hPct}%`}
      style:font-size={`${fontPx}px`}
    >{span.text}</span>
  {/each}
</div>

<style>
  .search-layer {
    position: absolute;
    inset: 0;
    pointer-events: none;
    z-index: 2;
  }

  .search-hit {
    position: absolute;
    background: rgba(250, 204, 21, 0.42);
    border-radius: 2px;
  }

  .search-hit.active {
    background: rgba(245, 158, 11, 0.62);
    outline: 2px solid var(--accent);
  }

  .text-layer {
    position: absolute;
    inset: 0;
    z-index: 3;
    user-select: text;
    -webkit-user-select: text;
  }

  .text-span {
    position: absolute;
    transform-origin: left top;
    color: transparent;
    line-height: 1;
    white-space: pre;
    overflow: visible;
    cursor: text;
    user-select: text;
    -webkit-user-select: text;
    border-radius: 2px;
  }

  .text-span.vertical {
    writing-mode: vertical-rl;
  }

  .text-span::selection {
    background: color-mix(in srgb, var(--accent) 22%, transparent);
    color: transparent;
  }
</style>
