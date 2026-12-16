<script lang="ts">
  import { Eraser, PenTool, Stamp, Trash2, Undo2, Upload } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { rovingTabs } from '../lib/a11y';
  import { cleanImageWhiteBackgroundDataUrl } from '../lib/ipc_office';
  import { studio } from '../lib/store.svelte';
  import DigitalSignTab from './DigitalSignTab.svelte';
  import FormFieldsPanel from './FormFieldsPanel.svelte';

  type InkStroke = { color: string; points: Array<{ x: number; y: number }> };
  let activeTab = $state<'draw' | 'seal' | 'digital' | 'forms'>('draw');
  let inkColor = $state<'#111827' | '#1d4ed8'>('#1d4ed8');
  let padCanvas = $state<HTMLCanvasElement | null>(null);
  let drawing = false;
  let strokes = $state<InkStroke[]>([]);
  let activeStroke: InkStroke | null = null;
  const hasStrokes = $derived(strokes.length > 0);

  let sealFile = $state<File | null>(null);
  let removeWhiteBg = $state(true);
  let sealPreviewUrl = $state<string | null>(null);
  let sealDims = $state({ width: 200, height: 200 });

  const doc = $derived(studio.activeDoc);

  function redrawPad(): void {
    if (!padCanvas) return;
    const ctx = padCanvas.getContext('2d');
    if (!ctx) return;
    ctx.clearRect(0, 0, padCanvas.width, padCanvas.height);
    ctx.lineWidth = 3.0;
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';
    for (const stroke of strokes) {
      const pts = stroke.points;
      if (pts.length === 0) continue;
      ctx.strokeStyle = stroke.color;
      ctx.beginPath();
      ctx.moveTo(pts[0].x, pts[0].y);
      if (pts.length === 1) {
        ctx.lineTo(pts[0].x + 0.1, pts[0].y + 0.1);
      } else {
        for (let i = 1; i < pts.length - 1; i += 1) {
          const mx = (pts[i].x + pts[i + 1].x) * 0.5;
          const my = (pts[i].y + pts[i + 1].y) * 0.5;
          ctx.quadraticCurveTo(pts[i].x, pts[i].y, mx, my);
        }
        const last = pts[pts.length - 1];
        ctx.lineTo(last.x, last.y);
      }
      ctx.stroke();
    }
  }

  function canvasPoint(e: PointerEvent): { x: number; y: number } {
    if (!padCanvas) return { x: 0, y: 0 };
    const rect = padCanvas.getBoundingClientRect();
    return {
      x: ((e.clientX - rect.left) / Math.max(1, rect.width)) * padCanvas.width,
      y: ((e.clientY - rect.top) / Math.max(1, rect.height)) * padCanvas.height,
    };
  }

  function startDraw(e: PointerEvent): void {
    if (!padCanvas) return;
    padCanvas.setPointerCapture(e.pointerId);
    drawing = true;
    activeStroke = { color: inkColor, points: [canvasPoint(e)] };
    strokes = [...strokes, activeStroke];
    redrawPad();
  }

  function moveDraw(e: PointerEvent): void {
    if (!drawing || !activeStroke) return;
    const pt = canvasPoint(e);
    const prev = activeStroke.points[activeStroke.points.length - 1];
    if (prev && Math.hypot(pt.x - prev.x, pt.y - prev.y) < 1.5) return;
    activeStroke.points.push(pt);
    redrawPad();
  }

  function stopDraw(): void {
    drawing = false;
    activeStroke = null;
  }

  function undoLastStroke(): void {
    if (strokes.length === 0) return;
    strokes = strokes.slice(0, -1);
    redrawPad();
  }

  function clearPad(): void {
    strokes = [];
    activeStroke = null;
    redrawPad();
  }

  function saveDrawnSignature(): void {
    if (!padCanvas || !hasStrokes) return;
    redrawPad();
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
    studio.showToast(i18n.msg.signSaveSuccess);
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
    removeWhiteBg = true;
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
    studio.showToast(i18n.msg.sealSavedToast);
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
          <button type="button" class="chip-btn" disabled={!hasStrokes} onclick={() => undoLastStroke()} aria-label={i18n.msg.signUndoStroke} title={i18n.msg.signUndoStroke}>
            <Undo2 size={13} />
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
  .chip-btn:disabled, .del-btn:disabled { opacity: 0.45; cursor: not-allowed; }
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
