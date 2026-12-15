// @vitest-environment jsdom
import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Session } from '../types';
import { DiagnosticsSettings } from './DiagnosticsSettings';
import { SettingsScreen } from './SettingsScreen';

const workspace = { id: 'w', name: 'Workspace', slug: 'workspace', role: 'owner' };
const session: Session = { audience: 'web', user: { id: 'owner', display_name: 'Owner', email: 'owner@example.test' }, csrf_token: 'csrf', workspaces: [workspace] };
const json = (value: unknown, status = 200) => new Response(JSON.stringify(value), { status });
const diagnostics = {
  generated_at: '2026-12-15T10:00:00Z',
  version: '0.1.0',
  build: 'source',
  profile: 'debug',
  checks: [
    { key: 'database', status: 'ok', detail: 'Database probe answered.' },
    { key: 'migrations', status: 'unavailable', detail: 'Migrations probe could not run.' },
    { key: 'issues', status: 'ok', detail: '4 visible issue(s).' },
    { key: 'teams', status: 'ok', detail: '2 visible team(s).' },
    { key: 'members', status: 'ok', detail: '3 active member(s).' },
    { key: 'open_problems', status: 'attention', detail: '1 job problem group(s) found.' },
    { key: 'recent_errors', status: 'attention', detail: '1 recent job error marker(s).' },
  ],
  migrations: { current_version: null, pending: null, failed: null, schema_current: null },
  counts: { issues: 4, teams: 2, members: 3 },
  open_problems: [{ kind: 'workflow.status_replace', state: 'dead_letter', error_code: 'effect_failed', occurrences: 2, last_seen_at: '2026-12-15T09:59:00Z' }],
  recent_errors: [{ kind: 'workflow.status_replace', state: 'blocked', error_code: null, occurrences: null, last_seen_at: '2026-12-15T09:58:00Z' }],
};
let container: HTMLDivElement; let root: Root;
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  container = document.createElement('div'); document.body.append(container); root = createRoot(container);
});
afterEach(async () => { await act(async () => root.unmount()); container.remove(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });
async function render(node: ReactNode) { await act(async () => root.render(node)); }
function button(label: string) { return [...container.querySelectorAll<HTMLButtonElement>('button')].find(element => element.textContent === label)!; }

it('renders read-only diagnostics with status lines and refreshes on demand', async () => {
  const fetch = vi.fn().mockResolvedValue(json(diagnostics));
  vi.stubGlobal('fetch', fetch);
  await render(<DiagnosticsSettings workspaceId="w" reauthenticate={() => {}} />);
  expect(fetch.mock.calls[0][0]).toBe('/api/v1/workspaces/w/diagnostics');
  expect(container.textContent).toContain('0.1.0');
  expect(container.textContent).toContain('Database probe answered.');
  expect(container.textContent).toContain('Migrations probe could not run.');
  expect(container.querySelector('[data-status="unavailable"]')?.textContent).toBe('unavailable');
  expect(container.textContent).toContain('Visible issues');
  expect(container.textContent).toContain('Open problems');
  expect(container.textContent).toContain('workflow.status_replace');
  expect(container.textContent).toContain('Unavailable');
  expect(button('Refresh').disabled).toBe(false);
  await act(async () => button('Refresh').click());
  expect(fetch).toHaveBeenCalledTimes(2);
});

it('shows a retryable error banner when diagnostics cannot be loaded', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(json({ code: 'forbidden', detail: 'Only workspace administrators can view diagnostics.' }, 403)));
  await render(<DiagnosticsSettings workspaceId="w" reauthenticate={() => {}} />);
  expect(container.textContent).toContain('Only workspace administrators can view diagnostics.');
  expect(button('Try again')).toBeDefined();
});

it('shows the diagnostics tab and view only for workspace admins', async () => {
  const fetch = vi.fn((url: string) => Promise.resolve(url.includes('/diagnostics') ? json(diagnostics) : json({ id: 'w', organization_id: 'o', name: 'Workspace', slug: 'workspace', role: 'owner', version: '1', archived_at: null })));
  vi.stubGlobal('fetch', fetch);
  const props = { workspace, session, changed: async () => {}, authenticated: () => {} };
  await render(<SettingsScreen {...props} section="diagnostics" />);
  expect(container.textContent).toContain('Diagnostics');
  expect(container.textContent).toContain('Migrations probe could not run.');
  expect(fetch.mock.calls.some(([url]) => String(url).endsWith('/workspaces/w/diagnostics'))).toBe(true);

  const memberWorkspace = { ...workspace, role: 'member' };
  const before = fetch.mock.calls.length;
  await render(<SettingsScreen {...props} workspace={memberWorkspace} section="diagnostics" />);
  await act(async () => { await Promise.resolve(); });
  expect([...container.querySelectorAll('a')].some(link => link.textContent === 'Diagnostics')).toBe(false);
  expect(fetch.mock.calls.slice(before).some(([url]) => String(url).endsWith('/workspaces/w/diagnostics'))).toBe(false);
  expect(container.textContent).not.toContain('Migrations probe could not run.');
});
