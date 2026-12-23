//! Refusals and failures, answered as `{"detail": ...}`.

use std::borrow::Cow;

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use librand_core::{LibraryError, StoreError, ThumbError};
use serde_json::{Value, json};

#[derive(Debug)]
pub enum ApiError {
    /// Shown to the user as it is.
    Refused(StatusCode, Cow<'static, str>),
    /// A request the page would never send.
    Invalid(String),
    /// Our fault; the reason goes to the log.
    Internal(anyhow::Error),
}

pub type Reply = Result<Json<Value>, ApiError>;

impl ApiError {
    pub fn refused(status: StatusCode, detail: impl Into<Cow<'static, str>>) -> Self {
        Self::Refused(status, detail.into())
    }

    pub fn bad(detail: impl Into<Cow<'static, str>>) -> Self {
        Self::refused(StatusCode::BAD_REQUEST, detail)
    }

    pub fn missing(detail: impl Into<Cow<'static, str>>) -> Self {
        Self::refused(StatusCode::NOT_FOUND, detail)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, detail) = match self {
            Self::Refused(status, detail) => (status, json!(detail)),
            // The page shows a detail that is text, so this is a list.
            Self::Invalid(message) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                json!([{ "msg": message }]),
            ),
            Self::Internal(error) => {
                tracing::error!(error = format!("{error:#}"), "request failed");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!("Internal Server Error"),
                )
            }
        };
        (status, Json(json!({ "detail": detail }))).into_response()
    }
}

macro_rules! internal {
    ($($error:ty),+) => {
        $(impl From<$error> for ApiError {
            fn from(error: $error) -> Self {
                Self::Internal(error.into())
            }
        })+
    };
}
internal!(LibraryError, StoreError, ThumbError, std::io::Error);

/// The answer of requests that have nothing to tell.
pub fn done() -> Value {
    json!({ "ok": true })
}

/// Answers with JSON that is made as in [`blocking`].
pub async fn reply(work: impl FnOnce() -> Result<Value, ApiError> + Send + 'static) -> Reply {
    blocking(work).await.map(Json)
}

/// Runs work that touches the disk or the database without holding up other requests. It
/// is finished even when the client is gone.
pub async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|error| Err(ApiError::Internal(error.into())))
}
