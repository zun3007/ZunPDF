<script lang="ts">
  import { onDestroy } from 'svelte';
  import { i18n } from '../i18n/index.svelte';
  import { renderPagePreviewDataUrl } from '../lib/ipc_stage';
  import type { PageNumberPosition } from '../lib/types';

  interface Props {
    docId: number;
    pageIndex: number;
    mode: 'watermark' | 'numbers';
    wmText: string;
    wmOpacity: number;
    wmAngle: number;
    wmColorHex: string;
    wmFontSize: number;
    numPrefix: string;
    numStart: number;
    numPad: number;
    numPos: PageNumberPosition;
  }

  let {
    docId, pageIndex, mode, wmText, wmOpacity, wmAngle, wmColorHex, wmFontSize,
    numPrefix, numStart, numPad, numPos,
  }: Props = $props();

  let previewUrl = $state('');
  let loading = $state(false);
  let debounceTimer: number | null = null;
  let reqSeq = 0;

  $effect(() => {
    const _key = `${docId}:${pageIndex}:${mode}:${wmText}:${wmOpacity}:${wmAngle}:${wmColorHex}:${wmFontSize}:${numPrefix}:${numStart}:${numPad}:${numPos}`;
    void _key;
    if (debounceTimer !== null) window.clearTimeout(debounceTimer);
    loading = true;
    const seq = ++reqSeq;
    debounceTimer = window.setTimeout(() => {
      debounceTimer = null;
      void renderPagePreviewDataUrl(docId, pageIndex, 72)
        .then((url) => {
          if (seq === reqSeq) previewUrl = url;
        })
        .catch(() => {
          if (seq === reqSeq) previewUrl = '';
        })
        .finally(() => {
          if (seq === reqSeq) loading = false;
        });
    }, 180);
  });

  onDestroy(() => {
    if (debounceTimer !== null) window.clearTimeout(debounceTimer);
  });

  const formattedNum = $derived(
    `${numPrefix}${String(Math.max(1, Math.floor(Number(numStart) || 1))).padStart(Math.min(8, Math.max(1, Math.floor(Number(numPad) || 1))), '0')}`,
  );
</script>

<div class="tool-preview-box">
  <span class="preview-cap">{loading ? i18n.msg.previewLoading : i18n.msg.watermarkPreviewTitle}</span>
  <div class="preview-sheet">
    {#if previewUrl}
      <img src={previewUrl} alt={i18n.msg.watermarkPreviewTitle} class="preview-img" />
    {:else}
      <div class="preview-paper-fallback" aria-hidden="true"></div>
    {/if}
    {#if mode === 'watermark' && wmText.trim()}
      <span
        class="wm-overlay"
        style:color={wmColorHex}
        style:opacity={wmOpacity}
        style:font-size={`${Math.max(10, Math.min(28, wmFontSize * 0.34))}px`}
        style:transform={`translate(-50%, -50%) rotate(${-wmAngle}deg)`}
      >{wmText}</span>
    {:else if mode === 'numbers'}
      <span
        class="num-overlay tabular-nums"
        class:bottom-center={numPos === 'BottomCenter'}
        class:bottom-right={numPos === 'BottomRight'}
        class:top-right={numPos === 'TopRight'}
      >{formattedNum}</span>
    {/if}
  </div>
</div>

<style>
  .tool-preview-box { display: flex; flex-direction: column; align-items: center; gap: 6px; padding: 10px; border-radius: 9px; border: 1px solid var(--border); background: var(--bg-desk); }
  .preview-cap { font-size: 12px; color: var(--ink-muted); }
  .preview-sheet { position: relative; width: 148px; height: 208px; background: #ffffff; border: 1px solid var(--border-strong); border-radius: 4px; overflow: hidden; box-shadow: var(--shadow-paper); }
  .preview-img, .preview-paper-fallback { width: 100%; height: 100%; object-fit: contain; display: block; background: #ffffff; }
  .wm-overlay { position: absolute; left: 50%; top: 50%; font-weight: 700; white-space: nowrap; pointer-events: none; user-select: none; }
  .num-overlay { position: absolute; font-size: 10px; font-weight: 600; color: #18181c; pointer-events: none; }
  .num-overlay.bottom-center { bottom: 8px; left: 50%; transform: translateX(-50%); }
  .num-overlay.bottom-right { bottom: 8px; right: 10px; }
  .num-overlay.top-right { top: 8px; right: 10px; }
</style>
