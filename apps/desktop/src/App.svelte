<script lang="ts">
  import { onMount } from 'svelte';
  import AiAssistantDrawer from './components/AiAssistantDrawer.svelte';
  import CommandPalette from './components/CommandPalette.svelte';
  import CompareView from './components/CompareView.svelte';
  import CompressModal from './components/CompressModal.svelte';
  import DocumentToolsModal from './components/DocumentToolsModal.svelte';
  import HomeHub from './components/HomeHub.svelte';
  import OcrModal from './components/OcrModal.svelte';
  import OrganizeGrid from './components/OrganizeGrid.svelte';
  import PasswordPromptModal from './components/PasswordPromptModal.svelte';
  import PdfViewport from './components/PdfViewport.svelte';
  import PrintDialog from './components/PrintDialog.svelte';
  import AnnotatePanel from './components/AnnotatePanel.svelte';
  import SettingsAddonsModal from './components/SettingsAddonsModal.svelte';
  import SideRail from './components/SideRail.svelte';
  import SignSealDrawer from './components/SignSealDrawer.svelte';
  import StatusBar from './components/StatusBar.svelte';
  import TabStrip from './components/TabStrip.svelte';
  import TopToolbar from './components/TopToolbar.svelte';
  import UnsavedChangesModal from './components/UnsavedChangesModal.svelte';
  import { i18n } from './i18n/index.svelte';
  import { getInitialFiles, getTrayWarmPreference, setWindowCloseGuard } from './lib/ipc';
  import { checkForAppUpdate } from './lib/ipc_phase3';
  import { studio } from './lib/store.svelte';

  let isDragOver = $state(false);

  function isEditableTarget(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    const tag = target.tagName.toLowerCase();
    return tag === 'input' || tag === 'textarea' || tag === 'select' || target.isContentEditable;
  }

  function handleGlobalKeydown(event: KeyboardEvent): void {
    if (event.isComposing || event.keyCode === 229) return;
    const ctrl = event.ctrlKey || event.metaKey;
    const noOverlayOpen =
      !studio.commandPaletteOpen &&
      !studio.printDialogOpen &&
      !studio.compressModalOpen &&
      !studio.toolsModalOpen &&
      !studio.ocrModalOpen &&
      !studio.settingsModalOpen &&
      !studio.passwordPrompt &&
      !studio.compareModeOpen &&
      !studio.unsavedPrompt;
    const key = event.key.toLowerCase();
    if (ctrl && key === 'k') {
      if (!noOverlayOpen && !studio.commandPaletteOpen) return;
      event.preventDefault();
      studio.commandPaletteOpen = !studio.commandPaletteOpen;
      return;
    }
    if (ctrl && key === 'o' && noOverlayOpen) {
      event.preventDefault();
      void studio.openDialogAndFiles();
      return;
    }
    if (ctrl && key === 'p' && studio.activeDoc && noOverlayOpen) {
      event.preventDefault();
      studio.printDialogOpen = true;
      return;
    }
    if (ctrl && key === 's' && studio.activeDoc && noOverlayOpen) {
      event.preventDefault();
      if (event.shiftKey) void studio.saveActiveDocAs();
      else void studio.saveActiveDoc();
      return;
    }
    if (ctrl && key === 'z' && studio.activeDoc && noOverlayOpen && !isEditableTarget(event.target)) {
      event.preventDefault();
      if (event.shiftKey) void studio.redoActiveDoc();
      else void studio.undoActiveDoc();
      return;
    }
    if (ctrl && key === 'y' && studio.activeDoc && noOverlayOpen && !isEditableTarget(event.target)) {
      event.preventDefault();
      void studio.redoActiveDoc();
      return;
    }
    if (ctrl && key === 'e' && studio.activeDoc && noOverlayOpen && !isEditableTarget(event.target)) {
      event.preventDefault();
      studio.setLens(studio.activeLens === 'edit' ? 'read' : 'edit');
      return;
    }
    if (ctrl && key === 'f' && studio.activeDoc && noOverlayOpen) {
      event.preventDefault();
      studio.triggerSearchFocus();
      return;
    }
    if ((event.key === 'F3' || (ctrl && key === 'g')) && studio.activeDoc && noOverlayOpen) {
      event.preventDefault();
      studio.stepSearchMatch(event.shiftKey ? -1 : 1);
      return;
    }
    if (ctrl && event.key === '0' && studio.activeDoc && noOverlayOpen) {
      event.preventDefault();
      studio.setViewMode('fit-width');
      return;
    }
    if (ctrl && (event.key === '=' || event.key === '+') && studio.activeDoc && noOverlayOpen) {
      event.preventDefault();
      studio.setZoom(studio.activeDoc.zoom + 0.15);
      return;
    }
    if (ctrl && event.key === '-' && studio.activeDoc && noOverlayOpen) {
      event.preventDefault();
      studio.setZoom(studio.activeDoc.zoom - 0.15);
      return;
    }
    if (ctrl && key === 'w' && studio.activeDoc && noOverlayOpen) {
      event.preventDefault();
      void studio.closeTab(studio.activeDoc.tabId);
      return;
    }
    if (!ctrl && !event.altKey && key === 'r' && !isEditableTarget(event.target)) {
      if (studio.activeDoc && noOverlayOpen) {
        event.preventDefault();
        studio.rotateView90();
      }
    }
  }

  function handleDrop(event: DragEvent): void {
    event.preventDefault();
    isDragOver = false;
    const files = event.dataTransfer?.files;
    if (!files) return;
    for (const file of Array.from(files)) {
      if (file.name.toLowerCase().endsWith('.pdf')) {
        const localPath = (file as File & { path?: string }).path;
        if (localPath) {
          void studio.openPath(localPath);
        }
      }
    }
  }

  onMount(() => {
    studio.setTheme(studio.theme);
    setWindowCloseGuard(() => studio.guardWindowClose());
    void getTrayWarmPreference().then((warm) => {
      studio.trayWarmMode = warm;
    });
    void getInitialFiles().then((paths) => {
      for (const p of paths) {
        void studio.openPath(p);
      }
      if (
        paths.length === 0 &&
        typeof window !== 'undefined' &&
        !('__TAURI_INTERNALS__' in window) &&
        window.location.search.includes('demo=1')
      ) {
        void studio.openPath('preview://contract-2026.pdf');
      } else if (paths.length === 0) {
        void studio.restoreRecoveryDraft();
      }
    });

    let unlistenFns: Array<() => void> = [];
    if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
      if (studio.autoUpdateEnabled) {
        void checkForAppUpdate()
          .then((res) => {
            if (res.available && res.version) {
              studio.availableUpdateVersion = res.version;
              studio.showToast(i18n.msg.updateFound.replace('{version}', res.version));
            }
          })
          .catch(() => undefined);
      }
      void import('@tauri-apps/api/event')
        .then(async ({ listen }) => {
          unlistenFns.push(
            await listen<string>('open-file', (ev) => {
              void studio.openPath(ev.payload);
            }),
            await listen('request-open-dialog', () => {
              void studio.openDialogAndFiles();
            }),
            await listen<boolean>('tray-warm-changed', (ev) => {
              studio.trayWarmMode = Boolean(ev.payload);
            }),
          );
        })
        .catch(() => undefined);
      void import('@tauri-apps/api/window')
        .then(async ({ getCurrentWindow }) => {
          unlistenFns.push(
            await getCurrentWindow().onCloseRequested(async (event) => {
              const allowed = await studio.guardWindowClose();
              if (!allowed || studio.trayWarmMode) event.preventDefault();
            }),
          );
        })
        .catch(() => undefined);
      void import('@tauri-apps/api/webview')
        .then(async ({ getCurrentWebview }) => {
          unlistenFns.push(
            await getCurrentWebview().onDragDropEvent((ev) => {
              if (ev.payload.type === 'enter' || ev.payload.type === 'over') {
                isDragOver = true;
              } else if (ev.payload.type === 'leave') {
                isDragOver = false;
              } else if (ev.payload.type === 'drop') {
                isDragOver = false;
                for (const p of ev.payload.paths) {
                  if (p.toLowerCase().endsWith('.pdf')) {
                    void studio.openPath(p);
                  }
                }
              }
            }),
          );
        })
        .catch(() => undefined);
    }
    return () => {
      setWindowCloseGuard(null);
      for (const unlisten of unlistenFns) {
        unlisten();
      }
    };
  });
</script>

<svelte:window
  onkeydown={handleGlobalKeydown}
  ondragover={(e) => {
    e.preventDefault();
    if (e.dataTransfer?.types?.includes('Files')) isDragOver = true;
  }}
  ondragleave={(e) => {
    if (e.clientX <= 0 || e.clientY <= 0) isDragOver = false;
  }}
  ondrop={handleDrop}
/>

<div class="studio-shell">
  <TabStrip />
  <TopToolbar />

  <main class="studio-workspace">
    {#if studio.activeDoc}
      <div id="lens-panel-organize" class="organize-host" hidden={studio.activeLens !== 'organize'}>
        <OrganizeGrid />
      </div>
      {#if studio.activeLens !== 'organize'}
        <SideRail />
        <PdfViewport />
        <AnnotatePanel />
        <SignSealDrawer />
        <AiAssistantDrawer />
      {/if}
    {:else}
      <HomeHub />
    {/if}
  </main>

  <StatusBar />
  <CommandPalette />
  <PrintDialog />
  <CompressModal />
  <DocumentToolsModal />
  <OcrModal />
  <SettingsAddonsModal />
  <PasswordPromptModal />
  <CompareView />
  <UnsavedChangesModal />

  {#if isDragOver}
    <div class="drop-overlay" aria-live="polite">
      <div class="drop-overlay-card">{i18n.msg.dropPdfOverlay}</div>
    </div>
  {/if}

  {#if studio.toastText}
    <div class="studio-toast" role="status" aria-live="polite">
      {studio.toastText}
    </div>
  {/if}
</div>

<style>
  .studio-shell {
    height: 100dvh;
    width: 100%;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background-color: var(--bg-desk);
    color: var(--ink);
  }

  .studio-workspace {
    flex: 1;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }

  @media (max-width: 720px) {
    .studio-workspace {
      flex-direction: column;
    }
  }

  .organize-host {
    flex: 1;
    min-width: 0;
    display: flex;
    overflow: hidden;
  }

  .organize-host[hidden] {
    display: none;
  }

  .studio-toast {
    position: fixed;
    left: 50%;
    bottom: 40px;
    transform: translate3d(-50%, 0, 0);
    padding: 8px 16px;
    border-radius: 8px;
    background-color: var(--toast-bg, var(--ink));
    color: var(--toast-ink, var(--bg-paper));
    border: 1px solid var(--border-strong);
    font-size: 12.5px;
    font-weight: 500;
    box-shadow: var(--shadow-float);
    z-index: 60;
    pointer-events: none;
  }

  .drop-overlay {
    position: fixed;
    inset: 0;
    z-index: 70;
    background: rgba(15, 23, 42, 0.36);
    display: flex;
    align-items: center;
    justify-content: center;
    pointer-events: none;
  }

  .drop-overlay-card {
    padding: 20px 28px;
    border-radius: 14px;
    border: 2px dashed var(--accent);
    background: var(--bg-chrome);
    color: var(--ink);
    font-size: 15px;
    font-weight: 600;
    box-shadow: var(--shadow-float);
  }
</style>
