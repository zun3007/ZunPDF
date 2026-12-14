import { i18n } from '../i18n/index.svelte';
import {
  applyMutationPayloadToTab,
  applySaveStatusToTab,
  buildFormUpdatesFromDraft,
  buildRecoveryDraftPayload,
  createDocumentTabState,
  mergeFormFieldsIntoDraft,
  omitTabRecord,
  prependRecentFile,
  readStored,
  readStoredJsonList,
  writeStored,
  writeStoredJson,
  type FormFieldDraftMap,
} from './doc_mutations';
import {
  closeDocument,
  loadRecoveryDraft,
  openDocument,
  pickPdfFilesDialog,
  saveRecoveryDraft,
  setTrayWarmPreference,
  toggleOcgLayer,
} from './ipc';
import {
  applyInlineTextEdit,
  redoDocument,
  saveDocument,
  searchDocumentV2,
  stageAnnotations,
  stageFormFields,
  stageOrganize,
  stageStampBytes,
  undoDocument,
} from './ipc_edit';
import { pickSavePdfDialog } from './ipc_office';
import type {
  AnnotationKind,
  AnnotationSpec,
  DocumentTabState,
  DocumentToolTab,
  EditMutationPayload,
  FormFieldInfo,
  FormFieldUpdate,
  OfficeLens,
  PageOpSpec,
  PdfRect,
  QueuedRedaction,
  RecentFileEntry,
  RedactionRegion,
  SavedStamp,
  SideRailTab,
  TextEditCommit,
  ThemeMode,
  UnsavedPromptState,
  ViewMode,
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
  settingsModalOpen = $state<boolean>(false);
  aiEnabled = $state<boolean>(readStored<string>('zunpdf-ai-enabled', 'false') === 'true');
  aiDrawerOpen = $state<boolean>(false);
  autoUpdateEnabled = $state<boolean>(readStored<string>('zunpdf-autoupdate', 'true') === 'true');
  availableUpdateVersion = $state<string | null>(null);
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

  registerInlineEditFlusher(owner: string, fn: (() => Promise<void>) | null): void {
    if (fn) {
      this.pendingInlineFlush = { owner, fn };
    } else if (this.pendingInlineFlush?.owner === owner) {
      this.pendingInlineFlush = null;
    }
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
    await this.flushInlineEdit();
    if (this.trayWarmMode) return true;
    const dirty = this.tabs.find((t) => t.isDirty);
    if (!dirty) return true;
    this.activeTabId = dirty.tabId;
    this.unsavedPrompt = { tabId: dirty.tabId, mode: 'close-tab', closeWindowAfter: true };
    return false;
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
    if (this.activeStampToPlace?.id === id) {
      this.activeStampToPlace = null;
    }
    writeStoredJson('zunpdf-stamps', this.savedStamps);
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
      if (meta && next !== 'sepia') meta.setAttribute('content', next);
    }
    writeStored('zunpdf-theme', next);
  }

  toggleNightPaperTint(): void {
    this.nightPaperTint = !this.nightPaperTint;
    if (typeof document !== 'undefined') {
      document.documentElement.dataset.nightPaper = String(this.nightPaperTint);
    }
    writeStored('zunpdf-night-paper', String(this.nightPaperTint));
  }

  async openPath(path: string, password?: string): Promise<void> {
    const existing = this.tabs.find((t) => t.path === path);
    if (existing) {
      this.activeTabId = existing.tabId;
      return;
    }
    try {
      const payload = await openDocument(path, password);
      const tab = createDocumentTabState(payload, password);
      const tabId = tab.tabId;
      this.tabs = [...this.tabs, tab];
      this.activeTabId = tabId;
      void this.persistRecoveryDraft();
      if (tab.layers.length > 0 && this.sideRailTab === 'layers') {
        this.sideRailOpen = true;
      }
      this.recordRecentFile(payload.path, payload.title, payload.file_size_mb);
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
        tab.signaturesCount = payload.signatures.length;
        tab.isDirty = false;
        tab.canUndo = false;
        tab.canRedo = false;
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

  async closeTab(tabId: string, forceDiscard = false): Promise<void> {
    if (!forceDiscard) await this.flushInlineEdit();
    const target = this.tabs.find((t) => t.tabId === tabId);
    if (!target) return;
    if (target.isDirty && !forceDiscard) {
      this.activeTabId = tabId;
      this.unsavedPrompt = { tabId, mode: 'close-tab' };
      return;
    }
    await closeDocument(target.docId).catch(() => undefined);
    const remaining = this.tabs.filter((t) => t.tabId !== tabId);
    this.tabs = remaining;
    this.pendingAnnotationsByTab = omitTabRecord(this.pendingAnnotationsByTab, tabId);
    this.organizeDraftsByTab = omitTabRecord(this.organizeDraftsByTab, tabId);
    this.formDraftsByTab = omitTabRecord(this.formDraftsByTab, tabId);
    if (this.unsavedPrompt?.tabId === tabId) {
      this.unsavedPrompt = null;
    }
    if (this.activeTabId === tabId) {
      this.activeTabId = remaining.at(-1)?.tabId ?? 'home';
    }
    void this.persistRecoveryDraft();
  }

  async requestCloseTab(tabId: string, forceDiscard = false): Promise<void> {
    return this.closeTab(tabId, forceDiscard);
  }

  dismissUnsavedPrompt(): void {
    this.unsavedPrompt = null;
  }

  async setActiveTab(tabId: string): Promise<void> {
    if (this._activeTabId !== tabId) {
      await this.flushInlineEdit();
    }
    this._activeTabId = tabId;
    this.scheduleRecoveryDraftSave();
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
    this.scheduleRecoveryDraftSave();
  }

  jumpToPage(pageIndex: number, rect?: PdfRect): void {
    const doc = this.activeDoc;
    if (!doc) return;
    const clamped = Math.max(0, Math.min(pageIndex, doc.pageCount - 1));
    doc.currentPage = clamped;
    this.scrollSeq += 1;
    doc.scrollTarget = { pageIndex: clamped, rect, seq: this.scrollSeq };
    this.scheduleRecoveryDraftSave();
  }

  triggerSearchFocus(): void {
    if (this.activeLens === 'organize') {
      this.activeLens = 'read';
    }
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

  async runSearch(
    query: string,
    matchCase?: boolean,
    matchDiacritics?: boolean,
  ): Promise<void> {
    const doc = this.activeDoc;
    if (!doc) return;
    const mc = matchCase ?? doc.searchMatchCase;
    const md = matchDiacritics ?? doc.searchMatchDiacritics;
    doc.searchQuery = query;
    doc.searchMatchCase = mc;
    doc.searchMatchDiacritics = md;
    if (!query.trim()) {
      doc.searchResults = [];
      doc.activeSearchMatchIndex = 0;
      doc.searchTruncated = false;
      doc.searchTotalDocChars = 0;
      doc.searchUnicodeErrorRatio = 0;
      doc.searchHasLegacyEncoding = false;
      return;
    }
    try {
      const res = await searchDocumentV2(doc.docId, query, mc, md);
      doc.searchResults = res.matches;
      doc.searchTruncated = res.truncated;
      doc.searchTotalDocChars = res.total_doc_chars;
      doc.searchUnicodeErrorRatio = res.unicode_map_error_ratio;
      doc.searchHasLegacyEncoding = res.has_legacy_encoding;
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

  scheduleRecoveryDraftSave(): void {
    if (typeof window === 'undefined') return;
    if (this.recoveryTimer !== null) {
      window.clearTimeout(this.recoveryTimer);
    }
    this.recoveryTimer = window.setTimeout(() => {
      this.recoveryTimer = null;
      void this.persistRecoveryDraft();
    }, 450);
  }

  async persistRecoveryDraft(): Promise<void> {
    const draft = buildRecoveryDraftPayload(this.tabs, this.activeDoc?.path ?? null, this.theme);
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
        tab.viewRotation = ([0, 90, 180, 270].includes(entry.rotation) ? entry.rotation : 0) as 0 | 90 | 180 | 270;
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
    writeStored('zunpdf-default-dismissed', 'true');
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
    if (this.activeLens === 'edit' && lens !== 'edit') {
      void this.flushInlineEdit();
    }
    this.activeLens = lens;
    if (lens !== 'edit') {
      this.editTargetHint = null;
    }
    if (lens === 'annotate' || lens === 'sign') {
      this.aiDrawerOpen = false;
    }
  }

  ensureFormDrafts(tabId: string, fields: FormFieldInfo[]): void {
    this.formDraftsByTab = {
      ...this.formDraftsByTab,
      [tabId]: mergeFormFieldsIntoDraft(this.formDraftsByTab[tabId], fields),
    };
  }

  setFormFieldDraft(tabId: string, fieldName: string, value: string, checked: boolean): void {
    const prev = this.formDraftsByTab[tabId] ?? {};
    this.formDraftsByTab = {
      ...this.formDraftsByTab,
      [tabId]: { ...prev, [fieldName]: { value, checked } },
    };
  }

  private async runDocMutation(
    doc: DocumentTabState,
    action: () => Promise<EditMutationPayload>,
  ): Promise<boolean> {
    try {
      const payload = await action();
      applyMutationPayloadToTab(doc, payload);
      return true;
    } catch (err) {
      this.showToast(String(err));
      return false;
    }
  }

  async commitInlineTextEdit(commit: TextEditCommit, docIdOverride?: number): Promise<boolean> {
    const doc =
      docIdOverride !== undefined
        ? (this.tabs.find((t) => t.docId === docIdOverride) ?? null)
        : this.activeDoc;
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
    if (ok && !specs) {
      this.clearPendingAnnotations();
    }
    return ok;
  }

  async stageTabStamp(
    pageIndex: number,
    stampPng: Uint8Array,
    rectPt: [number, number, number, number],
  ): Promise<boolean> {
    const doc = this.activeDoc;
    if (!doc) return false;
    const ok = await this.runDocMutation(doc, () =>
      stageStampBytes(doc.docId, pageIndex, stampPng, rectPt),
    );
    if (ok) {
      this.showToast(i18n.msg.stampStagedToast);
    }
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
    if (ok && !ops) {
      this.organizeDraftsByTab = omitTabRecord(this.organizeDraftsByTab, doc.tabId);
    }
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
    await this.flushInlineEdit();
    const doc = this.activeDoc;
    if (!doc) return false;
    if (doc.signaturesCount > 0 && !forceOverwrite) {
      this.unsavedPrompt = { tabId: doc.tabId, mode: 'signed-save' };
      return false;
    }
    try {
      const status = await saveDocument(doc.docId, null);
      applySaveStatusToTab(doc, status);
      if (this.unsavedPrompt?.tabId === doc.tabId) this.unsavedPrompt = null;
      this.showToast(i18n.msg.savedInPlaceToast);
      return true;
    } catch (err) {
      this.showToast(String(err));
      return false;
    }
  }

  private recordRecentFile(path: string, title: string, fileSizeMb: number): void {
    this.recentFiles = prependRecentFile(this.recentFiles, { path, title, file_size_mb: fileSizeMb, opened_at: Date.now() });
    writeStoredJson('zunpdf-recent', this.recentFiles);
  }

  async saveActiveDocAs(): Promise<boolean> {
    await this.flushInlineEdit();
    const doc = this.activeDoc;
    if (!doc) return false;
    try {
      const outPath = await pickSavePdfDialog(doc.title || 'document.pdf');
      if (!outPath) return false;
      const status = await saveDocument(doc.docId, outPath);
      applySaveStatusToTab(doc, status, outPath);
      if (this.unsavedPrompt?.tabId === doc.tabId) this.unsavedPrompt = null;
      this.recordRecentFile(doc.path, doc.title, doc.fileSizeMb);
      void this.persistRecoveryDraft();
      this.showToast(i18n.msg.savedInPlaceToast);
      return true;
    } catch (err) {
      this.showToast(String(err));
      return false;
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
