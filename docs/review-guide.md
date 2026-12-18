# Review guide — Batch 1 (#33, #36, #43, #44)

Branch: `feat/batch-1` in `NandoErniDev/OpenTrack` → `MimoAlexer/OpenTrack:main`.

Please do not merge this branch before you have reviewed it. Nothing in this branch requires new product behavior beyond the four bounded slices below; the goal is a careful review of correctness, security boundaries and scope.

## Suggested reading order

1. **Context and scope**
   - `docs/evidence/2026-12-15-batch-1-plan.md` — batch baseline, selected issues and constraints.
   - The four evidence files under `docs/evidence/2026-12-15-*.md` — what each slice claims, what was tested and what was left out. Treat these as claims to check, not as a substitute for reading the code.
2. **#33 Fuzzy search on issue titles**
   - `crates/opentrack-store/migrations/0038_search_fuzzy_trgm.sql` — installs `pg_trgm` in migration-owned `opentrack_trgm`, grants runtime USAGE only, creates the partial GIN title index. Check ownership/schema validation, fail-closed behaviour and rollback.
   - `crates/opentrack-store/src/discovery.rs` — `fuzzy_search_ready` and `build_fuzzy_titles`: same ACL, filters, cursor and ranking boundaries as ordinary search.
   - `crates/opentrack-app/src/discovery.rs` — `search_in`: fallback only after an empty ordinary search, remaining timeout budget, degraded notice and timeout error handling.
   - `crates/opentrack-app/tests/discovery_contract.rs` — fuzzy hit/miss, projects excluded, private-team ACL before/after grant, paging, missing-index degradation, upgrade and timeout. The missing-index/upgrade cases keep the genuinely unavailable-fallback coverage (`fuzzy_degraded: true` plus notice while exact search still works).
   - `scripts/browser_order_fixtures.py` — `fallback_ready_statement()` requires `pg_trgm` in `opentrack_trgm`, a valid/ready `issues_title_trgm` index in `public`, and runtime role `opentrack` USAGE without CREATE before browser fixture setup/mutations.
   - `web/e2e/palette-search.browser.ts` — healthy migrated-database path expects `fuzzy_degraded: false`, `notice: null` and no degraded notice while keeping the exact-result, literal-rendering, keyboard and persistence assertions; degraded UI rendering remains covered by `web/src/commands/palette-search.test.tsx`.
3. **#36 Discovery UX**
   - `web/src/discovery/SearchResults.tsx` — windowed rendering, fixed row height, overscan, bounded rendered rows, arrow/Home/End focus and retained focused row.
   - `web/src/discovery/Discovery.tsx` — request-keyed search state, previous results kept visible and dimmed while a new search loads, polite status text, cursor append and scroll reset only for a completed new query.
   - `web/src/discovery/discovery.css` — quiet pending styling (`.discovery-results.pending`).
   - `web/src/discovery/Discovery.results.test.tsx` — 2,000-hit bounded DOM, scrolling to far rows, dimmed pending state, empty state and keyboard flow.
4. **#43 CSV export**
   - `crates/opentrack-domain/src/issue_query.rs` — explicit ordered field mapping, RFC 4180 encoding and formula neutralization.
   - `crates/opentrack-store/src/issue_query.rs` — bounded id-only selection for preview/export and ACL-safe lookups.
   - `crates/opentrack-app/src/issue_query.rs` — export service and bounded request/limit behaviour.
   - `crates/opentrack-api/src/issue_query.rs` — `POST /api/v1/workspaces/{w}/issues/export/preview` and `POST /api/v1/workspaces/{w}/issues/export`; body-only parsing, CSRF/Origin and response headers.
   - `web/src/issues/IssueExport.tsx` — minimal preview/download trigger in the advanced-filter panel; cancels and ignores stale responses and side effects by workspace, view and active request generation.
   - `web/src/issues/IssueExport.test.tsx` — preview/download flow, hard limit, deferred-response race (B resolves before stale A) and stale rejection/finally after a workspace switch.
   - `crates/opentrack-api/src/contract.rs` — registers the CSV preview/export and admin diagnostics routes in the public OpenAPI paths with distinct operation IDs and a contract unit test.
   - `crates/opentrack-api/tests/issue_export_contract.rs` — mapping/quoting/formula, filters, private-team ACL, hard 1000-row limit and invalid/CSRF/URL transport cases.
5. **#44 Admin diagnostics**
   - `crates/opentrack-app/src/diagnostics.rs` — typed bounded payload with `utoipa::ToSchema` wire schemas, authorization check, seven independent probes, 1000 ms probe timeouts, safe failure status lines and redaction.
   - `crates/opentrack-api/src/management.rs` — `GET /api/v1/workspaces/{w}/diagnostics` handler, route and contract annotation (operation ID `workspace_diagnostics`).
   - `crates/opentrack-app/src/lib.rs` — existing `scoped` workspace/session lookup reused by diagnostics (no auth shortcut).
   - `crates/opentrack-api/tests/admin_diagnostics_contract.rs` — admin/owner access, non-admin 403, foreign workspace 404, private-team count isolation, bounded markers, no secrets and failed-probe status line.
   - `web/src/settings/DiagnosticsSettings.tsx` — read-only view, refresh and error handling.
   - `web/src/settings/SettingsScreen.tsx` — admin-only Diagnostics tab; other roles fall back to the workspace tab.
6. **Desktop parity (native contract)**
   - `desktop/src/protocol.rs` — exact native route matches for `GET /api/v1/workspaces/{w}/diagnostics` and `POST /api/v1/workspaces/{w}/issues/export/preview`; the parity test keeps its explicit raw-CSV exception and asserts that the generic JSON broker refuses all methods for `POST /api/v1/workspaces/{w}/issues/export`. Unit tests cover exact methods/paths, invalid IDs, the 1 MiB body-only preview budget and the explicit raw-CSV denial.
   - `desktop/src/transport.rs` and `desktop/src/exports.rs` — dedicated `issue_export_download` broker instead of the generic JSON broker: fixed POST route, validated JSON object body up to 1 MiB, native save dialog for `issues.csv`, bearer kept in Rust, HTTP 200 with `text/csv` and exact `Content-Length` up to 100 MiB, private streaming with length verification and no-replace atomic publication, connection-change cancellation, and 401 credential clearing.
   - `desktop/tests/native_boundary.rs` — loopback tests for the exact diagnostics/preview broker calls with native bearer, generic-broker refusal of raw CSV without network dispatch, native CSV download/save, chooser cancellation, invalid bodies, server refusals, 401 clearing and connection-change cancellation.
   - `web/src/desktop/bridge.ts` and `web/src/issues/IssueExport.tsx` — the shared interface calls the explicit `issue_export_download` command in the Tauri app and keeps fetch plus blob download in the browser; `web/src/desktop/attachments.test.ts` and `web/src/issues/IssueExport.test.tsx` cover the native command payload, stale result handling and the desktop branch.

## Run it locally

Requirements and setup are documented in `docs/RUNTIME_SETUP.md` (Linux, Bash, Python 3, pinned Rust, supported Node and PostgreSQL 18).

```sh
scripts/dev-db.sh setup   # once; creates the isolated local PostgreSQL cluster
scripts/dev.sh            # migrates, builds web/server and starts API + worker
```

Open `http://127.0.0.1:18970`. The one-time setup token is in `work/postgres/setup-token`; do not commit it or paste it into logs. If port 18970 is busy, set both `OPENTRACK_LISTEN` and `OPENTRACK_PUBLIC_URL` to another loopback port before running `scripts/dev.sh` (see `docs/RUNTIME_SETUP.md`).

## Run the tests

Full gate (the baseline full workspace run took about 30.6 minutes in the development container):

```sh
scripts/check.sh
```

Faster targeted suites used for this review preparation (real PostgreSQL test database is required):

```sh
scripts/dev-db.sh migrate-test
source "$(scripts/dev-db.sh env-path)"
export OPENTRACK_DATABASE_URL="$OPENTRACK_TEST_DATABASE_URL"
export OPENTRACK_MIGRATION_DATABASE_URL="$OPENTRACK_TEST_MIGRATION_DATABASE_URL"
export OPENTRACK_OPERATOR_DATABASE_URL="$OPENTRACK_TEST_OPERATOR_DATABASE_URL"
export OPENTRACK_WORKER_DATABASE_URL="$OPENTRACK_TEST_WORKER_DATABASE_URL"
export OPENTRACK_ENVIRONMENT=test

cargo fmt --all -- --check
cargo test -p opentrack-api --lib --locked
cargo clippy -p opentrack-api -p opentrack-app --all-targets --locked -- -D warnings
cargo test -p opentrack-domain export --locked
cargo test -p opentrack-store --lib --locked
cargo test -p opentrack-api --test admin_diagnostics_contract --test issue_export_contract --test issue_query_contract --test discovery_contract --locked
cargo test -p opentrack-app --test discovery_contract --locked
cargo test -p opentrack-server --test schema_compatibility_contract --locked
cargo test -p opentrack-app --test cycles_races cycle_index_extension_does_not_expand_runtime_or_worker_authority --locked

# Native desktop core gate (requires libglib2.0-dev, pkg-config, Rust 1.98.1)
desktop/scripts/check.sh --core

npm --prefix web test
npm --prefix web run typecheck
npm --prefix web run build
npm --prefix scripts/contracts ci --no-audit --no-fund
scripts/generate-contracts.sh --check
```

All test suites must use `_test` databases; the contract harnesses create and drop isolated schemas. Do not point them at development data.

## Manual checks

Use a disposable workspace or the local development data. Do not merge before reviewing.

### 1. Search with many hits and keyboard

1. Create enough issues in a disposable workspace for the result list to need scrolling (the automated UX test seeds 2,000 hits; a few hundred or more is enough to see windowing).
2. On the Issues page, open the advanced filters/saved-search area and use **Search issues and projects**. Search for a term that matches many issues.
3. Scroll to the middle and bottom. Only the visible window plus a small overscan is in the DOM; the list does not render every hit at once. In DevTools, the number of result `li` rows should stay small while the scrollbar still represents the full result count.
4. Put focus on a result link and press `ArrowDown`, `ArrowUp`, `Home` and `End`. Focus moves and scrolls to the target row. Scroll away from the focused row: it stays mounted, and focus is not lost. `Enter` opens the focused result.
5. Typo check for #33: if an ordinary search has no hits, a near title (for example `nebla` for `nebula`) can still return a fuzzy title match. Exact keys and full-text hits still come first; projects and mixed searches do not use fuzzy titles.

### 2. Dimmed results while loading

1. In browser DevTools, slow the network (for example Slow 3G) or otherwise delay the search request.
2. Change the search text to start a new query. Keep the previous result list visible but dimmed; the region has `aria-busy="true"`, a polite `Searching…` status is shown, and the scroll position does not jump.
3. When the response arrives, the new results replace the old ones and the list resets to the top for the new query.
4. A first search with no previous results shows `Searching…`, not an empty state. A query with no matches shows: `No matching work for “term”. Try another word or a current issue key.`
5. Press **More search results** on a paginated result. Existing rows stay and the next page appends without jumping to the top; pending pages also keep the dimmed state.

### 3. CSV export: formula cells and the 1000-row limit

1. Create issues with titles that start with spreadsheet formula characters, for example `=1+1`, `+SUM(A1:A2)`, `-2+3` and `@cmd` (also useful: a title containing commas, quotes and a line break).
2. Open the advanced filters on the Issues page and press **Export CSV** to see the preview, then **Download CSV**.
3. Inspect the file: UTF-8 without BOM, CRLF records, stable header, proper CSV quoting/doubled quotes, and an apostrophe prefix on cells whose first character is `=`, `+`, `-`, `@`, tab or carriage return. A result with no matching issues gives a header-only CSV.
4. A workspace member must not see private-team issues they cannot access in the export or preview (private-team ACL applies to export and hidden status/team lookups).
5. For the over-limit case, seed more than 1,000 matching issues in a disposable workspace (the automated `issue_export_contract` suite seeds this case) and run **Export CSV**. The preview must show `More than 1000 issues match. Narrow the filters before exporting.` and must not offer a download; the API refuses over-limit exports with `422 validation_failed` and returns no row data.
6. With network throttling, start **Export CSV** for one filter, change a filter so the old preview is cleared, and start **Export CSV** again. When both responses finish (new before old), the newer preview must stay visible; a late old response, error or busy reset must not overwrite or clear it.
7. Desktop check for the CSV export: run the app in the Tauri window (`isTauri()` is true), open the advanced filters, press **Export CSV** (the preview uses the exact JSON broker route), then **Download CSV**. A native save dialog opens for `issues.csv`; cancelling saves nothing, confirming writes the CSV atomically without overwriting an existing file, and a server refusal or connection change shows a safe error without leaving a partial file. In a normal browser tab the same buttons still use the existing fetch plus blob download.

### 4. Diagnostics as admin and as a normal user

1. As a workspace `owner` or `admin`, open Settings → **Diagnostics**. Check version/build/profile/generated time, seven status lines (`database`, `migrations`, `issues`, `teams`, `members`, `open_problems`, `recent_errors`), visible counts, migration facts and marker tables. **Refresh** should re-run the read-only request.
2. Confirm the payload contains no emails, passwords, session values, database URLs, raw SQL errors, issue titles, private-team names or job/requester IDs.
3. A workspace admin who is not a member of a private team must not see that team or its issues in the counts.
4. Sign in as a normal `member` or `viewer`: the Diagnostics tab is not shown. Opening `/w/<workspaceId>/settings/diagnostics` directly falls back to workspace settings. Calling `GET /api/v1/workspaces/<workspaceId>/diagnostics` as that user returns `403`.
5. Calling the diagnostics endpoint for a workspace you do not belong to returns `404`. In the automated contract test, revoking read access to `_sqlx_migrations` makes only the migrations probe show `unavailable`; other checks and counts still return with HTTP 200.

## What you can ignore

- `web/dist/`, `node_modules/`, `target/` and `work/` are local build/runtime artifacts, not review code.
- The generated API snapshots `docs/api/openapi.json` and `web/src/generated/api.d.ts` now include the CSV export and diagnostics routes. Do not hand-review the large generated diff; verify the three new paths, `IssueExportRequest`, `IssueExportPreview`, `IssueExportColumn`, `WorkspaceDiagnostics` and the nested `Diagnostic*` schemas, and the distinct operation IDs (`issue_export_preview`, `issue_export_csv`, `workspace_diagnostics`). `scripts/generate-contracts.sh --check` must pass.
- `scripts/` and existing unrelated tests are not part of this branch; focus on the files listed above.
- In commit history, `6135af9` only restores one unchanged chain in `crates/opentrack-app/src/lib.rs` after a split-commit transcription mistake.
   - Browser/Playwright, rendered native desktop UI and Docker checks were not run locally in this environment; hosted CI or your local browser check owns those. `desktop/scripts/check.sh --core` was run for the desktop protocol/broker tests and is recorded in `docs/evidence/2026-12-18-desktop-native-routes.md`. A full `scripts/check.sh` run is recommended before merge, but the targeted suites above cover the changed areas.
