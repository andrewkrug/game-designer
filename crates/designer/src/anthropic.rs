//! Minimal Anthropic Messages API client with tool-use + extended thinking +
//! prompt caching on the system prompt.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const MODEL: &str = "claude-sonnet-4-6";
const API_URL: &str = "https://api.anthropic.com/v1/messages";

#[derive(Debug, Clone, Serialize)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum Message {
    User { content: Vec<Block> },
    Assistant { content: Vec<Block> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Text {
        text: String,
    },
    Thinking {
        thinking: String,
        signature: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
    ToolResult {
        tool_use_id: String,
        content: String,
        #[serde(default)]
        is_error: bool,
    },
}

pub struct Client {
    http: reqwest::Client,
    api_key: String,
}

pub struct Request<'a> {
    pub system: &'a str,
    pub messages: &'a [Message],
    pub tools: &'a [Tool],
    pub thinking_budget: u32,
    pub max_tokens: u32,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct Response {
    pub id: String,
    pub stop_reason: Option<String>,
    pub content: Vec<Block>,
}

impl Client {
    pub fn new(api_key: String) -> Self {
        Self {
            http: reqwest::Client::new(),
            api_key,
        }
    }

    pub async fn create(&self, req: Request<'_>) -> Result<Response> {
        let body = json!({
            "model": MODEL,
            "max_tokens": req.max_tokens,
            "thinking": { "type": "enabled", "budget_tokens": req.thinking_budget },
            // Cache the system prompt — it's stable across the whole agent loop.
            "system": [{
                "type": "text",
                "text": req.system,
                "cache_control": { "type": "ephemeral" }
            }],
            "tools": req.tools,
            "messages": req.messages,
        });

        let resp = self
            .http
            .post(API_URL)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .await
            .context("anthropic request")?;

        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            anyhow::bail!("anthropic {status}: {text}");
        }
        serde_json::from_str(&text).with_context(|| format!("parse anthropic response: {text}"))
    }
}
