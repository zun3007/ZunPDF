<script lang="ts">
  import { i18n } from '../i18n/index.svelte';
  import { dataUrlToPngBytes } from '../lib/ipc_office';
  import { studio } from '../lib/store.svelte';
  import type { PageMetrics, PdfRect } from '../lib/types';
  import { effectiveBox, nativeRotationDeg } from '../lib/viewport_math';

  interface Props {
    pageIndex: number;
    metric: PageMetrics;
    viewRotation: number;
    passive?: boolean;
  }

  let { pageIndex, metric, viewRotation, passive = false }: Props = $props();

  let dragBox = $state<{ x0: number; y0: number; x1: number; y1: number } | null>(null);
  let stampTapStart = $state<{ x: number; y: number } | null>(null);
  let hoverPos = $state<{ fx: number; fy: number } | null>(null);
  let stagingStamp = $state(false);

  const box = $derived(effectiveBox(metric));
  const totalRot = $derived((nativeRotationDeg(metric.rotation) + viewRotation) % 360);
  const ghostMetrics = $derived.by(() => {
    const stamp = studio.activeStampToPlace;
    if (!stamp || !hoverPos || studio.activeLens !== 'sign') return null;
    const pageW = Math.max(1, box.right - box.left);
    const pageH = Math.max(1, box.top - box.bottom);
    const wPt = studio.stampWidthPt;
    const hPt = Math.round(wPt * (stamp.heightPt / Math.max(1, stamp.widthPt)));
    const wPct = Math.min(80, (wPt / pageW) * 100);
    const hPct = Math.min(80, (hPt / pageH) * 100);
    return {
      dataUrl: stamp.dataUrl,
      label: stamp.label,
      leftPct: hoverPos.fx * 100 - wPct / 2,
      topPct: hoverPos.fy * 100 - hPct / 2,
      wPct,
      hPct,
    };
  });

  function normFracToPdfPoint(fx: number, fy: number): { x: number; y: number } {
    const w = box.right - box.left;
    const h = box.top - box.bottom;
    if (totalRot === 90) return { x: box.left + fy * w, y: box.bottom + fx * h };
    if (totalRot === 180) return { x: box.right - fx * w, y: box.bottom + fy * h };
    if (totalRot === 270) return { x: box.right - fy * w, y: box.top - fx * h };
    return { x: box.left + fx * w, y: box.top - fy * h };
  }

  function pdfPointToNormFrac(x: number, y: number): { fx: number; fy: number } {
    const w = Math.max(1, box.right - box.left);
    const h = Math.max(1, box.top - box.bottom);
    if (totalRot === 90) return { fx: (y - box.bottom) / h, fy: (x - box.left) / w };
    if (totalRot === 180) return { fx: (box.right - x) / w, fy: (y - box.bottom) / h };
    if (totalRot === 270) return { fx: (box.top - y) / h, fy: (box.right - x) / w };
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

  function eventNormPos(e: PointerEvent): { fx: number; fy: number } {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    return {
      fx: Math.max(0, Math.min(1, (e.clientX - r.left) / Math.max(1, r.width))),
      fy: Math.max(0, Math.min(1, (e.clientY - r.top) / Math.max(1, r.height))),
    };
  }

  function handlePointerDown(e: PointerEvent): void {
    if (passive || e.button !== 0) return;
    const { fx, fy } = eventNormPos(e);
    if (studio.activeLens === 'sign' && studio.activeStampToPlace) {
      stampTapStart = { x: e.clientX, y: e.clientY };
      return;
    }
    if (studio.activeLens === 'annotate' || (studio.activeLens === 'sign' && studio.pickSignatureSpotActive)) {
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
      dragBox = { x0: fx, y0: fy, x1: fx, y1: fy };
    }
  }

  function handlePointerMove(e: PointerEvent): void {
    if (passive) return;
    const { fx, fy } = eventNormPos(e);
    if (studio.activeLens === 'sign' && studio.activeStampToPlace) {
      hoverPos = { fx, fy };
    }
    if (dragBox) {
      dragBox = { ...dragBox, x1: fx, y1: fy };
    }
  }

  function handlePointerUp(e: PointerEvent): void {
    if (passive) return;
    if (stampTapStart && studio.activeLens === 'sign' && studio.activeStampToPlace) {
      const dist = Math.hypot(e.clientX - stampTapStart.x, e.clientY - stampTapStart.y);
      stampTapStart = null;
      if (dist < 8) {
        const { fx, fy } = eventNormPos(e);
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
        Math.abs(x1 - x0) < 0.015 ? [left, Math.max(0, bottom - 48), left + 180, bottom] : [left, bottom, right, top];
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
    const stamp = studio.activeStampToPlace;
    if (!stamp || stagingStamp) return;
    stagingStamp = true;
    try {
      const center = normFracToPdfPoint(fx, fy);
      const w = studio.stampWidthPt;
      const h = Math.round(w * (stamp.heightPt / Math.max(1, stamp.widthPt)));
      const pngBytes = await dataUrlToPngBytes(stamp.dataUrl);
      const ok = await studio.stageTabStamp(pageIndex, pngBytes, [
        center.x - w / 2,
        center.y - h / 2,
        center.x + w / 2,
        center.y + h / 2,
      ]);
      if (ok) {
        studio.activeStampToPlace = null;
        hoverPos = null;
      }
    } catch (err) {
      studio.showToast(String(err));
    } finally {
      stagingStamp = false;
    }
  }
</script>

<div
  class="tool-overlay"
  class:passive
  role="presentation"
  onpointerdown={handlePointerDown}
  onpointermove={handlePointerMove}
  onpointerup={handlePointerUp}
  onpointerleave={() => (hoverPos = null)}
  onpointercancel={() => { stampTapStart = null; dragBox = null; hoverPos = null; }}
>
  {#if studio.activeLens === 'annotate'}
    {#each studio.pendingRedactions.filter((r) => r.page_index === pageIndex) as rBox (rBox.uid)}
      {@const pct = pdfRectToOverlayPct(rBox.rect)}
      <div class="redact-preview" style:left={`${pct.left}%`} style:top={`${pct.top}%`} style:width={`${pct.width}%`} style:height={`${pct.height}%`}>
        {#if rBox.label}<span>{rBox.label}</span>{/if}
      </div>
    {/each}

    {#each studio.pendingAnnotations.filter((a) => a.page_index === pageIndex) as ann (ann.uid)}
      {@const pct = pdfRectToOverlayPct({ left: ann.rect[0], bottom: ann.rect[1], right: ann.rect[2], top: ann.rect[3] })}
      {@const rgb = `${ann.color_rgb[0]}, ${ann.color_rgb[1]}, ${ann.color_rgb[2]}`}
      <div
        class="annot-preview"
        class:underline={ann.kind === 'Underline'}
        class:note={ann.kind === 'StickyNote' || ann.kind === 'FreeText'}
        style:left={`${pct.left}%`} style:top={`${pct.top}%`} style:width={`${pct.width}%`} style:height={`${pct.height}%`}
        style:border-color={`rgb(${rgb})`}
        style:background={ann.kind === 'Highlight' ? `rgba(${rgb}, 0.35)` : ann.kind === 'FreeText' ? 'rgba(255, 252, 232, 0.9)' : `rgba(${rgb}, 0.16)`}
      >
        {#if (ann.kind === 'StickyNote' || ann.kind === 'FreeText') && ann.contents}
          <span class="annot-label">{ann.contents}</span>
        {/if}
      </div>
    {/each}
  {/if}

  {#if studio.pickedSignatureSpot?.pageIndex === pageIndex}
    {@const sig = studio.pickedSignatureSpot.rect}
    {@const pct = pdfRectToOverlayPct({ left: sig[0], bottom: sig[1], right: sig[2], top: sig[3] })}
    <div class="sig-spot-preview" style:left={`${pct.left}%`} style:top={`${pct.top}%`} style:width={`${pct.width}%`} style:height={`${pct.height}%`}></div>
  {/if}

  {#if ghostMetrics}
    <img
      class="stamp-ghost"
      src={ghostMetrics.dataUrl}
      alt={ghostMetrics.label}
      style:left={`${ghostMetrics.leftPct}%`}
      style:top={`${ghostMetrics.topPct}%`}
      style:width={`${ghostMetrics.wPct}%`}
      style:height={`${ghostMetrics.hPct}%`}
    />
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
  .tool-overlay { position: absolute; inset: 0; z-index: 6; cursor: crosshair; touch-action: none; }
  .tool-overlay.passive { z-index: 4; pointer-events: none; cursor: default; }
  .redact-preview {
    position: absolute; border: 2px solid var(--danger); background: rgba(20, 24, 30, 0.72); color: #ffffff;
    font-size: 11px; font-weight: 600; display: flex; align-items: center; justify-content: center; pointer-events: none;
  }
  .redact-preview.drafting { background: rgba(185, 28, 28, 0.24); }
  .redact-preview.annot-draft { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 22%, transparent); }
  .annot-preview { position: absolute; pointer-events: none; border: 1px solid transparent; border-radius: 2px; overflow: hidden; }
  .annot-preview.underline { border-width: 0 0 2.5px 0; background: transparent !important; }
  .annot-preview.note { border-width: 1.5px; padding: 2px 4px; color: #161a1e; font-size: 10.5px; font-weight: 500; }
  .annot-label { display: -webkit-box; line-clamp: 2; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .sig-spot-preview { position: absolute; pointer-events: none; border: 2px dashed var(--accent); background: color-mix(in srgb, var(--accent) 22%, transparent); border-radius: 4px; }
  .stamp-ghost { position: absolute; pointer-events: none; opacity: 0.65; object-fit: contain; filter: drop-shadow(0 2px 6px rgba(0, 0, 0, 0.2)); }
</style>
