import { i18n } from '../i18n/index.svelte';
import {
  applyMutationPayloadToTab, applyReloadedDocumentToTab, applySearchResponseToTab,
  buildFormUpdatesFromDraft, buildRecoveryDraftPayload, createDocumentTabState,
  mergeFormFieldsIntoDraft, omitTabRecord, prependRecentFile, readStored,
  readStoredJsonList, writeStored, writeStoredJson, type FormFieldDraftMap,
} from './doc_mutations';
import {
  IS_TAURI_BRIDGE, closeDocument, openDocument, pickPdfFilesDialog,
  saveRecoveryDraft, setTrayWarmPreference, toggleOcgLayer,
} from './ipc';
import {
  applyInlineTextEdit, redoDocument, searchDocumentV2, stageAnnotations,
  stageFormFields, stageOrganize, stageStampBytes, undoDocument,
} from './ipc_edit';
import { pickSavePdfDialog } from './ipc_office';
import {
  cancelDocOcr, discardDocWal, mutateAnnotation, reprioritizeOcr,
  scheduleLiveAutoOcr, stageDeskewPage,
} from './ipc_stage';
import { pageTotalRotationDeg, rotateDataUrlPngBytes } from './object_canvas_math';
import { clearTabOrganizeCards } from './organize_dnd';
import { studioCaches } from './studio_caches.svelte';
import {
  flushTabDraftsHelper, resetAllTabLayersHelper, saveTabDocumentHelper,
} from './studio_helpers';
import {
  applyOcrAddonProgressEvent, applyOcrPageReadyEvent, cancelWalSyncForDoc,
  checkStartupWalRecoveries, initStudioRuntimeListeners, restoreRecoveryDraftHelper,
  scheduleWalSyncForDoc,
} from './studio_ocr_wal';
import type {
  AnnotationKind, AnnotationMutationRequest, AnnotationSpec, DocumentTabState, DocumentToolTab,
  EditMutationPayload, FormFieldInfo, FormFieldUpdate, OcrAddonProgressEvent, OcrProgressState,
  OfficeLens, PageAnnotationItem, PageOpSpec, PageOrientationHint, PdfRect, PlacedStampObject,
  QueuedRedaction, RecentFileEntry, RedactionRegion, SavedStamp, SideRailTab, TextEditCommit,
  ThemeMode, UnsavedPromptState, ViewMode, WalRecoveryEntry,
} from './types';

export type AnnotateMode = 'redact' | AnnotationKind;
export interface QueuedAnnotation extends AnnotationSpec {
  uid: string;
}

class StudioStore {
  tabs = $state<DocumentTabState[]>([]);
  private _activeTabId = $state<string>('home');
  get activeTabId(): string { return this._activeTabId; }
  set activeTabId(next: string) {
    if (this._activeTabId === next) return;
    void this.flushInlineEdit();
    this._activeTabId = next;
    this.scheduleRecoveryDraftSave();
  }
  activeLens = $state<OfficeLens>('read');
  theme = $state<ThemeMode>(readStored<ThemeMode>('zunpdf-theme', 'light'));
  nightPaperTint = $state<boolean>(readStored<string>('zunpdf-night-paper', 'false') === 'true');
  sideRailOpen = $state<boolean>(typeof window !== 'undefined' ? window.innerWidth >= 1440 : false);
  sideRailTab = $state<SideRailTab>('thumbs');
  splitViewEnabled = $state<boolean>(false);
  commandPaletteOpen = $state<boolean>(false);
  printDialogOpen = $state<boolean>(false);
  compressModalOpen = $state<boolean>(false);
  toolsModalOpen = $state<boolean>(false);
  toolsModalTab = $state<DocumentToolTab>('watermark');
  ocrModalOpen = $state<boolean>(false);
  mergeModalOpen = $state<boolean>(false);
  settingsModalOpen = $state<boolean>(false);
  aiEnabled = $state<boolean>(readStored<string>('zunpdf-ai-enabled', 'false') === 'true');
  aiDrawerOpen = $state<boolean>(false);
  autoUpdateEnabled = $state<boolean>(readStored<string>('zunpdf-autoupdate', 'true') === 'true');
  availableUpdateVersion = $state<string | null>(null);
  updateBannerDismissed = $state<boolean>(false);
  compareModeOpen = $state<boolean>(false);
  compareLeftPath = $state<string>('preview://contract-2026.pdf');
  compareRightPath = $state<string>('');
  activeStampToPlace = $state<SavedStamp | null>(null);
  stampWidthPt = $state<number>(130);
  savedStamps = $state<SavedStamp[]>(readStoredJsonList<SavedStamp>('zunpdf-stamps', 12));
  defaultBannerDismissed = $state<boolean>(readStored<string>('zunpdf-default-dismissed', 'false') === 'true');
  trayWarmMode = $state<boolean>(true);
  toastText = $state<string | null>(null);
  passwordPrompt = $state<{ path: string; error: string | null } | null>(null);
  recentFiles = $state<RecentFileEntry[]>(readStoredJsonList<RecentFileEntry>('zunpdf-recent', 8));
  annotateMode = $state<AnnotateMode>('Highlight');
  annotateColorRgb = $state<[number, number, number]>([250, 204, 21]);
  pendingAnnotationsByTab = $state<Record<string, QueuedAnnotation[]>>({});
  organizeDraftsByTab = $state<Record<string, PageOpSpec[]>>({});
  formDraftsByTab = $state<Record<string, FormFieldDraftMap>>({});
  unsavedPrompt = $state<UnsavedPromptState | null>(null);
  editTargetHint = $state<{ pageIndex: number; rect: PdfRect } | null>(null);
  pickSignatureSpotActive = $state<boolean>(false);
  pickedSignatureSpot = $state<{ pageIndex: number; rect: [number, number, number, number] } | null>(null);
  focusSearchSeq = $state<number>(0);
  private scrollSeq = 0;
  private toastTimer: number | null = null;
  private recoveryTimer: number | null = null;
  private pendingInlineFlush: { owner: string; fn: () => Promise<void> } | null = null;
  private inflightFlush: Promise<void> | null = null;

  initRuntimeListeners(): () => void {
    return initStudioRuntimeListeners({
      onOpenFile: (path) => void this.openPath(path),
      onRequestOpenDialog: () => void this.openDialogAndFiles(),
      onTrayWarmChanged: (warm) => { this.trayWarmMode = warm; },
      onOcrAddonProgress: (ev) => applyOcrAddonProgressEvent(ev),
      onOcrPageReady: (ev) => applyOcrPageReadyEvent(ev, this.tabs, (tab) => void this.rerunSearchForTab(tab)),
      onTrayRequestQuit: () => void this.handleTrayRequestQuit(),
    });
  }

  registerInlineEditFlusher(owner: string, fn: (() => Promise<void>) | null): void {
    if (fn) this.pendingInlineFlush = { owner, fn };
    else if (this.pendingInlineFlush?.owner === owner) this.pendingInlineFlush = null;
  }

  private async flushInlineEdit(): Promise<void> {
    if (this.inflightFlush) { await this.inflightFlush; return; }
    const pending = this.pendingInlineFlush;
    if (!pending) return;
    this.pendingInlineFlush = null;
    const p = pending.fn().finally(() => { if (this.inflightFlush === p) this.inflightFlush = null; });
    this.inflightFlush = p;
    await p;
  }

  async guardWindowClose(): Promise<boolean> {
    await this.flushAllDrafts();
    if (this.trayWarmMode) return true;
    const dirty = this.tabs.find((t) => t.isDirty);
    if (!dirty) return true;
    this.activeTabId = dirty.tabId;
    this.unsavedPrompt = { tabId: dirty.tabId, mode: 'close-tab', closeWindowAfter: true };
    return false;
  }

  async handleTrayRequestQuit(): Promise<void> {
    for (const tab of this.tabs) {
      await this.flushAllDrafts(tab);
    }
    const dirty = this.tabs.find((t) => t.isDirty);
    if (dirty) {
      this.activeTabId = dirty.tabId;
      this.unsavedPrompt = { tabId: dirty.tabId, mode: 'close-tab', closeWindowAfter: true, quitAppAfter: true };
      return;
    }
    await this.quitApplication();
  }

  async quitApplication(): Promise<void> {
    if (IS_TAURI_BRIDGE) {
      const { exit } = await import('@tauri-apps/plugin-process');
      await exit(0);
    }
  }

  get activeDoc(): DocumentTabState | null {
    if (this.activeTabId === 'home') return null;
    return this.tabs.find((t) => t.tabId === this.activeTabId) ?? null;
  }

  get annotAuthor(): string {
    return readStored('zunpdf-annot-author', 'ZunPDF').trim() || 'ZunPDF';
  }

  addSavedStamp(stamp: SavedStamp): void {
    this.savedStamps = [stamp, ...this.savedStamps.filter((s) => s.id !== stamp.id)].slice(0, 12);
    this.activeStampToPlace = stamp;
    writeStoredJson('zunpdf-stamps', this.savedStamps);
  }

  removeSavedStamp(id: string): void {
    this.savedStamps = this.savedStamps.filter((s) => s.id !== id);
    if (this.activeStampToPlace?.id === id) this.activeStampToPlace = null;
    writeStoredJson('zunpdf-stamps', this.savedStamps);
  }

  get pendingRedactions(): QueuedRedaction[] { return this.activeDoc?.pendingRedactions ?? []; }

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
    if (this.activeDoc) this.activeDoc.pendingRedactions = [];
  }

  openCompareWorkspace(leftPath?: string): void {
    if (leftPath) this.compareLeftPath = leftPath;
    else if (this.activeDoc) this.compareLeftPath = this.activeDoc.path;
    this.compareRightPath = '';
    this.compareModeOpen = true;
  }

  async openPrintDialog(): Promise<void> {
    await this.flushAllDrafts(this.activeDoc);
    if (this.activeDoc) this.printDialogOpen = true;
  }

  showToast(message: string): void {
    this.toastText = message;
    if (this.toastTimer !== null && typeof window !== 'undefined') window.clearTimeout(this.toastTimer);
    if (typeof window !== 'undefined') {
      this.toastTimer = window.setTimeout(() => { this.toastText = null; }, 2600);
    }
  }

  setTheme(next: ThemeMode): void {
    this.theme = next;
    if (typeof document !== 'undefined') {
      document.documentElement.dataset.theme = next;
      const meta = document.querySelector('meta[name="color-scheme"]');
      if (meta && next !== 'sepia') meta.setAttribute('content', next);
    }
    writeStored('zunpdf-theme', next);
  }

  toggleNightPaperTint(): void {
    this.nightPaperTint = !this.nightPaperTint;
    if (typeof document !== 'undefined') document.documentElement.dataset.nightPaper = String(this.nightPaperTint);
    writeStored('zunpdf-night-paper', String(this.nightPaperTint));
  }

  async openPath(path: string, password?: string): Promise<void> {
    const existing = this.tabs.find((t) => t.path === path);
    if (existing) { this.activeTabId = existing.tabId; return; }
    try {
      const payload = await openDocument(path, password);
      const tab = createDocumentTabState(payload, password);
      this.tabs = [...this.tabs, tab];
      this.activeTabId = tab.tabId;
      void this.persistRecoveryDraft();
      if (tab.layers.length > 0 && this.sideRailTab === 'layers') this.sideRailOpen = true;
      this.recordRecentFile(payload.path, payload.title, payload.file_size_mb);
      if (this.passwordPrompt?.path === path) this.passwordPrompt = null;
      studioCaches.setDocOcrProgress(tab.docId, {
        phase: 'idle', percent: 0, downloadedMb: 0, totalMb: 0,
        pagesReady: 0, totalPages: tab.pageCount, error: null,
      });
      void scheduleLiveAutoOcr(tab.docId, tab.currentPage).catch(() => undefined);
      void checkStartupWalRecoveries([tab], (t, mut) => { applyMutationPayloadToTab(t, mut); });
    } catch (err) {
      const msg = String(err);
      if (msg.toLowerCase().includes('password')) {
        this.passwordPrompt = { path, error: password !== undefined ? i18n.msg.passwordWrong : null };
        return;
      }
      this.showToast(msg);
    }
  }

  dismissPasswordPrompt(): void { this.passwordPrompt = null; }

  async submitPasswordPrompt(password: string): Promise<void> {
    const prompt = this.passwordPrompt;
    if (prompt) await this.openPath(prompt.path, password);
  }

  async reloadTabsForPath(path: string, password?: string | null): Promise<void> {
    for (const tab of this.tabs.filter((t) => t.path === path)) {
      const effectivePw = password !== undefined ? password : tab.password;
      try {
        const payload = await openDocument(path, effectivePw ?? undefined);
        const oldDocId = tab.docId;
        applyReloadedDocumentToTab(tab, payload, effectivePw);
        void cancelDocOcr(oldDocId).catch(() => undefined);
        await closeDocument(oldDocId).catch(() => undefined);
        void scheduleLiveAutoOcr(tab.docId, tab.currentPage).catch(() => undefined);
      } catch (err) { this.showToast(String(err)); }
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
      for (const p of await pickPdfFilesDialog()) await this.openPath(p);
    } catch (err) { this.showToast(String(err)); }
  }

  async closeTab(tabId: string, forceDiscard = false): Promise<void> {
    const target = this.tabs.find((t) => t.tabId === tabId);
    if (!target) return;
    if (!forceDiscard) await this.flushAllDrafts(target);
    if (target.isDirty && !forceDiscard) {
      this.activeTabId = tabId;
      this.unsavedPrompt = { tabId, mode: 'close-tab' };
      return;
    }
    cancelWalSyncForDoc(target.docId);
    void cancelDocOcr(target.docId).catch(() => undefined);
    studioCaches.clearDocOcrProgress(target.docId);
    if (forceDiscard) void discardDocWal(target.docId, target.path).catch(() => undefined);
    await closeDocument(target.docId).catch(() => undefined);
    const remaining = this.tabs.filter((t) => t.tabId !== tabId);
    this.tabs = remaining;
    this.pendingAnnotationsByTab = omitTabRecord(this.pendingAnnotationsByTab, tabId);
    this.organizeDraftsByTab = omitTabRecord(this.organizeDraftsByTab, tabId);
    this.formDraftsByTab = omitTabRecord(this.formDraftsByTab, tabId);
    clearTabOrganizeCards(tabId);
    studioCaches.clearTab(tabId);
    if (this.unsavedPrompt?.tabId === tabId) this.unsavedPrompt = null;
    if (this.activeTabId === tabId) this.activeTabId = remaining.at(-1)?.tabId ?? 'home';
    void this.persistRecoveryDraft();
  }

  async requestCloseTab(tabId: string, forceDiscard = false): Promise<void> { return this.closeTab(tabId, forceDiscard); }
  dismissUnsavedPrompt(): void { this.unsavedPrompt = null; }

  async setActiveTab(tabId: string): Promise<void> {
    if (this._activeTabId !== tabId) await this.flushInlineEdit();
    this._activeTabId = tabId;
    this.scheduleRecoveryDraftSave();
  }

  get pendingAnnotations(): QueuedAnnotation[] {
    return this.activeDoc ? (this.pendingAnnotationsByTab[this.activeDoc.tabId] ?? []) : [];
  }

  queueAnnotation(spec: AnnotationSpec): void {
    const doc = this.activeDoc;
    if (!doc) return;
    const uid = `ann-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    const prev = this.pendingAnnotationsByTab[doc.tabId] ?? [];
    this.pendingAnnotationsByTab = { ...this.pendingAnnotationsByTab, [doc.tabId]: [...prev, { ...spec, uid }] };
    studioCaches.selectedObjectUid = uid;
    this.markDirtyAndSyncWal(doc.tabId);
  }

  removePendingAnnotation(uid: string): void {
    const doc = this.activeDoc;
    if (!doc) return;
    const prev = this.pendingAnnotationsByTab[doc.tabId] ?? [];
    this.pendingAnnotationsByTab = { ...this.pendingAnnotationsByTab, [doc.tabId]: prev.filter((a) => a.uid !== uid) };
    if (studioCaches.selectedObjectUid === uid) studioCaches.selectedObjectUid = null;
  }

  updatePendingAnnotation(uid: string, patch: Partial<AnnotationSpec>): void {
    const doc = this.activeDoc;
    if (!doc) return;
    const prev = this.pendingAnnotationsByTab[doc.tabId] ?? [];
    this.pendingAnnotationsByTab = { ...this.pendingAnnotationsByTab, [doc.tabId]: prev.map((a) => (a.uid === uid ? { ...a, ...patch } : a)) };
    this.markDirtyAndSyncWal(doc.tabId);
  }

  clearPendingAnnotations(): void {
    if (this.activeDoc) this.pendingAnnotationsByTab = { ...this.pendingAnnotationsByTab, [this.activeDoc.tabId]: [] };
  }

  setCurrentPage(pageIndex: number): void {
    const doc = this.activeDoc;
    if (!doc) return;
    doc.currentPage = Math.max(0, Math.min(pageIndex, doc.pageCount - 1));
    void reprioritizeOcr(doc.docId, doc.currentPage).catch(() => undefined);
    this.scheduleRecoveryDraftSave();
  }

  jumpToPage(pageIndex: number, rect?: PdfRect): void {
    const doc = this.activeDoc;
    if (!doc) return;
    const clamped = Math.max(0, Math.min(pageIndex, doc.pageCount - 1));
    doc.currentPage = clamped;
    this.scrollSeq += 1;
    doc.scrollTarget = { pageIndex: clamped, rect, seq: this.scrollSeq };
    void reprioritizeOcr(doc.docId, clamped).catch(() => undefined);
    this.scheduleRecoveryDraftSave();
  }

  triggerSearchFocus(): void {
    if (this.activeLens === 'organize') this.activeLens = 'read';
    this.sideRailOpen = true;
    this.sideRailTab = 'search';
    this.focusSearchSeq += 1;
  }

  setViewMode(mode: ViewMode): void {
    const doc = this.activeDoc;
    if (!doc) return;
    doc.viewMode = mode;
    if (mode !== 'two-page') doc.zoom = 1;
    this.scheduleRecoveryDraftSave();
  }

  setActualZoom100(): void {
    const doc = this.activeDoc;
    if (!doc) return;
    doc.viewMode = 'actual';
    doc.zoom = 1;
    this.scheduleRecoveryDraftSave();
  }

  setZoom(nextZoom: number): void {
    const doc = this.activeDoc;
    if (!doc) return;
    const clamped = Math.max(0.25, Math.min(4.0, Number(nextZoom.toFixed(2))));
    if (doc.zoom === clamped) return;
    doc.zoom = clamped;
    this.scheduleRecoveryDraftSave();
  }

  rotateView90(): void {
    const doc = this.activeDoc;
    if (!doc) return;
    doc.viewRotation = ((doc.viewRotation + 90) % 360) as 0 | 90 | 180 | 270;
    this.scheduleRecoveryDraftSave();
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
    if (this.splitViewEnabled && doc.splitPageIndex === null) doc.splitPageIndex = doc.currentPage;
  }

  async toggleLayer(objNum: number, objGen: number, visible: boolean): Promise<void> {
    const doc = this.activeDoc;
    if (!doc) return;
    try {
      doc.layers = await toggleOcgLayer(doc.docId, objNum, objGen, visible);
      doc.versionBump += 1;
    } catch (err) { this.showToast(String(err)); }
  }

  async resetAllLayers(): Promise<void> {
    const doc = this.activeDoc;
    if (!doc || doc.layers.length === 0) return;
    try { await resetAllTabLayersHelper(doc); }
    catch (err) { this.showToast(String(err)); }
  }

  async rerunSearchForTab(doc: DocumentTabState): Promise<void> {
    if (!doc.searchQuery.trim()) { applySearchResponseToTab(doc, null); return; }
    try {
      const res = await searchDocumentV2(doc.docId, doc.searchQuery, doc.searchMatchCase, doc.searchMatchDiacritics);
      applySearchResponseToTab(doc, res);
    } catch { /* Silent background search refresh */ }
  }

  async runSearch(query: string, matchCase?: boolean, matchDiacritics?: boolean): Promise<void> {
    const doc = this.activeDoc;
    if (!doc) return;
    doc.searchQuery = query;
    doc.searchMatchCase = matchCase ?? doc.searchMatchCase;
    doc.searchMatchDiacritics = matchDiacritics ?? doc.searchMatchDiacritics;
    if (!query.trim()) { applySearchResponseToTab(doc, null); return; }
    try {
      const res = await searchDocumentV2(doc.docId, query, doc.searchMatchCase, doc.searchMatchDiacritics);
      applySearchResponseToTab(doc, res);
      if (doc.searchResults.length > 0) this.jumpToPage(doc.searchResults[0].page_index, doc.searchResults[0].rects[0]);
    } catch (err) { this.showToast(String(err)); }
  }

  stepSearchMatch(delta: number): void {
    const doc = this.activeDoc;
    if (!doc || doc.searchResults.length === 0) return;
    const total = doc.searchResults.length;
    doc.activeSearchMatchIndex = ((doc.activeSearchMatchIndex + delta) % total + total) % total;
    const hit = doc.searchResults[doc.activeSearchMatchIndex];
    this.jumpToPage(hit.page_index, hit.rects[0]);
  }

  scheduleRecoveryDraftSave(): void {
    if (typeof window === 'undefined') return;
    if (this.recoveryTimer !== null) window.clearTimeout(this.recoveryTimer);
    this.recoveryTimer = window.setTimeout(() => { this.recoveryTimer = null; void this.persistRecoveryDraft(); }, 450);
  }

  async persistRecoveryDraft(): Promise<void> {
    await saveRecoveryDraft(buildRecoveryDraftPayload(this.tabs, this.activeDoc?.path ?? null, this.theme));
  }

  async restoreRecoveryDraft(): Promise<void> {
    await restoreRecoveryDraftHelper({
      getTabs: () => this.tabs,
      setTheme: (t) => this.setTheme(t),
      openPath: (p) => this.openPath(p),
      jumpToPage: (p) => this.jumpToPage(p),
      setActiveTabId: (id) => { this.activeTabId = id; },
    });
  }

  dismissDefaultBanner(): void {
    this.defaultBannerDismissed = true;
    writeStored('zunpdf-default-dismissed', 'true');
  }

  async toggleTrayWarmMode(): Promise<void> {
    const prev = this.trayWarmMode;
    this.trayWarmMode = !prev;
    try {
      await setTrayWarmPreference(this.trayWarmMode);
      this.showToast(this.trayWarmMode ? i18n.msg.trayWarm : i18n.msg.trayToggleLabel);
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
    if (this.activeLens !== lens && this.activeDoc) void this.flushAllDrafts(this.activeDoc);
    this.activeLens = lens;
    if (lens !== 'edit') this.editTargetHint = null;
    if (lens === 'annotate' || lens === 'sign') this.aiDrawerOpen = false;
  }

  get handMode(): boolean { return studioCaches.handMode; }
  set handMode(v: boolean) { studioCaches.handMode = v; }
  get ocrProgress(): OcrProgressState { return studioCaches.getDocOcrProgress(this.activeDoc?.docId ?? null); }
  set ocrProgress(v: OcrProgressState) { studioCaches.ocrProgress = v; }
  get ocrAddonProgress(): OcrAddonProgressEvent | null { return studioCaches.ocrAddonProgress; }
  get lastOcrReady() { return studioCaches.lastOcrReady; }
  get walRecoveries(): WalRecoveryEntry[] { return studioCaches.walRecoveries; }
  get orientationHints(): Record<number, PageOrientationHint> { return this.activeDoc ? (studioCaches.orientationHintsByTab[this.activeDoc.tabId] ?? {}) : {}; }
  get placedStamps(): PlacedStampObject[] { return studioCaches.getPlacedStamps(this.activeDoc?.tabId ?? null); }
  get selectedObjectUid(): string | null { return studioCaches.selectedObjectUid; }
  set selectedObjectUid(uid: string | null) { studioCaches.selectedObjectUid = uid; }
  get systemFonts(): string[] { return studioCaches.systemFonts; }

  toggleHandMode(next?: boolean): void { studioCaches.handMode = next ?? !studioCaches.handMode; }

  markDirtyAndSyncWal(tabId?: string): void {
    const doc = tabId ? (this.tabs.find((t) => t.tabId === tabId) ?? null) : this.activeDoc;
    if (!doc) return;
    doc.isDirty = true;
    scheduleWalSyncForDoc(doc.docId);
  }

  async flushAllDrafts(targetTab?: DocumentTabState | null): Promise<void> {
    await this.flushInlineEdit();
    const doc = targetTab ?? this.activeDoc;
    if (!doc) return;
    await flushTabDraftsHelper({
      docId: doc.docId,
      pageCount: doc.pageCount,
      isDirty: doc.isDirty,
      formUpdates: buildFormUpdatesFromDraft(this.formDraftsByTab[doc.tabId]),
      pendingAnnotations: this.pendingAnnotationsByTab[doc.tabId] ?? [],
      placedStamps: studioCaches.getPlacedStamps(doc.tabId),
      organizeOps: this.organizeDraftsByTab[doc.tabId] ?? [],
      stageForms: (u) => this.runDocMutation(doc, () => stageFormFields(doc.docId, u, false)),
      stageAnnots: (a) => this.runDocMutation(doc, () => stageAnnotations(doc.docId, a)),
      stageStamp: (p, bytes, rect) => this.runDocMutation(doc, () => stageStampBytes(doc.docId, p, bytes, rect, pageTotalRotationDeg(doc.metrics, p, doc.viewRotation))),
      stageOrg: (ops) => this.runDocMutation(doc, () => stageOrganize(doc.docId, ops)),
      rotatePngFromDataUrl: rotateDataUrlPngBytes,
      onClearAnnots: () => { this.pendingAnnotationsByTab = { ...this.pendingAnnotationsByTab, [doc.tabId]: [] }; },
      onClearStamp: (uid) => studioCaches.removePlacedStamp(doc.tabId, uid),
      onClearOrganize: () => {
        this.organizeDraftsByTab = omitTabRecord(this.organizeDraftsByTab, doc.tabId);
        clearTabOrganizeCards(doc.tabId);
      },
    });
  }

  loadDocFormFields(docId: number, versionBump: number): Promise<FormFieldInfo[]> { return studioCaches.loadDocFormFields(docId, versionBump); }
  loadPageAnnotations(docId: number, versionBump: number, pageIndex: number): Promise<PageAnnotationItem[]> { return studioCaches.loadPageAnnotations(docId, versionBump, pageIndex); }
  ensureSystemFonts(): Promise<string[]> { return studioCaches.ensureSystemFonts(); }
  addPlacedStamp(pageIndex: number, rect: [number, number, number, number], stamp: SavedStamp): PlacedStampObject | null {
    if (!this.activeDoc) return null;
    const obj = studioCaches.addPlacedStamp(this.activeDoc.tabId, pageIndex, rect, stamp);
    this.markDirtyAndSyncWal(this.activeDoc.tabId);
    return obj;
  }
  updatePlacedStamp(uid: string, rect: [number, number, number, number]): void {
    if (!this.activeDoc) return;
    studioCaches.updatePlacedStamp(this.activeDoc.tabId, uid, rect);
    this.markDirtyAndSyncWal(this.activeDoc.tabId);
  }
  rotatePlacedStamp(uid: string, deltaDeg: number): void {
    if (!this.activeDoc) return;
    studioCaches.rotatePlacedStamp(this.activeDoc.tabId, uid, deltaDeg);
    this.markDirtyAndSyncWal(this.activeDoc.tabId);
  }
  removePlacedStamp(uid: string): void { if (this.activeDoc) studioCaches.removePlacedStamp(this.activeDoc.tabId, uid); }
  async mutateTabAnnotation(request: AnnotationMutationRequest): Promise<boolean> {
    return this.activeDoc ? this.runDocMutation(this.activeDoc, () => mutateAnnotation(this.activeDoc!.docId, request)) : false;
  }
  async applyDocDeskew(pageIndex: number, skewDeg: number | null = null): Promise<boolean> {
    if (!this.activeDoc) return false;
    const ok = await this.runDocMutation(this.activeDoc, () => stageDeskewPage(this.activeDoc!.docId, pageIndex, skewDeg));
    if (ok) this.showToast(i18n.msg.deskewDoneToast);
    return ok;
  }

  ensureFormDrafts(tabId: string, fields: FormFieldInfo[]): void {
    this.formDraftsByTab = { ...this.formDraftsByTab, [tabId]: mergeFormFieldsIntoDraft(this.formDraftsByTab[tabId], fields) };
  }
  setFormFieldDraft(tabId: string, fieldName: string, value: string, checked: boolean): void {
    const prev = this.formDraftsByTab[tabId] ?? {};
    this.formDraftsByTab = { ...this.formDraftsByTab, [tabId]: { ...prev, [fieldName]: { value, checked } } };
    this.markDirtyAndSyncWal(tabId);
  }

  async runDocMutation(doc: DocumentTabState, action: () => Promise<EditMutationPayload>): Promise<boolean> {
    try {
      const payload = await action();
      applyMutationPayloadToTab(doc, payload);
      if (payload.status.is_dirty) scheduleWalSyncForDoc(doc.docId);
      if (doc.searchQuery.trim()) void this.rerunSearchForTab(doc);
      return true;
    } catch (err) { this.showToast(String(err)); return false; }
  }

  async commitInlineTextEdit(commit: TextEditCommit, docIdOverride?: number): Promise<boolean> {
    const doc = docIdOverride !== undefined ? (this.tabs.find((t) => t.docId === docIdOverride) ?? null) : this.activeDoc;
    if (!doc) return false;
    const ok = await this.runDocMutation(doc, () => applyInlineTextEdit(doc.docId, commit));
    if (ok) this.editTargetHint = null;
    return ok;
  }

  async stageTabAnnotations(specs?: AnnotationSpec[]): Promise<boolean> {
    const doc = this.activeDoc;
    if (!doc) return false;
    const list = specs ?? this.pendingAnnotations;
    if (list.length === 0) return false;
    const ok = await this.runDocMutation(doc, () => stageAnnotations(doc.docId, list));
    if (ok && !specs) this.clearPendingAnnotations();
    return ok;
  }

  async stageTabStamp(pageIndex: number, stampPng: Uint8Array, rectPt: [number, number, number, number], totalRotationDeg?: number): Promise<boolean> {
    const doc = this.activeDoc;
    if (!doc) return false;
    const rot = totalRotationDeg ?? pageTotalRotationDeg(doc.metrics, pageIndex, doc.viewRotation);
    const ok = await this.runDocMutation(doc, () => stageStampBytes(doc.docId, pageIndex, stampPng, rectPt, rot));
    if (ok) this.showToast(i18n.msg.stampStagedToast);
    return ok;
  }

  async stageTabForms(updates?: FormFieldUpdate[], flatten = false): Promise<boolean> {
    const doc = this.activeDoc;
    if (!doc) return false;
    const list = updates ?? buildFormUpdatesFromDraft(this.formDraftsByTab[doc.tabId]);
    if (list.length === 0) return false;
    return this.runDocMutation(doc, () => stageFormFields(doc.docId, list, flatten));
  }

  async stageTabOrganize(ops?: PageOpSpec[]): Promise<boolean> {
    const doc = this.activeDoc;
    if (!doc) return false;
    const list = ops ?? this.organizeDraftsByTab[doc.tabId] ?? [];
    if (list.length === 0) return false;
    const ok = await this.runDocMutation(doc, () => stageOrganize(doc.docId, list));
    if (ok && !ops) this.organizeDraftsByTab = omitTabRecord(this.organizeDraftsByTab, doc.tabId);
    return ok;
  }

  async undoActiveDoc(): Promise<void> {
    await this.flushInlineEdit();
    const doc = this.activeDoc;
    if (!doc || !doc.canUndo) return;
    await this.runDocMutation(doc, () => undoDocument(doc.docId));
    this.editTargetHint = null;
  }

  async redoActiveDoc(): Promise<void> {
    await this.flushInlineEdit();
    const doc = this.activeDoc;
    if (!doc || !doc.canRedo) return;
    await this.runDocMutation(doc, () => redoDocument(doc.docId));
    this.editTargetHint = null;
  }

  async saveActiveDoc(forceOverwrite = false): Promise<boolean> {
    await this.flushAllDrafts();
    const doc = this.activeDoc;
    if (!doc) return false;
    if (doc.signaturesCount > 0 && !forceOverwrite) {
      const prev = this.unsavedPrompt?.tabId === doc.tabId ? this.unsavedPrompt : null;
      this.unsavedPrompt = {
        tabId: doc.tabId,
        mode: 'signed-save',
        closeWindowAfter: prev?.closeWindowAfter,
        quitAppAfter: prev?.quitAppAfter,
      };
      return false;
    }
    try {
      await saveTabDocumentHelper(doc, null);
      if (this.unsavedPrompt?.tabId === doc.tabId) this.unsavedPrompt = null;
      this.showToast(i18n.msg.savedInPlaceToast);
      return true;
    } catch (err) { this.showToast(String(err)); return false; }
  }

  private recordRecentFile(path: string, title: string, fileSizeMb: number): void {
    this.recentFiles = prependRecentFile(this.recentFiles, { path, title, file_size_mb: fileSizeMb, opened_at: Date.now() });
    writeStoredJson('zunpdf-recent', this.recentFiles);
  }

  async saveActiveDocAs(): Promise<boolean> {
    await this.flushAllDrafts();
    const doc = this.activeDoc;
    if (!doc) return false;
    try {
      const outPath = await pickSavePdfDialog(doc.title || 'document.pdf');
      if (!outPath) return false;
      await saveTabDocumentHelper(doc, outPath);
      if (this.unsavedPrompt?.tabId === doc.tabId) this.unsavedPrompt = null;
      this.recordRecentFile(doc.path, doc.title, doc.fileSizeMb);
      void this.persistRecoveryDraft();
      this.showToast(i18n.msg.savedInPlaceToast);
      return true;
    } catch (err) { this.showToast(String(err)); return false; }
  }

  toggleAiDrawer(): void {
    this.aiDrawerOpen = !this.aiDrawerOpen;
    if (this.aiDrawerOpen && (this.activeLens === 'annotate' || this.activeLens === 'sign')) this.activeLens = 'read';
  }
}

export const studio = new StudioStore();
