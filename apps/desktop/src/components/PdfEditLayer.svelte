<script lang="ts">
  import { onDestroy } from 'svelte';
  import { Download } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import {
    buildTextEditCommit,
    findOverlappingEditBlock,
    makeManualEditBlock,
    rgbTupleToHex,
  } from '../lib/doc_mutations';
  import {
    clampEditNormPct,
    computeMaxBoundWidthPct,
    makeSingleClickEditBlock,
    mergeFontChoices,
    widenBlockMaxRightPt,
    type TextAlignMode,
  } from '../lib/edit_helpers';
  import { inspectEditableBlocks, ocrPageEditableBlocks } from '../lib/ipc_edit';
  import { ensureOcrPack } from '../lib/ipc_stage';
  import { studio } from '../lib/store.svelte';
  import type { EditableTextBlock, PageMetrics, PdfRect } from '../lib/types';
  import { effectiveBox, nativeRotationDeg, normalizedBoxToPdfRect } from '../lib/viewport_math';
  import EditMiniToolbar from './EditMiniToolbar.svelte';

  interface Props {
    docId: number;
    pageIndex: number;
    metric: PageMetrics;
    viewRotation: number;
    heightPx: number;
    versionBump?: number;
    initialTargetRect?: PdfRect | null;
    onAfterEdit?: () => void;
    onAddonInstalled?: () => void;
  }

  let {
    docId, pageIndex, metric, viewRotation, heightPx, versionBump = 0,
    initialTargetRect = null, onAfterEdit, onAddonInstalled,
  }: Props = $props();

  let loadSeq = 0;
  let prevPageKey = '';
  let isComposing = $state(false);
  let destroyed = false;
  let inflightCommit: Promise<boolean> | null = null;
  let transitionChain: Promise<void> = Promise.resolve();
  onDestroy(() => { destroyed = true; });

  let blocks = $state<EditableTextBlock[]>([]);
  let loading = $state(false);
  let ocrAddonMissing = $state(false);
  let installingAddon = $state(false);
  let committing = $state(false);
  let activeBlock = $state<EditableTextBlock | null>(null);
  let draftText = $state('');
  let draftFontFamily = $state('Arial');
  let draftFontSizePt = $state(12);
  let draftBold = $state(false);
  let draftItalic = $state(false);
  let draftAlign = $state<TextAlignMode>('left');
  let initialAlign: TextAlignMode = 'left';
  let draftColorHex = $state('#18181c');
  let dragBox = $state<{ x0: number; y0: number; x1: number; y1: number } | null>(null);
  let widening = $state(false);
  let widenRightPct = $state<number | null>(null);
  let layerEl = $state<HTMLDivElement | null>(null);
  let editorEl = $state<HTMLDivElement | null>(null);
  let toolbarEl = $state<HTMLDivElement | null>(null);

  const box = $derived(effectiveBox(metric));
  const totalRot = $derived((nativeRotationDeg(metric.rotation) + viewRotation) % 360);
  const pageHeightPt = $derived(Math.max(1, box.top - box.bottom));
  const fontChoices = $derived(mergeFontChoices(studio.systemFonts));

  function openEditorForBlock(blk: EditableTextBlock): void {
    activeBlock = blk;
    draftText = blk.text;
    draftFontFamily = blk.font_family || 'Arial';
    draftFontSizePt = Math.max(6, Math.min(72, Math.round(blk.font_size_pt || 12)));
    draftBold = blk.is_bold;
    draftItalic = blk.is_italic;
    initialAlign = draftAlign = 'left';
    widenRightPct = null;
    draftColorHex = rgbTupleToHex(blk.text_color_rgb);
    void studio.ensureSystemFonts();
    queueMicrotask(() => {
      if (editorEl) { editorEl.textContent = blk.text; editorEl.focus(); }
    });
  }

  function switchOrOpenBlock(blk: EditableTextBlock): void {
    transitionChain = transitionChain
      .then(async () => {
        if (activeBlock && activeBlock.block_id !== blk.block_id) {
          const ok = await applyActiveEdit();
          if (!ok) return;
          await loadEditableBlocks();
        }
        if (destroyed) return;
        const fresh =
          blocks.find((b) => b.block_id === blk.block_id) ??
          findOverlappingEditBlock(blocks, blk.rect) ??
          blk;
        openEditorForBlock(fresh);
      })
      .catch(() => undefined);
  }

  async function loadEditableBlocks(): Promise<void> {
    const seq = ++loadSeq;
    loading = true;
    ocrAddonMissing = false;
    try {
      const vecBlocks = await inspectEditableBlocks(docId, pageIndex);
      if (destroyed || seq !== loadSeq) return;
      if (vecBlocks.length > 0) {
        blocks = vecBlocks;
        return;
      }
      const ocrBlocks = await ocrPageEditableBlocks(docId, pageIndex);
      if (destroyed || seq !== loadSeq) return;
      blocks = ocrBlocks;
    } catch (err) {
      if (destroyed || seq !== loadSeq) return;
      const msg = String(err);
      if (msg.includes('OCR_ADDON_MISSING')) {
        ocrAddonMissing = true;
        blocks = [];
      } else {
        studio.showToast(msg);
      }
    } finally {
      if (!destroyed && seq === loadSeq) loading = false;
    }
  }

  $effect(() => {
    const pageKey = `${docId}:${pageIndex}`;
    void versionBump;
    const ready = studio.lastOcrReady;
    const ocrTriggeredHere = ready && ready.docId === docId && ready.pageIndex === pageIndex;
    if (pageKey !== prevPageKey) {
      prevPageKey = pageKey;
      activeBlock = null;
    }
    if (!activeBlock || ocrTriggeredHere) void loadEditableBlocks();
  });

  $effect(() => {
    if (!initialTargetRect || loading || activeBlock) return;
    const matched = findOverlappingEditBlock(blocks, initialTargetRect);
    const backdrop = blocks.some((b) => b.backdrop === 'RawScan') ? 'RawScan' : 'VectorDigital';
    openEditorForBlock(matched ?? makeManualEditBlock(pageIndex, initialTargetRect, box, backdrop));
  });

  $effect(() => {
    const owner = `${docId}:${pageIndex}`;
    if (!activeBlock) {
      studio.registerInlineEditFlusher(owner, null);
      return;
    }
    studio.registerInlineEditFlusher(owner, async () => { await applyActiveEdit(); });
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as HTMLElement | null;
      if (editorEl?.contains(target) || toolbarEl?.contains(target) || target?.closest('.edit-block-hit') || target?.closest('.widen-handle')) return;
      void applyActiveEdit();
    };
    window.addEventListener('pointerdown', onPointerDown, true);
    return () => {
      studio.registerInlineEditFlusher(owner, null);
      window.removeEventListener('pointerdown', onPointerDown, true);
    };
  });

  async function applyActiveEdit(): Promise<boolean> {
    if (inflightCommit) return inflightCommit;
    if (!activeBlock || committing) return true;
    const blk = activeBlock;
    const nextText = (editorEl?.innerText ?? draftText).replace(/\r\n/g, '\n');
    const unchanged =
      nextText === blk.text &&
      draftFontFamily === (blk.font_family || 'Arial') &&
      draftFontSizePt === Math.round(blk.font_size_pt || 12) &&
      draftBold === blk.is_bold &&
      draftItalic === blk.is_italic && draftAlign === initialAlign &&
      draftColorHex.toLowerCase() === rgbTupleToHex(blk.text_color_rgb).toLowerCase();
    if (unchanged || (!blk.text && !nextText.trim())) {
      cancelActiveEdit();
      return true;
    }

    const commit = buildTextEditCommit(
      blk, nextText, draftFontFamily, draftFontSizePt, draftBold, draftItalic, draftColorHex, draftAlign,
    );
    committing = true;
    const run = (async (): Promise<boolean> => {
      try {
        const ok = await studio.commitInlineTextEdit(commit, docId);
        if (ok) {
          if (activeBlock?.block_id === blk.block_id) activeBlock = null;
          onAfterEdit?.();
        }
        return ok;
      } finally {
        committing = false;
        inflightCommit = null;
      }
    })();
    inflightCommit = run;
    return run;
  }

  async function deleteActiveBlock(): Promise<void> {
    if (!activeBlock || committing) return;
    const blk = activeBlock;
    if (!blk.text && blk.source_object_indices.length === 0) {
      cancelActiveEdit();
      return;
    }
    const commit = buildTextEditCommit(
      blk, '', draftFontFamily, draftFontSizePt, draftBold, draftItalic, draftColorHex, draftAlign,
    );
    committing = true;
    try {
      const ok = await studio.commitInlineTextEdit(commit, docId);
      if (ok) {
        if (activeBlock?.block_id === blk.block_id) activeBlock = null;
        onAfterEdit?.();
      }
    } finally {
      committing = false;
    }
  }

  function cancelActiveEdit(): void {
    activeBlock = null;
    studio.editTargetHint = null;
  }

  async function handleInstallOcrPack(): Promise<void> {
    installingAddon = true;
    try {
      await ensureOcrPack();
      ocrAddonMissing = false;
      studio.showToast(i18n.msg.addonInstalledOk);
      onAddonInstalled?.();
      await loadEditableBlocks();
    } catch (err) {
      studio.showToast(String(err));
    } finally {
      installingAddon = false;
    }
  }

  function handleLayerPointerDown(event: PointerEvent): void {
    if (event.button !== 0 || activeBlock || event.target !== layerEl || !layerEl) return;
    const r = layerEl.getBoundingClientRect();
    const fx = Math.max(0, Math.min(1, (event.clientX - r.left) / Math.max(1, r.width)));
    const fy = Math.max(0, Math.min(1, (event.clientY - r.top) / Math.max(1, r.height)));
    layerEl.setPointerCapture(event.pointerId);
    dragBox = { x0: fx, y0: fy, x1: fx, y1: fy };
  }

  function handleLayerPointerMove(event: PointerEvent): void {
    if (widening && activeBlock && layerEl) {
      const r = layerEl.getBoundingClientRect();
      const fx = Math.max(0.05, Math.min(0.99, (event.clientX - r.left) / Math.max(1, r.width)));
      widenRightPct = fx * 100;
      activeBlock = widenBlockMaxRightPt(activeBlock, box, totalRot, fx);
      return;
    }
    if (!dragBox || !layerEl) return;
    const r = layerEl.getBoundingClientRect();
    dragBox = {
      ...dragBox,
      x1: Math.max(0, Math.min(1, (event.clientX - r.left) / Math.max(1, r.width))),
      y1: Math.max(0, Math.min(1, (event.clientY - r.top) / Math.max(1, r.height))),
    };
  }

  function handleLayerPointerUp(event: PointerEvent): void {
    if (widening) {
      widening = false;
      return;
    }
    if (!dragBox) return;
    if (layerEl?.hasPointerCapture(event.pointerId)) layerEl.releasePointerCapture(event.pointerId);
    const { x0, y0, x1, y1 } = dragBox;
    dragBox = null;
    const backdrop = blocks.some((b) => b.backdrop === 'RawScan') ? 'RawScan' : 'VectorDigital';
    if (Math.abs(x1 - x0) < 0.015 && Math.abs(y1 - y0) < 0.012) {
      switchOrOpenBlock(makeSingleClickEditBlock(pageIndex, x0, y0, box, totalRot, backdrop));
      return;
    }
    const rect = normalizedBoxToPdfRect({ left: x0, top: y0, right: x1, bottom: y1 }, box, totalRot);
    switchOrOpenBlock(makeManualEditBlock(pageIndex, rect, box, backdrop));
  }

  function handleEditorKeydown(event: KeyboardEvent): void {
    if (isComposing || event.isComposing || event.keyCode === 229) return;
    if ((event.ctrlKey || event.metaKey) && event.key === 'Enter') {
      event.preventDefault(); void applyActiveEdit();
    } else if (event.key === 'Escape') {
      event.preventDefault(); cancelActiveEdit();
    }
  }
</script>

<div
  class="edit-layer"
  bind:this={layerEl}
  role="region"
  aria-label={i18n.msg.editHintBanner}
  onpointerdown={handleLayerPointerDown}
  onpointermove={handleLayerPointerMove}
  onpointerup={handleLayerPointerUp}
  onpointercancel={() => { dragBox = null; widening = false; }}
>
  {#if loading}
    <div class="edit-status-pill" role="status" aria-live="polite">{i18n.msg.editScanDetecting}</div>
  {:else if ocrAddonMissing}
    <div class="ocr-missing-banner" role="region" aria-label={i18n.msg.editAddonMissingNote}>
      <span>{i18n.msg.editAddonMissingNote}</span>
      <button type="button" class="ocr-install-cta" disabled={installingAddon} onclick={handleInstallOcrPack}>
        <Download size={13} />
        <span>{installingAddon ? i18n.msg.addonInstalling : i18n.msg.editInstallOcrNow}</span>
      </button>
    </div>
  {/if}

  {#each blocks as blk (blk.block_id)}
    {#if activeBlock?.block_id !== blk.block_id}
      {@const pos = clampEditNormPct(blk.rect, box, totalRot)}
      <button
        type="button"
        class="edit-block-hit"
        aria-label={blk.text || i18n.msg.ctxEditLine}
        style:left={`${pos.leftPct}%`} style:top={`${pos.topPct}%`}
        style:width={`${pos.widthPct}%`} style:height={`${pos.heightPct}%`}
        onclick={() => switchOrOpenBlock(blk)}
      ></button>
    {/if}
  {/each}

  {#if dragBox}
    <div
      class="edit-drag-box"
      style:left={`${Math.min(dragBox.x0, dragBox.x1) * 100}%`}
      style:top={`${Math.min(dragBox.y0, dragBox.y1) * 100}%`}
      style:width={`${Math.abs(dragBox.x1 - dragBox.x0) * 100}%`}
      style:height={`${Math.abs(dragBox.y1 - dragBox.y0) * 100}%`}
    ></div>
  {/if}

  {#if activeBlock}
    {@const pos = clampEditNormPct(activeBlock.rect, box, totalRot)}
    {@const maxWidthPct = Math.min(100 - pos.leftPct, computeMaxBoundWidthPct(activeBlock, box, totalRot, pos.leftPct, pos.widthPct, widenRightPct))}
    {@const scaledFontPx = Math.max(12, Number(((draftFontSizePt / pageHeightPt) * heightPx).toFixed(1)))}

    <EditMiniToolbar
      bind:toolbarEl
      leftPct={pos.leftPct}
      topPct={pos.topPct}
      heightPct={pos.heightPct}
      {heightPx}
      {fontChoices}
      bind:draftFontFamily
      bind:draftFontSizePt
      bind:draftBold
      bind:draftItalic
      bind:draftAlign
      bind:draftColorHex
      {committing}
      onDelete={() => void deleteActiveBlock()}
      onApply={() => void applyActiveEdit()}
      onCancel={cancelActiveEdit}
    />

    <div
      class="inline-editor-wrap"
      style:left={`${pos.leftPct}%`} style:top={`${pos.topPct}%`} style:width={draftAlign === 'left' ? undefined : `${maxWidthPct}%`}
      style:min-width={`${pos.widthPct}%`} style:max-width={`${maxWidthPct}%`} style:min-height={`${pos.heightPct}%`}
    >
      <div
        bind:this={editorEl}
        class="inline-editor"
        contenteditable="true"
        role="textbox"
        tabindex="0"
        aria-multiline="true"
        aria-label={i18n.msg.lensEdit}
        style:font-family={draftFontFamily} style:font-size={`${scaledFontPx}px`}
        style:font-weight={draftBold ? '700' : '400'} style:font-style={draftItalic ? 'italic' : 'normal'}
        style:text-align={draftAlign}
        style:color={draftColorHex}
        style:background-color={`rgb(${activeBlock.sampled_bg_rgb[0]}, ${activeBlock.sampled_bg_rgb[1]}, ${activeBlock.sampled_bg_rgb[2]})`}
        oncompositionstart={() => (isComposing = true)}
        oncompositionend={() => { isComposing = false; if (editorEl) draftText = editorEl.innerText; }}
        oninput={(e) => (draftText = (e.currentTarget as HTMLDivElement).innerText)}
        onkeydown={handleEditorKeydown}
      ></div>
      <button
        type="button"
        class="widen-handle"
        aria-label={i18n.msg.editWidenBox}
        title={i18n.msg.editWidenBox}
        onpointerdown={(e) => { e.stopPropagation(); widening = true; }}
      ></button>
    </div>
  {/if}
</div>

<style>
  .edit-layer { position: absolute; inset: 0; z-index: 6; cursor: crosshair; }
  .edit-status-pill {
    position: absolute; top: 10px; left: 50%; transform: translateX(-50%); z-index: 12;
    padding: 5px 12px; border-radius: 999px; border: 1px solid var(--border-strong);
    background-color: var(--bg-chrome); color: var(--ink); font-size: 12px; font-weight: 500; box-shadow: var(--shadow-paper);
  }
  .ocr-missing-banner {
    position: absolute; top: 10px; left: 50%; transform: translateX(-50%); z-index: 12;
    display: flex; align-items: center; gap: 10px; max-width: 92%; padding: 7px 12px;
    border-radius: 8px; border: 1px solid var(--border-strong); background-color: var(--warn-soft);
    color: var(--warn-ink); font-size: 12px; font-weight: 500; box-shadow: var(--shadow-paper);
  }
  .ocr-install-cta {
    display: inline-flex; align-items: center; gap: 5px; padding: 5px 10px; border: none; border-radius: 6px;
    background-color: var(--accent); color: var(--accent-ink); font-size: 12px; font-weight: 600; cursor: pointer; flex-shrink: 0;
  }
  .edit-block-hit {
    position: absolute; padding: 0; border: 1px dashed color-mix(in srgb, var(--accent) 42%, transparent);
    border-radius: 2px; background: transparent; cursor: text; transition: border-color 110ms ease, background-color 110ms ease;
  }
  .edit-block-hit:hover, .edit-block-hit:focus-visible { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 10%, transparent); }
  .edit-drag-box { position: absolute; border: 1.5px dashed var(--accent); background: color-mix(in srgb, var(--accent) 12%, transparent); pointer-events: none; }
  .inline-editor-wrap { position: absolute; z-index: 14; display: flex; align-items: stretch; }
  .inline-editor {
    flex: 1; min-width: 100%; padding: 1px 3px; line-height: 1.15; border: 1.5px solid var(--accent);
    border-radius: 3px; white-space: pre-wrap; word-break: break-word; box-shadow: var(--shadow-paper);
    user-select: text; -webkit-user-select: text;
  }
  .widen-handle {
    position: relative; width: 12px; min-width: 12px; padding: 0; border: 1px solid var(--accent); border-left: none;
    border-radius: 0 4px 4px 0; background: var(--accent-soft); cursor: ew-resize;
  }
  .widen-handle::after { content: ''; position: absolute; left: 50%; top: 50%; width: 24px; height: 24px; transform: translate(-50%, -50%); }
</style>
