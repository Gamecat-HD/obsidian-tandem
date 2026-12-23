//! Mitgliedschaften (app.js 1235-1237).
use crate::core::http::{api, enc, ApiError, Method, Opts};
use serde_json::{json, Value};

/// PUT spaces/{space}/members/{user} mit `{role}`; `quiet` unterdrückt den Toast.
pub async fn set_member(
    space: &str,
    user: &str,
    role: &str,
    quiet: bool,
) -> Result<Value, ApiError> {
    api(
        &format!("spaces/{}/members/{}", enc(space), enc(user)),
        Opts {
            method: Method::Put,
            body: Some(json!({ "role": role })),
            quiet,
            ..Default::default()
        },
    )
    .await
}

/// DELETE spaces/{space}/members/{user}.
pub async fn remove_member(space: &str, user: &str) -> Result<Value, ApiError> {
    api(
        &format!("spaces/{}/members/{}", enc(space), enc(user)),
        Opts {
            method: Method::Delete,
            ..Default::default()
        },
    )
    .await
}
