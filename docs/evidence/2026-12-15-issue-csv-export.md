# Issue #43 CSV export slice — 15 December 2026

Scope: first bounded CSV export slice for issue #43 / F28-A4. This increment advances transfer formats without claiming the complete F28/M08-T01 acceptance criteria.

> Review follow-up (18 December 2026): MimoAlexer's review requested registering the new CSV routes in the API contract, regenerating the committed snapshots and fixing the CSV preview stale-response race. Those changes and their checks are recorded in `docs/evidence/2026-12-18-batch-1-review-fixes.md`. Statements below about snapshots being excluded describe the original 15 December slice only.

## Implemented

- Added `POST /api/v1/workspaces/{w}/issues/export/preview` and `POST /api/v1/workspaces/{w}/issues/export` to the real router. The generated public OpenAPI/TypeScript contract snapshots are not changed in this increment because the large generated snapshots could not be updated through the available GitHub commit path; exposing the new routes in the generated contract is noted for the next slice.
- Export requests use the existing structured issue query language (`filter`, `sort`, `team_id`, `q`, `archived`, `timezone`) with body-only parsing; URL query parameters are rejected and browser calls require Origin and CSRF.
- Explicit ordered field mapping with a stable header: `id`, `key`, `team`, `title`, `description`, `status`, `priority`, `assignee`, `labels`, `estimate`, `due_date`, `created_at`, `updated_at`. Requests may choose a subset/order; empty, duplicate or unknown columns fail closed. Defaults to the complete stable mapping.
- Preview returns the capped row count, hard limit, overflow flag, selected columns and resolved headers. It uses a bounded id-only projection so issue bodies are not loaded just to count matches.
- Export returns UTF-8 CSV without a BOM, CRLF records per RFC 4180, comma/quote/line-break quoting with doubled quotes, and `Content-Disposition: attachment; filename="issues.csv"`. Empty results return a header-only document.
- Formula neutralization prefixes an apostrophe to any cell whose first character is `=`, `+`, `-`, `@`, tab or CR, before CSV quoting.
- ACL and filters use the same authorized transaction, target validation and private-team visibility predicate as issue queries. Status and team lookups are also ACL-scoped, so hidden private-team names/keys cannot leak through columns.
- Hard limit is 1000 rows. Preview reports `exceeds_limit` and capped count; export refuses over-limit requests with a clear `422 validation_failed` message without returning row data.
- Minimal web trigger in the advanced-filter panel: calls preview for the current applied structured or flat-derived view (without layout/paging fields) and offers a CSV download only for non-overflow results with matches. Desktop native download transport and mapping/column-picker UI are not included.

## Checks run

| Check | Result |
| --- | --- |
| `cargo test -p opentrack-domain export --locked` | Passed: 4 passed, 0 failed (mapping/header, RFC 4180 quoting, formula neutralization, request validation). |
| `cargo test -p opentrack-api --test issue_export_contract --locked` | Passed: 5 passed, 0 failed against real PostgreSQL roles and router (mapping/quoting/formula, filters + empty result, private-team ACL/hidden targets, over-limit refusal, invalid/CSRF/URL transport). |
| `cargo test -p opentrack-api --test issue_query_contract --locked` | Passed: 9 passed, 0 failed (regression after the bounded query-store refactor). |
| `cargo test -p opentrack-store --lib --locked` | Passed: 13 passed, 0 failed (unit/calendar query tests after the store refactor). |
| `npm --prefix web run typecheck` | Passed. |
| `npm --prefix web test -- src/issues/IssueExport.test.tsx src/filters/FilterBuilder.test.tsx src/filters/IssueFilters.test.tsx` | Passed: 3 files, 27 tests (2 new export trigger tests + 25 existing filter/issue-list tests). |
| `npm --prefix web run build` | Passed. |
| `scripts/generate-contracts.sh --check` | Passed; the unchanged committed OpenAPI and generated TypeScript still match the registered public handlers/DTOs. |
| `cargo fmt --all -- --check` | Passed. |

## Deliberately excluded from this slice

- No `transfer_jobs`/`import_objects` persistence, resumable/snapshot export jobs, status/report/download-job lifecycle, or 30-minute snapshot retention.
- No native manifest/attachment blobs, no CSV import or field-upload wizard, no dry-run mapping UI.
- No additional export capability/role setting; export visibility is current workspace/team ACL plus the caller's member role.
- No generated OpenAPI/TypeScript contract exposure for the new routes yet; the minimal web trigger uses local request types. Follow-up should register the routes in `contract.rs` and regenerate the committed snapshots together.
- No browser/Playwright visual run or Docker matrix; the minimal web trigger was checked by component tests, typecheck and build only.
- F28-A1 through F28-A4 and M08-T01 remain broader than this increment; no migration was added.
