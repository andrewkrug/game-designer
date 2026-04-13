//! Thin wrappers around the sprite-generator and music-generator MCP servers.
//!
//! The designer spawns each server as a child process and talks MCP over
//! stdio. Servers inherit environment (GEMINI_API_KEY, etc.).

use anyhow::{Context, Result};
use rmcp::RoleClient;
use rmcp::model::CallToolRequestParams;
use rmcp::service::{RunningService, ServiceExt};
use rmcp::transport::TokioChildProcess;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use tokio::process::Command;

type Svc = Arc<RunningService<RoleClient, ()>>;

fn child(bin: &str, asset_dir: &Path, out_env: &str) -> Result<TokioChildProcess> {
    // Resolve the bin: if the literal path doesn't exist, try PATH lookup,
    // then a few well-known fallback locations. Fail with a helpful message.
    let resolved = resolve_bin(bin).with_context(|| {
        format!(
            "MCP binary '{bin}' not found. Pass --sprite-bin / --music-bin, set \
             SPRITE_GENERATOR_BIN / MUSIC_GENERATOR_BIN, or ensure the binary is on PATH."
        )
    })?;
    let mut cmd = Command::new(&resolved);
    cmd.env(out_env, asset_dir);
    tracing::debug!(bin = %resolved.display(), "spawning MCP child");
    TokioChildProcess::new(cmd).context("spawn MCP child process")
}

fn resolve_bin(bin: &str) -> Result<std::path::PathBuf> {
    use std::path::PathBuf;
    let direct = PathBuf::from(bin);
    if direct.exists() {
        return Ok(direct);
    }

    // PATH lookup for bare names.
    if !bin.contains('/') {
        if let Ok(path) = std::env::var("PATH") {
            for dir in path.split(':') {
                let p = PathBuf::from(dir).join(bin);
                if p.exists() {
                    return Ok(p);
                }
            }
        }
    }

    // Well-known workspace fallbacks.
    if let Some(home) = dirs::home_dir() {
        let name = std::path::Path::new(bin)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| bin.to_string());
        let crate_dir = match name.as_str() {
            "sprite-generator" => "sprite-generator",
            "music-generator" => "8bit-music-generator",
            _ => "",
        };
        if !crate_dir.is_empty() {
            let p = home
                .join("workspace")
                .join(crate_dir)
                .join("target/release")
                .join(&name);
            if p.exists() {
                return Ok(p);
            }
        }
    }

    anyhow::bail!("not found: {bin}")
}

pub struct SpriteClient {
    svc: Svc,
}
pub struct MusicClient {
    svc: Svc,
}

async fn connect(transport: TokioChildProcess) -> Result<Svc> {
    let svc = ().serve(transport).await.context("MCP handshake")?;
    Ok(Arc::new(svc))
}

impl SpriteClient {
    pub async fn spawn(bin: &str, asset_dir: &Path) -> Result<Self> {
        let t = child(bin, asset_dir, "SPRITE_OUTPUT_DIR")?;
        Ok(Self {
            svc: connect(t).await?,
        })
    }
    pub async fn call(&self, tool: &str, args: Value) -> Result<Value> {
        call_tool(&self.svc, tool, args).await
    }
}

impl MusicClient {
    pub async fn spawn(bin: &str, asset_dir: &Path) -> Result<Self> {
        let t = child(bin, asset_dir, "MUSIC_OUTPUT_DIR")?;
        Ok(Self {
            svc: connect(t).await?,
        })
    }
    pub async fn call(&self, tool: &str, args: Value) -> Result<Value> {
        call_tool(&self.svc, tool, args).await
    }
}

async fn call_tool(svc: &Svc, tool: &str, args: Value) -> Result<Value> {
    let args_map = match args {
        Value::Object(m) => Some(m),
        Value::Null => None,
        other => anyhow::bail!("tool args must be object, got {other}"),
    };
    let result = svc
        .call_tool(CallToolRequestParams {
            name: tool.to_string().into(),
            arguments: args_map,
            meta: Default::default(),
            task: Default::default(),
        })
        .await
        .with_context(|| format!("call_tool {tool}"))?;

    // IMPORTANT: strip embedded base64 image/audio from the tool result before
    // feeding it back to Claude. Those blobs are multi-MB and have already been
    // saved to disk by the MCP server — all Claude needs is the filename (which
    // the server also returns as a text block).
    let text_only: Vec<Value> = result
        .content
        .iter()
        .filter_map(|c| {
            let v = serde_json::to_value(c).ok()?;
            match v.get("type").and_then(|t| t.as_str()) {
                Some("text") => Some(v),
                // Drop image / audio / other binary blocks.
                _ => None,
            }
        })
        .collect();
    Ok(json!({
        "is_error": result.is_error.unwrap_or(false),
        "content": text_only,
    }))
}
