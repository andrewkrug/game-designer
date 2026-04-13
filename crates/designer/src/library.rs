//! Game library — multi-game workspace at `~/.config/game-designer/library/`.
//!
//! Layout:
//!     library/
//!       <slug>/
//!         manifest.json      last finalized manifest (rehydrates sidebar)
//!         messages.jsonl     conversation history (one message per line)
//!         assets/            generated sprites, audio, landscapes
//!         dist/              last-built runnable (optional)
//!         meta.json          updated_at + display title + thumbnail hint
//!
//! ICM continues to live at `~/.config/game-designer/icm/<slug>.json` so a
//! game's memory is shared across all sessions against that slug.

use anyhow::{Context, Result};
use game_manifest::GameManifest;
use include_dir::{Dir, include_dir};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The pre-built "Battle Sandwich" demo game, embedded at compile time.
static BATTLE_DIST: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/../../web/.battle-dist");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryEntry {
    pub slug: String,
    pub title: String,
    pub version: String,
    pub updated_at: String,
    /// Filename of the character/background sprite used as a fallback card
    /// thumbnail (lives in the game's assets/).
    pub thumbnail: Option<String>,
    /// True if a generated "box art" cover exists at `box_art.png` in the
    /// game's library dir. When set, the UI prefers it over `thumbnail`.
    pub has_box_art: bool,
    pub sprite_count: usize,
    pub audio_count: usize,
    pub level_count: usize,
}

pub fn root() -> Result<PathBuf> {
    let home = dirs::home_dir().ok_or_else(|| anyhow::anyhow!("no home"))?;
    let p = home.join(".config").join("game-designer").join("library");
    std::fs::create_dir_all(&p)?;
    Ok(p)
}

pub fn game_dir(slug: &str) -> Result<PathBuf> {
    Ok(root()?.join(sanitize(slug)))
}

fn sanitize(slug: &str) -> String {
    slug.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

/// List every game in the library, sorted newest-first by `updated_at`.
pub fn list() -> Result<Vec<LibraryEntry>> {
    let root = root()?;
    let mut out = Vec::new();
    for e in std::fs::read_dir(&root)?.flatten() {
        if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let slug = e.file_name().to_string_lossy().to_string();
        if slug.starts_with('.') || slug.starts_with('_') {
            continue;
        }
        if let Ok(entry) = load_entry(&slug) {
            out.push(entry);
        }
    }
    out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(out)
}

fn load_entry(slug: &str) -> Result<LibraryEntry> {
    let dir = game_dir(slug)?;
    let manifest_path = dir.join("manifest.json");
    let (title, version, sprite_count, audio_count, level_count, thumbnail) =
        if manifest_path.exists() {
            let bytes = std::fs::read(&manifest_path)?;
            let m: GameManifest = serde_json::from_slice(&bytes)?;
            // Prefer the player sprite as the card thumbnail, then first
            // level background, then any sprite. Landscapes beat icons
            // because they read better at card size.
            let thumb = {
                let by_key = |k: &str| m.assets.sprites.get(k).cloned();
                by_key(&m.player.sprite)
                    .or_else(|| m.player.sprite.clone().into())
                    .or_else(|| {
                        m.mission
                            .levels
                            .first()
                            .and_then(|l| l.background_image.clone())
                            .and_then(|k| by_key(&k).or(Some(k)))
                    })
                    .or_else(|| m.assets.sprites.values().next().cloned())
            };
            (
                m.title,
                m.version,
                m.assets.sprites.len(),
                m.assets.audio.len(),
                m.mission.levels.len(),
                thumb,
            )
        } else {
            (slug.to_string(), "0.0.0".into(), 0, 0, 0, None)
        };
    let meta_path = dir.join("meta.json");
    let updated_at = std::fs::metadata(&manifest_path)
        .or_else(|_| std::fs::metadata(&meta_path))
        .and_then(|m| m.modified())
        .map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339())
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".into());
    Ok(LibraryEntry {
        slug: slug.to_string(),
        title,
        version,
        updated_at,
        thumbnail,
        has_box_art: dir.join("box_art.png").exists(),
        sprite_count,
        audio_count,
        level_count,
    })
}

/// Save the active session under `slug`: the manifest, assets, and — when
/// provided — the full conversation history (messages.jsonl) so the
/// prompts that created the game are preserved alongside the artifact.
pub fn save<M: serde::Serialize>(
    slug: &str,
    manifest: &GameManifest,
    src_dist: &Path,
    messages: Option<&[M]>,
) -> Result<PathBuf> {
    let dir = game_dir(slug)?;
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("manifest.json"),
        serde_json::to_vec_pretty(manifest)?,
    )?;
    let src_assets = src_dist.join("assets");
    let dst_assets = dir.join("assets");
    if src_assets.is_dir() {
        copy_dir(&src_assets, &dst_assets)?;
    }
    // Also snapshot runtime.wasm / index.html / mq_js_bundle.js if they
    // were built. Makes each game's library dir a fully self-contained,
    // reproducible artifact that `unpackage` can reach directly.
    for f in ["runtime.wasm", "index.html", "mq_js_bundle.js"] {
        let sp = src_dist.join(f);
        if sp.exists() {
            let _ = std::fs::copy(&sp, dir.join(f));
        }
    }
    // Archive the conversation history alongside the artifact. One JSON
    // object per line so it's easy to tail/append later.
    if let Some(msgs) = messages {
        let mut buf = String::new();
        for m in msgs {
            buf.push_str(&serde_json::to_string(m)?);
            buf.push('\n');
        }
        std::fs::write(dir.join("messages.jsonl"), buf)?;
    }
    let meta = serde_json::json!({
        "slug": slug,
        "title": manifest.title,
        "version": manifest.version,
        "updated_at": chrono::Utc::now().to_rfc3339(),
        "message_count": messages.map(|m| m.len()),
    });
    std::fs::write(dir.join("meta.json"), serde_json::to_vec_pretty(&meta)?)?;
    Ok(dir)
}

pub fn load_manifest(slug: &str) -> Result<GameManifest> {
    let path = game_dir(slug)?.join("manifest.json");
    let bytes = std::fs::read(&path).with_context(|| format!("read {}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(Into::into)
}

/// Read back the saved conversation (messages.jsonl) for a game, parsing
/// each line as `T`. Returns empty vec if the file doesn't exist.
pub fn load_messages<T: serde::de::DeserializeOwned>(slug: &str) -> Result<Vec<T>> {
    let path = game_dir(slug)?.join("messages.jsonl");
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<T>(line) {
            Ok(m) => out.push(m),
            Err(e) => {
                tracing::warn!("messages.jsonl line {i}: {e}");
            }
        }
    }
    Ok(out)
}

/// Seed the "battle-sandwich" demo game into the library when no games exist
/// yet, so the Game Library view is never empty on first launch.
pub fn seed_demo_if_empty() -> Result<()> {
    let root = root()?;
    let has_games = std::fs::read_dir(&root)?.flatten().any(|e| {
        e.file_type().map(|t| t.is_dir()).unwrap_or(false)
            && !e.file_name().to_string_lossy().starts_with('.')
            && !e.file_name().to_string_lossy().starts_with('_')
    });
    if has_games {
        return Ok(());
    }

    let slug = "battle-sandwich";
    let dir = game_dir(slug)?;
    std::fs::create_dir_all(&dir)?;
    extract_embedded(&BATTLE_DIST, &dir)?;

    // Write meta.json so the card shows a proper timestamp.
    let meta = serde_json::json!({
        "slug": slug,
        "title": "Battle Sandwich",
        "version": "0.2.0",
        "updated_at": chrono::Utc::now().to_rfc3339(),
    });
    std::fs::write(dir.join("meta.json"), serde_json::to_vec_pretty(&meta)?)?;

    // Use the bistro rooftop background as box art so the card has a cover
    // image without requiring the sprite MCP at seed time.
    let cover_src = dir.join("assets").join("bistro_roof_bg.png");
    if cover_src.exists() {
        let _ = std::fs::copy(&cover_src, dir.join("box_art.png"));
    }

    tracing::info!("seeded demo game '{slug}' into library");
    Ok(())
}

/// Recursively extract an embedded `include_dir` tree to disk.
fn extract_embedded(dir: &Dir<'_>, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for file in dir.files() {
        let name = file
            .path()
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("bad embedded path"))?;
        std::fs::write(dst.join(name), file.contents())?;
    }
    for sub in dir.dirs() {
        let name = sub
            .path()
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("bad embedded dir"))?;
        extract_embedded(sub, &dst.join(name))?;
    }
    Ok(())
}

fn copy_dir(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)?.flatten() {
        let sp = e.path();
        let dp = dst.join(e.file_name());
        if sp.is_dir() {
            copy_dir(&sp, &dp)?;
        } else {
            std::fs::copy(&sp, &dp)?;
        }
    }
    Ok(())
}
