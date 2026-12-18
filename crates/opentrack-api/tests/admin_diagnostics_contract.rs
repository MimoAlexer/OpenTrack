//! Admin diagnostics contracts use real PostgreSQL roles and the in-process router.
//! They cover admin access, non-admin 403, foreign-workspace 404, private-team
//! count isolation, bounded markers, secret-free payloads and failed-probe status.
#[allow(dead_code)]
mod support;

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use opentrack_domain::*;
use serde_json::{Value, json};
use std::future::Future;
use support::Harness;
use tower::ServiceExt;
use url::Url;
use uuid::Uuid;

const ORIGIN: &str = "https://diagnostics.contract.invalid";
const PASSWORD: &str = "Synthetic diagnostics contract password 2026!";

fn req<T: serde::de::DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).unwrap()
}

#[derive(Clone)]
struct Client {
    cookie: String,
}

struct Fixture {
    owner: Actor,
    owner_client: Client,
    workspace: Uuid,
    public_team: Uuid,
    private_team: Uuid,
}

impl Fixture {
    async fn new(h: &Harness) -> Self {
        let (session, cookie) = h
            .app()
            .setup(req(json!({
                "setup_token": h.setup_token,
                "email": "owner@example.test",
                "password": PASSWORD,
                "display_name": "Example Owner",
                "workspace_name": "Diagnostics contracts",
                "team_name": "Public",
                "team_key": "PUB"
            })))
            .await
            .unwrap();
        let owner = h.app().authenticate(&cookie).await.unwrap();
        let workspace = session.workspaces[0].id;
        let public_team = h.app().bootstrap(&owner, workspace).await.unwrap().teams[0].id;
        let private_team = h
            .app()
            .create_team(
                &owner,
                workspace,
                &Uuid::new_v4().to_string(),
                req(json!({"name": "Private diagnostics team", "key": "SEC", "private": true})),
            )
            .await
            .unwrap()
            .id;
        Self {
            owner,
            owner_client: Client {
                cookie: format!("opentrack_session={cookie}"),
            },
            workspace,
            public_team,
            private_team,
        }
    }

    fn path(&self, workspace: Uuid) -> String {
        format!("/workspaces/{workspace}/diagnostics")
    }
}

async fn invite(h: &Harness, f: &Fixture, name: &str, role: &str) -> Client {
    let invitation = h
        .app()
        .create_invitation(
            &f.owner,
            f.workspace,
            &format!("diagnostics-invite-{name}"),
            req(json!({"email": format!("{name}@example.test"), "role": role})),
        )
        .await
        .unwrap();
    let (session, cookie) = h
        .app()
        .accept_invitation(
            None,
            req(json!({
                "token": invitation.token,
                "display_name": format!("Example {name}"),
                "password": PASSWORD
            })),
        )
        .await
        .unwrap();
    assert_eq!(session.user.email, format!("{name}@example.test"));
    Client {
        cookie: format!("opentrack_session={cookie}"),
    }
}

async fn issue(h: &Harness, f: &Fixture, team: Uuid, title: &str) {
    h.app()
        .create_issue(
            &f.owner,
            f.workspace,
            &Uuid::new_v4().to_string(),
            req(json!({"team_id": team, "title": title})),
        )
        .await
        .unwrap();
}

async fn get(h: &Harness, client: &Client, path: &str) -> (StatusCode, String, Value) {
    let request = Request::builder()
        .method("GET")
        .uri(format!("/api/v1{path}"))
        .header("cookie", &client.cookie)
        .header("origin", ORIGIN)
        .body(Body::empty())
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    assert_eq!(response.headers()["cache-control"], "no-store");
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .unwrap();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    let body = serde_json::from_str(&text).unwrap_or(Value::Null);
    (status, text, body)
}

async fn seed_dead_letters(h: &Harness, f: &Fixture) {
    let mut tx = h.workspace_tx(f.workspace, f.owner.user.id).await;
    for index in 0..12 {
        sqlx::query(
            "INSERT INTO jobs(workspace_id,id,kind,requested_by,state,error_code,dedupe_key,finished_at,updated_at) \
             VALUES($1,$2,'workflow.status_replace',$3,'dead_letter','effect_failed',$4,clock_timestamp(),clock_timestamp()-($5 * interval '1 second'))",
        )
        .bind(f.workspace)
        .bind(Uuid::new_v4())
        .bind(f.owner.user.id)
        .bind(format!("diagnostics-dead-letter-{index}"))
        .bind(index)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}

fn check<'a>(body: &'a Value, key: &str) -> &'a Value {
    body["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["key"] == key)
        .unwrap_or_else(|| panic!("missing check {key}"))
}

async fn contract<F, Fut>(case: F)
where
    F: FnOnce(Harness) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let h = Harness::new().await;
    let copy = h.clone();
    let run = tokio::spawn(async move { case(copy).await }).await;
    h.cleanup().await;
    if let Err(error) = run {
        std::panic::resume_unwind(error.into_panic());
    }
}

#[tokio::test]
async fn admin_sees_bounded_private_team_safe_diagnostics_without_secrets() {
    contract(admin_diagnostics).await;
}

async fn admin_diagnostics(h: Harness) {
    let f = Fixture::new(&h).await;
    let admin = invite(&h, &f, "admin", "admin").await;
    let _member = invite(&h, &f, "member", "member").await;
    issue(&h, &f, f.public_team, "Public issue").await;
    issue(&h, &f, f.private_team, "Private team issue").await;
    seed_dead_letters(&h, &f).await;

    let (status, owner_text, owner) = get(&h, &f.owner_client, &f.path(f.workspace)).await;
    assert_eq!(status, StatusCode::OK, "{owner_text}");
    assert!(owner_text.len() < 16 * 1024);
    assert_eq!(owner["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(owner["profile"], "debug");
    assert_eq!(owner["checks"].as_array().unwrap().len(), 7);
    for key in [
        "database",
        "migrations",
        "issues",
        "teams",
        "members",
        "open_problems",
        "recent_errors",
    ] {
        assert!(
            owner["checks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["key"] == key)
        );
    }
    assert_eq!(check(&owner, "database")["status"], "ok");
    assert_eq!(check(&owner, "migrations")["status"], "ok");
    assert_eq!(check(&owner, "issues")["status"], "ok");
    assert_eq!(check(&owner, "open_problems")["status"], "attention");
    assert_eq!(check(&owner, "recent_errors")["status"], "attention");
    assert_eq!(owner["migrations"]["schema_current"], true);
    assert_eq!(owner["migrations"]["pending"], 0);
    assert_eq!(owner["migrations"]["failed"], 0);
    assert_eq!(owner["counts"]["issues"], 2);
    assert_eq!(owner["counts"]["teams"], 2);
    assert_eq!(owner["counts"]["members"], 3);
    let problems = owner["open_problems"].as_array().unwrap();
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0]["kind"], "workflow.status_replace");
    assert_eq!(problems[0]["state"], "dead_letter");
    assert_eq!(problems[0]["error_code"], "effect_failed");
    assert_eq!(problems[0]["occurrences"], 12);
    let object = problems[0].as_object().unwrap();
    assert!(object.keys().all(|key| {
        ["kind", "state", "error_code", "occurrences", "last_seen_at"].contains(&key.as_str())
    }));
    let recent = owner["recent_errors"].as_array().unwrap();
    assert_eq!(recent.len(), 10);
    for marker in recent {
        let object = marker.as_object().unwrap();
        assert!(object.keys().all(|key| {
            ["kind", "state", "error_code", "occurrences", "last_seen_at"].contains(&key.as_str())
        }));
        assert!(marker.get("id").is_none());
        assert!(marker.get("requested_by").is_none());
    }

    // A workspace admin who is not a member of the private team must not see it
    // in counts, and its name or member data must not appear in the payload.
    let (status, admin_text, admin_body) = get(&h, &admin, &f.path(f.workspace)).await;
    assert_eq!(status, StatusCode::OK, "{admin_text}");
    assert_eq!(admin_body["counts"]["issues"], 1);
    assert_eq!(admin_body["counts"]["teams"], 1);
    assert_eq!(admin_body["counts"]["members"], 3);
    assert_eq!(
        check(&admin_body, "issues")["detail"],
        "1 visible issue(s)."
    );
    for forbidden in [
        "owner@example.test",
        "admin@example.test",
        "member@example.test",
        "Private diagnostics team",
        "Private team issue",
        "Public issue",
        PASSWORD,
        "password",
        "opentrack_session",
        "postgres://",
        "postgresql://",
        "requested_by",
        "SELECT 1",
        "_sqlx_migrations",
    ] {
        assert!(
            !owner_text.contains(forbidden),
            "diagnostics leaked {forbidden:?}: {owner_text}"
        );
        assert!(
            !admin_text.contains(forbidden),
            "diagnostics leaked {forbidden:?}: {admin_text}"
        );
    }
}

#[tokio::test]
async fn non_admin_is_forbidden_and_foreign_workspace_is_not_found() {
    contract(access_control).await;
}

async fn access_control(h: Harness) {
    let f = Fixture::new(&h).await;
    let admin = invite(&h, &f, "admin", "admin").await;
    let member = invite(&h, &f, "member", "member").await;
    let viewer = invite(&h, &f, "viewer", "viewer").await;
    let organization = h.app().organizations(&f.owner).await.unwrap()[0].id;
    let other = h
        .app()
        .create_workspace(
            &f.owner,
            "diagnostics-other-workspace",
            req(json!({
                "organization_id": organization,
                "name": "Other diagnostics workspace",
                "team_name": "Other",
                "team_key": "OTH"
            })),
        )
        .await
        .unwrap()
        .id;

    let (status, body, _) = get(&h, &member, &f.path(f.workspace)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body, _) = get(&h, &viewer, &f.path(f.workspace)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body, _) = get(&h, &admin, &f.path(f.workspace)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // The invited member belongs to the first workspace only. Even a valid
    // foreign workspace must look absent rather than forbidden.
    let (status, body, _) = get(&h, &member, &f.path(other)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let (status, body, _) = get(&h, &f.owner_client, &f.path(Uuid::new_v4())).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn failed_probe_is_a_status_line_without_failing_the_diagnosis() {
    contract(failed_probe).await;
}

async fn failed_probe(h: Harness) {
    let f = Fixture::new(&h).await;
    let (status, body, _) = get(&h, &f.owner_client, &f.path(f.workspace)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let runtime = Url::parse(&std::env::var("OPENTRACK_TEST_DATABASE_URL").unwrap()).unwrap();
    let role = runtime.username().replace('"', "\"\"");
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "REVOKE SELECT ON _sqlx_migrations FROM \"{role}\""
    )))
    .execute(h.owner_pool())
    .await
    .unwrap();

    let (status, text, body) = get(&h, &f.owner_client, &f.path(f.workspace)).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let migrations = check(&body, "migrations");
    assert_eq!(migrations["status"], "unavailable");
    assert_eq!(migrations["detail"], "Migrations probe could not run.");
    assert_eq!(body["migrations"]["current_version"], Value::Null);
    assert_eq!(body["migrations"]["pending"], Value::Null);
    assert_eq!(body["migrations"]["failed"], Value::Null);
    assert_eq!(body["migrations"]["schema_current"], Value::Null);
    assert_eq!(check(&body, "database")["status"], "ok");
    assert_eq!(check(&body, "teams")["status"], "ok");
    assert_eq!(body["counts"]["teams"], 2);
    assert_eq!(body["counts"]["members"], 1);
    assert_eq!(body["checks"].as_array().unwrap().len(), 7);
    assert!(!text.contains("permission denied"));
    assert!(!text.contains("_sqlx_migrations"));
}
