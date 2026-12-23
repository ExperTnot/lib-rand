//! JSON request bodies. What cannot be read is answered with 422.

use axum::body::Bytes;
use axum::extract::{FromRequest, Request};
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::error::ApiError;

/// A JSON object as `T`.
pub struct Body<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Body<T> {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, ApiError> {
        if !is_json(&request) {
            return Err(ApiError::Invalid("Expected a JSON body".to_owned()));
        }
        let data =
            Bytes::from_request(request, state)
                .await
                .map_err(|error| match error.status() {
                    StatusCode::PAYLOAD_TOO_LARGE => {
                        ApiError::refused(StatusCode::PAYLOAD_TOO_LARGE, "Request is too large")
                    }
                    _ => ApiError::bad("Could not read the request"),
                })?;
        let invalid = |error: serde_json::Error| ApiError::Invalid(error.to_string());
        let value: Value = serde_json::from_slice(&data).map_err(invalid)?;
        if !value.is_object() {
            return Err(ApiError::Invalid("Expected a JSON object".to_owned()));
        }
        T::deserialize(value).map(Self).map_err(invalid)
    }
}

fn is_json(request: &Request) -> bool {
    let content_type = request.headers().get(CONTENT_TYPE);
    let Some(content_type) = content_type.and_then(|value| value.to_str().ok()) else {
        return false;
    };
    let essence = content_type.split(';').next().unwrap_or_default();
    let essence = essence.trim().to_ascii_lowercase();
    essence
        .strip_prefix("application/")
        .is_some_and(|kind| kind == "json" || kind.ends_with("+json"))
}
