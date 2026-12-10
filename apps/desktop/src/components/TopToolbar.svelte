<script lang="ts">
  import {
    ArrowLeftRight,
    BookOpen,
    Columns2,
    Maximize2,
    PanelLeft,
    Printer,
    RotateCw,
    Search,
    Settings,
    Wrench,
    ZoomIn,
    ZoomOut,
  } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { rovingTabs } from '../lib/a11y';
  import { studio } from '../lib/store.svelte';
  import type { DocumentToolTab, OfficeLens } from '../lib/types';
  import AppearanceMenu from './AppearanceMenu.svelte';

  const lenses: Array<{ id: OfficeLens; labelKey: keyof typeof i18n.msg }> = [
    { id: 'read', labelKey: 'lensRead' },
    { id: 'annotate', labelKey: 'lensAnnotate' },
    { id: 'organize', labelKey: 'lensOrganize' },
    { id: 'sign', labelKey: 'lensSign' },
  ];

  let showAppearancePopover = $state(false);
  let showToolsPopover = $state(false);
  let toolsWrapEl = $state<HTMLDivElement | null>(null);
  let toolsTriggerEl = $state<HTMLButtonElement | null>(null);

  $effect(() => {
    if (!showToolsPopover) return;
    const onPointerDown = (e: PointerEvent) => {
      if (toolsWrapEl && !toolsWrapEl.contains(e.target as Node)) {
        showToolsPopover = false;
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        showToolsPopover = false;
        queueMicrotask(() => toolsTriggerEl?.focus({ preventScroll: true }));
      }
    };
    window.addEventListener('pointerdown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('pointerdown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  });

  function openToolsTab(tab: DocumentToolTab): void {
    showToolsPopover = false;
    studio.toolsModalTab = tab;
    studio.toolsModalOpen = true;
  }

  function lensPanelId(id: OfficeLens): string | undefined {
    if (id === 'organize') return 'lens-panel-organize';
    if (id === 'read') return studio.activeLens !== 'organize' ? 'lens-panel-read' : undefined;
    return studio.activeLens === id ? `lens-panel-${id}` : undefined;
  }
</script>

<div class="toolbar">
  <div class="toolbar-left">
    {#if studio.activeDoc}
      <button
        type="button"
        class="icon-btn"
        class:pressed={studio.sideRailOpen}
        onclick={() => (studio.sideRailOpen = !studio.sideRailOpen)}
        title={i18n.msg.toggleRail}
        aria-label={i18n.msg.toggleRail}
        aria-pressed={studio.sideRailOpen}
      >
        <PanelLeft size={16} />
      </button>

      <div class="lens-group" role="tablist" aria-label={i18n.msg.appName} use:rovingTabs>
        {#each lenses as lens}
          <button
            id={`lens-tab-${lens.id}`}
            type="button"
            role="tab"
            class="lens-tab"
            class:selected={studio.activeLens === lens.id}
            aria-selected={studio.activeLens === lens.id}
            aria-controls={lensPanelId(lens.id)}
            tabindex={studio.activeLens === lens.id ? 0 : -1}
            onclick={() => studio.setLens(lens.id)}
          >
            {i18n.msg[lens.labelKey]}
          </button>
        {/each}
      </div>
    {:else}
      <div class="brand-chip">
        <span>{i18n.msg.appName}</span>
      </div>
    {/if}
  </div>

  <div class="toolbar-center">
    <button
      type="button"
      class="palette-trigger"
      onclick={() => (studio.commandPaletteOpen = true)}
      aria-label={i18n.msg.commandPaletteTitle}
    >
      <Search size={14} />
      <span class="palette-label">{i18n.msg.searchToolsPlaceholder}</span>
    </button>
  </div>

  <div class="toolbar-right">
    {#if studio.activeDoc}
      <div class="zoom-cluster">
        <button
          type="button"
          class="icon-btn"
          onclick={() => studio.setZoom((studio.activeDoc?.zoom ?? 1) - 0.15)}
          title={i18n.msg.zoomOut}
          aria-label={i18n.msg.zoomOut}
        >
          <ZoomOut size={15} />
        </button>
        <button
          type="button"
          class="zoom-readout tabular-nums"
          onclick={() => studio.setZoom(1)}
          title={i18n.msg.actualSize}
          aria-label={i18n.msg.actualSize}
        >
          {Math.round((studio.activeDoc.zoom ?? 1) * 100)}%
        </button>
        <button
          type="button"
          class="icon-btn"
          onclick={() => studio.setZoom((studio.activeDoc?.zoom ?? 1) + 0.15)}
          title={i18n.msg.zoomIn}
          aria-label={i18n.msg.zoomIn}
        >
          <ZoomIn size={15} />
        </button>
      </div>

      <div class="view-mode-cluster" role="group" aria-label={i18n.msg.viewFitWidth}>
        <button
          type="button"
          class="icon-btn"
          class:pressed={studio.activeDoc.viewMode === 'fit-width'}
          onclick={() => studio.setViewMode('fit-width')}
          title={i18n.msg.viewFitWidth}
          aria-label={i18n.msg.viewFitWidth}
          aria-pressed={studio.activeDoc.viewMode === 'fit-width'}
        >
          <ArrowLeftRight size={14} />
        </button>
        <button
          type="button"
          class="icon-btn"
          class:pressed={studio.activeDoc.viewMode === 'fit-page'}
          onclick={() => studio.setViewMode('fit-page')}
          title={i18n.msg.viewFitPage}
          aria-label={i18n.msg.viewFitPage}
          aria-pressed={studio.activeDoc.viewMode === 'fit-page'}
        >
          <Maximize2 size={14} />
        </button>
        <button
          type="button"
          class="icon-btn"
          class:pressed={studio.activeDoc.viewMode === 'two-page'}
          onclick={() => studio.setViewMode('two-page')}
          title={i18n.msg.viewTwoPage}
          aria-label={i18n.msg.viewTwoPage}
          aria-pressed={studio.activeDoc.viewMode === 'two-page'}
        >
          <BookOpen size={14} />
        </button>
      </div>

      <button
        type="button"
        class="icon-btn"
        onclick={() => studio.rotateView90()}
        title={i18n.msg.rotateView}
        aria-label={i18n.msg.rotateView}
      >
        <RotateCw size={15} />
      </button>

      <button
        type="button"
        class="icon-btn"
        class:pressed={studio.splitViewEnabled}
        onclick={() => studio.toggleSplitView()}
        title={i18n.msg.splitView}
        aria-label={i18n.msg.splitView}
        aria-pressed={studio.splitViewEnabled}
      >
        <Columns2 size={15} />
      </button>

      <div class="tools-wrap" bind:this={toolsWrapEl}>
        <button
          bind:this={toolsTriggerEl}
          type="button"
          class="icon-btn"
          class:pressed={showToolsPopover}
          onclick={() => (showToolsPopover = !showToolsPopover)}
          title={i18n.msg.toolsMenu}
          aria-label={i18n.msg.toolsMenu}
          aria-expanded={showToolsPopover}
        >
          <Wrench size={15} />
        </button>

        {#if showToolsPopover}
          <div class="tools-popover">
            <button type="button" onclick={() => { showToolsPopover = false; studio.compressModalOpen = true; }}>
              {i18n.msg.toolCompress}
            </button>
            <button type="button" onclick={() => { showToolsPopover = false; studio.openCompareWorkspace(); }}>
              {i18n.msg.toolCompare}
            </button>
            <button type="button" onclick={() => openToolsTab('watermark')}>
              {i18n.msg.toolWatermark}
            </button>
            <button type="button" onclick={() => openToolsTab('numbers')}>
              {i18n.msg.toolPageNumbers}
            </button>
            <button type="button" onclick={() => openToolsTab('security')}>
              {i18n.msg.toolSecurity}
            </button>
            <button type="button" onclick={() => openToolsTab('images')}>
              {i18n.msg.toolImagesToPdf}
            </button>
            <button type="button" onclick={() => { showToolsPopover = false; studio.ocrModalOpen = true; }}>
              {i18n.msg.ocrTitle}
            </button>
            <button type="button" onclick={() => openToolsTab('export')}>
              {i18n.msg.toolExportOffice}
            </button>
            {#if studio.aiEnabled}
              <button type="button" onclick={() => { showToolsPopover = false; studio.toggleAiDrawer(); }}>
                {i18n.msg.aiTitle}
              </button>
            {/if}
          </div>
        {/if}
      </div>

      <button
        type="button"
        class="primary-cta"
        onclick={() => (studio.printDialogOpen = true)}
        title={`${i18n.msg.print} (Ctrl+P)`}
      >
        <Printer size={15} />
        <span>{i18n.msg.print}</span>
      </button>
    {/if}

    <AppearanceMenu bind:open={showAppearancePopover} />
    <button
      type="button"
      class="icon-btn"
      onclick={() => (studio.settingsModalOpen = true)}
      title={i18n.msg.settingsTitle}
      aria-label={i18n.msg.settingsTitle}
    >
      <Settings size={15} />
    </button>
  </div>
</div>

<style>
  .toolbar {
    height: 48px;
    min-height: 48px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 0 12px;
    background-color: var(--bg-chrome);
    border-bottom: 1px solid var(--border);
  }

  .toolbar-left,
  .toolbar-right {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .brand-chip {
    display: inline-flex;
    align-items: center;
    padding: 0 8px;
    height: 32px;
    color: var(--accent);
    font-size: 13.5px;
    font-weight: 700;
    letter-spacing: -0.01em;
  }

  .toolbar-center {
    flex: 1;
    min-width: 0;
    max-width: 300px;
    display: flex;
    justify-content: center;
  }

  .lens-group {
    display: inline-flex;
    align-items: center;
    padding: 2px;
    border-radius: 8px;
    background-color: var(--bg-desk);
    border: 1px solid var(--border);
    gap: 8px;
  }

  @media (max-width: 1120px) {
    .toolbar-center { max-width: 190px; }
    .primary-cta span { display: none; }
    .lens-tab { padding: 0 9px; font-size: 12px; }
  }
  @media (max-width: 880px) {
    .view-mode-cluster { display: none; }
  }
  @media (max-width: 760px) {
    .toolbar { padding: 0 8px; gap: 8px; }
    .zoom-cluster { display: none; }
  }
  @media (max-width: 560px) {
    .palette-label { display: none; }
  }

  .lens-tab {
    height: 28px;
    padding: 0 12px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: transparent;
    color: var(--ink-muted);
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
    transition: background-color 140ms ease, color 140ms ease;
  }

  .lens-tab.selected {
    background-color: var(--tab-active-bg, var(--bg-paper));
    color: var(--ink);
    border-color: var(--border-strong);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.08);
  }

  .palette-trigger {
    width: 100%;
    height: 30px;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 0 12px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background-color: var(--bg-desk);
    color: var(--ink-muted);
    font-size: 12px;
    cursor: pointer;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .palette-trigger:hover { border-color: var(--border-strong); color: var(--ink); }
  .icon-btn {
    width: 32px; height: 32px; display: inline-flex; align-items: center; justify-content: center;
    border: 1px solid transparent; border-radius: 8px; background: transparent; color: var(--ink-muted); cursor: pointer;
  }
  .icon-btn:hover { background-color: var(--bg-desk); color: var(--ink); }
  .icon-btn.pressed { background-color: var(--accent-soft); color: var(--accent); }
  .zoom-cluster, .view-mode-cluster {
    display: inline-flex; align-items: center; gap: 8px;
    border: 1px solid var(--border); border-radius: 8px; background-color: var(--bg-desk); padding: 2px;
  }
  .zoom-readout {
    min-width: 48px; height: 28px; border: none; background: transparent;
    color: var(--ink); font-size: 12px; font-weight: 500; cursor: pointer;
  }
  .primary-cta {
    height: 32px; padding: 0 12px; border: none; border-radius: 8px;
    background-color: var(--accent); color: var(--accent-ink); font-size: 12.5px; font-weight: 600;
    display: inline-flex; align-items: center; gap: 8px; cursor: pointer; white-space: nowrap;
    transition: background-color 140ms ease;
  }
  .primary-cta:hover { background-color: var(--accent-hover); }
  .tools-wrap { position: relative; }
  .tools-popover {
    position: absolute; top: calc(100% + 6px); right: 0; width: 204px; padding: 6px;
    border-radius: 10px; border: 1px solid var(--border); background-color: var(--bg-chrome);
    box-shadow: var(--shadow-float); z-index: 40; display: flex; flex-direction: column; gap: 2px;
  }
  .tools-popover button {
    height: 32px; padding: 0 10px; border: none; border-radius: 6px; background: transparent;
    color: var(--ink); font-size: 12.5px; text-align: left; cursor: pointer;
  }
  .tools-popover button:hover { background-color: var(--accent-soft); color: var(--accent); }
</style>
