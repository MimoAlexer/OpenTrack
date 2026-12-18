//! Native CSV export destination. Raw CSV bytes never cross IPC: the renderer
//! selects the workspace and export body; Rust posts to the fixed export route
//! and streams the verified response into a private file chosen by the user.
use crate::{
    attachments::files::DownloadTarget,
    links::ServerOrigin,
    protocol::{self, NativeError},
    state::Runtime,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::future::Future;
use std::path::PathBuf;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

pub const MAX_EXPORT_BYTES: u64 = 100 * 1024 * 1024;
const MAX_EXPORT_BODY_BYTES: usize = 1024 * 1024;
const EXPORT_FILENAME: &str = "issues.csv";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportDownloadRequest {
    pub expected_generation: String,
    pub workspace_id: Uuid,
    pub body: Value,
}

#[derive(Debug, Serialize)]
pub struct ExportDownloadReply {
    pub saved: bool,
    pub generation: String,
}

impl Runtime {
    /// The chooser closure is provided by native Rust, never by the renderer.
    /// The caller cannot choose a destination path, HTTP method or route.
    pub async fn download_issue_export<F, Fut>(
        &self,
        request: ExportDownloadRequest,
        choose: F,
    ) -> Result<ExportDownloadReply, NativeError>
    where
        F: FnOnce(String) -> Fut,
        Fut: Future<Output = Option<PathBuf>>,
    {
        let generation = protocol::generation(&request.expected_generation)?;
        if !request.body.is_object() {
            return Err(NativeError::invalid());
        }
        let body = serde_json::to_vec(&request.body).map_err(|_| NativeError::invalid())?;
        if body.is_empty() || body.len() > MAX_EXPORT_BODY_BYTES {
            return Err(NativeError::invalid());
        }
        let _dialog = self
            .attachment_dialog_permit(&request.expected_generation)
            .await?;
        let (server, _operation, cancel) = {
            let mut inner = self.inner.lock().await;
            inner.check(generation)?;
            let server = inner.selected()?;
            let (guard, cancel) = inner.attachments.start_operation(Uuid::new_v4())?;
            (server, guard, cancel)
        };
        let Some(destination) = choose(EXPORT_FILENAME.to_owned()).await else {
            return Ok(ExportDownloadReply {
                saved: false,
                generation: generation.to_string(),
            });
        };
        self.inner.lock().await.check(generation)?;
        let mut cancellation = cancel.clone();
        let operation = async {
            let token = self.attachment_token(generation, &server).await?;
            let origin = ServerOrigin::parse(&server.origin).map_err(|_| NativeError::invalid())?;
            let mut response = self
                .transport
                .download_issue_export(&origin, request.workspace_id, body, &token)
                .await?;
            let status = response.status().as_u16();
            if status == 401 {
                self.clear_credential(
                    generation,
                    &server,
                    Some(NativeError::new(
                        "session_expired",
                        "Your session ended. Sign in again to continue.",
                        false,
                    )),
                    None,
                )
                .await?;
                return Err(NativeError::new(
                    "export_unavailable",
                    "Sign in again before downloading the CSV export.",
                    false,
                ));
            }
            if status != 200 {
                return Err(export_error(status));
            }
            let content_type = response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok())
                .unwrap_or("")
                .split(';')
                .next()
                .unwrap_or("")
                .trim();
            if content_type != "text/csv" {
                return Err(NativeError::server());
            }
            let length = response
                .content_length()
                .filter(|length| *length > 0)
                .ok_or_else(NativeError::server)?;
            if length > MAX_EXPORT_BYTES {
                return Err(NativeError::new(
                    "export_too_large",
                    "The CSV export is too large to save.",
                    false,
                ));
            }
            self.inner.lock().await.check(generation)?;
            let (target, file) = self
                .attachment_file_task(move || DownloadTarget::create(destination))
                .await?;
            let mut file = tokio::fs::File::from_std(file);
            let mut received = 0_u64;
            while let Some(chunk) = response.chunk().await.map_err(|_| NativeError::network())? {
                received += chunk.len() as u64;
                if received > length || received > MAX_EXPORT_BYTES {
                    return Err(export_incomplete());
                }
                file.write_all(&chunk)
                    .await
                    .map_err(|_| export_file_error())?;
            }
            if received != length {
                return Err(export_incomplete());
            }
            file.flush().await.map_err(|_| export_file_error())?;
            let file = file.into_std().await;
            let target = self
                .attachment_file_task(move || target.prepare(file))
                .await?;
            // Serialize the final short publish with connection changes. Nothing
            // is published after a completed generation switch or cancellation.
            let inner = self.inner.lock().await;
            inner.check(generation)?;
            if *cancel.borrow() {
                return Err(cancelled_export());
            }
            self.attachment_file_task(move || target.publish()).await?;
            drop(inner);
            Ok(ExportDownloadReply {
                saved: true,
                generation: generation.to_string(),
            })
        };
        tokio::select! { biased;
            _ = wait_cancelled(&mut cancellation) => Err(cancelled_export()),
            result = operation => result,
        }
    }
}

async fn wait_cancelled(receiver: &mut tokio::sync::watch::Receiver<bool>) {
    while !*receiver.borrow_and_update() {
        if receiver.changed().await.is_err() {
            return;
        }
    }
}

fn export_error(status: u16) -> NativeError {
    match status {
        400 | 409 | 422 => NativeError::new(
            "export_refused",
            "The CSV export could not be created. Narrow the filters and try again.",
            false,
        ),
        403 | 404 => NativeError::new(
            "export_unavailable",
            "The CSV export is not available for this account.",
            false,
        ),
        _ => NativeError::new(
            "export_failed",
            "The CSV export could not be created. Try again.",
            true,
        ),
    }
}

fn export_incomplete() -> NativeError {
    NativeError::new(
        "export_incomplete",
        "The CSV export was incomplete. No file was saved.",
        true,
    )
}

fn export_file_error() -> NativeError {
    NativeError::new(
        "export_file_error",
        "The CSV export could not be saved. Choose the destination again.",
        false,
    )
}

fn cancelled_export() -> NativeError {
    NativeError::new(
        "export_cancelled",
        "Export cancelled because the connection changed. No file was saved.",
        false,
    )
}
