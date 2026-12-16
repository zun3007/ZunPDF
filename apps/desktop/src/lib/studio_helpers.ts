import {
  applySaveStatusToTab,
  readStored,
  writeStoredJson,
} from './doc_mutations';
import { toggleOcgLayer } from './ipc';
import { listDocFormFields, saveDocument } from './ipc_edit';
import { discardDocWal, listPageAnnotations, listSystemFonts } from './ipc_stage';
import { cancelWalSyncForDoc } from './studio_ocr_wal';
import type {
  AiPersistedConfig,
  AiProviderKind,
  DocumentTabState,
  FormFieldInfo,
  OcrProgressState,
  PageAnnotationItem,
  PageOpSpec,
  PlacedStampObject,
  SavedStamp,
} from './types';
import { upsertBoundedCache } from './viewport_math';

const AI_CONFIG_KEY = 'zunpdf-ai-config';
const VALID_PROVIDERS = new Set<AiProviderKind>([
  'OpenAi',
  'Anthropic',
  'Gemini',
  'DeepSeek',
  'Groq',
  'Ollama',
  'OpenRouter',
  'CustomOpenApi',
]);

export const DEFAULT_AI_CONFIG: AiPersistedConfig = {
  provider: 'OpenAi',
  model: '',
  baseUrl: '',
  customSpec: '',
  maskPii: true,
  customTermsRaw: '',
};

export function loadAiConfig(): AiPersistedConfig {
  const raw = readStored(AI_CONFIG_KEY, '');
  if (!raw) return { ...DEFAULT_AI_CONFIG };
  try {
    const p = JSON.parse(raw) as Partial<AiPersistedConfig>;
    return {
      provider: p.provider && VALID_PROVIDERS.has(p.provider) ? p.provider : 'OpenAi',
      model: typeof p.model === 'string' ? p.model : '',
      baseUrl: typeof p.baseUrl === 'string' ? p.baseUrl : '',
      customSpec: typeof p.customSpec === 'string' ? p.customSpec : '',
      maskPii: typeof p.maskPii === 'boolean' ? p.maskPii : true,
      customTermsRaw: typeof p.customTermsRaw === 'string' ? p.customTermsRaw : '',
    };
  } catch {
    return { ...DEFAULT_AI_CONFIG };
  }
}

export function saveAiConfig(cfg: AiPersistedConfig): void {
  writeStoredJson(AI_CONFIG_KEY, {
    provider: cfg.provider,
    model: cfg.model,
    baseUrl: cfg.baseUrl,
    customSpec: cfg.customSpec,
    maskPii: cfg.maskPii,
    customTermsRaw: cfg.customTermsRaw,
  });
}

export function hasOrganizeDraftChanges(ops: PageOpSpec[], pageCount: number): boolean {
  if (ops.length === 0) return false;
  if (ops.length !== pageCount) return true;
  return ops.some(
    (op, idx) => Boolean(op.source_path) || op.source_page_index !== idx || op.rotate_delta !== 0,
  );
}

export const DEFAULT_OCR_PROGRESS: OcrProgressState = {
  phase: 'idle',
  percent: 0,
  downloadedMb: 0,
  totalMb: 0,
  pagesReady: 0,
  totalPages: 0,
  error: null,
};

export function createPlacedStampObject(
  pageIndex: number,
  rect: [number, number, number, number],
  stamp: SavedStamp,
  opacity = 0.96,
): PlacedStampObject {
  return {
    uid: `pst-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
    page_index: pageIndex,
    rect,
    stamp,
    rotationDeg: 0,
    opacity,
  };
}

const inflightForms = new Map<string, Promise<FormFieldInfo[]>>();
const inflightAnnots = new Map<string, Promise<PageAnnotationItem[]>>();
let inflightFonts: Promise<string[]> | null = null;

export async function fetchDocFormFieldsCached(
  getCache: () => Record<string, FormFieldInfo[]>,
  docId: number,
  versionBump: number,
  onCommit: (nextCache: Record<string, FormFieldInfo[]>) => void,
): Promise<FormFieldInfo[]> {
  const key = `${docId}:${versionBump}`;
  const current = getCache();
  if (key in current) return current[key];
  const existing = inflightForms.get(key);
  if (existing) return existing;
  const req = listDocFormFields(docId)
    .then((items) => {
      onCommit(upsertBoundedCache(getCache(), key, items, 12));
      return items;
    })
    .finally(() => inflightForms.delete(key));
  inflightForms.set(key, req);
  return req;
}

export async function fetchPageAnnotationsCached(
  getCache: () => Record<string, PageAnnotationItem[]>,
  docId: number,
  versionBump: number,
  pageIndex: number,
  onCommit: (nextCache: Record<string, PageAnnotationItem[]>) => void,
): Promise<PageAnnotationItem[]> {
  const key = `${docId}:${versionBump}:${pageIndex}`;
  const current = getCache();
  if (key in current) return current[key];
  const existing = inflightAnnots.get(key);
  if (existing) return existing;
  const req = listPageAnnotations(docId, pageIndex)
    .then((items) => {
      onCommit(upsertBoundedCache(getCache(), key, items, 32));
      return items;
    })
    .catch(() => [])
    .finally(() => inflightAnnots.delete(key));
  inflightAnnots.set(key, req);
  return req;
}

export async function fetchSystemFontsOnce(
  current: string[],
  onLoaded: (fonts: string[]) => void,
): Promise<string[]> {
  if (current.length > 0) return current;
  if (inflightFonts) return inflightFonts;
  inflightFonts = listSystemFonts()
    .then((fonts) => {
      const unique = Array.from(new Set(fonts.filter((f) => f.trim().length > 0)));
      onLoaded(unique);
      return unique;
    })
    .catch(() => [])
    .finally(() => {
      inflightFonts = null;
    });
  return inflightFonts;
}

export async function saveTabDocumentHelper(
  doc: DocumentTabState,
  outPath: string | null,
): Promise<void> {
  const oldPath = doc.path;
  const status = await saveDocument(doc.docId, outPath);
  applySaveStatusToTab(doc, status, outPath ?? undefined);
  cancelWalSyncForDoc(doc.docId);
  void discardDocWal(doc.docId).catch(() => undefined);
  if (outPath && oldPath && oldPath !== outPath && !oldPath.startsWith('preview://')) {
    void discardDocWal(null, oldPath).catch(() => undefined);
  }
}

export async function resetAllTabLayersHelper(doc: DocumentTabState): Promise<void> {
  for (const layer of doc.layers) {
    if (!layer.visible) {
      doc.layers = await toggleOcgLayer(doc.docId, layer.object_id[0], layer.object_id[1], true);
    }
  }
  doc.versionBump += 1;
}

export async function flushTabDraftsHelper(params: {
  docId: number;
  pageCount: number;
  isDirty: boolean;
  formUpdates: Array<{ name: string; value: string; checked: boolean }>;
  pendingAnnotations: import('./types').AnnotationSpec[];
  placedStamps: PlacedStampObject[];
  organizeOps: PageOpSpec[];
  stageForms: (u: Array<{ name: string; value: string; checked: boolean }>) => Promise<boolean>;
  stageAnnots: (a: import('./types').AnnotationSpec[]) => Promise<boolean>;
  stageStamp: (pageIdx: number, bytes: Uint8Array, rect: [number, number, number, number]) => Promise<boolean>;
  stageOrg: (ops: PageOpSpec[]) => Promise<boolean>;
  rotatePngFromDataUrl: (url: string, rotationDeg: number) => Promise<Uint8Array>;
  onClearAnnots: () => void;
  onClearStamp: (uid: string) => void;
  onClearOrganize: () => void;
}): Promise<void> {
  if (params.formUpdates.length > 0 && params.isDirty) {
    await params.stageForms(params.formUpdates);
  }
  if (params.pendingAnnotations.length > 0) {
    if (await params.stageAnnots(params.pendingAnnotations)) {
      params.onClearAnnots();
    }
  }
  for (const st of params.placedStamps) {
    try {
      const bytes = await params.rotatePngFromDataUrl(st.stamp.dataUrl, st.rotationDeg);
      if (await params.stageStamp(st.page_index, bytes, st.rect)) {
        params.onClearStamp(st.uid);
      }
    } catch {
      // Skip invalid stamp data URL cleanly without blocking save/close.
    }
  }
  if (hasOrganizeDraftChanges(params.organizeOps, params.pageCount)) {
    if (await params.stageOrg(params.organizeOps)) {
      params.onClearOrganize();
    }
  }
}
