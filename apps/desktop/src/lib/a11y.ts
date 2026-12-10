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
