// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { session } from '../filters/test-fixtures';
import type { StructuredView } from '../filters/model';
import { createNativeBridge, installAttachmentBridge } from '../desktop/bridge';
import type { NativeInvoke, NativeListen } from '../desktop/types';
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
async function render(target: { workspaceId?: string; view?: StructuredView } = {}) {
  await act(async () => root.render(
    <IssueExport
      workspaceId={target.workspaceId ?? 'workspace'}
      session={session}
      view={target.view ?? view}
    />,
  ));
  await flush();
}
function button(text: string) {
  const value = [...container.querySelectorAll('button')].find(item => item.textContent === text);
  if (!value) throw new Error(`Missing button ${text}`);
  return value;
}
function previewResponse(count: number) {
  return new Response(
    JSON.stringify({ count, limit: 1000, exceeds_limit: false, columns: ['key'], headers: ['key'] }),
    { status: 200, headers: { 'Content-Type': 'application/json' } },
  );
}
function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => { resolve = res; reject = rej; });
  return { promise, resolve, reject };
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

it('keeps the new preview when the view changes and request B resolves before stale request A', async () => {
  const first = deferred<Response>();
  const second = deferred<Response>();
  const requests: RequestInit[] = [];
  vi.stubGlobal(
    'fetch',
    vi.fn((_url: string, init: RequestInit) => {
      requests.push(init);
      return requests.length === 1 ? first.promise : second.promise;
    }),
  );
  const filtered: StructuredView = {
    ...view,
    filter: { kind: 'predicate', field: 'priority', op: 'eq', value: 2 },
  };
  await render();
  await act(async () => button('Export CSV').click());
  await flush();
  expect(requests).toHaveLength(1);
  expect(button('Checking export…').disabled).toBe(true);

  await render({ view: filtered });
  expect((requests[0].signal as AbortSignal).aborted).toBe(true);
  await act(async () => button('Export CSV').click());
  await flush();
  expect(requests).toHaveLength(2);
  expect(requests[1].signal).not.toBe(requests[0].signal);
  expect(button('Checking export…').disabled).toBe(true);

  await act(async () => second.resolve(previewResponse(2)));
  await flush();
  expect(container.textContent).toContain('2 issues match the current filters.');
  expect(button('Export CSV').disabled).toBe(false);

  await act(async () => first.resolve(previewResponse(1)));
  await flush();
  expect(container.textContent).toContain('2 issues match the current filters.');
  expect(container.textContent).not.toContain('1 issue matches');
  expect(container.querySelector('[role="alert"]')).toBeNull();
  expect(button('Export CSV').disabled).toBe(false);
});

it('ignores a stale rejection and stale finally after the workspace changes', async () => {
  const first = deferred<Response>();
  const second = deferred<Response>();
  const requests: { url: string; init: RequestInit }[] = [];
  vi.stubGlobal(
    'fetch',
    vi.fn((url: string, init: RequestInit) => {
      requests.push({ url, init });
      return requests.length === 1 ? first.promise : second.promise;
    }),
  );
  await render();
  await act(async () => button('Export CSV').click());
  await flush();
  expect(button('Checking export…').disabled).toBe(true);

  await render({ workspaceId: 'other-workspace' });
  expect((requests[0].init.signal as AbortSignal).aborted).toBe(true);
  await act(async () => button('Export CSV').click());
  await flush();
  expect(requests[1].url).toBe('/api/v1/workspaces/other-workspace/issues/export/preview');
  expect(button('Checking export…').disabled).toBe(true);

  await act(async () => first.reject(new Error('stale preview failure')));
  await flush();
  expect(container.textContent).not.toContain('stale preview failure');
  expect(container.querySelector('[role="alert"]')).toBeNull();
  expect(button('Checking export…').disabled).toBe(true);

  await act(async () => second.resolve(previewResponse(3)));
  await flush();
  expect(container.textContent).toContain('3 issues match the current filters.');
  expect(container.querySelector('[role="alert"]')).toBeNull();
});

it('uses the native export download broker instead of a browser blob on desktop', async () => {
  vi.stubGlobal('isTauri', true);
  const invoke = vi.fn(async (command: string) => {
    if (command !== 'issue_export_download') throw new Error(`Unexpected command ${command}`);
    return { saved: true, generation: '7' };
  });
  const release = installAttachmentBridge(
    createNativeBridge(invoke as NativeInvoke, vi.fn() as unknown as NativeListen, () => '7'),
  );
  const fetchMock = vi.fn(async (url: string) => {
    expect(url).toBe('/api/v1/workspaces/workspace/issues/export/preview');
    return previewResponse(2);
  });
  vi.stubGlobal('fetch', fetchMock);
  const createObjectURL = vi.fn();
  vi.stubGlobal('URL', { createObjectURL, revokeObjectURL: vi.fn() });
  const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {});
  try {
    await render();
    await act(async () => button('Export CSV').click());
    await flush();
    await act(async () => button('Download CSV').click());
    await flush();
    expect(invoke).toHaveBeenCalledWith('issue_export_download', {
      request: { expected_generation: '7', workspace_id: 'workspace', body: issueExportBody(view) },
    });
    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(createObjectURL).not.toHaveBeenCalled();
    expect(click).not.toHaveBeenCalled();
    expect(container.querySelector('[role="alert"]')).toBeNull();
  } finally {
    release();
  }
});
