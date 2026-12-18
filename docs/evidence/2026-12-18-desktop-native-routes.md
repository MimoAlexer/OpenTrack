# Desktop native routes and CSV export broker — 18 December 2026

Scope: address MimoAlexer's 18 December 2026 review on PR #179 at `90b7675`. The `native-contracts` job stopped at `Missing explicit route: GET /api/v1/workspaces/{w}/diagnostics`, and `POST /api/v1/workspaces/{w}/issues/export/preview` plus `POST /api/v1/workspaces/{w}/issues/export` had no explicit native handling. No server API contract changed in this follow-up.

## Implemented

- `desktop/src/protocol.rs`: added exact native generic-broker routes for `GET /api/v1/workspaces/{w}/diagnostics` and `POST /api/v1/workspaces/{w}/issues/export/preview`. The preview route is body-only (URL query parameters are rejected) and uses the same 1 MiB structured-request body budget as `issues/query`. Raw CSV `POST /api/v1/workspaces/{w}/issues/export` is explicitly denied on the generic JSON broker; the parity test keeps an explicit exception for this path and asserts that every method is refused through `route_allowed`. New protocol tests cover exact methods and paths, trailing/extra segments, case and percent-encoding lookalikes, invalid workspace IDs, the body-only preview budget, and the raw-CSV denial.
- `desktop/src/transport.rs`, `desktop/src/exports.rs`, `desktop/src/attachments.rs` and `desktop/src/attachments/files.rs`: added the dedicated native `issue_export_download` broker instead of adding raw CSV to the generic broker. A request accepts only the expected generation, a canonical workspace UUID and a JSON object body of at most 1 MiB. Rust opens the native save dialog for the fixed filename `issues.csv`, then posts that body with the stored native bearer to the fixed `POST /api/v1/workspaces/{w}/issues/export` route (60-second deadline, no redirects). A successful response must be HTTP 200 with `text/csv` and an exact `Content-Length` of at most 100 MiB. Bytes stream into the private temporary file and atomic no-replace publication used by attachment downloads; the broker verifies the exact received length before preparation and publication, and removes the temporary file on any mismatch, cancellation or connection change. Non-200 responses map to fixed safe errors (400/409/422 refused, 403/404 unavailable, others retryable failure); 401 clears the stored credential. The dialog permit, transfer accounting and cancellation are shared with the attachment broker, and raw CSV bytes, credentials and destination paths never cross IPC.
- `desktop/src/main.rs`, `desktop/build.rs`, `desktop/capabilities/main.toml` and `desktop/src/lib.rs`: registered the `issue_export_download` Tauri command and its explicit `allow-issue-export-download` capability permission; the save-dialog closure is native Rust, like `attachment_download`.
- `desktop/tests/native_boundary.rs`: added loopback tests for the exact diagnostics GET and export-preview POST (path, method, body, native bearer and returned JSON), and proved that raw CSV through `runtime.api` returns `invalid_request` without any network dispatch. Native CSV broker tests cover chooser cancellation without a request, invalid bodies rejected before the chooser, exact POST path/body/bearer/Accept/Content-Type headers, saved CSV content and `0600` mode with no `.part` leftovers, server refusal/wrong-media/401 handling and credential clearing, and connection-change cancellation without publication.
- `web/src/desktop/bridge.ts`, `web/src/issues/IssueExport.tsx`, `web/src/desktop/attachments.test.ts` and `web/src/issues/IssueExport.test.tsx`: in the Tauri app the shared interface downloads through the explicit `issue_export_download` command (`isTauri()`), with generation checks and stale-result rejection; a normal browser keeps the existing fetch plus blob download. Tests cover the exact native command payload, stale generation handling and the desktop branch without a browser blob click.
- `desktop/README.md` and `docs/review-guide.md`: documented the exact desktop routes, the generic-broker raw-CSV denial, the native export broker bounds/cancellation behavior, and the desktop review and test steps.

## Checks run

| Check | Result |
| --- | --- |
| `desktop/scripts/check.sh --core` | Passed on the updated working tree: vendor verification (121 upstream GLib files and approved patch), `cargo fmt --check`, all-target Clippy with `--no-default-features -D warnings`, and the complete `--locked` core test suite. Totals: lib unit tests 34 passed; `attachment_boundary` 5; GLib regression suites 68; `native_boundary` 25; doc-tests 0; 132 passed, 0 failed. |
| `npm --prefix web test` (equivalent to `npx --prefix web vitest run`) | Passed: 97 files, 1,196 tests (adds 1 desktop download test in `IssueExport.test.tsx` and 1 native bridge test in `attachments.test.ts`). |
| `npm --prefix web run typecheck` | Passed. |
| `npm --prefix web run build` | Passed. |
| `git diff --check` | Passed. |

The `--core` run used locally extracted Ubuntu 24.04 GLib development packages because the container does not permit system package installation; this matches the documented `libglib2.0-dev` requirement and did not change repository files.

## Not run in this follow-up

- Full `desktop/scripts/check.sh` (requires the pinned Ubuntu 26.04 header overlay and native Tauri/WebKit/GTK build dependencies, which are not available in this container). `desktop/src/main.rs` is outside `--core`, so the Tauri shell build was not compiled locally.
- Rendered native desktop UI, interactive chooser/save-dialog behavior, real credential vault, packaged desktop workflows, browser/Playwright and Docker checks.
- Full `scripts/check.sh`; no server contract or snapshot changed in this follow-up, and hosted CI on the new commit was not observed locally.
