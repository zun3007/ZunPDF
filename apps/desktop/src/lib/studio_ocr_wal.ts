import { applyMutationPayloadToTab, applyRecoveryEntryToTab } from './doc_mutations';
import { IS_TAURI_BRIDGE, loadRecoveryDraft } from './ipc';
import { discardDocWal, listWalRecoveries, restoreDocWal, syncDocWal } from './ipc_stage';
import { studioCaches } from './studio_caches.svelte';
import type {
  DocumentTabState,
  EditMutationPayload,
  OcrAddonProgressEvent,
  OcrPageReadyEvent,
  PageOrientationHint,
  ThemeMode,
  WalRecoveryEntry,
} from './types';

const WAL_DEBOUNCE_MS = 1500;
const walSyncTimers = new Map<number, number>();
const autoRotatedPages = new Set<string>();
const restoredWalDocIds = new Set<number>();

export function scheduleWalSyncForDoc(docId: number): void {
  if (typeof window === 'undefined') return;
  cancelWalSyncForDoc(docId);
  const timer = window.setTimeout(() => {
    walSyncTimers.delete(docId);
    void syncDocWal(docId).catch(() => undefined);
  }, WAL_DEBOUNCE_MS);
  walSyncTimers.set(docId, timer);
}

export function cancelWalSyncForDoc(docId: number): void {
  if (typeof window === 'undefined') return;
  const prev = walSyncTimers.get(docId);
  if (prev !== undefined) {
    window.clearTimeout(prev);
    walSyncTimers.delete(docId);
  }
}

export function resolveAutoRotationDeg(
  current: 0 | 90 | 180 | 270,
  hint: PageOrientationHint | null,
): 0 | 90 | 180 | 270 | null {
  if (!hint || hint.confidence < 0.85) return null;
  const deg = Math.round(hint.suggested_rotate_deg);
  if (deg !== 90 && deg !== 180 && deg !== 270) return null;
  if (current !== 0) return null;
  return deg;
}

export function applyOcrAddonProgressEvent(ev: OcrAddonProgressEvent): void {
  studioCaches.ocrAddonProgress = ev;
  const mb = 1024 * 1024;
  const phase = ev.error
    ? 'error'
    : ev.phase === 'ready' || ev.percent >= 100
      ? 'ready'
      : 'downloading';
  studioCaches.ocrProgress = {
    ...studioCaches.ocrProgress,
    phase,
    percent: Math.max(0, Math.min(100, Math.round(ev.percent))),
    downloadedMb: Number((ev.downloadedBytes / mb).toFixed(1)),
    totalMb: Number((ev.totalBytes / mb).toFixed(1)),
    error: ev.error,
  };
}

export function applyOcrPageReadyEvent(
  ev: OcrPageReadyEvent,
  tabs: DocumentTabState[],
  onRerunSearch: (tab: DocumentTabState) => void,
): void {
  const tab = tabs.find((t) => t.docId === ev.docId);
  studioCaches.bumpOcrPage(ev.docId, ev.pageIndex);

  if (tab) {
    const prev = studioCaches.getDocOcrProgress(tab.docId);
    const pagesReady = Math.min(tab.pageCount, prev.pagesReady + 1);
    const totalPages = Math.max(tab.pageCount, prev.totalPages);
    const done = pagesReady >= totalPages && totalPages > 0;
    const nextState = {
      ...prev,
      phase: (done ? 'ready' : 'scanning') as 'ready' | 'scanning',
      pagesReady,
      totalPages,
      percent: totalPages > 0 ? Math.round((pagesReady / totalPages) * 100) : 100,
      error: null,
    };
    studioCaches.setDocOcrProgress(tab.docId, nextState);
    studioCaches.ocrProgress = nextState;

    if (ev.orientationHint) {
      studioCaches.setOrientationHint(tab.tabId, ev.orientationHint);
      if (ev.pageIndex === tab.currentPage) {
        const rotKey = `${tab.tabId}:${ev.pageIndex}`;
        const nextRot = resolveAutoRotationDeg(tab.viewRotation, ev.orientationHint);
        if (nextRot !== null && !autoRotatedPages.has(rotKey)) {
          autoRotatedPages.add(rotKey);
          tab.viewRotation = nextRot;
        }
      }
    }

    if (tab.searchQuery.trim()) {
      onRerunSearch(tab);
    }
  }
}

export async function checkStartupWalRecoveries(
  tabs: DocumentTabState[],
  onRestored: (tab: DocumentTabState, payload: EditMutationPayload) => void,
): Promise<WalRecoveryEntry[]> {
  try {
    const candidatePaths = tabs.map((t) => t.path).filter((p) => !p.startsWith('preview://'));
    const entries = await listWalRecoveries(candidatePaths.length > 0 ? candidatePaths : null);
    const restoredPaths = new Set<string>();
    const remaining = new Map<string, WalRecoveryEntry>(
      studioCaches.walRecoveries.map((w) => [w.walPath, w]),
    );
    for (const entry of entries) {
      const match = tabs.find((t) => t.path.toLowerCase() === entry.originalPath.toLowerCase());
      if (match) {
        if (restoredWalDocIds.has(match.docId)) {
          remaining.delete(entry.walPath);
          continue;
        }
        restoredWalDocIds.add(match.docId);
        const restored = await restoreDocWal(match.docId).catch(() => null);
        if (restored) {
          onRestored(match, restored);
          restoredPaths.add(entry.walPath);
          remaining.delete(entry.walPath);
          continue;
        }
        restoredWalDocIds.delete(match.docId);
      }
      remaining.set(entry.walPath, entry);
    }
    const list = Array.from(remaining.values()).filter((w) => !restoredPaths.has(w.walPath));
    studioCaches.walRecoveries = list;
    return list;
  } catch {
    return [];
  }
}

export async function discardWalEntry(entry: WalRecoveryEntry, docId?: number): Promise<void> {
  await discardDocWal(docId ?? null, entry.originalPath).catch(() => undefined);
  studioCaches.walRecoveries = studioCaches.walRecoveries.filter(
    (w) => w.walPath !== entry.walPath,
  );
}

export async function restoreRecoveryDraftHelper(params: {
  getTabs: () => DocumentTabState[];
  setTheme: (t: ThemeMode) => void;
  openPath: (p: string) => Promise<void>;
  jumpToPage: (p: number) => void;
  setActiveTabId: (id: string) => void;
}): Promise<void> {
  const draft = await loadRecoveryDraft();
  if (!draft || draft.tabs.length === 0) {
    await checkStartupWalRecoveries(params.getTabs(), (t, m) => applyMutationPayloadToTab(t, m));
    return;
  }
  if (draft.theme === 'light' || draft.theme === 'sepia' || draft.theme === 'dark') {
    params.setTheme(draft.theme);
  }
  for (const entry of draft.tabs) {
    await params.openPath(entry.path);
    const tab = params.getTabs().find((t) => t.path === entry.path);
    if (tab) {
      applyRecoveryEntryToTab(tab, entry);
      if (entry.page_index > 0) params.jumpToPage(entry.page_index);
    }
  }
  const target = draft.active_path
    ? params.getTabs().find((t) => t.path === draft.active_path)
    : null;
  if (target) params.setActiveTabId(target.tabId);
  await checkStartupWalRecoveries(params.getTabs(), (t, m) => applyMutationPayloadToTab(t, m));
}

export interface RuntimeListenerCallbacks {
  onOpenFile: (path: string) => void;
  onRequestOpenDialog: () => void;
  onTrayWarmChanged: (warm: boolean) => void;
  onOcrAddonProgress: (ev: OcrAddonProgressEvent) => void;
  onOcrPageReady: (ev: OcrPageReadyEvent) => void;
  onTrayRequestQuit: () => void;
}

export function initStudioRuntimeListeners(callbacks: RuntimeListenerCallbacks): () => void {
  if (!IS_TAURI_BRIDGE) return () => undefined;
  let disposed = false;
  const unlistenFns: Array<() => void> = [];

  void import('@tauri-apps/api/event')
    .then(async ({ listen }) => {
      const fns = await Promise.all([
        listen<string>('open-file', (ev) => callbacks.onOpenFile(ev.payload)),
        listen('request-open-dialog', () => callbacks.onRequestOpenDialog()),
        listen<boolean>('tray-warm-changed', (ev) =>
          callbacks.onTrayWarmChanged(Boolean(ev.payload)),
        ),
        listen<OcrAddonProgressEvent>('ocr-addon-progress', (ev) =>
          callbacks.onOcrAddonProgress(ev.payload),
        ),
        listen<OcrPageReadyEvent>('ocr-page-ready', (ev) =>
          callbacks.onOcrPageReady(ev.payload),
        ),
        listen('tray-request-quit', () => callbacks.onTrayRequestQuit()),
      ]);
      if (disposed) {
        for (const fn of fns) fn();
      } else {
        unlistenFns.push(...fns);
      }
    })
    .catch(() => undefined);

  return () => {
    disposed = true;
    for (const fn of unlistenFns) {
      fn();
    }
  };
}
