# Product Specification & OpenSpec Delta — ZunPDF
*Created: 2026-12-09 14:34 UTC*

## 1. Core Goal & Value Proposition
- **Primary Goal:** Deliver verified bounded-horizon increments
- **First 10-Second Experience:** User immediately sees one clear primary action without visual clutter.

## 2. OpenSpec Delta Scope (`ADDED` / `MODIFIED` / `UNTOUCHED`)
- [ADDED] Core feature implementation & unit/integration tests
- [MODIFIED] Primary entry/navigation integration
- [UNTOUCHED] Existing unrelated modules and configurations must remain 100% intact

## 3. Testable Acceptance Scenarios (`WHEN ... THEN ...`)
- [x] [REQ-01] WHEN user opens the primary screen -> THEN primary CTA and grouped controls render within 1 viewport with zero console/network errors (`verify_ui_pair.py`: `states=2, layout_errors=0, anti_slop=0, ux_blocking=0`)
- [x] [REQ-02] WHEN interactive toggles (Theme / Fullscreen / Modal) are clicked -> THEN active state label and reversible exit control update accurately (`AppearanceMenu.svelte`, `TopToolbar.svelte`, `UnsavedChangesModal.svelte`, `Design Critic CONVERGED`)

## 4. Open Clarifications (Max 3 — Resolve Before Coding)
- None (record `[NEEDS CLARIFICATION: question]` here if any domain invariant is open; must be resolved before shipping).

## 5. Audience, Density Budget & Zero Spec-Leak
- **Audience expertise:** _novice / mixed / expert_ (decides density: novices need progressive disclosure, experts benefit from dense, well-grouped data).
- **Density budget (heuristic, validate on the rendered screen):** visual groups per view: __ ; data points per card: __ ; simultaneous actions: __ (mirror in `.agents/ux-audit.json` → `max_actions_per_view`).
- **Zero Spec-Leak Copy:** internal IDs, algorithm/architecture names, and raw LaTeX never reach visible text. List this project's internal terms in `.agents/ux-audit.json` → `banned_terms` so `ux_copy_auditor.py` enforces them.
