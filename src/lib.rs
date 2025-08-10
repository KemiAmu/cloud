use axum::Router;
use axum::extract::multipart::MultipartError;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use tracing::debug;

pub mod model;
pub mod token;

pub async fn serve(app: Router, port: u16) {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    debug!("listening on {}", listener.local_addr().unwrap());
    axum::serve(listener, app).await.unwrap();
}

//

pub struct MyBullshitError(pub StatusCode);

impl IntoResponse for MyBullshitError {
    fn into_response(self) -> Response {
        self.0.into_response()
    }
}

impl From<StatusCode> for MyBullshitError {
    fn from(code: StatusCode) -> Self {
        MyBullshitError(code)
    }
}

impl From<()> for MyBullshitError {
    fn from(_: ()) -> Self {
        MyBullshitError(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

impl From<std::io::Error> for MyBullshitError {
    fn from(_: std::io::Error) -> Self {
        MyBullshitError(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

impl From<MultipartError> for MyBullshitError {
    fn from(_: MultipartError) -> Self {
        MyBullshitError(StatusCode::BAD_REQUEST)
    }
}

impl From<axum::http::Error> for MyBullshitError {
    fn from(_: axum::http::Error) -> Self {
        MyBullshitError(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

// impl<T: Into<redb::Error>> From<T> for MyBullshitError {
//     fn from(_: T) -> Self {
//         MyBullshitError(StatusCode::INTERNAL_SERVER_ERROR)
//     }
// }

impl From<redb::TransactionError> for MyBullshitError {
    fn from(_: redb::TransactionError) -> Self {
        MyBullshitError(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

impl From<redb::TableError> for MyBullshitError {
    fn from(_: redb::TableError) -> Self {
        MyBullshitError(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

impl From<redb::StorageError> for MyBullshitError {
    fn from(_: redb::StorageError) -> Self {
        MyBullshitError(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

impl From<redb::CommitError> for MyBullshitError {
    fn from(_: redb::CommitError) -> Self {
        MyBullshitError(StatusCode::INTERNAL_SERVER_ERROR)
    }
}
