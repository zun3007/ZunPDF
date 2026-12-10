export interface ModalDialogOptions {
  open: boolean;
  onClose?: () => void;
}

const FOCUSABLE_SELECTOR = [
  'a[href]',
  'button:not([disabled])',
  'input:not([disabled]):not([type="hidden"])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  '[tabindex]:not([tabindex="-1"])',
].join(',');

function getFocusable(container: HTMLElement): HTMLElement[] {
  return Array.from(container.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)).filter(
    (el) => el.offsetParent !== null || el === document.activeElement,
  );
}

/** Accessible focus trap, initial focus, Escape dismiss, and focus restoration for dialogs/overlays. */
export function modalDialog(node: HTMLElement, options: ModalDialogOptions = { open: true }) {
  let active = options.open;
  let onClose = options.onClose;
  let opener: HTMLElement | null = null;

  function activate(): void {
    opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    if (!node.hasAttribute('aria-modal')) {
      node.setAttribute('aria-modal', 'true');
    }
    if (!node.hasAttribute('tabindex')) {
      node.setAttribute('tabindex', '-1');
    }
    queueMicrotask(() => {
      if (!active) return;
      const current = document.activeElement;
      if (!node.contains(current) || current === node) {
        const items = getFocusable(node);
        const first = items[0] ?? node;
        first.focus({ preventScroll: true });
      }
    });
  }

  function restoreFocus(): void {
    const target = opener;
    opener = null;
    if (target && target.isConnected) {
      queueMicrotask(() => target.focus({ preventScroll: true }));
    }
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (!active) return;
    if (event.key === 'Escape') {
      if (node.tagName === 'DIALOG') return;
      event.preventDefault();
      event.stopPropagation();
      onClose?.();
      return;
    }
    if (event.key !== 'Tab') return;
    const items = getFocusable(node);
    if (items.length === 0) {
      event.preventDefault();
      node.focus({ preventScroll: true });
      return;
    }
    const first = items[0];
    const last = items[items.length - 1];
    const current = document.activeElement;
    if (event.shiftKey && (current === first || !node.contains(current))) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && (current === last || !node.contains(current))) {
      event.preventDefault();
      first.focus();
    }
  }

  node.addEventListener('keydown', handleKeydown);
  if (active) {
    activate();
  }

  return {
    update(next: ModalDialogOptions) {
      onClose = next.onClose;
      if (next.open && !active) {
        active = true;
        activate();
      } else if (!next.open && active) {
        active = false;
        restoreFocus();
      }
    },
    destroy() {
      node.removeEventListener('keydown', handleKeydown);
      if (active) {
        active = false;
        restoreFocus();
      }
    },
  };
}

export interface RovingTabsOptions {
  orientation?: 'horizontal' | 'vertical';
  itemSelector?: string;
}

/** WAI-ARIA roving tabindex/arrow navigation across `[role="tab"]`, explicit items, or toolbar buttons. */
export function rovingTabs(node: HTMLElement, options: RovingTabsOptions = {}) {
  let orientation = options.orientation ?? 'horizontal';
  let itemSelector = options.itemSelector;

  function handleKeydown(event: KeyboardEvent): void {
    const prevKey = orientation === 'vertical' ? 'ArrowUp' : 'ArrowLeft';
    const nextKey = orientation === 'vertical' ? 'ArrowDown' : 'ArrowRight';
    if (![prevKey, nextKey, 'Home', 'End'].includes(event.key)) return;

    const selector =
      itemSelector ??
      (node.querySelector('[role="tab"]')
        ? '[role="tab"]:not([disabled])'
        : 'button:not([disabled])');
    const tabs = Array.from(node.querySelectorAll<HTMLElement>(selector)).filter(
      (el) => el.offsetParent !== null,
    );
    if (tabs.length < 2) return;

    const currentIdx = tabs.findIndex(
      (el) => el === document.activeElement || el.contains(document.activeElement),
    );
    if (currentIdx < 0) return;

    event.preventDefault();
    let targetIdx = currentIdx;
    if (event.key === nextKey) targetIdx = (currentIdx + 1) % tabs.length;
    else if (event.key === prevKey) targetIdx = (currentIdx - 1 + tabs.length) % tabs.length;
    else if (event.key === 'Home') targetIdx = 0;
    else if (event.key === 'End') targetIdx = tabs.length - 1;

    for (let i = 0; i < tabs.length; i++) {
      tabs[i].setAttribute('tabindex', i === targetIdx ? '0' : '-1');
    }
    tabs[targetIdx]?.focus();
  }

  node.addEventListener('keydown', handleKeydown);
  return {
    update(next: RovingTabsOptions = {}) {
      orientation = next.orientation ?? 'horizontal';
      itemSelector = next.itemSelector;
    },
    destroy() {
      node.removeEventListener('keydown', handleKeydown);
    },
  };
}

export interface MenuPopoverOptions {
  onClose: () => void;
}

/** WAI-ARIA Menu Button popover: focuses first menuitem on open, ArrowUp/Down/Home/End roving, Escape focus-restore, Tab & outside-click dismiss. */
export function menuPopover(node: HTMLElement, options: MenuPopoverOptions) {
  let onClose = options.onClose;
  const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;

  function getItems(): HTMLElement[] {
    return Array.from(
      node.querySelectorAll<HTMLElement>('[role="menuitem"]:not([disabled])'),
    ).filter((el) => el.offsetParent !== null);
  }

  function focusAt(items: HTMLElement[], idx: number): void {
    for (let i = 0; i < items.length; i++) {
      items[i].setAttribute('tabindex', i === idx ? '0' : '-1');
    }
    items[idx]?.focus({ preventScroll: true });
  }

  queueMicrotask(() => {
    if (!node.isConnected) return;
    const items = getItems();
    if (items.length > 0) focusAt(items, 0);
  });

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      onClose();
      if (opener && opener.isConnected) {
        queueMicrotask(() => opener.focus({ preventScroll: true }));
      }
      return;
    }
    if (event.key === 'Tab') {
      onClose();
      return;
    }
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return;
    const items = getItems();
    if (items.length === 0) return;
    event.preventDefault();
    const cur = items.findIndex((el) => el === document.activeElement || el.contains(document.activeElement));
    const next =
      event.key === 'Home'
        ? 0
        : event.key === 'End'
          ? items.length - 1
          : event.key === 'ArrowDown'
            ? (cur < 0 ? 0 : (cur + 1) % items.length)
            : (cur <= 0 ? items.length - 1 : cur - 1);
    focusAt(items, next);
  }

  function handleWindowPointerDown(event: PointerEvent): void {
    const target = event.target;
    if (!(target instanceof Node)) return;
    if (node.contains(target) || (opener && opener.contains(target))) return;
    onClose();
  }

  node.addEventListener('keydown', handleKeydown);
  window.addEventListener('pointerdown', handleWindowPointerDown);

  return {
    update(next: MenuPopoverOptions) {
      onClose = next.onClose;
    },
    destroy() {
      node.removeEventListener('keydown', handleKeydown);
      window.removeEventListener('pointerdown', handleWindowPointerDown);
    },
  };
}
