import { useEffect, useRef, useState } from 'react';
import { isTauri } from '@tauri-apps/api/core';
import { ApiError, errorMessage, request } from '../api';
import { downloadIssueExport } from '../desktop/bridge';
import type { StructuredView } from '../filters/model';
import { sendRequest } from '../platform/transport';
import type { Session } from '../types';
import './IssueExport.css';

type ExportRequest = {
  version: number;
  filter: StructuredView['filter'];
  sort: StructuredView['sort'];
  archived: boolean;
  timezone: string;
  team_id?: string;
  q?: string;
};
type ExportPreview = {
  count: number;
  limit: number;
  exceeds_limit: boolean;
  columns: string[];
  headers: string[];
};

export function issueExportBody(view: StructuredView): ExportRequest {
  const { version, filter, sort, archived, timezone, team_id, q } = view;
  return {
    version,
    filter,
    sort,
    archived,
    timezone,
    ...(team_id ? { team_id } : {}),
    ...(q ? { q } : {}),
  };
}

async function downloadCsv(
  workspaceId: string,
  session: Session,
  body: ExportRequest,
  signal: AbortSignal,
  active: () => boolean,
) {
  if (isTauri()) {
    if (!active()) return;
    await downloadIssueExport({ workspace_id: workspaceId, body });
    return;
  }
  const response = await sendRequest(`/workspaces/${workspaceId}/issues/export`, {
    method: 'POST',
    credentials: 'same-origin',
    headers: {
      Accept: 'text/csv, application/problem+json',
      'Content-Type': 'application/json',
      'X-CSRF-Token': session.csrf_token,
    },
    body: JSON.stringify(body),
    signal,
  });
  if (!response.ok) {
    const problem = await response.json().catch(() => null);
    throw new ApiError(
      response.status,
      problem?.code ?? 'export_failed',
      problem?.detail ?? 'The CSV export could not be created.',
    );
  }
  if (!response.headers.get('content-type')?.toLowerCase().startsWith('text/csv')) {
    throw new Error('The server returned an unexpected export response.');
  }
  const blob = await response.blob();
  if (!active()) return;
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = 'issues.csv';
  document.body.append(link);
  link.click();
  link.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 30_000);
}

export function IssueExport({
  workspaceId,
  session,
  view,
  disabled = false,
}: {
  workspaceId: string;
  session: Session;
  view: StructuredView;
  disabled?: boolean;
}) {
  const viewKey = JSON.stringify(view);
  const scopeKey = `${workspaceId}\n${viewKey}`;
  const [preview, setPreview] = useState<ExportPreview | null>(null);
  const [previewScope, setPreviewScope] = useState('');
  const [busy, setBusy] = useState<'preview' | 'download' | null>(null);
  const [error, setError] = useState('');
  const scopeRef = useRef(scopeKey);
  const generation = useRef(0);
  const previewRead = useRef<AbortController | null>(null);
  const downloadRead = useRef<AbortController | null>(null);
  scopeRef.current = scopeKey;

  useEffect(() => {
    generation.current += 1;
    previewRead.current?.abort();
    previewRead.current = null;
    downloadRead.current?.abort();
    downloadRead.current = null;
    setPreview(null);
    setPreviewScope('');
    setError('');
    setBusy(null);
    return () => {
      generation.current += 1;
      previewRead.current?.abort();
      previewRead.current = null;
      downloadRead.current?.abort();
      downloadRead.current = null;
    };
  }, [scopeKey]);

  const current = previewScope === scopeKey ? preview : null;

  function startOperation() {
    const scope = scopeKey;
    const controller = new AbortController();
    const requestGeneration = ++generation.current;
    return {
      scope,
      controller,
      active: () =>
        scopeRef.current === scope &&
        generation.current === requestGeneration &&
        !controller.signal.aborted,
    };
  }

  async function loadPreview() {
    const op = startOperation();
    previewRead.current?.abort();
    previewRead.current = op.controller;
    setBusy('preview');
    setError('');
    try {
      const result = await request<ExportPreview>(
        `/workspaces/${workspaceId}/issues/export/preview`,
        {
          method: 'POST',
          csrf: session.csrf_token,
          body: issueExportBody(view),
          signal: op.controller.signal,
        },
      );
      if (!op.active()) return;
      setPreview(result);
      setPreviewScope(op.scope);
    } catch (cause) {
      if (!op.active()) return;
      setPreview(null);
      setPreviewScope('');
      setError(errorMessage(cause));
    } finally {
      if (op.active()) {
        previewRead.current = null;
        setBusy(null);
      }
    }
  }

  async function download() {
    const op = startOperation();
    downloadRead.current?.abort();
    downloadRead.current = op.controller;
    setBusy('download');
    setError('');
    try {
      await downloadCsv(
        workspaceId,
        session,
        issueExportBody(view),
        op.controller.signal,
        op.active,
      );
    } catch (cause) {
      if (op.active()) setError(errorMessage(cause));
    } finally {
      if (op.active()) {
        downloadRead.current = null;
        setBusy(null);
      }
    }
  }

  const message = current
    ? current.exceeds_limit
      ? `More than ${current.limit} issues match. Narrow the filters before exporting.`
      : `${current.count} issue${current.count === 1 ? '' : 's'} match${current.count === 1 ? 'es' : ''} the current filters.`
    : '';

  return (
    <div className="issue-export" role="group" aria-label="CSV export">
      <button
        type="button"
        className="button compact"
        disabled={disabled || busy !== null}
        onClick={() => void loadPreview()}
      >
        {busy === 'preview' ? 'Checking export…' : 'Export CSV'}
      </button>
      {current && (
        <div className="issue-export-preview" role="status">
          <span>{message}</span>
          {!current.exceeds_limit && current.count > 0 && (
            <button
              type="button"
              className="button compact"
              disabled={disabled || busy !== null}
              onClick={() => void download()}
            >
              {busy === 'download' ? 'Preparing…' : 'Download CSV'}
            </button>
          )}
        </div>
      )}
      {error && (
        <p className="issue-export-error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
