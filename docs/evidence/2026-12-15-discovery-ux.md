# Discovery UX windowed results (Issue #36 / M06-T05)

Date: 2026-12-15
Scope: frontend-only increment for the Discovery full-text result list. Sidebar Favorites remain excluded because draft PR #177 owns that surface.

## Implementation

- `web/src/discovery/SearchResults.tsx` renders only the visible window plus four overscan rows from a bounded scroll viewport (`max-height: min(480px, 60vh)`). Fixed 112 px rows are positioned in a full-height track with inline `top`/`height`; the rendered subset stays bounded (15 or fewer `li` rows including a retained focused row) for lists with thousands of hits. Logical list order is preserved with `aria-setsize`/`aria-posinset` on each rendered `li`, and the list keeps the existing `<ul>`/link markup, labels and `aria-busy`.
- The focused row is always mounted even when scrolled out of the window, so focus is not lost. `ArrowDown`, `ArrowUp`, `Home` and `End` move real focus between result links, scroll the target into view and update the window; modifier keys, composition, IME and `AltGraph` events are ignored. Enter continues to activate the focused link normally.
- `Discovery.tsx` now keys search pages and errors by the request key (authority, base, snapshot, term, kind, CSRF token, retry and refresh). A new query immediately keeps the previous results visible and dimmed (`.discovery-results.pending` and `aria-busy="true"`) instead of clearing them first, with a persistent polite status live region: `Searching…` while pending and `No matching work for “term”. Try another word or a current issue key.` when a query is empty. A first search without previous results shows the same pending status without a premature empty state; errors keep the existing error banner and retry path.
- The viewport remains mounted while a query is pending, so `scrollTop` does not jump. A completed new-query response resets the list to the top. `More search results` keeps the existing cursor request and appends pages without resetting the list; pending cursor pages reuse the dimmed state.
- Existing keyboard shortcuts, link selection, filters, saved definitions, denial/ACL fences and CommandPalette behavior are unchanged. No dependency, migration, wire DTO or backend change was made.

## Executed checks

- `npm --prefix web test -- src/discovery/Discovery.test.tsx src/discovery/Discovery.review.test.tsx src/discovery/Discovery.results.test.tsx`: 3 files, 47 tests passed. The 7 new tests cover bounded DOM and logical list metadata for 2,000 hits; scrolling to rows 1500 and 1999 with bounded DOM and preserved scroll position; dimmed previous results, `Searching…` status and preserved scroll position during pending with replacement when resolved; query-specific empty state; first-search loading state; Arrow/Home/End focus movement across the windowed list with focused-row retention; and cursor append preserving scroll position and `More search results` state.
- `npm --prefix web test`: 95 files, 1187 tests passed.
- `npm --prefix web run typecheck`: passed (both TypeScript targets).
- `npm --prefix web run build`: passed, including the CSS cascade-layer check.

## Deliberately excluded

- No sidebar Favorites work (draft PR #177 covers it).
- No changes to CommandPalette (still bounded to 20 results with its existing keyboard/selection behavior), issue list/board rendering, backend, migrations, DTOs or native shell.
- No Playwright/browser matrix, native GUI or manual assistive-technology qualification was run locally; hosted CI owns browser jobs. Window rows clamp the title to one line and the snippet to three lines visually, while the full text remains in the DOM and accessible names.
