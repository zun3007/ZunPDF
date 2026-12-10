import { i18n } from '../i18n/index.svelte';
import {
  closeDocument,
  loadRecoveryDraft,
  openDocument,
  pickPdfFilesDialog,
  saveRecoveryDraft,
  searchDocument,
  setTrayWarmPreference,
  toggleOcgLayer,
} from './ipc';
import type {
  AnnotationKind,
  AnnotationSpec,
  DocumentTabState,
  DocumentToolTab,
  OfficeLens,
  PageOpSpec,
  PdfRect,
  QueuedRedaction,
  RecentFileEntry,
  RecoveryDraft,
  RedactionRegion,
  SavedStamp,
  SideRailTab,
  ThemeMode,
  ViewMode,
} from './types';

export type AnnotateMode = 'redact' | AnnotationKind;
export interface QueuedAnnotation extends AnnotationSpec {
  uid: string;
}

function readStored<T extends string>(key: string, fallback: T): T {
  if (typeof window === 'undefined') return fallback;
  try {
    return (localStorage.getItem(key) as T) || fallback;
  } catch {
    return fallback;
  }
}

function writeStored(key: string, value: string): void {
  if (typeof window === 'undefined') return;
  try {
    localStorage.setItem(key, value);
  } catch {
    // Ignore browser storage quota restrictions cleanly.
  }
}

class StudioStore {
  tabs = $state<DocumentTabState[]>([]);
  activeTabId = $state<string>('home');
  activeLens = $state<OfficeLens>('read');
  theme = $state<ThemeMode>(readStored<ThemeMode>('zunpdf-theme', 'light'));
  nightPaperTint = $state<boolean>(readStored<string>('zunpdf-night-paper', 'false') === 'true');
  sideRailOpen = $state<boolean>(
    typeof window !== 'undefined' ? window.innerWidth >= 1440 : false,
  );
  sideRailTab = $state<SideRailTab>('thumbs');
  splitViewEnabled = $state<boolean>(false);
  commandPaletteOpen = $state<boolean>(false);
  printDialogOpen = $state<boolean>(false);
  compressModalOpen = $state<boolean>(false);
  toolsModalOpen = $state<boolean>(false);
  toolsModalTab = $state<DocumentToolTab>('watermark');
  ocrModalOpen = $state<boolean>(false);
  settingsModalOpen = $state<boolean>(false);
  aiEnabled = $state<boolean>(readStored<string>('zunpdf-ai-enabled', 'false') === 'true');
  aiDrawerOpen = $state<boolean>(false);
  autoUpdateEnabled = $state<boolean>(
    readStored<string>('zunpdf-autoupdate', 'true') === 'true',
  );
  availableUpdateVersion = $state<string | null>(null);
  compareModeOpen = $state<boolean>(false);
  compareLeftPath = $state<string>('preview://contract-2026.pdf');
  compareRightPath = $state<string>('');
  activeStampToPlace = $state<SavedStamp | null>(null);
  stampWidthPt = $state<number>(130);
  savedStamps = $state<SavedStamp[]>(this.loadSavedStamps());
  defaultBannerDismissed = $state<boolean>(
    readStored<string>('zunpdf-default-dismissed', 'false') === 'true',
  );
  trayWarmMode = $state<boolean>(true);
  toastText = $state<string | null>(null);
  passwordPrompt = $state<{ path: string; error: string | null } | null>(null);
  recentFiles = $state<RecentFileEntry[]>(this.loadRecentFiles());
  annotateMode = $state<AnnotateMode>('Highlight');
  annotateColorRgb = $state<[number, number, number]>([250, 204, 21]);
  pendingAnnotationsByTab = $state<Record<string, QueuedAnnotation[]>>({});
  organizeDraftsByTab = $state<Record<string, PageOpSpec[]>>({});
  pickSignatureSpotActive = $state<boolean>(false);
  pickedSignatureSpot = $state<{ pageIndex: number; rect: [number, number, number, number] } | null>(
    null,
  );
  focusSearchSeq = $state<number>(0);
  private scrollSeq = 0;
  private toastTimer: number | null = null;

  get activeDoc(): DocumentTabState | null {
    if (this.activeTabId === 'home') return null;
    return this.tabs.find((t) => t.tabId === this.activeTabId) ?? null;
  }

  get annotAuthor(): string {
    if (typeof window === 'undefined') return 'ZunPDF';
    try {
      return localStorage.getItem('zunpdf-annot-author')?.trim() || 'ZunPDF';
    } catch {
      return 'ZunPDF';
    }
  }

  private loadRecentFiles(): RecentFileEntry[] {
    if (typeof window === 'undefined') return [];
    try {
      const raw = localStorage.getItem('zunpdf-recent');
      if (!raw) return [];
      const parsed = JSON.parse(raw) as RecentFileEntry[];
      return Array.isArray(parsed) ? parsed.slice(0, 8) : [];
    } catch {
      return [];
    }
  }

  private loadSavedStamps(): SavedStamp[] {
    if (typeof window === 'undefined') return [];
    try {
      const raw = localStorage.getItem('zunpdf-stamps');
      if (!raw) return [];
      const parsed = JSON.parse(raw) as SavedStamp[];
      return Array.isArray(parsed) ? parsed.slice(0, 12) : [];
    } catch {
      return [];
    }
  }

  addSavedStamp(stamp: SavedStamp): void {
    this.savedStamps = [stamp, ...this.savedStamps.filter((s) => s.id !== stamp.id)].slice(0, 12);
    this.activeStampToPlace = stamp;
    if (typeof window !== 'undefined') {
      try {
        localStorage.setItem('zunpdf-stamps', JSON.stringify(this.savedStamps));
      } catch {
        // Ignore storage limits.
      }
    }
  }

  removeSavedStamp(id: string): void {
    this.savedStamps = this.savedStamps.filter((s) => s.id !== id);
    if (this.activeStampToPlace?.id === id) {
      this.activeStampToPlace = null;
    }
    if (typeof window !== 'undefined') {
      try {
        localStorage.setItem('zunpdf-stamps', JSON.stringify(this.savedStamps));
      } catch {
        // Ignore storage limits.
      }
    }
  }

  get pendingRedactions(): QueuedRedaction[] {
    return this.activeDoc?.pendingRedactions ?? [];
  }

  queueRedactionRegion(region: RedactionRegion): void {
    const doc = this.activeDoc;
    if (!doc) return;
    const uid = `red-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    doc.pendingRedactions = [...doc.pendingRedactions, { ...region, uid }];
  }

  removePendingRedaction(uid: string): void {
    const doc = this.activeDoc;
    if (!doc) return;
    doc.pendingRedactions = doc.pendingRedactions.filter((r) => r.uid !== uid);
  }

  clearPendingRedactions(): void {
    const doc = this.activeDoc;
    if (!doc) return;
    doc.pendingRedactions = [];
  }

  openCompareWorkspace(leftPath?: string): void {
    if (leftPath) {
      this.compareLeftPath = leftPath;
    } else if (this.activeDoc) {
      this.compareLeftPath = this.activeDoc.path;
    }
    this.compareRightPath = '';
    this.compareModeOpen = true;
  }

  private saveRecentFiles(): void {
    if (typeof window === 'undefined') return;
    try {
      localStorage.setItem('zunpdf-recent', JSON.stringify(this.recentFiles));
    } catch {
      // Ignore storage limits.
    }
  }

  showToast(message: string): void {
    this.toastText = message;
    if (this.toastTimer !== null && typeof window !== 'undefined') {
      window.clearTimeout(this.toastTimer);
    }
    if (typeof window !== 'undefined') {
      this.toastTimer = window.setTimeout(() => {
        this.toastText = null;
      }, 2600);
    }
  }

  setTheme(next: ThemeMode): void {
    this.theme = next;
    if (typeof document !== 'undefined') {
      document.documentElement.dataset.theme = next;
      const meta = document.querySelector('meta[name="color-scheme"]');
      if (meta && next !== 'sepia') {
        meta.setAttribute('content', next);
      }
    }
    if (typeof window !== 'undefined') {
      try {
        localStorage.setItem('zunpdf-theme', next);
      } catch {
        // Ignore storage limits.
      }
    }
  }

  toggleNightPaperTint(): void {
    this.nightPaperTint = !this.nightPaperTint;
    if (typeof document !== 'undefined') {
      document.documentElement.dataset.nightPaper = String(this.nightPaperTint);
    }
    if (typeof window !== 'undefined') {
      try {
        localStorage.setItem('zunpdf-night-paper', String(this.nightPaperTint));
      } catch {
        // Ignore storage limits.
      }
    }
  }

  async openPath(path: string, password?: string): Promise<void> {
    const existing = this.tabs.find((t) => t.path === path);
    if (existing) {
      this.activeTabId = existing.tabId;
      return;
    }
    try {
      const payload = await openDocument(path, password);
      const tabId = `doc-${payload.doc_id}`;
      const anyStripSliced = payload.metrics.some((m) => m.is_strip_sliced);
      const tab: DocumentTabState = {
        tabId,
        docId: payload.doc_id,
        path: payload.path,
        title: payload.title,
        pageCount: payload.page_count,
        metrics: payload.metrics,
        toc: payload.toc,
        layers: payload.layers,
        isEncrypted: payload.encryption.is_encrypted,
        anyStripSliced,
        fileSizeMb: payload.file_size_mb,
        currentPage: 0,
        zoom: 1,
        viewMode: 'fit-width',
        viewRotation: 0,
        splitPageIndex: null,
        searchQuery: '',
        searchMatchCase: false,
        searchResults: [],
        activeSearchMatchIndex: 0,
        scrollTarget: null,
        versionBump: 0,
        password: password ?? null,
        pendingRedactions: [],
      };
      this.tabs = [...this.tabs, tab];
      this.activeTabId = tabId;
      void this.persistRecoveryDraft();
      if (tab.layers.length > 0 && this.sideRailTab === 'layers') {
        this.sideRailOpen = true;
      }
      this.recentFiles = [
        { path: payload.path, title: payload.title, file_size_mb: payload.file_size_mb, opened_at: Date.now() },
        ...this.recentFiles.filter((r) => r.path !== payload.path),
      ].slice(0, 8);
      this.saveRecentFiles();
      if (this.passwordPrompt?.path === path) {
        this.passwordPrompt = null;
      }
    } catch (err) {
      const msg = String(err);
      if (msg.toLowerCase().includes('password')) {
        this.passwordPrompt = { path, error: password !== undefined ? i18n.msg.passwordWrong : null };
        return;
      }
      this.showToast(msg);
    }
  }

  dismissPasswordPrompt(): void {
    this.passwordPrompt = null;
  }

  async submitPasswordPrompt(password: string): Promise<void> {
    const prompt = this.passwordPrompt;
    if (!prompt) return;
    await this.openPath(prompt.path, password);
  }

  async reloadTabsForPath(path: string, password?: string | null): Promise<void> {
    const matching = this.tabs.filter((t) => t.path === path);
    for (const tab of matching) {
      const effectivePw = password !== undefined ? password : tab.password;
      try {
        const payload = await openDocument(path, effectivePw ?? undefined);
        const oldDocId = tab.docId;
        tab.docId = payload.doc_id;
        tab.title = payload.title;
        tab.pageCount = payload.page_count;
        tab.metrics = payload.metrics;
        tab.toc = payload.toc;
        tab.layers = payload.layers;
        tab.isEncrypted = payload.encryption.is_encrypted;
        tab.anyStripSliced = payload.metrics.some((m) => m.is_strip_sliced);
        tab.fileSizeMb = payload.file_size_mb;
        tab.password = payload.encryption.is_encrypted ? (effectivePw ?? null) : null;
        tab.currentPage = Math.max(0, Math.min(tab.currentPage, Math.max(0, payload.page_count - 1)));
        tab.splitPageIndex =
          tab.splitPageIndex !== null && tab.splitPageIndex < payload.page_count
            ? tab.splitPageIndex
            : null;
        tab.versionBump += 1;
        await closeDocument(oldDocId).catch(() => undefined);
      } catch (err) {
        this.showToast(String(err));
      }
    }
  }

  async openOrReloadPath(path: string, password?: string | null): Promise<void> {
    const existing = this.tabs.find((t) => t.path === path);
    if (existing) {
      await this.reloadTabsForPath(path, password);
      this.activeTabId = existing.tabId;
      return;
    }
    await this.openPath(path, password ?? undefined);
  }

  async openDialogAndFiles(): Promise<void> {
    try {
      const paths = await pickPdfFilesDialog();
      for (const p of paths) {
        await this.openPath(p);
      }
    } catch (err) {
      this.showToast(String(err));
    }
  }

  async closeTab(tabId: string): Promise<void> {
    const target = this.tabs.find((t) => t.tabId === tabId);
    if (!target) return;
    await closeDocument(target.docId).catch(() => undefined);
    const remaining = this.tabs.filter((t) => t.tabId !== tabId);
    this.tabs = remaining;
    if (tabId in this.pendingAnnotationsByTab) {
      const nextAnn = { ...this.pendingAnnotationsByTab };
      delete nextAnn[tabId];
      this.pendingAnnotationsByTab = nextAnn;
    }
    if (tabId in this.organizeDraftsByTab) {
      const nextOrg = { ...this.organizeDraftsByTab };
      delete nextOrg[tabId];
      this.organizeDraftsByTab = nextOrg;
    }
    if (this.activeTabId === tabId) {
      this.activeTabId = remaining.at(-1)?.tabId ?? 'home';
    }
    void this.persistRecoveryDraft();
  }

  get pendingAnnotations(): QueuedAnnotation[] {
    const doc = this.activeDoc;
    return doc ? (this.pendingAnnotationsByTab[doc.tabId] ?? []) : [];
  }

  queueAnnotation(spec: AnnotationSpec): void {
    const doc = this.activeDoc;
    if (!doc) return;
    const uid = `ann-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    const prev = this.pendingAnnotationsByTab[doc.tabId] ?? [];
    this.pendingAnnotationsByTab = {
      ...this.pendingAnnotationsByTab,
      [doc.tabId]: [...prev, { ...spec, uid }],
    };
  }

  removePendingAnnotation(uid: string): void {
    const doc = this.activeDoc;
    if (!doc) return;
    const prev = this.pendingAnnotationsByTab[doc.tabId] ?? [];
    this.pendingAnnotationsByTab = {
      ...this.pendingAnnotationsByTab,
      [doc.tabId]: prev.filter((a) => a.uid !== uid),
    };
  }

  clearPendingAnnotations(): void {
    const doc = this.activeDoc;
    if (!doc) return;
    this.pendingAnnotationsByTab = {
      ...this.pendingAnnotationsByTab,
      [doc.tabId]: [],
    };
  }

  setCurrentPage(pageIndex: number): void {
    const doc = this.activeDoc;
    if (!doc) return;
    doc.currentPage = Math.max(0, Math.min(pageIndex, doc.pageCount - 1));
  }

  jumpToPage(pageIndex: number, rect?: PdfRect): void {
    const doc = this.activeDoc;
    if (!doc) return;
    const clamped = Math.max(0, Math.min(pageIndex, doc.pageCount - 1));
    doc.currentPage = clamped;
    this.scrollSeq += 1;
    doc.scrollTarget = { pageIndex: clamped, rect, seq: this.scrollSeq };
  }

  triggerSearchFocus(): void {
    this.sideRailOpen = true;
    this.sideRailTab = 'search';
    this.focusSearchSeq += 1;
  }

  setViewMode(mode: ViewMode): void {
    const doc = this.activeDoc;
    if (!doc) return;
    doc.viewMode = mode;
    if (mode !== 'two-page') {
      doc.zoom = 1;
    }
  }

  setZoom(nextZoom: number): void {
    const doc = this.activeDoc;
    if (!doc) return;
    doc.zoom = Math.max(0.25, Math.min(4.0, Number(nextZoom.toFixed(2))));
  }

  rotateView90(): void {
    const doc = this.activeDoc;
    if (!doc) return;
    doc.viewRotation = ((doc.viewRotation + 90) % 360) as 0 | 90 | 180 | 270;
  }

  toggleSplitView(refPage?: number): void {
    const doc = this.activeDoc;
    if (!doc) return;
    if (typeof refPage === 'number') {
      doc.splitPageIndex = Math.max(0, Math.min(refPage, doc.pageCount - 1));
      this.splitViewEnabled = true;
      return;
    }
    this.splitViewEnabled = !this.splitViewEnabled;
    if (this.splitViewEnabled && doc.splitPageIndex === null) {
      doc.splitPageIndex = doc.currentPage;
    }
  }

  async toggleLayer(objNum: number, objGen: number, visible: boolean): Promise<void> {
    const doc = this.activeDoc;
    if (!doc) return;
    try {
      doc.layers = await toggleOcgLayer(doc.docId, objNum, objGen, visible);
      doc.versionBump += 1;
    } catch (err) {
      this.showToast(String(err));
    }
  }

  async resetAllLayers(): Promise<void> {
    const doc = this.activeDoc;
    if (!doc || doc.layers.length === 0) return;
    try {
      for (const layer of doc.layers) {
        if (!layer.visible) {
          doc.layers = await toggleOcgLayer(doc.docId, layer.object_id[0], layer.object_id[1], true);
        }
      }
      doc.versionBump += 1;
    } catch (err) {
      this.showToast(String(err));
    }
  }

  async runSearch(query: string, matchCase?: boolean): Promise<void> {
    const doc = this.activeDoc;
    if (!doc) return;
    const mc = matchCase ?? doc.searchMatchCase;
    doc.searchQuery = query;
    doc.searchMatchCase = mc;
    if (!query.trim()) {
      doc.searchResults = [];
      doc.activeSearchMatchIndex = 0;
      return;
    }
    try {
      doc.searchResults = await searchDocument(doc.docId, query, mc);
      doc.activeSearchMatchIndex = 0;
      if (doc.searchResults.length > 0) {
        const first = doc.searchResults[0];
        this.jumpToPage(first.page_index, first.rects[0]);
      }
    } catch (err) {
      this.showToast(String(err));
    }
  }

  stepSearchMatch(delta: number): void {
    const doc = this.activeDoc;
    if (!doc || doc.searchResults.length === 0) return;
    const total = doc.searchResults.length;
    const nextIdx = ((doc.activeSearchMatchIndex + delta) % total + total) % total;
    doc.activeSearchMatchIndex = nextIdx;
    const hit = doc.searchResults[nextIdx];
    this.jumpToPage(hit.page_index, hit.rects[0]);
  }

  async persistRecoveryDraft(): Promise<void> {
    const draft: RecoveryDraft = {
      tabs: this.tabs
        .filter((t) => !t.path.startsWith('preview://'))
        .map((t) => ({
          path: t.path,
          title: t.title,
          page_index: t.currentPage,
          zoom: t.zoom,
          rotation: t.viewRotation,
        })),
      active_path: this.activeDoc?.path ?? null,
      theme: this.theme,
    };
    await saveRecoveryDraft(draft);
  }

  async restoreRecoveryDraft(): Promise<void> {
    const draft = await loadRecoveryDraft();
    if (!draft || draft.tabs.length === 0) return;
    if (draft.theme === 'light' || draft.theme === 'sepia' || draft.theme === 'dark') {
      this.setTheme(draft.theme);
    }
    for (const entry of draft.tabs) {
      await this.openPath(entry.path);
      const tab = this.tabs.find((t) => t.path === entry.path);
      if (tab) {
        tab.zoom = Math.max(0.25, Math.min(4.0, entry.zoom || 1));
        tab.viewRotation = ([0, 90, 180, 270].includes(entry.rotation) ? entry.rotation : 0) as
          | 0
          | 90
          | 180
          | 270;
        if (entry.page_index > 0) {
          this.jumpToPage(entry.page_index);
        }
      }
    }
    if (draft.active_path) {
      const target = this.tabs.find((t) => t.path === draft.active_path);
      if (target) {
        this.activeTabId = target.tabId;
      }
    }
  }

  dismissDefaultBanner(): void {
    this.defaultBannerDismissed = true;
    if (typeof window !== 'undefined') {
      try {
        localStorage.setItem('zunpdf-default-dismissed', 'true');
      } catch {
        // Ignore storage limits.
      }
    }
  }

  async toggleTrayWarmMode(): Promise<void> {
    const prev = this.trayWarmMode;
    const next = !prev;
    this.trayWarmMode = next;
    try {
      await setTrayWarmPreference(next);
      this.showToast(next ? i18n.msg.trayWarm : i18n.msg.trayToggleLabel);
    } catch (err) {
      this.trayWarmMode = prev;
      this.showToast(String(err));
    }
  }

  setAiEnabled(enabled: boolean): void {
    this.aiEnabled = enabled;
    if (!enabled) this.aiDrawerOpen = false;
    writeStored('zunpdf-ai-enabled', String(enabled));
  }

  setAutoUpdateEnabled(enabled: boolean): void {
    this.autoUpdateEnabled = enabled;
    writeStored('zunpdf-autoupdate', String(enabled));
  }

  setLens(lens: OfficeLens): void {
    this.activeLens = lens;
    if (lens === 'annotate' || lens === 'sign') {
      this.aiDrawerOpen = false;
    }
  }

  toggleAiDrawer(): void {
    const next = !this.aiDrawerOpen;
    this.aiDrawerOpen = next;
    if (next && (this.activeLens === 'annotate' || this.activeLens === 'sign')) {
      this.activeLens = 'read';
    }
  }
}

export const studio = new StudioStore();
