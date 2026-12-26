//! One error type: an HTTP status and a sentence that can be shown to the user.
use axum::{http::StatusCode, response::IntoResponse, Json};

#[derive(Debug)]
pub struct Error {
    pub status: u16,
    pub msg: String,
    /// The request goes through if the user confirms it.
    pub confirm: bool,
}
pub type Res<T> = Result<T, Error>;

pub fn fail(status: u16, msg: impl Into<String>) -> Error {
    Error { status, msg: msg.into(), confirm: false }
}
pub fn ask(msg: impl Into<String>) -> Error {
    Error { confirm: true, ..fail(409, msg) }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.msg)
    }
}

/// Unexpected failures are logged in full and shown to the user in general terms.
macro_rules! internal {
    ($($t:ty),*) => {$(
        impl From<$t> for Error {
            fn from(e: $t) -> Self {
                eprintln!("internal error: {e}");
                fail(500, "Something went wrong on the server. Its log has the details.")
            }
        }
    )*};
}
internal!(
    redb::DatabaseError, redb::TransactionError, redb::TableError, redb::StorageError,
    redb::CommitError, serde_json::Error, std::io::Error, tokio::task::JoinError
);

impl IntoResponse for Error {
    fn into_response(self) -> axum::response::Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        (status, Json(serde_json::json!({ "error": self.msg, "confirm": self.confirm }))).into_response()
    }
}
