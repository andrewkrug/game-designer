//! Pack / unpack a game package as a portable `.tar.gz` archive.
//!
//! A "game package" is the entire `dist/` directory — manifest, assets,
//! index.html, and runtime.wasm. The archive preserves the folder as its
//! top-level entry, so unpacking produces a ready-to-run directory.

use anyhow::{Context, Result};
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use std::fs::File;
use std::path::{Path, PathBuf};

/// Create `archive` from `dir`. The directory is stored under its basename
/// inside the archive (so unpacking in a fresh location recreates `dist/`).
pub fn pack(dir: &Path, archive: &Path) -> Result<()> {
    if !dir.is_dir() {
        anyhow::bail!("not a directory: {}", dir.display());
    }
    let basename = dir
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("bad dir name: {}", dir.display()))?;
    let f = File::create(archive).with_context(|| format!("create {}", archive.display()))?;
    let gz = GzEncoder::new(f, Compression::default());
    let mut t = tar::Builder::new(gz);
    t.follow_symlinks(false);
    t.append_dir_all(basename, dir)
        .with_context(|| format!("append {}", dir.display()))?;
    t.into_inner()?.finish()?;
    tracing::info!(archive = %archive.display(), "packaged");
    Ok(())
}

/// Extract `archive` into `out_dir`. If the archive has a single top-level
/// directory, contents are flattened into `out_dir` (so unpacking a `dist/`
/// archive into `./dist2/` gives `./dist2/manifest.json`, not
/// `./dist2/dist/manifest.json`).
pub fn unpack(archive: &Path, out_dir: &Path) -> Result<PathBuf> {
    let f = File::open(archive).with_context(|| format!("open {}", archive.display()))?;
    let gz = GzDecoder::new(f);
    let mut tar = tar::Archive::new(gz);

    std::fs::create_dir_all(out_dir)?;

    // Collect entries to a temp location first so we can detect the single-
    // top-level-dir shape without rewinding. Easier: extract then flatten.
    let scratch = tempfile_dir(out_dir)?;
    tar.unpack(&scratch)
        .with_context(|| format!("unpack {}", archive.display()))?;

    // If scratch has exactly one child dir and nothing else, move its
    // contents up into out_dir and remove scratch. Otherwise move all of
    // scratch's children into out_dir.
    let mut children: Vec<_> = std::fs::read_dir(&scratch)?.flatten().collect();
    if children.len() == 1 && children[0].file_type()?.is_dir() {
        let inner = children.remove(0).path();
        for e in std::fs::read_dir(&inner)?.flatten() {
            let dst = out_dir.join(e.file_name());
            move_path(&e.path(), &dst)?;
        }
    } else {
        for e in children {
            let dst = out_dir.join(e.file_name());
            move_path(&e.path(), &dst)?;
        }
    }
    let _ = std::fs::remove_dir_all(&scratch);
    tracing::info!(out = %out_dir.display(), "unpacked");
    Ok(out_dir.to_path_buf())
}

fn tempfile_dir(near: &Path) -> Result<PathBuf> {
    let p = near.join(format!(".unpack-{}", std::process::id()));
    if p.exists() {
        std::fs::remove_dir_all(&p)?;
    }
    std::fs::create_dir_all(&p)?;
    Ok(p)
}

fn move_path(src: &Path, dst: &Path) -> Result<()> {
    if dst.exists() {
        if dst.is_dir() {
            std::fs::remove_dir_all(dst)?;
        } else {
            std::fs::remove_file(dst)?;
        }
    }
    // Prefer rename; fall back to recursive copy across filesystems.
    if std::fs::rename(src, dst).is_err() {
        copy_recursive(src, dst)?;
        if src.is_dir() {
            std::fs::remove_dir_all(src)?;
        } else {
            std::fs::remove_file(src)?;
        }
    }
    Ok(())
}

fn copy_recursive(src: &Path, dst: &Path) -> Result<()> {
    if src.is_dir() {
        std::fs::create_dir_all(dst)?;
        for e in std::fs::read_dir(src)?.flatten() {
            copy_recursive(&e.path(), &dst.join(e.file_name()))?;
        }
    } else {
        std::fs::copy(src, dst)?;
    }
    Ok(())
}
