# Search fuzzy title fallback (Issue #33 / F24)

Date: 2026-12-15
Scope: bounded typo fallback on issue titles after an empty ordinary search. ACL, existing filters, keyset paging and the 1000 ms statement timeout stay unchanged.

Follow-up 18 December 2026: [browser fixture readiness and healthy-path expectation](2026-12-18-palette-search-fixture.md) verifies fallback readiness in fixture preparation and updates the healthy browser expectation while keeping degraded coverage.

## Implementation

- Migration `0038_search_fuzzy_trgm.sql` installs trusted `pg_trgm` in the migration-owned `opentrack_trgm` schema under a database-wide advisory lock with fail-closed ownership/schema checks. PUBLIC access is revoked; serving runtime roles with `issues` access receive USAGE only (never CREATE). `opentrack_extensions` remains without runtime/worker USAGE or CREATE.
- Partial GIN index `issues_title_trgm` on `issues(title opentrack_trgm.gin_trgm_ops) WHERE deleted_at IS NULL`. It is rebuildable with `REINDEX INDEX issues_title_trgm;` or the same `DROP`/`CREATE INDEX` DDL.
- Rollback: `DROP INDEX issues_title_trgm; DROP SCHEMA opentrack_trgm CASCADE;`. Existing exact key and full-text search remains usable; the next search reports the degraded notice until the index is recreated.
- `store::fuzzy_search_ready` requires the extension in `opentrack_trgm`, runtime schema USAGE, and a valid/ready index in the current schema. Missing capability sets `fuzzy_degraded=true` with the short notice "Fuzzy title matching is unavailable. Exact keys and full-text search are still available." instead of an empty success.
- `App::search_in` runs the fallback only when ordinary search returns zero rows, the trimmed term is non-empty, and issue types were requested. It keeps the remaining statement timeout budget, lowers `pg_trgm.word_similarity_threshold` to 0.4 for the fallback, and uses the same workspace/deleted/archived/private-team membership ACL, team filter, structured filter pushdown and cursor binding. Projects never use fuzzy title matching.
- Missing schema/function/privilege errors during the fallback are caught as degraded with a warning log; timeout errors still return the existing unavailable error.

## Checks actually run

- `cargo test -p opentrack-app --test discovery_contract --locked`: 14 passed, 0 failed. Covers updated baseline, typo hit, no hit, project exclusion, filters/team filter, private-team ACL before/after grant, keyset paging, missing index, migration upgrade, index rollback degradation, and statement timeout.
- `cargo test -p opentrack-api --test discovery_contract --locked`: 1 passed, 0 failed.
- `cargo test -p opentrack-server --test schema_compatibility_contract --locked`: 5 passed, 0 failed.
- `cargo test -p opentrack-app --test cycles_races cycle_index_extension_does_not_expand_runtime_or_worker_authority --locked`: 1 passed, 0 failed.
- `cargo clippy -p opentrack-store -p opentrack-app --lib --locked -- -D warnings`: passed.
- `cargo fmt --all -- --check`: passed.
- Manual test-cluster round trip in a disposable database as migrator (all 38 migrations applied transactionally, then rolled back): up verified index, extension in `opentrack_trgm`, runtime USAGE true/CREATE false, `opentrack_extensions` USAGE/CREATE false, no PUBLIC grant; down verified index, extension and schema removed while `issues` remains; disposable database dropped.

## Deliberately excluded

- No frontend, DTO, config or operator CLI changes; the existing notice field carries the degraded message.
- No comment/body fuzzy matching, no semantic search, no release builds, Docker or Playwright matrix, and no full workspace test run beyond the targeted contracts above.
