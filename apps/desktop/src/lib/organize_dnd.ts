import type { PageOpSpec } from './types';

export interface OrganizeCard {
  uid: string;
  sourcePath: string | null;
  sourceDocId: number;
  sourcePageIndex: number;
  rotateDelta: number;
  deleted: boolean;
  label: string;
}

const tabCardDrafts = new Map<string, { key: string; cards: OrganizeCard[] }>();

export function saveTabOrganizeCards(tabId: string, key: string, cards: OrganizeCard[]): void {
  tabCardDrafts.set(tabId, { key, cards: cards.map((c) => ({ ...c })) });
}

export function loadTabOrganizeCards(tabId: string, key: string): OrganizeCard[] | null {
  const entry = tabCardDrafts.get(tabId);
  if (!entry || entry.key !== key) return null;
  return entry.cards.map((c) => ({ ...c }));
}

export function clearTabOrganizeCards(tabId: string): void {
  tabCardDrafts.delete(tabId);
}

export function buildInitialOrganizeCards(docId: number, pageCount: number, pageLabel: string): OrganizeCard[] {
  return Array.from({ length: pageCount }, (_, idx) => ({
    uid: `base-${docId}-${idx}`,
    sourcePath: null,
    sourceDocId: docId,
    sourcePageIndex: idx,
    rotateDelta: 0,
    deleted: false,
    label: `${pageLabel} ${idx + 1}`,
  }));
}

export function organizeCardsToOps(cards: readonly OrganizeCard[]): PageOpSpec[] {
  return cards
    .filter((it) => !it.deleted)
    .map((it) => ({ source_path: it.sourcePath, source_page_index: it.sourcePageIndex, rotate_delta: it.rotateDelta }));
}

/** Locate the `[data-card-uid]` under pointer coordinates during drag reordering. */
export function findCardUidUnderPointer(clientX: number, clientY: number): string | null {
  if (typeof document === 'undefined') return null;
  const hit = document.elementsFromPoint(clientX, clientY);
  for (const el of hit) {
    const card = (el as HTMLElement).closest?.('[data-card-uid]') as HTMLElement | null;
    if (card?.dataset.cardUid) return card.dataset.cardUid;
  }
  return null;
}

/** Reorder an immutable card array so `fromUid` moves to the slot of `toUid`. */
export function reorderListByUid<T extends { uid: string }>(
  list: readonly T[],
  fromUid: string,
  toUid: string,
): T[] {
  if (fromUid === toUid) return [...list];
  const from = list.findIndex((it) => it.uid === fromUid);
  const to = list.findIndex((it) => it.uid === toUid);
  if (from < 0 || to < 0 || from === to) return [...list];
  const copy = [...list];
  const [picked] = copy.splice(from, 1);
  copy.splice(to, 0, picked);
  return copy;
}

/** Move either a single card or all selected cards together to `toUid`'s position. */
export function reorderSelectionByUid<T extends { uid: string }>(
  list: readonly T[],
  selectedUids: ReadonlySet<string>,
  fromUid: string,
  toUid: string,
): T[] {
  if (!selectedUids.has(fromUid) || selectedUids.size <= 1) return reorderListByUid(list, fromUid, toUid);
  if (selectedUids.has(toUid)) return [...list];
  const fromIdx = list.findIndex((it) => it.uid === fromUid);
  const toIdx = list.findIndex((it) => it.uid === toUid);
  if (fromIdx < 0 || toIdx < 0) return [...list];
  const movingDown = fromIdx < toIdx;
  const moved = list.filter((it) => selectedUids.has(it.uid));
  const rest = list.filter((it) => !selectedUids.has(it.uid));
  const targetIdx = rest.findIndex((it) => it.uid === toUid);
  if (targetIdx < 0) return [...list];
  rest.splice(movingDown ? targetIdx + 1 : targetIdx, 0, ...moved);
  return rest;
}

/** Compute inclusive range selection between `anchorUid` and `targetUid`. */
export function selectCardRange<T extends { uid: string }>(
  list: readonly T[],
  anchorUid: string | null,
  targetUid: string,
  prev: ReadonlySet<string>,
): Set<string> {
  if (!anchorUid) return new Set([...prev, targetUid]);
  const a = list.findIndex((it) => it.uid === anchorUid);
  const b = list.findIndex((it) => it.uid === targetUid);
  if (a < 0 || b < 0) return new Set([...prev, targetUid]);
  const lo = Math.min(a, b);
  const hi = Math.max(a, b);
  const next = new Set(prev);
  for (let i = lo; i <= hi; i += 1) next.add(list[i].uid);
  return next;
}

export function nextSelectionAfterClick(
  list: readonly OrganizeCard[],
  current: ReadonlySet<string>,
  anchorUid: string | null,
  uid: string,
  shiftKey: boolean,
  multiKey: boolean,
): Set<string> {
  if (shiftKey) return selectCardRange(list, anchorUid, uid, current);
  if (multiKey) {
    const next = new Set(current);
    if (next.has(uid)) next.delete(uid); else next.add(uid);
    return next;
  }
  return current.size === 1 && current.has(uid) ? new Set() : new Set([uid]);
}
