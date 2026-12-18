use crate::{ApiError, ApiState, Auth, csrf, payload};
use axum::{
    Json, Router,
    body::Body,
    extract::{Path, RawQuery, State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use opentrack_domain::{Error, IssueExportPreview, IssueExportRequest, IssueQuery, IssueQueryPage};
use uuid::Uuid;

pub(crate) fn routes() -> Router<ApiState> {
    Router::new()
        .route("/workspaces/{w}/issues/query", post(query))
        .route("/workspaces/{w}/issues/export", post(export))
        .route("/workspaces/{w}/issues/export/preview", post(preview))
}

fn reject_export_url_query(url_query: Option<String>) -> Result<(), ApiError> {
    if url_query.is_some_and(|query| !query.is_empty()) {
        return Err(Error::Invalid(
            "Send issue export fields in the JSON body, without URL query parameters".into(),
        )
        .into());
    }
    Ok(())
}

#[utoipa::path(post,path="/api/v1/workspaces/{w}/issues/query",params(("w"=Uuid,Path)),request_body=IssueQuery,
    description="Read-only structured issue query. Send query fields only in the JSON body; URL query parameters are rejected. No idempotency receipt is created. Query timezone defaults to UTC; relative dates and continuation cursors retain the server-recorded query clock.",
    responses((status=200,body=IssueQueryPage)))]
pub(crate) async fn query(
    State(state): State<ApiState>,
    Auth(actor): Auth,
    Path(workspace): Path<Uuid>,
    RawQuery(url_query): RawQuery,
    headers: HeaderMap,
    body: std::result::Result<Json<IssueQuery>, JsonRejection>,
) -> Result<Json<IssueQueryPage>, ApiError> {
    csrf(&state, &headers, &actor)?;
    if url_query.as_deref().is_some_and(|query| !query.is_empty()) {
        return Err(Error::Invalid(
            "Send structured issue query fields in the JSON body, without URL query parameters"
                .into(),
        )
        .into());
    }
    Ok(Json(
        state
            .app
            .query_issues(&actor, workspace, payload(body)?)
            .await?,
    ))
}

#[utoipa::path(post,operation_id="issue_export_preview",path="/api/v1/workspaces/{w}/issues/export/preview",params(("w"=Uuid,Path)),request_body=IssueExportRequest,
    description="Preview a bounded CSV issue export using the same structured filters, sorting and private-team visibility as issue queries. Send fields only in the JSON body; URL query parameters are rejected. Returns the capped row count, hard limit, overflow flag and resolved column headers without writing data.",
    responses((status=200,body=IssueExportPreview)))]
pub(crate) async fn preview(
    State(state): State<ApiState>,
    Auth(actor): Auth,
    Path(workspace): Path<Uuid>,
    RawQuery(url_query): RawQuery,
    headers: HeaderMap,
    body: std::result::Result<Json<IssueExportRequest>, JsonRejection>,
) -> Result<Json<IssueExportPreview>, ApiError> {
    csrf(&state, &headers, &actor)?;
    reject_export_url_query(url_query)?;
    Ok(Json(
        state
            .app
            .preview_issue_export(&actor, workspace, payload(body)?)
            .await?,
    ))
}

#[utoipa::path(post,operation_id="issue_export_csv",path="/api/v1/workspaces/{w}/issues/export",params(("w"=Uuid,Path)),request_body=IssueExportRequest,
    description="Download a bounded UTF-8 CSV issue export using explicit ordered columns, RFC 4180 quoting and CRLF records. Leading formula characters are neutralized. Applies the same structured filters, sorting and private-team visibility as issue queries, rejects exports above the hard row limit with a clear message, and rejects URL query parameters.",
    responses((status=200,description="CSV attachment with a stable header, UTF-8 encoding and CRLF records; no-store and nosniff apply",content_type="text/csv; charset=utf-8",body=String)))]
pub(crate) async fn export(
    State(state): State<ApiState>,
    Auth(actor): Auth,
    Path(workspace): Path<Uuid>,
    RawQuery(url_query): RawQuery,
    headers: HeaderMap,
    body: std::result::Result<Json<IssueExportRequest>, JsonRejection>,
) -> Result<Response, ApiError> {
    csrf(&state, &headers, &actor)?;
    reject_export_url_query(url_query)?;
    let csv = state
        .app
        .export_issues(&actor, workspace, payload(body)?)
        .await?;
    let length = HeaderValue::from_str(&csv.len().to_string()).map_err(|_| Error::Internal)?;
    let mut response = (
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/csv; charset=utf-8"),
            ),
            (
                header::CONTENT_DISPOSITION,
                HeaderValue::from_static("attachment; filename=\"issues.csv\""),
            ),
        ],
        Body::from(csv),
    )
        .into_response();
    response
        .headers_mut()
        .insert(header::CONTENT_LENGTH, length);
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox; default-src 'none'"),
    );
    Ok(response)
}
