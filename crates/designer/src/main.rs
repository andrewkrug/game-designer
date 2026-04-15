#![recursion_limit = "512"]

use anyhow::Result;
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
    /// Quick rebuild: re-run the build pipeline on an existing dist/ without
    /// regenerating assets. Applies JPEG→PNG conversion, background removal,
    /// SFX trimming, and copies the latest runtime.wasm.
    Rebuild,
    /// Interactive TUI chat REPL — iterate on game design via the terminal.
    Chat,
    /// Extract a game .tar.gz archive back into a runnable directory.
    Unpackage {
        /// Archive to extract.
        archive: PathBuf,
        /// Where to extract to.
        #[arg(short, long, default_value = "dist")]
        out: PathBuf,
    },
}

/// Full config file shape for `~/.config/game-designer.toml`.
#[derive(serde::Deserialize, Default)]
struct AppConfig {
    #[serde(default)]
    anthropic_api_key: String,
    #[serde(default)]
    datadog: Option<serve::DatadogConfig>,
}

/// Load the config file (returns default if missing).
fn load_config() -> AppConfig {
    let home = match dirs::home_dir() {
        Some(h) => h,
        None => return AppConfig::default(),
    };
    let candidates = [
        home.join(".config").join("game-designer.toml"),
        dirs::config_dir()
            .unwrap_or_default()
            .join("game-designer.toml"),
    ];
    for p in &candidates {
        if p.exists() {
            if let Ok(txt) = std::fs::read_to_string(p) {
                if let Ok(cfg) = toml::from_str(&txt) {
                    return cfg;
                }
            }
        }
    }
    AppConfig::default()
}

/// Resolve ANTHROPIC_API_KEY from (1) env var, (2) config file.
fn resolve_api_key() -> Result<String> {
    if let Ok(k) = std::env::var("ANTHROPIC_API_KEY") {
        if !k.is_empty() {
            return Ok(k);
        }
    }
    let cfg = load_config();
    if !cfg.anthropic_api_key.is_empty() {
        return Ok(cfg.anthropic_api_key);
    }
    anyhow::bail!("ANTHROPIC_API_KEY not set and no config at ~/.config/game-designer.toml")
}

/// Set up tracing with optional Datadog APM export. When DD config is
/// present, traces are sent to the local Datadog Agent (localhost:8126)
/// and logs are forwarded to the Datadog HTTP Logs API.
fn init_tracing(cfg: &AppConfig) {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;

    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "info,game_designer=debug".into());
    let fmt_layer = tracing_subscriber::fmt::layer().compact();

    if let Some(dd) = &cfg.datadog {
        if !dd.api_key.is_empty() {
            // Datadog APM exporter — ships traces to the DD Agent at
            // localhost:8126 (default). Falls back gracefully if the
            // agent isn't running.
            match opentelemetry_datadog::new_pipeline()
                .with_service_name(&dd.service)
                .with_agent_endpoint("http://localhost:8126")
                .install_batch(opentelemetry_sdk::runtime::Tokio)
            {
                Ok(tracer) => {
                    let otel_layer = tracing_opentelemetry::layer().with_tracer(tracer);
                    let dd_log_layer = DatadogLogLayer::new(
                        dd.api_key.clone(),
                        dd.site.clone(),
                        dd.service.clone(),
                        dd.env.clone(),
                    );
                    tracing_subscriber::registry()
                        .with(env_filter)
                        .with(fmt_layer)
                        .with(dd_log_layer)
                        .with(otel_layer)
                        .init();
                    tracing::info!("datadog APM tracer + log forwarder installed");
                    return;
                }
                Err(e) => {
                    eprintln!("[dd] APM tracer setup failed (no DD Agent?): {e} — logs only");
                }
            };

            // APM failed but we can still ship logs.
            let dd_log_layer = DatadogLogLayer::new(
                dd.api_key.clone(),
                dd.site.clone(),
                dd.service.clone(),
                dd.env.clone(),
            );
            tracing_subscriber::registry()
                .with(env_filter)
                .with(fmt_layer)
                .with(dd_log_layer)
                .init();
            return;
        }
    }

    // Fallback: plain fmt subscriber, no Datadog.
    tracing_subscriber::registry()
        .with(env_filter)
        .with(fmt_layer)
        .init();
}

/// A `tracing` layer that buffers log events and ships them to Datadog's
/// HTTP Logs API in batches. Emits structured JSON with Datadog-standard
/// attribute names so logs are parsed, faceted, and correlated automatically.
struct DatadogLogLayer {
    tx: std::sync::mpsc::SyncSender<String>,
    service: String,
    env: String,
    hostname: String,
}

impl DatadogLogLayer {
    fn new(api_key: String, site: String, service: String, env: String) -> Self {
        let (tx, rx) = std::sync::mpsc::sync_channel::<String>(512);
        let endpoint = format!("https://http-intake.logs.{site}/api/v2/logs");
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("dd log rt");
            rt.block_on(async move {
                let client = reqwest::Client::new();
                let mut batch: Vec<String> = Vec::new();
                loop {
                    match rx.recv_timeout(std::time::Duration::from_secs(5)) {
                        Ok(msg) => batch.push(msg),
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    while let Ok(msg) = rx.try_recv() {
                        batch.push(msg);
                        if batch.len() >= 50 {
                            break;
                        }
                    }
                    if batch.is_empty() {
                        continue;
                    }
                    let body = format!(
                        "[{}]",
                        batch.drain(..).collect::<Vec<_>>().join(",")
                    );
                    let _ = client
                        .post(&endpoint)
                        .header("DD-API-KEY", &api_key)
                        .header("Content-Type", "application/json")
                        .body(body)
                        .send()
                        .await;
                }
            });
        });
        let hostname = gethostname::gethostname()
            .to_string_lossy()
            .to_string();
        Self { tx, service, env, hostname }
    }
}

/// Map tracing levels to Datadog's standard status values.
fn dd_status(level: &tracing::Level) -> &'static str {
    match *level {
        tracing::Level::ERROR => "error",
        tracing::Level::WARN => "warn",
        tracing::Level::INFO => "info",
        tracing::Level::DEBUG => "debug",
        tracing::Level::TRACE => "trace",
    }
}

impl<S> tracing_subscriber::Layer<S> for DatadogLogLayer
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
{
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let meta = event.metadata();

        // Collect all fields into a structured map + extract message.
        let mut visitor = StructuredVisitor::default();
        event.record(&mut visitor);

        // Walk the span scope to capture parent context.
        let mut span_names: Vec<String> = Vec::new();
        let mut span_attrs = serde_json::Map::new();
        if let Some(scope) = ctx.event_scope(event) {
            for span in scope {
                span_names.push(span.name().to_string());
                let exts = span.extensions();
                if let Some(fields) = exts.get::<SpanFields>() {
                    for (k, v) in &fields.0 {
                        span_attrs.insert(k.clone(), v.clone());
                    }
                }
            }
        }

        let mut log = serde_json::json!({
            // Datadog standard attributes
            "message": visitor.message,
            "status": dd_status(meta.level()),
            "ddsource": "rust",
            "service": self.service,
            "hostname": self.hostname,
            "ddtags": format!("env:{},version:0.1.0", self.env),

            // Logger info — enables faceting by module/target in DD
            "logger": {
                "name": meta.target(),
                "thread_name": std::thread::current().name().unwrap_or("unknown"),
            },

            // Source location for click-to-code in DD
            "caller": format!(
                "{}:{}",
                meta.file().unwrap_or("unknown"),
                meta.line().unwrap_or(0),
            ),
        });

        // Merge structured fields as top-level attributes so DD auto-facets them.
        if let serde_json::Value::Object(ref mut map) = log {
            for (k, v) in visitor.fields {
                map.insert(k, v);
            }
            if !span_names.is_empty() {
                map.insert("span.name".into(), span_names.join(" > ").into());
            }
            if !span_attrs.is_empty() {
                map.insert("span".into(), serde_json::Value::Object(span_attrs));
            }
        }

        let _ = self.tx.try_send(log.to_string());
    }

    fn on_new_span(
        &self,
        attrs: &tracing::span::Attributes<'_>,
        id: &tracing::span::Id,
        ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        if let Some(span) = ctx.span(id) {
            let mut visitor = StructuredVisitor::default();
            attrs.record(&mut visitor);
            span.extensions_mut().insert(SpanFields(visitor.fields));
        }
    }

    fn on_record(
        &self,
        id: &tracing::span::Id,
        values: &tracing::span::Record<'_>,
        ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        if let Some(span) = ctx.span(id) {
            let mut visitor = StructuredVisitor::default();
            values.record(&mut visitor);
            let mut exts = span.extensions_mut();
            if let Some(fields) = exts.get_mut::<SpanFields>() {
                fields.0.extend(visitor.fields);
            } else {
                exts.insert(SpanFields(visitor.fields));
            }
        }
    }
}

/// Stored on each span to carry structured fields into child events.
struct SpanFields(Vec<(String, serde_json::Value)>);

/// Visitor that extracts the message and all other fields as typed JSON values.
#[derive(Default)]
struct StructuredVisitor {
    message: String,
    fields: Vec<(String, serde_json::Value)>,
}

impl tracing::field::Visit for StructuredVisitor {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.message = value.to_string();
        } else {
            self.fields
                .push((field.name().to_string(), serde_json::Value::String(value.to_string())));
        }
    }
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        let s = format!("{value:?}");
        if field.name() == "message" {
            self.message = s;
        } else {
            self.fields
                .push((field.name().to_string(), serde_json::Value::String(s)));
        }
    }
    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        self.fields
            .push((field.name().to_string(), serde_json::json!(value)));
    }
    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        self.fields
            .push((field.name().to_string(), serde_json::json!(value)));
    }
    fn record_f64(&mut self, field: &tracing::field::Field, value: f64) {
        self.fields
            .push((field.name().to_string(), serde_json::json!(value)));
    }
    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        self.fields
            .push((field.name().to_string(), serde_json::json!(value)));
    }
}

/// TUI chat REPL — interactive terminal session with the game designer agent.
async fn run_chat_repl(mut session: agent::Session<'_>, out_dir: &std::path::Path) -> Result<()> {
    use std::io::{BufRead, Write};
    use tokio::sync::mpsc;

    let (tx, mut rx) = mpsc::channel::<agent::AgentEvent>(64);

    // Opening greeting turn.
    println!("\n  \x1b[1;36mGame Designer Chat\x1b[0m");
    println!("  Type a message and press Enter. Commands:");
    println!("    \x1b[33m/build\x1b[0m    — assemble dist/");
    println!("    \x1b[33m/preview\x1b[0m  — build & launch in browser");
    println!("    \x1b[33m/save\x1b[0m     — save to library");
    println!("    \x1b[33m/manifest\x1b[0m — show manifest JSON");
    println!("    \x1b[33m/quit\x1b[0m     — exit");
    println!();

    // Run the greeting in background.
    let tx2 = tx.clone();
    let greeting = tokio::spawn(async move {
        // We can't move session into the spawn, so we use a channel trick below.
    });
    drop(greeting);

    // First turn: greeting
    {
        let tx_clone = tx.clone();
        let manifest = session.run_streaming(&tx_clone).await?;
        // Drain events
        while let Ok(ev) = rx.try_recv() {
            print_event(&ev);
        }
        if let Some(m) = manifest {
            println!("\n  \x1b[32m[manifest updated: {} levels, {} sprites]\x1b[0m",
                m.mission.levels.len(),
                m.assets.sprites.len());
        }
    }

    let stdin = std::io::stdin();
    let mut current_manifest: Option<game_manifest::GameManifest> = None;

    loop {
        // Prompt
        print!("\n\x1b[1;33myou>\x1b[0m ");
        std::io::stdout().flush()?;

        let mut line = String::new();
        if stdin.lock().read_line(&mut line)? == 0 {
            break; // EOF
        }
        let input = line.trim();
        if input.is_empty() {
            continue;
        }

        // Handle commands
        match input {
            "/quit" | "/exit" | "/q" => break,
            "/build" => {
                if let Some(ref m) = current_manifest {
                    match builder::assemble(out_dir, m) {
                        Ok(_) => println!("  \x1b[32mBuilt → {}\x1b[0m", out_dir.display()),
                        Err(e) => println!("  \x1b[31mBuild error: {e}\x1b[0m"),
                    }
                } else {
                    println!("  \x1b[31mNo manifest yet — keep chatting first.\x1b[0m");
                }
                continue;
            }
            "/preview" => {
                if let Some(ref m) = current_manifest {
                    let _ = builder::assemble(out_dir, m);
                    println!("  \x1b[32mBuilt → {}\x1b[0m", out_dir.display());
                    println!("  \x1b[36mLaunching browser on :8080…\x1b[0m");
                    // Kill old, spawn python server, open browser
                    let _ = std::process::Command::new("sh")
                        .args(["-c", "lsof -ti :8080 | xargs kill 2>/dev/null"])
                        .output();
                    let od = out_dir.to_path_buf();
                    std::thread::spawn(move || {
                        let _ = std::process::Command::new("python3")
                            .args(["-m", "http.server", "8080"])
                            .current_dir(&od)
                            .stdout(std::process::Stdio::null())
                            .stderr(std::process::Stdio::null())
                            .spawn();
                    });
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    let _ = std::process::Command::new("open")
                        .arg("http://127.0.0.1:8080")
                        .spawn();
                } else {
                    println!("  \x1b[31mNo manifest yet.\x1b[0m");
                }
                continue;
            }
            "/save" => {
                if let Some(ref m) = current_manifest {
                    let slug = if m.name.is_empty() { "untitled" } else { &m.name };
                    match library::save(slug, m, out_dir, None::<&[String]>) {
                        Ok(p) => println!("  \x1b[32mSaved to library: {}\x1b[0m", p.display()),
                        Err(e) => println!("  \x1b[31mSave error: {e}\x1b[0m"),
                    }
                } else {
                    println!("  \x1b[31mNo manifest yet.\x1b[0m");
                }
                continue;
            }
            "/manifest" | "/json" => {
                if let Some(ref m) = current_manifest {
                    println!("{}", serde_json::to_string_pretty(m).unwrap_or_default());
                } else {
                    println!("  \x1b[31mNo manifest yet.\x1b[0m");
                }
                continue;
            }
            _ if input.starts_with('/') => {
                println!("  \x1b[31mUnknown command: {input}\x1b[0m");
                continue;
            }
            _ => {}
        }

        // Send to agent and stream response.
        let tx_clone = tx.clone();
        let manifest = session.step_stream(input.to_string(), &tx_clone).await?;

        // Drain and print events.
        while let Ok(ev) = rx.try_recv() {
            print_event(&ev);
        }

        if let Some(m) = manifest {
            println!("\n  \x1b[32m[manifest updated: {} levels, {} enemies, {} sprites, {} audio]\x1b[0m",
                m.mission.levels.len(),
                m.enemies.len(),
                m.assets.sprites.len(),
                m.assets.audio.len());
            current_manifest = Some(m);
        }
    }

    // Final build if manifest exists.
    if let Some(ref m) = current_manifest {
        builder::assemble(out_dir, m)?;
        println!("\n  \x1b[32mFinal build → {}\x1b[0m", out_dir.display());
    }
    println!("  \x1b[36mGoodbye!\x1b[0m");
    Ok(())
}

fn print_event(ev: &agent::AgentEvent) {
    use agent::AgentEvent::*;
    match ev {
        TurnStart => print!("\n\x1b[1;36mdesigner>\x1b[0m "),
        AssistantText { text } => print!("{text}"),
        Thinking { text } => {
            if !text.is_empty() {
                print!("\x1b[2m[thinking…]\x1b[0m ");
            }
        }
        ToolUseStart { name, .. } => {
            print!("\n  \x1b[33m⚙ {name}\x1b[0m ");
        }
        ToolUseResult { is_error, content, .. } => {
            if *is_error {
                print!("\x1b[31m✗\x1b[0m ");
            } else {
                // Extract filename if present.
                if let Some(fname) = content.find(".png").or(content.find(".mp3")) {
                    let start = content[..fname].rfind(|c: char| !c.is_alphanumeric() && c != '_' && c != '-').map(|i| i + 1).unwrap_or(0);
                    let end = fname + 4;
                    print!("\x1b[32m→ {}\x1b[0m ", &content[start..end]);
                } else {
                    print!("\x1b[32m✓\x1b[0m ");
                }
            }
        }
        ManifestUpdate { .. } => {
            print!("\x1b[32m[manifest]\x1b[0m ");
        }
        Error { message } => {
            println!("\n  \x1b[31mError: {message}\x1b[0m");
        }
        TurnEnd { .. } => {
            println!();
        }
    }
    let _ = std::io::Write::flush(&mut std::io::stdout());
}

#[tokio::main]
async fn main() -> Result<()> {
    let cfg = load_config();
    init_tracing(&cfg);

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
            let dd = load_config().datadog;
            serve::serve(serve::ServeConfig {
                api_key,
                sprite_bin: args.sprite_bin.clone(),
                music_bin: args.music_bin.clone(),
                out_dir: args.out.clone(),
                port: *port,
                open_chrome: !no_open,
                thinking_budget: args.thinking_budget,
                max_iterations: args.max_iterations,
                datadog: dd,
            })
            .await?;
            return Ok(());
        }
        Some(Command::Rebuild) => {
            let manifest_path = args.out.join("manifest.json");
            if !manifest_path.exists() {
                anyhow::bail!("no manifest.json in {} — run a generation first", args.out.display());
            }
            let bytes = std::fs::read(&manifest_path)?;
            let manifest: game_manifest::GameManifest = serde_json::from_slice(&bytes)?;
            builder::assemble(&args.out, &manifest)?;
            // Save to library
            let slug = if manifest.name.is_empty() { "untitled" } else { &manifest.name };
            match library::save(slug, &manifest, &args.out, None::<&[String]>) {
                Ok(p) => println!("Saved to library: {}", p.display()),
                Err(e) => println!("Library save: {e}"),
            }
            println!("Rebuilt {}", args.out.display());
            return Ok(());
        }
        Some(Command::Chat) => {
            let api_key = resolve_api_key()?;
            let asset_dir = args.out.join("assets");
            std::fs::create_dir_all(&asset_dir)?;
            let sprite = mcp_client::SpriteClient::spawn(&args.sprite_bin, &asset_dir).await?;
            let music = mcp_client::MusicClient::spawn(&args.music_bin, &asset_dir).await?;
            let session = agent::Session::new(agent::Config {
                api_key,
                prompt: "[chat mode] Greet the creator and ask what game they want to build.".into(),
                thinking_budget: args.thinking_budget,
                max_iterations: args.max_iterations,
                sprite: &sprite,
                music: &music,
                asset_dir: &asset_dir,
            });
            run_chat_repl(session, &args.out).await?;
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
