// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { session } from '../filters/test-fixtures';
import type { StructuredView } from '../filters/model';
import { IssueExport, issueExportBody } from './IssueExport';

let container: HTMLDivElement;
let root: Root;
const view: StructuredView = {
  version: 1,
  layout: 'list',
  filter: { kind: 'predicate', field: 'priority', op: 'eq', value: 1 },
  sort: 'created',
  team_id: '00000000-0000-4000-8000-000000000011',
  q: 'release',
  archived: false,
  limit: 50,
  timezone: 'UTC',
};

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  container = document.createElement('div');
  document.body.append(container);
  root = createRoot(container);
});
afterEach(async () => {
  await act(async () => root.unmount());
  container.remove();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});
async function flush() {
  await act(async () => {
    await new Promise(resolve => setTimeout(resolve, 5));
  });
}
async function render() {
  await act(async () => root.render(<IssueExport workspaceId="workspace" session={session} view={view} />));
  await flush();
}
function button(text: string) {
  const value = [...container.querySelectorAll('button')].find(item => item.textContent === text);
  if (!value) throw new Error(`Missing button ${text}`);
  return value;
}

it('sends the current view without layout or paging and downloads after an exact preview', async () => {
  expect(issueExportBody(view)).toEqual({
    version: 1,
    filter: view.filter,
    sort: 'created',
    team_id: view.team_id,
    q: 'release',
    archived: false,
    timezone: 'UTC',
  });
  const requests: { url: string; init: RequestInit }[] = [];
  vi.stubGlobal(
    'fetch',
    vi.fn(async (url: string, init: RequestInit) => {
      requests.push({ url, init });
      if (url.endsWith('/export/preview')) {
        return new Response(
          JSON.stringify({ count: 1, limit: 1000, exceeds_limit: false, columns: ['key'], headers: ['key'] }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        );
      }
      return new Response('key\r\nENG-1\r\n', {
        status: 200,
        headers: { 'Content-Type': 'text/csv; charset=utf-8' },
      });
    }),
  );
  const createObjectURL = vi.fn(() => 'blob:export');
  const revokeObjectURL = vi.fn();
  vi.stubGlobal('URL', { createObjectURL, revokeObjectURL });
  const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {});
  await render();
  await act(async () => button('Export CSV').click());
  await flush();
  expect(requests[0].url).toBe('/api/v1/workspaces/workspace/issues/export/preview');
  expect(new Headers(requests[0].init.headers).get('X-CSRF-Token')).toBe(session.csrf_token);
  expect(JSON.parse(requests[0].init.body as string)).toEqual(issueExportBody(view));
  expect(container.textContent).toContain('1 issue matches the current filters.');
  await act(async () => button('Download CSV').click());
  await flush();
  expect(requests[1].url).toBe('/api/v1/workspaces/workspace/issues/export');
  expect(new Headers(requests[1].init.headers).get('Accept')).toContain('text/csv');
  expect(JSON.parse(requests[1].init.body as string)).toEqual(issueExportBody(view));
  expect(createObjectURL).toHaveBeenCalledOnce();
  expect(click).toHaveBeenCalledOnce();
});

it('explains the hard limit and does not offer a download above it', async () => {
  vi.stubGlobal(
    'fetch',
    vi.fn(async () =>
      new Response(
        JSON.stringify({ count: 1000, limit: 1000, exceeds_limit: true, columns: [], headers: [] }),
        { status: 200, headers: { 'Content-Type': 'application/json' } },
      ),
    ),
  );
  await render();
  await act(async () => button('Export CSV').click());
  await flush();
  expect(container.textContent).toContain(
    'More than 1000 issues match. Narrow the filters before exporting.',
  );
  expect([...container.querySelectorAll('button')].map(item => item.textContent)).not.toContain(
    'Download CSV',
  );
});
