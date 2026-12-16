<script lang="ts">
  import { Bold, Check, Italic, Minus, Plus, Trash2, X } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import type { TextAlignMode } from '../lib/edit_helpers';

  interface Props {
    toolbarEl?: HTMLDivElement | null;
    leftPct: number;
    topPct: number;
    heightPct: number;
    heightPx: number;
    fontChoices: string[];
    draftFontFamily: string;
    draftFontSizePt: number;
    draftBold: boolean;
    draftItalic: boolean;
    draftAlign: TextAlignMode;
    draftColorHex: string;
    committing: boolean;
    onDelete: () => void;
    onApply: () => void;
    onCancel: () => void;
  }

  let {
    toolbarEl = $bindable(null),
    leftPct,
    topPct,
    heightPct,
    heightPx,
    fontChoices,
    draftFontFamily = $bindable(),
    draftFontSizePt = $bindable(),
    draftBold = $bindable(),
    draftItalic = $bindable(),
    draftAlign = $bindable(),
    draftColorHex = $bindable(),
    committing,
    onDelete,
    onApply,
    onCancel,
  }: Props = $props();

  const minAbovePx = $derived(Math.max(46, (toolbarEl?.offsetHeight ?? 44) + 8));
  const toolbarAbove = $derived((topPct * heightPx) / 100 >= minAbovePx);
  const spaceBelowPx = $derived(((100 - (topPct + heightPct)) * heightPx) / 100);
</script>

<div
  bind:this={toolbarEl}
  class="edit-mini-toolbar"
  role="toolbar"
  tabindex="-1"
  aria-label={i18n.msg.lensEdit}
  style:left={`clamp(4px, ${leftPct}%, max(4px, calc(100% - 564px)))`}
  style:max-width="min(calc(100% - 12px), 560px)"
  style:top={toolbarAbove ? `calc(${topPct}% - 6px)` : spaceBelowPx >= minAbovePx ? `calc(${topPct + heightPct}% + 6px)` : '8px'}
  style:transform={toolbarAbove ? 'translateY(-100%)' : 'none'}
>
  <select class="tb-select tb-font" disabled={committing} aria-label={i18n.msg.editFontFamilyLabel} bind:value={draftFontFamily}>
    {#if draftFontFamily && !fontChoices.includes(draftFontFamily)}
      <option value={draftFontFamily}>{draftFontFamily}</option>
    {/if}
    {#each fontChoices as preset (preset)}
      <option value={preset}>{preset}</option>
    {/each}
  </select>
  <button type="button" class="tb-btn" disabled={committing} aria-label={i18n.msg.editFontSizeDown} onclick={() => (draftFontSizePt = Math.max(6, draftFontSizePt - 1))}>
    <Minus size={13} />
  </button>
  <span class="tb-size">{draftFontSizePt}</span>
  <button type="button" class="tb-btn" disabled={committing} aria-label={i18n.msg.editFontSizeUp} onclick={() => (draftFontSizePt = Math.min(72, draftFontSizePt + 1))}>
    <Plus size={13} />
  </button>
  <button type="button" class="tb-btn" disabled={committing} class:pressed={draftBold} aria-pressed={draftBold} aria-label={i18n.msg.editFontBold} onclick={() => (draftBold = !draftBold)}>
    <Bold size={13} />
  </button>
  <button type="button" class="tb-btn" disabled={committing} class:pressed={draftItalic} aria-pressed={draftItalic} aria-label={i18n.msg.editFontItalic} onclick={() => (draftItalic = !draftItalic)}>
    <Italic size={13} />
  </button>
  <select class="tb-select tb-align" disabled={committing} aria-label={i18n.msg.editAlignLabel} bind:value={draftAlign}>
    <option value="left">{i18n.msg.editAlignLeft}</option>
    <option value="center">{i18n.msg.editAlignCenter}</option>
    <option value="right">{i18n.msg.editAlignRight}</option>
  </select>
  <input type="color" class="tb-color" disabled={committing} aria-label={i18n.msg.editColorLabel} bind:value={draftColorHex} />
  <button type="button" class="tb-btn del" disabled={committing} aria-label={i18n.msg.editDeleteBlock} title={i18n.msg.editDeleteBlock} onclick={onDelete}>
    <Trash2 size={13} />
  </button>
  <button type="button" class="tb-action apply" disabled={committing} aria-label={i18n.msg.editApplyBlock} title={`${i18n.msg.editApplyBlock} (Ctrl+Enter)`} onclick={onApply}>
    <Check size={13} /> <span>{i18n.msg.editApplyBlock}</span>
  </button>
  <button type="button" class="tb-btn" disabled={committing} aria-label={i18n.msg.editCancelBlock} title={`${i18n.msg.editCancelBlock} (Esc)`} onclick={onCancel}>
    <X size={13} />
  </button>
</div>

<style>
  .edit-mini-toolbar {
    position: absolute; z-index: 15; display: flex; flex-wrap: wrap; align-items: center; gap: 4px; padding: 4px 6px;
    max-width: calc(100% - 8px); border-radius: 8px; border: 1px solid var(--border-strong); background-color: var(--bg-chrome); box-shadow: var(--shadow-float);
  }
  .tb-select { height: 28px; padding: 0 6px; border: 1px solid var(--border); border-radius: 5px; background-color: var(--bg-paper); color: var(--ink); font-size: 12px; }
  .tb-font { max-width: 138px; text-overflow: ellipsis; overflow: hidden; white-space: nowrap; }
  .tb-align { max-width: 84px; }
  .tb-btn { width: 28px; height: 28px; display: inline-flex; align-items: center; justify-content: center; border: 1px solid transparent; border-radius: 5px; background: transparent; color: var(--ink); cursor: pointer; }
  .tb-btn:hover:not(:disabled) { background-color: var(--bg-chrome-subtle); }
  .tb-btn.pressed { background-color: var(--accent-soft); color: var(--accent); border-color: var(--accent); }
  .tb-btn.del { color: var(--danger); }
  .tb-btn:disabled, .tb-action:disabled, .tb-select:disabled, .tb-color:disabled { opacity: 0.45; cursor: not-allowed; }
  .tb-size { min-width: 22px; text-align: center; font-family: var(--font-mono); font-size: 12px; color: var(--ink); }
  .tb-color { width: 28px; height: 28px; padding: 0; border: 1px solid var(--border); border-radius: 4px; cursor: pointer; }
  .tb-action.apply { display: inline-flex; align-items: center; gap: 4px; height: 28px; padding: 0 9px; border: none; border-radius: 5px; background-color: var(--accent); color: var(--accent-ink); font-size: 12px; font-weight: 600; cursor: pointer; }
</style>
