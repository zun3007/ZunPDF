<script lang="ts">
  import { ChevronDown, ChevronRight, ChevronUp, Grid2x2, Layers, ListTree, Paperclip, RotateCcw, ScanText, Search } from 'lucide-svelte';
  import { onDestroy } from 'svelte';
  import { i18n } from '../i18n/index.svelte';
  import { menuPopover, rovingTabs } from '../lib/a11y';
  import { pageCanvasAction } from '../lib/canvas_action';
  import { buildSinglePageOrganizeOps, computeVisibleTocRows, extractSinglePagePdf } from '../lib/rail_helpers';
  import { studio } from '../lib/store.svelte';
  import type { SideRailTab } from '../lib/types';
  import { formatSearchSnippet } from '../lib/viewport_nav';
  import SideRailAttachments from './SideRailAttachments.svelte';

  const THUMB_PITCH = 224;
  let searchInput = $state('');
  let matchCase = $state(false);
  let matchDiacritics = $state(true);
  let hasSearched = $state(false);
  let isComposing = $state(false);
  let lastSearchTabId = '';
  let lastSearchVersion = -1;
  let debounceTimer: number | null = null;
  let railBodyEl = $state<HTMLDivElement | null>(null);
  let searchInputEl = $state<HTMLInputElement | null>(null);
  let railScrollTop = $state(0);
  let railClientH = $state(520);
  let lastAutoScrollKey = '';
  let collapsedToc = $state<Set<number>>(new Set());
  let thumbMenu = $state<{ pageIdx: number; x: number; y: number } | null>(null);

  const doc = $derived(studio.activeDoc);
  const hasLayers = $derived((doc?.layers.length ?? 0) > 0);
  const visibleThumbRange = $derived.by(() => {
    const count = doc?.pageCount ?? 0;
    const start = Math.max(0, Math.floor(railScrollTop / THUMB_PITCH) - 3);
    const end = Math.min(count, Math.ceil((railScrollTop + railClientH) / THUMB_PITCH) + 3);
    return {
      pages: Array.from({ length: Math.max(0, end - start) }, (_, idx) => start + idx),
      topPad: start * THUMB_PITCH,
      bottomPad: Math.max(0, (count - end) * THUMB_PITCH),
    };
  });
  const visibleTocIndices = $derived.by(() => {
    const map = new Map<number, { hasChildren: boolean; isCollapsed: boolean }>();
    if (!doc) return map;
    for (const r of computeVisibleTocRows(doc.toc, collapsedToc)) {
      map.set(r.idx, { hasChildren: r.hasChildren, isCollapsed: r.isCollapsed });
    }
    return map;
  });
  const showScanOcrHint = $derived(
    Boolean(
      doc && hasSearched && searchInput.trim().length > 0 && doc.searchResults.length === 0 &&
        (doc.searchTotalDocChars < 15 || doc.searchUnicodeErrorRatio > 0.25),
    ),
  );

  onDestroy(() => {
    if (debounceTimer !== null) window.clearTimeout(debounceTimer);
  });

  $effect(() => {
    if (!hasLayers && studio.sideRailTab === 'layers') studio.sideRailTab = 'thumbs';
  });

  $effect(() => {
    if (!doc) { hasSearched = false; lastSearchTabId = ''; lastSearchVersion = -1; return; }
    if (doc.tabId !== lastSearchTabId || doc.versionBump !== lastSearchVersion) {
      const tabChanged = doc.tabId !== lastSearchTabId;
      lastSearchTabId = doc.tabId;
      lastSearchVersion = doc.versionBump;
      if (tabChanged || !doc.searchQuery.trim()) {
        searchInput = doc.searchQuery;
        matchCase = doc.searchMatchCase;
        matchDiacritics = doc.searchMatchDiacritics;
        hasSearched = Boolean(doc.searchQuery.trim());
      }
    }
  });

  $effect(() => {
    const _seq = studio.focusSearchSeq;
    if (studio.sideRailOpen && studio.sideRailTab === 'search' && searchInputEl) {
      queueMicrotask(() => { searchInputEl?.focus(); searchInputEl?.select(); });
    }
  });

  $effect(() => {
    if (!doc || !studio.sideRailOpen || studio.sideRailTab !== 'thumbs' || !railBodyEl) return;
    const key = `${doc.tabId}:${doc.currentPage}`;
    if (key === lastAutoScrollKey) return;
    lastAutoScrollKey = key;
    const cardTop = doc.currentPage * THUMB_PITCH;
    const viewBottom = railScrollTop + railClientH;
    if (cardTop < railScrollTop || cardTop + THUMB_PITCH > viewBottom) {
      const target = Math.max(0, cardTop - Math.max(0, (railClientH - THUMB_PITCH) * 0.5));
      railBodyEl.scrollTo({ top: target, behavior: 'smooth' });
    }
  });

  function setRailTab(next: SideRailTab): void { studio.sideRailTab = next; }

  function toggleTocNode(idx: number): void {
    const next = new Set(collapsedToc);
    if (next.has(idx)) next.delete(idx); else next.add(idx);
    collapsedToc = next;
  }

  async function runThumbAction(pageIdx: number, action: 'rotate-left' | 'rotate-right' | 'extract' | 'delete'): Promise<void> {
    thumbMenu = null;
    if (!doc) return;
    if (action === 'extract') {
      const out = await extractSinglePagePdf(doc, pageIdx).catch((e) => { studio.showToast(String(e)); return null; });
      if (out && !out.startsWith('preview://')) await studio.openOrReloadPath(out, doc.password);
      return;
    }
    if (action === 'delete' && doc.pageCount <= 1) return;
    await studio.stageTabOrganize(buildSinglePageOrganizeOps(doc.pageCount, pageIdx, action));
  }

  function clearDebounce(): void {
    if (debounceTimer !== null) { window.clearTimeout(debounceTimer); debounceTimer = null; }
  }

  async function submitSearch(): Promise<void> {
    clearDebounce();
    if (!searchInput.trim()) { hasSearched = false; await studio.runSearch('', matchCase, matchDiacritics); return; }
    await studio.runSearch(searchInput, matchCase, matchDiacritics);
    hasSearched = true;
  }

  function scheduleLiveSearch(): void {
    clearDebounce();
    if (!searchInput.trim()) { hasSearched = false; void studio.runSearch('', matchCase, matchDiacritics); return; }
    debounceTimer = window.setTimeout(() => { debounceTimer = null; void submitSearch(); }, 180);
  }

  function handleSearchKeydown(event: KeyboardEvent): void {
    if (isComposing || event.isComposing || event.keyCode === 229) return;
    if (event.key === 'Escape') {
      event.preventDefault(); clearDebounce();
      if (searchInput.trim()) { searchInput = ''; hasSearched = false; void studio.runSearch('', matchCase, matchDiacritics); }
      else { studio.sideRailOpen = false; }
      return;
    }
    if (event.key === 'Enter') {
      if (event.isComposing || event.keyCode === 229) return;
      event.preventDefault(); clearDebounce();
      if (doc && searchInput.trim() === doc.searchQuery.trim() && doc.searchResults.length > 0) {
        studio.stepSearchMatch(event.shiftKey ? -1 : 1);
      } else { void submitSearch(); }
    }
  }
</script>

{#if doc && studio.sideRailOpen}
  <aside class="side-rail">
    <div class="rail-tabs" role="tablist" use:rovingTabs>
      <button id="rail-tab-thumbs" type="button" role="tab" tabindex={studio.sideRailTab === 'thumbs' ? 0 : -1} class="rail-tab" class:selected={studio.sideRailTab === 'thumbs'} aria-selected={studio.sideRailTab === 'thumbs'} aria-controls={studio.sideRailTab === 'thumbs' ? 'rail-panel-thumbs' : undefined} onclick={() => setRailTab('thumbs')} title={i18n.msg.railThumbs}>
        <Grid2x2 size={14} /><span>{i18n.msg.railThumbs}</span>
      </button>
      <button id="rail-tab-toc" type="button" role="tab" tabindex={studio.sideRailTab === 'toc' ? 0 : -1} class="rail-tab" class:selected={studio.sideRailTab === 'toc'} aria-selected={studio.sideRailTab === 'toc'} aria-controls={studio.sideRailTab === 'toc' ? 'rail-panel-toc' : undefined} onclick={() => setRailTab('toc')} title={i18n.msg.railToc}>
        <ListTree size={14} /><span>{i18n.msg.railToc}</span>
      </button>
      <button id="rail-tab-search" type="button" role="tab" tabindex={studio.sideRailTab === 'search' ? 0 : -1} class="rail-tab" class:selected={studio.sideRailTab === 'search'} aria-selected={studio.sideRailTab === 'search'} aria-controls={studio.sideRailTab === 'search' ? 'rail-panel-search' : undefined} onclick={() => setRailTab('search')} title={i18n.msg.railSearch}>
        <Search size={14} /><span>{i18n.msg.railSearch}</span>
      </button>
      {#if hasLayers}
        <button id="rail-tab-layers" type="button" role="tab" tabindex={studio.sideRailTab === 'layers' ? 0 : -1} class="rail-tab" class:selected={studio.sideRailTab === 'layers'} aria-selected={studio.sideRailTab === 'layers'} aria-controls={studio.sideRailTab === 'layers' ? 'rail-panel-layers' : undefined} onclick={() => setRailTab('layers')} title={i18n.msg.railLayers}>
          <Layers size={14} /><span>{i18n.msg.railLayers}</span>
        </button>
      {/if}
      <button id="rail-tab-attachments" type="button" role="tab" tabindex={studio.sideRailTab === 'attachments' ? 0 : -1} class="rail-tab" class:selected={studio.sideRailTab === 'attachments'} aria-selected={studio.sideRailTab === 'attachments'} aria-controls={studio.sideRailTab === 'attachments' ? 'rail-panel-attachments' : undefined} onclick={() => setRailTab('attachments')} title={i18n.msg.railAttachments}>
        <Paperclip size={14} /><span>{i18n.msg.railAttachments}{doc.attachments.length > 0 ? ` (${doc.attachments.length})` : ''}</span>
      </button>
    </div>

    <div id={`rail-panel-${studio.sideRailTab}`} role="tabpanel" aria-labelledby={`rail-tab-${studio.sideRailTab}`} class="rail-body" bind:this={railBodyEl} bind:clientHeight={railClientH} onscroll={() => { if (railBodyEl) railScrollTop = railBodyEl.scrollTop; }}>
      {#if studio.sideRailTab === 'thumbs'}
        <div class="thumbs-list">
          {#if visibleThumbRange.topPad > 0}
            <div class="thumbs-spacer" style:height={`${visibleThumbRange.topPad}px`} aria-hidden="true"></div>
          {/if}
          {#each visibleThumbRange.pages as pageIdx (pageIdx)}
            <button
              type="button" class="thumb-card" class:active={doc.currentPage === pageIdx}
              aria-current={doc.currentPage === pageIdx ? 'page' : undefined}
              onclick={(e) => e.altKey ? studio.toggleSplitView(pageIdx) : studio.jumpToPage(pageIdx)}
              oncontextmenu={(e) => { e.preventDefault(); thumbMenu = { pageIdx, x: e.clientX, y: e.clientY }; }}
            >
              <canvas class="thumb-canvas" use:pageCanvasAction={{ docId: doc.docId, pageIndex: pageIdx, dpi: 36, version: doc.versionBump, rotation: doc.viewRotation, priority: 0 }}></canvas>
              <span class="thumb-num tabular-nums">{pageIdx + 1}</span>
            </button>
          {/each}
          {#if thumbMenu}
            <div class="thumb-ctx" role="menu" style:left={`${thumbMenu.x}px`} style:top={`${thumbMenu.y}px`} use:menuPopover={{ onClose: () => (thumbMenu = null) }}>
              <button type="button" role="menuitem" onclick={() => void runThumbAction(thumbMenu!.pageIdx, 'rotate-left')}>{i18n.msg.thumbRotateLeft}</button>
              <button type="button" role="menuitem" onclick={() => void runThumbAction(thumbMenu!.pageIdx, 'rotate-right')}>{i18n.msg.thumbRotateRight}</button>
              <button type="button" role="menuitem" onclick={() => void runThumbAction(thumbMenu!.pageIdx, 'extract')}>{i18n.msg.thumbExtractPage}</button>
              {#if doc.pageCount > 1}
                <button type="button" role="menuitem" onclick={() => void runThumbAction(thumbMenu!.pageIdx, 'delete')}>{i18n.msg.thumbDeletePage}</button>
              {/if}
            </div>
          {/if}
          {#if visibleThumbRange.bottomPad > 0}
            <div class="thumbs-spacer" style:height={`${visibleThumbRange.bottomPad}px`} aria-hidden="true"></div>
          {/if}
        </div>
      {:else if studio.sideRailTab === 'toc'}
        {#if doc.toc.length === 0}
          <p class="rail-empty">{i18n.msg.tocEmpty}</p>
        {:else}
          <div class="toc-list">
            {#each doc.toc as entry, idx (`${entry.title}:${entry.page_index ?? -1}:${idx}`)}
              {@const meta = visibleTocIndices.get(idx)}
              {#if meta}
                <div class="toc-item" style:padding-left={`${6 + Math.min(entry.level, 3) * 12}px`}>
                  {#if meta.hasChildren}
                    <button type="button" class="toc-toggle" aria-expanded={!meta.isCollapsed} aria-label={i18n.msg.tocToggleChildren} onclick={() => toggleTocNode(idx)}>
                      {#if meta.isCollapsed}<ChevronRight size={13} />{:else}<ChevronDown size={13} />{/if}
                    </button>
                  {:else}
                    <span class="toc-spacer" aria-hidden="true"></span>
                  {/if}
                  <button
                    type="button" class="toc-row"
                    onclick={(e) => {
                      if (entry.page_index === null) return;
                      if (e.altKey) studio.toggleSplitView(entry.page_index);
                      else studio.jumpToPage(entry.page_index);
                    }}
                  >
                    <span class="toc-title">{entry.title}</span>
                    {#if entry.page_index !== null}
                      <span class="toc-page tabular-nums">{entry.page_index + 1}</span>
                    {/if}
                  </button>
                </div>
              {/if}
            {/each}
          </div>
        {/if}
      {:else if studio.sideRailTab === 'search'}
        <form class="search-form" onsubmit={(e) => { e.preventDefault(); void submitSearch(); }}>
          <input
            type="search" class="search-input"
            bind:this={searchInputEl} bind:value={searchInput}
            placeholder={i18n.msg.searchInputPlaceholder} aria-label={i18n.msg.railSearch}
            oncompositionstart={() => (isComposing = true)}
            oncompositionend={() => { isComposing = false; scheduleLiveSearch(); }}
            oninput={() => {
              if (!searchInput.trim()) { hasSearched = false; void studio.runSearch('', matchCase, matchDiacritics); }
              else if (!isComposing) scheduleLiveSearch();
            }}
            onkeydown={handleSearchKeydown}
          />
          <button type="submit" class="search-btn">{i18n.msg.searchButton}</button>
        </form>

        <div class="search-toggles">
          <button type="button" class="toggle-chip" class:active={matchCase} aria-pressed={matchCase} title={i18n.msg.searchMatchCase} aria-label={i18n.msg.searchMatchCase} onclick={async () => { matchCase = !matchCase; if (searchInput.trim()) { await studio.runSearch(searchInput, matchCase, matchDiacritics); hasSearched = true; } }}>Aa</button>
          <button type="button" class="toggle-chip" class:active={matchDiacritics} aria-pressed={matchDiacritics} title={i18n.msg.searchMatchDiacritics} aria-label={i18n.msg.searchMatchDiacritics} onclick={async () => { matchDiacritics = !matchDiacritics; if (searchInput.trim()) { await studio.runSearch(searchInput, matchCase, matchDiacritics); hasSearched = true; } }}>Á/A</button>
        </div>

        {#if doc.searchHasLegacyEncoding}
          <p class="search-notice">{i18n.msg.searchLegacyEncodingNote}</p>
        {/if}
        {#if doc.searchTruncated}
          <p class="search-notice warn">{i18n.msg.searchTruncatedHint.replace('{count}', String(doc.searchResults.length))}</p>
        {/if}

        {#if doc.searchResults.length > 0}
          <div class="search-nav-row" aria-live="polite">
            <span class="search-count tabular-nums">{doc.activeSearchMatchIndex + 1} / {doc.searchResults.length}</span>
            <div class="search-nav-btns">
              <button type="button" class="nav-step-btn" onclick={() => studio.stepSearchMatch(-1)} title={i18n.msg.searchPrevMatch} aria-label={i18n.msg.searchPrevMatch}><ChevronUp size={14} /></button>
              <button type="button" class="nav-step-btn" onclick={() => studio.stepSearchMatch(1)} title={i18n.msg.searchNextMatch} aria-label={i18n.msg.searchNextMatch}><ChevronDown size={14} /></button>
            </div>
          </div>
          <div class="results-list">
            {#each doc.searchResults as hit, idx (`${hit.page_index}:${idx}`)}
              <button type="button" class="search-hit" class:active={doc.activeSearchMatchIndex === idx} aria-current={doc.activeSearchMatchIndex === idx ? 'true' : undefined} onclick={() => { doc.activeSearchMatchIndex = idx; studio.jumpToPage(hit.page_index, hit.rects[0]); }}>
                <span class="hit-page tabular-nums">{i18n.msg.pageLabel} {hit.page_index + 1}</span>
                <span class="hit-snippet">{formatSearchSnippet(hit.snippet, doc.searchQuery)}</span>
              </button>
            {/each}
          </div>
        {:else if showScanOcrHint}
          <div class="scan-empty-card" role="status">
            <p>{i18n.msg.searchScanEmptyHint}</p>
            <button type="button" class="ocr-cta" onclick={() => (studio.ocrModalOpen = true)}><ScanText size={14} /><span>{i18n.msg.searchRunOcrCta}</span></button>
          </div>
        {:else}
          <p class="rail-empty">{hasSearched ? i18n.msg.searchNoResults : i18n.msg.searchEmpty}</p>
        {/if}
      {:else if studio.sideRailTab === 'attachments'}
        <SideRailAttachments {doc} />
      {:else if studio.sideRailTab === 'layers' && hasLayers}
        <div class="layers-head">
          <p class="layers-hint">{i18n.msg.layersHint}</p>
          <button type="button" class="layers-reset-btn" onclick={() => void studio.resetAllLayers()} title={i18n.msg.layersReset}><RotateCcw size={12} /><span>{i18n.msg.layersReset}</span></button>
        </div>
        <div class="layers-list">
          {#each doc.layers as layer (layer.object_id.join(':'))}
            <label class="layer-row">
              <input type="checkbox" checked={layer.visible} disabled={layer.locked} onchange={(e) => studio.toggleLayer(layer.object_id[0], layer.object_id[1], (e.currentTarget as HTMLInputElement).checked)} />
              <span>{layer.name}</span>
            </label>
          {/each}
        </div>
      {/if}
    </div>
  </aside>
{/if}

<style>
  @keyframes rail-slide-in { from { opacity: 0; transform: translate3d(-12px, 0, 0); } to { opacity: 1; transform: translate3d(0, 0, 0); } }
  .side-rail { width: 264px; min-width: 264px; height: 100%; display: flex; flex-direction: column; background-color: var(--bg-chrome); border-right: 1px solid var(--border); animation: rail-slide-in 160ms cubic-bezier(0.22, 1, 0.36, 1); overflow: hidden; }
  @media (prefers-reduced-motion: reduce) { .side-rail { animation: none; } }
  .rail-tabs { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; padding: 8px; border-bottom: 1px solid var(--border); }
  .rail-tab { height: 30px; padding: 0 8px; border: 1px solid transparent; border-radius: 6px; background: var(--bg-desk); color: var(--ink-muted); font-size: 12px; font-weight: 500; display: inline-flex; align-items: center; justify-content: center; gap: 4px; cursor: pointer; white-space: nowrap; }
  .rail-tab.selected { background-color: var(--accent-soft); color: var(--accent); font-weight: 600; }
  .rail-body { flex: 1; overflow-y: auto; padding: 8px; }
  .thumbs-list { display: flex; flex-direction: column; gap: 12px; align-items: center; }
  .thumbs-spacer { width: 100%; flex-shrink: 0; }
  .thumb-card { width: 152px; height: 212px; padding: 8px; border-radius: 8px; border: 2px solid transparent; background-color: var(--bg-desk); display: flex; flex-direction: column; align-items: center; justify-content: space-between; gap: 6px; cursor: pointer; }
  .thumb-card.active { border-color: var(--accent); background-color: var(--accent-soft); }
  .thumb-canvas { max-width: 100%; max-height: 174px; width: auto; height: auto; object-fit: contain; background-color: var(--bg-paper); box-shadow: 0 2px 6px rgba(0, 0, 0, 0.12); filter: var(--paper-filter); }
  .thumb-num { font-size: 12px; color: var(--ink-muted); }
  .thumb-ctx { position: fixed; z-index: 60; min-width: 164px; padding: 6px; border-radius: 9px; border: 1px solid var(--border); background: var(--bg-chrome); box-shadow: var(--shadow-float); display: flex; flex-direction: column; gap: 2px; }
  .thumb-ctx button { height: 30px; padding: 0 10px; border: none; border-radius: 6px; background: transparent; color: var(--ink); font-size: 12px; text-align: left; cursor: pointer; }
  .thumb-ctx button:hover { background: var(--accent-soft); color: var(--accent); }
  .toc-list, .layers-list, .results-list { display: flex; flex-direction: column; gap: 8px; }
  .toc-item { display: flex; align-items: flex-start; gap: 2px; }
  .toc-toggle, .toc-spacer { width: 24px; height: 26px; flex-shrink: 0; display: inline-flex; align-items: center; justify-content: center; border: none; background: transparent; color: var(--ink-muted); cursor: pointer; padding: 0; }
  .toc-row { width: 100%; padding: 8px 12px; border: none; border-radius: 6px; background: transparent; color: var(--ink); font-size: 12px; display: flex; align-items: flex-start; justify-content: space-between; gap: 8px; text-align: left; cursor: pointer; }
  .toc-row:hover, .layer-row:hover { background-color: var(--bg-desk); }
  .toc-title { flex: 1; line-height: 1.35; }
  .toc-page { font-size: 12px; color: var(--ink-muted); }
  .search-form { display: flex; gap: 8px; margin-bottom: 8px; }
  .search-input { flex: 1; min-width: 0; height: 30px; padding: 0 8px; border: 1px solid var(--border-control); border-radius: 6px; background-color: var(--bg-desk); color: var(--ink); font-size: 12px; }
  .search-btn { height: 30px; padding: 0 10px; border: none; border-radius: 6px; background-color: var(--accent); color: var(--accent-ink); font-size: 12px; font-weight: 600; cursor: pointer; }
  .search-toggles { display: flex; align-items: center; gap: 8px; margin-bottom: 8px; }
  .toggle-chip { height: 28px; padding: 0 9px; border: 1px solid var(--border-control); border-radius: 6px; background: var(--bg-desk); color: var(--ink-muted); font-size: 12px; font-weight: 600; cursor: pointer; }
  .toggle-chip.active { border-color: var(--accent); background: var(--accent-soft); color: var(--accent); }
  .search-notice { margin: 0 0 8px; padding: 6px 8px; border-radius: 6px; border: 1px solid var(--border); background: var(--bg-desk); color: var(--ink-muted); font-size: 12px; line-height: 1.35; }
  .search-notice.warn { border-color: var(--warn-ink); background: var(--warn-soft); color: var(--warn-ink); }
  .search-nav-row { display: flex; align-items: center; justify-content: space-between; padding: 4px 6px; }
  .search-count { font-size: 12px; color: var(--accent); font-weight: 600; }
  .search-nav-btns { display: inline-flex; gap: 8px; }
  .nav-step-btn { width: 28px; height: 28px; border: 1px solid var(--border-control); border-radius: 6px; background: var(--bg-desk); color: var(--ink); display: inline-flex; align-items: center; justify-content: center; cursor: pointer; }
  .search-hit { width: 100%; padding: 8px; border: 1px solid var(--border); border-radius: 6px; background-color: var(--bg-desk); color: var(--ink); display: flex; flex-direction: column; gap: 4px; text-align: left; cursor: pointer; }
  .search-hit.active { border-color: var(--accent); background-color: var(--accent-soft); }
  .hit-page { font-size: 12px; font-weight: 600; color: var(--accent); }
  .hit-snippet { font-size: 12px; color: var(--ink-muted); line-height: 1.35; word-break: break-word; }
  .scan-empty-card { margin: 4px 0; padding: 10px; border-radius: 8px; border: 1px solid var(--border-strong); background: var(--bg-desk); display: flex; flex-direction: column; gap: 8px; font-size: 12px; color: var(--ink); }
  .scan-empty-card p { margin: 0; line-height: 1.4; }
  .ocr-cta { height: 30px; padding: 0 10px; border: none; border-radius: 6px; background: var(--accent); color: var(--accent-ink); font-size: 12px; font-weight: 600; display: inline-flex; align-items: center; justify-content: center; gap: 6px; cursor: pointer; }
  .layers-head { display: flex; flex-direction: column; gap: 6px; margin-bottom: 6px; }
  .layers-reset-btn { height: 28px; padding: 0 10px; border: 1px solid var(--border-control); border-radius: 6px; background: var(--bg-desk); color: var(--ink); font-size: 12px; display: inline-flex; align-items: center; justify-content: center; gap: 5px; cursor: pointer; }
  .layers-hint, .rail-empty { margin: 0; padding: 8px; font-size: 12px; color: var(--ink-muted); line-height: 1.4; }
  .layer-row { display: flex; align-items: center; gap: 8px; padding: 8px; border-radius: 6px; font-size: 12px; cursor: pointer; }
  @media (max-width: 720px) { .side-rail { width: 100%; min-width: 0; height: auto; max-height: 36vh; border-right: none; border-bottom: 1px solid var(--border); } }
</style>
