#![recursion_limit = "512"]

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::path::PathBuf;

mod agent;
mod anthropic;
mod brief;
mod builder;
mod icm;
mod library;
mod mcp_client;
mod package;
mod review;
mod serve;

#[derive(Parser, Debug)]
#[command(
    name = "game-designer",
    about = "Design a 2D side-scroller game package"
)]
struct Args {
    #[command(subcommand)]
    command: Option<Command>,

    /// Shortcut for `run`: a fast one-line pitch (skips the creative brief).
    /// If provided without a subcommand, defaults a minimal brief.
    #[arg(short, long, global = true)]
    prompt: Option<String>,

    /// Output directory for the built game package.
    #[arg(short, long, default_value = "dist", global = true)]
    out: PathBuf,

    /// Creative brief TOML (produced by `setup`, or hand-written).
    #[arg(long, global = true)]
    design_file: Option<PathBuf>,

    /// Path to the sprite-generator binary.
    #[arg(
        long,
        env = "SPRITE_GENERATOR_BIN",
        default_value = "sprite-generator",
        global = true
    )]
    sprite_bin: String,

    /// Path to the music-generator binary.
    #[arg(
        long,
        env = "MUSIC_GENERATOR_BIN",
        default_value = "music-generator",
        global = true
    )]
    music_bin: String,

    /// Thinking budget in tokens (Claude extended thinking).
    #[arg(long, default_value_t = 2048, global = true)]
    thinking_budget: u32,

    /// Max agent iterations per design round.
    #[arg(long, default_value_t = 30, global = true)]
    max_iterations: u32,

    /// Skip the interactive review loop — accept the first generation
    /// and write dist/ immediately (useful for CI / scripted runs).
    #[arg(long, global = true)]
    no_review: bool,

    /// Max number of revision rounds allowed in the review loop.
    #[arg(long, default_value_t = 10, global = true)]
    max_revisions: u32,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Interactive wizard that asks for creative brief fields and writes a TOML.
    Setup {
        /// Where to write the brief.
        #[arg(default_value = "design.toml")]
        path: PathBuf,
    },
    /// Run the designer against a brief (file, --prompt, or interactive).
    Run,
    /// Bundle an existing game directory as a portable .tar.gz archive.
    Package {
        /// Directory to package (the output of a previous `run`).
        #[arg(short, long, default_value = "dist")]
        dir: PathBuf,
        /// Archive output path.
        #[arg(short, long, default_value = "game.tar.gz")]
        archive: PathBuf,
    },
    /// Launch the interactive web UI (Vue chat app) on localhost.
    Serve {
        /// Port to bind.
        #[arg(long, default_value_t = 4321)]
        port: u16,
        /// Don't auto-open Chrome in --app= mode.
        #[arg(long)]
        no_open: bool,
    },
    /// Extract a game .tar.gz archive back into a runnable directory.
    Unpackage {
        /// Archive to extract.
        archive: PathBuf,
        /// Where to extract to.
        #[arg(short, long, default_value = "dist")]
        out: PathBuf,
    },
}

/// Resolve ANTHROPIC_API_KEY from (1) env var, (2) ~/.config/game-designer.toml.
fn resolve_api_key() -> Result<String> {
    if let Ok(k) = std::env::var("ANTHROPIC_API_KEY") {
        if !k.is_empty() {
            return Ok(k);
        }
    }
    // Check both XDG-style ~/.config (consistent with the two MCP servers)
    // and the macOS default ~/Library/Application Support.
    #[derive(serde::Deserialize)]
    struct Cfg {
        anthropic_api_key: String,
    }
    let home = dirs::home_dir().ok_or_else(|| anyhow::anyhow!("no home dir"))?;
    let candidates = [
        home.join(".config").join("game-designer.toml"),
        dirs::config_dir()
            .unwrap_or_default()
            .join("game-designer.toml"),
    ];
    for p in &candidates {
        if p.exists() {
            let txt = std::fs::read_to_string(p)?;
            let cfg: Cfg =
                toml::from_str(&txt).with_context(|| format!("parse {}", p.display()))?;
            return Ok(cfg.anthropic_api_key);
        }
    }
    anyhow::bail!(
        "ANTHROPIC_API_KEY not set and no config at {:?}",
        candidates
    )
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,game_designer=debug".into()),
        )
        .init();

    let args = Args::parse();

    // Offline subcommands first (no MCP, no API key needed).
    match &args.command {
        Some(Command::Setup { path }) => {
            let b = brief::interactive()?;
            b.save(path)?;
            println!("\nSaved brief → {}", path.display());
            println!("Next: game-designer run --design-file {}", path.display());
            return Ok(());
        }
        Some(Command::Package { dir, archive }) => {
            package::pack(dir, archive)?;
            let size = std::fs::metadata(archive)?.len();
            println!(
                "Wrote {} ({:.1} MB)",
                archive.display(),
                size as f64 / 1_048_576.0
            );
            return Ok(());
        }
        Some(Command::Unpackage { archive, out }) => {
            let p = package::unpack(archive, out)?;
            println!("Unpacked into {}", p.display());
            return Ok(());
        }
        Some(Command::Serve { port, no_open }) => {
            let api_key = resolve_api_key()?;
            serve::serve(serve::ServeConfig {
                api_key,
                sprite_bin: args.sprite_bin.clone(),
                music_bin: args.music_bin.clone(),
                out_dir: args.out.clone(),
                port: *port,
                open_chrome: !no_open,
                thinking_budget: args.thinking_budget,
                max_iterations: args.max_iterations,
            })
            .await?;
            return Ok(());
        }
        Some(Command::Run) | None => {}
    }

    let api_key = resolve_api_key()?;
    let brief = resolve_brief(&args)?;
    tracing::info!(pitch = %brief.pitch, "starting designer");

    let asset_dir = args.out.join("assets");
    std::fs::create_dir_all(&asset_dir)?;

    let sprite = mcp_client::SpriteClient::spawn(&args.sprite_bin, &asset_dir).await?;
    let music = mcp_client::MusicClient::spawn(&args.music_bin, &asset_dir).await?;

    let mut session = agent::Session::new(agent::Config {
        api_key,
        prompt: brief.render(),
        thinking_budget: args.thinking_budget,
        max_iterations: args.max_iterations,
        sprite: &sprite,
        music: &music,
        asset_dir: &asset_dir,
    });

    let mut manifest = session.run().await?;

    // Interactive review / revise loop.
    if !args.no_review {
        for round in 0..args.max_revisions {
            match review::review(&manifest)? {
                review::Decision::Accept => break,
                review::Decision::Revise(feedback) => {
                    if feedback.trim().is_empty() {
                        continue;
                    }
                    tracing::info!(round = round + 1, "revising based on creator feedback");
                    manifest = session.revise(&feedback).await?;
                }
            }
        }
    }

    builder::assemble(&args.out, &manifest)?;
    tracing::info!(out = %args.out.display(), "done");
    Ok(())
}

/// Brief precedence: --design-file > --prompt (minimal brief) > interactive.
fn resolve_brief(args: &Args) -> Result<brief::Brief> {
    if let Some(p) = &args.design_file {
        return brief::Brief::load(p);
    }
    if let Some(p) = &args.prompt {
        return Ok(minimal_brief(p.clone()));
    }
    brief::interactive()
}

fn minimal_brief(pitch: String) -> brief::Brief {
    brief::Brief {
        pitch,
        creative: brief::Creative {
            setting: "unspecified — designer's choice".into(),
            vibe: "classic 8-bit NES adventure".into(),
            avoid: "gore, mature themes, photorealism".into(),
        },
        characters: brief::Characters {
            protagonist: brief::Character {
                name: "Hero".into(),
                description: "designer's choice — should fit the pitch".into(),
                role: "player".into(),
            },
            antagonist: brief::Character {
                name: "Villain".into(),
                description: "designer's choice — appropriate foil".into(),
                role: "boss".into(),
            },
            supporting: brief::Character {
                name: "Guide".into(),
                description: "designer's choice — offers hints".into(),
                role: "ally".into(),
            },
            extras: Vec::new(),
        },
        objects: Vec::new(),
        audio: brief::AudioPlan::default_proposal(),
    }
}
