<script lang="ts">
  import {
    FileText,
    Files,
    FolderOpen,
    GitCompare,
    Layers,
    LayoutGrid,
    Minimize2,
    PenTool,
    Scissors,
  } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import logoImg from '../assets/zunpdf-logo.png';
  import {
    mergeDocumentsInteractive,
    openDefaultAppsSettings,
    pickPdfFilesDialog,
    splitFirstPageInteractive,
  } from '../lib/ipc';
  import { studio } from '../lib/store.svelte';

  const quickActions = [
    { id: 'merge', icon: Files, titleKey: 'qaMerge' as const, descKey: 'qaMergeDesc' as const },
    { id: 'split', icon: Scissors, titleKey: 'qaSplit' as const, descKey: 'qaSplitDesc' as const },
    { id: 'compress', icon: Minimize2, titleKey: 'qaCompress' as const, descKey: 'qaCompressDesc' as const },
    { id: 'sign', icon: PenTool, titleKey: 'qaSign' as const, descKey: 'qaSignDesc' as const },
    { id: 'organize', icon: LayoutGrid, titleKey: 'qaOrganize' as const, descKey: 'qaOrganizeDesc' as const },
    { id: 'compare', icon: GitCompare, titleKey: 'qaCompare' as const, descKey: 'qaCompareDesc' as const },
  ];

  async function handleQuickAction(id: string): Promise<void> {
    try {
      if (id === 'merge') {
        const out = await mergeDocumentsInteractive();
        if (out) {
          await studio.openPath(out);
        } else if (typeof window !== 'undefined' && !('__TAURI_INTERNALS__' in window)) {
          await studio.openPath('preview://contract-2026.pdf');
          studio.activeLens = 'organize';
        }
        return;
      }
      if (id === 'split') {
        const chosen = await pickPdfFilesDialog();
        const first = chosen[0];
        if (first && !first.startsWith('preview://')) {
          const out = await splitFirstPageInteractive(first);
          if (out) await studio.openPath(out);
          return;
        }
        await studio.openPath('preview://contract-2026.pdf');
        studio.activeLens = 'organize';
        return;
      }
      if (id === 'compress') {
        const chosen = await pickPdfFilesDialog();
        const target = chosen[0] ?? 'preview://pharmedic-cad-a3.pdf';
        await studio.openPath(target);
        studio.compressModalOpen = true;
        return;
      }
      if (id === 'sign' || id === 'organize') {
        const chosen = await pickPdfFilesDialog();
        const target = chosen[0] ?? 'preview://contract-2026.pdf';
        await studio.openPath(target);
        studio.activeLens = id;
        return;
      }
      if (id === 'compare') {
        const chosen = await pickPdfFilesDialog();
        const target = chosen[0] ?? 'preview://contract-2026.pdf';
        await studio.openPath(target);
        studio.openCompareWorkspace(target);
      }
    } catch (err) {
      studio.showToast(String(err));
    }
  }
</script>

<section class="home-hub">
  <div class="hub-container">
    {#if !studio.defaultBannerDismissed}
      <div class="default-banner">
        <div class="default-copy">
          <strong>{i18n.msg.defaultAppTitle}</strong>
          <span>{i18n.msg.defaultAppDesc}</span>
        </div>
        <div class="default-actions">
          <button type="button" class="btn-outline" onclick={() => studio.dismissDefaultBanner()}>
            {i18n.msg.dismiss}
          </button>
          <button type="button" class="btn-soft" onclick={() => openDefaultAppsSettings()}>
            {i18n.msg.defaultAppBtn}
          </button>
        </div>
      </div>
    {/if}

    <div class="hub-grid">
      <div class="recent-column">
        <div class="drop-zone">
          <div class="drop-brand">
            <img src={logoImg} alt={i18n.msg.appName} class="hub-logo" width="44" height="44" />
            <div class="drop-copy">
              <h1>{i18n.msg.appName}</h1>
              <p>{i18n.msg.dropHint}</p>
            </div>
          </div>
          <button type="button" class="btn-accent" onclick={() => studio.openDialogAndFiles()}>
            <FolderOpen size={15} />
            <span>{i18n.msg.openFile}</span>
          </button>
        </div>

        <h2 class="section-heading">{i18n.msg.recentFiles}</h2>
        {#if studio.recentFiles.length > 0}
          <div class="recent-list">
            {#each studio.recentFiles as item (item.path)}
              <button
                type="button"
                class="recent-row"
                onclick={() => studio.openPath(item.path)}
              >
                <FileText size={16} />
                <span class="recent-name">{item.title}</span>
                <span class="recent-size tabular-nums">{item.file_size_mb.toFixed(2)} MB</span>
              </button>
            {/each}
          </div>
        {:else}
          <p class="empty-note">{i18n.msg.emptyRecent}</p>
        {/if}

        <h2 class="section-heading">{i18n.msg.sampleTry}</h2>
        <div class="sample-pair">
          <button
            type="button"
            class="sample-card"
            onclick={() => studio.openPath('preview://contract-2026.pdf')}
          >
            <div class="sample-icon"><FileText size={17} /></div>
            <div class="sample-text">
              <strong>{i18n.msg.sampleContractTitle}</strong>
              <span>{i18n.msg.sampleContractDesc}</span>
            </div>
          </button>
          <button
            type="button"
            class="sample-card"
            onclick={() => studio.openPath('preview://pharmedic-cad-a3.pdf')}
          >
            <div class="sample-icon"><Layers size={17} /></div>
            <div class="sample-text">
              <strong>{i18n.msg.sampleCadTitle}</strong>
              <span>{i18n.msg.sampleCadDesc}</span>
            </div>
          </button>
        </div>
      </div>

      <div class="actions-column">
        <h2 class="section-heading">{i18n.msg.quickActionsTitle}</h2>
        <div class="quick-grid">
          {#each quickActions as qa (qa.id)}
            {@const Icon = qa.icon}
            <button
              type="button"
              class="quick-card"
              onclick={() => handleQuickAction(qa.id)}
            >
              <div class="quick-icon">
                <Icon size={18} strokeWidth={1.9} />
              </div>
              <div class="quick-meta">
                <strong>{i18n.msg[qa.titleKey]}</strong>
                <span>{i18n.msg[qa.descKey]}</span>
              </div>
            </button>
          {/each}
        </div>
      </div>
    </div>
  </div>
</section>

<style>
  .home-hub { flex: 1; overflow-y: auto; padding: 24px 28px; background-color: var(--bg-desk); }
  .hub-container { max-width: 1120px; margin: 0 auto; display: flex; flex-direction: column; gap: 20px; }
  .default-banner {
    display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between;
    gap: 16px; padding: 12px 16px; border-radius: 10px;
    border: 1px solid var(--border); background-color: var(--bg-chrome);
  }
  .default-copy { display: flex; flex-direction: column; gap: 2px; }
  .default-copy strong { font-size: 13px; font-weight: 600; }
  .default-copy span { font-size: 12px; color: var(--ink-muted); }
  .default-actions { display: flex; align-items: center; gap: 8px; flex-shrink: 0; }
  .hub-grid { display: grid; grid-template-columns: 1.15fr 0.95fr; gap: 24px; align-items: start; }
  @media (max-width: 960px) { .hub-grid { grid-template-columns: 1fr; } }
  .recent-column, .actions-column { display: flex; flex-direction: column; gap: 12px; }
  .drop-zone {
    padding: 20px; border-radius: 12px; border: 1.5px dashed var(--border-strong);
    background-color: var(--bg-chrome); display: flex; flex-wrap: wrap;
    align-items: center; justify-content: space-between; gap: 16px;
  }
  .drop-brand { display: flex; align-items: center; gap: 14px; min-width: 0; }
  .hub-logo { width: 44px; height: 44px; border-radius: 10px; flex-shrink: 0; object-fit: contain; }
  .drop-copy h1 { margin: 0 0 4px 0; font-size: 18px; font-weight: 700; letter-spacing: -0.01em; }
  .drop-copy p { margin: 0; font-size: 12.5px; color: var(--ink-muted); }
  .section-heading { margin: 6px 0 0 0; font-size: 12px; font-weight: 600; color: var(--ink-muted); letter-spacing: 0.01em; }
  .recent-list { display: flex; flex-direction: column; border: 1px solid var(--border); border-radius: 10px; background-color: var(--bg-chrome); overflow: hidden; }
  .recent-row {
    display: flex; align-items: center; gap: 10px; padding: 10px 14px; border: none;
    border-bottom: 1px solid var(--border); background: transparent; color: var(--ink);
    cursor: pointer; text-align: left;
  }
  .recent-row:last-child { border-bottom: none; }
  .recent-row:hover { background-color: var(--bg-desk); }
  .recent-name { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 13px; font-weight: 500; }
  .recent-size { font-size: 12px; color: var(--ink-muted); }
  .empty-note { margin: 0; padding: 14px 16px; border-radius: 10px; border: 1px solid var(--border); background-color: var(--bg-chrome); color: var(--ink-muted); font-size: 12.5px; }
  .sample-pair { display: grid; grid-template-columns: 1fr; gap: 8px; }
  .sample-card {
    display: flex; align-items: center; gap: 12px; padding: 12px 14px; border-radius: 10px;
    border: 1px solid var(--border); background-color: var(--bg-chrome); color: var(--ink);
    cursor: pointer; text-align: left; transition: border-color 140ms ease, transform 140ms ease;
  }
  .sample-card:hover { border-color: var(--accent); transform: translateY(-1px); }
  .sample-icon, .quick-icon {
    width: 36px; height: 36px; border-radius: 8px; background-color: var(--accent-soft);
    color: var(--accent); display: inline-flex; align-items: center; justify-content: center; flex-shrink: 0;
  }
  .sample-text, .quick-meta { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .sample-text strong, .quick-meta strong { font-size: 13px; font-weight: 600; }
  .sample-text span, .quick-meta span { font-size: 12px; color: var(--ink-muted); line-height: 1.35; }
  .quick-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: 12px; }
  .quick-card {
    display: flex; flex-direction: column; align-items: flex-start; gap: 8px; padding: 12px;
    border-radius: 10px; border: 1px solid var(--border); background-color: var(--bg-chrome);
    color: var(--ink); text-align: left; cursor: pointer; transition: border-color 140ms ease, transform 140ms ease;
  }
  .quick-card:hover { border-color: var(--accent); transform: translateY(-1px); }
  .btn-accent, .btn-outline, .btn-soft {
    height: 32px; padding: 0 12px; border-radius: 8px; font-size: 12.5px; font-weight: 600;
    display: inline-flex; align-items: center; gap: 8px; cursor: pointer; white-space: nowrap;
  }
  .btn-soft { border: 1px solid var(--accent); background-color: var(--accent-soft); color: var(--accent); }
  .btn-soft:hover { background-color: var(--bg-desk); }
  .btn-accent { border: none; background-color: var(--accent); color: var(--accent-ink); }
  .btn-accent:hover { background-color: var(--accent-hover); }
  .btn-outline { border: 1px solid var(--border-strong); background: transparent; color: var(--ink-muted); }
  .btn-outline:hover { background-color: var(--bg-desk); color: var(--ink); }
</style>
