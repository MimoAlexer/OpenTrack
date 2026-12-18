# Batch 1 review follow-up — 18 December 2026

Scope: address MimoAlexer's 17 December 2026 review on PR #179: the CSV preview stale-response race (inline comment 4961874516) and the request to register the three new CSV/diagnostics routes in the public API contract and regenerate the OpenAPI/TypeScript snapshots. No new product behavior was added.

## Implemented

- `web/src/issues/IssueExport.tsx`: preview and download operations now carry a workspace+view scope, a monotonically increasing request generation and a per-operation `AbortController`. Changing the workspace or view, unmounting, or starting another operation aborts the previous controller and advances the generation. Success, error and `finally` state updates only apply when the operation is still active (matching workspace+view scope, matching generation and an unaborted controller), so a stale response, rejection or `finally` cannot overwrite, clear or unlock the UI of a newer request. `downloadCsv` also receives the signal and re-checks active state before creating or clicking the download link. The preview is keyed to the full workspace+view scope.
- `web/src/issues/IssueExport.test.tsx`: added a deferred-response regression test where the view changes, request B resolves before stale request A, and A's later resolution leaves B's preview and idle button unchanged; request A's signal is asserted aborted. A second test changes the workspace and proves a stale rejection and stale `finally` do not show an error, clear B's busy state or prevent B's preview. The file now has 4 tests.
- Contract registration: registered `super::issue_query::preview`, `super::issue_query::export` and `super::management::diagnostics` in `crates/opentrack-api/src/contract.rs`, with distinct operation IDs `issue_export_preview`, `issue_export_csv` and `workspace_diagnostics`. Added the `#[utoipa::path]` annotation for `GET /api/v1/workspaces/{w}/diagnostics`, added `utoipa::ToSchema` derives to the diagnostics DTOs in `crates/opentrack-app/src/diagnostics.rs` (and the `opentrack-app` `utoipa` dependency plus its `Cargo.lock` edge), and added the unit test `contract::batch_one_contract_tests::csv_export_and_diagnostics_routes_are_in_the_public_contract`.
- Regenerated `docs/api/openapi.json` and `web/src/generated/api.d.ts` with `scripts/generate-contracts.sh`; the three paths, `IssueExportRequest`, `IssueExportPreview`, `IssueExportColumn`, `WorkspaceDiagnostics` and nested `Diagnostic*` schemas are present.
- Test hygiene: added `#[allow(dead_code)]` before `mod support;` in `crates/opentrack-api/tests/admin_diagnostics_contract.rs`, matching the other API contract tests, because clippy `--all-targets -D warnings` compiles each integration test binary separately and reported the shared harness method `lock_team` as unused.
- Updated `docs/review-guide.md` for the race handling, contract files, snapshot checks and manual race case, and annotated the original 15 December evidence files with a link to this follow-up.

## Checks run

| Check | Result |
| --- | --- |
| `npm --prefix web test -- src/issues/IssueExport.test.tsx` | Passed: 1 file, 4 passed (2 existing, 2 new race tests). |
| `npm --prefix web test` | Passed: 97 files, 1,194 passed. |
| `npm --prefix web run typecheck` | Passed (run after the final regenerated snapshots). |
| `npm --prefix web run build` | Passed (run after the final regenerated snapshots). |
| `cargo test -p opentrack-api --lib --locked` | Passed: 31 passed, 0 failed (includes the new contract unit test). |
| `cargo test -p opentrack-api --test issue_export_contract --locked -- --test-threads=1` | Passed: 5 passed, 0 failed against the PostgreSQL test database after `scripts/dev-db.sh migrate-test`. |
| `cargo test -p opentrack-api --test admin_diagnostics_contract --locked -- --test-threads=1` | Passed: 3 passed, 0 failed against the PostgreSQL test database. A first parallel run hit one transient `Unavailable` during fixture setup (`admin_diagnostics_contract.rs:53`); the single-threaded rerun passed all three tests. |
| `cargo clippy -p opentrack-api -p opentrack-app --all-targets --locked -- -D warnings` | Passed. The first run reported the missing `#[allow(dead_code)]` on the admin diagnostics harness module; fixed above. |
| `cargo fmt --all -- --check` | Passed. |
| `python3 scripts/test-workspace-boundaries.py` | Passed: 10 tests. |
| `python3 scripts/check-workspace-boundaries.py` | Passed. |
| `scripts/generate-contracts.sh --check` | Passed: committed OpenAPI and TypeScript contract match the Rust handlers and DTOs. |
| `git diff --check` | Passed. |

## Not run in this follow-up

- Full `scripts/check.sh` was not rerun (baseline full workspace run took about 30.6 minutes in this environment); hosted CI remains the full gate.
- Only the two affected API contract suites plus the API lib tests were run for Rust; the other Rust contract suites from the 15 December batch were not rerun because their behavior was not changed.
- Browser/Playwright, native desktop and Docker checks were not run locally.
