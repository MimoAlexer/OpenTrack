import { SettingsError, SettingsHeading } from './shared';
import { useResource } from './useResource';
import './DiagnosticsSettings.css';

type CheckStatus = 'ok' | 'attention' | 'unavailable';

interface DiagnosticCheck {
  key: string;
  status: CheckStatus;
  detail: string;
}

interface DiagnosticMarker {
  kind: string;
  state: string;
  error_code: string | null;
  occurrences: number | null;
  last_seen_at: string;
}

interface WorkspaceDiagnostics {
  generated_at: string;
  version: string;
  build: string;
  profile: string;
  checks: DiagnosticCheck[];
  migrations: {
    current_version: number | null;
    pending: number | null;
    failed: number | null;
    schema_current: boolean | null;
  };
  counts: {
    issues: number | null;
    teams: number | null;
    members: number | null;
  };
  open_problems: DiagnosticMarker[] | null;
  recent_errors: DiagnosticMarker[] | null;
}

const checkNames: Record<string, string> = {
  database: 'Database',
  migrations: 'Migrations',
  issues: 'Issues',
  teams: 'Teams',
  members: 'Members',
  open_problems: 'Open problems',
  recent_errors: 'Recent errors',
};

const value = (input: number | null | undefined) => input === null || input === undefined ? 'Unavailable' : String(input);
const timestamp = (input: string) => {
  const date = new Date(input);
  return Number.isNaN(date.getTime()) ? input : date.toLocaleString();
};

function Markers({ title, markers }: { title: string; markers: DiagnosticMarker[] | null }) {
  return <section aria-label={title}>
    <div className="diagnostics-section-heading"><h3>{title}</h3><span className="muted">Up to 10 recent entries</span></div>
    {markers === null ? <p className="muted">Probe unavailable.</p> : markers.length === 0 ? <p className="muted">No entries.</p> : <table className="diagnostics-table">
      <thead><tr><th scope="col">Kind</th><th scope="col">State</th><th scope="col">Error code</th><th scope="col">Count</th><th scope="col">Last seen</th></tr></thead>
      <tbody>{markers.map((marker, index) => <tr key={`${marker.kind}:${marker.state}:${marker.error_code ?? ''}:${marker.last_seen_at}:${index}`}>
        <td><code>{marker.kind}</code></td>
        <td><code>{marker.state}</code></td>
        <td>{marker.error_code ? <code>{marker.error_code}</code> : <span className="muted">None</span>}</td>
        <td>{value(marker.occurrences)}</td>
        <td>{timestamp(marker.last_seen_at)}</td>
      </tr>)}</tbody>
    </table>}
  </section>;
}

export function DiagnosticsSettings({ workspaceId, reauthenticate }: { workspaceId: string; reauthenticate: () => void }) {
  const resource = useResource<WorkspaceDiagnostics>(`/workspaces/${workspaceId}/diagnostics`);
  const data = resource.data;
  return <>
    <SettingsHeading title="Diagnostics" description="Read-only technical status for workspace administrators. No credentials, secrets or member data are shown.">
      <button type="button" className="button compact" onClick={resource.reload} disabled={resource.loading}>{resource.loading ? 'Loading…' : 'Refresh'}</button>
    </SettingsHeading>
    <SettingsError error={resource.error} retry={resource.reload} reauthenticate={reauthenticate} />
    {resource.loading && !data ? <p className="muted" role="status">Loading diagnostics…</p> : data && <div className="diagnostics-view">
      <dl className="diagnostics-meta">
        <div><dt>Version</dt><dd><code>{data.version}</code></dd></div>
        <div><dt>Build</dt><dd><code>{data.build}</code></dd></div>
        <div><dt>Profile</dt><dd><code>{data.profile}</code></dd></div>
        <div><dt>Generated</dt><dd>{timestamp(data.generated_at)}</dd></div>
      </dl>
      <section aria-label="Diagnostic checks">
        <div className="diagnostics-section-heading"><h3>Checks</h3></div>
        <table className="diagnostics-table">
          <thead><tr><th scope="col">Check</th><th scope="col">Status</th><th scope="col">Detail</th></tr></thead>
          <tbody>{data.checks.map(check => <tr key={check.key}>
            <td>{checkNames[check.key] ?? check.key}</td>
            <td><span className="diagnostics-status" data-status={check.status}>{check.status}</span></td>
            <td>{check.detail}</td>
          </tr>)}</tbody>
        </table>
      </section>
      <div className="diagnostics-grid">
        <section aria-label="Counts">
          <div className="diagnostics-section-heading"><h3>Workspace</h3></div>
          <dl className="diagnostics-facts">
            <div><dt>Visible issues</dt><dd>{value(data.counts.issues)}</dd></div>
            <div><dt>Visible teams</dt><dd>{value(data.counts.teams)}</dd></div>
            <div><dt>Active members</dt><dd>{value(data.counts.members)}</dd></div>
          </dl>
        </section>
        <section aria-label="Migrations">
          <div className="diagnostics-section-heading"><h3>Migrations</h3></div>
          <dl className="diagnostics-facts">
            <div><dt>Schema version</dt><dd>{value(data.migrations.current_version)}</dd></div>
            <div><dt>Pending</dt><dd>{value(data.migrations.pending)}</dd></div>
            <div><dt>Failed</dt><dd>{value(data.migrations.failed)}</dd></div>
            <div><dt>Schema current</dt><dd>{data.migrations.schema_current === null ? 'Unavailable' : data.migrations.schema_current ? 'Yes' : 'No'}</dd></div>
          </dl>
        </section>
      </div>
      <Markers title="Open problems" markers={data.open_problems} />
      <Markers title="Recent error markers" markers={data.recent_errors} />
    </div>}
  </>;
}
