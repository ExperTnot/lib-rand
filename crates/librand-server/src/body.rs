//! JSON request bodies. Like the Python server, this accepts numbers and booleans written
//! as text and answers 422 to anything it cannot read.

use axum::body::Bytes;
use axum::extract::{FromRequest, Request};
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use librand_core::compat::to_int;
use serde::de::{DeserializeOwned, Error};
use serde::{Deserialize, Deserializer};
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

/// Reads a boolean the way it may be written in a query string.
#[must_use]
pub fn parse_flag(text: &str) -> Option<bool> {
    match text.to_ascii_lowercase().as_str() {
        "1" | "true" | "t" | "yes" | "y" | "on" => Some(true),
        "0" | "false" | "f" | "no" | "n" | "off" => Some(false),
        _ => None,
    }
}

pub fn flag<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    let value = Value::deserialize(deserializer)?;
    let flag = match &value {
        Value::Bool(flag) => Some(*flag),
        Value::String(text) => parse_flag(text),
        Value::Number(number) => match number.as_f64() {
            Some(0.0) => Some(false),
            Some(1.0) => Some(true),
            _ => None,
        },
        _ => None,
    };
    flag.ok_or_else(|| D::Error::custom(format!("not a boolean: {value}")))
}

fn whole(value: &Value) -> Option<i64> {
    let fraction = value.as_f64().is_some_and(|number| number.fract() != 0.0);
    (!fraction).then(|| to_int(value)).flatten()
}

pub fn number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
    let value = Value::deserialize(deserializer)?;
    whole(&value).ok_or_else(|| D::Error::custom(format!("not a whole number: {value}")))
}

pub fn numbers<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<i64>, D::Error> {
    let values = Vec::<Value>::deserialize(deserializer)?;
    let numbers: Option<_> = values.iter().map(whole).collect();
    numbers.ok_or_else(|| D::Error::custom("not a list of whole numbers"))
}
