# Design System Direction — ZunPDF ("Swiss Paper Craft")

- **Product Persona**: Everyday office desktop companion & CLI for contracts, invoices, scans, and architectural/PCCC CAD drawings (`vi.json` + `en.json`). Zero technical or PDF specification jargon in user-facing surfaces.
- **Typography**: `Be Vietnam Pro` (UI, headings, labels, body) + `IBM Plex Mono` (`tabular-nums` for page counters, zoom percentage, file sizes, print ranges, measurements).
- **Theme Modes**:
  1. `light` (Default — **Giấy Lưu Trữ**): Warm archival desk `#F5F3EE`, quiet top chrome `#FAF8F4`, crisp `#FFFFFF` paper sheet, ink `#1B1D1E`, muted ink `#5A6065`, subtle warm rule `#E6E2DA`, isolated primary Deep Teal CTA `#0F6E6E`.
  2. `sepia` (**Đọc Dịu Mắt**): Warm reading desk `#EFE7D6`, chrome `#F7F1E3`, soft paper `#FCF8EE`, ink `#2D261D`, muted `#6E6356`, warm seal accent `#8B5A2B`.
  3. `dark` (**Bàn Làm Việc Tối**): Matte dark desk `#141517`, chrome `#1B1D20`, true crisp paper `#FFFFFF` (or opt-in `nightPaperTint` eye-comfort paper inversion), ink `#F2F0EC`, muted `#A0A6AD`, high-contrast Deep Teal CTA `#2BA3A3`.
- **Layout Discipline (`1366×768`)**:
  - `36px` frameless `TabStrip` (Chrome-style closable tabs + persistent Home hub tab + OS window controls)
  - `44px` `TopToolbar` (5 Contextual Lenses: `Đọc` | `Sửa chữ` | `Ghi chú` | `Sắp xếp & Sửa` | `Điền & Ký`, visible `Tìm công cụ... Ctrl+K` pill, quick zoom, quick view-only rotate 90°, Split View, Print `Ctrl+P`, theme switcher)
  - `28px` `StatusBar` (`Riêng tư · Xử lý trên máy`, `Trang X / Y`, zoom `%`, tray status, update indicator)
  - Document canvas fills `>= 85%` of viewport (`1366×768`); collapsible `220px` `SideRail` defaults closed `< 1280px`.
- **120fps Motion & Accessibility**: GPU compositor `translate3d` / `scale` Crisp Swap (`60ms` debounced HiDPI RGBA IPC redraw), native `<dialog>` modals (`overscroll-behavior: contain`), Vietnamese IME-safe `Enter` handling (`isComposing || keyCode === 229`), `@media (prefers-reduced-motion: reduce)`.
