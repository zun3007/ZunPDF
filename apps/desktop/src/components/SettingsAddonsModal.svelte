<script lang="ts">
  import { Download, RefreshCw, Settings, Sparkles, X } from 'lucide-svelte';
  import pkg from '../../package.json';
  import logoImg from '../assets/zunpdf-logo.png';
  import { i18n } from '../i18n/index.svelte';
  import { modalDialog } from '../lib/a11y';
  import { openDefaultAppsSettings } from '../lib/ipc';
  import { checkForAppUpdate, installAddon, installAppUpdate, listAddons } from '../lib/ipc_phase3';
  import { studio } from '../lib/store.svelte';
  import type { AddonId, AddonStatus } from '../lib/types';

  let dialogEl = $state<HTMLDialogElement | null>(null);
  let addons = $state<AddonStatus[]>([]);
  let manifestUrls = $state<Record<string, string>>({});
  let installingId = $state<AddonId | null>(null);
  let updateNote = $state<string | null>(null);
  let updateAvailable = $state(false);
  let installingUpdate = $state(false);
  let checkingUpdate = $state(false);
  let appVersion = $state(pkg.version);
  let pressedOutside = false;

  function isOutside(e: PointerEvent): boolean {
    if (!dialogEl) return false;
    const r = dialogEl.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  }

  function addonDescription(pack: AddonStatus): string {
    if (pack.id === 'OcrVietnamesePack') {
      return pack.installed ? i18n.msg.addonOcrReady : i18n.msg.addonOcrDesc;
    }
    return pack.installed ? i18n.msg.addonFormsReady : i18n.msg.addonFormsDesc;
  }

  async function loadAddons(): Promise<void> {
    try {
      addons = await listAddons();
    } catch (err) {
      addons = [];
      studio.showToast(String(err));
    }
  }

  $effect(() => {
    if (!dialogEl) return;
    if (studio.settingsModalOpen && !dialogEl.open) {
      updateAvailable = Boolean(studio.availableUpdateVersion);
      updateNote = studio.availableUpdateVersion
        ? i18n.msg.updateFound.replace('{version}', studio.availableUpdateVersion)
        : null;
      dialogEl.showModal();
      void loadAddons();
      if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
        void import('@tauri-apps/api/app')
          .then(({ getVersion }) => getVersion())
          .then((v) => (appVersion = v))
          .catch(() => undefined);
      }
    } else if (!studio.settingsModalOpen && dialogEl.open) {
      dialogEl.close();
    }
  });

  function close(): void {
    studio.settingsModalOpen = false;
  }

  async function runCheckUpdate(): Promise<void> {
    checkingUpdate = true;
    try {
      const res = await checkForAppUpdate();
      updateAvailable = res.available;
      studio.availableUpdateVersion = res.available ? (res.version ?? null) : null;
      updateNote = res.available
        ? i18n.msg.updateFound.replace('{version}', res.version ?? '')
        : i18n.msg.updateLatest;
    } catch (err) {
      updateNote = String(err);
    } finally {
      checkingUpdate = false;
    }
  }

  async function runInstallUpdate(): Promise<void> {
    installingUpdate = true;
    try {
      const ok = await installAppUpdate();
      if (ok) {
        updateAvailable = false;
        studio.availableUpdateVersion = null;
        updateNote = i18n.msg.updateRestartReady;
      }
    } catch (err) {
      updateNote = String(err);
    } finally {
      installingUpdate = false;
    }
  }

  async function triggerAddonInstall(id: AddonId, customUrl = ''): Promise<void> {
    installingId = id;
    try {
      const updated = await installAddon(id, customUrl.trim());
      addons = addons.map((a) => (a.id === id ? updated : a));
      studio.showToast(i18n.msg.addonInstalledOk);
    } catch (err) {
      studio.showToast(String(err));
    } finally {
      installingId = null;
    }
  }
</script>

<dialog
  bind:this={dialogEl}
  use:modalDialog={{ open: studio.settingsModalOpen, onClose: close }}
  closedby="any"
  aria-labelledby="settings-modal-title"
  class="settings-dialog"
  oncancel={(e) => {
    e.preventDefault();
    close();
  }}
  onclose={close}
  onpointerdown={(e) => (pressedOutside = isOutside(e))}
  onpointerup={(e) => {
    const outside = pressedOutside && isOutside(e);
    pressedOutside = false;
    if (outside) close();
  }}
>
  <header class="modal-head">
    <div class="head-title"><Settings size={16} /> <h2 id="settings-modal-title" class="modal-title">{i18n.msg.settingsTitle}</h2></div>
    <button type="button" class="close-btn" onclick={close} aria-label={i18n.msg.cancel}><X size={15} /></button>
  </header>

  <div class="modal-body">
    <div class="about-strip">
      <img src={logoImg} alt="ZunPDF" width="38" height="38" class="about-logo" />
      <div class="about-copy">
        <strong>ZunPDF v{appVersion}</strong>
        <span>{i18n.msg.privacyBadge}</span>
      </div>
      <button type="button" class="btn-outline" onclick={() => openDefaultAppsSettings()}>
        {i18n.msg.defaultAppBtn}
      </button>
    </div>

    <div class="pref-group">
      <label class="toggle-row">
        <input type="checkbox" checked={studio.trayWarmMode} onchange={() => void studio.toggleTrayWarmMode()} />
        <span>{i18n.msg.trayToggleLabel}</span>
      </label>

      <label class="toggle-row">
        <input type="checkbox" checked={studio.autoUpdateEnabled} onchange={(e) => studio.setAutoUpdateEnabled((e.currentTarget as HTMLInputElement).checked)} />
        <span>{i18n.msg.settingsAutoUpdate}</span>
      </label>

      <label class="toggle-row">
        <input type="checkbox" checked={studio.aiEnabled} onchange={(e) => studio.setAiEnabled((e.currentTarget as HTMLInputElement).checked)} />
        <span><Sparkles size={13} /> {i18n.msg.settingsEnableAi}</span>
      </label>
    </div>

    <div class="update-row">
      <button type="button" class="btn-outline" disabled={checkingUpdate || installingUpdate} onclick={() => runCheckUpdate()}>
        <RefreshCw size={13} /> <span>{i18n.msg.settingsCheckUpdate}</span>
      </button>
      {#if updateAvailable}
        <button type="button" class="btn-soft" disabled={installingUpdate} onclick={() => runInstallUpdate()}>
          <Download size={13} /> <span>{installingUpdate ? i18n.msg.updateInstalling : i18n.msg.updateInstallBtn}</span>
        </button>
      {/if}
      {#if updateNote}<span class="update-note">{updateNote}</span>{/if}
    </div>

    <div class="addons-section">
      <strong>{i18n.msg.addonsHeading}</strong>
      {#each addons as pack (pack.id)}
        <div class="addon-card">
          <div class="addon-top">
            <div class="addon-meta">
              <strong>{pack.id === 'OcrVietnamesePack' ? i18n.msg.addonOcrName : i18n.msg.addonFormsName}</strong>
              <p class="addon-note">{addonDescription(pack)}</p>
            </div>
            {#if pack.installed}
              <span class="addon-badge ok">{pack.size_mb.toFixed(1)} MB</span>
            {:else}
              <button
                type="button"
                class="btn-soft"
                disabled={installingId !== null}
                onclick={() => triggerAddonInstall(pack.id)}
              >
                <Download size={13} />
                <span>{installingId === pack.id ? i18n.msg.addonInstalling : i18n.msg.addonAutoInstallBtn}</span>
              </button>
            {/if}
          </div>
        </div>
      {/each}

      {#if addons.some((a) => !a.installed)}
        <details class="adv-details">
          <summary>{i18n.msg.addonAdvancedToggle}</summary>
          <div class="adv-body">
            {#each addons.filter((a) => !a.installed) as pack (pack.id)}
              <div class="addon-install-row">
                <input
                  type="url"
                  class="field-in"
                  bind:value={manifestUrls[pack.id]}
                  placeholder={`${pack.id === 'OcrVietnamesePack' ? i18n.msg.addonOcrName : i18n.msg.addonFormsName} — ${i18n.msg.addonManifestPlaceholder}`}
                  aria-label={i18n.msg.addonManifestPlaceholder}
                />
                <button
                  type="button"
                  class="btn-outline"
                  disabled={installingId !== null || !(manifestUrls[pack.id] ?? '').trim()}
                  onclick={() => triggerAddonInstall(pack.id, manifestUrls[pack.id] ?? '')}
                >
                  <span>{i18n.msg.addonInstallBtn}</span>
                </button>
              </div>
            {/each}
          </div>
        </details>
      {/if}
    </div>
  </div>
</dialog>

<style>
  .settings-dialog { width: min(560px, 94vw); }
  .modal-head { display: flex; align-items: center; justify-content: space-between; padding: 14px 18px; border-bottom: 1px solid var(--border); }
  .head-title { display: flex; align-items: center; gap: 8px; font-size: 14px; }
  .modal-title { margin: 0; font-size: 14px; font-weight: 600; }
  .close-btn { width: 28px; height: 28px; border: none; border-radius: 6px; background: transparent; color: var(--ink-muted); cursor: pointer; display: inline-flex; align-items: center; justify-content: center; }
  .modal-body { padding: 16px 18px; display: flex; flex-direction: column; gap: 14px; max-height: 75vh; overflow-y: auto; }
  .about-strip { display: flex; align-items: center; gap: 12px; padding: 10px 12px; border-radius: 9px; border: 1px solid var(--border); background: var(--bg-desk); }
  .about-logo { border-radius: 8px; object-fit: contain; }
  .about-copy { flex: 1; display: flex; flex-direction: column; gap: 2px; font-size: 12.5px; }
  .about-copy span { font-size: 12px; color: var(--accent); }
  .pref-group { display: flex; flex-direction: column; gap: 8px; }
  .toggle-row { display: flex; align-items: center; gap: 8px; font-size: 12.5px; cursor: pointer; }
  .toggle-row span { display: inline-flex; align-items: center; gap: 5px; }
  .update-row { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .update-note { font-size: 12px; color: var(--ink-muted); }
  .addons-section { display: flex; flex-direction: column; gap: 8px; font-size: 12.5px; }
  .addon-card { padding: 10px 12px; border: 1px solid var(--border); border-radius: 8px; background: var(--bg-desk); display: flex; flex-direction: column; gap: 6px; }
  .addon-top { display: flex; align-items: center; justify-content: space-between; gap: 10px; font-size: 12.5px; }
  .addon-meta { display: flex; flex-direction: column; gap: 3px; min-width: 0; flex: 1; }
  .addon-badge { font-size: 12px; padding: 2px 8px; border-radius: 999px; background: var(--bg-chrome); color: var(--ink-muted); }
  .addon-badge.ok { background: var(--accent-soft); color: var(--accent); font-weight: 600; }
  .addon-note { margin: 0; font-size: 12px; color: var(--ink-muted); }
  .adv-details { border: 1px solid var(--border); border-radius: 8px; padding: 8px 10px; background: var(--bg-desk); }
  .adv-details summary { font-size: 12px; font-weight: 600; color: var(--ink-muted); cursor: pointer; }
  .adv-body { margin-top: 8px; display: flex; flex-direction: column; gap: 8px; }
  .addon-install-row { display: flex; gap: 8px; }
  .field-in { flex: 1; height: 30px; padding: 0 9px; border: 1px solid var(--border-control); border-radius: 6px; background: var(--bg-chrome); color: var(--ink); font-size: 12px; }
  .btn-outline, .btn-soft { height: 30px; padding: 0 11px; border-radius: 7px; font-size: 12px; font-weight: 600; display: inline-flex; align-items: center; gap: 6px; cursor: pointer; white-space: nowrap; }
  .btn-outline:disabled, .btn-soft:disabled { opacity: 0.45; cursor: not-allowed; }
  .btn-outline { border: 1px solid var(--border-control); background: transparent; color: var(--ink); }
  .btn-soft { border: 1px solid var(--accent); background: var(--accent-soft); color: var(--accent); }
</style>
