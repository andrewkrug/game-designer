//! Local HTTP + WebSocket server that hosts the Vue chat UI and drives an
//! `agent::Session` from browser messages.

use crate::agent::{self, AgentEvent};
use crate::brief::Brief;
use crate::icm::Icm;
use crate::{builder, mcp_client};
use anyhow::Result;
use axum::Router;
use axum::body::Body;
use axum::extract::ws::{Message as WsMsg, WebSocket};
use axum::extract::{Path, State, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use futures::{SinkExt, StreamExt};
use game_manifest::GameManifest;
use include_dir::{Dir, include_dir};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{Mutex, mpsc};
use tower_http::cors::CorsLayer;

/// Vue build output is embedded at compile-time. Run `make web` before
/// `cargo build --release` or this will be empty.
static WEB: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/../../web/dist");

#[derive(Clone)]
struct AppState {
    inner: Arc<Mutex<SessionState>>,
    out_dir: PathBuf,
    /// Single-shot: have we sent the opening greeting turn yet?
    greeted: Arc<std::sync::atomic::AtomicBool>,
    datadog: Option<DatadogConfig>,
}

struct SessionState {
    session: Option<agent::Session<'static>>,
    manifest: Option<GameManifest>,
    /// Shared Integrated Character Memory across the agent loop + HTTP UI.
    icm: Arc<Mutex<Icm>>,
    /// Live MCP clients (held behind `'static` via Box::leak — one per server lifetime).
    _sprite: Option<&'static mcp_client::SpriteClient>,
    _music: Option<&'static mcp_client::MusicClient>,
}

/// Browser-safe Datadog config read from `~/.config/game-designer.toml`.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct DatadogConfig {
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub app_key: String,
    #[serde(default)]
    pub client_token: String,
    #[serde(default)]
    pub application_id: String,
    #[serde(default = "default_dd_site")]
    pub site: String,
    #[serde(default = "default_dd_service")]
    pub service: String,
    #[serde(default = "default_dd_env")]
    pub env: String,
}
fn default_dd_site() -> String { "datadoghq.com".into() }
fn default_dd_service() -> String { "game-designer".into() }
fn default_dd_env() -> String { "dev".into() }

pub struct ServeConfig {
    pub api_key: String,
    pub sprite_bin: String,
    pub music_bin: String,
    pub out_dir: PathBuf,
    pub port: u16,
    pub open_chrome: bool,
    pub thinking_budget: u32,
    pub max_iterations: u32,
    pub datadog: Option<DatadogConfig>,
}

pub async fn serve(cfg: ServeConfig) -> Result<()> {
    // Seed the demo game into the library on first launch so the Game
    // Library view is never empty out of the box.
    if let Err(e) = crate::library::seed_demo_if_empty() {
        tracing::warn!("library seed: {e:#}");
    }

    let asset_dir = cfg.out_dir.join("assets");
    std::fs::create_dir_all(&asset_dir)?;

    // Spawn MCP servers once for the server's lifetime. Leak into 'static
    // so the websocket handlers can hold refs without lifetime gymnastics.
    let sprite = mcp_client::SpriteClient::spawn(&cfg.sprite_bin, &asset_dir).await?;
    let music = mcp_client::MusicClient::spawn(&cfg.music_bin, &asset_dir).await?;
    let sprite: &'static _ = Box::leak(Box::new(sprite));
    let music: &'static _ = Box::leak(Box::new(music));

    let icm = Arc::new(Mutex::new(Icm::load("_unnamed").unwrap_or_else(|e| {
        tracing::warn!("icm load: {e}");
        // Last-ditch: new empty ICM. Load cannot really fail twice.
        Icm::load("_unnamed").expect("icm load")
    })));
    let session = agent::Session::new_with_icm(
        agent::Config {
            api_key: cfg.api_key,
            prompt: seed_prompt(),
            thinking_budget: cfg.thinking_budget,
            max_iterations: cfg.max_iterations,
            sprite,
            music,
            asset_dir: Box::leak(Box::new(asset_dir.clone())),
        },
        icm.clone(),
    );

    let state = AppState {
        inner: Arc::new(Mutex::new(SessionState {
            session: Some(session),
            manifest: None,
            icm: icm.clone(),
            _sprite: Some(sprite),
            _music: Some(music),
        })),
        out_dir: cfg.out_dir.clone(),
        greeted: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        datadog: cfg.datadog.clone(),
    };

    let app = Router::new()
        .route("/ws/chat", get(ws_chat))
        .route("/api/manifest", get(get_manifest))
        .route("/api/build", post(post_build))
        .route("/api/brief", post(post_brief))
        .route("/api/meta", post(post_meta))
        .route("/api/level/{id}", post(post_level_patch))
        .route("/api/entity/{id}", post(post_entity_patch))
        .route("/api/activity/{id}", post(post_activity_patch))
        .route("/api/icm", get(get_icm))
        .route("/api/icm/forget", post(post_icm_forget))
        .route("/api/dd-config", get(get_dd_config))
        .route("/api/library", get(get_library))
        .route("/api/library/save", post(post_library_save))
        .route("/api/library/open", post(post_library_open))
        .route("/api/library/new", post(post_library_new))
        .route("/api/library/delete", post(post_library_delete))
        .route("/api/library/box-art", post(post_library_box_art))
        .route("/api/library/box-art/{slug}", get(get_library_box_art))
        .route("/api/preview/launch", post(post_preview_launch))
        .route("/api/world-map", post(post_world_map_patch))
        .route("/api/world-map/new", post(post_world_map_new))
        .route("/api/library/export/{slug}", get(get_library_export))
        .route("/api/library/import", post(post_library_import))
        // Generated game assets live under /game-assets/* to avoid colliding
        // with the Vite bundle's /assets/*.
        .route("/game-assets/{*path}", get(serve_asset))
        // Live preview of the built game (dist/ contents). Served as-is
        // so the wasm runtime + manifest + assets all load over http.
        .route("/preview/{*path}", get(serve_preview))
        .route("/preview/", get(serve_preview_index))
        .route("/preview", get(serve_preview_index))
        .route("/", get(index))
        .route("/{*path}", get(serve_static))
        .with_state(state)
        .layer(CorsLayer::permissive());

    let addr = SocketAddr::from(([127, 0, 0, 1], cfg.port));
    let url = format!("http://127.0.0.1:{}", cfg.port);
    println!("\n  Game Designer  →  {url}\n");
    if cfg.open_chrome {
        launch_chrome_app(&url);
    }

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

fn seed_prompt() -> String {
    "[session start] Greet the creator warmly in one sentence and then ask them \
     ONLY for the game's name (a short slug-style identifier). Do not ask anything \
     else yet — follow the one-question-per-turn policy. Do not call any tools."
        .to_string()
}

fn launch_chrome_app(url: &str) {
    // Standard macOS path — fails quietly if Chrome isn't installed.
    let chrome = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
    if std::path::Path::new(chrome).exists() {
        let _ = std::process::Command::new(chrome)
            .arg(format!("--app={url}"))
            .spawn();
    } else {
        let _ = std::process::Command::new("/usr/bin/open").arg(url).spawn();
    }
}

// ---- Static file serving (embedded Vue build) ----------------------------

async fn index() -> impl IntoResponse {
    serve_embedded("index.html")
}

async fn serve_static(Path(path): Path<String>) -> impl IntoResponse {
    serve_embedded(&path)
}

fn serve_embedded(path: &str) -> Response {
    let path = path.trim_start_matches('/');
    let candidate = if path.is_empty() { "index.html" } else { path };
    if let Some(f) = WEB.get_file(candidate) {
        let mime = mime_guess::from_path(candidate).first_or_octet_stream();
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime.as_ref())
            .body(Body::from(f.contents()))
            .unwrap();
    }
    // SPA fallback — serve index.html for unknown routes.
    if let Some(f) = WEB.get_file("index.html") {
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/html")
            .body(Body::from(f.contents()))
            .unwrap();
    }
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .body(Body::from(
            "no frontend bundled; run `make web` before building",
        ))
        .unwrap()
}

async fn serve_preview_index(State(s): State<AppState>) -> Response {
    serve_preview_inner(&s, "index.html").await
}

async fn serve_preview(State(s): State<AppState>, Path(rest): Path<String>) -> Response {
    serve_preview_inner(&s, &rest).await
}

async fn serve_preview_inner(s: &AppState, rest: &str) -> Response {
    let rest = rest.trim_start_matches('/');
    let rest = if rest.is_empty() { "index.html" } else { rest };
    let p = s.out_dir.join(rest);
    match tokio::fs::read(&p).await {
        Ok(bytes) => {
            let mime = mime_guess::from_path(&p).first_or_octet_stream();
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime.as_ref())
                .header(header::CACHE_CONTROL, "no-cache")
                .body(Body::from(bytes))
                .unwrap()
        }
        Err(_) => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header(header::CONTENT_TYPE, "text/plain")
            .body(Body::from(format!(
                "preview not built yet — press Build dist/ first (missing {})",
                p.display()
            )))
            .unwrap(),
    }
}

async fn serve_asset(State(s): State<AppState>, Path(rest): Path<String>) -> Response {
    let p = s.out_dir.join("assets").join(&rest);
    match tokio::fs::read(&p).await {
        Ok(bytes) => {
            let mime = mime_guess::from_path(&p).first_or_octet_stream();
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime.as_ref())
                .header(header::CACHE_CONTROL, "no-cache")
                .body(Body::from(bytes))
                .unwrap()
        }
        Err(_) => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Body::empty())
            .unwrap(),
    }
}

// ---- REST --------------------------------------------------------------

async fn get_manifest(State(s): State<AppState>) -> impl IntoResponse {
    let guard = s.inner.lock().await;
    axum::Json(json!({ "manifest": &guard.manifest }))
}

#[derive(Deserialize)]
struct BriefPayload {
    brief: Brief,
}

async fn post_brief(
    State(s): State<AppState>,
    axum::Json(p): axum::Json<BriefPayload>,
) -> impl IntoResponse {
    // Injects the brief as a user message into the session.
    let mut guard = s.inner.lock().await;
    if let Some(sess) = guard.session.as_mut() {
        let _ = sess
            .step_stream(p.brief.render(), &mpsc::channel(1).0)
            .await;
    }
    (StatusCode::OK, "ok")
}

/// Edit game metadata (name / version / title / description) at any time.
/// Updates the in-memory manifest immediately (if any) and queues a
/// synthetic user message so the agent's next turn reflects the change.
#[derive(Deserialize)]
struct MetaPayload {
    name: Option<String>,
    version: Option<String>,
    title: Option<String>,
    description: Option<String>,
}

async fn post_meta(
    State(s): State<AppState>,
    axum::Json(p): axum::Json<MetaPayload>,
) -> impl IntoResponse {
    let mut g = s.inner.lock().await;
    // Mutate the stored manifest directly so the sidebar reflects the
    // change even before the agent's next finalize.
    if let Some(m) = g.manifest.as_mut() {
        if let Some(v) = &p.name {
            m.name = v.clone();
        }
        if let Some(v) = &p.version {
            m.version = v.clone();
        }
        if let Some(v) = &p.title {
            m.title = v.clone();
        }
        if let Some(v) = &p.description {
            m.description = v.clone();
        }
    }
    // Also tell the agent so it carries the change forward.
    let mut parts = Vec::new();
    if let Some(v) = p.name {
        parts.push(format!("name = {v:?}"));
    }
    if let Some(v) = p.version {
        parts.push(format!("version = {v:?}"));
    }
    if let Some(v) = p.title {
        parts.push(format!("title = {v:?}"));
    }
    if let Some(v) = p.description {
        parts.push(format!("description = {v:?}"));
    }
    if parts.is_empty() {
        return (StatusCode::OK, "nochange").into_response();
    }
    let note = format!(
        "[metadata edit from the creator — acknowledge briefly and carry into every subsequent finalize_manifest]\n{}",
        parts.join("\n")
    );
    if let Some(sess) = g.session.as_mut() {
        sess.append_user_note(note);
    }
    axum::Json(json!({ "ok": true, "manifest": &g.manifest })).into_response()
}

async fn post_build(State(s): State<AppState>, _h: HeaderMap) -> impl IntoResponse {
    let guard = s.inner.lock().await;
    let Some(m) = guard.manifest.as_ref() else {
        return (StatusCode::BAD_REQUEST, "no manifest yet").into_response();
    };
    match builder::assemble(&s.out_dir, m) {
        Ok(_) => axum::Json(json!({ "ok": true, "out": s.out_dir })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response(),
    }
}

/// Return browser-safe Datadog config (client_token + application_id only, never api_key).
async fn get_dd_config(State(s): State<AppState>) -> impl IntoResponse {
    match &s.datadog {
        Some(dd) if !dd.client_token.is_empty() => axum::Json(json!({
            "clientToken": dd.client_token,
            "applicationId": dd.application_id,
            "site": dd.site,
            "service": dd.service,
            "env": dd.env,
        }))
        .into_response(),
        _ => axum::Json(json!({ "enabled": false })).into_response(),
    }
}

async fn get_library() -> impl IntoResponse {
    match crate::library::list() {
        Ok(v) => axum::Json(json!({ "games": v })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response(),
    }
}

#[derive(Deserialize)]
struct SlugPayload {
    slug: String,
}

/// Open a saved game: copy its manifest + assets from `library/<slug>/`
/// into the active out_dir so preview, refine, and build all work against
/// it. The agent session is reset — conversation history is not restored
/// in v1 (future follow-up).
async fn post_library_open(
    State(s): State<AppState>,
    axum::Json(p): axum::Json<SlugPayload>,
) -> impl IntoResponse {
    let src = match crate::library::game_dir(&p.slug) {
        Ok(d) => d,
        Err(e) => return (StatusCode::BAD_REQUEST, format!("{e:#}")).into_response(),
    };
    if !src.join("manifest.json").exists() {
        return (StatusCode::NOT_FOUND, format!("no game '{}'", p.slug)).into_response();
    }
    // Copy manifest + assets into out_dir.
    let dst_assets = s.out_dir.join("assets");
    let _ = std::fs::create_dir_all(&dst_assets);
    if src.join("assets").is_dir() {
        for e in std::fs::read_dir(src.join("assets"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let _ = std::fs::copy(e.path(), dst_assets.join(e.file_name()));
        }
    }
    let manifest: game_manifest::GameManifest = match std::fs::read(src.join("manifest.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
    {
        Some(m) => m,
        None => return (StatusCode::INTERNAL_SERVER_ERROR, "manifest unreadable").into_response(),
    };
    let _ = std::fs::write(
        s.out_dir.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).unwrap_or_default(),
    );
    // Also pull in a runtime.wasm / mq_js_bundle.js / index.html if the
    // library happens to have them (they're not strictly required but make
    // the preview fully self-contained per game).
    for f in ["runtime.wasm", "mq_js_bundle.js", "index.html"] {
        let sp = src.join(f);
        if sp.exists() {
            let _ = std::fs::copy(&sp, s.out_dir.join(f));
        }
    }
    // Rehydrate the conversation history so the agent remembers the
    // prompts that produced this game. If the saved history is non-empty,
    // a closing user note reminds the agent it's resuming.
    let prior: Vec<crate::anthropic::Message> =
        crate::library::load_messages(&p.slug).unwrap_or_default();
    let had_history = !prior.is_empty();
    // Update session state.
    let mut g = s.inner.lock().await;
    g.manifest = Some(manifest.clone());
    if let Some(sess) = g.session.as_mut() {
        if had_history {
            sess.replace_messages(prior);
            sess.append_user_note(format!(
                "[resuming saved session '{}' — the chat above is the history that produced this game. The creator is back to iterate further.]",
                p.slug
            ));
        }
    }
    // Re-key ICM so the opened game uses its persisted memory.
    {
        let mut icm = g.icm.lock().await;
        let _ = icm.rekey(&manifest.name);
    }
    axum::Json(json!({
        "ok": true,
        "slug": p.slug,
        "manifest": manifest,
        "history_restored": had_history,
    }))
    .into_response()
}

async fn post_library_new(axum::Json(p): axum::Json<SlugPayload>) -> impl IntoResponse {
    let dir = match crate::library::game_dir(&p.slug) {
        Ok(d) => d,
        Err(e) => return (StatusCode::BAD_REQUEST, format!("{e:#}")).into_response(),
    };
    if dir.exists() {
        return (StatusCode::CONFLICT, format!("'{}' already exists", p.slug)).into_response();
    }
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response();
    }
    axum::Json(json!({ "ok": true, "slug": p.slug })).into_response()
}

async fn post_library_delete(axum::Json(p): axum::Json<SlugPayload>) -> impl IntoResponse {
    let dir = match crate::library::game_dir(&p.slug) {
        Ok(d) => d,
        Err(e) => return (StatusCode::BAD_REQUEST, format!("{e:#}")).into_response(),
    };
    if !dir.exists() {
        return axum::Json(json!({ "ok": true, "slug": p.slug, "existed": false })).into_response();
    }
    // Move to _trash/<slug>-<ts> so delete is reversible.
    let trash = crate::library::root().unwrap_or_default().join("_trash");
    let _ = std::fs::create_dir_all(&trash);
    let stamp = chrono::Utc::now().format("%Y%m%d%H%M%S").to_string();
    let target = trash.join(format!("{}-{}", p.slug, stamp));
    match std::fs::rename(&dir, &target) {
        Ok(_) => {
            axum::Json(json!({ "ok": true, "slug": p.slug, "trashed": target })).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response(),
    }
}

/// Serve the box-art image for a given game from the library dir.
async fn get_library_box_art(Path(slug): Path<String>) -> Response {
    let Ok(dir) = crate::library::game_dir(&slug) else {
        return (StatusCode::BAD_REQUEST, "bad slug").into_response();
    };
    let p = dir.join("box_art.png");
    match tokio::fs::read(&p).await {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "image/png")
            .header(header::CACHE_CONTROL, "no-cache")
            .body(Body::from(bytes))
            .unwrap(),
        Err(_) => (StatusCode::NOT_FOUND, "no box art").into_response(),
    }
}

/// Generate a box-art cover for a game via the sprite MCP. Derives a
/// prompt from the manifest's title/description and prior character
/// descriptions so the cover feels like the game.
async fn post_library_box_art(
    State(s): State<AppState>,
    axum::Json(p): axum::Json<SlugPayload>,
) -> impl IntoResponse {
    let dir = match crate::library::game_dir(&p.slug) {
        Ok(d) => d,
        Err(e) => return (StatusCode::BAD_REQUEST, format!("{e:#}")).into_response(),
    };
    // Prefer a manifest in the library dir; fall back to active session's.
    let manifest: game_manifest::GameManifest = match std::fs::read(dir.join("manifest.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
    {
        Some(m) => m,
        None => match s.inner.lock().await.manifest.clone() {
            Some(m) => m,
            None => return (StatusCode::NOT_FOUND, "no manifest").into_response(),
        },
    };
    // Build a rich prompt from the game metadata.
    let prompt = format!(
        "Video game box-art cover for '{}' (v{}). {} \
         Cinematic composition with the protagonist centered, dynamic pose, \
         bold title treatment at top, game-box aspect. 16-bit / pixel-art \
         rendering consistent with the in-game assets.",
        if manifest.title.is_empty() {
            manifest.name.clone()
        } else {
            manifest.title.clone()
        },
        manifest.version,
        manifest.description,
    );
    let guard = s.inner.lock().await;
    let Some(sprite) = guard._sprite else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "sprite MCP unavailable").into_response();
    };
    // Ask the sprite server for a landscape-style cover and save it into
    // the active assets dir; then copy to the library dir as box_art.png.
    let args = json!({
        "prompt": prompt,
        "style": "pixel-art",
        "aspect_ratio": "3:4",
        "save_as": format!("{}_box_art", p.slug),
    });
    let res = match sprite.call("generate_landscape", args).await {
        Ok(v) => v,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response(),
    };
    drop(guard);
    // Find the filename the MCP server reported.
    let filename =
        extract_first_filename(&res).unwrap_or_else(|| format!("{}_box_art.png", p.slug));
    let src = s.out_dir.join("assets").join(&filename);
    let dst = dir.join("box_art.png");
    if let Err(e) = std::fs::copy(&src, &dst) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("copy {}: {e}", src.display()),
        )
            .into_response();
    }
    axum::Json(json!({ "ok": true, "slug": p.slug, "path": dst })).into_response()
}

fn extract_first_filename(v: &Value) -> Option<String> {
    let content = v.get("content")?.as_array()?;
    for c in content {
        if let Some(t) = c.get("text").and_then(|x| x.as_str()) {
            for tok in t.split_whitespace() {
                let stripped = tok.trim_end_matches([',', '.', ';', ':']);
                if let Some(name) = std::path::Path::new(stripped)
                    .file_name()
                    .and_then(|s| s.to_str())
                {
                    if name.ends_with(".png") || name.ends_with(".jpg") {
                        return Some(name.to_string());
                    }
                }
            }
        }
    }
    None
}

async fn post_library_save(State(s): State<AppState>) -> impl IntoResponse {
    let guard = s.inner.lock().await;
    let Some(m) = guard.manifest.as_ref() else {
        return (StatusCode::BAD_REQUEST, "no manifest yet").into_response();
    };
    let slug = if m.name.is_empty() {
        "untitled".to_string()
    } else {
        m.name.clone()
    };
    // Grab the full message history from the session so the prompts that
    // created the game are archived with the artifact.
    let messages = guard.session.as_ref().map(|sess| sess.messages().to_vec());
    let msg_ref = messages.as_deref();
    match crate::library::save(&slug, m, &s.out_dir, msg_ref) {
        Ok(path) => axum::Json(json!({
            "ok": true,
            "slug": slug,
            "path": path,
            "messages_saved": messages.as_ref().map(|m| m.len()).unwrap_or(0),
        }))
        .into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response(),
    }
}

async fn get_icm(State(s): State<AppState>) -> impl IntoResponse {
    let guard = s.inner.lock().await;
    let icm = guard.icm.lock().await;
    axum::Json(json!({
        "game": icm.current_game(),
        "entries": icm.entries(),
    }))
}

#[derive(Deserialize)]
struct ForgetPayload {
    key: String,
}

async fn post_icm_forget(
    State(s): State<AppState>,
    axum::Json(p): axum::Json<ForgetPayload>,
) -> impl IntoResponse {
    let guard = s.inner.lock().await;
    let mut icm = guard.icm.lock().await;
    let removed = icm.forget(&p.key).unwrap_or(false);
    axum::Json(json!({ "removed": removed }))
}

/// Deep merge: object keys in `b` overwrite keys in `a`, with nested
/// objects merged recursively. Arrays and scalars replace wholesale.
fn deep_merge(a: &mut Value, b: Value) {
    match (a, b) {
        (Value::Object(am), Value::Object(bm)) => {
            for (k, v) in bm {
                deep_merge(am.entry(k).or_insert(Value::Null), v);
            }
        }
        (slot, v) => *slot = v,
    }
}

/// Inline patches to a level — title, caption, timing, tiles, etc.
async fn post_level_patch(
    State(s): State<AppState>,
    Path(id): Path<String>,
    axum::Json(patch): axum::Json<Value>,
) -> impl IntoResponse {
    let mut g = s.inner.lock().await;
    let Some(m) = g.manifest.as_mut() else {
        return (StatusCode::BAD_REQUEST, "no manifest yet").into_response();
    };
    let Some(level) = m.mission.levels.iter_mut().find(|l| l.id == id) else {
        return (StatusCode::NOT_FOUND, format!("no level '{id}'")).into_response();
    };
    let mut current = serde_json::to_value(&*level).unwrap_or_default();
    deep_merge(&mut current, patch.clone());
    match serde_json::from_value::<game_manifest::Level>(current) {
        Ok(new) => *level = new,
        Err(e) => return (StatusCode::BAD_REQUEST, format!("invalid patch: {e}")).into_response(),
    }
    if let Some(sess) = g.session.as_mut() {
        sess.append_user_note(format!(
            "[creator edited level '{id}' inline] {}",
            serde_json::to_string(&patch).unwrap_or_default()
        ));
    }
    axum::Json(json!({ "ok": true })).into_response()
}

async fn post_entity_patch(
    State(s): State<AppState>,
    Path(id): Path<String>,
    axum::Json(patch): axum::Json<Value>,
) -> impl IntoResponse {
    let mut g = s.inner.lock().await;
    let Some(m) = g.manifest.as_mut() else {
        return (StatusCode::BAD_REQUEST, "no manifest").into_response();
    };
    let target: Option<&mut game_manifest::Entity> = if m.player.id == id {
        Some(&mut m.player)
    } else if let Some(e) = m.enemies.iter_mut().find(|e| e.id == id) {
        Some(e)
    } else {
        m.collectibles.iter_mut().find(|e| e.id == id)
    };
    let Some(ent) = target else {
        return (StatusCode::NOT_FOUND, "no such entity").into_response();
    };
    let mut current = serde_json::to_value(&*ent).unwrap_or_default();
    deep_merge(&mut current, patch.clone());
    match serde_json::from_value::<game_manifest::Entity>(current) {
        Ok(new) => *ent = new,
        Err(e) => return (StatusCode::BAD_REQUEST, format!("invalid patch: {e}")).into_response(),
    }
    if let Some(sess) = g.session.as_mut() {
        sess.append_user_note(format!(
            "[creator edited entity '{id}' inline] {}",
            serde_json::to_string(&patch).unwrap_or_default()
        ));
    }
    axum::Json(json!({ "ok": true })).into_response()
}

async fn post_activity_patch(
    State(s): State<AppState>,
    Path(id): Path<String>,
    axum::Json(patch): axum::Json<Value>,
) -> impl IntoResponse {
    let mut g = s.inner.lock().await;
    let Some(m) = g.manifest.as_mut() else {
        return (StatusCode::BAD_REQUEST, "no manifest").into_response();
    };
    let Some(a) = m.activities.iter_mut().find(|a| a.id == id) else {
        return (StatusCode::NOT_FOUND, "no such activity").into_response();
    };
    let mut current = serde_json::to_value(&*a).unwrap_or_default();
    deep_merge(&mut current, patch.clone());
    match serde_json::from_value::<game_manifest::Activity>(current) {
        Ok(new) => *a = new,
        Err(e) => return (StatusCode::BAD_REQUEST, format!("invalid patch: {e}")).into_response(),
    }
    if let Some(sess) = g.session.as_mut() {
        sess.append_user_note(format!(
            "[creator edited activity '{id}' inline] {}",
            serde_json::to_string(&patch).unwrap_or_default()
        ));
    }
    axum::Json(json!({ "ok": true })).into_response()
}

// ---- WebSocket chat ----------------------------------------------------

/// Launch the game preview: build dist/, start a Python HTTP server on
/// :8080, and open the browser. Uses the real dist/ directory (not the
/// embedded preview), so the game runs exactly as it would for end users.
async fn post_preview_launch(State(s): State<AppState>) -> impl IntoResponse {
    // Build dist/ from the current manifest.
    {
        let guard = s.inner.lock().await;
        let Some(m) = guard.manifest.as_ref() else {
            return (StatusCode::BAD_REQUEST, "no manifest").into_response();
        };
        if let Err(e) = builder::assemble(&s.out_dir, m) {
            return (StatusCode::INTERNAL_SERVER_ERROR, format!("build: {e:#}")).into_response();
        }
    }
    // Kill any existing preview server on :8080.
    let _ = std::process::Command::new("lsof")
        .args(["-ti", ":8080"])
        .output()
        .ok()
        .and_then(|o| {
            let pids = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !pids.is_empty() {
                std::process::Command::new("kill")
                    .args(pids.split('\n'))
                    .output()
                    .ok()
            } else {
                None
            }
        });
    // Spawn Python HTTP server in the background.
    let out_dir = s.out_dir.clone();
    std::thread::spawn(move || {
        let _ = std::process::Command::new("python3")
            .args(["-m", "http.server", "8080"])
            .current_dir(&out_dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    });
    // Give the server a moment to start, then open the browser.
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    launch_chrome_app("http://127.0.0.1:8080");
    axum::Json(json!({ "ok": true, "url": "http://127.0.0.1:8080" })).into_response()
}

/// Patch the world map. Accepts the entire world_map object (not a deep
/// merge — the frontend sends the complete state after each edit).
async fn post_world_map_patch(
    State(s): State<AppState>,
    axum::Json(patch): axum::Json<Value>,
) -> impl IntoResponse {
    let mut g = s.inner.lock().await;
    let Some(m) = g.manifest.as_mut() else {
        return (StatusCode::BAD_REQUEST, "no manifest").into_response();
    };
    match serde_json::from_value::<Option<game_manifest::WorldMap>>(patch.clone()) {
        Ok(new) => m.world_map = new,
        Err(e) => {
            return (StatusCode::BAD_REQUEST, format!("invalid world_map: {e}")).into_response()
        }
    }
    if let Some(sess) = g.session.as_mut() {
        sess.append_user_note("[creator edited world_map via visual editor]".to_string());
    }
    axum::Json(json!({ "ok": true })).into_response()
}

/// Create a new empty world map with one node per level.
async fn post_world_map_new(State(s): State<AppState>) -> impl IntoResponse {
    let mut g = s.inner.lock().await;
    let Some(m) = g.manifest.as_mut() else {
        return (StatusCode::BAD_REQUEST, "no manifest").into_response();
    };
    if m.world_map.is_some() {
        return (StatusCode::CONFLICT, "world_map already exists").into_response();
    }
    // Auto-create one node per level, laid out horizontally.
    let mut nodes = Vec::new();
    let count = m.mission.levels.len().max(1);
    let spacing = 500.0 / count.max(1) as f32;
    for (i, level) in m.mission.levels.iter().enumerate() {
        nodes.push(game_manifest::MapNode {
            content: game_manifest::MapNodeContent::Level {
                level_id: level.id.clone(),
            },
            label: if level.title.is_empty() {
                level.id.clone()
            } else {
                level.title.clone()
            },
            x: 80.0 + i as f32 * spacing,
            y: 240.0,
            icon: None,
            initially_unlocked: i == 0,
            blocking: true,
        });
    }
    let paths: Vec<[usize; 2]> = (0..nodes.len().saturating_sub(1))
        .map(|i| [i, i + 1])
        .collect();
    let new_map = game_manifest::WorldMap {
        background_image: None,
        background_color: "#2a4a2e".into(),
        music: None,
        nodes,
        paths,
        start_node: 0,
    };
    let resp = serde_json::to_value(&new_map).unwrap_or_default();
    m.world_map = Some(new_map);
    drop(m);
    if let Some(sess) = g.session.as_mut() {
        sess.append_user_note("[creator added world_map via editor]".to_string());
    }
    axum::Json(json!({ "ok": true, "world_map": resp })).into_response()
}

/// Export a library game as a downloadable .tar.gz archive.
async fn get_library_export(Path(slug): Path<String>) -> Response {
    let dir = match crate::library::game_dir(&slug) {
        Ok(d) => d,
        Err(e) => return (StatusCode::BAD_REQUEST, format!("{e:#}")).into_response(),
    };
    if !dir.join("manifest.json").exists() {
        return (StatusCode::NOT_FOUND, format!("no game '{slug}'")).into_response();
    }
    // Pack to a temp file, then stream it back.
    let tmp = std::env::temp_dir().join(format!("{slug}.tar.gz"));
    if let Err(e) = crate::package::pack(&dir, &tmp) {
        return (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response();
    }
    match tokio::fs::read(&tmp).await {
        Ok(bytes) => {
            let _ = tokio::fs::remove_file(&tmp).await;
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "application/gzip")
                .header(
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"{slug}.tar.gz\""),
                )
                .body(Body::from(bytes))
                .unwrap()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response(),
    }
}

/// Import a .tar.gz game archive into the library.
async fn post_library_import(
    mut multipart: axum::extract::Multipart,
) -> impl IntoResponse {
    // Read the uploaded file from the multipart form.
    let mut data = Vec::new();
    while let Ok(Some(field)) = multipart.next_field().await {
        if field.name() == Some("file") || data.is_empty() {
            match field.bytes().await {
                Ok(b) => data = b.to_vec(),
                Err(e) => {
                    return (StatusCode::BAD_REQUEST, format!("read field: {e}")).into_response()
                }
            }
        }
    }
    if data.is_empty() {
        return (StatusCode::BAD_REQUEST, "no file uploaded").into_response();
    }
    // Write to a temp file and unpack.
    let tmp = std::env::temp_dir().join(format!("import-{}.tar.gz", std::process::id()));
    if let Err(e) = std::fs::write(&tmp, &data) {
        return (StatusCode::INTERNAL_SERVER_ERROR, format!("write tmp: {e}")).into_response();
    }
    // Unpack to a temp dir first to read the manifest and get the slug.
    let scratch = std::env::temp_dir().join(format!("import-scratch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    match crate::package::unpack(&tmp, &scratch) {
        Ok(_) => {}
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            let _ = std::fs::remove_dir_all(&scratch);
            return (StatusCode::BAD_REQUEST, format!("unpack: {e}")).into_response();
        }
    }
    let _ = std::fs::remove_file(&tmp);
    // Read the manifest to get the game slug.
    let manifest_path = scratch.join("manifest.json");
    let slug = if manifest_path.exists() {
        match std::fs::read(&manifest_path)
            .ok()
            .and_then(|b| serde_json::from_slice::<game_manifest::GameManifest>(&b).ok())
        {
            Some(m) => {
                if m.name.is_empty() {
                    "imported-game".to_string()
                } else {
                    m.name
                }
            }
            None => "imported-game".to_string(),
        }
    } else {
        let _ = std::fs::remove_dir_all(&scratch);
        return (StatusCode::BAD_REQUEST, "archive has no manifest.json").into_response();
    };
    // Move into the library.
    let lib_dir = match crate::library::game_dir(&slug) {
        Ok(d) => d,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&scratch);
            return (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response();
        }
    };
    if lib_dir.exists() {
        let _ = std::fs::remove_dir_all(&lib_dir);
    }
    if let Err(e) = std::fs::rename(&scratch, &lib_dir) {
        // rename may fail across filesystems; fall back to copy
        let _ = crate::package::unpack(
            &std::env::temp_dir().join(format!("import-{}.tar.gz", std::process::id())),
            &lib_dir,
        );
        let _ = std::fs::remove_dir_all(&scratch);
        if !lib_dir.join("manifest.json").exists() {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("move to library: {e}"),
            )
                .into_response();
        }
    }
    // Write meta.json.
    let meta = json!({
        "slug": slug,
        "title": slug,
        "version": "0.1.0",
        "updated_at": chrono::Utc::now().to_rfc3339(),
    });
    let _ = std::fs::write(
        lib_dir.join("meta.json"),
        serde_json::to_vec_pretty(&meta).unwrap_or_default(),
    );
    tracing::info!(slug = %slug, "imported game into library");
    axum::Json(json!({ "ok": true, "slug": slug })).into_response()
}

async fn ws_chat(ws: WebSocketUpgrade, State(s): State<AppState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, s))
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientMsg {
    UserMessage { text: String },
    Build,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ServerMsg {
    Connected,
    BuildOk {
        out: String,
    },
    BuildErr {
        message: String,
    },
    /// Inner event is nested under `event` so the frontend can parse it
    /// predictably rather than relying on tag-flattening.
    Event {
        event: AgentEvent,
    },
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let (mut tx_ws, mut rx_ws) = socket.split();
    let _ = tx_ws.send(WsMsg::Text(json(&ServerMsg::Connected))).await;

    // If this is the first connection (no manifest yet and only the
    // server-side seed in the session), kick off the greeting turn.
    // Skip when $GAME_DESIGNER_NO_GREETING is set (used by Playwright
    // tests so we don't burn Anthropic tokens on every page load).
    let skip_greeting = std::env::var("GAME_DESIGNER_NO_GREETING").is_ok();
    {
        let greet = state
            .greeted
            .swap(true, std::sync::atomic::Ordering::SeqCst);
        if !greet && !skip_greeting {
            let (evt_tx, mut evt_rx) = mpsc::channel::<AgentEvent>(32);
            let state2 = state.clone();
            let handle = tokio::spawn(async move {
                let mut g = state2.inner.lock().await;
                let sess = g.session.as_mut().unwrap();
                let _ = sess.run_streaming(&evt_tx).await;
            });
            while let Some(evt) = evt_rx.recv().await {
                let _ = tx_ws
                    .send(WsMsg::Text(json(&ServerMsg::Event { event: evt })))
                    .await;
            }
            let _ = handle.await;
        }
    }

    while let Some(Ok(msg)) = rx_ws.next().await {
        let WsMsg::Text(body) = msg else { continue };
        let Ok(client_msg) = serde_json::from_str::<ClientMsg>(body.as_str()) else {
            continue;
        };
        match client_msg {
            ClientMsg::UserMessage { text } => {
                let (evt_tx, mut evt_rx) = mpsc::channel::<AgentEvent>(32);
                // Spawn the agent step on a background task so we can
                // pump events to the socket concurrently.
                let state2 = state.clone();
                let handle = tokio::spawn(async move {
                    let mut g = state2.inner.lock().await;
                    let sess = g.session.as_mut().unwrap();
                    let res = sess.step_stream(text, &evt_tx).await;
                    drop(evt_tx); // close the channel
                    if let Ok(Some(m)) = &res {
                        g.manifest = Some(m.clone());
                    }
                    res
                });
                while let Some(evt) = evt_rx.recv().await {
                    let _ = tx_ws
                        .send(WsMsg::Text(json(&ServerMsg::Event { event: evt })))
                        .await;
                }
                if let Err(e) = handle.await.unwrap_or_else(|e| Err(anyhow::anyhow!("{e}"))) {
                    let _ = tx_ws
                        .send(WsMsg::Text(json(&ServerMsg::Event {
                            event: AgentEvent::Error {
                                message: format!("{e:#}"),
                            },
                        })))
                        .await;
                }
            }
            ClientMsg::Build => {
                let g = state.inner.lock().await;
                let msg = match g.manifest.as_ref() {
                    Some(m) => match builder::assemble(&state.out_dir, m) {
                        Ok(_) => ServerMsg::BuildOk {
                            out: state.out_dir.display().to_string(),
                        },
                        Err(e) => ServerMsg::BuildErr {
                            message: format!("{e:#}"),
                        },
                    },
                    None => ServerMsg::BuildErr {
                        message: "no manifest yet — keep designing".into(),
                    },
                };
                let _ = tx_ws.send(WsMsg::Text(json(&msg))).await;
            }
        }
    }
}

fn json<T: Serialize>(v: &T) -> axum::extract::ws::Utf8Bytes {
    serde_json::to_string(v).unwrap_or_default().into()
}
