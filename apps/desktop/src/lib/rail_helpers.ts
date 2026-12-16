import { IS_TAURI_BRIDGE } from './ipc';
import { exportStagedOrganize } from './ipc_edit';
import { pickSavePdfDialog } from './ipc_office';
import { extractAttachment } from './ipc_stage';
import type { DocumentTabState, PageOpSpec, TocEntry } from './types';

export interface TocRowView {
  idx: number;
  entry: TocEntry;
  hasChildren: boolean;
  isCollapsed: boolean;
}

export function computeVisibleTocRows(
  toc: TocEntry[],
  collapsed: Set<number>,
): TocRowView[] {
  const rows: TocRowView[] = [];
  let skipBelowLevel: number | null = null;
  for (let i = 0; i < toc.length; i += 1) {
    const entry = toc[i];
    if (skipBelowLevel !== null) {
      if (entry.level > skipBelowLevel) continue;
      skipBelowLevel = null;
    }
    const hasChildren = i + 1 < toc.length && toc[i + 1].level > entry.level;
    const isCollapsed = hasChildren && collapsed.has(i);
    rows.push({ idx: i, entry, hasChildren, isCollapsed });
    if (isCollapsed) skipBelowLevel = entry.level;
  }
  return rows;
}

export function buildSinglePageOrganizeOps(
  pageCount: number,
  targetPage: number,
  action: 'rotate-left' | 'rotate-right' | 'delete',
): PageOpSpec[] {
  const ops: PageOpSpec[] = [];
  for (let i = 0; i < pageCount; i += 1) {
    if (action === 'delete' && i === targetPage) continue;
    const rotate_delta =
      i === targetPage
        ? action === 'rotate-right'
          ? 90
          : action === 'rotate-left'
            ? 270
            : 0
        : 0;
    ops.push({ source_path: null, source_page_index: i, rotate_delta });
  }
  return ops;
}

export async function extractSinglePagePdf(
  doc: DocumentTabState,
  pageIdx: number,
): Promise<string | null> {
  const base = doc.title.replace(/\.pdf$/i, '');
  const out = await pickSavePdfDialog(`${base}-p${pageIdx + 1}.pdf`);
  if (!out) return null;
  await exportStagedOrganize(
    doc.docId,
    [{ source_path: null, source_page_index: pageIdx, rotate_delta: 0 }],
    out,
  );
  return out;
}

export async function extractDocAttachment(
  doc: DocumentTabState,
  index: number,
  name: string,
): Promise<boolean> {
  let outputPath: string | null = null;
  if (IS_TAURI_BRIDGE) {
    const { save } = await import('@tauri-apps/plugin-dialog');
    outputPath = await save({ defaultPath: name });
    if (!outputPath) return false;
  }
  const res = await extractAttachment({
    docId: doc.docId,
    path: doc.path,
    password: doc.password,
    index,
    name,
    outputPath,
  });
  if (!outputPath && res.bytesBase64 && typeof document !== 'undefined') {
    const bin = atob(res.bytesBase64);
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i += 1) bytes[i] = bin.charCodeAt(i);
    const blob = new Blob([bytes], { type: res.mimeType || 'application/octet-stream' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = res.name || name;
    a.click();
    URL.revokeObjectURL(url);
  }
  return true;
}

export function formatAttachmentSizeMb(sizeBytes: number | null): string {
  if (sizeBytes === null || sizeBytes < 0) return '';
  const mb = sizeBytes / (1024 * 1024);
  return `${mb < 0.01 ? mb.toFixed(4) : mb.toFixed(2)} MB`;
}
