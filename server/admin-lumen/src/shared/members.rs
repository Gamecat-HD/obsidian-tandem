//! Mitgliedschaften (app.js 1235-1237).
use crate::core::http::ApiError;
use serde_json::Value;

/// PUT spaces/{space}/members/{user} mit `{role}`; `quiet` unterdrückt den Toast.
pub async fn set_member(space: &str, user: &str, role: &str, quiet: bool) -> Result<Value, ApiError> {
    todo!()
}
pub async fn remove_member(space: &str, user: &str) -> Result<Value, ApiError> {
    todo!()
}
