import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from 'react';
import { Link } from '../router';
import { queryFragment } from '../filters/model';
import type { components } from '../generated/api';
import './discovery.css';

type SearchPage = components['schemas']['SearchPage'];

export const RESULT_ROW_HEIGHT = 112;
export const RESULT_OVERSCAN = 4;
export const RESULT_FALLBACK_VIEWPORT = 480;

export function resultWindow(count: number, scrollTop: number, viewportHeight: number, rowHeight = RESULT_ROW_HEIGHT, overscan = RESULT_OVERSCAN) {
  const top = Math.max(0, scrollTop);
  const view = Math.max(0, viewportHeight);
  const start = Math.max(0, Math.floor(top / rowHeight) - overscan);
  const end = Math.min(count, Math.max(start, Math.ceil((top + view) / rowHeight) + overscan));
  return { start, end };
}

export function SearchResults({ page, term, workspaceId, pending, revision, onMore }: {
  page: SearchPage | null;
  term: string;
  workspaceId: string;
  pending: boolean;
  revision: number;
  onMore: () => void;
}) {
  const items = page?.data ?? [];
  const hasItems = items.length > 0;
  const listRef = useRef<HTMLUListElement>(null);
  const pendingFocus = useRef<number | null>(null);
  const previousRevision = useRef(revision);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewportHeight, setViewportHeight] = useState(RESULT_FALLBACK_VIEWPORT);
  const [focusedIndex, setFocusedIndex] = useState<number | null>(null);

  useLayoutEffect(() => {
    if (!hasItems) return;
    const list = listRef.current;
    if (!list) return;
    const measure = () => { if (list.clientHeight > 0) setViewportHeight(list.clientHeight); };
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(measure);
    observer.observe(list);
    return () => observer.disconnect();
  }, [hasItems]);

  useEffect(() => {
    if (previousRevision.current === revision) return;
    previousRevision.current = revision;
    pendingFocus.current = null;
    setFocusedIndex(null);
    setScrollTop(0);
    const list = listRef.current;
    if (list) list.scrollTop = 0;
  }, [revision]);

  useEffect(() => {
    const index = pendingFocus.current;
    if (index == null) return;
    const link = listRef.current?.querySelector<HTMLAnchorElement>(`[data-result-index="${index}"] a`);
    if (!link) return;
    pendingFocus.current = null;
    link.focus();
  });

  useEffect(() => {
    if (focusedIndex != null && focusedIndex >= items.length) setFocusedIndex(null);
  }, [focusedIndex, items.length]);

  const { start, end } = resultWindow(items.length, scrollTop, viewportHeight);
  const indices: number[] = [];
  for (let index = start; index < end; index++) indices.push(index);
  if (focusedIndex != null && focusedIndex >= 0 && focusedIndex < items.length && (focusedIndex < start || focusedIndex >= end)) {
    indices.push(focusedIndex);
    indices.sort((a, b) => a - b);
  }

  function scrollIndexToView(index: number) {
    const list = listRef.current;
    const rowTop = index * RESULT_ROW_HEIGHT;
    const rowBottom = rowTop + RESULT_ROW_HEIGHT;
    let next = Math.max(0, scrollTop);
    if (rowTop < next) next = rowTop;
    else if (rowBottom > next + viewportHeight) next = rowBottom - viewportHeight;
    next = Math.max(0, Math.min(next, Math.max(0, items.length * RESULT_ROW_HEIGHT - viewportHeight)));
    if (list) list.scrollTop = next;
    if (next !== scrollTop) setScrollTop(next);
  }

  function focusResult(index: number) {
    if (index < 0 || index >= items.length) return;
    scrollIndexToView(index);
    setFocusedIndex(index);
    const link = listRef.current?.querySelector<HTMLAnchorElement>(`[data-result-index="${index}"] a`);
    if (link) { pendingFocus.current = null; link.focus(); }
    else pendingFocus.current = index;
  }

  function moveResult(event: ReactKeyboardEvent<HTMLUListElement>) {
    if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey || event.nativeEvent.isComposing || event.keyCode === 229 || event.getModifierState?.('AltGraph')) return;
    const row = event.target instanceof Element ? event.target.closest<HTMLElement>('[data-result-index]') : null;
    const current = row ? Number(row.dataset.resultIndex) : NaN;
    if (!Number.isInteger(current)) return;
    const next = event.key === 'ArrowDown' ? Math.min(items.length - 1, current + 1) : event.key === 'ArrowUp' ? Math.max(0, current - 1) : event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1 : null;
    if (next == null) return;
    event.preventDefault();
    focusResult(next);
  }

  const linkHash = queryFragment(location.hash);
  const status = pending ? 'Searching…' : page && !items.length ? `No matching work for “${term}”. Try another word or a current issue key.` : '';
  return <div className={pending ? 'discovery-results pending' : 'discovery-results'} aria-busy={pending}>
    {page?.notice && <p className="notice">{page.notice}</p>}
    <p className="discovery-status" role="status" aria-live="polite">{status}</p>
    {hasItems && <ul ref={listRef} className="discovery-results-list" aria-label="Search results" style={{ height: `${items.length * RESULT_ROW_HEIGHT}px` }} onScroll={event => { const next = event.currentTarget.scrollTop; setScrollTop(current => current === next ? current : next); }} onKeyDown={moveResult}>
      {indices.map(index => {
        const hit = items[index]!;
        return <li key={`${hit.kind}:${hit.id}`} data-result-index={index} aria-setsize={items.length} aria-posinset={index + 1} style={{ top: `${index * RESULT_ROW_HEIGHT}px`, height: `${RESULT_ROW_HEIGHT}px` }}>
          <Link href={hit.kind === 'issue' ? `/w/${workspaceId}/issues/${hit.id}${linkHash}` : `/w/${workspaceId}/projects/${hit.id}?team_id=${hit.team_id}`} onFocus={() => setFocusedIndex(index)}>{hit.key ? `${hit.key} · ` : ''}{hit.title}</Link>
          <p>{hit.snippet}</p>
        </li>;
      })}
    </ul>}
    {page?.has_more && <button type="button" className="button compact" disabled={pending} onClick={onMore}>More search results</button>}
  </div>;
}
