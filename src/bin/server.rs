use std::{sync::Arc};
use axum::{Router, routing::{post, get}, Json, extract::State, http::StatusCode};
use axum::{extract::DefaultBodyLimit};
use fast_enhancer::{EnhanceConfig, EnhanceParams, PROFILES, process_image};
use serde::{Serialize, Deserialize};
use dashmap::DashMap;
use uuid::Uuid;
use tokio::sync::RwLock;
use base64::{engine::general_purpose, Engine};
use tower_http::{cors::{CorsLayer, Any}, services::{ServeDir, ServeFile}, trace::TraceLayer};
use tracing::{info, error};
use image::GenericImageView; // for .dimensions()

#[derive(Clone)]
struct AppState {
    images: Arc<DashMap<String, image::DynamicImage>>, // id -> original
    last_config: Arc<RwLock<Option<EnhanceConfig>>>,
}

#[derive(Deserialize)]
struct UploadReq { data_base64: String }

#[derive(Serialize)]
struct UploadResp { id: String, width: u32, height: u32 }

#[derive(Deserialize)]
struct ApplyReq { id: String, params: EnhanceParams }

#[derive(Serialize)]
struct ApplyResp { jpeg_base64: String, ms: f64 }

#[derive(Serialize)]
struct ProfilesResp { profiles: Vec<EnhanceConfig> }

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env().add_directive("info".parse().unwrap()))
        .init();
    let max_mb: usize = std::env::var("MAX_UPLOAD_MB").ok().and_then(|v| v.parse().ok()).unwrap_or(64);
    let max_bytes = max_mb * 1024 * 1024;
    let state = AppState { images: Arc::new(DashMap::new()), last_config: Arc::new(RwLock::new(None)) };
    let cors = CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any);
    let static_dir = ServeDir::new("web").not_found_service(ServeFile::new("web/index.html"));
    let api = Router::new()
        .route("/profiles", get(list_profiles))
        .route("/upload", post(upload_image))
        .route("/upload_bin", post(upload_image_bin))
        .route("/apply", post(apply_params))
        .layer(DefaultBodyLimit::max(max_bytes));
    let app = Router::new()
        .nest("/api", api)
        .fallback_service(static_dir)
        .with_state(state)
    .layer(cors)
    .layer(TraceLayer::new_for_http());
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", 8080)).await.unwrap();
    info!(max_bytes, "Server running http://0.0.0.0:8080");
    axum::serve(listener, app).await.unwrap();
}

async fn list_profiles() -> Json<ProfilesResp> { Json(ProfilesResp { profiles: PROFILES.to_vec() }) }

async fn upload_image(State(state): State<AppState>, Json(req): Json<UploadReq>) -> Result<Json<UploadResp>, (StatusCode, String)> {
    let data = general_purpose::STANDARD.decode(req.data_base64).map_err(|e| { error!(%e, "base64 decode failed"); internal(e) })?;
    let img = image::load_from_memory(&data).map_err(|e| { error!(%e, "image decode failed"); internal(e) })?;
    let id = Uuid::new_v4().to_string();
    let (w,h) = img.dimensions();
    state.images.insert(id.clone(), img);
    info!(%id, w, h, "uploaded image");
    Ok(Json(UploadResp { id, width: w, height: h }))
}

// Binary upload (raw bytes) endpoint for large images (no base64 overhead)
async fn upload_image_bin(State(state): State<AppState>, body: axum::body::Bytes) -> Result<Json<UploadResp>, (StatusCode, String)> {
    if body.is_empty() { return Err((StatusCode::BAD_REQUEST, "empty body".into())); }
    let img = image::load_from_memory(&body).map_err(|e| { error!(%e, size=body.len(), "image decode failed (bin) "); internal(e) })?;
    let id = Uuid::new_v4().to_string();
    let (w,h) = img.dimensions();
    info!(%id, w, h, size=body.len(), "uploaded image (bin)");
    state.images.insert(id.clone(), img);
    Ok(Json(UploadResp { id, width: w, height: h }))
}
async fn apply_params(State(state): State<AppState>, Json(req): Json<ApplyReq>) -> Result<Json<ApplyResp>, (StatusCode,String)> {
    let Some(entry) = state.images.get(&req.id) else { return Err((StatusCode::NOT_FOUND, "image id not found".into())); };
    let img = entry.value();
    let cfg: EnhanceConfig = req.params.into();
    let start = std::time::Instant::now();
    let out = process_image(&img, cfg);
    let ms = start.elapsed().as_secs_f64()*1000.0;
    let mut buf = Vec::new();
    if let Err(e) = out.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Jpeg) { error!(%e, "encode jpeg failed"); return Err(internal(e)); }
    let b64 = general_purpose::STANDARD.encode(buf);
    *state.last_config.write().await = Some(cfg);
    info!(id=%req.id, ms, size=b64.len(), "applied config");
    Ok(Json(ApplyResp { jpeg_base64: b64, ms }))
}

fn internal<E: std::fmt::Display>(e: E) -> (StatusCode,String) { (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()) }
