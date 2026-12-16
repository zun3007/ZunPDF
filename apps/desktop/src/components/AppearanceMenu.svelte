<script lang="ts">
  import { BookOpen, Globe, Moon, Sun } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { studio } from '../lib/store.svelte';
  import type { ThemeMode } from '../lib/types';

  let { open = $bindable(false) }: { open: boolean } = $props();
  let wrapEl = $state<HTMLDivElement | null>(null);
  let triggerEl = $state<HTMLButtonElement | null>(null);

  const activeThemeLabel = $derived(
    studio.theme === 'dark'
      ? i18n.msg.themeDark
      : studio.theme === 'sepia'
        ? i18n.msg.themeSepia
        : i18n.msg.themeLight,
  );

  function selectTheme(next: ThemeMode): void {
    studio.setTheme(next);
  }

  function handleWindowPointerDown(event: PointerEvent): void {
    if (!open || !wrapEl) return;
    if (!wrapEl.contains(event.target as Node)) {
      open = false;
    }
  }

  function handleWindowKeydown(event: KeyboardEvent): void {
    if (open && event.key === 'Escape') {
      event.preventDefault();
      open = false;
      queueMicrotask(() => triggerEl?.focus({ preventScroll: true }));
    }
  }
  function handleWrapFocusOut(event: FocusEvent): void {
    if (!open || !wrapEl) return;
    if (event.relatedTarget instanceof Node && !wrapEl.contains(event.relatedTarget)) {
      open = false;
    }
  }
</script>

<svelte:window onpointerdown={handleWindowPointerDown} onkeydown={handleWindowKeydown} />

<div class="popover-wrap" bind:this={wrapEl} onfocusout={handleWrapFocusOut}>
  <button
    bind:this={triggerEl}
    type="button"
    class="icon-btn"
    class:pressed={open}
    onclick={() => (open = !open)}
    title={activeThemeLabel}
    aria-label={activeThemeLabel}
    aria-haspopup="dialog"
    aria-expanded={open}
  >
    {#if studio.theme === 'dark'}
      <Moon size={15} />
    {:else if studio.theme === 'sepia'}
      <BookOpen size={15} />
    {:else}
      <Sun size={15} />
    {/if}
  </button>

  {#if open}
    <div class="appearance-menu" role="dialog" aria-label={activeThemeLabel}>
      <div class="menu-group-label">{i18n.msg.themeLight} / {i18n.msg.themeDark}</div>
      <button
        type="button"
        aria-pressed={studio.theme === 'light'}
        class="menu-item"
        class:selected={studio.theme === 'light'}
        onclick={() => selectTheme('light')}
      >
        <Sun size={14} /> <span>{i18n.msg.themeLight}</span>
      </button>
      <button
        type="button"
        aria-pressed={studio.theme === 'sepia'}
        class="menu-item"
        class:selected={studio.theme === 'sepia'}
        onclick={() => selectTheme('sepia')}
      >
        <BookOpen size={14} /> <span>{i18n.msg.themeSepia}</span>
      </button>
      <button
        type="button"
        aria-pressed={studio.theme === 'dark'}
        class="menu-item"
        class:selected={studio.theme === 'dark'}
        onclick={() => selectTheme('dark')}
      >
        <Moon size={14} /> <span>{i18n.msg.themeDark}</span>
      </button>

      {#if studio.theme === 'dark'}
        <label class="night-paper-row">
          <input
            type="checkbox"
            checked={studio.nightPaperTint}
            onchange={() => studio.toggleNightPaperTint()}
          />
          <span>{i18n.msg.nightPaperToggle}</span>
        </label>
      {/if}

      <div class="menu-divider"></div>
      <div class="menu-group-label">{i18n.msg.language}</div>
      <div class="lang-row">
        <button
          type="button"
          aria-pressed={i18n.locale === 'vi'}
          class="lang-pill"
          class:selected={i18n.locale === 'vi'}
          onclick={() => i18n.setLocale('vi')}
        >
          <Globe size={13} /> Tiếng Việt
        </button>
        <button
          type="button"
          aria-pressed={i18n.locale === 'en'}
          class="lang-pill"
          class:selected={i18n.locale === 'en'}
          onclick={() => i18n.setLocale('en')}
        >
          English
        </button>
      </div>
    </div>
  {/if}
</div>

<style>
  .popover-wrap {
    position: relative;
  }

  .icon-btn {
    width: 28px;
    height: 28px;
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: 1px solid transparent;
    border-radius: 7px;
    background: transparent;
    color: var(--ink-muted);
    cursor: pointer;
  }

  .icon-btn:hover {
    background-color: var(--bg-desk);
    color: var(--ink);
  }

  .icon-btn.pressed {
    background-color: var(--accent-soft);
    color: var(--accent);
  }

  .appearance-menu {
    position: absolute;
    right: 0;
    top: calc(100% + 6px);
    width: 232px;
    padding: 8px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background-color: var(--bg-chrome);
    box-shadow: var(--shadow-float);
    z-index: 40;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .menu-group-label {
    font-size: 11px;
    font-weight: 600;
    color: var(--ink-subtle);
    padding: 4px 8px;
  }

  .menu-item {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 32px;
    padding: 0 8px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--ink);
    font-size: 12.5px;
    cursor: pointer;
    text-align: left;
  }

  .menu-item:hover {
    background-color: var(--bg-desk);
  }

  .menu-item.selected {
    background-color: var(--accent-soft);
    color: var(--accent);
    font-weight: 600;
  }

  .night-paper-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px;
    font-size: 12px;
    color: var(--ink-muted);
    cursor: pointer;
  }

  .menu-divider {
    height: 1px;
    background-color: var(--border);
    margin: 4px 0;
  }

  .lang-row {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
    padding-top: 4px;
  }

  .lang-pill {
    height: 28px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg-desk);
    color: var(--ink-muted);
    font-size: 12px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    cursor: pointer;
  }

  .lang-pill.selected {
    border-color: var(--accent);
    background-color: var(--accent-soft);
    color: var(--accent);
    font-weight: 600;
  }
</style>
