import { omitTabRecord } from './doc_mutations';
import { rotateRectAroundCenter90 } from './object_canvas_math';
import {
  DEFAULT_OCR_PROGRESS,
  createPlacedStampObject,
  fetchDocFormFieldsCached,
  fetchPageAnnotationsCached,
  fetchSystemFontsOnce,
  loadAiConfig,
  saveAiConfig,
} from './studio_helpers';
import type {
  AiChatTurn,
  AiPersistedConfig,
  FormFieldInfo,
  OcrAddonProgressEvent,
  OcrProgressState,
  PageAnnotationItem,
  PageOrientationHint,
  PlacedStampObject,
  SavedStamp,
  WalRecoveryEntry,
} from './types';

class StudioCaches {
  handMode = $state<boolean>(false);
  ocrProgress = $state<OcrProgressState>({ ...DEFAULT_OCR_PROGRESS });
  ocrProgressByDoc = $state<Record<number, OcrProgressState>>({});
  ocrAddonProgress = $state<OcrAddonProgressEvent | null>(null);
  lastOcrReady = $state<{ docId: number; pageIndex: number; seq: number } | null>(null);
  orientationHintsByTab = $state<Record<string, Record<number, PageOrientationHint>>>({});
  placedStampsByTab = $state<Record<string, PlacedStampObject[]>>({});
  pageAnnotationsCache = $state<Record<string, PageAnnotationItem[]>>({});
  formFieldsCache = $state<Record<string, FormFieldInfo[]>>({});
  systemFonts = $state<string[]>([]);
  selectedObjectUid = $state<string | null>(null);
  aiConfig = $state<AiPersistedConfig>(loadAiConfig());
  aiApiKey = $state<string>('');
  aiChatByTab = $state<Record<string, AiChatTurn[]>>({});
  walRecoveries = $state<WalRecoveryEntry[]>([]);
  private ocrSeq = 0;

  clearTab(tabId: string): void {
    this.placedStampsByTab = omitTabRecord(this.placedStampsByTab, tabId);
    this.orientationHintsByTab = omitTabRecord(this.orientationHintsByTab, tabId);
    this.aiChatByTab = omitTabRecord(this.aiChatByTab, tabId);
  }

  bumpOcrPage(docId: number, pageIndex: number): void {
    this.ocrSeq += 1;
    this.lastOcrReady = { docId, pageIndex, seq: this.ocrSeq };
  }

  getDocOcrProgress(docId: number | null): OcrProgressState {
    if (this.ocrAddonProgress && this.ocrProgress.phase === 'downloading') {
      return this.ocrProgress;
    }
    return docId !== null && docId in this.ocrProgressByDoc
      ? this.ocrProgressByDoc[docId]
      : this.ocrProgress;
  }

  setDocOcrProgress(docId: number, next: OcrProgressState): void {
    this.ocrProgressByDoc = { ...this.ocrProgressByDoc, [docId]: next };
  }

  clearDocOcrProgress(docId: number): void {
    if (!(docId in this.ocrProgressByDoc)) return;
    const next = { ...this.ocrProgressByDoc };
    delete next[docId];
    this.ocrProgressByDoc = next;
  }

  updateAiConfig(patch: Partial<AiPersistedConfig>): void {
    const next = { ...this.aiConfig, ...patch };
    this.aiConfig = next;
    saveAiConfig(next);
  }

  appendAiTurn(tabId: string, turn: AiChatTurn): void {
    const prev = this.aiChatByTab[tabId] ?? [];
    this.aiChatByTab = { ...this.aiChatByTab, [tabId]: [...prev, turn].slice(-24) };
  }

  clearAiHistory(tabId: string): void {
    this.aiChatByTab = omitTabRecord(this.aiChatByTab, tabId);
  }

  getPlacedStamps(tabId: string | null): PlacedStampObject[] {
    return tabId ? (this.placedStampsByTab[tabId] ?? []) : [];
  }

  addPlacedStamp(
    tabId: string,
    pageIndex: number,
    rect: [number, number, number, number],
    stamp: SavedStamp,
  ): PlacedStampObject {
    const obj = createPlacedStampObject(pageIndex, rect, stamp);
    const prev = this.placedStampsByTab[tabId] ?? [];
    this.placedStampsByTab = { ...this.placedStampsByTab, [tabId]: [...prev, obj] };
    this.selectedObjectUid = obj.uid;
    return obj;
  }

  updatePlacedStamp(tabId: string, uid: string, rect: [number, number, number, number]): void {
    const prev = this.placedStampsByTab[tabId] ?? [];
    this.placedStampsByTab = {
      ...this.placedStampsByTab,
      [tabId]: prev.map((s) => (s.uid === uid ? { ...s, rect } : s)),
    };
  }

  rotatePlacedStamp(tabId: string, uid: string, deltaDeg: number): void {
    const prev = this.placedStampsByTab[tabId] ?? [];
    this.placedStampsByTab = {
      ...this.placedStampsByTab,
      [tabId]: prev.map((s) => {
        if (s.uid !== uid) return s;
        const rotationDeg = ((s.rotationDeg + deltaDeg) % 360 + 360) % 360;
        const rect = rotateRectAroundCenter90(s.rect, deltaDeg);
        return { ...s, rotationDeg, rect };
      }),
    };
  }

  removePlacedStamp(tabId: string, uid: string): void {
    const prev = this.placedStampsByTab[tabId] ?? [];
    this.placedStampsByTab = { ...this.placedStampsByTab, [tabId]: prev.filter((s) => s.uid !== uid) };
    if (this.selectedObjectUid === uid) this.selectedObjectUid = null;
  }

  setOrientationHint(tabId: string, hint: PageOrientationHint): void {
    const prev = this.orientationHintsByTab[tabId] ?? {};
    this.orientationHintsByTab = {
      ...this.orientationHintsByTab,
      [tabId]: { ...prev, [hint.page_index]: hint },
    };
  }

  loadDocFormFields(docId: number, versionBump: number): Promise<FormFieldInfo[]> {
    return fetchDocFormFieldsCached(() => this.formFieldsCache, docId, versionBump, (next) => {
      this.formFieldsCache = next;
    });
  }

  loadPageAnnotations(docId: number, versionBump: number, pageIndex: number): Promise<PageAnnotationItem[]> {
    return fetchPageAnnotationsCached(() => this.pageAnnotationsCache, docId, versionBump, pageIndex, (next) => {
      this.pageAnnotationsCache = next;
    });
  }

  ensureSystemFonts(): Promise<string[]> {
    return fetchSystemFontsOnce(this.systemFonts, (fonts) => {
      this.systemFonts = fonts;
    });
  }
}

export const studioCaches = new StudioCaches();
