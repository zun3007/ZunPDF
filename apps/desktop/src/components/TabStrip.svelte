<script lang="ts">
  import { Home, Minus, Plus, Square, X } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { rovingTabs } from '../lib/a11y';
  import { closeMainWindow, minimizeWindow, toggleMaximizeWindow } from '../lib/ipc';
  import { studio } from '../lib/store.svelte';
</script>

<header
  class="tab-strip"
  data-tauri-drag-region
  aria-label={i18n.msg.appName}
>
  <div class="tabs-scroll" data-tauri-drag-region>
    <div
      class="tabs-list"
      role="group"
      aria-label={i18n.msg.openTabsLabel}
      use:rovingTabs={{ itemSelector: '.tab-home, .doc-tab-select' }}
    >
      <button
        type="button"
        class="tab-home"
        class:active={studio.activeTabId === 'home'}
        aria-current={studio.activeTabId === 'home' ? 'page' : undefined}
        tabindex={studio.activeTabId === 'home' ? 0 : -1}
        onclick={() => (studio.activeTabId = 'home')}
        title={i18n.msg.homeTitle}
        aria-label={i18n.msg.homeTitle}
      >
        <Home size={14} strokeWidth={2} />
        <span>{i18n.msg.homeTitle}</span>
      </button>

      {#each studio.tabs as tab (tab.tabId)}
        <div
          class="doc-tab"
          class:active={studio.activeTabId === tab.tabId}
          onauxclick={(e) => {
            if (e.button === 1) {
              e.preventDefault();
              void studio.closeTab(tab.tabId);
            }
          }}
        >
          <button
            type="button"
            class="doc-tab-select"
            aria-current={studio.activeTabId === tab.tabId ? 'page' : undefined}
            tabindex={studio.activeTabId === tab.tabId ? 0 : -1}
            onclick={() => (studio.activeTabId = tab.tabId)}
            title={tab.title}
          >
            <span class="doc-tab-title">{tab.title}</span>
            {#if tab.isDirty}
              <span class="doc-dirty" aria-label={i18n.msg.unsavedCloseTitle}>*</span>
            {/if}
            {#if tab.isEncrypted}
              <span class="doc-dot" aria-label={i18n.msg.encryptedBadge}></span>
            {/if}
          </button>
          <button
            type="button"
            class="doc-tab-close"
            onclick={() => void studio.closeTab(tab.tabId)}
            aria-label={`${i18n.msg.closeTab} ${tab.title}`}
            title={i18n.msg.closeTab}
          >
            <X size={13} strokeWidth={2} />
          </button>
        </div>
      {/each}
    </div>

    <button
      type="button"
      class="tab-add"
      onclick={() => studio.openDialogAndFiles()}
      title={i18n.msg.openFile}
      aria-label={i18n.msg.openFile}
    >
      <Plus size={15} strokeWidth={2.1} />
    </button>
  </div>

  <div class="window-controls">
    <button
      type="button"
      class="win-btn"
      onclick={() => minimizeWindow()}
      title={i18n.msg.minimizeWindow}
      aria-label={i18n.msg.minimizeWindow}
    >
      <Minus size={14} />
    </button>
    <button
      type="button"
      class="win-btn"
      onclick={() => toggleMaximizeWindow()}
      title={i18n.msg.maximizeWindow}
      aria-label={i18n.msg.maximizeWindow}
    >
      <Square size={12} />
    </button>
    <button
      type="button"
      class="win-btn win-close"
      onclick={() => closeMainWindow()}
      title={i18n.msg.closeWindow}
      aria-label={i18n.msg.closeWindow}
    >
      <X size={14} />
    </button>
  </div>
</header>

<style>
  .tab-strip {
    height: 36px;
    min-height: 36px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-left: 8px;
    background-color: var(--bg-chrome-subtle);
    border-bottom: 1px solid var(--border);
  }

  .tabs-scroll {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    align-items: flex-end;
    gap: 8px;
    overflow-x: auto;
    scrollbar-width: none;
    padding-top: 4px;
  }

  .tabs-list {
    display: flex;
    align-items: flex-end;
    gap: 8px;
    min-width: 0;
  }

  @media (max-width: 560px) {
    .tab-home span {
      display: none;
    }
  }

  .tabs-scroll::-webkit-scrollbar {
    display: none;
  }

  .tab-home {
    height: 30px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 0 11px;
    border: 1px solid transparent;
    border-bottom: none;
    border-radius: 8px 8px 0 0;
    background: transparent;
    color: var(--ink-muted);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    flex-shrink: 0;
    transition: background-color 140ms ease, color 140ms ease;
  }

  .tab-home.active {
    background-color: var(--bg-chrome);
    color: var(--ink);
    border-color: var(--border);
  }

  .doc-tab {
    height: 30px;
    min-width: 132px;
    max-width: 300px;
    gap: 8px;
    padding-right: 4px;
    display: flex;
    align-items: center;
    border: 1px solid transparent;
    border-bottom: none;
    border-radius: 8px 8px 0 0;
    background: transparent;
    color: var(--ink-muted);
    transition: background-color 140ms ease, color 140ms ease;
  }

  .doc-tab:hover {
    background-color: rgba(128, 128, 128, 0.08);
  }

  .doc-tab.active {
    background-color: var(--bg-chrome);
    color: var(--ink);
    border-color: var(--border);
  }

  .doc-tab-select {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 4px 0 10px;
    border: none;
    background: transparent;
    color: inherit;
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    text-align: left;
  }

  .doc-tab-title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .doc-dirty {
    color: var(--accent);
    font-weight: 700;
    flex-shrink: 0;
  }

  .doc-dot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background-color: var(--accent);
    flex-shrink: 0;
  }

  .doc-tab-close {
    width: 28px;
    height: 28px;
    margin-right: 2px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--ink-subtle);
    cursor: pointer;
    flex-shrink: 0;
  }

  .doc-tab-close:hover {
    background-color: var(--border);
    color: var(--ink);
  }

  .tab-add {
    width: 28px;
    height: 28px;
    margin-bottom: 2px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--ink-muted);
    cursor: pointer;
    flex-shrink: 0;
  }

  .tab-add:hover {
    background-color: var(--border);
    color: var(--ink);
  }

  .window-controls {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 4px;
    height: 100%;
    flex-shrink: 0;
  }

  .win-btn {
    width: 32px;
    height: 28px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--ink-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background-color 120ms ease, color 120ms ease;
  }

  .win-btn:hover {
    background-color: var(--border);
    color: var(--ink);
  }

  .win-close:hover {
    background-color: #C42B1C;
    color: #FFFFFF;
  }
</style>
