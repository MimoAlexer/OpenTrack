# Palette browser fixture readiness and healthy-path expectation — 18 December 2026

Scope: address MimoAlexer's 18 December 2026 07:15 UTC comment on PR #179 at `90b7675`. The AMD64 browser acceptance run passed 324/327 checks; `web/e2e/palette-search.browser.ts` failed in Chromium, Firefox and WebKit because it still expected `fuzzy_degraded: true` and a warning after a successful exact search. Migration `0038_search_fuzzy_trgm.sql` now makes fuzzy title fallback ready in the migrated fixture database, so that healthy-path expectation was stale. No server API contract changed in this follow-up.

## Implemented

- `scripts/browser_order_fixtures.py`: added `fallback_ready_statement()` and a required readiness check in `prepare()` before `/api/v1/setup` and all fixture mutations. The statement mirrors `store::fuzzy_search_ready`: `pg_trgm` is installed in `opentrack_trgm`, `issues_title_trgm` exists as a valid and ready index in `public`, and runtime role `opentrack` has `USAGE` but not `CREATE` on `opentrack_trgm`. If any condition is false, fixture preparation fails with `Browser fixture fuzzy title fallback is not ready` before authenticating or seeding data.
- `web/e2e/palette-search.browser.ts`: updated the healthy path to assert `hits.fuzzy_degraded === false`, `hits.notice === null`, no `.command-scope` degraded notice and no `Fuzzy title matching is unavailable` text in the palette. The exact-result set, literal-safe title/snippet rendering, keyboard navigation, project reload, request-shape and no-mutation assertions are unchanged.
- `web/src/commands/palette-search.test.tsx`: the healthy full-text unit test now also asserts that no `.command-scope` degraded notice is rendered. The existing degraded-path test remains: `fuzzy_degraded: true` with the server notice still announces the warning and keeps exact results.
- `scripts/test-browser-acceptance.py`: updated fixture-preparation harness expectations for the new readiness query and added `test_fixture_requires_ready_fuzzy_search_fallback_before_setup`, which proves `prepare()` fails before setup and mutations when readiness returns false.
- Degraded fallback coverage remains in `crates/opentrack-app/tests/discovery_contract.rs::search_fuzzy_fallback_degrades_without_index_and_after_upgrade`: with the migration absent or after `DROP INDEX issues_title_trgm`, a genuinely unavailable fallback returns `fuzzy_degraded: true` with the short notice while exact key search stays available.
- `docs/review-guide.md` and `docs/evidence/2026-12-15-search-fuzzy-fallback.md`: linked this fixture/readiness and healthy/degraded expectation follow-up from the #33 review notes.

## Checks run

| Check | Result |
| --- | --- |
| `python3 scripts/test-browser-acceptance.py` | Passed: 83 tests, including the new readiness-gate test. |
| Fixture readiness SQL against migrated local PostgreSQL 18 dev database as runtime role `opentrack` | Returned `t`; this is the same statement now required by fixture preparation. Docker was not available to run the Compose fixture itself. |
| Local Chromium Playwright test against the real built server and migrated local PostgreSQL 18 (`playwright test e2e/palette-search.browser.ts --project=chromium -g "palette finds saved issue bodies"`) | Passed: 1/1 checks. Used the updated healthy expectation (`fuzzy_degraded: false`, `notice: null`, no warning notice); exact-result, literal-safe rendering, keyboard and persistence assertions passed. |
| `cargo test --locked -p opentrack-app --test discovery_contract search_fuzzy_fallback_degrades_without_index_and_after_upgrade` | Passed: 1 test, 0 failed. Confirms the genuinely unavailable fallback still returns the degraded flag and notice while exact search works. |
| `npx --prefix web vitest run web/src/commands/palette-search.test.tsx` | Passed: 44 tests. |
| `npm --prefix web test` | Passed: 97 files, 1,196 tests. |
| `npm --prefix web run typecheck` | Passed. |
| `npm --prefix web run build` | Passed. |
| `node --experimental-strip-types --test web/e2e/receipt-reporter-privacy.mjs web/e2e/fixture-admission-check.mjs` | Passed: 22 tests. |
| `npm --prefix web run test:browser:list` | Passed: 327 tests in 39 files (unchanged count; no browser test was added or removed). |
| `git diff --check` | Passed. |

The local Chromium check used the built `target/debug/opentrack-server` binary, a locally migrated PostgreSQL 18 development database and locally extracted Ubuntu 24.04 Chromium runtime libraries/fonts because the container does not permit system package installation. Repository files and CI configuration were not changed by that local setup.

## Not run in this follow-up

- Full Docker browser acceptance (`scripts/browser-acceptance.py`) and the complete Chromium, Firefox and WebKit matrix. Only the single healthy-path Chromium test above ran locally; Firefox, WebKit and the other 326 browser checks were not run locally.
- Hosted CI on the new commit was not observed locally.
- Full `scripts/check.sh`, Rust formatting/Clippy and full contract suites beyond the targeted degraded-fallback test; no server, store or API source changed in this follow-up.
