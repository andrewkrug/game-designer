//! Shared game package schema. The designer emits a `manifest.json` that
//! the WASM runtime consumes at load time.

use serde::{Deserialize, Serialize};

fn default_version() -> String {
    "0.1.0".into()
}

/// Top-level game package.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameManifest {
    /// Short identifier / slug for the game (e.g. "bytes-big-city").
    /// Stable across revisions; used as the folder name when packaging.
    #[serde(default)]
    pub name: String,
    /// SemVer-ish string the creator bumps as they iterate.
    #[serde(default = "default_version")]
    pub version: String,
    /// Display title shown to players.
    pub title: String,
    pub description: String,
    pub world: World,
    pub player: Entity,
    pub enemies: Vec<Entity>,
    pub collectibles: Vec<Entity>,
    /// The game's single mission. Each game has exactly one mission; the
    /// mission owns the playable levels.
    pub mission: Mission,
    pub assets: Assets,
    /// Short one-shot sound effects played on game events. Each field, when
    /// set, is an asset key in `assets.audio`.
    #[serde(default)]
    pub sfx: SoundEffects,
    /// Educational/narrative activities the player can trigger in-world.
    /// Referenced from `Spawn::activity` by id.
    #[serde(default)]
    pub activities: Vec<Activity>,
    /// Optional list of playable character choices shown at the start screen.
    /// Each has a sprite and a default name. The player picks one and can
    /// rename. If empty/absent, the game uses `player` directly.
    #[serde(default)]
    pub playable_characters: Vec<PlayableCharacter>,
    /// Optional companion character who provides exposition, hints, and
    /// commentary throughout the game.
    #[serde(default)]
    pub companion: Option<Companion>,
    /// Optional overworld map. When present, the runtime shows a
    /// node-based world map between levels (Super Mario World style)
    /// instead of linear progression.
    #[serde(default)]
    pub world_map: Option<WorldMap>,
}

/// A Super Mario World-style overworld map. Optional; when absent the
/// runtime uses linear level progression.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldMap {
    /// Background image asset key (resolved against `assets.sprites`).
    #[serde(default)]
    pub background_image: Option<String>,
    /// Background color, hex RGB like "#2a4a2e".
    #[serde(default = "default_map_bg")]
    pub background_color: String,
    /// Music asset key for the map screen.
    #[serde(default)]
    pub music: Option<String>,
    /// Nodes on the map. Each links to a level by id.
    pub nodes: Vec<MapNode>,
    /// Paths between nodes as pairs of indices into `nodes`. Bidirectional.
    pub paths: Vec<[usize; 2]>,
    /// Index into `nodes` where the player starts.
    #[serde(default)]
    pub start_node: usize,
}

fn default_map_bg() -> String {
    "#2a4a2e".into()
}

/// A single location on the overworld map.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapNode {
    /// What happens when the player enters this node.
    #[serde(flatten)]
    pub content: MapNodeContent,
    /// Display label on the map.
    #[serde(default)]
    pub label: String,
    /// Position in virtual pixels (viewport is 480px tall).
    pub x: f32,
    pub y: f32,
    /// Sprite asset key for the node icon. If None, draws a default circle.
    #[serde(default)]
    pub icon: Option<String>,
    /// Whether this node is unlocked from the start.
    #[serde(default)]
    pub initially_unlocked: bool,
    /// Whether this node blocks progression. When true (default), the node
    /// must be completed before connected nodes unlock. When false, connected
    /// nodes unlock immediately when this node becomes reachable (the node
    /// is still playable but not required for progression).
    #[serde(default = "default_blocking")]
    pub blocking: bool,
}

fn default_blocking() -> bool {
    true
}

/// What a map node links to — either a side-scroller level or a standalone
/// activity (learn/see/do/ask).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MapNodeContent {
    /// A full side-scroller level.
    Level { level_id: String },
    /// A standalone activity — the player completes it directly from the
    /// map without entering a side-scroller.
    Activity { activity_id: String },
}

/// The two ways a `See` activity can present visual content to the player.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum SeeTarget {
    /// Open an external URL in the in-game browser overlay.
    Url {
        url: String,
        caption: String,
        /// Optional tooltip overlays shown on the page to guide the player.
        #[serde(default)]
        tooltips: Vec<Tooltip>,
    },
    /// Display an image from the game's sprite assets full-screen.
    Image { image: String, caption: String },
}

/// A rectangular highlight overlay on a See/URL page with a description.
/// Coordinates are percentages (0–100) of the iframe viewport.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tooltip {
    /// Short description shown beneath the browser frame.
    pub text: String,
    /// Position and size as percentage of the viewport (0–100).
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// "horizontal" or "vertical" — controls whether the highlight
    /// rectangle is wider than tall or taller than wide. The runtime
    /// uses this as a visual hint (border style).
    #[serde(default = "default_orientation")]
    pub orientation: String,
}

/// A character the player can choose at the start screen.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayableCharacter {
    /// Display name (the player can change this).
    pub name: String,
    /// Sprite asset key.
    pub sprite: String,
}

/// A companion character who accompanies the player throughout the game,
/// providing hints, exposition, and commentary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Companion {
    /// Display name (e.g. "Brioche the Wise").
    pub name: String,
    /// Sprite asset key for the companion's avatar.
    pub sprite: String,
    /// Short greeting shown when the game starts.
    #[serde(default)]
    pub greeting: String,
    /// Commentary lines for See/URL activities (shown alongside the browser).
    /// Keyed by activity id.
    #[serde(default)]
    pub see_comments: std::collections::BTreeMap<String, String>,
}

fn default_orientation() -> String {
    "horizontal".into()
}

/// An Activity is a mini-interaction the creator places in the world. The
/// player walks up to an `ActivityTrigger` entity and presses E to run it.
///
/// Activities follow the "Learn, See, Do, Ask" pedagogy.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Activity {
    pub id: String,
    /// Shown as a sign/label above the trigger in-world.
    pub title: String,
    pub kind: ActivityKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ActivityKind {
    /// Display a block of information to the player (markdown-ish text).
    Learn { body: String },
    /// Show the player something visual. Either opens a URL in the
    /// default browser (for articles, videos, external references), or
    /// displays an image asset full-screen in-game.
    See(SeeTarget),
    /// Add a quest entry to the player's quest log directing them elsewhere.
    Do {
        description: String,
        /// Target level id + tile (x, y) where the quest is completed by
        /// reaching. Completion fires when the player overlaps the target.
        target_level: String,
        target: [u32; 2],
        /// Score awarded on completion.
        #[serde(default)]
        reward_score: i32,
    },
    /// Multiple-choice quiz (2–4 options) or true/false.
    Ask {
        question: String,
        /// 2–4 options. For true/false, use exactly ["True","False"].
        options: Vec<String>,
        /// Index into `options` that is correct.
        correct: usize,
        /// Optional explanation shown after answering.
        #[serde(default)]
        explanation: String,
        #[serde(default)]
        reward_score: i32,
        /// Optional hint provided by the companion character when the
        /// player presses H / Select.
        #[serde(default)]
        hint: String,
    },
    /// Paginated story: a character appears on screen and narrates pages
    /// of text. The player presses A/Enter to advance through pages.
    Story {
        /// Pages of text, shown one at a time.
        pages: Vec<String>,
        /// Sprite asset key for the character who narrates (shown beside
        /// the text panel). If None, no character is drawn.
        #[serde(default)]
        character: Option<String>,
        /// Character display name shown above the text.
        #[serde(default)]
        speaker: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct World {
    /// Gravity in pixels/sec^2 (positive = down).
    pub gravity: f32,
    /// Base scroll/run speed in px/sec.
    pub scroll_speed: f32,
    /// Tile size in px (all level geometry snaps to this grid).
    pub tile_size: u32,
    /// Background music asset key.
    pub music: String,
    /// Sky / background color, hex RGB like "#1a1a2e".
    pub background_color: String,
    /// Optional parallax background image asset key.
    pub background_image: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entity {
    pub id: String,
    pub sprite: String,
    /// Logical width / height in px (used for collision box).
    pub width: f32,
    pub height: f32,
    pub behavior: Behavior,
    #[serde(default)]
    pub hp: i32,
    #[serde(default)]
    pub damage: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Behavior {
    /// Player — responds to input, gravity, jump.
    Player { jump_velocity: f32, move_speed: f32 },
    /// Patrols back and forth on a platform.
    Patrol { speed: f32, range: f32 },
    /// Moves straight toward the player when in range.
    Chase { speed: f32, aggro_range: f32 },
    /// Static hazard (spikes, etc).
    Hazard,
    /// Collectible pickup (coins, powerups).
    Pickup { score: i32 },
    /// Interactive activity trigger. The `activity` id resolves into
    /// `GameManifest::activities`. Player walks up and presses E to start.
    ActivityTrigger { activity: String },
}

/// A Mission is the narrative arc connecting a sequence of levels.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mission {
    pub id: String,
    pub title: String,
    /// One-paragraph mission briefing shown to the player at the start.
    pub description: String,
    /// Ordered list of playable levels. At least one level required.
    pub levels: Vec<Level>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Level {
    pub id: String,
    /// Level width in tiles. Height is fixed by runtime viewport.
    pub width: u32,
    pub height: u32,
    /// Tile map: row-major, '.' = empty, '#' = solid, other chars map via
    /// `tile_legend`.
    pub tiles: Vec<String>,
    /// Spawn points: (entity_id, tile_x, tile_y).
    pub spawns: Vec<Spawn>,
    /// (tile_x, tile_y) — player start.
    pub player_start: [u32; 2],
    /// (tile_x, tile_y) — level exit.
    pub exit: [u32; 2],
    /// Shown before the level begins. Defaults to real-time loading if
    /// omitted.
    #[serde(default)]
    pub load_screen: LoadScreen,
    /// Optional level-specific art. Overrides `world.background_image` when
    /// present so every level can have its own look. Asset key resolved
    /// against `assets.sprites`.
    #[serde(default)]
    pub background_image: Option<String>,
    /// Optional hex color (e.g. "#1a0a2e"); falls back to `world.background_color`.
    #[serde(default)]
    pub background_color: Option<String>,
    /// Optional per-level music track key; falls back to `world.music`.
    #[serde(default)]
    pub music: Option<String>,
    /// Optional display name / subtitle for HUD and load screen.
    #[serde(default)]
    pub title: String,
}

/// Controls what the player sees and how long they wait before a level starts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadScreen {
    /// Optional asset key in `assets.sprites` shown as the backdrop.
    #[serde(default)]
    pub image: Option<String>,
    /// Optional caption / briefing text.
    #[serde(default)]
    pub caption: String,
    /// Timing mode for the load screen.
    #[serde(default)]
    pub timing: LoadTiming,
}

impl Default for LoadScreen {
    fn default() -> Self {
        Self {
            image: None,
            caption: String::new(),
            timing: LoadTiming::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum LoadTiming {
    /// Show the screen only until assets finish loading, then auto-advance.
    Realtime {
        /// Minimum visible time even if assets load faster (secs). Default 0.
        #[serde(default)]
        min_seconds: f32,
    },
    /// Show for a fixed duration, regardless of load state.
    Fixed { duration_seconds: f32 },
}

impl Default for LoadTiming {
    fn default() -> Self {
        Self::Realtime { min_seconds: 0.0 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Spawn {
    pub entity: String,
    pub x: u32,
    pub y: u32,
}

/// Player-facing quest state. Built at runtime from `Do` activities; kept
/// here so it can round-trip in save files later.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct QuestLogEntry {
    pub activity_id: String,
    pub description: String,
    pub target_level: String,
    pub target: [u32; 2],
    pub completed: bool,
}

/// Standard game-event sound effects. Every slot is optional; the runtime
/// falls back to silence when unset.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SoundEffects {
    /// Plays when the entire mission is cleared.
    #[serde(default)]
    pub mission_complete: Option<String>,
    /// Plays on each individual level completion.
    #[serde(default)]
    pub level_complete: Option<String>,
    /// Plays on player death / game-over.
    #[serde(default)]
    pub game_over: Option<String>,
    /// Plays when the player takes damage.
    #[serde(default)]
    pub player_hurt: Option<String>,
    /// Plays when the player picks up a collectible.
    #[serde(default)]
    pub pickup: Option<String>,
    /// Plays on jump.
    #[serde(default)]
    pub jump: Option<String>,
    /// Plays when an enemy is defeated.
    #[serde(default)]
    pub enemy_defeat: Option<String>,
    /// Plays on a correct answer to an Ask activity.
    #[serde(default)]
    pub activity_correct: Option<String>,
    /// Plays on an incorrect answer to an Ask activity.
    #[serde(default)]
    pub activity_wrong: Option<String>,
    /// Plays when a UI button is confirmed / menu interaction.
    #[serde(default)]
    pub ui_confirm: Option<String>,
}

/// Maps asset keys → file paths (relative to the manifest) for sprites and audio.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Assets {
    #[serde(default)]
    pub sprites: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub audio: std::collections::BTreeMap<String, String>,
}
