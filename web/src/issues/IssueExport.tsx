import { useEffect, useState } from 'react';
import { ApiError, errorMessage, request } from '../api';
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

async function downloadCsv(workspaceId: string, session: Session, body: ExportRequest) {
  const response = await sendRequest(`/workspaces/${workspaceId}/issues/export`, {
    method: 'POST',
    credentials: 'same-origin',
    headers: {
      Accept: 'text/csv, application/problem+json',
      'Content-Type': 'application/json',
      'X-CSRF-Token': session.csrf_token,
    },
    body: JSON.stringify(body),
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
  const [preview, setPreview] = useState<ExportPreview | null>(null);
  const [previewScope, setPreviewScope] = useState('');
  const [busy, setBusy] = useState<'preview' | 'download' | null>(null);
  const [error, setError] = useState('');

  useEffect(() => {
    setPreview(null);
    setPreviewScope('');
    setError('');
    setBusy(null);
  }, [viewKey, workspaceId]);

  const current = previewScope === viewKey ? preview : null;

  async function loadPreview() {
    const scope = viewKey;
    setBusy('preview');
    setError('');
    try {
      const result = await request<ExportPreview>(
        `/workspaces/${workspaceId}/issues/export/preview`,
        {
          method: 'POST',
          csrf: session.csrf_token,
          body: issueExportBody(view),
        },
      );
      setPreview(result);
      setPreviewScope(scope);
    } catch (cause) {
      setPreview(null);
      setPreviewScope('');
      setError(errorMessage(cause));
    } finally {
      setBusy(null);
    }
  }

  async function download() {
    setBusy('download');
    setError('');
    try {
      await downloadCsv(workspaceId, session, issueExportBody(view));
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setBusy(null);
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
