<script lang="ts">
  import { i18n } from '../i18n/index.svelte';
  import { applyStampBytes, dataUrlToPngBytes, pickSavePdfDialog } from '../lib/ipc_office';
  import { studio } from '../lib/store.svelte';
  import type { PageMetrics, PdfRect } from '../lib/types';
  import { effectiveBox, nativeRotationDeg } from '../lib/viewport_math';

  interface Props {
    docPath: string;
    docTitle: string;
    pageIndex: number;
    metric: PageMetrics;
    viewRotation: number;
  }

  let { docPath, docTitle, pageIndex, metric, viewRotation }: Props = $props();

  let dragBox = $state<{ x0: number; y0: number; x1: number; y1: number } | null>(null);
  let stampTapStart = $state<{ x: number; y: number } | null>(null);

  function normFracToPdfPoint(fx: number, fy: number): { x: number; y: number } {
    const box = effectiveBox(metric);
    const w = box.right - box.left;
    const h = box.top - box.bottom;
    const rot = (nativeRotationDeg(metric.rotation) + viewRotation) % 360;
    if (rot === 90) return { x: box.left + fy * w, y: box.bottom + fx * h };
    if (rot === 180) return { x: box.right - fx * w, y: box.bottom + fy * h };
    if (rot === 270) return { x: box.right - fy * w, y: box.top - fx * h };
    return { x: box.left + fx * w, y: box.top - fy * h };
  }

  function pdfPointToNormFrac(x: number, y: number): { fx: number; fy: number } {
    const box = effectiveBox(metric);
    const w = Math.max(1, box.right - box.left);
    const h = Math.max(1, box.top - box.bottom);
    const rot = (nativeRotationDeg(metric.rotation) + viewRotation) % 360;
    if (rot === 90) return { fx: (y - box.bottom) / h, fy: (x - box.left) / w };
    if (rot === 180) return { fx: (box.right - x) / w, fy: (y - box.bottom) / h };
    if (rot === 270) return { fx: (box.top - y) / h, fy: (box.right - x) / w };
    return { fx: (x - box.left) / w, fy: (box.top - y) / h };
  }

  function pdfRectToOverlayPct(rect: PdfRect) {
    const a = pdfPointToNormFrac(rect.left, rect.bottom);
    const b = pdfPointToNormFrac(rect.right, rect.top);
    return {
      left: Math.min(a.fx, b.fx) * 100,
      top: Math.min(a.fy, b.fy) * 100,
      width: Math.abs(b.fx - a.fx) * 100,
      height: Math.abs(b.fy - a.fy) * 100,
    };
  }

  function handlePointerDown(e: PointerEvent): void {
    const target = e.currentTarget as HTMLElement;
    const r = target.getBoundingClientRect();
    const fx = Math.max(0, Math.min(1, (e.clientX - r.left) / Math.max(1, r.width)));
    const fy = Math.max(0, Math.min(1, (e.clientY - r.top) / Math.max(1, r.height)));

    if (studio.activeLens === 'sign' && studio.activeStampToPlace) {
      stampTapStart = { x: e.clientX, y: e.clientY };
      return;
    }
    if (studio.activeLens === 'annotate' || (studio.activeLens === 'sign' && studio.pickSignatureSpotActive)) {
      target.setPointerCapture(e.pointerId);
      dragBox = { x0: fx, y0: fy, x1: fx, y1: fy };
    }
  }

  function handlePointerMove(e: PointerEvent): void {
    if (!dragBox) return;
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    dragBox = {
      ...dragBox,
      x1: Math.max(0, Math.min(1, (e.clientX - r.left) / Math.max(1, r.width))),
      y1: Math.max(0, Math.min(1, (e.clientY - r.top) / Math.max(1, r.height))),
    };
  }

  function handlePointerUp(e: PointerEvent): void {
    if (stampTapStart && studio.activeLens === 'sign' && studio.activeStampToPlace) {
      const dist = Math.hypot(e.clientX - stampTapStart.x, e.clientY - stampTapStart.y);
      stampTapStart = null;
      if (dist < 8) {
        const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
        const fx = Math.max(0, Math.min(1, (e.clientX - r.left) / Math.max(1, r.width)));
        const fy = Math.max(0, Math.min(1, (e.clientY - r.top) / Math.max(1, r.height)));
        void placeStampAt(fx, fy);
      }
      return;
    }
    stampTapStart = null;
    if (!dragBox) return;
    const { x0, y0, x1, y1 } = dragBox;
    dragBox = null;
    const p0 = normFracToPdfPoint(x0, y0);
    const p1 = normFracToPdfPoint(x1, y1);
    const left = Math.min(p0.x, p1.x);
    const bottom = Math.min(p0.y, p1.y);
    const right = Math.max(p0.x, p1.x);
    const top = Math.max(p0.y, p1.y);

    if (studio.activeLens === 'sign' && studio.pickSignatureSpotActive) {
      const sigRect: [number, number, number, number] =
        Math.abs(x1 - x0) < 0.015
          ? [left, Math.max(0, bottom - 48), left + 180, bottom]
          : [left, bottom, right, top];
      studio.pickedSignatureSpot = { pageIndex, rect: sigRect };
      studio.pickSignatureSpotActive = false;
      studio.showToast(i18n.msg.signSpotPickedToast);
      return;
    }

    if (studio.annotateMode === 'StickyNote') {
      studio.queueAnnotation({
        page_index: pageIndex,
        kind: 'StickyNote',
        rect: [left, Math.max(0, top - 22), left + 22, top],
        color_rgb: studio.annotateColorRgb,
        opacity: 1.0,
        contents: i18n.msg.annotateDefaultNoteText,
        author: studio.annotAuthor,
      });
      return;
    }

    if (Math.abs(x1 - x0) < 0.01 || Math.abs(y1 - y0) < 0.01) return;
    if (studio.annotateMode === 'redact') {
      studio.queueRedactionRegion({
        page_index: pageIndex,
        rect: { left, bottom, right, top },
        label: null,
        fill_rgb: [20, 24, 30],
      });
    } else {
      studio.queueAnnotation({
        page_index: pageIndex,
        kind: studio.annotateMode,
        rect: [left, bottom, right, top],
        color_rgb: studio.annotateColorRgb,
        opacity: studio.annotateMode === 'Highlight' ? 0.42 : 1.0,
        contents: studio.annotateMode === 'FreeText' ? i18n.msg.annotateDefaultNoteText : '',
        author: studio.annotAuthor,
      });
    }
  }

  async function placeStampAt(fx: number, fy: number): Promise<void> {
    if (!studio.activeStampToPlace) return;
    const stamp = studio.activeStampToPlace;
    try {
      const outPath = await pickSavePdfDialog(`signed-${docTitle}`);
      if (!outPath) return;
      const center = normFracToPdfPoint(fx, fy);
      const w = studio.stampWidthPt;
      const h = Math.round(w * (stamp.heightPt / Math.max(1, stamp.widthPt)));
      const pngBytes = await dataUrlToPngBytes(stamp.dataUrl);
      const password = studio.activeDoc?.password ?? null;
      await applyStampBytes(
        docPath,
        pngBytes,
        {
          page_index: pageIndex,
          rect: {
            left: center.x - w / 2,
            bottom: center.y - h / 2,
            right: center.x + w / 2,
            top: center.y + h / 2,
          },
          remove_white_bg: stamp.removeWhiteBg,
          white_threshold: 235,
          opacity: 0.95,
        },
        outPath,
        password,
      );
      studio.activeStampToPlace = null;
      studio.showToast(i18n.msg.signStampedSuccess);
      if (!outPath.startsWith('preview://')) {
        await studio.openOrReloadPath(outPath, password);
      }
    } catch (err) {
      studio.showToast(String(err));
    }
  }
</script>

<div
  class="tool-overlay"
  role="presentation"
  onpointerdown={handlePointerDown}
  onpointermove={handlePointerMove}
  onpointerup={handlePointerUp}
  onpointercancel={() => {
    stampTapStart = null;
    dragBox = null;
  }}
>
  {#if studio.activeLens === 'annotate'}
    {#each studio.pendingRedactions.filter((r) => r.page_index === pageIndex) as box (box.uid)}
      {@const pct = pdfRectToOverlayPct(box.rect)}
      <div
        class="redact-preview"
        style:left={`${pct.left}%`}
        style:top={`${pct.top}%`}
        style:width={`${pct.width}%`}
        style:height={`${pct.height}%`}
      >
        {#if box.label}<span>{box.label}</span>{/if}
      </div>
    {/each}

    {#each studio.pendingAnnotations.filter((a) => a.page_index === pageIndex) as ann (ann.uid)}
      {@const pct = pdfRectToOverlayPct({
        left: ann.rect[0],
        bottom: ann.rect[1],
        right: ann.rect[2],
        top: ann.rect[3],
      })}
      {@const rgb = `${ann.color_rgb[0]}, ${ann.color_rgb[1]}, ${ann.color_rgb[2]}`}
      <div
        class="annot-preview"
        class:underline={ann.kind === 'Underline'}
        class:note={ann.kind === 'StickyNote' || ann.kind === 'FreeText'}
        style:left={`${pct.left}%`}
        style:top={`${pct.top}%`}
        style:width={`${pct.width}%`}
        style:height={`${pct.height}%`}
        style:border-color={`rgb(${rgb})`}
        style:background={ann.kind === 'Highlight'
          ? `rgba(${rgb}, 0.35)`
          : ann.kind === 'FreeText'
            ? 'rgba(255, 252, 232, 0.9)'
            : `rgba(${rgb}, 0.16)`}
      >
        {#if (ann.kind === 'StickyNote' || ann.kind === 'FreeText') && ann.contents}
          <span class="annot-label">{ann.contents}</span>
        {/if}
      </div>
    {/each}
  {:else if studio.activeLens === 'sign' && studio.pickedSignatureSpot?.pageIndex === pageIndex}
    {@const sig = studio.pickedSignatureSpot.rect}
    {@const pct = pdfRectToOverlayPct({ left: sig[0], bottom: sig[1], right: sig[2], top: sig[3] })}
    <div
      class="sig-spot-preview"
      style:left={`${pct.left}%`}
      style:top={`${pct.top}%`}
      style:width={`${pct.width}%`}
      style:height={`${pct.height}%`}
    ></div>
  {/if}
  {#if dragBox}
    <div
      class="redact-preview drafting"
      class:annot-draft={studio.activeLens === 'annotate' && studio.annotateMode !== 'redact'}
      style:left={`${Math.min(dragBox.x0, dragBox.x1) * 100}%`}
      style:top={`${Math.min(dragBox.y0, dragBox.y1) * 100}%`}
      style:width={`${Math.abs(dragBox.x1 - dragBox.x0) * 100}%`}
      style:height={`${Math.abs(dragBox.y1 - dragBox.y0) * 100}%`}
    ></div>
  {/if}
</div>

<style>
  .tool-overlay { position: absolute; inset: 0; cursor: crosshair; touch-action: none; }
  .redact-preview { position: absolute; border: 2px solid var(--danger); background: rgba(20, 24, 30, 0.72); color: #ffffff; font-size: 11px; font-weight: 600; display: flex; align-items: center; justify-content: center; pointer-events: none; }
  .redact-preview.drafting { background: rgba(185, 28, 28, 0.24); }
  .redact-preview.annot-draft { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 22%, transparent); }
  .annot-preview { position: absolute; pointer-events: none; border: 1px solid transparent; border-radius: 2px; overflow: hidden; }
  .annot-preview.underline { border-width: 0 0 2.5px 0; background: transparent !important; }
  .annot-preview.note { border-width: 1.5px; padding: 2px 4px; color: #161a1e; font-size: 10.5px; font-weight: 500; }
  .annot-label { display: -webkit-box; line-clamp: 2; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .sig-spot-preview { position: absolute; pointer-events: none; border: 2px dashed var(--accent); background: color-mix(in srgb, var(--accent) 22%, transparent); border-radius: 4px; }
</style>
