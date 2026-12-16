<script lang="ts">
  import { Search, X } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { modalDialog } from '../lib/a11y';
  import { studio } from '../lib/store.svelte';

  interface PaletteAction {
    id: string;
    label: string;
    shortcut?: string;
    requiresDoc?: boolean;
    run: () => void;
  }

  let dialogEl = $state<HTMLDialogElement | null>(null);
  let inputEl = $state<HTMLInputElement | null>(null);
  let listEl = $state<HTMLDivElement | null>(null);
  let query = $state('');
  let activeIdx = $state(0);
  let pressedOutside = false;

  const actions = $derived.by((): PaletteAction[] => [
    { id: 'open', label: i18n.msg.openFile, shortcut: 'Ctrl+O', run: () => void studio.openDialogAndFiles() },
    { id: 'find-text', label: i18n.msg.findTextBtn, shortcut: 'Ctrl+F', requiresDoc: true, run: () => studio.triggerSearchFocus() },
    { id: 'edit-text', label: i18n.msg.lensEdit, shortcut: 'Ctrl+E', requiresDoc: true, run: () => studio.setLens('edit') },
    { id: 'save-doc', label: i18n.msg.saveBtn, shortcut: 'Ctrl+S', requiresDoc: true, run: () => void studio.saveActiveDoc() },
    { id: 'save-doc-as', label: i18n.msg.saveCopyAsBtn, shortcut: 'Ctrl+Shift+S', requiresDoc: true, run: () => void studio.saveActiveDocAs() },
    { id: 'merge-pdfs', label: i18n.msg.qaMerge, run: () => (studio.mergeModalOpen = true) },
    { id: 'undo', label: i18n.msg.undoBtn, shortcut: 'Ctrl+Z', requiresDoc: true, run: () => void studio.undoActiveDoc() },
    { id: 'print', label: i18n.msg.print, shortcut: 'Ctrl+P', requiresDoc: true, run: () => void studio.openPrintDialog() },
    { id: 'rotate', label: i18n.msg.rotateView, shortcut: 'R', requiresDoc: true, run: () => studio.rotateView90() },
    { id: 'split', label: i18n.msg.splitView, shortcut: 'Alt+Click', requiresDoc: true, run: () => studio.toggleSplitView() },
    { id: 'rail', label: i18n.msg.toggleRail, requiresDoc: true, run: () => (studio.sideRailOpen = !studio.sideRailOpen) },
    { id: 'compress', label: i18n.msg.toolCompress, requiresDoc: true, run: () => (studio.compressModalOpen = true) },
    { id: 'redact', label: i18n.msg.redactTitle, requiresDoc: true, run: () => studio.setLens('annotate') },
    { id: 'organize', label: i18n.msg.lensOrganize, requiresDoc: true, run: () => studio.setLens('organize') },
    { id: 'sign', label: i18n.msg.lensSign, requiresDoc: true, run: () => studio.setLens('sign') },
    { id: 'compare', label: i18n.msg.toolCompare, requiresDoc: true, run: () => studio.openCompareWorkspace() },
    {
      id: 'watermark',
      label: i18n.msg.toolWatermark,
      requiresDoc: true,
      run: () => {
        studio.toolsModalTab = 'watermark';
        studio.toolsModalOpen = true;
      },
    },
    {
      id: 'numbers',
      label: i18n.msg.toolPageNumbers,
      requiresDoc: true,
      run: () => {
        studio.toolsModalTab = 'numbers';
        studio.toolsModalOpen = true;
      },
    },
    {
      id: 'security',
      label: i18n.msg.toolSecurity,
      requiresDoc: true,
      run: () => {
        studio.toolsModalTab = 'security';
        studio.toolsModalOpen = true;
      },
    },
    {
      id: 'images-pdf',
      label: i18n.msg.toolImagesToPdf,
      run: () => {
        studio.toolsModalTab = 'images';
        studio.toolsModalOpen = true;
      },
    },
    { id: 'ocr-pdf', label: i18n.msg.ocrTitle, requiresDoc: true, run: () => (studio.ocrModalOpen = true) },
    {
      id: 'export-office',
      label: i18n.msg.toolExportOffice,
      requiresDoc: true,
      run: () => {
        studio.toolsModalTab = 'export';
        studio.toolsModalOpen = true;
      },
    },
    ...(studio.aiEnabled
      ? [{ id: 'ai-assistant', label: i18n.msg.aiTitle, requiresDoc: true, run: () => studio.toggleAiDrawer() }]
      : []),
    { id: 'settings-addons', label: i18n.msg.settingsTitle, run: () => (studio.settingsModalOpen = true) },
    { id: 'theme-light', label: i18n.msg.themeLight, run: () => studio.setTheme('light') },
    { id: 'theme-sepia', label: i18n.msg.themeSepia, run: () => studio.setTheme('sepia') },
    { id: 'theme-dark', label: i18n.msg.themeDark, run: () => studio.setTheme('dark') },
  ]);

  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    const available = actions.filter((a) => !a.requiresDoc || studio.activeDoc !== null);
    if (!q) return available;
    return available.filter((a) => a.label.toLowerCase().includes(q));
  });

  $effect(() => {
    const _len = filtered.length;
    if (activeIdx >= _len) activeIdx = Math.max(0, _len - 1);
  });

  $effect(() => {
    if (!dialogEl) return;
    if (studio.commandPaletteOpen && !dialogEl.open) {
      query = '';
      activeIdx = 0;
      dialogEl.showModal();
      inputEl?.focus();
    } else if (!studio.commandPaletteOpen && dialogEl.open) {
      dialogEl.close();
    }
  });

  $effect(() => {
    const active = filtered[activeIdx];
    if (!studio.commandPaletteOpen || !listEl || !active) return;
    const row = listEl.querySelector<HTMLElement>(`#palette-opt-${CSS.escape(active.id)}`);
    row?.scrollIntoView({ block: 'nearest' });
  });

  function closeModal(): void {
    studio.commandPaletteOpen = false;
    if (dialogEl) dialogEl.returnValue = '';
  }

  function execute(action: PaletteAction | undefined): void {
    if (!action) return;
    closeModal();
    action.run();
  }

  function runFallbackSearch(): void {
    const q = query.trim();
    if (!q || !studio.activeDoc) return;
    closeModal();
    studio.triggerSearchFocus();
    void studio.runSearch(q);
  }

  function isOutside(e: PointerEvent): boolean {
    if (!dialogEl) return false;
    const r = dialogEl.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      activeIdx = Math.min(filtered.length - 1, activeIdx + 1);
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      activeIdx = Math.max(0, activeIdx - 1);
    } else if (event.key === 'Enter') {
      if (event.isComposing || event.keyCode === 229) return;
      event.preventDefault();
      if (filtered.length > 0) execute(filtered[activeIdx]);
      else runFallbackSearch();
    }
  }
</script>

<dialog
  bind:this={dialogEl}
  use:modalDialog={{ open: studio.commandPaletteOpen, onClose: closeModal }}
  closedby="any"
  aria-labelledby="cmd-palette-title"
  class="palette-dialog"
  onclose={closeModal}
  onpointerdown={(e) => (pressedOutside = isOutside(e))}
  onpointerup={(e) => {
    const outside = pressedOutside && isOutside(e);
    pressedOutside = false;
    if (outside) closeModal();
  }}
>
  <h1 id="cmd-palette-title" class="sr-only">{i18n.msg.commandPaletteTitle}</h1>

  <div class="palette-search-row">
    <Search size={16} />
    <input
      bind:this={inputEl}
      type="text"
      role="combobox"
      aria-expanded="true"
      aria-controls="palette-listbox"
      aria-activedescendant={filtered[activeIdx] ? `palette-opt-${filtered[activeIdx].id}` : undefined}
      class="palette-input"
      bind:value={query}
      placeholder={i18n.msg.commandPalettePlaceholder}
      aria-label={i18n.msg.commandPaletteTitle}
      onkeydown={handleKeydown}
    />
    <button type="button" class="close-btn" onclick={closeModal} aria-label={i18n.msg.cancel}>
      <X size={15} />
    </button>
  </div>

  <div
    bind:this={listEl}
    id="palette-listbox"
    role="listbox"
    aria-label={i18n.msg.commandPaletteTitle}
    class="palette-list"
  >
    {#if filtered.length === 0}
      {#if studio.activeDoc && query.trim()}
        <button type="button" class="palette-row highlighted fallback-btn" onclick={runFallbackSearch}>
          <span class="fallback-copy">
            <Search size={14} />
            <span>{i18n.msg.paletteSearchFallback.replace('{query}', query.trim())}</span>
          </span>
          <kbd class="kbd-chip">Enter</kbd>
        </button>
      {:else}
        <p class="palette-empty">{i18n.msg.paletteEmpty}</p>
      {/if}
    {:else}
      {#each filtered as action, idx (action.id)}
        <button
          id={`palette-opt-${action.id}`}
          type="button"
          role="option"
          aria-selected={idx === activeIdx}
          class="palette-row"
          class:highlighted={idx === activeIdx}
          onclick={() => execute(action)}
        >
          <span>{action.label}</span>
          {#if action.shortcut}
            <kbd class="kbd-chip tabular-nums">{action.shortcut}</kbd>
          {/if}
        </button>
      {/each}
    {/if}
  </div>
</dialog>

<style>
  .palette-dialog { width: min(520px, 92vw); overflow: hidden; }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .palette-search-row { display: flex; align-items: center; gap: 8px; padding: 12px 16px; border-bottom: 1px solid var(--border); }
  .palette-search-row:focus-within { border-color: var(--accent); box-shadow: 0 0 0 2px var(--accent-soft); }
  .palette-input { flex: 1; border: none; outline: none; background: transparent; color: var(--ink); font-size: 13.5px; }
  .close-btn {
    width: 28px; height: 28px; border: none; border-radius: 6px; background: transparent;
    color: var(--ink-muted); display: inline-flex; align-items: center; justify-content: center; cursor: pointer;
  }
  .palette-list { max-height: 320px; overflow-y: auto; padding: 8px; display: flex; flex-direction: column; gap: 4px; }
  .palette-empty { margin: 0; padding: 14px 12px; text-align: center; font-size: 12.5px; color: var(--ink-muted); }
  .palette-row {
    height: 36px; padding: 0 12px; border: none; border-radius: 8px; background: transparent; color: var(--ink);
    font-size: 13px; display: flex; align-items: center; justify-content: space-between; cursor: pointer; text-align: left;
  }
  .palette-row:hover, .palette-row.highlighted { background-color: var(--accent-soft); color: var(--accent); font-weight: 600; }
  .fallback-copy { display: inline-flex; align-items: center; gap: 8px; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .kbd-chip { font-size: 11px; padding: 2px 8px; border-radius: 4px; background-color: var(--bg-desk); border: 1px solid var(--border); color: var(--ink-muted); }
</style>
