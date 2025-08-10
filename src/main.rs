use axum::Json;
use axum::body::Body;
use axum::extract::{Extension, Multipart, Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post};
use redb::{Database, ReadableTable as _};
use std::collections::HashMap;
use std::fs::Metadata;
use std::sync::Arc;
use tokio::io::AsyncWriteExt as _;
use tokio_util::io::ReaderStream;

use cloud::MyBullshitError;
use cloud::model::{FileIndex, UserData, UserDataResponse};
use cloud::token::Token;

pub const USER_TABLE: redb::TableDefinition<&str, UserData> = redb::TableDefinition::new("user");
pub const COUNTER: redb::TableDefinition<(), u64> = redb::TableDefinition::new("counter");

#[tokio::main]
async fn main() {
    use axum::extract::DefaultBodyLimit;
    use axum::middleware::from_fn;

    let db = Database::create("data.redb").unwrap();

    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .without_time() // systemd it
        .init();

    let app = axum::Router::new()
        .route("/api/private/user", get(user_handler))
        //
        .route("/api/user", get(get_self))
        .route("/api/user/{id}", get(get_user))
        .route("/api/auth", post(auth_handler))
        .route("/api/classify/{id}", post(classify_handler))
        .route("/api/delete/{id}", delete(delete_handler))
        .route("/api/download/{user_id}/{file_id}", get(download_handler))
        .route("/api/upload", post(upload_handler))
        //
        .route("/", get(async || Html(include_str!("pages/home.html"))))
        .route("/{_}", get(async || Html(include_str!("pages/user.html"))))
        .fallback(async || (StatusCode::NOT_FOUND, Html(include_str!("pages/404.html"))))
        //
        .with_state(Arc::new(db))
        .layer(from_fn(cloud::token::token_middleware))
        .layer(DefaultBodyLimit::max(10 * 1024 * 1024 * 1024));

    cloud::serve(app, 3001).await;
}

// functions

async fn classify_handler(
    State(db): State<Arc<Database>>,
    Extension(auth): Extension<Option<String>>,
    Path(id): Path<String>,
    Json(class): Json<String>,
) -> Result<impl IntoResponse, MyBullshitError> {
    let user_id = auth.ok_or(StatusCode::UNAUTHORIZED)?;
    let write_txn = db.begin_write()?;
    {
        let mut table = write_txn.open_table(USER_TABLE)?;
        let mut user_data = table
            .get(&user_id.as_str())?
            .ok_or(StatusCode::NOT_FOUND)?
            .value();
        let file: &mut FileIndex = user_data
            .files
            .iter_mut()
            .find(|f| f.id == id)
            .ok_or(StatusCode::NOT_FOUND)?;
        tracing::info!("classified file: user_id={user_id}, file_id={id}, class={class}");
        file.class = class;
        table.insert(&user_id.as_str(), &user_data)?;
    }
    write_txn.commit()?;
    Ok(StatusCode::OK)
}

async fn delete_handler(
    State(db): State<Arc<Database>>,
    Extension(auth): Extension<Option<String>>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, MyBullshitError> {
    let user_id = auth.ok_or(StatusCode::UNAUTHORIZED)?;
    let write_txn = db.begin_write()?;
    {
        let mut table = write_txn.open_table(USER_TABLE)?;
        let mut user_data = table
            .get(&user_id.as_str())?
            .ok_or(StatusCode::NOT_FOUND)?
            .value();
        let file_index = user_data
            .files
            .iter()
            .position(|f| f.id == id)
            .ok_or(StatusCode::NOT_FOUND)?;
        user_data.files.remove(file_index);
        tokio::fs::remove_file(format!("files/{user_id}/{id}")).await?;
        table.insert(&user_id.as_str(), &user_data)?;
    }
    write_txn.commit()?;
    tracing::info!("deleted file: user_id={user_id}, file_id={id}");
    Ok(StatusCode::OK)
}

// upload & download

async fn upload_handler(
    State(db): State<Arc<Database>>,
    Extension(auth): Extension<Option<String>>,
    mut multipart: Multipart,
) -> Result<impl IntoResponse, MyBullshitError> {
    let user_id = auth.ok_or(StatusCode::UNAUTHORIZED)?;
    let mut user_data = get_user_data(&db, &user_id)?;
    tokio::fs::create_dir_all(format!("files/{user_id}")).await?;

    while let Some(mut field) = multipart.next_field().await? {
        let name: String = field.file_name().ok_or(StatusCode::BAD_REQUEST)?.into();
        let id: String = increment_counter(&db)?;

        let mut file = tokio::fs::File::create(format!("files/{user_id}/{id}")).await?;
        while let Some(chunk) = field.chunk().await? {
            file.write_all(&chunk).await?;
        }

        tracing::info!("uploading file: user_id={user_id}, file_id={id}, name={name}");
        user_data.files.push(FileIndex {
            id,
            name,
            class: String::new(),
            time: time::UtcDateTime::now().unix_timestamp(),
        });
    }

    let write_txn = db.begin_write()?;
    write_txn
        .open_table(USER_TABLE)?
        .insert(&user_id.as_str(), &user_data)?;
    write_txn.commit()?;
    Ok(StatusCode::OK)
}

async fn download_handler(
    State(db): State<Arc<Database>>,
    Extension(auth): Extension<Option<String>>,
    Path((user_id, file_id)): Path<(String, String)>,
) -> Result<Response, MyBullshitError> {
    let user_data = get_user_data(&db, &user_id)?;
    let file_index = user_data
        .files
        .iter()
        .find(|f| f.id == file_id)
        .ok_or(StatusCode::NOT_FOUND)?;

    if file_index.class != "Public" && auth.as_ref() != Some(&user_id) {
        return Err(StatusCode::FORBIDDEN.into());
    }

    let file = tokio::fs::File::open(format!("files/{user_id}/{file_id}")).await?;
    let metadata: Metadata = file.metadata().await?;

    tracing::info!("downloading file: user_id={user_id}, file_id={file_id}");
    let content_disposition = format!(
        "attachment; filename=\"{}\"",
        file_index.name.replace('"', "%22") // TODO FIXME
    );
    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_DISPOSITION, content_disposition)
        .header(header::CONTENT_LENGTH, metadata.len())
        .body(Body::from_stream(ReaderStream::new(file)))?)
}

// auth & user

async fn auth_handler(
    State(db): State<Arc<Database>>,
    Json((id, password)): Json<(String, String)>,
) -> Result<Json<String>, MyBullshitError> {
    get_user_data(&db, &id)?.verify_password(&password)?;
    tracing::info!("user authenticated: {id}");
    Ok(Json(String::try_from(Token::new(id))?))
}

async fn get_user(
    State(db): State<Arc<Database>>,
    Path(id): Path<String>,
) -> Result<Json<UserDataResponse>, MyBullshitError> {
    let mut user = get_user_data(&db, &id)?;
    user.files.retain(|file| file.class == "Public");
    Ok(user.pack(id))
}

async fn get_self(
    State(db): State<Arc<Database>>,
    Extension(auth): Extension<Option<String>>,
) -> Result<Json<UserDataResponse>, MyBullshitError> {
    let id = auth.ok_or(StatusCode::UNAUTHORIZED)?;
    get_user_data(&db, &id).map(|u| u.pack(id))
}

// util

fn get_user_data(db: &Arc<Database>, id: &str) -> Result<UserData, MyBullshitError> {
    let user = db.begin_read()?.open_table(USER_TABLE)?.get(id)?;
    user.ok_or(StatusCode::NOT_FOUND.into()).map(|u| u.value())
}

// NOTE: redb design doc 开篇指明其事务控制采用串行化
//       redb Issues #30 等待异步功能，最短事务且避免异步切换
fn increment_counter(db: &Database) -> Result<String, MyBullshitError> {
    let txn = db.begin_write()?;
    let mut table = txn.open_table(COUNTER)?;
    let id = table.get(&())?.map_or(0, |v| v.value());
    table.insert(&(), id + 1)?;
    drop(table);
    txn.commit()?;
    tracing::info!("generated file id: {id}");
    Ok(format!("{id:x}"))
}

// GET /api/private/user?add=user_id&pwd=password
// GET /api/private/user?rm=user_id

// GET /api/private/user?add=cmy&pwd=114514

async fn user_handler(
    State(db): State<Arc<Database>>,
    query: Query<HashMap<String, String>>,
) -> Result<StatusCode, MyBullshitError> {
    let txn = db.begin_write()?;
    let mut table = txn.open_table(USER_TABLE)?;
    if let (Some(user_id), Some(pwd)) = (query.get("add"), query.get("pwd")) {
        table.insert(user_id.as_str(), &UserData::new(pwd))?;
    } else if let Some(user_id) = query.get("rm") {
        table.remove(user_id.as_str())?;
    } else {
        return Ok(StatusCode::BAD_REQUEST);
    }
    drop(table);
    txn.commit()?;
    tracing::info!("user operation: {:?}", query);
    Ok(StatusCode::OK)
}
