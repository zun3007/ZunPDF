<script lang="ts">
  import {
    ArrowLeftRight, BookOpen, ChevronDown, Columns2, Hand, Maximize2, PanelLeft, Printer,
    Redo2, RotateCw, Save, SaveAll, Search, Settings, Sparkles, Undo2, Wrench, ZoomIn, ZoomOut,
  } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { menuPopover, rovingTabs } from '../lib/a11y';
  import { studio } from '../lib/store.svelte';
  import type { DocumentToolTab, OfficeLens } from '../lib/types';
  import { resolveActiveSkewHint } from '../lib/viewport_controller';
  import { computeDocScalePct } from '../lib/viewport_nav';
  import AppearanceMenu from './AppearanceMenu.svelte';

  const lenses: Array<{ id: OfficeLens; labelKey: keyof typeof i18n.msg }> = [
    { id: 'read', labelKey: 'lensRead' },
    { id: 'edit', labelKey: 'lensEdit' },
    { id: 'annotate', labelKey: 'lensAnnotate' },
    { id: 'organize', labelKey: 'lensOrganize' },
    { id: 'sign', labelKey: 'lensSign' },
  ];

  const ZOOM_PRESETS = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
  let showAppearancePopover = $state(false);
  let showToolsPopover = $state(false);
  let showZoomPopover = $state(false);

  const scalePct = $derived(
    studio.activeDoc
      ? computeDocScalePct(studio.activeDoc, studio.sideRailOpen, studio.activeLens)
      : 100,
  );
  const skewHint = $derived(
    studio.activeDoc ? resolveActiveSkewHint(studio.orientationHints, studio.activeDoc.currentPage) : null,
  );

  function openToolsTab(tab: DocumentToolTab): void {
    showToolsPopover = false;
    studio.toolsModalTab = tab;
    studio.toolsModalOpen = true;
  }

  function applyZoomPreset(scale: number): void {
    showZoomPopover = false;
    if (scale === 1.0) {
      studio.setActualZoom100();
      studio.setZoom(1);
      return;
    }
    if (studio.activeDoc) studio.activeDoc.viewMode = 'actual';
    studio.setZoom(scale);
  }

  function lensPanelId(id: OfficeLens): string | undefined {
    if (id === 'organize') return 'lens-panel-organize';
    if (id === 'read' || id === 'edit') return studio.activeLens !== 'organize' ? 'lens-panel-read' : undefined;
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
        {#each lenses as lens (lens.id)}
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
      title={i18n.msg.commandPaletteTitle}
      aria-label={i18n.msg.commandPaletteTitle}
    >
      <Sparkles size={14} />
      <span class="palette-label">{i18n.msg.commandQuickPlaceholder}</span>
    </button>
  </div>

  <div class="toolbar-right">
    {#if studio.activeDoc}
      {@const doc = studio.activeDoc}
      <div class="edit-cluster">
        <button
          type="button"
          class="icon-btn save-btn"
          onclick={() => void studio.saveActiveDoc()}
          title={`${i18n.msg.saveBtn} (Ctrl+S)`}
          aria-label={`${i18n.msg.saveBtn} (Ctrl+S)`}
        >
          <Save size={15} />
          {#if doc.isDirty}
            <span class="dirty-dot" aria-hidden="true"></span>
          {/if}
        </button>
        <button
          type="button"
          class="icon-btn save-as-top-btn"
          onclick={() => void studio.saveActiveDocAs()}
          title={`${i18n.msg.saveCopyAsBtn} (Ctrl+Shift+S)`}
          aria-label={`${i18n.msg.saveCopyAsBtn} (Ctrl+Shift+S)`}
        >
          <SaveAll size={15} />
        </button>
        <button
          type="button"
          class="icon-btn"
          disabled={!doc.canUndo}
          onclick={() => void studio.undoActiveDoc()}
          title={`${i18n.msg.undoBtn} (Ctrl+Z)`}
          aria-label={`${i18n.msg.undoBtn} (Ctrl+Z)`}
        >
          <Undo2 size={15} />
        </button>
        <button
          type="button"
          class="icon-btn"
          disabled={!doc.canRedo}
          onclick={() => void studio.redoActiveDoc()}
          title={`${i18n.msg.redoBtn} (Ctrl+Y)`}
          aria-label={`${i18n.msg.redoBtn} (Ctrl+Y)`}
        >
          <Redo2 size={15} />
        </button>
      </div>

      <button
        type="button"
        class="find-btn"
        onclick={() => studio.triggerSearchFocus()}
        title={`${i18n.msg.findTextBtn} (Ctrl+F)`}
        aria-label={`${i18n.msg.findTextBtn} (Ctrl+F)`}
      >
        <Search size={14} />
        <span>{i18n.msg.findTextBtn}</span>
      </button>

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
          onclick={() => {
            studio.setActualZoom100();
            studio.setZoom(1);
          }}
          title={i18n.msg.actualSize}
          aria-label={i18n.msg.actualSize}
        >
          {scalePct}%
        </button>
        <div class="tools-wrap">
          <button
            type="button"
            class="icon-btn zoom-drop-btn"
            class:pressed={showZoomPopover}
            onclick={() => (showZoomPopover = !showZoomPopover)}
            title={i18n.msg.zoomPresetsLabel}
            aria-label={i18n.msg.zoomPresetsLabel}
            aria-haspopup="menu"
            aria-expanded={showZoomPopover}
          >
            <ChevronDown size={13} />
          </button>
          {#if showZoomPopover}
            <div class="tools-popover zoom-popover" role="menu" use:menuPopover={{ onClose: () => (showZoomPopover = false) }}>
              {#each ZOOM_PRESETS as zp (zp)}
                <button type="button" role="menuitem" onclick={() => applyZoomPreset(zp)}>{Math.round(zp * 100)}%</button>
              {/each}
              <button type="button" role="menuitem" class="zoom-fit-narrow" onclick={() => { showZoomPopover = false; studio.setViewMode('fit-width'); }}>{i18n.msg.viewFitWidth}</button>
              <button type="button" role="menuitem" class="zoom-fit-narrow" onclick={() => { showZoomPopover = false; studio.setViewMode('fit-page'); }}>{i18n.msg.viewFitPage}</button>
            </div>
          {/if}
        </div>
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
        <button type="button" class="icon-btn" class:pressed={doc.viewMode === 'fit-width'} onclick={() => studio.setViewMode('fit-width')} title={i18n.msg.viewFitWidth} aria-label={i18n.msg.viewFitWidth} aria-pressed={doc.viewMode === 'fit-width'}>
          <ArrowLeftRight size={14} />
        </button>
        <button type="button" class="icon-btn" class:pressed={doc.viewMode === 'fit-page'} onclick={() => studio.setViewMode('fit-page')} title={i18n.msg.viewFitPage} aria-label={i18n.msg.viewFitPage} aria-pressed={doc.viewMode === 'fit-page'}>
          <Maximize2 size={14} />
        </button>
        <button type="button" class="icon-btn" class:pressed={doc.viewMode === 'two-page'} onclick={() => studio.setViewMode('two-page')} title={i18n.msg.viewTwoPage} aria-label={i18n.msg.viewTwoPage} aria-pressed={doc.viewMode === 'two-page'}>
          <BookOpen size={14} />
        </button>
      </div>

      <button
        type="button"
        class="icon-btn secondary-tool-btn"
        class:pressed={studio.handMode}
        onclick={() => studio.toggleHandMode()}
        title={i18n.msg.handPanTool}
        aria-label={i18n.msg.handPanTool}
        aria-pressed={studio.handMode}
      >
        <Hand size={15} />
      </button>

      {#if skewHint}
        <button
          type="button"
          class="deskew-pill"
          onclick={() => void studio.applyDocDeskew(doc.currentPage, skewHint.skew_deg)}
          title={i18n.format(i18n.msg.deskewPageHint, { deg: Math.abs(skewHint.skew_deg).toFixed(1) })}
        >
          {i18n.msg.deskewPageBtn}
        </button>
      {/if}

      <button
        type="button"
        class="icon-btn secondary-tool-btn"
        onclick={() => studio.rotateView90()}
        title={i18n.msg.rotateView}
        aria-label={i18n.msg.rotateView}
      >
        <RotateCw size={15} />
      </button>

      <button
        type="button"
        class="icon-btn secondary-tool-btn"
        class:pressed={studio.splitViewEnabled}
        onclick={() => studio.toggleSplitView()}
        title={i18n.msg.splitView}
        aria-label={i18n.msg.splitView}
        aria-pressed={studio.splitViewEnabled}
      >
        <Columns2 size={15} />
      </button>

      <div class="tools-wrap">
        <button
          type="button"
          class="icon-btn"
          class:pressed={showToolsPopover}
          onclick={() => (showToolsPopover = !showToolsPopover)}
          title={i18n.msg.toolsMenu}
          aria-label={i18n.msg.toolsMenu}
          aria-haspopup="menu"
          aria-expanded={showToolsPopover}
        >
          <Wrench size={15} />
        </button>

        {#if showToolsPopover}
          <div class="tools-popover" role="menu" use:menuPopover={{ onClose: () => (showToolsPopover = false) }}>
            <button type="button" role="menuitem" onclick={() => { showToolsPopover = false; void studio.saveActiveDocAs(); }}>{i18n.msg.saveCopyAsBtn}</button>
            <button type="button" role="menuitem" onclick={() => { showToolsPopover = false; studio.mergeModalOpen = true; }}>{i18n.msg.qaMerge}</button>
            <button type="button" role="menuitem" onclick={() => { showToolsPopover = false; studio.compressModalOpen = true; }}>{i18n.msg.toolCompress}</button>
            <button type="button" role="menuitem" onclick={() => { showToolsPopover = false; studio.openCompareWorkspace(); }}>{i18n.msg.toolCompare}</button>
            <button type="button" role="menuitem" onclick={() => openToolsTab('watermark')}>{i18n.msg.toolWatermark}</button>
            <button type="button" role="menuitem" onclick={() => openToolsTab('numbers')}>{i18n.msg.toolPageNumbers}</button>
            <button type="button" role="menuitem" onclick={() => openToolsTab('security')}>{i18n.msg.toolSecurity}</button>
            <button type="button" role="menuitem" onclick={() => openToolsTab('images')}>{i18n.msg.toolImagesToPdf}</button>
            <button type="button" role="menuitem" onclick={() => { showToolsPopover = false; studio.ocrModalOpen = true; }}>{i18n.msg.ocrTitle}</button>
            <button type="button" role="menuitem" onclick={() => openToolsTab('export')}>{i18n.msg.toolExportOffice}</button>
            {#if studio.aiEnabled}
              <button type="button" role="menuitem" onclick={() => { showToolsPopover = false; studio.toggleAiDrawer(); }}>{i18n.msg.aiTitle}</button>
            {/if}
          </div>
        {/if}
      </div>

      <button
        type="button"
        class="primary-cta"
        onclick={() => (studio.printDialogOpen = true)}
        title={`${i18n.msg.print} (Ctrl+P)`}
        aria-label={`${i18n.msg.print} (Ctrl+P)`}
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
    height: 48px; min-height: 48px; width: 100%; max-width: 100%; display: flex; align-items: center; justify-content: space-between;
    gap: 8px; padding: 0 8px; background-color: var(--bg-chrome); border-bottom: 1px solid var(--border); box-sizing: border-box;
  }
  .toolbar-left, .toolbar-right { display: flex; align-items: center; gap: 8px; flex-shrink: 0; }
  .brand-chip { display: inline-flex; align-items: center; padding: 0 8px; height: 32px; color: var(--accent); font-size: 13.5px; font-weight: 700; }
  .toolbar-center { flex: 1 1 110px; min-width: 96px; max-width: 220px; display: flex; justify-content: center; }
  .lens-group { display: inline-flex; align-items: center; padding: 2px; border-radius: 8px; background-color: var(--bg-desk); border: 1px solid var(--border); gap: 8px; }
  .lens-tab {
    height: 28px; padding: 0 10px; border: 1px solid transparent; border-radius: 6px; background: transparent;
    color: var(--ink-muted); font-size: 12.5px; font-weight: 500; cursor: pointer; white-space: nowrap;
    transition: background-color 140ms ease, color 140ms ease;
  }
  .lens-tab.selected { background-color: var(--tab-active-bg, var(--bg-paper)); color: var(--ink); border-color: var(--border-strong); box-shadow: 0 1px 2px rgba(0, 0, 0, 0.08); }
  .palette-trigger {
    width: 100%; height: 30px; display: inline-flex; align-items: center; justify-content: center; gap: 6px; padding: 0 10px;
    border: 1px solid var(--border); border-radius: 8px; background-color: var(--bg-desk); color: var(--ink-muted);
    font-size: 12px; cursor: pointer; overflow: hidden; white-space: nowrap; text-overflow: ellipsis;
  }
  .palette-trigger :global(svg) { flex-shrink: 0; }
  .palette-label { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .palette-trigger:hover { border-color: var(--border-strong); color: var(--ink); }
  .icon-btn {
    position: relative; width: 28px; height: 28px; flex-shrink: 0; display: inline-flex; align-items: center; justify-content: center;
    border: 1px solid transparent; border-radius: 7px; background: transparent; color: var(--ink-muted); cursor: pointer;
  }
  .icon-btn:hover:not(:disabled) { background-color: var(--bg-desk); color: var(--ink); }
  .icon-btn:disabled { opacity: 0.36; cursor: not-allowed; }
  .icon-btn.pressed { background-color: var(--accent-soft); color: var(--accent); }
  .dirty-dot { position: absolute; top: 5px; right: 5px; width: 6px; height: 6px; border-radius: 999px; background-color: var(--accent); }
  .find-btn {
    height: 30px; padding: 0 10px; border: 1px solid var(--border); border-radius: 8px; background-color: var(--bg-desk);
    color: var(--ink); font-size: 12px; font-weight: 500; display: inline-flex; align-items: center; gap: 6px; cursor: pointer; white-space: nowrap;
  }
  .find-btn:hover { border-color: var(--border-strong); background-color: var(--bg-chrome-subtle); }
  .edit-cluster, .zoom-cluster, .view-mode-cluster {
    display: inline-flex; align-items: center; gap: 8px; border: 1px solid var(--border); border-radius: 8px; background-color: var(--bg-desk); padding: 2px;
  }
  .zoom-readout { min-width: 34px; height: 26px; padding: 0 2px; border: none; background: transparent; color: var(--ink); font-size: 12px; font-weight: 500; cursor: pointer; }
  .primary-cta {
    height: 30px; padding: 0 10px; border: none; border-radius: 8px; background-color: var(--accent); color: var(--accent-ink);
    font-size: 12.5px; font-weight: 600; display: inline-flex; align-items: center; gap: 6px; cursor: pointer; white-space: nowrap;
  }
  .primary-cta:hover { background-color: var(--accent-hover); }
  .tools-wrap { position: relative; display: inline-flex; align-items: center; }
  .tools-popover {
    position: absolute; top: calc(100% + 6px); right: 0; width: 204px; padding: 6px; border-radius: 10px;
    border: 1px solid var(--border); background-color: var(--bg-chrome); box-shadow: var(--shadow-float); z-index: 40; display: flex; flex-direction: column; gap: 2px;
  }
  .tools-popover button { height: 32px; padding: 0 10px; border: none; border-radius: 6px; background: transparent; color: var(--ink); font-size: 12.5px; text-align: left; cursor: pointer; }
  .tools-popover button:hover { background-color: var(--accent-soft); color: var(--accent); }
  .tools-popover button:focus-visible { background-color: var(--accent-soft); color: var(--accent); outline: 2px solid var(--accent); outline-offset: -2px; }
  .zoom-drop-btn { width: 24px; min-width: 24px; }
  .zoom-popover { width: 152px; }
  .deskew-pill { height: 28px; padding: 0 9px; border: 1px solid var(--accent); border-radius: 7px; background: var(--accent-soft); color: var(--accent); font-size: 12px; font-weight: 600; cursor: pointer; white-space: nowrap; }
  .zoom-fit-narrow { display: none; }
  @media (max-width: 1580px) { .deskew-pill { display: none; } }
  @media (max-width: 1480px) { .save-as-top-btn { display: none; } }
  @media (max-width: 1445px) {
    .toolbar-center { min-width: 36px; }
  }
  @media (max-width: 1380px) {
    .toolbar-center { flex: 0 0 auto; max-width: 40px; min-width: 34px; }
    .palette-label, .find-btn span { display: none; }
    .lens-tab { padding: 0 6px; font-size: 12px; }
  }
  @media (max-width: 1275px) { .primary-cta span { display: none; } }
  @media (max-width: 1215px) { .view-mode-cluster { display: none; } .zoom-fit-narrow { display: block; } }
  @media (max-width: 1105px) { .zoom-cluster { display: none; } }
  @media (max-width: 955px) { .secondary-tool-btn { display: none; } }
  @media (max-width: 845px) {
    .toolbar { height: auto; flex-wrap: wrap; padding: 6px 8px; gap: 8px; }
    .toolbar-left { width: 100%; justify-content: flex-start; min-width: 0; }
    .lens-group { min-width: 0; max-width: 100%; gap: 8px; overflow-x: auto; scrollbar-width: none; }
    .lens-group::-webkit-scrollbar { display: none; }
    .toolbar-center { flex: 0 0 auto; min-width: 32px; max-width: 36px; }
    .toolbar-right { flex: 1 1 auto; justify-content: flex-end; gap: 8px; }
    .edit-cluster { gap: 8px; }
    .palette-label, .find-btn, .secondary-tool-btn { display: none; }
  }
</style>
