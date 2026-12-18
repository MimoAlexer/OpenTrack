//! CSV export contracts use real PostgreSQL roles and the in-process router.
//! They cover explicit mapping, RFC 4180 encoding, formula neutralization,
//! filters, private-team ACLs, bounded overflow and header-only empty exports.
#[allow(dead_code)]
#[path = "../../opentrack-app/tests/support/mod.rs"]
mod support;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderMap, Request, StatusCode},
};
use opentrack_api::{ApiState, router};
use opentrack_domain::*;
use serde_json::{Value, json};
use std::{future::Future, path::PathBuf, sync::Arc};
use support::Harness;
use tower::ServiceExt;
use uuid::Uuid;

const ORIGIN: &str = "https://export.contract.invalid";
const PASSWORD: &str = "Synthetic export contract password 2026!";

fn req<T: serde::de::DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).unwrap()
}

#[derive(Clone)]
struct Client {
    cookie: String,
    csrf: String,
}
struct Fixture {
    actor: Actor,
    client: Client,
    workspace: Uuid,
    team: Uuid,
    router: Router,
}
impl Fixture {
    async fn new(h: &Harness) -> Self {
        let (session, cookie) = h
            .app
            .setup(req(json!({"setup_token":h.setup_token,
            "email":"owner@example.test","password":PASSWORD,"display_name":"Example Owner",
            "workspace_name":"Issue export contracts","team_name":"Public","team_key":"PUB"})))
            .await
            .unwrap();
        let actor = h.app.authenticate(&cookie).await.unwrap();
        let workspace = session.workspaces[0].id;
        let team = h.app.bootstrap(&actor, workspace).await.unwrap().teams[0].id;
        let client = Client {
            cookie: format!("opentrack_session={cookie}"),
            csrf: session.csrf_token,
        };
        let router = router(ApiState {
            app: h.app.clone(),
            attachments: None,
            origins: Arc::new(vec![ORIGIN.into()]),
            secure_cookie: true,
            static_dir: Arc::new(PathBuf::from("unused-contract-static")),
        });
        Self {
            actor,
            client,
            workspace,
            team,
            router,
        }
    }
    fn preview_path(&self) -> String {
        format!(
            "/api/v1/workspaces/{}/issues/export/preview",
            self.workspace
        )
    }
    fn export_path(&self) -> String {
        format!("/api/v1/workspaces/{}/issues/export", self.workspace)
    }
}

struct Reply {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}
impl Reply {
    #[track_caller]
    fn expect(&self, status: StatusCode) {
        assert_eq!(
            self.status,
            status,
            "{}",
            String::from_utf8_lossy(&self.body)
        );
        assert_eq!(self.headers["cache-control"], "no-store");
    }
    #[track_caller]
    fn invalid(&self) {
        self.expect(StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(self.headers["content-type"], "application/problem+json");
        let body = self.json();
        assert_eq!(body["code"], "validation_failed");
        assert!(body.get("data").is_none());
    }
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }
    fn text(&self) -> &str {
        std::str::from_utf8(&self.body).unwrap()
    }
}

async fn send(
    router: &Router,
    client: Option<&Client>,
    method: &str,
    path: &str,
    body: Option<&Value>,
    csrf: bool,
) -> Reply {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header("origin", ORIGIN);
    if let Some(client) = client {
        builder = builder.header("cookie", &client.cookie);
        if csrf {
            builder = builder.header("x-csrf-token", &client.csrf);
        }
    }
    if body.is_some() {
        builder = builder.header("content-type", "application/json");
    }
    let response = router
        .clone()
        .oneshot(
            builder
                .body(Body::from(
                    body.map(|value| serde_json::to_vec(value).unwrap())
                        .unwrap_or_default(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 8 * 1024 * 1024)
        .await
        .unwrap();
    Reply {
        status,
        headers,
        body: bytes.to_vec(),
    }
}

fn export_request(columns: &[&str], filter: Value) -> Value {
    json!({
        "version": 1,
        "filter": filter,
        "sort": "created",
        "archived": false,
        "timezone": "UTC",
        "columns": columns,
    })
}
fn predicate(field: &str, op: &str, value: Value) -> Value {
    json!({"kind":"predicate","field":field,"op":op,"value":value})
}
async fn issue(h: &Harness, f: &Fixture, team: Uuid, name: &str, extra: Value) -> Issue {
    let mut body = json!({"team_id":team,"title":name});
    for (key, value) in extra.as_object().unwrap() {
        body[key] = value.clone();
    }
    h.app
        .create_issue(
            &f.actor,
            f.workspace,
            &Uuid::new_v4().to_string(),
            req(body),
        )
        .await
        .unwrap()
}
async fn member(h: &Harness, f: &Fixture, name: &str) -> Client {
    let invitation = h
        .app
        .create_invitation(
            &f.actor,
            f.workspace,
            &format!("export-invite-{name}"),
            req(json!({"email":format!("{name}@example.test"),"role":"member"})),
        )
        .await
        .unwrap();
    let (session, cookie) = h
        .app
        .accept_invitation(
            None,
            req(json!({"token":invitation.token,
        "display_name":"Example Member","password":PASSWORD})),
        )
        .await
        .unwrap();
    Client {
        cookie: format!("opentrack_session={cookie}"),
        csrf: session.csrf_token,
    }
}
async fn contract<F, Fut>(case: F)
where
    F: FnOnce(Harness) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let h = Harness::with_connections(8).await;
    let copy = h.clone();
    let run = tokio::spawn(async move { case(copy).await }).await;
    h.cleanup().await;
    if let Err(error) = run {
        std::panic::resume_unwind(error.into_panic());
    }
}

#[tokio::test]
async fn csv_export_has_stable_mapping_rfc4180_quoting_and_formula_neutralization() {
    contract(mapping_and_encoding).await;
}
async fn mapping_and_encoding(h: Harness) {
    let f = Fixture::new(&h).await;
    let created = issue(
        &h,
        &f,
        f.team,
        "=1+1, \"quoted\"",
        json!({"description":"-cmd\n\"line\",two","priority":4}),
    )
    .await;
    let filter = predicate("priority", "eq", json!(4));
    let columns = ["title", "key", "description", "team"];
    let preview = send(
        &f.router,
        Some(&f.client),
        "POST",
        &f.preview_path(),
        Some(&export_request(&columns, filter.clone())),
        true,
    )
    .await;
    preview.expect(StatusCode::OK);
    let body = preview.json();
    assert_eq!(body["count"], 1);
    assert_eq!(body["limit"], 1000);
    assert_eq!(body["exceeds_limit"], false);
    assert_eq!(body["columns"], json!(columns));
    assert_eq!(body["headers"], json!(columns));

    let export = send(
        &f.router,
        Some(&f.client),
        "POST",
        &f.export_path(),
        Some(&export_request(&columns, filter)),
        true,
    )
    .await;
    export.expect(StatusCode::OK);
    assert_eq!(export.headers["content-type"], "text/csv; charset=utf-8");
    assert_eq!(
        export.headers["content-disposition"],
        "attachment; filename=\"issues.csv\""
    );
    assert_eq!(export.headers["x-content-type-options"], "nosniff");
    let expected = format!(
        "title,key,description,team\r\n\"'=1+1, \"\"quoted\"\"\",{},\"'-cmd\n\"\"line\"\",two\",PUB\r\n",
        created.key
    );
    assert_eq!(export.text(), expected);
    assert!(!export.body.starts_with(&[0xEF, 0xBB, 0xBF]));

    // A default request still resolves the complete stable mapping.
    let default_request = json!({"version":1,"filter":null});
    let preview = send(
        &f.router,
        Some(&f.client),
        "POST",
        &f.preview_path(),
        Some(&default_request),
        true,
    )
    .await;
    preview.expect(StatusCode::OK);
    assert_eq!(
        preview.json()["headers"],
        json!([
            "id",
            "key",
            "team",
            "title",
            "description",
            "status",
            "priority",
            "assignee",
            "labels",
            "estimate",
            "due_date",
            "created_at",
            "updated_at"
        ])
    );
}

#[tokio::test]
async fn export_filters_match_queries_and_empty_results_are_header_only() {
    contract(filters_and_empty).await;
}
async fn filters_and_empty(h: Harness) {
    let f = Fixture::new(&h).await;
    let alpha = issue(&h, &f, f.team, "Alpha filtered", json!({"priority":1})).await;
    let beta = issue(&h, &f, f.team, "Beta filtered", json!({"priority":2})).await;
    let columns = ["key", "title"];
    let mut request = export_request(&columns, predicate("priority", "eq", json!(1)));
    request["q"] = json!("Alpha");
    let preview = send(
        &f.router,
        Some(&f.client),
        "POST",
        &f.preview_path(),
        Some(&request),
        true,
    )
    .await;
    preview.expect(StatusCode::OK);
    assert_eq!(preview.json()["count"], 1);
    let export = send(
        &f.router,
        Some(&f.client),
        "POST",
        &f.export_path(),
        Some(&request),
        true,
    )
    .await;
    export.expect(StatusCode::OK);
    let csv = export.text();
    assert!(csv.contains(&alpha.key), "{csv}");
    assert!(!csv.contains(&beta.key), "{csv}");
    assert_eq!(csv.lines().count(), 2, "{csv}");

    let mut empty = export_request(&columns, Value::Null);
    empty["q"] = json!("definitely-no-matching-title");
    let preview = send(
        &f.router,
        Some(&f.client),
        "POST",
        &f.preview_path(),
        Some(&empty),
        true,
    )
    .await;
    preview.expect(StatusCode::OK);
    assert_eq!(preview.json()["count"], 0);
    assert_eq!(preview.json()["exceeds_limit"], false);
    let export = send(
        &f.router,
        Some(&f.client),
        "POST",
        &f.export_path(),
        Some(&empty),
        true,
    )
    .await;
    export.expect(StatusCode::OK);
    assert_eq!(export.text(), "key,title\r\n");
}

#[tokio::test]
async fn private_team_visibility_and_hidden_filter_targets_fail_closed() {
    contract(acl).await;
}
async fn acl(h: Harness) {
    let f = Fixture::new(&h).await;
    let peer = member(&h, &f, "export-member").await;
    let public = issue(&h, &f, f.team, "Visible public issue", json!({})).await;
    let private_team = h
        .app
        .create_team(
            &f.actor,
            f.workspace,
            "export-private-team",
            req(json!({"name":"Private export team","key":"HID","private":true})),
        )
        .await
        .unwrap()
        .id;
    let private = issue(
        &h,
        &f,
        private_team,
        "Secret private export issue",
        json!({}),
    )
    .await;
    let private_id = private.id.to_string();

    let preview = send(
        &f.router,
        Some(&peer),
        "POST",
        &f.preview_path(),
        Some(&export_request(
            &["id", "key", "team", "title"],
            Value::Null,
        )),
        true,
    )
    .await;
    preview.expect(StatusCode::OK);
    assert_eq!(preview.json()["count"], 1);
    let export = send(
        &f.router,
        Some(&peer),
        "POST",
        &f.export_path(),
        Some(&export_request(
            &["id", "key", "team", "title"],
            Value::Null,
        )),
        true,
    )
    .await;
    export.expect(StatusCode::OK);
    let csv = export.text();
    assert!(csv.contains(&public.key), "{csv}");
    assert!(csv.contains("Visible public issue"), "{csv}");
    assert!(!csv.contains(&private.key), "{csv}");
    assert!(!csv.contains("Secret private export issue"), "{csv}");
    assert!(!csv.contains("HID"), "{csv}");
    assert!(!csv.contains(&private_id), "{csv}");
    assert_eq!(csv.lines().count(), 2, "{csv}");

    for hidden in [
        export_request(&["key"], predicate("team", "eq", json!(private_team))),
        json!({
            "version":1,
            "filter":null,
            "team_id":private_team,
            "columns":["key"]
        }),
    ] {
        let denied = send(
            &f.router,
            Some(&peer),
            "POST",
            &f.preview_path(),
            Some(&hidden),
            true,
        )
        .await;
        denied.invalid();
        assert_eq!(
            denied.json()["detail"],
            "A selected filter value is unavailable; repair or clear that condition"
        );
        assert!(!denied.text().contains("Secret"));
        assert!(!denied.text().contains("HID"));
    }

    // The owner who is a member of the private team can export both rows.
    let owner_export = send(
        &f.router,
        Some(&f.client),
        "POST",
        &f.export_path(),
        Some(&export_request(&["key"], Value::Null)),
        true,
    )
    .await;
    owner_export.expect(StatusCode::OK);
    assert!(owner_export.text().contains(&private.key));
    assert!(owner_export.text().contains(&public.key));
}

#[tokio::test]
async fn exports_over_the_hard_limit_are_refused_with_a_clear_message() {
    contract(over_limit).await;
}
async fn over_limit(h: Harness) {
    let f = Fixture::new(&h).await;
    let seed = issue(&h, &f, f.team, "Bulk seed", json!({})).await;
    let mut tx = h.context(f.actor.user.id, f.workspace).await;
    sqlx::query(
        "INSERT INTO issues(id,workspace_id,team_id,created_by_user_id,number,title,description,status_id,priority,rank) \
         SELECT gen_random_uuid(),$1,$2,$3,10000+n,'Bulk issue '||n::text,'',$4,0,n::numeric*1024 FROM generate_series(1,1001) n",
    )
    .bind(f.workspace)
    .bind(f.team)
    .bind(f.actor.user.id)
    .bind(seed.status_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let request = export_request(&["id", "key"], Value::Null);
    let preview = send(
        &f.router,
        Some(&f.client),
        "POST",
        &f.preview_path(),
        Some(&request),
        true,
    )
    .await;
    preview.expect(StatusCode::OK);
    let body = preview.json();
    assert_eq!(body["count"], 1000);
    assert_eq!(body["limit"], 1000);
    assert_eq!(body["exceeds_limit"], true);

    let export = send(
        &f.router,
        Some(&f.client),
        "POST",
        &f.export_path(),
        Some(&request),
        true,
    )
    .await;
    export.invalid();
    assert_eq!(
        export.json()["detail"],
        "This CSV export is limited to 1000 issues. Narrow the filters and try again."
    );
    assert!(!export.text().contains("Bulk issue"));
}

#[tokio::test]
async fn export_requests_reject_unknown_columns_url_parameters_and_missing_csrf() {
    contract(invalid_transport).await;
}
async fn invalid_transport(h: Harness) {
    let f = Fixture::new(&h).await;
    let _source = issue(&h, &f, f.team, "Transport source", json!({})).await;
    for body in [
        export_request(&[], Value::Null),
        export_request(&["key", "key"], Value::Null),
        export_request(&["title; DROP TABLE issues"], Value::Null),
        json!({"version":1,"columns":["key"]}),
        json!({"version":2,"filter":null,"columns":["key"]}),
        json!({"version":1,"filter":null,"columns":["key"],"limit":50}),
    ] {
        let reply = send(
            &f.router,
            Some(&f.client),
            "POST",
            &f.preview_path(),
            Some(&body),
            true,
        )
        .await;
        reply.invalid();
    }
    for path in [
        format!("{}?q=ignored", f.preview_path()),
        format!("{}?filter=%7B%7D", f.export_path()),
    ] {
        let reply = send(
            &f.router,
            Some(&f.client),
            "POST",
            &path,
            Some(&export_request(&["key"], Value::Null)),
            true,
        )
        .await;
        reply.invalid();
    }
    send(
        &f.router,
        None,
        "POST",
        &f.preview_path(),
        Some(&export_request(&["key"], Value::Null)),
        true,
    )
    .await
    .expect(StatusCode::UNAUTHORIZED);
    send(
        &f.router,
        Some(&f.client),
        "POST",
        &f.export_path(),
        Some(&export_request(&["key"], Value::Null)),
        false,
    )
    .await
    .expect(StatusCode::FORBIDDEN);
}
