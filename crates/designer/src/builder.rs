//! Assembles the final `dist/` folder: manifest, assets (already in place),
//! the WASM runtime, and an index.html loader.

use anyhow::{Context, Result};
use game_manifest::GameManifest;
use std::fs;
use std::path::Path;

const INDEX_HTML: &str = include_str!("../../../templates/index.html");

pub fn assemble(out: &Path, manifest: &GameManifest) -> Result<()> {
    fs::create_dir_all(out)?;

    // 1. manifest.json
    let manifest_path = out.join("manifest.json");
    fs::write(&manifest_path, serde_json::to_vec_pretty(manifest)?)
        .with_context(|| format!("write {}", manifest_path.display()))?;

    // 2. index.html
    fs::write(out.join("index.html"), INDEX_HTML)?;

    // 3. runtime.wasm — check $GAME_RUNTIME_WASM first (set in the Docker
    //    image), otherwise fall back to the Makefile-built location.
    let runtime_dst = out.join("runtime.wasm");
    let candidates = [
        std::env::var("GAME_RUNTIME_WASM")
            .ok()
            .map(std::path::PathBuf::from),
        Some(std::path::PathBuf::from(
            "target/wasm32-unknown-unknown/release/game-runtime.wasm",
        )),
    ];
    let mut copied = false;
    for c in candidates.into_iter().flatten() {
        if c.exists() {
            fs::copy(&c, &runtime_dst)?;
            tracing::info!(src = %c.display(), dst = %runtime_dst.display(), "copied runtime");
            copied = true;
            break;
        }
    }
    if !copied {
        tracing::warn!("runtime.wasm not found — dist will be missing the game binary");
    }
    Ok(())
}
