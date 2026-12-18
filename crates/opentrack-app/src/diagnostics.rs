//! Read-only workspace diagnostics for workspace administrators.
//!
//! The response is intentionally small: fixed messages, bounded marker lists
//! and no database errors, SQL, identifiers, credentials or member data. Each
//! probe has its own short-lived transaction and timeout. A failed probe is
//! reported as an `unavailable` check while the remaining probes still run.

use crate::{App, lifecycle};
use chrono::{DateTime, Utc};
use opentrack_domain::{Actor, Error, Result};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use std::future::Future;
use tokio::time::{Duration, timeout};
use utoipa::ToSchema;
use uuid::Uuid;

const PROBE_TIMEOUT: Duration = Duration::from_millis(1000);
const MARKER_LIMIT: i64 = 10;
const LABEL_LIMIT: usize = 64;

/// Fixed, bounded diagnostics payload. No field contains raw database errors.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct WorkspaceDiagnostics {
    pub generated_at: DateTime<Utc>,
    pub version: String,
    pub build: String,
    pub profile: String,
    pub checks: Vec<DiagnosticCheck>,
    pub migrations: DiagnosticMigrations,
    pub counts: DiagnosticCounts,
    pub open_problems: Option<Vec<DiagnosticMarker>>,
    pub recent_errors: Option<Vec<DiagnosticMarker>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DiagnosticCheck {
    pub key: String,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DiagnosticMigrations {
    pub current_version: Option<i64>,
    pub pending: Option<u64>,
    pub failed: Option<u64>,
    pub schema_current: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DiagnosticCounts {
    pub issues: Option<u64>,
    pub teams: Option<u64>,
    pub members: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DiagnosticMarker {
    pub kind: String,
    pub state: String,
    pub error_code: Option<String>,
    pub occurrences: Option<u64>,
    pub last_seen_at: DateTime<Utc>,
}

impl App {
    /// Return compact, read-only diagnostics for one workspace.
    ///
    /// Non-members receive `NotFound`, matching every other workspace route.
    /// Members without a manager role receive `Forbidden`. Only owners and
    /// workspace admins reach the probes.
    pub async fn workspace_diagnostics(
        &self,
        actor: &Actor,
        workspace: Uuid,
    ) -> Result<WorkspaceDiagnostics> {
        let mut tx = self.scoped(actor, workspace, false).await?;
        let role = store_role(&mut tx, actor, workspace).await?;
        if !lifecycle::manager(&role) {
            return Err(Error::Forbidden);
        }
        tx.commit().await.map_err(|_| Error::Unavailable)?;

        let mut checks = Vec::with_capacity(7);
        let mut migrations = DiagnosticMigrations {
            current_version: None,
            pending: None,
            failed: None,
            schema_current: None,
        };
        let mut counts = DiagnosticCounts {
            issues: None,
            teams: None,
            members: None,
        };

        let database = bounded(async {
            let mut probe = self.probe_tx(actor, workspace).await?;
            sqlx::query_scalar::<_, i32>("SELECT 1")
                .fetch_one(&mut *probe)
                .await?;
            probe.commit().await?;
            Ok(())
        })
        .await;
        checks.push(match database {
            Ok(()) => check("database", "ok", "Database probe answered."),
            Err(reason) => check(
                "database",
                "unavailable",
                failure_detail("Database probe", reason),
            ),
        });

        let migration_probe = bounded(async {
            let mut probe = self.probe_tx(actor, workspace).await?;
            let row = sqlx::query(
                "SELECT max(version) FILTER (WHERE success) AS current_version, \
                 count(*) FILTER (WHERE NOT success) AS failed, \
                 count(*) FILTER (WHERE success) AS applied \
                 FROM _sqlx_migrations",
            )
            .fetch_one(&mut *probe)
            .await?;
            let current_version: Option<i64> = row.try_get("current_version")?;
            let failed: i64 = row.try_get("failed")?;
            let applied: i64 = row.try_get("applied")?;
            probe.commit().await?;
            let schema_current = opentrack_store::schema_is_current(&self.pool)
                .await
                .map_err(|_| sqlx::Error::Protocol("schema state unavailable".into()))?;
            Ok((
                current_version,
                failed.max(0) as u64,
                applied.max(0) as u64,
                schema_current,
            ))
        })
        .await;
        checks.push(match migration_probe {
            Ok((current_version, failed, applied, schema_current)) => {
                let expected = opentrack_store::MIGRATOR
                    .iter()
                    .filter(|migration| migration.migration_type.is_up_migration())
                    .count() as u64;
                let pending = expected.saturating_sub(applied);
                migrations = DiagnosticMigrations {
                    current_version,
                    pending: Some(pending),
                    failed: Some(failed),
                    schema_current: Some(schema_current),
                };
                if schema_current {
                    check(
                        "migrations",
                        "ok",
                        format!(
                            "Schema is current at version {}.",
                            current_version.unwrap_or(0)
                        ),
                    )
                } else {
                    check(
                        "migrations",
                        "attention",
                        format!(
                            "Schema differs from this build: {pending} pending, {failed} failed."
                        ),
                    )
                }
            }
            Err(reason) => check(
                "migrations",
                "unavailable",
                failure_detail("Migrations probe", reason),
            ),
        });

        let issue_probe = bounded(async {
            let mut probe = self.probe_tx(actor, workspace).await?;
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM issues i JOIN teams t \
                 ON t.workspace_id=i.workspace_id AND t.id=i.team_id \
                 WHERE i.workspace_id=$1 AND i.deleted_at IS NULL \
                 AND (NOT t.private OR EXISTS(SELECT 1 FROM team_members tm \
                   WHERE tm.workspace_id=t.workspace_id AND tm.team_id=t.id AND tm.user_id=$2))",
            )
            .bind(workspace)
            .bind(actor.user.id)
            .fetch_one(&mut *probe)
            .await?;
            probe.commit().await?;
            Ok(count.max(0) as u64)
        })
        .await;
        checks.push(match issue_probe {
            Ok(count) => {
                counts.issues = Some(count);
                check("issues", "ok", format!("{count} visible issue(s)."))
            }
            Err(reason) => check(
                "issues",
                "unavailable",
                failure_detail("Issue count probe", reason),
            ),
        });

        let team_probe = bounded(async {
            let mut probe = self.probe_tx(actor, workspace).await?;
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM teams t WHERE t.workspace_id=$1 \
                 AND (NOT t.private OR EXISTS(SELECT 1 FROM team_members tm \
                   WHERE tm.workspace_id=t.workspace_id AND tm.team_id=t.id AND tm.user_id=$2))",
            )
            .bind(workspace)
            .bind(actor.user.id)
            .fetch_one(&mut *probe)
            .await?;
            probe.commit().await?;
            Ok(count.max(0) as u64)
        })
        .await;
        checks.push(match team_probe {
            Ok(count) => {
                counts.teams = Some(count);
                check("teams", "ok", format!("{count} visible team(s)."))
            }
            Err(reason) => check(
                "teams",
                "unavailable",
                failure_detail("Team count probe", reason),
            ),
        });

        let member_probe = bounded(async {
            let mut probe = self.probe_tx(actor, workspace).await?;
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM workspace_members WHERE workspace_id=$1 AND active",
            )
            .bind(workspace)
            .fetch_one(&mut *probe)
            .await?;
            probe.commit().await?;
            Ok(count.max(0) as u64)
        })
        .await;
        checks.push(match member_probe {
            Ok(count) => {
                counts.members = Some(count);
                check("members", "ok", format!("{count} active member(s)."))
            }
            Err(reason) => check(
                "members",
                "unavailable",
                failure_detail("Member count probe", reason),
            ),
        });

        let problem_probe = bounded(async {
            let mut probe = self.probe_tx(actor, workspace).await?;
            let rows = sqlx::query(
                "SELECT kind, state, error_code, count(*) AS occurrences, max(updated_at) AS last_seen_at \
                 FROM jobs WHERE workspace_id=$1 AND state IN ('blocked','dead_letter','retry_wait') \
                 GROUP BY kind, state, error_code \
                 ORDER BY last_seen_at DESC, kind, state, error_code NULLS FIRST LIMIT $2",
            )
            .bind(workspace)
            .bind(MARKER_LIMIT)
            .fetch_all(&mut *probe)
            .await?;
            let markers = rows
                .into_iter()
                .map(|row| {
                    Ok(DiagnosticMarker {
                        kind: bounded_label(row.try_get::<String, _>("kind")?),
                        state: bounded_label(row.try_get::<String, _>("state")?),
                        error_code: row
                            .try_get::<Option<String>, _>("error_code")?
                            .map(bounded_label),
                        occurrences: Some(row.try_get::<i64, _>("occurrences")?.max(0) as u64),
                        last_seen_at: row.try_get("last_seen_at")?,
                    })
                })
                .collect::<std::result::Result<Vec<_>, sqlx::Error>>()?;
            probe.commit().await?;
            Ok(markers)
        })
        .await;
        let mut open_problems = None;
        checks.push(match problem_probe {
            Ok(markers) => {
                let status = if markers.is_empty() {
                    "ok"
                } else {
                    "attention"
                };
                let detail = if markers.is_empty() {
                    "No blocked, dead-letter or waiting jobs.".to_string()
                } else {
                    format!("{} job problem group(s) found.", markers.len())
                };
                open_problems = Some(markers);
                check("open_problems", status, detail)
            }
            Err(reason) => check(
                "open_problems",
                "unavailable",
                failure_detail("Open-problem probe", reason),
            ),
        });

        let error_probe = bounded(async {
            let mut probe = self.probe_tx(actor, workspace).await?;
            let rows = sqlx::query(
                "SELECT kind, state, error_code, updated_at AS last_seen_at \
                 FROM jobs WHERE workspace_id=$1 AND error_code IS NOT NULL \
                 AND state IN ('blocked','dead_letter','retry_wait') \
                 ORDER BY updated_at DESC, id DESC LIMIT $2",
            )
            .bind(workspace)
            .bind(MARKER_LIMIT)
            .fetch_all(&mut *probe)
            .await?;
            let markers = rows
                .into_iter()
                .map(|row| {
                    Ok(DiagnosticMarker {
                        kind: bounded_label(row.try_get::<String, _>("kind")?),
                        state: bounded_label(row.try_get::<String, _>("state")?),
                        error_code: row
                            .try_get::<Option<String>, _>("error_code")?
                            .map(bounded_label),
                        occurrences: None,
                        last_seen_at: row.try_get("last_seen_at")?,
                    })
                })
                .collect::<std::result::Result<Vec<_>, sqlx::Error>>()?;
            probe.commit().await?;
            Ok(markers)
        })
        .await;
        let mut recent_errors = None;
        checks.push(match error_probe {
            Ok(markers) => {
                let status = if markers.is_empty() {
                    "ok"
                } else {
                    "attention"
                };
                let detail = if markers.is_empty() {
                    "No recent job error markers.".to_string()
                } else {
                    format!("{} recent job error marker(s).", markers.len())
                };
                recent_errors = Some(markers);
                check("recent_errors", status, detail)
            }
            Err(reason) => check(
                "recent_errors",
                "unavailable",
                failure_detail("Recent-error probe", reason),
            ),
        });

        Ok(WorkspaceDiagnostics {
            generated_at: Utc::now(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            build: bounded_label(
                option_env!("OPENTRACK_BUILD")
                    .unwrap_or("source")
                    .to_string(),
            ),
            profile: if cfg!(debug_assertions) {
                "debug".to_string()
            } else {
                "release".to_string()
            },
            checks,
            migrations,
            counts,
            open_problems,
            recent_errors,
        })
    }

    async fn probe_tx(
        &self,
        actor: &Actor,
        workspace: Uuid,
    ) -> std::result::Result<opentrack_store::Tx, sqlx::Error> {
        let mut tx = opentrack_store::begin(&self.pool).await?;
        opentrack_store::context(&mut tx, actor.user.id, Some(workspace)).await?;
        sqlx::query(
            "SELECT set_config('statement_timeout','1000',true),set_config('lock_timeout','500',true)",
        )
        .execute(&mut *tx)
        .await?;
        Ok(tx)
    }
}

async fn store_role(
    tx: &mut opentrack_store::Tx,
    actor: &Actor,
    workspace: Uuid,
) -> Result<String> {
    opentrack_store::workspace_role(tx, actor, workspace)
        .await
        .map_err(|_| Error::Unavailable)?
        .ok_or(Error::NotFound)
}

async fn bounded<T>(
    future: impl Future<Output = std::result::Result<T, sqlx::Error>>,
) -> std::result::Result<T, &'static str> {
    match timeout(PROBE_TIMEOUT, future).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(_)) => Err("failed"),
        Err(_) => Err("timed out"),
    }
}

fn check(key: &str, status: &str, detail: impl Into<String>) -> DiagnosticCheck {
    DiagnosticCheck {
        key: key.to_string(),
        status: status.to_string(),
        detail: detail.into(),
    }
}

fn failure_detail(probe: &str, reason: &str) -> String {
    if reason == "timed out" {
        format!("{probe} timed out within the time limit.")
    } else {
        format!("{probe} could not run.")
    }
}

fn bounded_label(value: String) -> String {
    value.chars().take(LABEL_LIMIT).collect()
}
