import { i18n } from '../i18n/index.svelte';
import { renderPageBitmap } from './ipc';

export interface PageCanvasParams {
  docId: number;
  pageIndex: number;
  dpi: number;
  version: number;
  rotation: number;
  priority?: number;
}

function sameParams(a: PageCanvasParams, b: PageCanvasParams): boolean {
  return (
    a.docId === b.docId &&
    a.pageIndex === b.pageIndex &&
    a.dpi === b.dpi &&
    a.version === b.version &&
    a.rotation === b.rotation &&
    (a.priority ?? 2) === (b.priority ?? 2)
  );
}

export function pageCanvasAction(canvas: HTMLCanvasElement, params: PageCanvasParams) {
  let activeBitmap: ImageBitmap | null = null;
  let canceled = false;
  let seq = 0;
  let lastParams: PageCanvasParams = { ...params };

  async function paint(p: PageCanvasParams): Promise<void> {
    const token = ++seq;
    try {
      const frame = await renderPageBitmap(p.docId, p.pageIndex, p.dpi, p.priority ?? 2);
      if (canceled || token !== seq) {
        frame.bitmap.close();
        return;
      }
      const swap = p.rotation === 90 || p.rotation === 270;
      canvas.width = swap ? frame.height : frame.width;
      canvas.height = swap ? frame.width : frame.height;
      const ctx = canvas.getContext('2d');
      if (ctx) {
        ctx.imageSmoothingEnabled = true;
        ctx.imageSmoothingQuality = 'high';
        ctx.save();
        if (p.rotation === 90) {
          ctx.translate(canvas.width, 0);
          ctx.rotate(Math.PI / 2);
        } else if (p.rotation === 180) {
          ctx.translate(canvas.width, canvas.height);
          ctx.rotate(Math.PI);
        } else if (p.rotation === 270) {
          ctx.translate(0, canvas.height);
          ctx.rotate(-Math.PI / 2);
        }
        ctx.drawImage(frame.bitmap, 0, 0);
        ctx.restore();
      }
      activeBitmap?.close();
      activeBitmap = frame.bitmap;
    } catch (err) {
      if (canceled || token !== seq) return;
      console.error('[ZunPDF] Page render failed:', p.pageIndex, err);
      canvas.width = Math.max(canvas.width || 480, 480);
      canvas.height = Math.max(canvas.height || 240, 240);
      const ctx = canvas.getContext('2d');
      if (ctx) {
        ctx.fillStyle = '#fef2f2';
        ctx.fillRect(0, 0, canvas.width, canvas.height);
        ctx.fillStyle = '#991b1b';
        ctx.font = '600 13px sans-serif';
        ctx.textAlign = 'center';
        ctx.fillText(
          i18n.format(i18n.msg.renderErrorPage, { page: p.pageIndex + 1 }),
          canvas.width / 2,
          canvas.height / 2,
        );
      }
    }
  }

  void paint(params);
  return {
    update(next: PageCanvasParams) {
      if (sameParams(lastParams, next)) return;
      lastParams = { ...next };
      void paint(next);
    },
    destroy() {
      canceled = true;
      seq += 1;
      activeBitmap?.close();
    },
  };
}
