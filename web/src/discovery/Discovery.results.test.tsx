// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, expect, it, vi } from 'vitest';
import { Discovery } from './Discovery';
import { RESULT_ROW_HEIGHT } from './SearchResults';
import { request } from '../api';
import type { Session } from '../types';
import type { StructuredView } from '../filters/model';

vi.mock('../api', async () => ({ ...await vi.importActual('../api'), request: vi.fn() }));
afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); vi.useRealTimers(); });

const session = { user: { id: 'principal' }, csrf_token: 'csrf' } as Session;
const view: StructuredView = { version: 1, filter: null, layout: 'list', sort: 'created', archived: false, limit: 50, timezone: 'UTC' };
const hit = (index: number) => ({ id: `issue-${index}`, team_id: 'team', kind: 'issue' as const, key: `OT-${index}`, title: `Result ${index}`, snippet: `Snippet ${index}` });
const page = (data: ReturnType<typeof hit>[], more = false) => ({ data, has_more: more, next_cursor: more ? 'page-2' : null, fuzzy_degraded: false, notice: null, query_context: { as_of: '2026-12-15T12:00:00Z', timezone: 'UTC' } });
const directory = { data: [], has_more: false, next_cursor: null };
function deferred<T>() { let resolve!: (value: T) => void; let reject!: (reason: unknown) => void; const promise = new Promise<T>((done, fail) => { resolve = done; reject = fail; }); return { promise, resolve, reject }; }

async function mount() {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  vi.useFakeTimers();
  const host = document.createElement('div'); document.body.append(host); const root: Root = createRoot(host);
  await act(async () => root.render(<Discovery workspaceId="workspace" scope="principal:1" session={session} view={view} teams={[]} apply={() => true}/>));
  await act(async () => { const details = host.querySelector('details')!; details.open = true; details.dispatchEvent(new Event('toggle', { bubbles: true })); });
  return { host, close: async () => { await act(async () => root.unmount()); host.remove(); } };
}
async function type(host: HTMLElement, value: string, settle = true) {
  const input = host.querySelector<HTMLInputElement>('[aria-label="Search issues and projects"]')!;
  await act(async () => { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, value); input.dispatchEvent(new Event('input', { bubbles: true })); });
  if (settle) await settleSearch();
}
async function settleSearch(ms = 200) { await act(async () => { await vi.advanceTimersByTimeAsync(ms); }); }
const list = (host: HTMLElement) => host.querySelector<HTMLUListElement>('.discovery-results-list');
const rows = (host: HTMLElement) => Array.from(host.querySelectorAll<HTMLLIElement>('.discovery-results-list > li'));
const row = (host: HTMLElement, index: number) => host.querySelector<HTMLLIElement>(`[data-result-index="${index}"]`);
async function scroll(host: HTMLElement, top: number) {
  const element = list(host)!;
  await act(async () => { element.scrollTop = top; element.dispatchEvent(new Event('scroll', { bubbles: true })); });
}
async function key(target: Element, name: string) {
  await act(async () => { target.dispatchEvent(new KeyboardEvent('keydown', { key: name, bubbles: true, cancelable: true })); });
}

it('renders only a bounded window of a large hit list and keeps the logical list metadata', async () => {
  const hits = Array.from({ length: 2000 }, (_, index) => hit(index));
  vi.mocked(request).mockImplementation(async path => path.endsWith('/search/query') ? page(hits) as never : directory as never);
  const x = await mount();
  try {
    await type(x.host, 'nebula');
    const listElement = list(x.host)!;
    expect(listElement).not.toBeNull();
    expect(listElement.style.height).toBe(`${2000 * RESULT_ROW_HEIGHT}px`);
    expect(rows(x.host).length).toBeGreaterThan(0);
    expect(rows(x.host).length).toBeLessThan(40);
    expect(row(x.host, 0)).not.toBeNull();
    expect(row(x.host, 1999)).toBeNull();
    expect(row(x.host, 0)!.getAttribute('aria-setsize')).toBe('2000');
    expect(row(x.host, 0)!.getAttribute('aria-posinset')).toBe('1');
    expect(row(x.host, 0)!.style.top).toBe('0px');
  } finally { await x.close(); }
});

it('scrolls through thousands of hits with bounded DOM and preserves the scroll position', async () => {
  const hits = Array.from({ length: 2000 }, (_, index) => hit(index));
  vi.mocked(request).mockImplementation(async path => path.endsWith('/search/query') ? page(hits) as never : directory as never);
  const x = await mount();
  try {
    await type(x.host, 'nebula');
    const middle = RESULT_ROW_HEIGHT * 1500;
    await scroll(x.host, middle);
    expect(list(x.host)!.scrollTop).toBe(middle);
    expect(row(x.host, 1500)).not.toBeNull();
    expect(row(x.host, 1500)!.getAttribute('aria-posinset')).toBe('1501');
    expect(row(x.host, 0)).toBeNull();
    expect(rows(x.host).length).toBeLessThan(40);
    await scroll(x.host, 2000 * RESULT_ROW_HEIGHT);
    expect(row(x.host, 1999)).not.toBeNull();
    expect(rows(x.host).length).toBeLessThan(40);
    expect(x.host.querySelector<HTMLAnchorElement>('[data-result-index="1999"] a')?.getAttribute('href')).toBe('/w/workspace/issues/issue-1999');
  } finally { await x.close(); }
});

it('keeps previous results visible and dimmed with a searching status until the new query resolves without a scroll jump', async () => {
  const pending = deferred<ReturnType<typeof page>>();
  const first = Array.from({ length: 40 }, (_, index) => hit(index));
  const second = Array.from({ length: 5 }, (_, index) => hit(100 + index));
  vi.mocked(request).mockImplementation(async (path, options) => {
    if (!path.endsWith('/search/query')) return directory as never;
    const q = (options!.body as { query: { q: string } }).query.q;
    return q === 'first' ? page(first) as never : pending.promise as never;
  });
  const x = await mount();
  try {
    await type(x.host, 'first');
    expect(row(x.host, 0)).not.toBeNull();
    await scroll(x.host, RESULT_ROW_HEIGHT * 10);
    expect(list(x.host)!.scrollTop).toBe(RESULT_ROW_HEIGHT * 10);

    await type(x.host, 'second', false);
    const results = x.host.querySelector('.discovery-results')!;
    expect(results.classList.contains('pending')).toBe(true);
    expect(results.getAttribute('aria-busy')).toBe('true');
    expect(row(x.host, 10)).not.toBeNull();
    expect(x.host.textContent).toContain('Snippet 10');
    expect(x.host.textContent).not.toContain('Snippet 100');
    expect(x.host.querySelector('[role="status"][aria-live="polite"]')?.textContent).toBe('Searching…');
    expect(list(x.host)!.scrollTop).toBe(RESULT_ROW_HEIGHT * 10);

    await settleSearch();
    expect(results.classList.contains('pending')).toBe(true);
    expect(list(x.host)!.scrollTop).toBe(RESULT_ROW_HEIGHT * 10);

    await act(async () => pending.resolve(page(second)));
    await settleSearch(0);
    expect(x.host.querySelector('.discovery-results')!.classList.contains('pending')).toBe(false);
    expect(x.host.querySelector('.discovery-results')!.getAttribute('aria-busy')).toBe('false');
    expect(row(x.host, 0)?.textContent).toContain('Result 100');
    expect(row(x.host, 10)).toBeNull();
    expect(x.host.textContent).not.toContain('OT-5 ·');
    expect(x.host.querySelector('[role="status"][aria-live="polite"]')?.textContent).toBe('');
    expect(list(x.host)!.scrollTop).toBe(0);
  } finally { await x.close(); }
});

it('announces a query-specific empty state when a search has no hits', async () => {
  vi.mocked(request).mockImplementation(async path => path.endsWith('/search/query') ? page([]) as never : directory as never);
  const x = await mount();
  try {
    await type(x.host, 'missing term');
    const results = x.host.querySelector('.discovery-results')!;
    expect(results.classList.contains('pending')).toBe(false);
    expect(results.getAttribute('aria-busy')).toBe('false');
    expect(list(x.host)).toBeNull();
    expect(rows(x.host)).toHaveLength(0);
    expect(x.host.querySelector('[role="status"][aria-live="polite"]')?.textContent).toBe('No matching work for “missing term”. Try another word or a current issue key.');
  } finally { await x.close(); }
});

it('shows a loading state on a first search before any results exist', async () => {
  const pending = deferred<ReturnType<typeof page>>();
  vi.mocked(request).mockImplementation(async path => path.endsWith('/search/query') ? pending.promise as never : directory as never);
  const x = await mount();
  try {
    await type(x.host, 'nebula', false);
    const results = x.host.querySelector('.discovery-results')!;
    expect(results.classList.contains('pending')).toBe(true);
    expect(results.getAttribute('aria-busy')).toBe('true');
    expect(list(x.host)).toBeNull();
    expect(x.host.querySelector('[role="status"][aria-live="polite"]')?.textContent).toBe('Searching…');
    expect(x.host.textContent).not.toContain('No matching work');
    await settleSearch();
    await act(async () => pending.resolve(page([hit(0)])));
    await settleSearch(0);
    expect(row(x.host, 0)).not.toBeNull();
  } finally { await x.close(); }
});

it('moves focus with arrow, Home and End keys across the windowed list and keeps the focused row mounted', async () => {
  const hits = Array.from({ length: 2000 }, (_, index) => hit(index));
  vi.mocked(request).mockImplementation(async path => path.endsWith('/search/query') ? page(hits) as never : directory as never);
  const x = await mount();
  try {
    await type(x.host, 'nebula');
    const first = x.host.querySelector<HTMLAnchorElement>('[data-result-index="0"] a')!;
    await act(async () => first.focus());
    expect(document.activeElement).toBe(first);
    await key(first, 'ArrowDown');
    expect(document.activeElement).toBe(x.host.querySelector('[data-result-index="1"] a'));
    await key(document.activeElement!, 'ArrowDown');
    expect(document.activeElement).toBe(x.host.querySelector('[data-result-index="2"] a'));
    await key(document.activeElement!, 'End');
    const last = x.host.querySelector<HTMLAnchorElement>('[data-result-index="1999"] a');
    expect(last).not.toBeNull();
    expect(document.activeElement).toBe(last);
    expect(list(x.host)!.scrollTop).toBe(2000 * RESULT_ROW_HEIGHT - 480);
    expect(rows(x.host).length).toBeLessThan(40);
    await key(last!, 'ArrowUp');
    expect(document.activeElement).toBe(x.host.querySelector('[data-result-index="1998"] a'));
    await key(document.activeElement!, 'Home');
    expect(document.activeElement).toBe(x.host.querySelector('[data-result-index="0"] a'));
    expect(list(x.host)!.scrollTop).toBe(0);
    const focused = x.host.querySelector<HTMLAnchorElement>('[data-result-index="0"] a')!;
    await scroll(x.host, RESULT_ROW_HEIGHT * 1500);
    expect(document.activeElement).toBe(focused);
    expect(row(x.host, 0)).not.toBeNull();
    expect(rows(x.host).length).toBeLessThan(40);
    expect(document.activeElement).toBe(focused);
  } finally { await x.close(); }
});

it('appends the next cursor page while keeping the existing hit list and scroll position', async () => {
  const first = Array.from({ length: 100 }, (_, index) => hit(index));
  const second = Array.from({ length: 100 }, (_, index) => hit(100 + index));
  const bodies: unknown[] = [];
  vi.mocked(request).mockImplementation(async (path, options) => {
    if (!path.endsWith('/search/query')) return directory as never;
    bodies.push(options!.body);
    return (bodies.length === 1 ? page(first, true) : page(second)) as never;
  });
  const x = await mount();
  try {
    await type(x.host, 'nebula');
    await scroll(x.host, RESULT_ROW_HEIGHT * 60);
    const more = [...x.host.querySelectorAll('button')].find(button => button.textContent === 'More search results')!;
    expect(more.disabled).toBe(false);
    await act(async () => more.click());
    await settleSearch(0);
    expect(bodies).toHaveLength(2);
    expect((bodies[1] as { query: { cursor?: string; q: string } }).query).toMatchObject({ q: 'nebula', cursor: 'page-2' });
    expect(rows(x.host).length).toBeLessThan(40);
    expect(row(x.host, 60)).not.toBeNull();
    expect(row(x.host, 60)!.getAttribute('aria-setsize')).toBe('200');
    expect(list(x.host)!.scrollTop).toBe(RESULT_ROW_HEIGHT * 60);
    expect([...x.host.querySelectorAll('button')].some(button => button.textContent === 'More search results')).toBe(false);
  } finally { await x.close(); }
});
