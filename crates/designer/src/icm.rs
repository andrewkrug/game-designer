//! Integrated Character Memory — persistent cache of generated assets so
//! the designer never regenerates the same character/music/sfx twice.
//!
//! Storage: a single JSON file per game at
//!   ~/.config/game-designer/icm/<game-name>.json
//!
//! Pluggable backend: today it's a plain file; tomorrow this module can
//! shell out to `rtk icm get/put` or an HTTP store without changing the
//! callers. Keep the public API tiny.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Kind of asset the ICM remembers. Becomes the key-prefix on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetKind {
    Sprite,
    Music,
    Sfx,
}

impl AssetKind {
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Sprite => "sprite",
            Self::Music => "music",
            Self::Sfx => "sfx",
        }
    }

    /// Which generation tool names belong to this kind.
    pub fn from_tool(name: &str) -> Option<Self> {
        match name {
            "generate_sprite" | "generate_landscape" | "generate_sprite_sheet" => {
                Some(Self::Sprite)
            }
            "generate_music" | "generate_loop" | "remix_music" => Some(Self::Music),
            "generate_sfx" => Some(Self::Sfx),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct IcmEntry {
    /// Resolved on-disk filename (e.g. "blt_the_brave.png"). The file
    /// sits in the game's assets directory; the manifest references it.
    pub file: String,
    /// SHA-256 of the prompt that created this asset — used to warn when
    /// the creator asks for "the same" thing but the prompt changed.
    pub prompt_hash: String,
    /// Human-readable record of the original prompt, for UI display.
    pub prompt: String,
    pub created: String,
    #[serde(default)]
    pub regenerated: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct IcmFile {
    pub game: String,
    #[serde(default)]
    pub entries: BTreeMap<String, IcmEntry>,
}

/// In-memory ICM for the current session. Writes through to disk on
/// every mutation so crashes don't lose memory.
pub struct Icm {
    root: PathBuf,
    game: String,
    file: IcmFile,
}

impl Icm {
    pub fn load(game: &str) -> Result<Self> {
        let root = icm_root()?;
        std::fs::create_dir_all(&root)?;
        let path = game_path(&root, game);
        let file = if path.exists() {
            let txt = std::fs::read_to_string(&path)
                .with_context(|| format!("read {}", path.display()))?;
            serde_json::from_str(&txt).unwrap_or_else(|_| IcmFile {
                game: game.into(),
                entries: Default::default(),
            })
        } else {
            IcmFile {
                game: game.into(),
                entries: Default::default(),
            }
        };
        Ok(Self {
            root,
            game: game.to_string(),
            file,
        })
    }

    /// Re-key to a new game (called when the creator first names the
    /// game, or renames it). Carries any `_pending` entries forward.
    pub fn rekey(&mut self, new_game: &str) -> Result<()> {
        if new_game == self.game {
            return Ok(());
        }
        self.game = new_game.to_string();
        self.file.game = new_game.to_string();
        self.save()?;
        Ok(())
    }

    pub fn current_game(&self) -> &str {
        &self.game
    }

    pub fn entries(&self) -> &BTreeMap<String, IcmEntry> {
        &self.file.entries
    }

    pub fn key(kind: AssetKind, id: &str) -> String {
        format!("{}:{}", kind.prefix(), id)
    }

    /// Look up by (kind, id). Returns None if nothing cached.
    pub fn get(&self, kind: AssetKind, id: &str) -> Option<&IcmEntry> {
        self.file.entries.get(&Self::key(kind, id))
    }

    /// Remember a freshly generated asset. Overwrites any existing entry
    /// and bumps the regen count.
    pub fn remember(
        &mut self,
        kind: AssetKind,
        id: &str,
        file: String,
        prompt: String,
    ) -> Result<()> {
        let k = Self::key(kind, id);
        let regen = self
            .file
            .entries
            .get(&k)
            .map(|e| e.regenerated + 1)
            .unwrap_or(0);
        let entry = IcmEntry {
            file,
            prompt_hash: hash(&prompt),
            prompt,
            created: now_iso(),
            regenerated: regen,
        };
        self.file.entries.insert(k, entry);
        self.save()
    }

    /// Forget an entry, allowing the next generate call to hit the
    /// backing MCP server again. Returns true if something was removed.
    pub fn forget(&mut self, key: &str) -> Result<bool> {
        let removed = self.file.entries.remove(key).is_some();
        if removed {
            self.save()?;
        }
        Ok(removed)
    }

    fn save(&self) -> Result<()> {
        let path = game_path(&self.root, &self.game);
        let txt = serde_json::to_string_pretty(&self.file)?;
        std::fs::write(&path, txt).with_context(|| format!("write {}", path.display()))
    }
}

fn icm_root() -> Result<PathBuf> {
    let home = dirs::home_dir().ok_or_else(|| anyhow::anyhow!("no home"))?;
    Ok(home.join(".config").join("game-designer").join("icm"))
}

fn game_path(root: &Path, game: &str) -> PathBuf {
    let slug: String = game
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let slug = if slug.is_empty() {
        "_unnamed".to_string()
    } else {
        slug
    };
    root.join(format!("{slug}.json"))
}

fn hash(s: &str) -> String {
    let mut h = Sha256::new();
    h.update(s.as_bytes());
    format!("sha256:{:x}", h.finalize())
}

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}
