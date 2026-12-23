use aws_sdk_s3::{
    Client as S3Client,
    config::{BehaviorVersion, Credentials, Region},
    error::DisplayErrorContext,
    presigning::PresigningConfig,
    primitives::ByteStream,
};
use axum::{
    Extension, Json,
    body::Bytes,
    extract::{self, Query},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use bcrypt::{DEFAULT_COST, hash, verify};
use bens_chat_shared::{Connect4, Position};
use serde::Deserialize;
use serde_json::{Value, json};
use socketioxide::SocketIo;
use sqlx::PgPool;
use std::{env, result::Result};
use uuid::Uuid;

use crate::{auth, auth::AuthUser, data, models::*};

pub async fn health() -> String {
    "healthy".to_string()
}

#[derive(Debug, Deserialize)]
pub struct MessageName {
    name: String,
}
pub async fn update_connect(
    extract::State(pool): extract::State<PgPool>,
    Extension(auth_user): Extension<AuthUser>,
    Query(name): Query<MessageName>,
    Json(positsion): Json<Position>,
) -> Json<Value> {
    let query = r#"
      SELECT *
      FROM messages
      WHERE content->>'name' = $1
      ORDER BY sent_at DESC
      LIMIT 1;
     "#;
    let result = sqlx::query_as::<_, Message>(query)
        .bind(&name.name)
        .fetch_one(&pool)
        .await;
    let msg = match result {
        Ok(r) => r,
        Err(_e) => {
            panic!("error geting message")
        }
    };
    let board = msg.content;
    let mut board_value = board.clone();
    if let Some(winner_entry) = board_value.get_mut("winner") {
        if winner_entry.is_null() {
            *winner_entry = serde_json::Value::String("GameStillGoing".to_string());
        }
    } else {
        board_value["winner"] = serde_json::Value::String("GameStillGoing".to_string());
    }

    let board = match serde_json::from_value::<Connect4>(board_value) {
        Ok(c) => c,
        Err(e) => {
            panic!("error converting to Conenct4: {}", e);
        }
    };
    let new_board = board.update(positsion.content, auth_user.username.clone());
    let new_board_json = serde_json::to_value(&new_board).unwrap();

    let query = r#"
 UPDATE messages
  SET content = $1
  WHERE message_id = (
      SELECT message_id
      FROM messages
      WHERE content->>'name' = $2
      ORDER BY sent_at DESC
      LIMIT 1
  );
"#;
    let result = sqlx::query(query)
        .bind(new_board_json)
        .bind(&name.name)
        .bind(auth_user.username)
        .execute(&pool)
        .await;
    match result {
        Ok(_r) => Json(json!({ "status": "success" })),
        Err(e) => {
            println!("update error: {e}");
            Json(json!({ "status": "error" }))
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct MessageId {
    id: Uuid,
}
#[derive(Debug, Deserialize)]
pub struct UpdateMessage {
    content: serde_json::Value,
}
pub async fn update_message(
    extract::State(pool): extract::State<PgPool>,
    Extension(io): Extension<SocketIo>,
    Extension(auth_user): Extension<AuthUser>,
    Query(msg_id): Query<MessageId>,
    Json(content): Json<UpdateMessage>,
) -> Json<Value> {
    let query = r#"
 UPDATE messages
  SET content = $1
  WHERE message_id = $2 AND sender_name = $3
  RETURNING *;
"#;

    let result = sqlx::query_as::<_, Message>(query)
        .bind(content.content)
        .bind(msg_id.id)
        .bind(auth_user.username)
        .fetch_optional(&pool)
        .await;
    match result {
        Ok(Some(msg)) => {
            let msg_clone = msg.clone();
            tokio::spawn(async move {
                if let Ok(root_id) = get_root_chat_id(&pool, msg_id.id).await {
                    io.to(root_id.to_string())
                        .emit("update_message", &msg_clone)
                        .await
                        .ok();
                }
            });

            Json(json!({ "status": "success", "data": msg}))
        }
        Ok(None) => Json(json!({ "status": "failed"})),
        Err(e) => {
            println!("update error: {e}");
            Json(json!({ "status": "error" }))
        }
    }
}

pub async fn get_users_chats(
    extract::State(pool): extract::State<PgPool>,
    Extension(_auth_user): Extension<AuthUser>,
    Query(username): Query<UsernameQuery>,
) -> Json<Value> {
    let query = "SELECT m.message_id, m.sender_name, m.parent_id, m.content, m.sent_at \
                 FROM messages m \
                 JOIN chat_participants cp ON cp.chat_id = m.message_id \
                 WHERE cp.user_name = $1 AND m.parent_id IS NULL";
    let q = sqlx::query_as::<_, Message>(query).bind(username.username.clone());

    match q.fetch_all(&pool).await {
        Ok(messages) => {
            let payloads: Vec<Value> = messages
                .into_iter()
                .map(|m| {
                    json!({
                        "message_id": m.message_id,
                        "sender_name": m.sender_name,
                        "content": m.content,
                        "sent_at": m.sent_at,
                    })
                })
                .collect();
            Json(json!({
                "status": "success",
                "payload": payloads
            }))
        }
        Err(e) => Json(json!({
            "status": "error",
            "error": format!("Database error: {}", e)
        })),
    }
}

pub async fn is_user_in_chat(
    pool: &PgPool,
    name: &str,
    chat_id: &Uuid,
) -> Result<bool, sqlx::Error> {
    // The root of any message is ancestors[1] (or itself if it is a root).
    sqlx::query_scalar::<_, bool>(
        r#"
        SELECT EXISTS (
            SELECT 1
            FROM messages m
            JOIN chat_participants cp
              ON cp.chat_id = COALESCE(m.ancestors[1], m.message_id)
            WHERE m.message_id = $2
              AND cp.user_name = $1
        )
        "#,
    )
    .bind(name)
    .bind(chat_id)
    .fetch_one(pool)
    .await
}
pub async fn set_password(
    extract::State(pool): extract::State<PgPool>,
    Extension(auth_user): Extension<AuthUser>,
    Query(new_pass): Query<NewPass>,
) -> Json<Value> {
    let password_hash = match hash(&new_pass.new_password, DEFAULT_COST) {
        Ok(password_hash) => password_hash,
        Err(e) => {
            return Json(json!({"status": "error", "error": format!("Hash error: {}", e)}));
        }
    };

    let result = sqlx::query("UPDATE users SET password_hash = $1 WHERE user_name = $2")
        .bind(password_hash)
        .bind(auth_user.username)
        .execute(&pool)
        .await;

    match result {
        Ok(_) => Json(json!({"status": "success"})),
        Err(e) => Json(json!({"status": "error", "error": e.to_string()})),
    }
}
pub async fn get_message_id_sender_name_content_parent(
    Extension(auth_user): Extension<AuthUser>,
    match_val: Query<ParentQuery>,
    extract::State(pool): extract::State<PgPool>,
) -> Json<Value> {
    match is_user_in_chat(&pool, &auth_user.username, &match_val.parent).await {
        Ok(true) => {}
        Ok(false) => return Json(json!({"status": "error", "error": "Forbidden"})),
        Err(e) => return Json(json!({"status": "error", "error": e.to_string()})),
    }

    // The requested message plus its entire subtree (all descendants), flat.
    // `ancestors @> ARRAY[$1]` lets Postgres use the GIN index on ancestors.
    let query = "SELECT * FROM messages \
                 WHERE message_id = $1 OR ancestors @> ARRAY[$1]::uuid[] \
                 ORDER BY sent_at";
    let q = sqlx::query_as::<_, Message>(query).bind(match_val.parent);

    match q.fetch_all(&pool).await {
        Ok(messages) => {
            let payloads: Vec<Value> = messages
                .into_iter()
                .map(|m| {
                    json!({
                        "message_id": m.message_id,
                        "sender_name": m.sender_name,
                        "parent_id": m.parent_id,
                        "content": m.content,
                        "sent_at": m.sent_at,
                    })
                })
                .collect();
            Json(json!({
                "status": "success",
                "payload": payloads
            }))
        }
        Err(e) => Json(json!({
            "status": "error",
            "error": format!("Database error: {}", e)
        })),
    }
}

//TODO: the function (and endpoint) has too much responsibility
//should have a separate endpoint+handler for posting root messages, maybe called create chat
//
pub async fn post_message(
    Extension(auth_user): Extension<AuthUser>,
    extract::State(pool): extract::State<PgPool>,
    Extension(io): Extension<SocketIo>,
    Json(payload): Json<Message>,
) -> (StatusCode, Json<Value>) {
    if let Some(parent) = payload.parent_id {
        // The poster must belong to the chat the parent message lives in.
        // A parent that doesn't exist also yields false.
        match is_user_in_chat(&pool, &auth_user.username, &parent).await {
            Ok(true) => {}
            Ok(false) => {
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({"res": "error: you are not a participant of this chat"})),
                );
            }
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"res": format!("error: {}", e)})),
                );
            }
        }

        let result = data::post_nested_message(&auth_user, &payload, &pool).await;

        match result {
            Ok(ref value) => {
                let pool_clone = pool.clone();
                let io_clone = io.clone();
                let msg_val = json!({"res": "success", "data": value});
                let msg_id = value.message_id;
                let msg_val_clone = msg_val.clone();
                tokio::spawn(async move {
                    if let Ok(root_id) = get_root_chat_id(&pool_clone, msg_id).await {
                        io_clone
                            .to(root_id.to_string())
                            .emit("new_message", &msg_val_clone)
                            .await
                            .ok();
                    }
                });
                (StatusCode::OK, Json(msg_val))
            }
            Err(e) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"res": format!("error: {}", e)})),
            ),
        }
    } else {
        let message = data::post_root_message(&auth_user, &payload, &pool).await;
        match message {
            Ok(_) => {
                let pool_clone = pool.clone();
                let io_clone = io.clone();
                let msg_val = json!({"res": "success", "data": message.clone().unwrap()});
                let msg_id = message.unwrap().message_id;
                let msg_val_clone = msg_val.clone();
                let value = msg_val_clone.clone();
                io.to(format!("user:{}", auth_user.username))
                    .join(msg_id.to_string())
                    .await
                    .ok();
                tokio::spawn(async move {
                    if let Ok(root_id) = get_root_chat_id(&pool_clone, msg_id).await {
                        io_clone
                            .to(root_id.to_string())
                            .emit("new_message", &value)
                            .await
                            .ok();
                    }
                });
                (StatusCode::OK, Json::from(msg_val_clone))
            }
            Err(json) => (StatusCode::INTERNAL_SERVER_ERROR, json),
        }
    }
}

pub async fn post_user(
    extract::State(pool): extract::State<PgPool>,
    Json(payload): Json<User>,
) -> Json<Value> {
    let password_hash = match hash(&payload.password_hash, 12) {
        Ok(password_hash) => password_hash,
        Err(e) => return Json(json!({"res": format!("error: {}", e)})),
    };
    // change hardcoded number of values
    let query = "INSERT INTO users (name, phone_number, email, password_hash) VALUES ($1, $2, $3, $4) RETURNING name, phone_number, email, password_hash";

    //// what is bound is wrong
    let q = sqlx::query_as::<_, User>(query)
        .bind(payload.name)
        .bind(payload.phone_number)
        .bind(payload.email)
        .bind(password_hash);

    let result = q.fetch_one(&pool).await;

    match result {
        Ok(value) => Json(json!({"res": "success", "data": value})),
        Err(e) => Json(json!({"res": format!("error: {}", e)})),
    }
}

pub async fn login_user(
    extract::State(pool): extract::State<PgPool>,
    Json(payload): Json<LoginRequest>,
) -> Json<Value> {
    let result = sqlx::query_as::<_, User>(
        "SELECT name, phone_number, email, password_hash FROM users WHERE name = $1",
    )
    .bind(&payload.username)
    .fetch_optional(&pool)
    .await;

    match result {
        Ok(Some(user)) if verify(&payload.password, &user.password_hash).unwrap_or(false) => {
            match auth::create_token(&user.name) {
                Ok(token) => Json(json!({
                    "status": "success",
                    "payload": {
                        "username": user.name,
                        "token": token,
                    }
                })),
                Err(e) => Json(json!({"status": "error", "error": e.to_string()})),
            }
        }
        Ok(_) => Json(json!({
            "status": "error",
            "error": "Invalid username or password"
        })),
        Err(e) => Json(json!({"status": "error", "error": e.to_string()})),
    }
}

pub async fn post_chat(
    extract::State(pool): extract::State<PgPool>,
    Json(payload): Json<CreateChatRequest>,
) -> Json<Value> {
    let result = sqlx::query_as::<_, Chat>("INSERT INTO chats (chat_name) VALUES ($1) RETURNING *")
        .bind(payload.chat_name)
        .fetch_one(&pool)
        .await;

    match result {
        Ok(value) => Json(json!({"res": "success", "data": value})),
        Err(e) => Json(json!({"res": format!("error: {}", e)})),
    }
}
pub async fn post_chat_participant(
    Extension(auth_user): Extension<AuthUser>,
    Extension(io): Extension<SocketIo>,
    extract::State(pool): extract::State<PgPool>,
    Json(payload): Json<NewChatParticipant>,
) -> (StatusCode, Json<Value>) {
    // Only someone who is already in the chat may add people to it.
    let is_member = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM chat_participants WHERE chat_id = $1 AND user_name = $2)",
    )
    .bind(payload.chat_id)
    .bind(&auth_user.username)
    .fetch_one(&pool)
    .await;

    match is_member {
        Ok(true) => {}
        Ok(false) => {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({"res": "error: you are not a participant of this chat"})),
            );
        }
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"res": format!("error: {}", e)})),
            );
        }
    }

    let query = "INSERT INTO chat_participants (chat_id, user_name) VALUES ($1, $2) RETURNING *";

    let result = sqlx::query_as::<_, NewChatParticipant>(query)
        .bind(payload.chat_id)
        .bind(&payload.user_name)
        .fetch_one(&pool)
        .await;

    match result {
        Ok(value) => {
            // Move every socket the added user has open into the chat's room,
            // so they receive new_message events without reconnecting.
            let user_room = format!("user:{}", value.user_name);
            io.to(user_room.clone())
                .join(value.chat_id.to_string())
                .await
                .ok();
            // Let their clients know so they can refresh the chat list.
            io.to(user_room).emit("added_to_chat", &value).await.ok();

            (
                StatusCode::OK,
                Json(json!({"res": "success", "data": value})),
            )
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"res": format!("error: {}", e)})),
        ),
    }
}

pub async fn get_user_id_username(
    match_val: Query<UsernameQuery>,
    extract::State(pool): extract::State<PgPool>,
) -> Json<Value> {
    let result = sqlx::query_as::<_, User>(
        "SELECT name, phone_number, email, password_hash FROM users WHERE name = $1",
    )
    .bind(match_val.username.clone())
    .fetch_optional(&pool)
    .await;

    match result {
        Ok(Some(user)) => Json(json!({
            "status": "success",
            "payload": {
                "username": user.name,
            }
        })),
        Ok(None) => Json(json!({"status": "error", "error": "User not found"})),
        Err(e) => Json(json!({"status": "error", "error": e.to_string()})),
    }
}

pub const BUCKET: &str = "bucket";

/// Largest image accepted by the server-side upload proxy (about twenty MiB).
pub const MAX_IMAGE_BYTES: usize = 20971520;

/// Map a client-supplied extension to a canonical extension + safe content type.
/// Only raster image types are accepted; notably SVG is excluded because serving
/// it from the app origin would allow script execution.
fn normalize_image_extension(raw: &str) -> Option<(&'static str, &'static str)> {
    let ext = raw.trim().trim_start_matches('.').to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "jpe" | "jfif" | "pjpeg" | "pjp" => Some(("jpg", "image/jpeg")),
        "png" | "apng" => Some(("png", "image/png")),
        "gif" => Some(("gif", "image/gif")),
        "webp" => Some(("webp", "image/webp")),
        "avif" => Some(("avif", "image/avif")),
        "bmp" => Some(("bmp", "image/bmp")),
        "ico" => Some(("ico", "image/x-icon")),
        "tif" | "tiff" => Some(("tiff", "image/tiff")),
        "heic" => Some(("heic", "image/heic")),
        "heif" => Some(("heif", "image/heif")),
        _ => None,
    }
}

fn media_error(status: StatusCode, message: impl Into<String>) -> Response {
    (
        status,
        Json(json!({"status": "error", "error": message.into()})),
    )
        .into_response()
}

/// Clients talk to this backend, not directly to object storage. Use the internal
/// endpoint whenever it is configured so uploads keep working even when storage
/// is not exposed to the public internet.
fn backend_storage_client() -> S3Client {
    match env::var("S3_ENDPOINT") {
        Ok(internal) => build_s3_client_with(&internal, false),
        Err(_) => {
            build_s3_client(&env::var("S3_PUBLIC_ENDPOINT").expect("S3_PUBLIC_ENDPOINT not set"))
        }
    }
}

/// Keys have the form `media/{chat_id}/{uuid}.{ext}`.
fn media_chat_id(object_key: &str) -> Option<Uuid> {
    let mut parts = object_key.split('/');
    if parts.next()? != "media" {
        return None;
    }
    let chat_id = Uuid::parse_str(parts.next()?).ok()?;
    let file_name = parts.next()?;
    if file_name.is_empty() || file_name.contains("..") {
        return None;
    }
    if parts.next().is_some() {
        return None;
    }
    Some(chat_id)
}

pub fn build_s3_client(endpoint: &str) -> S3Client {
    let secure = env::var("S3_SECURE").map(|v| v == "true").unwrap_or(false);
    build_s3_client_with(endpoint, secure)
}

fn build_s3_client_with(endpoint: &str, secure: bool) -> S3Client {
    let access_key = env::var("RUSTFS_ACCESS_KEY").expect("RUSTFS_ACCESS_KEY not set");
    let secret_key = env::var("RUSTFS_SECRET_KEY").expect("RUSTFS_SECRET_KEY not set");
    let region = env::var("S3_REGION").unwrap_or_else(|_| "us-east-1".to_string());
    // Endpoints are configured as `host:port`; add a scheme unless one is given.
    let endpoint_url = if endpoint.starts_with("http://") || endpoint.starts_with("https://") {
        endpoint.to_string()
    } else if secure {
        format!("https://{endpoint}")
    } else {
        format!("http://{endpoint}")
    };
    let credentials = Credentials::from_keys(access_key, secret_key, None);
    let config = aws_sdk_s3::Config::builder()
        .behavior_version(BehaviorVersion::latest())
        .region(Region::new(region))
        .endpoint_url(endpoint_url)
        .credentials_provider(credentials)
        // RustFS serve buckets as paths, not subdomains.
        .force_path_style(true)
        .build();
    S3Client::from_conf(config)
}

/// Create the storage bucket if it doesn't exist yet. Retries for a while because
/// the object store (RustFS) may still be starting when the backend boots.
/// Uses the internal S3_ENDPOINT (plain http on the docker network) when set,
/// otherwise the public endpoint.
pub async fn ensure_bucket() {
    let s3 = match env::var("S3_ENDPOINT") {
        Ok(internal) => build_s3_client_with(&internal, false),
        Err(_) => {
            build_s3_client(&env::var("S3_PUBLIC_ENDPOINT").expect("S3_PUBLIC_ENDPOINT not set"))
        }
    };
    for attempt in 1..=30 {
        match s3.head_bucket().bucket(BUCKET).send().await {
            Ok(_) => {
                println!("storage bucket '{BUCKET}' ready");
                return;
            }
            Err(e) if e.as_service_error().is_some_and(|se| se.is_not_found()) => {
                match s3.create_bucket().bucket(BUCKET).send().await {
                    Ok(_) => {
                        println!("created storage bucket '{BUCKET}'");
                        return;
                    }
                    Err(e) => println!(
                        "failed to create bucket '{BUCKET}' (attempt {attempt}): {}",
                        DisplayErrorContext(&e)
                    ),
                }
            }
            Err(e) => println!(
                "object store not reachable (attempt {attempt}): {}",
                DisplayErrorContext(&e)
            ),
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
    println!("WARNING: giving up on creating bucket '{BUCKET}'; image uploads will fail");
}

pub async fn get_put_url(
    Extension(auth_user): Extension<AuthUser>,
    extract::State(pool): extract::State<PgPool>,
    Query(params): Query<UploadUrlQuery>,
) -> Json<Value> {
    match is_user_in_chat(&pool, &auth_user.username, &params.chat_id).await {
        Ok(true) => {}
        Ok(false) => return Json(json!({"status": "error", "error": "Forbidden"})),
        Err(e) => return Json(json!({"status": "error", "error": e.to_string()})),
    }

    let Some((extension, _)) = normalize_image_extension(&params.file_extension) else {
        return Json(json!({"status": "error", "error": "Unsupported image type"}));
    };
    let object_key = format!("media/{}/{}.{}", params.chat_id, Uuid::new_v4(), extension);
    let public_endpoint = env::var("S3_PUBLIC_ENDPOINT").expect("S3_PUBLIC_ENDPOINT not set");
    let s3 = build_s3_client(&public_endpoint);
    let presign = PresigningConfig::expires_in(std::time::Duration::from_secs(900))
        .expect("valid presign duration");
    match s3
        .put_object()
        .bucket(BUCKET)
        .key(&object_key)
        .presigned(presign)
        .await
    {
        Ok(req) => {
            Json(json!({"status": "success", "upload_url": req.uri(), "object_key": object_key}))
        }
        Err(e) => Json(json!({"status": "error", "error": DisplayErrorContext(&e).to_string()})),
    }
}

/// Upload an image through the backend instead of putting it straight into object
/// storage from the browser. The old presigned-PUT flow depended on every browser
/// being able to reach S3_PUBLIC_ENDPOINT, which fails with a network error
/// whenever storage is only bound to localhost or lives on a private network.
pub async fn upload_image(
    Extension(auth_user): Extension<AuthUser>,
    extract::State(pool): extract::State<PgPool>,
    Query(params): Query<UploadUrlQuery>,
    body: Bytes,
) -> Response {
    match is_user_in_chat(&pool, &auth_user.username, &params.chat_id).await {
        Ok(true) => {}
        Ok(false) => return media_error(StatusCode::FORBIDDEN, "Forbidden"),
        Err(e) => return media_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }

    let Some((extension, content_type)) = normalize_image_extension(&params.file_extension) else {
        return media_error(StatusCode::BAD_REQUEST, "Unsupported image type");
    };
    if body.is_empty() {
        return media_error(StatusCode::BAD_REQUEST, "Empty upload");
    }
    if body.len() > MAX_IMAGE_BYTES {
        return media_error(StatusCode::PAYLOAD_TOO_LARGE, "Image is too large");
    }

    let object_key = format!("media/{}/{}.{}", params.chat_id, Uuid::new_v4(), extension);
    match backend_storage_client()
        .put_object()
        .bucket(BUCKET)
        .key(&object_key)
        .content_type(content_type)
        .body(ByteStream::from(body))
        .send()
        .await
    {
        Ok(_) => (
            StatusCode::CREATED,
            Json(json!({"status": "success", "object_key": object_key})),
        )
            .into_response(),
        Err(e) => {
            eprintln!(
                "failed to upload image to object storage: {}",
                DisplayErrorContext(&e)
            );
            media_error(StatusCode::BAD_GATEWAY, "Could not store image")
        }
    }
}

/// Serve a stored image through the backend so viewers do not need direct access
/// to object storage either. Authentication and chat membership are checked here.
pub async fn get_image(
    Extension(auth_user): Extension<AuthUser>,
    extract::State(pool): extract::State<PgPool>,
    Query(params): Query<FetchUrlQuery>,
) -> Response {
    let Some(chat_id) = media_chat_id(&params.object_key) else {
        return media_error(StatusCode::BAD_REQUEST, "Invalid object key");
    };
    match is_user_in_chat(&pool, &auth_user.username, &chat_id).await {
        Ok(true) => {}
        Ok(false) => return media_error(StatusCode::FORBIDDEN, "Forbidden"),
        Err(e) => return media_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }

    let object = match backend_storage_client()
        .get_object()
        .bucket(BUCKET)
        .key(&params.object_key)
        .send()
        .await
    {
        Ok(object) => object,
        Err(_) => return media_error(StatusCode::NOT_FOUND, "Image not found"),
    };
    let bytes = match object.body.collect().await {
        Ok(data) => data.into_bytes(),
        Err(e) => {
            eprintln!("failed to read image from object storage: {e}");
            return media_error(StatusCode::BAD_GATEWAY, "Could not load image");
        }
    };

    // Always derive the response type from our allow-list rather than forwarding
    // whatever content type an older object happened to be stored with.
    let content_type = params
        .object_key
        .rsplit('.')
        .next()
        .and_then(normalize_image_extension)
        .map(|(_, content_type)| content_type)
        .unwrap_or("application/octet-stream");
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CACHE_CONTROL, "private, no-store"),
        ],
        bytes.to_vec(),
    )
        .into_response()
}

pub async fn get_fetch_url(
    Extension(auth_user): Extension<AuthUser>,
    extract::State(pool): extract::State<PgPool>,
    Query(params): Query<FetchUrlQuery>,
) -> Json<Value> {
    // Extract chat_id from the object key (format: media/{chat_id}/{uuid}.{ext})
    let chat_id = match params
        .object_key
        .split('/')
        .nth(1)
        .and_then(|s| Uuid::parse_str(s).ok())
    {
        Some(id) => id,
        None => return Json(json!({"status": "error", "error": "Invalid object key"})),
    };
    match is_user_in_chat(&pool, &auth_user.username, &chat_id).await {
        Ok(true) => {}
        Ok(false) => return Json(json!({"status": "error", "error": "Forbidden"})),
        Err(e) => return Json(json!({"status": "error", "error": e.to_string()})),
    }

    let public_endpoint = env::var("S3_PUBLIC_ENDPOINT").expect("S3_PUBLIC_ENDPOINT not set");
    let s3 = build_s3_client(&public_endpoint);
    let presign = PresigningConfig::expires_in(std::time::Duration::from_secs(3600))
        .expect("valid presign duration");
    match s3
        .get_object()
        .bucket(BUCKET)
        .key(&params.object_key)
        .presigned(presign)
        .await
    {
        Ok(req) => Json(json!({"status": "success", "url": req.uri()})),
        Err(e) => Json(json!({"status": "error", "error": DisplayErrorContext(&e).to_string()})),
    }
}

pub async fn get_root_chat_id(pool: &PgPool, message_id: Uuid) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar::<_, Uuid>(
        r#"
        SELECT COALESCE(ancestors[1], message_id)
        FROM messages
        WHERE message_id = $1
        "#,
    )
    .bind(message_id)
    .fetch_one(pool)
    .await
}

#[cfg(test)]
mod media_tests {
    use super::*;

    #[test]
    fn normalizes_safe_image_types() {
        assert_eq!(
            normalize_image_extension("JPG"),
            Some(("jpg", "image/jpeg"))
        );
        assert_eq!(
            normalize_image_extension(".jpeg"),
            Some(("jpg", "image/jpeg"))
        );
        assert_eq!(normalize_image_extension("png"), Some(("png", "image/png")));
        assert_eq!(
            normalize_image_extension("heic"),
            Some(("heic", "image/heic"))
        );
    }

    #[test]
    fn rejects_non_raster_or_malformed_extensions() {
        assert!(normalize_image_extension("svg").is_none());
        assert!(normalize_image_extension("html").is_none());
        assert!(normalize_image_extension("png/evil").is_none());
        assert!(normalize_image_extension("").is_none());
    }

    #[test]
    fn parses_generated_media_keys_only() {
        let chat_id = Uuid::nil();
        let valid = format!("media/{chat_id}/file.png");
        assert_eq!(media_chat_id(&valid), Some(chat_id));
        assert!(media_chat_id(&format!("avatars/{chat_id}/file.png")).is_none());
        assert!(media_chat_id(&format!("media/{chat_id}")).is_none());
        assert!(media_chat_id(&format!("media/{chat_id}/../secret")).is_none());
        assert!(media_chat_id(&format!("media/{chat_id}/file.png/extra")).is_none());
        assert!(media_chat_id("media/not-a-uuid/file.png").is_none());
    }
}

// pub async fn get_all_messages_for_parent
//
