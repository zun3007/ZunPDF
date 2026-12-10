/** Locate the `[data-card-uid]` under pointer coordinates during drag reordering. */
export function findCardUidUnderPointer(clientX: number, clientY: number): string | null {
  if (typeof document === 'undefined') return null;
  const hit = document.elementsFromPoint(clientX, clientY);
  for (const el of hit) {
    const card = (el as HTMLElement).closest?.('[data-card-uid]') as HTMLElement | null;
    if (card?.dataset.cardUid) {
      return card.dataset.cardUid;
    }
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
