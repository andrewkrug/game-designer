//! Agent loop: Claude designs a game, calls sprite/music MCP tools to
//! produce assets, and finally emits a `GameManifest` via the
//! `finalize_manifest` tool.

use crate::anthropic::{Block, Client, Message, Request, Tool};
use crate::icm::{AssetKind, Icm};
use crate::mcp_client::{MusicClient, SpriteClient};
use anyhow::{Context, Result};
use game_manifest::GameManifest;
use serde::Serialize;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use tokio::sync::{Mutex, mpsc};

/// Streaming events emitted from a Session turn. These are the contract
/// between the agent loop and the web UI (over WebSocket).
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    TurnStart,
    AssistantText {
        text: String,
    },
    Thinking {
        text: String,
    },
    ToolUseStart {
        id: String,
        name: String,
        input: Value,
    },
    ToolUseResult {
        id: String,
        content: String,
        is_error: bool,
    },
    ManifestUpdate {
        manifest: GameManifest,
    },
    Error {
        message: String,
    },
    TurnEnd {
        finalized: bool,
    },
}

const SYSTEM: &str = include_str!("system_prompt.md");

pub struct Config<'a> {
    pub api_key: String,
    pub prompt: String,
    pub thinking_budget: u32,
    pub max_iterations: u32,
    pub sprite: &'a SpriteClient,
    pub music: &'a MusicClient,
    #[allow(dead_code)]
    pub asset_dir: &'a Path,
}

/// Stateful agent session — holds conversation history across
/// `run` (initial design) and subsequent `revise` calls driven by
/// user feedback.
pub struct Session<'a> {
    client: Client,
    tools: Vec<Tool>,
    messages: Vec<Message>,
    thinking_budget: u32,
    max_iterations: u32,
    sprite: &'a SpriteClient,
    music: &'a MusicClient,
    icm: Arc<Mutex<Icm>>,
}

impl<'a> Session<'a> {
    pub fn new(cfg: Config<'a>) -> Self {
        let icm = Icm::load("_unnamed").unwrap_or_else(|e| {
            tracing::warn!("icm load failed: {e}");
            Icm::load("_unnamed").expect("fallback load cannot fail")
        });
        Self::new_with_icm(cfg, Arc::new(Mutex::new(icm)))
    }

    pub fn new_with_icm(cfg: Config<'a>, icm: Arc<Mutex<Icm>>) -> Self {
        let messages = vec![Message::User {
            content: vec![Block::Text { text: cfg.prompt }],
        }];
        Self {
            client: Client::new(cfg.api_key),
            tools: tool_catalog(),
            messages,
            thinking_budget: cfg.thinking_budget,
            max_iterations: cfg.max_iterations,
            sprite: cfg.sprite,
            music: cfg.music,
            icm,
        }
    }

    pub fn icm(&self) -> Arc<Mutex<Icm>> {
        self.icm.clone()
    }
    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    /// Replace the conversation history wholesale — used on library open
    /// to rehydrate a saved session so subsequent turns see prior context.
    pub fn replace_messages(&mut self, msgs: Vec<Message>) {
        self.messages = msgs;
    }

    /// Run the agent loop until it emits a finalized manifest.
    pub async fn run(&mut self) -> Result<GameManifest> {
        self.drive().await
    }

    /// Push a free-form user message into the conversation and drive the
    /// agent forward. For chat-style interaction from the web UI.
    pub async fn step_stream(
        &mut self,
        user_text: String,
        tx: &mpsc::Sender<AgentEvent>,
    ) -> Result<Option<GameManifest>> {
        self.messages.push(Message::User {
            content: vec![Block::Text { text: user_text }],
        });
        self.drive_stream(tx).await
    }

    /// Queue a user note (e.g. metadata edit) without immediately driving
    /// the agent. The note will be seen on the creator's next real message.
    pub fn append_user_note(&mut self, text: String) {
        self.messages.push(Message::User {
            content: vec![Block::Text { text }],
        });
    }

    /// Drive the agent *without* appending a new user message. Used to kick
    /// off the opening greeting turn — the seed prompt is already in
    /// history from construction.
    pub async fn run_streaming(
        &mut self,
        tx: &mpsc::Sender<AgentEvent>,
    ) -> Result<Option<GameManifest>> {
        self.drive_stream(tx).await
    }

    /// Continue the conversation with user feedback, asking Claude to
    /// revise and produce a new finalized manifest.
    pub async fn revise(&mut self, feedback: &str) -> Result<GameManifest> {
        let body = format!(
            "The creator reviewed the generated game and provided feedback below. \
             Revise the design accordingly. You may regenerate individual sprites \
             or music tracks, edit existing sprites via `edit_sprite`, or just change \
             the manifest (levels, spawns, activities, etc.) without regenerating \
             anything. Then call `finalize_manifest` with the FULL updated manifest.\n\n\
             # Creator feedback\n{feedback}"
        );
        self.messages.push(Message::User {
            content: vec![Block::Text { text: body }],
        });
        self.drive().await
    }

    async fn drive(&mut self) -> Result<GameManifest> {
        for iter in 0..self.max_iterations {
            tracing::info!(iter, "agent turn");
            let resp = self
                .client
                .create(Request {
                    system: SYSTEM,
                    messages: &self.messages,
                    tools: &self.tools,
                    thinking_budget: self.thinking_budget,
                    max_tokens: 16_000,
                })
                .await?;

            self.messages.push(Message::Assistant {
                content: resp.content.clone(),
            });

            let mut tool_results: Vec<Block> = Vec::new();
            let mut manifest_out: Option<GameManifest> = None;
            for block in &resp.content {
                if let Block::ToolUse { id, name, input } = block {
                    tracing::info!(tool = %name, "tool_use");
                    let (content, is_error) =
                        match dispatch(name, input, self.sprite, self.music, &self.icm).await {
                            Ok(DispatchResult::Value(v)) => (v.to_string(), false),
                            Ok(DispatchResult::Final(m)) => {
                                manifest_out = Some(m);
                                ("manifest accepted".to_string(), false)
                            }
                            Err(e) => (format!("error: {e:#}"), true),
                        };
                    tool_results.push(Block::ToolResult {
                        tool_use_id: id.clone(),
                        content,
                        is_error,
                    });
                }
            }

            // Same fix as drive_stream — always push tool_results BEFORE
            // returning, so history stays a valid tool_use/tool_result
            // pairing for subsequent turns.
            if !tool_results.is_empty() {
                self.messages.push(Message::User {
                    content: tool_results,
                });
            }

            if let Some(m) = manifest_out {
                return Ok(m);
            }

            if !resp
                .content
                .iter()
                .any(|b| matches!(b, Block::ToolUse { .. }))
            {
                if matches!(resp.stop_reason.as_deref(), Some("end_turn")) {
                    anyhow::bail!("model ended turn without calling finalize_manifest");
                }
                anyhow::bail!(
                    "no tool calls and no final manifest (stop={:?})",
                    resp.stop_reason
                );
            }
        }
        anyhow::bail!("exceeded max_iterations ({})", self.max_iterations)
    }

    /// Streaming variant of `drive` — emits AgentEvents as the loop runs,
    /// returns None if the loop hit max_iterations without finalization,
    /// Some(manifest) when finalize_manifest succeeds.
    async fn drive_stream(
        &mut self,
        tx: &mpsc::Sender<AgentEvent>,
    ) -> Result<Option<GameManifest>> {
        for iter in 0..self.max_iterations {
            tracing::info!(iter, "agent turn");
            let _ = tx.send(AgentEvent::TurnStart).await;
            let resp = self
                .client
                .create(Request {
                    system: SYSTEM,
                    messages: &self.messages,
                    tools: &self.tools,
                    thinking_budget: self.thinking_budget,
                    max_tokens: 16_000,
                })
                .await?;

            // Fan text + thinking blocks out as stream events BEFORE
            // pushing to history (so the UI sees them immediately).
            for b in &resp.content {
                match b {
                    Block::Text { text } if !text.is_empty() => {
                        let _ = tx
                            .send(AgentEvent::AssistantText { text: text.clone() })
                            .await;
                    }
                    Block::Thinking { thinking, .. } if !thinking.is_empty() => {
                        let _ = tx
                            .send(AgentEvent::Thinking {
                                text: thinking.clone(),
                            })
                            .await;
                    }
                    _ => {}
                }
            }
            self.messages.push(Message::Assistant {
                content: resp.content.clone(),
            });

            let mut tool_results: Vec<Block> = Vec::new();
            let mut manifest_out: Option<GameManifest> = None;
            for block in &resp.content {
                if let Block::ToolUse { id, name, input } = block {
                    let _ = tx
                        .send(AgentEvent::ToolUseStart {
                            id: id.clone(),
                            name: name.clone(),
                            input: input.clone(),
                        })
                        .await;
                    let (content, is_error) =
                        match dispatch(name, input, self.sprite, self.music, &self.icm).await {
                            Ok(DispatchResult::Value(v)) => (v.to_string(), false),
                            Ok(DispatchResult::Final(m)) => {
                                let _ = tx
                                    .send(AgentEvent::ManifestUpdate {
                                        manifest: m.clone(),
                                    })
                                    .await;
                                manifest_out = Some(m);
                                ("manifest accepted".to_string(), false)
                            }
                            Err(e) => (format!("error: {e:#}"), true),
                        };
                    let _ = tx
                        .send(AgentEvent::ToolUseResult {
                            id: id.clone(),
                            content: content.clone(),
                            is_error,
                        })
                        .await;
                    tool_results.push(Block::ToolResult {
                        tool_use_id: id.clone(),
                        content,
                        is_error,
                    });
                }
            }

            // CRITICAL: always push the matching tool_results user message
            // for any tool_use blocks in the assistant turn, BEFORE returning.
            // Otherwise the next step_stream call sends history with
            // tool_use blocks that have no tool_result → Anthropic 400.
            if !tool_results.is_empty() {
                self.messages.push(Message::User {
                    content: tool_results,
                });
            }

            if let Some(m) = manifest_out {
                // Finalize is a checkpoint in chat mode; return control to
                // the UI so the creator can iterate further.
                let _ = tx.send(AgentEvent::TurnEnd { finalized: true }).await;
                return Ok(Some(m));
            }

            if !resp
                .content
                .iter()
                .any(|b| matches!(b, Block::ToolUse { .. }))
            {
                // Model finished without tools — a natural stopping point
                // (e.g. the agent is asking the creator a question).
                let _ = tx.send(AgentEvent::TurnEnd { finalized: false }).await;
                return Ok(None);
            }
        }
        let _ = tx.send(AgentEvent::TurnEnd { finalized: false }).await;
        Ok(None)
    }
}

enum DispatchResult {
    Value(Value),
    Final(GameManifest),
}

async fn dispatch(
    name: &str,
    input: &Value,
    sprite: &SpriteClient,
    music: &MusicClient,
    icm: &Arc<Mutex<Icm>>,
) -> Result<DispatchResult> {
    match name {
        // Generation tools: consult ICM first. If a cached entry exists
        // for (kind, save_as), return the memorized filename without
        // calling the backing MCP server.
        "generate_sprite"
        | "generate_landscape"
        | "generate_sprite_sheet"
        | "generate_music"
        | "generate_sfx"
        | "generate_loop"
        | "remix_music" => {
            let kind = AssetKind::from_tool(name).expect("classified above");
            let id = input.get("save_as").and_then(|v| v.as_str()).unwrap_or("");
            let prompt = input
                .get("prompt")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if !id.is_empty() {
                let guard = icm.lock().await;
                if let Some(entry) = guard.get(kind, id) {
                    tracing::info!(kind = ?kind, id, "ICM hit");
                    return Ok(DispatchResult::Value(json!({
                        "is_error": false,
                        "content": [{
                            "type": "text",
                            "text": format!(
                                "MEMORIZED — already generated previously. File: {}. Use this filename directly; no new asset produced. Ask the creator (or call forget_asset) to force regeneration.",
                                entry.file,
                            )
                        }]
                    })));
                }
            }
            // Miss → route to the MCP server, then memorize the result.
            // For character sprites, ensure the prompt requests a transparent
            // background so they composite correctly in-game.
            let mut patched_input = input.clone();
            if name == "generate_sprite" {
                if let Some(p) = patched_input.get("prompt").and_then(|v| v.as_str()) {
                    let lower = p.to_lowercase();
                    if !lower.contains("transparent") && !lower.contains("no background") {
                        let enhanced = format!(
                            "{p}. Isolated on a plain transparent background with no scene or backdrop."
                        );
                        patched_input["prompt"] = serde_json::Value::String(enhanced);
                    }
                }
            }
            // SFX must be very short — 1 second max. Append duration guidance.
            if name == "generate_sfx" {
                if let Some(p) = patched_input.get("prompt").and_then(|v| v.as_str()) {
                    if !p.to_lowercase().contains("1 second") && !p.to_lowercase().contains("very short") {
                        let enhanced = format!(
                            "{p}. Very short sound effect, maximum 1 second duration."
                        );
                        patched_input["prompt"] = serde_json::Value::String(enhanced);
                    }
                }
            }
            let client = match kind {
                AssetKind::Sprite => sprite.call(name, patched_input).await?,
                AssetKind::Music | AssetKind::Sfx => music.call(name, patched_input).await?,
            };
            if !id.is_empty() {
                if let Some(file) = extract_filename(&client) {
                    let mut guard = icm.lock().await;
                    let _ = guard.remember(kind, id, file, prompt);
                }
            }
            Ok(DispatchResult::Value(client))
        }
        // Edits always bypass cache — they're explicit modifications.
        "edit_sprite" => {
            let v = sprite.call(name, input.clone()).await?;
            Ok(DispatchResult::Value(v))
        }
        "forget_asset" => {
            let key = input.get("key").and_then(|v| v.as_str()).unwrap_or("");
            let mut guard = icm.lock().await;
            let removed = guard.forget(key).unwrap_or(false);
            Ok(DispatchResult::Value(json!({
                "is_error": false,
                "content": [{
                    "type": "text",
                    "text": if removed {
                        format!("Forgot {key}. Next generate call will hit the backend.")
                    } else {
                        format!("No ICM entry for {key}.")
                    }
                }]
            })))
        }
        "finalize_manifest" => {
            let manifest: GameManifest = serde_json::from_value(input.clone())
                .context("finalize_manifest input did not match GameManifest schema")?;
            // Re-key the ICM if the creator named the game. Carries
            // forward all entries under the new filename.
            if !manifest.name.is_empty() {
                let mut guard = icm.lock().await;
                if guard.current_game() != manifest.name {
                    let _ = guard.rekey(&manifest.name);
                }
            }
            Ok(DispatchResult::Final(manifest))
        }
        other => anyhow::bail!("unknown tool: {other}"),
    }
}

/// Pull a filename like "foo.png" / "bar.mp3" out of the MCP tool result.
fn extract_filename(v: &Value) -> Option<String> {
    let content = v.get("content")?.as_array()?;
    for c in content {
        let text = c.get("text")?.as_str()?;
        // MCP servers print things like "Sprite saved to: /abs/path/foo.png"
        for token in text.split_whitespace() {
            let stripped = token.trim_end_matches([',', '.', ';', ':']);
            let name = std::path::Path::new(stripped)
                .file_name()
                .and_then(|s| s.to_str())?;
            if name.ends_with(".png")
                || name.ends_with(".jpg")
                || name.ends_with(".mp3")
                || name.ends_with(".wav")
                || name.ends_with(".ogg")
            {
                return Some(name.to_string());
            }
        }
    }
    None
}

/// Tool catalog presented to Claude. Sprite/music schemas are intentionally
/// loose — the MCP servers validate their own input. `finalize_manifest` is
/// strict because it terminates the loop.
fn tool_catalog() -> Vec<Tool> {
    let loose = json!({ "type": "object", "additionalProperties": true });
    vec![
        Tool { name: "generate_sprite".into(),
            description: "Generate a character or object sprite. Saves a PNG into the assets dir and returns its filename. Use the filename as an asset key in the manifest.".into(),
            input_schema: loose.clone() },
        Tool { name: "generate_landscape".into(),
            description: "Generate a background / landscape image.".into(),
            input_schema: loose.clone() },
        Tool { name: "generate_sprite_sheet".into(),
            description: "Generate an animation sprite sheet (walk/idle/attack).".into(),
            input_schema: loose.clone() },
        Tool { name: "edit_sprite".into(),
            description: "Edit an existing sprite with a text instruction.".into(),
            input_schema: loose.clone() },
        Tool { name: "generate_music".into(),
            description: "Generate a background music track. Saves audio into assets dir.".into(),
            input_schema: loose.clone() },
        Tool { name: "generate_sfx".into(),
            description: "Generate a one-shot sound effect.".into(),
            input_schema: loose.clone() },
        Tool { name: "generate_loop".into(),
            description: "Generate a seamless musical loop.".into(),
            input_schema: loose.clone() },
        Tool { name: "remix_music".into(),
            description: "Remix an existing music track.".into(),
            input_schema: loose },
        Tool {
            name: "forget_asset".into(),
            description: "Remove an asset from the ICM so the next generate call will produce a fresh version. Use only when the creator explicitly asks to regenerate something. `key` is the full ICM key like `sprite:blt_the_brave` or `music:bistro_theme`.".into(),
            input_schema: json!({
                "type": "object",
                "required": ["key"],
                "properties": { "key": { "type": "string" } }
            }),
        },
        Tool {
            name: "finalize_manifest".into(),
            description: "Submit the final GameManifest JSON. Call this once after all sprites and music have been generated. The runtime will validate the schema. This ends the design session.".into(),
            input_schema: manifest_schema(),
        },
    ]
}

fn manifest_schema() -> Value {
    // Hand-rolled JSON schema matching game_manifest::GameManifest. Using
    // schemars at runtime would require deriving JsonSchema on the shared
    // crate; this is simpler for the MVP and matches the serde shape.
    json!({
        "type": "object",
        "required": ["name","version","title","description","world","player","enemies","collectibles","mission","assets","activities"],
        "properties": {
            "activities": {
                "type":"array",
                "items": {
                    "type":"object",
                    "required":["id","title","kind"],
                    "properties": {
                        "id":{"type":"string"},
                        "title":{"type":"string"},
                        "kind": {
                            "type":"object",
                            "required":["type"],
                            "properties":{
                                "type":{"type":"string","enum":["learn","see","do","ask"]},
                                "mode":{"type":"string","enum":["url","image"]}
                            },
                            "additionalProperties": true
                        }
                    }
                }
            },
            "name": {"type":"string"},
            "version": {"type":"string"},
            "title": {"type":"string"},
            "description": {"type":"string"},
            "world": {
                "type":"object",
                "required":["gravity","scroll_speed","tile_size","music","background_color"],
                "properties": {
                    "gravity":{"type":"number"},
                    "scroll_speed":{"type":"number"},
                    "tile_size":{"type":"integer"},
                    "music":{"type":"string"},
                    "background_color":{"type":"string"},
                    "background_image":{"type":["string","null"]}
                }
            },
            "player": {"$ref":"#/$defs/entity"},
            "enemies": {"type":"array","items":{"$ref":"#/$defs/entity"}},
            "collectibles": {"type":"array","items":{"$ref":"#/$defs/entity"}},
            "mission": {
                "type":"object",
                "required":["id","title","description","levels"],
                "properties": {
                    "id":{"type":"string"},
                    "title":{"type":"string"},
                    "description":{"type":"string"},
                    "levels": {
                        "type":"array",
                        "minItems": 1,
                        "items": {
                            "type":"object",
                            "required":["id","width","height","tiles","spawns","player_start","exit"],
                            "properties": {
                                "id":{"type":"string"},
                                "title":{"type":"string"},
                                "width":{"type":"integer"},
                                "height":{"type":"integer"},
                                "tiles":{"type":"array","items":{"type":"string"}},
                                "spawns":{"type":"array","items":{
                                    "type":"object",
                                    "required":["entity","x","y"],
                                    "properties":{"entity":{"type":"string"},"x":{"type":"integer"},"y":{"type":"integer"}}
                                }},
                                "player_start":{"type":"array","items":{"type":"integer"},"minItems":2,"maxItems":2},
                                "exit":{"type":"array","items":{"type":"integer"},"minItems":2,"maxItems":2},
                                "background_image":{"type":["string","null"]},
                                "background_color":{"type":["string","null"]},
                                "music":{"type":["string","null"]},
                                "load_screen": {
                                    "type":"object",
                                    "properties": {
                                        "image":{"type":["string","null"]},
                                        "caption":{"type":"string"},
                                        "timing": {
                                            "type":"object",
                                            "required":["mode"],
                                            "properties":{
                                                "mode":{"type":"string","enum":["realtime","fixed"]},
                                                "min_seconds":{"type":"number"},
                                                "duration_seconds":{"type":"number"}
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            },
            "assets": {
                "type":"object",
                "properties": {
                    "sprites":{"type":"object","additionalProperties":{"type":"string"}},
                    "audio":{"type":"object","additionalProperties":{"type":"string"}}
                }
            },
            "sfx": {
                "type":"object",
                "properties": {
                    "mission_complete":{"type":["string","null"]},
                    "level_complete":{"type":["string","null"]},
                    "game_over":{"type":["string","null"]},
                    "player_hurt":{"type":["string","null"]},
                    "pickup":{"type":["string","null"]},
                    "jump":{"type":["string","null"]},
                    "enemy_defeat":{"type":["string","null"]},
                    "activity_correct":{"type":["string","null"]},
                    "activity_wrong":{"type":["string","null"]},
                    "ui_confirm":{"type":["string","null"]}
                }
            }
        },
        "$defs": {
            "entity": {
                "type":"object",
                "required":["id","sprite","width","height","behavior"],
                "properties": {
                    "id":{"type":"string"},
                    "sprite":{"type":"string"},
                    "width":{"type":"number"},
                    "height":{"type":"number"},
                    "hp":{"type":"integer"},
                    "damage":{"type":"integer"},
                    "behavior": {
                        "type":"object",
                        "required":["kind"],
                        "properties":{"kind":{"type":"string","enum":["player","patrol","chase","hazard","pickup","activity_trigger"]}},
                        "additionalProperties": true
                    }
                }
            }
        }
    })
}
