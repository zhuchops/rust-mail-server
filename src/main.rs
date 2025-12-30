use std::net::SocketAddr;

use anyhow::{bail};
use axum::{
    Extension, Json, Router,
    body::Body,
    extract::State,
    http::{Request, StatusCode},
    middleware::{self},
    response::{IntoResponse, Response},
    routing::{get, post},
    serve,
};
use dotenvy::{dotenv, var};
use jsonwebtoken::{DecodingKey, Validation, decode};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;

use crate::{
    base::{Base, BaseError},
    entity::mail,
};

mod base;
mod crypto;
mod entity;

#[derive(Deserialize)]
struct GetMailRequest {
    id: i32,
}

#[derive(Serialize, Deserialize)]
struct PostRegisterUser {
    username: String,
    password: String,
}

#[derive(Serialize, Deserialize)]
struct PostLoginUser {
    username: String,
    password: String,
}

#[derive(Serialize)]
struct RegisterResponse {
    token: String,
}

#[derive(Serialize)]
struct LoginResponse {
    token: String,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: String,
}

#[derive(Deserialize, Serialize)]
struct PostMailRequest {
    receiver_username: String,
    theme: String,
    text: String,
}

#[derive(Serialize, Deserialize)]
struct MailResponse {
    id: i32,
    theme: String,
    text: String,
    status: String,
    sender: String,
    receiver: String,
}

#[derive(Clone)]
struct AppState {
    db: Base,
    jwt_secret: String,
}

use migration::{Migrator, MigratorTrait};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenv().ok();
    pretty_env_logger::init();
    let jwt_secret = match var("JWT_SECRET") {
        Ok(jwt_secret) => jwt_secret,
        Err(err) => bail!("No jwt secret provided via env var. Error: {}", err)
    };
    let state = AppState {
        db: Base::new().await?,
        jwt_secret: jwt_secret,
    };

    Migrator::up(&state.db.db, None).await?;

    let public = Router::new()
        .route("/", get(root_handler))
        .route("/users/auth/register", post(handle_register))
        .route("/users/auth/login", post(handle_login));

    let protected = Router::new()
        .route("/mail/new", post(handle_new_mail))
        .route("/mail/all", get(handle_get_all))
        .route("/mail/read", get(handle_get_read))
        .route("/mail/unread", get(handle_get_unread))
        .route("/mail/sent", get(handle_get_sent))
        .route_layer(middleware::from_fn_with_state(state.clone(), auth));

    let app: Router = Router::new()
        .merge(public)
        .merge(protected)
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], 3000));

    let listener = TcpListener::bind(addr).await.unwrap();

    serve(listener, app).await.unwrap();
    Ok(())
}

async fn auth(
    State(state): State<AppState>,
    mut req: Request<Body>,
    next: middleware::Next,
) -> Result<Response, StatusCode> {
    log::debug!("starting authenticating");

    let auth_header = req
        .headers()
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .ok_or(StatusCode::UNAUTHORIZED)?;

    log::debug!("auth header: {}", auth_header);

    let token = auth_header
        .strip_prefix("Bearer ")
        .ok_or(StatusCode::UNAUTHORIZED)?;

    log::debug!("token: {}", token);

    let mut validation = Validation::default();
    validation.validate_exp = false;
    validation.required_spec_claims.clear();

    let data = decode::<crypto::Claims>(
        token,
        &DecodingKey::from_secret(state.jwt_secret.as_bytes()),
        &validation,
    )
    .map_err(|e| {
        log::error!("{}", e);
        StatusCode::UNAUTHORIZED
    })?;

    req.extensions_mut().insert(data.claims.id);
    Ok(next.run(req).await)
}

//root

async fn root_handler() -> Response {
    (StatusCode::OK, Json("Welcome to rust api")).into_response()
}

// users

async fn handle_register(
    State(state): State<AppState>,
    Json(body): Json<PostRegisterUser>,
) -> Response {
    match state.db.register_user(body.username, body.password).await {
        Ok(token) => (StatusCode::CREATED, Json(RegisterResponse { token })).into_response(),
        Err(BaseError::InvalidUsername) => (
            StatusCode::CONFLICT,
            Json(ErrorResponse {
                error: "username already exists".into(),
            }),
        )
            .into_response(),
        Err(BaseError::InternalError(error)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse { error: error }),
        )
            .into_response(),
        Err(BaseError::InvalidPassword) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: "wrong password".into(),
            }),
        )
            .into_response(),
    }
}

async fn handle_login(State(state): State<AppState>, Json(body): Json<PostLoginUser>) -> Response {
    match state.db.login_user(body.username, body.password).await {
        Ok(token) => (StatusCode::OK, Json(LoginResponse { token })).into_response(),
        Err(BaseError::InvalidUsername) => (
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse {
                error: "No username found".into(),
            }),
        )
            .into_response(),
        Err(BaseError::InvalidPassword) => (
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse {
                error: "Password is invalid".into(),
            }),
        )
            .into_response(),
        Err(BaseError::InternalError(error)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse { error }),
        )
            .into_response(),
    }
}

// mail

async fn mail_to_response(state: &AppState, mail: mail::Model) -> MailResponse {
    let sender = state.db.get_username_by_id(mail.sender_id).await.unwrap();
    let receiver = state.db.get_username_by_id(mail.receiver_id).await.unwrap();

    MailResponse {
        id: mail.id,
        theme: mail.theme,
        text: mail.text,
        status: mail.read_status,
        sender: sender,
        receiver: receiver,
    }
}

async fn handle_new_mail(
    State(state): State<AppState>,
    Extension(user_id): Extension<i32>,
    Json(body): Json<PostMailRequest>,
) -> Response {
    let receiver_username = body.receiver_username;
    match state.db.get_id_by_username(receiver_username).await {
        Some(receiver_id) => {
            let sender_id = user_id;
            let theme = body.theme;
            let text = body.text;
            state
                .db
                .new_mail(sender_id, receiver_id, theme, text)
                .await
                .unwrap();
            (StatusCode::OK, Json("")).into_response()
        }
        None => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "No such reciever found".to_string(),
            }),
        )
            .into_response(),
    }
}

async fn handle_get_all(
    State(state): State<AppState>,
    axum::Extension(user_id): axum::Extension<i32>,
) -> Response {
    log::debug!("get all handler");
    let mails = state
        .db
        .get_mail(user_id, false, false, false)
        .await
        .unwrap();

    let mut response: Vec<MailResponse> = vec![];
    for mail in mails {
        response.push(mail_to_response(&state, mail).await);
    }
    (StatusCode::OK, Json(response)).into_response()
}
async fn handle_get_read(
    State(state): State<AppState>,
    axum::Extension(user_id): axum::Extension<i32>,
) -> Response {
    log::debug!("get read handler");
    let mails = state
        .db
        .get_mail(user_id, true, false, false)
        .await
        .unwrap();

    let mut response = vec![];
    for mail in mails {
        response.push(mail_to_response(&state, mail).await);
    }

    (StatusCode::OK, Json(response)).into_response()
}

async fn handle_get_unread(
    State(state): State<AppState>,
    axum::Extension(user_id): axum::Extension<i32>,
) -> Response {
    log::debug!("get unread handler");
    let mails = state
        .db
        .get_mail(user_id, false, true, false)
        .await
        .unwrap();

    let mut response = vec![];
    for mail in mails {
        response.push(mail_to_response(&state, mail).await);
    }

    (StatusCode::OK, Json(response)).into_response()
}

async fn handle_get_sent(
    State(state): State<AppState>,
    axum::Extension(user_id): axum::Extension<i32>,
) -> Response {
    log::debug!("get sent handler");
    let mails = state
        .db
        .get_mail(user_id, false, false, true)
        .await
        .unwrap();

    let mut response = vec![];
    for mail in mails {
        response.push(mail_to_response(&state, mail).await);
    }

    (StatusCode::OK, Json(response)).into_response()
}
