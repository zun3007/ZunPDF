<script lang="ts">
  import { Copy, Highlighter, PencilLine, StickyNote, Table2 } from 'lucide-svelte';
  import { onMount } from 'svelte';
  import { i18n } from '../i18n/index.svelte';

  interface Props {
    x: number;
    y: number;
    selectedText: string;
    onCopy: () => void;
    onCopyExcel: () => void;
    onHighlight: () => void;
    onAddNote: () => void;
    onEditLine: () => void;
    onClose: () => void;
  }

  let { x, y, selectedText, onCopy, onCopyExcel, onHighlight, onAddNote, onEditLine, onClose }: Props =
    $props();
  let menuEl = $state<HTMLDivElement | null>(null);

  const clampedPos = $derived.by(() => {
    const vw = typeof window !== 'undefined' ? window.innerWidth : 1200;
    const vh = typeof window !== 'undefined' ? window.innerHeight : 800;
    return { left: Math.max(8, Math.min(x, vw - 228)), top: Math.max(8, Math.min(y, vh - 220)) };
  });

  onMount(() => {
    menuEl?.querySelector<HTMLButtonElement>('button:not([disabled])')?.focus({ preventScroll: true });
    const onPointerDown = (event: PointerEvent) => {
      if (menuEl && !menuEl.contains(event.target as Node)) onClose();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') { event.preventDefault(); onClose(); }
    };
    window.addEventListener('pointerdown', onPointerDown, true);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('keydown', onKeyDown);
    };
  });

  function handleMenuKeydown(event: KeyboardEvent): void {
    if (!menuEl || (event.key !== 'ArrowDown' && event.key !== 'ArrowUp')) return;
    event.preventDefault();
    const items = Array.from(menuEl.querySelectorAll<HTMLButtonElement>('button[role="menuitem"]:not([disabled])'));
    if (items.length === 0) return;
    const cur = items.indexOf(document.activeElement as HTMLButtonElement);
    const delta = event.key === 'ArrowDown' ? 1 : -1;
    items[((cur + delta) % items.length + items.length) % items.length]?.focus();
  }

  function runAction(fn: () => void): void {
    fn();
    onClose();
  }
</script>

<div
  bind:this={menuEl}
  class="ctx-menu"
  role="menu"
  tabindex="-1"
  aria-label={i18n.msg.toolsMenu}
  style:left={`${clampedPos.left}px`}
  style:top={`${clampedPos.top}px`}
  onkeydown={handleMenuKeydown}
>
  <button type="button" role="menuitem" class="ctx-item" disabled={!selectedText} onclick={() => runAction(onCopy)}>
    <Copy size={14} /> <span>{i18n.msg.selectCopy}</span>
  </button>
  <button type="button" role="menuitem" class="ctx-item" onclick={() => runAction(onCopyExcel)}>
    <Table2 size={14} /> <span>{i18n.msg.selectExcel}</span>
  </button>
  <div class="ctx-sep" role="separator"></div>
  <button type="button" role="menuitem" class="ctx-item" disabled={!selectedText} onclick={() => runAction(onHighlight)}>
    <Highlighter size={14} /> <span>{i18n.msg.annotateHighlight}</span>
  </button>
  <button type="button" role="menuitem" class="ctx-item" onclick={() => runAction(onAddNote)}>
    <StickyNote size={14} /> <span>{i18n.msg.annotateNote}</span>
  </button>
  <div class="ctx-sep" role="separator"></div>
  <button type="button" role="menuitem" class="ctx-item accent" onclick={() => runAction(onEditLine)}>
    <PencilLine size={14} /> <span>{i18n.msg.ctxEditLine}</span>
  </button>
</div>

<style>
  .ctx-menu {
    position: fixed; z-index: 95; min-width: 212px; padding: 5px;
    border-radius: 9px; border: 1px solid var(--border-strong);
    background-color: var(--bg-chrome); box-shadow: var(--shadow-float);
    display: flex; flex-direction: column; gap: 2px;
  }
  .ctx-item {
    display: flex; align-items: center; gap: 8px; width: 100%; padding: 7px 10px;
    border: none; border-radius: 6px; background: transparent; color: var(--ink);
    font-size: 12.5px; font-weight: 500; text-align: left; cursor: pointer;
  }
  .ctx-item:hover:not(:disabled) { background-color: var(--bg-chrome-subtle); }
  .ctx-item.accent:hover:not(:disabled) { background-color: var(--accent-soft); color: var(--accent); }
  .ctx-item:disabled { opacity: 0.42; cursor: not-allowed; }
  .ctx-sep { height: 1px; margin: 3px 6px; background-color: var(--border); }
</style>
