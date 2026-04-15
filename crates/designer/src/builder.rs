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
    let skip = ["bg_", "landscape", "bistro", "cellar", "wine_", "box_art", "rooftop", "view_image", "scene_image", "world_map", "grand_kitchen"];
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

        // Adaptive flood-fill: each pixel is compared to its NEIGHBOR
        // (not a single global reference). This handles gradient backgrounds
        // where the color shifts across the image. We seed from edges and
        // propagate inward as long as adjacent pixels are similar.
        let tolerance: i16 = 35;

        let mut visited = vec![false; (w * h) as usize];
        // Queue stores (x, y, reference_r, reference_g, reference_b)
        let mut queue: std::collections::VecDeque<(u32, u32, u8, u8, u8)> =
            std::collections::VecDeque::new();

        // Seed with all edge pixels — each carries its own color as ref.
        for x in 0..w {
            let p = rgba.get_pixel(x, 0);
            queue.push_back((x, 0, p[0], p[1], p[2]));
            let p = rgba.get_pixel(x, h - 1);
            queue.push_back((x, h - 1, p[0], p[1], p[2]));
        }
        for y in 1..h - 1 {
            let p = rgba.get_pixel(0, y);
            queue.push_back((0, y, p[0], p[1], p[2]));
            let p = rgba.get_pixel(w - 1, y);
            queue.push_back((w - 1, y, p[0], p[1], p[2]));
        }

        let mut changed = 0u32;
        while let Some((x, y, rr, rg, rb)) = queue.pop_front() {
            let idx = (y * w + x) as usize;
            if visited[idx] {
                continue;
            }
            visited[idx] = true;

            let [pr, pg, pb, _pa] = rgba.get_pixel(x, y).0;
            let dr = (pr as i16 - rr as i16).abs();
            let dg = (pg as i16 - rg as i16).abs();
            let db = (pb as i16 - rb as i16).abs();

            if dr <= tolerance && dg <= tolerance && db <= tolerance {
                rgba.put_pixel(x, y, image::Rgba([pr, pg, pb, 0]));
                changed += 1;

                let (cr, cg, cb) = (pr, pg, pb);
                if x > 0 && !visited[idx - 1] { queue.push_back((x - 1, y, cr, cg, cb)); }
                if x + 1 < w && !visited[idx + 1] { queue.push_back((x + 1, y, cr, cg, cb)); }
                if y > 0 && !visited[(idx as u32 - w) as usize] { queue.push_back((x, y - 1, cr, cg, cb)); }
                if y + 1 < h && !visited[(idx as u32 + w) as usize] { queue.push_back((x, y + 1, cr, cg, cb)); }
            }
        }

        let pct = changed * 100 / (w * h);
        if pct > 5 {
            // Erode the alpha edge by 3px to remove the halo left by
            // JPEG compression artifacts at the character boundary.
            erode_alpha(&mut rgba, 5);
            // Feather: make remaining edge pixels semi-transparent for
            // a smoother blend against any background.
            feather_alpha_edge(&mut rgba);
            if rgba.save(&path).is_ok() {
                tracing::info!(path = %path.display(), pct, "removed sprite background");
            }
        }
    }
}

/// Erode transparent pixels inward: any opaque pixel adjacent to a
/// transparent pixel becomes transparent. Repeat `rounds` times.
fn erode_alpha(img: &mut image::RgbaImage, rounds: u32) {
    let (w, h) = (img.width(), img.height());
    for _ in 0..rounds {
        let mut to_clear = Vec::new();
        for y in 0..h {
            for x in 0..w {
                if img.get_pixel(x, y)[3] == 0 {
                    continue; // already transparent
                }
                // Check if any neighbor is transparent
                let has_transparent_neighbor = [
                    x > 0 && img.get_pixel(x - 1, y)[3] == 0,
                    x + 1 < w && img.get_pixel(x + 1, y)[3] == 0,
                    y > 0 && img.get_pixel(x, y - 1)[3] == 0,
                    y + 1 < h && img.get_pixel(x, y + 1)[3] == 0,
                ]
                .iter()
                .any(|&b| b);
                if has_transparent_neighbor {
                    to_clear.push((x, y));
                }
            }
        }
        for (x, y) in to_clear {
            let p = img.get_pixel(x, y).0;
            img.put_pixel(x, y, image::Rgba([p[0], p[1], p[2], 0]));
        }
    }
}

/// Make opaque pixels adjacent to transparency semi-transparent for a
/// smooth edge blend. Applies to the 2-pixel border around the character.
fn feather_alpha_edge(img: &mut image::RgbaImage) {
    let (w, h) = (img.width(), img.height());
    // Two passes: outer ring at 40% alpha, inner ring at 70% alpha.
    for (alpha, pass) in [(102u8, 0), (178u8, 1)] {
        let _ = pass;
        let mut targets = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let p = img.get_pixel(x, y).0;
                if p[3] == 0 { continue; }
                if p[3] < 255 { continue; } // already feathered
                let has_trans = [
                    x > 0 && img.get_pixel(x-1, y)[3] < 255,
                    x+1 < w && img.get_pixel(x+1, y)[3] < 255,
                    y > 0 && img.get_pixel(x, y-1)[3] < 255,
                    y+1 < h && img.get_pixel(x, y+1)[3] < 255,
                ].iter().any(|&b| b);
                if has_trans {
                    targets.push((x, y));
                }
            }
        }
        for (x, y) in targets {
            let p = img.get_pixel(x, y).0;
            img.put_pixel(x, y, image::Rgba([p[0], p[1], p[2], alpha]));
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
