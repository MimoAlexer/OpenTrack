# Issue #44 admin diagnostics slice — 15 December 2026

Scope: read-only workspace diagnostics for workspace owners/admins. This increment adds the bounded diagnostics endpoint and a minimal settings view without operator actions or writes.

> Review follow-up (18 December 2026): MimoAlexer's review requested registering the new diagnostics route in the API contract and regenerating the committed snapshots. That change and its checks are recorded in `docs/evidence/2026-12-18-batch-1-review-fixes.md`. Statements below about contract exposure being excluded describe the original 15 December slice only.

## Implemented

- Added `GET /api/v1/workspaces/{w}/diagnostics` to the real router. Authorization uses the existing `App::scoped` workspace/session lookup (non-members get `404`, matching other workspace routes, and revoked sessions fail closed) plus the existing `lifecycle::manager` role check (`owner`/`admin`); other members get `403`.
- Response is a fixed, small DTO with seven status checks: database, migrations, visible issues, visible teams, active members, open job problems and recent job error markers. Each check carries `ok`, `attention` or `unavailable` plus a fixed safe detail string.
- Each probe uses its own short transaction with a 1000 ms statement timeout plus a 1000 ms async timeout and error mapping. A failed or timed-out probe is returned as an `unavailable` status line with safe detail and `null` data, while all other checks still run and the response stays `200`. Raw SQL errors are never returned.
- Migration diagnostics read `_sqlx_migrations` and reuse `store::schema_is_current`/`MIGRATOR` (current version, pending, failed, schema-current flag). Counts use the existing private-team visibility predicate, so a workspace admin who is not a member of a private team does not see that team or its issues. Member count is active workspace members only.
- Open problems group `blocked`, `dead_letter` and `retry_wait` jobs by kind/state/error code with occurrence count (limit 10). Recent error markers return at most 10 recent failed/blocked job entries. Markers contain only bounded kind/state/error-code labels and timestamps, no job IDs, requester IDs, user data or issue content.
- Version/build/profile/generated-at metadata is included. Build label is `source` unless compiled with `OPENTRACK_BUILD`; labels are length-bounded.
- Minimal web entry: a quiet read-only Diagnostics settings tab, visible only when the workspace role is `owner` or `admin`; non-admin direct URLs fall back to the workspace settings tab. The view lists status checks, metadata, counts, migration facts and marker tables, with refresh and existing error handling. CSS is local and undecorated.

## Checks run

| Check | Result |
| --- | --- |
| `cargo test -p opentrack-api --test admin_diagnostics_contract --locked` | Passed: 3 passed, 0 failed against real PostgreSQL roles and router (admin diagnostics, private-team count isolation, bounded markers, secret-free payloads; non-admin 403 and foreign workspace 404; revoked migration privilege reported as status line with remaining probes intact). |
| `npm --prefix web run typecheck` | Passed. |
| `npm --prefix web test -- src/settings/DiagnosticsSettings.test.tsx src/settings/Settings.test.tsx` | Passed: 2 files, 32 tests (3 new diagnostics tests + 29 existing settings tests). |
| `npm --prefix web run build` | Passed. |
| `cargo fmt --all -- --check` | Passed. |

## Deliberately excluded from this slice

- No writes, repair/retry/requeue controls, log file access, shell execution or operator credentials; diagnostics are read-only and use only the serving role.
- No secrets, credentials, session tokens, database URLs, raw SQL errors, emails, display names, issue content, private team names or other personal data in the response.
- No generated OpenAPI/TypeScript contract exposure for the new route yet; the generated large snapshots could not be updated through the available GitHub commit path. The minimal web view uses local response types. A follow-up should register the route in `contract.rs` and regenerate the snapshots together.
- No new database migration, no changes to jobs/worker behavior, no additional probe for external services, and no browser/Playwright visual run or Docker matrix. The minimal view was checked by component tests, typecheck and build only.
- No release builds; tests ran in the debug test profile. `cargo clean` was run after Rust checks.
