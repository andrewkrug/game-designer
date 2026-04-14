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

    // 4. Fix mismatched image formats: the sprite generator sometimes
    //    returns JPEG data that gets saved with a .png extension. Macroquad
    //    infers the decoder from the extension and panics on the mismatch.
    //    Detect and convert any such files so the runtime always gets valid PNGs.
    fix_jpeg_as_png(&out.join("assets"));

    // 5. Remove solid backgrounds from character/item sprites. The sprite
    //    generator produces JPEGs with solid backgrounds; after the JPEG→PNG
    //    conversion above, flood-fill from the edges to make backgrounds
    //    transparent.
    remove_sprite_backgrounds(&out.join("assets"));

    // 6. Trim SFX files to 1 second max. The music generator produces
    //    full-length tracks even when asked for short effects.
    trim_sfx(&out.join("assets"));

    Ok(())
}

/// Trim any `sfx_*.mp3` files to 1 second using ffmpeg (if available).
fn trim_sfx(asset_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(asset_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !name.starts_with("sfx_") || !name.ends_with(".mp3") {
            continue;
        }
        let tmp = path.with_extension("tmp.mp3");
        let status = std::process::Command::new("ffmpeg")
            .args([
                "-y", "-i",
                path.to_str().unwrap_or(""),
                "-t", "1.0",
                "-af", "afade=t=out:st=0.7:d=0.3",
                "-b:a", "128k",
                tmp.to_str().unwrap_or(""),
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        match status {
            Ok(s) if s.success() => {
                let _ = std::fs::rename(&tmp, &path);
                tracing::info!(path = %path.display(), "trimmed SFX to 1s");
            }
            _ => {
                let _ = std::fs::remove_file(&tmp);
                // ffmpeg not available — the runtime's tick_sfx will cap at 1s anyway
            }
        }
    }
}

/// Flood-fill background removal for character/item sprite PNGs. Skips
/// landscape/background images (filenames containing "bg_", "landscape", etc.).
/// Starts from all edge pixels, and makes connected pixels within a color
/// tolerance of the corner color transparent.
fn remove_sprite_backgrounds(asset_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(asset_dir) else {
        return;
    };
    let skip = ["bg_", "landscape", "bistro", "cellar", "wine_", "box_art", "rooftop", "view_image"];
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !name.ends_with(".png") {
            continue;
        }
        if skip.iter().any(|s| name.to_lowercase().contains(s)) {
            continue;
        }
        let Ok(img) = image::open(&path) else { continue };
        let mut rgba = img.to_rgba8();
        let (w, h) = (rgba.width(), rgba.height());
        if w == 0 || h == 0 {
            continue;
        }

        // Reference color from top-left corner.
        let ref_pixel = rgba.get_pixel(0, 0);
        let ref_rgb = [ref_pixel[0], ref_pixel[1], ref_pixel[2]];
        let tolerance: i16 = 45;

        // BFS flood fill from all edge pixels.
        let mut visited = vec![false; (w * h) as usize];
        let mut queue = std::collections::VecDeque::new();

        // Seed with all edge pixels.
        for x in 0..w {
            queue.push_back((x, 0));
            queue.push_back((x, h - 1));
        }
        for y in 0..h {
            queue.push_back((0, y));
            queue.push_back((w - 1, y));
        }

        let mut changed = 0u32;
        while let Some((x, y)) = queue.pop_front() {
            let idx = (y * w + x) as usize;
            if visited[idx] {
                continue;
            }
            visited[idx] = true;

            let p = rgba.get_pixel(x, y);
            let dr = (p[0] as i16 - ref_rgb[0] as i16).abs();
            let dg = (p[1] as i16 - ref_rgb[1] as i16).abs();
            let db = (p[2] as i16 - ref_rgb[2] as i16).abs();

            if dr <= tolerance && dg <= tolerance && db <= tolerance {
                rgba.put_pixel(x, y, image::Rgba([p[0], p[1], p[2], 0]));
                changed += 1;

                // Expand to neighbors.
                if x > 0 && !visited[idx - 1] { queue.push_back((x - 1, y)); }
                if x + 1 < w && !visited[idx + 1] { queue.push_back((x + 1, y)); }
                if y > 0 && !visited[(idx as u32 - w) as usize] { queue.push_back((x, y - 1)); }
                if y + 1 < h && !visited[(idx as u32 + w) as usize] { queue.push_back((x, y + 1)); }
            }
        }

        let pct = changed * 100 / (w * h);
        if pct > 5 {
            if rgba.save(&path).is_ok() {
                tracing::info!(path = %path.display(), pct, "removed sprite background");
            }
        }
    }
}

/// Convert any .png files that are actually JPEG data into real PNGs.
fn fix_jpeg_as_png(asset_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(asset_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("png") {
            continue;
        }
        // JPEG files start with 0xFF 0xD8; PNG with 0x89 0x50.
        let Ok(header) = std::fs::read(&path).map(|b| b.get(..2).map(|h| [h[0], h[1]])) else {
            continue;
        };
        if header == Some([0xFF, 0xD8]) {
            // This .png is actually JPEG. Decode and re-encode as PNG.
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let Ok(img) = image::load_from_memory(&bytes) else {
                tracing::warn!("failed to decode JPEG-as-PNG: {}", path.display());
                continue;
            };
            if img.save(&path).is_ok() {
                tracing::info!(path = %path.display(), "converted JPEG→PNG");
            }
        }
    }
}
