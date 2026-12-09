import en from './en.json';
import vi from './vi.json';

export type Locale = 'vi' | 'en';
export type Messages = typeof vi;

const catalogs: Record<Locale, Messages> = { vi, en };

class I18nState {
  locale = $state<Locale>('vi');

  constructor() {
    if (typeof window !== 'undefined') {
      try {
        const stored = localStorage.getItem('zunpdf-locale');
        if (stored === 'vi' || stored === 'en') {
          this.locale = stored;
        }
      } catch {
        // Ignore blocked storage in sandboxed contexts.
      }
    }
  }

  get msg(): Messages {
    return catalogs[this.locale];
  }

  setLocale(next: Locale): void {
    this.locale = next;
    if (typeof document !== 'undefined') {
      document.documentElement.lang = next;
    }
    if (typeof window !== 'undefined') {
      try {
        localStorage.setItem('zunpdf-locale', next);
      } catch {
        // Ignore storage errors.
      }
    }
  }

  format(template: string, vars: Record<string, string | number>): string {
    return template.replace(/\{(\w+)\}/g, (_, key: string) => String(vars[key] ?? ''));
  }
}

export const i18n = new I18nState();
