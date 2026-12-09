<script lang="ts">
  import { Grid2x2, Layers, ListTree, Search } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { pageCanvasAction } from '../lib/canvas_action';
  import { studio } from '../lib/store.svelte';
  import type { SideRailTab } from '../lib/types';

  let searchInput = $state('');

  const doc = $derived(studio.activeDoc);
  const hasLayers = $derived((doc?.layers.length ?? 0) > 0);

  $effect(() => {
    if (!hasLayers && studio.sideRailTab === 'layers') {
      studio.sideRailTab = 'thumbs';
    }
  });

  function setRailTab(next: SideRailTab): void {
    studio.sideRailTab = next;
  }

  function submitSearch(): void {
    if (!searchInput.trim()) return;
    void studio.runSearch(searchInput);
  }

  function handleSearchKeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter') {
      if (event.isComposing || event.keyCode === 229) {
        return;
      }
      event.preventDefault();
      submitSearch();
    }
  }
</script>

{#if doc && studio.sideRailOpen}
  <aside class="side-rail">
    <div class="rail-tabs" role="tablist">
      <button
        type="button"
        role="tab"
        class="rail-tab"
        class:selected={studio.sideRailTab === 'thumbs'}
        aria-selected={studio.sideRailTab === 'thumbs'}
        onclick={() => setRailTab('thumbs')}
        title={i18n.msg.railThumbs}
      >
        <Grid2x2 size={14} />
        <span>{i18n.msg.railThumbs}</span>
      </button>
      <button
        type="button"
        role="tab"
        class="rail-tab"
        class:selected={studio.sideRailTab === 'toc'}
        aria-selected={studio.sideRailTab === 'toc'}
        onclick={() => setRailTab('toc')}
        title={i18n.msg.railToc}
      >
        <ListTree size={14} />
        <span>{i18n.msg.railToc}</span>
      </button>
      <button
        type="button"
        role="tab"
        class="rail-tab"
        class:selected={studio.sideRailTab === 'search'}
        aria-selected={studio.sideRailTab === 'search'}
        onclick={() => setRailTab('search')}
        title={i18n.msg.railSearch}
      >
        <Search size={14} />
        <span>{i18n.msg.railSearch}</span>
      </button>
      {#if hasLayers}
        <button
          type="button"
          role="tab"
          class="rail-tab"
          class:selected={studio.sideRailTab === 'layers'}
          aria-selected={studio.sideRailTab === 'layers'}
          onclick={() => setRailTab('layers')}
          title={i18n.msg.railLayers}
        >
          <Layers size={14} />
          <span>{i18n.msg.railLayers}</span>
        </button>
      {/if}
    </div>

    <div class="rail-body">
      {#if studio.sideRailTab === 'thumbs'}
        <div class="thumbs-list">
          {#each Array.from({ length: doc.pageCount }, (_, i) => i) as pageIdx (pageIdx)}
            <button
              type="button"
              class="thumb-card"
              class:active={doc.currentPage === pageIdx}
              onclick={(e) => {
                if (e.altKey) {
                  studio.toggleSplitView(pageIdx);
                } else {
                  studio.setCurrentPage(pageIdx);
                }
              }}
            >
              <canvas
                class="thumb-canvas"
                use:pageCanvasAction={{
                  docId: doc.docId,
                  pageIndex: pageIdx,
                  dpi: 36,
                  version: doc.versionBump,
                  rotation: doc.viewRotation,
                  priority: 0,
                }}
              ></canvas>
              <span class="thumb-num tabular-nums">{pageIdx + 1}</span>
            </button>
          {/each}
        </div>
      {:else if studio.sideRailTab === 'toc'}
        {#if doc.toc.length === 0}
          <p class="rail-empty">{i18n.msg.tocEmpty}</p>
        {:else}
          <div class="toc-list">
            {#each doc.toc as entry}
              <button
                type="button"
                class="toc-row"
                style:padding-left={`${12 + Math.min(entry.level, 3) * 12}px`}
                onclick={(e) => {
                  if (entry.page_index === null) return;
                  if (e.altKey) {
                    studio.toggleSplitView(entry.page_index);
                  } else {
                    studio.setCurrentPage(entry.page_index);
                  }
                }}
              >
                <span class="toc-title">{entry.title}</span>
                {#if entry.page_index !== null}
                  <span class="toc-page tabular-nums">{entry.page_index + 1}</span>
                {/if}
              </button>
            {/each}
          </div>
        {/if}
      {:else if studio.sideRailTab === 'search'}
        <form
          class="search-form"
          onsubmit={(e) => {
            e.preventDefault();
            submitSearch();
          }}
        >
          <input
            type="search"
            class="search-input"
            bind:value={searchInput}
            placeholder={i18n.msg.searchInputPlaceholder}
            aria-label={i18n.msg.railSearch}
            onkeydown={handleSearchKeydown}
          />
          <button type="submit" class="search-btn">{i18n.msg.searchButton}</button>
        </form>

        {#if doc.searchResults.length > 0}
          <div class="search-count">
            {i18n.format(i18n.msg.searchMatchesCount, { count: doc.searchResults.length })}
          </div>
          <div class="toc-list">
            {#each doc.searchResults as hit}
              <button
                type="button"
                class="search-hit"
                onclick={() => studio.setCurrentPage(hit.page_index)}
              >
                <span class="hit-page tabular-nums">{i18n.msg.pageLabel} {hit.page_index + 1}</span>
                <span class="hit-snippet">{hit.snippet}</span>
              </button>
            {/each}
          </div>
        {:else}
          <p class="rail-empty">{i18n.msg.searchEmpty}</p>
        {/if}
      {:else if studio.sideRailTab === 'layers' && hasLayers}
        <p class="layers-hint">{i18n.msg.layersHint}</p>
        <div class="layers-list">
          {#each doc.layers as layer (layer.object_id.join(':'))}
            <label class="layer-row">
              <input
                type="checkbox"
                checked={layer.visible}
                disabled={layer.locked}
                onchange={(e) =>
                  studio.toggleLayer(
                    layer.object_id[0],
                    layer.object_id[1],
                    (e.currentTarget as HTMLInputElement).checked,
                  )}
              />
              <span>{layer.name}</span>
            </label>
          {/each}
        </div>
      {/if}
    </div>
  </aside>
{/if}

<style>
  @keyframes rail-slide-in {
    from { opacity: 0; transform: translate3d(-12px, 0, 0); }
    to { opacity: 1; transform: translate3d(0, 0, 0); }
  }
  .side-rail {
    width: 264px; min-width: 264px; height: 100%; display: flex; flex-direction: column;
    background-color: var(--bg-chrome); border-right: 1px solid var(--border);
    animation: rail-slide-in 160ms cubic-bezier(0.22, 1, 0.36, 1); overflow: hidden;
  }
  @media (prefers-reduced-motion: reduce) { .side-rail { animation: none; } }

  .rail-tabs {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
    padding: 8px;
    border-bottom: 1px solid var(--border);
  }

  .rail-tab {
    height: 30px;
    padding: 0 8px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: var(--bg-desk);
    color: var(--ink-muted);
    font-size: 12px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    cursor: pointer;
    white-space: nowrap;
  }

  .rail-tab.selected {
    background-color: var(--accent-soft);
    color: var(--accent);
    font-weight: 600;
  }

  .rail-body {
    flex: 1;
    overflow-y: auto;
    padding: 8px;
  }

  .thumbs-list {
    display: flex;
    flex-direction: column;
    gap: 12px;
    align-items: center;
  }

  .thumb-card {
    width: 152px;
    padding: 8px;
    border-radius: 8px;
    border: 2px solid transparent;
    background-color: var(--bg-desk);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    cursor: pointer;
  }

  .thumb-card.active {
    border-color: var(--accent);
    background-color: var(--accent-soft);
  }

  .thumb-canvas {
    width: 100%;
    height: auto;
    background-color: var(--bg-paper);
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.12);
    filter: var(--paper-filter);
  }

  .thumb-num {
    font-size: 11px;
    color: var(--ink-muted);
  }

  .toc-list,
  .layers-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .toc-row {
    width: 100%;
    padding: 8px 12px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--ink);
    font-size: 12px;
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
    text-align: left;
    cursor: pointer;
  }

  .toc-row:hover {
    background-color: var(--bg-desk);
  }

  .toc-title {
    flex: 1;
    line-height: 1.35;
  }

  .toc-page {
    font-size: 11px;
    color: var(--ink-muted);
  }

  .search-form {
    display: flex;
    gap: 4px;
    margin-bottom: 8px;
  }

  .search-input {
    flex: 1;
    min-width: 0;
    height: 30px;
    padding: 0 8px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background-color: var(--bg-desk);
    color: var(--ink);
    font-size: 12px;
  }

  .search-btn {
    height: 30px;
    padding: 0 8px;
    border: none;
    border-radius: 6px;
    background-color: var(--accent);
    color: var(--accent-ink);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }

  .search-count {
    font-size: 11.5px;
    color: var(--accent);
    font-weight: 600;
    padding: 4px 8px;
  }

  .search-hit {
    width: 100%;
    padding: 8px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background-color: var(--bg-desk);
    color: var(--ink);
    display: flex;
    flex-direction: column;
    gap: 4px;
    text-align: left;
    cursor: pointer;
  }

  .hit-page {
    font-size: 11px;
    font-weight: 600;
    color: var(--accent);
  }

  .hit-snippet {
    font-size: 12px;
    color: var(--ink-muted);
    line-height: 1.35;
  }

  .layers-hint,
  .rail-empty {
    margin: 0 0 8px 0;
    padding: 8px;
    font-size: 12px;
    color: var(--ink-muted);
    line-height: 1.4;
  }

  .layer-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px;
    border-radius: 6px;
    font-size: 12px;
    cursor: pointer;
  }

  .layer-row:hover {
    background-color: var(--bg-desk);
  }

  @media (max-width: 720px) {
    .side-rail { width: 100%; min-width: 0; height: auto; max-height: 36vh; border-right: none; border-bottom: 1px solid var(--border); }
  }
</style>
