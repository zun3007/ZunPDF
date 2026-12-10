<script lang="ts">
  import { Eraser, PenTool, Stamp, Trash2, Upload } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { rovingTabs } from '../lib/a11y';
  import {
    applyStampBytes,
    cleanImageWhiteBackgroundDataUrl,
    dataUrlToPngBytes,
    pickSavePdfDialog,
  } from '../lib/ipc_office';
  import { studio } from '../lib/store.svelte';
  import { effectiveBox } from '../lib/viewport_math';
  import DigitalSignTab from './DigitalSignTab.svelte';
  import FormFieldsPanel from './FormFieldsPanel.svelte';

  let activeTab = $state<'draw' | 'seal' | 'digital' | 'forms'>('draw');
  let inkColor = $state<'#111827' | '#1d4ed8'>('#1d4ed8');
  let padCanvas = $state<HTMLCanvasElement | null>(null);
  let drawing = false;
  let hasStrokes = $state(false);
  let placingStamp = $state(false);

  let sealFile = $state<File | null>(null);
  let removeWhiteBg = $state(true);
  let sealPreviewUrl = $state<string | null>(null);
  let sealDims = $state({ width: 200, height: 200 });

  const doc = $derived(studio.activeDoc);

  function startDraw(e: PointerEvent): void {
    if (!padCanvas) return;
    const ctx = padCanvas.getContext('2d');
    if (!ctx) return;
    const rect = padCanvas.getBoundingClientRect();
    const x = ((e.clientX - rect.left) / rect.width) * padCanvas.width;
    const y = ((e.clientY - rect.top) / rect.height) * padCanvas.height;
    padCanvas.setPointerCapture(e.pointerId);
    drawing = true;
    hasStrokes = true;
    ctx.strokeStyle = inkColor;
    ctx.lineWidth = 3.2;
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';
    ctx.beginPath();
    ctx.moveTo(x, y);
  }

  function moveDraw(e: PointerEvent): void {
    if (!drawing || !padCanvas) return;
    const ctx = padCanvas.getContext('2d');
    if (!ctx) return;
    const rect = padCanvas.getBoundingClientRect();
    const x = ((e.clientX - rect.left) / rect.width) * padCanvas.width;
    const y = ((e.clientY - rect.top) / rect.height) * padCanvas.height;
    ctx.lineTo(x, y);
    ctx.stroke();
  }

  function stopDraw(): void {
    drawing = false;
  }

  function clearPad(): void {
    if (!padCanvas) return;
    const ctx = padCanvas.getContext('2d');
    ctx?.clearRect(0, 0, padCanvas.width, padCanvas.height);
    hasStrokes = false;
  }

  function saveDrawnSignature(): void {
    if (!padCanvas || !hasStrokes) return;
    const dataUrl = padCanvas.toDataURL('image/png');
    studio.addSavedStamp({
      id: `sig-${Date.now()}`,
      kind: 'signature',
      label: i18n.msg.signTabDraw,
      dataUrl,
      removeWhiteBg: false,
      widthPt: 150,
      heightPt: 65,
    });
    clearPad();
  }

  async function refreshSealPreview(): Promise<void> {
    const file = sealFile;
    if (!file) {
      sealPreviewUrl = null;
      return;
    }
    try {
      const res = await cleanImageWhiteBackgroundDataUrl(file, removeWhiteBg, 232);
      if (sealFile === file) {
        sealPreviewUrl = res.dataUrl;
        sealDims = { width: res.width, height: res.height };
      }
    } catch (err) {
      studio.showToast(String(err));
    }
  }

  function handleSealUpload(e: Event): void {
    const file = (e.currentTarget as HTMLInputElement).files?.[0] ?? null;
    sealFile = file;
    void refreshSealPreview();
  }

  function saveSealToVault(): void {
    if (!sealPreviewUrl) return;
    const aspect = sealDims.height / Math.max(1, sealDims.width);
    const widthPt = 115;
    studio.addSavedStamp({
      id: `seal-${Date.now()}`,
      kind: 'seal',
      label: i18n.msg.signTabSeal,
      dataUrl: sealPreviewUrl,
      removeWhiteBg,
      widthPt,
      heightPt: Math.round(widthPt * aspect),
    });
  }

  async function placeStampAtCenter(): Promise<void> {
    if (!doc || !studio.activeStampToPlace || placingStamp) return;
    const stamp = studio.activeStampToPlace;
    placingStamp = true;
    try {
      const outPath = await pickSavePdfDialog(`signed-${doc.title}`);
      if (!outPath) return;
      const metric = doc.metrics[doc.currentPage];
      const box = metric ? effectiveBox(metric) : { left: 0, bottom: 0, right: 595, top: 842 };
      const cx = (box.left + box.right) / 2;
      const cy = (box.bottom + box.top) / 2;
      const w = studio.stampWidthPt;
      const h = Math.round(w * (stamp.heightPt / Math.max(1, stamp.widthPt)));
      const pngBytes = await dataUrlToPngBytes(stamp.dataUrl);
      await applyStampBytes(
        doc.path,
        pngBytes,
        {
          page_index: doc.currentPage,
          rect: { left: cx - w / 2, bottom: cy - h / 2, right: cx + w / 2, top: cy + h / 2 },
          remove_white_bg: stamp.removeWhiteBg,
          white_threshold: 235,
          opacity: 0.95,
        },
        outPath,
        doc.password,
      );
      studio.activeStampToPlace = null;
      studio.showToast(i18n.msg.signStampedSuccess);
      if (!outPath.startsWith('preview://')) {
        await studio.openOrReloadPath(outPath, doc.password);
      }
    } catch (err) {
      studio.showToast(String(err));
    } finally {
      placingStamp = false;
    }
  }
</script>

{#if doc && studio.activeLens === 'sign'}
  <aside id="lens-panel-sign" class="sign-drawer" aria-label={i18n.msg.signTitle}>
    <div class="drawer-head">
      <div class="head-row">
        <PenTool size={15} />
        <strong>{i18n.msg.signTitle}</strong>
      </div>
      <div class="mode-tabs" role="tablist" use:rovingTabs>
        <button
          type="button"
          role="tab"
          tabindex={activeTab === 'draw' ? 0 : -1}
          class="mode-btn"
          class:selected={activeTab === 'draw'}
          aria-selected={activeTab === 'draw'}
          onclick={() => (activeTab = 'draw')}
        >
          {i18n.msg.signTabDraw}
        </button>
        <button
          type="button"
          role="tab"
          tabindex={activeTab === 'seal' ? 0 : -1}
          class="mode-btn"
          class:selected={activeTab === 'seal'}
          aria-selected={activeTab === 'seal'}
          onclick={() => (activeTab = 'seal')}
        >
          {i18n.msg.signTabSeal}
        </button>
        <button
          type="button"
          role="tab"
          tabindex={activeTab === 'digital' ? 0 : -1}
          class="mode-btn"
          class:selected={activeTab === 'digital'}
          aria-selected={activeTab === 'digital'}
          onclick={() => (activeTab = 'digital')}
        >
          {i18n.msg.signTabDigital}
        </button>
        <button
          type="button"
          role="tab"
          tabindex={activeTab === 'forms' ? 0 : -1}
          class="mode-btn"
          class:selected={activeTab === 'forms'}
          aria-selected={activeTab === 'forms'}
          onclick={() => (activeTab = 'forms')}
        >
          {i18n.msg.signTabForms}
        </button>
      </div>
    </div>

    <div class="drawer-body">
      {#if activeTab === 'digital'}
        <DigitalSignTab />
      {:else if activeTab === 'forms'}
        <FormFieldsPanel />
      {:else if activeTab === 'draw'}
        <div class="ink-row">
          <button
            type="button"
            class="chip-btn"
            class:selected={inkColor === '#111827'}
            aria-pressed={inkColor === '#111827'}
            onclick={() => (inkColor = '#111827')}
          >
            {i18n.msg.signInkBlack}
          </button>
          <button
            type="button"
            class="chip-btn"
            class:selected={inkColor === '#1d4ed8'}
            aria-pressed={inkColor === '#1d4ed8'}
            onclick={() => (inkColor = '#1d4ed8')}
          >
            {i18n.msg.signInkBlue}
          </button>
          <button type="button" class="chip-btn" onclick={() => clearPad()} title={i18n.msg.signClear}>
            <Eraser size={13} />
            <span>{i18n.msg.signClear}</span>
          </button>
        </div>

        <canvas
          bind:this={padCanvas}
          width={256}
          height={116}
          class="ink-pad"
          aria-label={i18n.msg.signTabDraw}
          onpointerdown={startDraw}
          onpointermove={moveDraw}
          onpointerup={stopDraw}
          onpointercancel={stopDraw}
        ></canvas>

        <button
          type="button"
          class="btn-primary"
          disabled={!hasStrokes}
          onclick={() => saveDrawnSignature()}
        >
          {i18n.msg.signSaveVault}
        </button>
      {:else}
        <label class="upload-box">
          <Upload size={15} />
          <span>{i18n.msg.sealUploadBtn}</span>
          <input type="file" accept="image/png,image/jpeg,image/webp" onchange={handleSealUpload} />
        </label>

        <label class="check-row">
          <input
            type="checkbox"
            bind:checked={removeWhiteBg}
            onchange={() => void refreshSealPreview()}
          />
          <span>{i18n.msg.sealRemoveWhite}</span>
        </label>

        {#if sealPreviewUrl}
          <div class="seal-checker">
            <img src={sealPreviewUrl} alt={i18n.msg.signTabSeal} />
          </div>
        <button type="button" class="btn-primary" onclick={() => saveSealToVault()}>
            <Stamp size={14} />
            <span>{i18n.msg.signSaveVault}</span>
          </button>
        {/if}
      {/if}

      {#if activeTab !== 'digital' && activeTab !== 'forms'}
        <div class="vault-section">
          <span class="vault-heading">{i18n.msg.signVaultTitle}</span>
          {#each studio.savedStamps as item (item.id)}
            <div
              class="vault-card"
              class:armed={studio.activeStampToPlace?.id === item.id}
            >
              <button
                type="button"
                class="vault-pick"
                aria-pressed={studio.activeStampToPlace?.id === item.id}
                onclick={() => {
                  studio.activeStampToPlace =
                    studio.activeStampToPlace?.id === item.id ? null : item;
                }}
              >
                <img src={item.dataUrl} alt={item.label} />
                <span>{item.label}</span>
              </button>
              <button
                type="button"
                class="del-btn"
                onclick={() => studio.removeSavedStamp(item.id)}
                aria-label={i18n.msg.signRemoveStamp}
              >
                <Trash2 size={13} />
              </button>
            </div>
          {/each}
        </div>
      {/if}

      {#if studio.activeStampToPlace}
        <div class="place-banner">
          <p>{i18n.msg.signPlaceHint}</p>
          <label class="size-row">
            <span>{i18n.msg.signSizeWidth}: {studio.stampWidthPt}</span>
            <input type="range" min="60" max="240" step="10" bind:value={studio.stampWidthPt} />
          </label>
          <button
            type="button"
            class="btn-primary"
            disabled={placingStamp}
            onclick={() => void placeStampAtCenter()}
          >
            {i18n.msg.signStampCenterBtn}
          </button>
          <button
            type="button"
            class="chip-btn"
            onclick={() => (studio.activeStampToPlace = null)}
          >
            {i18n.msg.signCancelPlace}
          </button>
        </div>
      {/if}
    </div>
  </aside>
{/if}

<style>
  .sign-drawer { width: 324px; min-width: 296px; align-self: flex-start; max-height: 100%; border-left: 1px solid var(--border); border-bottom: 1px solid var(--border); border-bottom-left-radius: 12px; background-color: var(--bg-chrome); display: flex; flex-direction: column; overflow: hidden; }
  .drawer-head { padding: 12px 14px; border-bottom: 1px solid var(--border); display: flex; flex-direction: column; gap: 10px; }
  .head-row { display: flex; align-items: center; gap: 8px; color: var(--accent); font-size: 13.5px; }
  .mode-tabs { display: grid; grid-template-columns: repeat(2, 1fr); gap: 8px; }
  .mode-btn { min-height: 28px; padding: 0 6px; white-space: nowrap; border: 1px solid var(--border); border-radius: 7px; background: var(--bg-desk); color: var(--ink-muted); font-size: 12px; font-weight: 600; cursor: pointer; }
  .mode-btn.selected { background: var(--accent-soft); border-color: var(--accent); color: var(--accent); }
  .drawer-body { flex: 0 1 auto; overflow-y: auto; padding: 12px 14px; display: flex; flex-direction: column; gap: 10px; }
  .ink-row { display: flex; flex-wrap: wrap; gap: 8px; }
  .chip-btn { height: 28px; padding: 0 10px; border: 1px solid var(--border-control); border-radius: 6px; background: var(--bg-desk); color: var(--ink); font-size: 12px; display: inline-flex; align-items: center; gap: 6px; cursor: pointer; }
  .chip-btn.selected { border-color: var(--accent); background: var(--accent-soft); color: var(--accent); font-weight: 600; }
  .ink-pad { width: 100%; height: 116px; border: 1.5px dashed var(--border-strong); border-radius: 8px; background-color: #ffffff; cursor: crosshair; touch-action: none; }
  .upload-box { display: flex; align-items: center; justify-content: center; gap: 8px; padding: 12px; border: 1.5px dashed var(--border-strong); border-radius: 8px; background: var(--bg-desk); color: var(--ink); font-size: 12px; font-weight: 600; cursor: pointer; }
  .upload-box input { display: none; }
  .check-row { display: flex; align-items: flex-start; gap: 8px; font-size: 12px; color: var(--ink-muted); cursor: pointer; }
  .seal-checker {
    height: 110px; border-radius: 8px; border: 1px solid var(--border); display: flex; align-items: center; justify-content: center; padding: 8px;
    background-image: linear-gradient(45deg, #e5e7eb 25%, transparent 25%), linear-gradient(-45deg, #e5e7eb 25%, transparent 25%), linear-gradient(45deg, transparent 75%, #e5e7eb 75%), linear-gradient(-45deg, transparent 75%, #e5e7eb 75%);
    background-size: 14px 14px; background-position: 0 0, 0 7px, 7px -7px, -7px 0;
  }
  .seal-checker img { max-width: 100%; max-height: 100%; object-fit: contain; }
  .btn-primary { height: 32px; border: none; border-radius: 8px; background: var(--accent); color: var(--accent-ink); font-size: 12.5px; font-weight: 600; display: inline-flex; align-items: center; justify-content: center; gap: 8px; cursor: pointer; }
  .btn-primary:disabled { background: var(--bg-desk); color: var(--ink-muted); border: 1px solid var(--border-strong); cursor: not-allowed; }
  .vault-section { display: flex; flex-direction: column; gap: 8px; margin-top: 4px; }
  .vault-heading { font-size: 12px; font-weight: 600; color: var(--ink-muted); }
  .vault-card { display: flex; align-items: center; gap: 8px; padding: 6px 8px; border: 1px solid var(--border); border-radius: 8px; background: var(--bg-desk); }
  .vault-card.armed { border-color: var(--accent); background: var(--accent-soft); }
  .vault-pick { flex: 1; display: flex; align-items: center; gap: 8px; border: none; background: transparent; color: var(--ink); font-size: 12px; cursor: pointer; text-align: left; }
  .vault-pick img { width: 42px; height: 28px; object-fit: contain; background: #fff; border-radius: 4px; }
  .del-btn { width: 28px; height: 28px; border: none; border-radius: 6px; background: transparent; color: var(--ink-muted); cursor: pointer; }
  .place-banner { padding: 10px; border-radius: 8px; border: 1px solid var(--accent); background: var(--accent-soft); display: flex; flex-direction: column; gap: 8px; font-size: 12px; }
  .place-banner p { margin: 0; font-weight: 500; }
  .size-row { display: flex; flex-direction: column; gap: 4px; font-size: 12px; }

  @media (max-width: 720px) {
    .sign-drawer {
      width: 100%;
      min-width: 0;
      max-height: 45vh;
      border-left: none;
      border-top: 1px solid var(--border);
    }
  }
</style>
