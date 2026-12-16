<script lang="ts">
  import { Copy, Highlighter, StickyNote, Table2 } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';

  interface Props {
    isTableGrid: boolean;
    onCopy: () => void;
    onHighlight: () => void;
    onNote: () => void;
    onCopyTable: () => void;
  }

  let { isTableGrid, onCopy, onHighlight, onNote, onCopyTable }: Props = $props();
</script>

<div class="selection-bar" role="toolbar" tabindex="-1" aria-label={i18n.msg.selectCopy}>
  <button type="button" class="sel-btn" onclick={onCopy}>
    <Copy size={14} /> <span>{i18n.msg.selectCopy}</span>
  </button>
  <button type="button" class="sel-btn" onclick={onHighlight}>
    <Highlighter size={14} /> <span>{i18n.msg.annotateHighlight}</span>
  </button>
  <button type="button" class="sel-btn" onclick={onNote}>
    <StickyNote size={14} /> <span>{i18n.msg.annotateNote}</span>
  </button>
  <button type="button" class="sel-btn primary" onclick={onCopyTable}>
    <Table2 size={14} /> <span>{isTableGrid ? i18n.msg.selectCopyTable : i18n.msg.selectExcel}</span>
  </button>
</div>

<style>
  .selection-bar {
    position: absolute; top: 12px; left: 50%; transform: translateX(-50%); z-index: 30; display: flex; align-items: center; gap: 8px;
    padding: 4px; border-radius: 10px; border: 1px solid var(--border); background-color: var(--bg-chrome); box-shadow: var(--shadow-float);
  }
  .sel-btn {
    min-height: 30px; padding: 0 11px; border: none; border-radius: 6px; background: transparent; color: var(--ink);
    font-size: 12px; font-weight: 500; display: inline-flex; align-items: center; gap: 6px; cursor: pointer; white-space: nowrap;
  }
  .sel-btn:hover { background-color: var(--bg-desk); }
  .sel-btn.primary { background-color: var(--accent); color: var(--accent-ink); font-weight: 600; }
</style>
