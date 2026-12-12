mod auth;
mod data;
mod models;
mod routes_serve;

use axum::{
    Extension,
    http::{
        HeaderValue, Method, StatusCode, header,
        header::{AUTHORIZATION, CONTENT_TYPE},
    },
    response::{Html, IntoResponse},
};
use socketioxide::{
    SocketIo,
    extract::{Data, Extension as SocketExtension, SocketRef, State},
    handler::ConnectHandler,
};
use sqlx::postgres::PgPoolOptions;
use std::{convert::Infallible, env, result::Result};
use tower::service_fn;
use tower_http::{
    cors::{AllowOrigin, Any, CorsLayer},
    services::ServeDir,
};
use uuid::Uuid;

mod axum_handelers;

fn build_cors_layer() -> CorsLayer {
    let configured_origins = env::var("CORS_ALLOWED_ORIGINS").ok();

    let base = CorsLayer::new()
        .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
        .allow_headers(Any)
        .expose_headers([AUTHORIZATION, CONTENT_TYPE].map(|h| h));

    match configured_origins.as_deref().map(str::trim) {
        Some("*") => base.allow_origin(Any),
        Some(origins) if !origins.is_empty() => {
            let parsed_origins = origins
                .split(',')
                .map(str::trim)
                .filter(|origin| !origin.is_empty())
                .map(|origin| origin.parse::<HeaderValue>().unwrap())
                .collect::<Vec<_>>();

            if parsed_origins.is_empty() {
                base.allow_origin(AllowOrigin::list(vec![
                    "http://localhost:3000".parse().unwrap(),
                    "http://127.0.0.1:3000".parse().unwrap(),
                ]))
            } else {
                base.allow_origin(AllowOrigin::list(parsed_origins))
            }
        }
        _ => base.allow_origin(AllowOrigin::list(vec![
            "http://localhost:3000".parse().unwrap(),
            "http://127.0.0.1:3000".parse().unwrap(),
        ])),
    }
}
#[derive(serde::Deserialize)]
struct SocketAuth {
    token: String,
}
async fn auth_middleware(
    socket: SocketRef,
    Data(auth): Data<SocketAuth>,
) -> Result<(), anyhow::Error> {
    let user = auth::validate_token(&auth.token).map_err(|_| anyhow::anyhow!("invalid token"))?;
    socket.extensions.insert(user); // AuthUser needs Clone (it already has it)
    Ok(())
}
async fn on_connect(
    socket: SocketRef,
    SocketExtension(user): SocketExtension<auth::AuthUser>,
    State(pool): State<sqlx::PgPool>,
) {
    socket.join(format!("user:{}", user.username));

    match sqlx::query_scalar::<_, Uuid>(
        "SELECT chat_id FROM chat_participants WHERE user_name = $1",
    )
    .bind(&user.username)
    .fetch_all(&pool)
    .await
    {
        Ok(ids) => {
            for id in ids {
                socket.join(id.to_string());
            }
        }
        Err(e) => eprintln!("failed to load chats for {}: {e}", user.username),
    }
}

#[tokio::main]
// #[debug_handler]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("backend starting");
    // Try .env in the current directory first, then fall back to the workspace root (../)
    // so `cargo run` works from both the repo root and the backend/ subdirectory.
    if dotenv::dotenv().is_err() {
        dotenv::from_path("../.env").ok();
    }
    // let (socket_layer, io) = SocketIo::new_layer();

    let db_url = env::var("DATABASE_URL").expect("no db url in env");
    // debug
    println!("url: {}", db_url);

    let pool = PgPoolOptions::new()
        .max_connections(100)
        .connect(&db_url)
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;

    let (socket_layer, io) = SocketIo::builder().with_state(pool.clone()).build_layer();

    // Make sure the image bucket exists in RustFS (in the background so a slow
    // object store doesn't block the API from starting).
    tokio::spawn(axum_handelers::ensure_bucket());

    io.ns("/", on_connect.with(auth_middleware));

    let static_dir = env::var("STATIC_DIR").unwrap_or_else(|_| "../frontend/build".to_string());
    let static_dir_path = std::path::PathBuf::from(&static_dir);

    let static_service = ServeDir::new(&static_dir)
        .append_index_html_on_directories(false)
        .fallback(service_fn(move |_req| {
            let index_path = static_dir_path.join("index.html");
            async move {
                let response = match tokio::fs::read_to_string(&index_path).await {
                    Ok(body) => {
                        let mut response = (StatusCode::OK, Html(body)).into_response();
                        response.headers_mut().insert(
                            header::CACHE_CONTROL,
                            HeaderValue::from_static("no-cache, must-revalidate"),
                        );
                        response
                    }
                    Err(err) => {
                        let full_path = std::env::current_dir()
                            .map(|p| p.join(&index_path))
                            .unwrap_or(index_path.clone());

                        (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            format!("Failed to read index.html at {:?}: {}", full_path, err),
                        )
                            .into_response()
                    }
                };

                Ok::<_, Infallible>(response)
            }
        }));

    let app = routes_serve::routes()
        .fallback_service(static_service) // 1. Register fallback first
        .layer(Extension(io))
        .layer(socket_layer)
        .layer(build_cors_layer())
        .with_state(pool);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8081").await?;
    axum::serve(listener, app).await?;

    Ok(())
}
