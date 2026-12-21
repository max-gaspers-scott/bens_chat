use crate::auth;
use axum::{
    Router,
    extract::DefaultBodyLimit,
    middleware,
    routing::{get, post},
};
use sqlx::PgPool;

use crate::axum_handelers;

pub fn routes() -> Router<PgPool> {
    let public_routes = Router::new()
        .route("/health", get(axum_handelers::health))
        .route("/users", post(axum_handelers::post_user))
        .route("/test", get(|| async { "hi fe" }))
        .route("/auth/login", post(axum_handelers::login_user));

    // .route("/debug-headers", get(debug_headers));

    let protected_routes = Router::new()
        .route(
            "/user-chats",
            get(axum_handelers::get_users_chats).post(axum_handelers::post_chat_participant), // need
                                                                                              // a real get part so users can see there "chats"
        )
        .route(
            "/messages",
            get(axum_handelers::get_message_id_sender_name_content_parent)
                .post(axum_handelers::post_message)
                .patch(axum_handelers::update_message), // .patch(axum_handelers::update_connect),
        )
        .route("/password-set", post(axum_handelers::set_password))
        .route("/minio-fetch", get(axum_handelers::get_fetch_url))
        .route("/minio-post", get(axum_handelers::get_put_url))
        .route(
            "/minio-upload",
            post(axum_handelers::upload_image)
                .layer(DefaultBodyLimit::max(axum_handelers::MAX_IMAGE_BYTES)),
        )
        .route("/minio-object", get(axum_handelers::get_image))
        .layer(middleware::from_fn(auth::authorize));

    Router::new().merge(public_routes).merge(protected_routes)
}
