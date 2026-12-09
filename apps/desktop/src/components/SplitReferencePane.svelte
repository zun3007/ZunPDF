<script lang="ts">
  import { X } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { pageCanvasAction } from '../lib/canvas_action';
  import { studio } from '../lib/store.svelte';

  let {
    docId,
    pageIndex,
    widthPx,
    heightPx,
    rotation,
    version,
  }: {
    docId: number;
    pageIndex: number;
    widthPx: number;
    heightPx: number;
    rotation: number;
    version: number;
  } = $props();
</script>

<aside class="split-pane">
  <div class="split-header">
    <span>{i18n.msg.splitReference} · {i18n.msg.pageLabel} {pageIndex + 1}</span>
    <button
      type="button"
      class="split-close"
      onclick={() => (studio.splitViewEnabled = false)}
      aria-label={i18n.msg.cancel}
    >
      <X size={14} />
    </button>
  </div>
  <div class="split-scroll">
    <div class="paper-sheet" style:width={`${widthPx}px`} style:height={`${heightPx}px`}>
      <canvas
        class="page-canvas"
        use:pageCanvasAction={{
          docId,
          pageIndex,
          dpi: 110,
          version,
          rotation,
          priority: 1,
        }}
      ></canvas>
    </div>
  </div>
</aside>

<style>
  .split-pane {
    width: 42%;
    min-width: 280px;
    height: 100%;
    border-left: 1px solid var(--border);
    background-color: var(--bg-desk);
    display: flex;
    flex-direction: column;
  }

  .split-header {
    height: 36px;
    padding: 0 12px;
    background-color: var(--bg-chrome);
    border-bottom: 1px solid var(--border);
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12px;
    font-weight: 600;
  }

  .split-close {
    width: 28px;
    height: 28px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--ink-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .split-scroll {
    flex: 1;
    overflow: auto;
    padding: 16px;
    display: flex;
    justify-content: center;
    align-items: flex-start;
  }

  .paper-sheet {
    background-color: var(--bg-paper);
    box-shadow: var(--shadow-paper);
    border-radius: 2px;
    overflow: hidden;
    flex-shrink: 0;
  }

  .page-canvas {
    width: 100%;
    height: 100%;
    display: block;
    filter: var(--paper-filter);
  }
</style>
