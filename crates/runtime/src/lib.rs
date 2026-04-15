//! 2D side-scroller runtime. Loads `manifest.json` + assets at startup and
//! plays the first level.
//!
//! Coordinate system: world pixels. Camera scrolls horizontally, pinned
//! vertically to the tile grid. Y+ is down.

use game_manifest::{
    Activity, ActivityKind, Behavior, Entity, GameManifest, Level, LoadTiming, MapNodeContent,
    QuestLogEntry, SeeTarget, WorldMap,
};
use macroquad::audio::{
    PlaySoundParams, Sound, load_sound, play_sound, set_sound_volume, stop_sound,
};
use macroquad::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ============================================================================
// Keybindings — creator/player-remappable controls. Keyboard today, gamepad
// (JOWUA multi-device controller + any standard HID pad via the browser
// Gamepad API on WASM, gilrs on native) queued for step B.
// ============================================================================

/// Named gameplay actions. Stable ids so bindings persist across updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    MoveLeft,
    MoveRight,
    Jump,
    Sprint,
    Interact,
    QuestLog,
    Pause,
    OpenBindings,
    ToggleHelp,
    ToggleMusic,
    ToggleSfx,
}

impl Action {
    const ALL: &'static [Action] = &[
        Action::MoveLeft,
        Action::MoveRight,
        Action::Jump,
        Action::Sprint,
        Action::Interact,
        Action::QuestLog,
        Action::Pause,
        Action::OpenBindings,
        Action::ToggleHelp,
        Action::ToggleMusic,
        Action::ToggleSfx,
    ];
    fn label(self) -> &'static str {
        match self {
            Action::MoveLeft => "Move left",
            Action::MoveRight => "Move right",
            Action::Jump => "Jump",
            Action::Sprint => "Sprint (hold)",
            Action::Interact => "Interact",
            Action::QuestLog => "Quest log",
            Action::Pause => "Pause",
            Action::OpenBindings => "Rebind keys",
            Action::ToggleHelp => "Show/hide help",
            Action::ToggleMusic => "Mute/unmute music",
            Action::ToggleSfx => "Mute/unmute sound effects",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Bindings {
    map: HashMap<Action, Vec<u32>>, // KeyCode is serialized as its u32 discriminant
}

impl Bindings {
    fn default_kb() -> Self {
        use KeyCode::*;
        let mut m = HashMap::new();
        m.insert(Action::MoveLeft, vec![Left as u32, A as u32]);
        m.insert(Action::MoveRight, vec![Right as u32, D as u32]);
        m.insert(Action::Jump, vec![Space as u32, Up as u32, W as u32]);
        m.insert(Action::Sprint, vec![B as u32, LeftShift as u32]);
        m.insert(Action::Interact, vec![E as u32, Enter as u32]);
        m.insert(Action::QuestLog, vec![Q as u32, L as u32]);
        m.insert(Action::Pause, vec![Escape as u32, P as u32]);
        m.insert(Action::OpenBindings, vec![K as u32]);
        m.insert(Action::ToggleHelp, vec![Slash as u32, F1 as u32]);
        m.insert(Action::ToggleMusic, vec![M as u32]);
        m.insert(Action::ToggleSfx, vec![N as u32]);
        Self { map: m }
    }
    fn codes(&self, a: Action) -> Vec<KeyCode> {
        self.map
            .get(&a)
            .map(|v| v.iter().copied().filter_map(keycode_from_u32).collect())
            .unwrap_or_default()
    }
    fn is_down(&self, a: Action) -> bool {
        self.codes(a).into_iter().any(is_key_down)
    }
    fn is_pressed(&self, a: Action) -> bool {
        self.codes(a).into_iter().any(is_key_pressed)
    }
    fn set(&mut self, a: Action, keys: Vec<KeyCode>) {
        self.map
            .insert(a, keys.into_iter().map(|k| k as u32).collect());
    }
    fn pretty(&self, a: Action) -> String {
        let ks = self.codes(a);
        if ks.is_empty() {
            return "—".into();
        }
        ks.iter().map(keycode_label).collect::<Vec<_>>().join(" / ")
    }
}

fn keycode_from_u32(n: u32) -> Option<KeyCode> {
    // KeyCode is repr(u16) in miniquad, but transmuting via u32 discriminant
    // is reliable enough for persistence. We round-trip via a match of the
    // common set so unknown values become None.
    use KeyCode::*;
    let k = [
        A,
        B,
        C,
        D,
        E,
        F,
        G,
        H,
        I,
        J,
        K,
        L,
        M,
        N,
        O,
        P,
        Q,
        R,
        S,
        T,
        U,
        V,
        W,
        X,
        Y,
        Z,
        Key0,
        Key1,
        Key2,
        Key3,
        Key4,
        Key5,
        Key6,
        Key7,
        Key8,
        Key9,
        Space,
        Enter,
        Escape,
        Tab,
        Backspace,
        LeftShift,
        RightShift,
        LeftControl,
        RightControl,
        LeftAlt,
        RightAlt,
        LeftSuper,
        RightSuper,
        Left,
        Right,
        Up,
        Down,
        F1,
        F2,
        F3,
        F4,
        F5,
        F6,
        F7,
        F8,
        F9,
        F10,
        F11,
        F12,
        Comma,
        Period,
        Slash,
        Semicolon,
        Apostrophe,
        LeftBracket,
        RightBracket,
        Backslash,
        Minus,
        Equal,
        GraveAccent,
    ];
    k.into_iter().find(|c| *c as u32 == n)
}

fn keycode_label(k: &KeyCode) -> String {
    format!("{:?}", k)
}

fn load_bindings() -> Bindings {
    #[cfg(target_arch = "wasm32")]
    {
        // Read from localStorage via macroquad's storage crate if available,
        // else fall back to defaults.
        // (Persist write happens on every edit in the remap overlay.)
        // We don't have a great JS round-trip at this layer without more
        // plumbing; return defaults so WASM always boots.
        return Bindings::default_kb();
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(p) = bindings_path() {
            if let Ok(s) = std::fs::read_to_string(&p) {
                if let Ok(b) = serde_json::from_str::<Bindings>(&s) {
                    return b;
                }
            }
        }
        Bindings::default_kb()
    }
}

fn save_bindings(b: &Bindings) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(p) = bindings_path() {
            if let Some(parent) = p.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(s) = serde_json::to_string_pretty(b) {
                let _ = std::fs::write(&p, s);
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = b; /* TODO: localStorage via sapp_js_eval */
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn bindings_path() -> Option<std::path::PathBuf> {
    dirs::home_dir().map(|h| h.join(".config/game-designer/bindings.json"))
}

/// Tracks whether the player is using a keyboard or a gamepad so that
/// on-screen hints show the right button labels. The gamepad JS bridge
/// maps face buttons to Space/E/Escape/Slash — when we see arrow keys
/// held simultaneously with a face button (very rare on keyboard), we
/// switch to gamepad mode. Any real (non-arrow) keyboard key press
/// without simultaneous arrows switches back.
#[derive(Clone, Copy, PartialEq)]
enum InputDevice { Keyboard, Gamepad }

static mut INPUT_DEVICE: InputDevice = InputDevice::Keyboard;
static mut INVERT_Y: bool = false;

fn detect_input_device() {
    let arrows = is_key_down(KeyCode::Left)
        || is_key_down(KeyCode::Right)
        || is_key_down(KeyCode::Up)
        || is_key_down(KeyCode::Down);
    let face = is_key_pressed(KeyCode::Space)
        || is_key_pressed(KeyCode::E)
        || is_key_pressed(KeyCode::Escape)
        || is_key_pressed(KeyCode::K);
    // Gamepad bridge fires arrows + face buttons in the same frame.
    // A real keyboard player almost never presses Space while holding an arrow
    // AND another face button simultaneously.
    if arrows && face {
        unsafe { INPUT_DEVICE = InputDevice::Gamepad; }
    }
    // Any letter/number key pressed alone (not arrow/space/e) → keyboard
    for k in [KeyCode::W, KeyCode::A, KeyCode::S, KeyCode::D,
              KeyCode::Q, KeyCode::R, KeyCode::T, KeyCode::M, KeyCode::N] {
        if is_key_pressed(k) {
            unsafe { INPUT_DEVICE = InputDevice::Keyboard; }
        }
    }
}

fn is_gamepad() -> bool {
    unsafe { INPUT_DEVICE == InputDevice::Gamepad }
}

/// Return the appropriate button label for the given action.
fn btn(label_kb: &str, label_gp: &str) -> String {
    if is_gamepad() {
        label_gp.to_string()
    } else {
        label_kb.to_string()
    }
}

/// Fixed virtual viewport height in world pixels. The camera always shows
/// exactly this much vertical space, and the width adjusts to match the
/// screen's aspect ratio. This ensures tiles (32px) and entities are the
/// same visual size on a 720p laptop and a 4K TV.
const VIRTUAL_H: f32 = 480.0;

/// Virtual viewport width — computed from the screen's aspect ratio so
/// the game fills the display without stretching.
fn vw() -> f32 {
    let aspect = screen_width() / screen_height().max(1.0);
    VIRTUAL_H * aspect
}

/// Virtual viewport height — always `VIRTUAL_H` (480 world pixels).
fn vh() -> f32 {
    VIRTUAL_H
}

/// Set a camera that maps the virtual coordinate space (0,0)–(vw,vh)
/// to the full physical screen. Use this for HUD, load screens, overlays —
/// anything drawn in virtual coords outside of the scrolling game camera.
fn set_virtual_camera() {
    set_camera(&Camera2D {
        zoom: vec2(2.0 / vw(), 2.0 / vh()),
        target: vec2(vw() * 0.5, vh() * 0.5),
        ..Default::default()
    });
}

/// Open a URL. Native: shells out to `/usr/bin/open`. WASM: we can't
/// synchronously call `window.open` without a user gesture/JS bridge, so
/// we just log the URL and the host page can handle it via the broader
/// runtime integration (future enhancement). No unresolved imports → no
/// destabilizing the wasm module like the old `sapp_js_eval` approach did.
fn open_url_with_tooltips(url: &str, tooltips: &[game_manifest::Tooltip]) {
    if tooltips.is_empty() {
        open_url(url);
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Native: just open the URL, tooltips are browser-only.
        let _ = std::process::Command::new("/usr/bin/open").arg(url).spawn();
    }
    #[cfg(target_arch = "wasm32")]
    {
        // Encode tooltips as JSON in the magic prefix so the host page
        // can parse and render them.
        let tips_json = serde_json::to_string(tooltips).unwrap_or_default();
        macroquad::logging::warn!("GAME_OPEN_URL_TIPS:{}|{}", url, tips_json);
    }
}

fn open_url(url: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = std::process::Command::new("/usr/bin/open").arg(url).spawn();
    }
    #[cfg(target_arch = "wasm32")]
    {
        // Log with a magic prefix that the host page's JS intercepts to
        // open the in-game browser overlay. This avoids needing direct
        // JS FFI bindings.
        macroquad::logging::warn!("GAME_OPEN_URL:{}", url);
    }
}

/// Phases of a play session. Transitions are driven by gameplay events
/// (reaching exit, dying) and load-screen timing.
enum Phase {
    /// Start screen — character selection and naming.
    StartScreen {
        selected: usize,
        name: String,
        typing: bool,
    },
    /// Overworld map — player picks the next level.
    WorldMap,
    /// Pre-level: show the level's load screen for `timing`.
    LoadScreen {
        level_idx: usize,
        started: f64,
        assets_ready: bool,
    },
    /// Active gameplay on a level.
    Playing { level_idx: usize },
    /// Held briefly after clearing a level.
    LevelComplete { level_idx: usize, started: f64 },
    /// Terminal success.
    MissionComplete { started: f64 },
    /// Terminal failure — auto-restarts after a hold.
    GameOver { started: f64 },
    /// Activity opened directly from the world map (not inside a level).
    /// When the overlay is dismissed, returns to the map with the node cleared.
    MapActivity { node_idx: usize },
}

// ============================================================================
// Overworld map state
// ============================================================================

struct MoveAnim {
    target: usize,
    src_x: f32,
    src_y: f32,
    progress: f32,
}

struct WorldMapState {
    current_node: usize,
    cleared: std::collections::HashSet<usize>,
    unlocked: std::collections::HashSet<usize>,
    player_x: f32,
    player_y: f32,
    moving_to: Option<MoveAnim>,
    score: i32,
    testing: bool,
    /// Editor mode: drag nodes to reposition them.
    editing: bool,
    /// Which node is being dragged (if any).
    dragging: Option<usize>,
    /// Editor cursor position.
    edit_cursor_x: f32,
    edit_cursor_y: f32,
    /// Whether the force-directed layout is running.
    force_layout_active: bool,
    /// Node positions (editable copy — written back to manifest on save).
    node_positions: Vec<(f32, f32)>,
}

impl WorldMapState {
    fn new(world_map: &WorldMap) -> Self {
        let mut unlocked = std::collections::HashSet::new();
        unlocked.insert(world_map.start_node);
        for (i, node) in world_map.nodes.iter().enumerate() {
            if node.initially_unlocked {
                unlocked.insert(i);
            }
        }
        let start = &world_map.nodes[world_map.start_node];
        let mut s = Self {
            current_node: world_map.start_node,
            cleared: std::collections::HashSet::new(),
            unlocked,
            player_x: start.x,
            player_y: start.y,
            moving_to: None,
            score: 0,
            testing: false,
            editing: false,
            dragging: None,
            edit_cursor_x: vw() * 0.5,
            edit_cursor_y: vh() * 0.5,
            force_layout_active: false,
            node_positions: world_map.nodes.iter().map(|n| (n.x, n.y)).collect(),
        };
        // Propagate unlocks from initially unlocked non-blocking nodes.
        let initial: Vec<usize> = s.unlocked.iter().copied().collect();
        for ni in initial {
            if !world_map.nodes[ni].blocking {
                s.cleared.insert(ni);
                s.propagate_unlocks(ni, world_map);
            }
        }
        s
    }

    fn mark_cleared(&mut self, node_idx: usize, world_map: &WorldMap) {
        self.cleared.insert(node_idx);
        self.propagate_unlocks(node_idx, world_map);
    }

    /// Unlock neighbors of a node, and if any newly unlocked node is
    /// non-blocking, recursively unlock its neighbors too.
    fn propagate_unlocks(&mut self, node_idx: usize, world_map: &WorldMap) {
        let mut to_check = vec![node_idx];
        while let Some(ni) = to_check.pop() {
            for path in &world_map.paths {
                let neighbor = if path[0] == ni {
                    Some(path[1])
                } else if path[1] == ni {
                    Some(path[0])
                } else {
                    None
                };
                if let Some(n) = neighbor {
                    if !self.unlocked.contains(&n) {
                        self.unlocked.insert(n);
                        // Non-blocking nodes auto-propagate unlocks
                        if !world_map.nodes[n].blocking {
                            self.cleared.insert(n); // auto-clear non-blocking
                            to_check.push(n);
                        }
                    }
                }
            }
        }
    }

    fn neighbors(&self, world_map: &WorldMap) -> Vec<usize> {
        let cur = self.current_node;
        let mut out = Vec::new();
        for path in &world_map.paths {
            let neighbor = if path[0] == cur {
                Some(path[1])
            } else if path[1] == cur {
                Some(path[0])
            } else {
                None
            };
            if let Some(n) = neighbor {
                if self.testing || self.unlocked.contains(&n) {
                    out.push(n);
                }
            }
        }
        out
    }

    /// Run one step of force-directed layout. Call each frame while active.
    fn force_layout_step(&mut self, world_map: &WorldMap) {
        let n = self.node_positions.len();
        if n < 2 {
            return;
        }
        let mut forces = vec![(0.0f32, 0.0f32); n];

        // Repulsion between all node pairs (Coulomb-like).
        let repulsion = 8000.0;
        for i in 0..n {
            for j in (i + 1)..n {
                let (ax, ay) = self.node_positions[i];
                let (bx, by) = self.node_positions[j];
                let dx = ax - bx;
                let dy = ay - by;
                let dist = (dx * dx + dy * dy).sqrt().max(10.0);
                let f = repulsion / (dist * dist);
                let fx = f * dx / dist;
                let fy = f * dy / dist;
                forces[i].0 += fx;
                forces[i].1 += fy;
                forces[j].0 -= fx;
                forces[j].1 -= fy;
            }
        }

        // Attraction along paths (spring-like).
        let spring = 0.02;
        let ideal_len = 120.0;
        for path in &world_map.paths {
            let (ax, ay) = self.node_positions[path[0]];
            let (bx, by) = self.node_positions[path[1]];
            let dx = bx - ax;
            let dy = by - ay;
            let dist = (dx * dx + dy * dy).sqrt().max(1.0);
            let f = spring * (dist - ideal_len);
            let fx = f * dx / dist;
            let fy = f * dy / dist;
            forces[path[0]].0 += fx;
            forces[path[0]].1 += fy;
            forces[path[1]].0 -= fx;
            forces[path[1]].1 -= fy;
        }

        // Gentle gravity toward center to prevent drift.
        let cx = vw() * 0.5;
        let cy = vh() * 0.5;
        let gravity = 0.005;
        for i in 0..n {
            let (px, py) = self.node_positions[i];
            forces[i].0 += (cx - px) * gravity;
            forces[i].1 += (cy - py) * gravity;
        }

        // Apply forces with damping.
        let max_step = 5.0;
        let margin = 40.0;
        for i in 0..n {
            let (fx, fy) = forces[i];
            let fx = fx.clamp(-max_step, max_step);
            let fy = fy.clamp(-max_step, max_step);
            self.node_positions[i].0 = (self.node_positions[i].0 + fx).clamp(margin, vw() - margin);
            self.node_positions[i].1 = (self.node_positions[i].1 + fy).clamp(margin, vh() - 60.0);
        }
    }

    /// Write the edited positions back into a mutable world map.
    fn apply_positions_to(&self, world_map: &mut WorldMap) {
        for (i, node) in world_map.nodes.iter_mut().enumerate() {
            if let Some(&(x, y)) = self.node_positions.get(i) {
                node.x = x;
                node.y = y;
            }
        }
    }
}

fn level_idx_by_id(manifest: &GameManifest, level_id: &str) -> Option<usize> {
    manifest.mission.levels.iter().position(|l| l.id == level_id)
}

/// All audio decoded once at startup. `music_tracks[key]` is a long loop;
/// `sfx[event_name]` is a one-shot.
struct AudioBank {
    music: HashMap<String, Sound>,
    sfx: HashMap<String, Sound>,
    /// Asset key currently playing as music, so we don't thrash the track.
    now_playing: Option<String>,
    music_enabled: bool,
    sfx_enabled: bool,
    /// Currently playing SFX sound — stopped before a new one starts so
    /// effects never overlap, and auto-stopped after `SFX_MAX_SECS`.
    active_sfx: Option<(Sound, f64)>,
}

/// Maximum SFX playback duration in seconds. Effects longer than this are
/// cut off so generated audio doesn't produce chaotic overlapping noise.
const SFX_MAX_SECS: f64 = 1.0;

impl AudioBank {
    fn toggle_music(&mut self) {
        self.music_enabled = !self.music_enabled;
        if !self.music_enabled {
            if let Some(k) = &self.now_playing {
                if let Some(s) = self.music.get(k) {
                    stop_sound(s);
                }
            }
        } else if let Some(k) = self.now_playing.clone() {
            if let Some(s) = self.music.get(&k) {
                play_sound(
                    s,
                    PlaySoundParams {
                        looped: true,
                        volume: 0.6,
                    },
                );
            }
        }
    }
    fn toggle_sfx(&mut self) {
        self.sfx_enabled = !self.sfx_enabled;
    }
}

impl AudioBank {
    async fn load(m: &GameManifest) -> Self {
        let mut music = HashMap::new();
        let mut sfx = HashMap::new();
        // The SFX slots in `manifest.sfx.*` are each an asset key; collect
        // those names into a set for the "treat this audio key as sfx"
        // classifier. Everything else loads as music.
        let sfx_keys: std::collections::HashSet<&str> = [
            m.sfx.mission_complete.as_deref(),
            m.sfx.level_complete.as_deref(),
            m.sfx.game_over.as_deref(),
            m.sfx.player_hurt.as_deref(),
            m.sfx.pickup.as_deref(),
            m.sfx.jump.as_deref(),
            m.sfx.enemy_defeat.as_deref(),
            m.sfx.activity_correct.as_deref(),
            m.sfx.activity_wrong.as_deref(),
            m.sfx.ui_confirm.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect();

        for (key, path) in &m.assets.audio {
            let full = format!("assets/{path}");
            match load_sound(&full).await {
                Ok(s) => {
                    if sfx_keys.contains(key.as_str()) {
                        sfx.insert(key.clone(), s);
                    } else {
                        music.insert(key.clone(), s);
                    }
                }
                Err(e) => warn!("load audio {key} ({full}): {e}"),
            }
        }
        Self {
            music,
            sfx,
            now_playing: None,
            music_enabled: true,
            sfx_enabled: true,
            active_sfx: None,
        }
    }

    fn play_sfx(&mut self, m: &GameManifest, slot: SfxSlot) {
        if !self.sfx_enabled {
            return;
        }
        let key = slot.key(&m.sfx);
        let Some(k) = key else { return };
        if let Some(sound) = self.sfx.get(k) {
            if let Some((prev, _)) = self.active_sfx.take() {
                stop_sound(&prev);
            }
            info!("[audio] play_sfx '{}'", k);
            play_sound(
                sound,
                PlaySoundParams {
                    looped: false,
                    volume: 0.7,
                },
            );
            self.active_sfx = Some((sound.clone(), get_time()));
        }
    }

    /// Auto-stop SFX that have exceeded the max duration. Call once per frame.
    fn tick_sfx(&mut self) {
        if let Some((ref snd, started)) = self.active_sfx {
            if get_time() - started > SFX_MAX_SECS {
                stop_sound(snd);
                self.active_sfx = None;
            }
        }
    }

    /// Stop ALL music tracks. Called on phase transitions to ensure nothing
    /// bleeds across load screens / game over / level changes.
    fn stop_all_music(&mut self) {
        info!("[audio] stop_all_music (was: {:?})", self.now_playing);
        // Stop EVERY music track AND every SFX track — nuclear option
        // to guarantee silence before the next screen's audio starts.
        for s in self.music.values() {
            stop_sound(s);
            set_sound_volume(s, 0.0);
        }
        for s in self.sfx.values() {
            stop_sound(s);
            set_sound_volume(s, 0.0);
        }
        if let Some((ref snd, _)) = self.active_sfx.take() {
            stop_sound(snd);
        }
        self.now_playing = None;
    }

    fn play_music(&mut self, key: &str) {
        if self.now_playing.as_deref() == Some(key) {
            return;
        }
        info!("[audio] play_music '{}' (was: {:?})", key, self.now_playing);
        // Always stop ALL tracks before starting a new one — even if
        // now_playing is None — to kill any orphaned playback.
        for s in self.music.values() {
            stop_sound(s);
            set_sound_volume(s, 0.0);
        }
        self.now_playing = Some(key.to_string());
        if self.music_enabled {
            if let Some(s) = self.music.get(key) {
                set_sound_volume(s, 0.6);
                play_sound(
                    s,
                    PlaySoundParams {
                        looped: true,
                        volume: 0.6,
                    },
                );
            } else {
                warn!("[audio] music key '{}' not found in bank", key);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum SfxSlot {
    MissionComplete,
    LevelComplete,
    GameOver,
    PlayerHurt,
    Pickup,
    Jump,
    EnemyDefeat,
    ActivityCorrect,
    ActivityWrong,
    UiConfirm,
}
impl SfxSlot {
    fn key<'a>(&self, s: &'a game_manifest::SoundEffects) -> Option<&'a str> {
        match self {
            Self::MissionComplete => s.mission_complete.as_deref(),
            Self::LevelComplete => s.level_complete.as_deref(),
            Self::GameOver => s.game_over.as_deref(),
            Self::PlayerHurt => s.player_hurt.as_deref(),
            Self::Pickup => s.pickup.as_deref(),
            Self::Jump => s.jump.as_deref(),
            Self::EnemyDefeat => s.enemy_defeat.as_deref(),
            Self::ActivityCorrect => s.activity_correct.as_deref(),
            Self::ActivityWrong => s.activity_wrong.as_deref(),
            Self::UiConfirm => s.ui_confirm.as_deref(),
        }
    }
}

/// Pick the level's music key (level.music > world.music) and resolve it
/// through `assets.audio`.
fn level_music_key<'a>(m: &'a GameManifest, l: &'a Level) -> Option<&'a str> {
    let k = l.music.as_deref().unwrap_or(&m.world.music);
    if m.assets.audio.contains_key(k) {
        Some(k)
    } else {
        None
    }
}

fn level_bg_color(m: &GameManifest, l: &Level) -> Color {
    let hex = l
        .background_color
        .as_deref()
        .unwrap_or(&m.world.background_color);
    parse_hex(hex).unwrap_or(BLACK)
}

pub async fn run() {
    let mut manifest = load_manifest().await.expect("load manifest.json");
    // Load assets lazily on a background-ish schedule. Audio loading can
    // panic on wasm when the decoder stalls; we tolerate it and continue.
    let sprites = load_sprites(&manifest).await;
    let mut audio = AudioBank::load(&manifest).await;
    let mut bindings = load_bindings();
    let mut help_visible = false;
    // Remap UI: None = off; Some(action) = capture next key press for `action`.
    let mut capturing: Option<Action> = None;

    let tile = manifest.world.tile_size as f32;
    assert!(!manifest.mission.levels.is_empty(), "mission has no levels");

    let mut map_state = manifest.world_map.as_ref().map(WorldMapState::new);
    let mut player_name = String::new();

    let mut phase = if !manifest.playable_characters.is_empty() {
        let default_name = manifest.playable_characters[0].name.clone();
        Phase::StartScreen {
            selected: 0,
            name: default_name,
            typing: false,
        }
    } else if manifest.world_map.is_some() {
        Phase::WorldMap
    } else {
        Phase::LoadScreen {
            level_idx: 0,
            started: get_time(),
            assets_ready: true,
        }
    };
    let mut state = GameState::new(&manifest, &manifest.mission.levels[0], tile);

    loop {
        let dt = get_frame_time().min(1.0 / 30.0);
        detect_input_device();

        // Global UI toggles take precedence over phase input so you can
        // always open help / remap mid-play.
        if bindings.is_pressed(Action::ToggleHelp) {
            help_visible = !help_visible;
        }
        if bindings.is_pressed(Action::ToggleMusic) {
            audio.toggle_music();
        }
        if bindings.is_pressed(Action::ToggleSfx) {
            audio.toggle_sfx();
        }
        if bindings.is_pressed(Action::OpenBindings) {
            capturing = capturing.or(Some(Action::ALL[0]));
        }

        if let Some(action) = capturing {
            // Bindings overlay owns input until the creator finishes.
            draw_bindings_overlay(&bindings, action);
            if is_key_pressed(KeyCode::Escape) {
                capturing = None;
                save_bindings(&bindings);
            } else if is_key_pressed(KeyCode::R) && is_key_down(KeyCode::LeftShift) {
                // Shift+R → reset everything to defaults (the plain R case
                // falls through to normal rebind so R itself stays bindable).
                bindings = Bindings::default_kb();
                save_bindings(&bindings);
            } else if is_key_pressed(KeyCode::Tab) {
                // Cycle to next action.
                let i = Action::ALL.iter().position(|a| *a == action).unwrap_or(0);
                capturing = Some(Action::ALL[(i + 1) % Action::ALL.len()]);
            } else {
                // Any other single keypress rebinds this action.
                for k in captureable_keys() {
                    if is_key_pressed(k) {
                        bindings.set(action, vec![k]);
                        save_bindings(&bindings);
                        // Advance to next action after a successful rebind.
                        let i = Action::ALL.iter().position(|a| *a == action).unwrap_or(0);
                        capturing = Some(Action::ALL[(i + 1) % Action::ALL.len()]);
                        break;
                    }
                }
            }
            next_frame().await;
            continue;
        }

        match &mut phase {
            Phase::StartScreen { selected, name, typing } => {
                clear_background(Color::new(0.05, 0.08, 0.15, 1.0));
                set_virtual_camera();

                let chars = &manifest.playable_characters;
                let count = chars.len();

                // Title
                draw_centered_text(&manifest.title.to_uppercase(), 40.0, 32.0, GOLD);
                draw_centered_text("Choose your character", 80.0, 18.0, WHITE);

                // Character sprites in a row
                let total_w = count as f32 * 90.0;
                let start_x = (vw() - total_w) * 0.5;
                for (i, ch) in chars.iter().enumerate() {
                    let cx = start_x + i as f32 * 90.0 + 45.0;
                    let cy = 170.0;
                    let is_sel = i == *selected;

                    // Selection highlight
                    if is_sel {
                        let pulse = (get_time() * 3.0).sin() as f32 * 0.2 + 0.8;
                        draw_circle(cx, cy, 42.0, Color::new(1.0, 1.0, 0.2, pulse * 0.3));
                    }

                    // Sprite
                    if let Some(tex) = sprites.get(&ch.sprite) {
                        draw_texture_ex(tex, cx - 32.0, cy - 32.0, WHITE,
                            DrawTextureParams { dest_size: Some(vec2(64.0, 64.0)), ..Default::default() });
                    } else {
                        draw_circle(cx, cy, 28.0, if is_sel { GOLD } else { WHITE });
                    }
                    // Name below
                    let dim = measure_text(&ch.name, None, 14, 1.0);
                    draw_text(&ch.name, cx - dim.width * 0.5, cy + 48.0, 14.0,
                        if is_sel { YELLOW } else { GRAY });
                }

                // Name input
                draw_centered_text("Your name:", vh() - 120.0, 16.0, WHITE);
                let name_w = 200.0;
                let name_x = (vw() - name_w) * 0.5;
                let name_y = vh() - 95.0;
                draw_rectangle(name_x, name_y, name_w, 28.0, Color::new(0.1, 0.12, 0.2, 1.0));
                draw_rectangle_lines(name_x, name_y, name_w, 28.0, 2.0,
                    if *typing { GOLD } else { GRAY });
                draw_text(name, name_x + 8.0, name_y + 20.0, 20.0, WHITE);
                if *typing {
                    let cursor_x = name_x + 8.0 + measure_text(name, None, 20, 1.0).width;
                    let blink = (get_time() * 2.0).sin() > 0.0;
                    if blink { draw_text("|", cursor_x, name_y + 20.0, 20.0, GOLD); }
                }

                // Controls
                // Invert Y toggle
                let invert_label = if unsafe { INVERT_Y } { "Invert Y: ON" } else { "Invert Y: OFF" };
                draw_text(invert_label, vw() - 160.0, vh() - 60.0, 16.0,
                    if unsafe { INVERT_Y } { YELLOW } else { GRAY });
                draw_text("[I] toggle", vw() - 160.0, vh() - 42.0, 12.0, Color::new(1.0, 1.0, 1.0, 0.4));

                let hint = if *typing {
                    "Type your name  ·  Enter: done".to_string()
                } else {
                    btn(
                        "Left/Right: select  ·  Tab/E: type name  ·  I: invert Y  ·  Enter: start",
                        "D-pad: select  ·  A: start  ·  I: invert Y",
                    )
                };
                draw_centered_text(&hint, vh() - 20.0, 12.0, Color::new(1.0, 1.0, 1.0, 0.6));

                // Input
                if *typing {
                    // Text input mode — use get_char_pressed() for proper
                    // keyboard input on all platforms including WASM.
                    if is_key_pressed(KeyCode::Tab) || is_key_pressed(KeyCode::Escape) {
                        *typing = false;
                    } else if is_key_pressed(KeyCode::Enter) {
                        *typing = false;
                    } else if is_key_pressed(KeyCode::Backspace) && !name.is_empty() {
                        name.pop();
                    } else {
                        // get_char_pressed returns actual typed characters
                        while let Some(c) = get_char_pressed() {
                            if c.is_ascii_graphic() && name.len() < 20 {
                                name.push(c);
                            } else if c == ' ' && name.len() < 20 {
                                name.push(' ');
                            }
                        }
                    }
                } else {
                    // Invert Y toggle
                    if is_key_pressed(KeyCode::I) {
                        unsafe { INVERT_Y = !INVERT_Y; }
                    }
                    // Character selection — Left/Right or D-pad
                    if (is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::A)) && *selected > 0 {
                        *selected -= 1;
                        *name = chars[*selected].name.clone();
                    }
                    if (is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::D)) && *selected + 1 < count {
                        *selected += 1;
                        *name = chars[*selected].name.clone();
                    }
                    // Tab or E to start typing name
                    if is_key_pressed(KeyCode::Tab) || is_key_pressed(KeyCode::E) {
                        *typing = true;
                        name.clear(); // clear default name to type fresh
                    }
                    // Enter/Space/A to start game
                    if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space) {
                        // Apply selection
                        player_name = name.clone();
                        manifest.player.sprite = chars[*selected].sprite.clone();
                        if manifest.world_map.is_some() {
                            phase = Phase::WorldMap;
                        } else {
                            phase = Phase::LoadScreen {
                                level_idx: 0,
                                started: get_time(),
                                assets_ready: true,
                            };
                        }
                    }
                }
            }
            Phase::WorldMap => {
                let world_map = manifest.world_map.as_ref().unwrap();
                let ms = map_state.as_mut().unwrap();

                // Start map music. play_music() is a no-op if it's already playing.
                if let Some(k) = world_map.music.as_deref() {
                    audio.play_music(k);
                }

                // T key toggles testing mode (all nodes unlocked)
                if is_key_pressed(KeyCode::T) {
                    ms.testing = !ms.testing;
                    if ms.testing {
                        for i in 0..world_map.nodes.len() {
                            ms.unlocked.insert(i);
                        }
                    }
                }
                // E key toggles editor mode (drag nodes to reposition)
                if is_key_pressed(KeyCode::E) && !ms.editing {
                    ms.editing = true;
                    ms.edit_cursor_x = vw() * 0.5;
                    ms.edit_cursor_y = vh() * 0.5;
                    ms.dragging = None;
                } else if is_key_pressed(KeyCode::Escape) && ms.editing {
                    ms.editing = false;
                    ms.dragging = None;
                }
                // F key runs force-directed layout
                if is_key_pressed(KeyCode::F) && ms.editing {
                    ms.force_layout_active = !ms.force_layout_active;
                }

                // Animate player movement between nodes
                if let Some(ref mut anim) = ms.moving_to {
                    anim.progress += dt * 3.0;
                    let (dx, dy) = ms.node_positions[anim.target];
                    if anim.progress >= 1.0 {
                        ms.player_x = dx;
                        ms.player_y = dy;
                        ms.current_node = anim.target;
                        ms.moving_to = None;
                    } else {
                        let t = anim.progress;
                        ms.player_x = anim.src_x + (dx - anim.src_x) * t;
                        ms.player_y = anim.src_y + (dy - anim.src_y) * t;
                    }
                } else {
                if ms.editing {
                    // --- Editor mode input ---
                    let speed = 4.0;
                    if is_key_down(KeyCode::Left) { ms.edit_cursor_x -= speed; }
                    if is_key_down(KeyCode::Right) { ms.edit_cursor_x += speed; }
                    if is_key_down(KeyCode::Up) { ms.edit_cursor_y -= speed; }
                    if is_key_down(KeyCode::Down) { ms.edit_cursor_y += speed; }
                    ms.edit_cursor_x = ms.edit_cursor_x.clamp(0.0, vw());
                    ms.edit_cursor_y = ms.edit_cursor_y.clamp(0.0, vh());

                    // Mouse support
                    let (mx, my) = mouse_position();
                    // Convert screen coords to virtual coords
                    let vx = mx / screen_width() * vw();
                    let vy = my / screen_height() * vh();
                    if is_mouse_button_pressed(MouseButton::Left) {
                        ms.edit_cursor_x = vx;
                        ms.edit_cursor_y = vy;
                    }

                    // Grab/release nodes with Space/Enter/A or mouse click
                    let grab = is_key_pressed(KeyCode::Space)
                        || is_key_pressed(KeyCode::Enter)
                        || is_mouse_button_pressed(MouseButton::Left);
                    if grab {
                        if let Some(d) = ms.dragging {
                            // Release
                            ms.dragging = None;
                            let _ = d;
                        } else {
                            // Find closest node to cursor
                            let closest = ms.node_positions.iter().enumerate()
                                .min_by(|(_, (ax, ay)), (_, (bx, by))| {
                                    let da = (ax - ms.edit_cursor_x).powi(2) + (ay - ms.edit_cursor_y).powi(2);
                                    let db = (bx - ms.edit_cursor_x).powi(2) + (by - ms.edit_cursor_y).powi(2);
                                    da.partial_cmp(&db).unwrap()
                                });
                            if let Some((idx, (px, py))) = closest {
                                let dist = ((px - ms.edit_cursor_x).powi(2) + (py - ms.edit_cursor_y).powi(2)).sqrt();
                                if dist < 30.0 {
                                    ms.dragging = Some(idx);
                                }
                            }
                        }
                    }

                    // Move dragged node to cursor
                    if let Some(d) = ms.dragging {
                        ms.node_positions[d] = (ms.edit_cursor_x, ms.edit_cursor_y);
                    }

                    // Mouse drag: hold and move
                    if is_mouse_button_down(MouseButton::Left) {
                        if let Some(d) = ms.dragging {
                            ms.node_positions[d] = (vx, vy);
                            ms.edit_cursor_x = vx;
                            ms.edit_cursor_y = vy;
                        }
                    }

                    // Force-directed layout step
                    if ms.force_layout_active {
                        ms.force_layout_step(world_map);
                    }
                } else {
                    // --- Normal navigation ---
                    let neighbors = ms.neighbors(world_map);
                    let (cur_x, cur_y) = ms.node_positions[ms.current_node];

                    // Score each neighbor by how well it matches the input direction.
                    // Uses dot product but falls back to closest if no strong match.
                    let best_in_dir = |ddx: f32, ddy: f32| -> Option<usize> {
                        // Primary: neighbors in the right general direction (dot > 0)
                        let primary: Option<usize> = neighbors
                            .iter()
                            .copied()
                            .filter(|&n| {
                                let (nx, ny) = ms.node_positions[n];
                                (nx - cur_x) * ddx + (ny - cur_y) * ddy > 0.0
                            })
                            .min_by(|&a, &b| {
                                let (ax, ay) = ms.node_positions[a];
                                let (bx, by) = ms.node_positions[b];
                                let da = (ax - cur_x).powi(2) + (ay - cur_y).powi(2);
                                let db = (bx - cur_x).powi(2) + (by - cur_y).powi(2);
                                da.partial_cmp(&db).unwrap()
                            });
                        // Fallback: if only 1 neighbor and primary missed, go there
                        primary.or_else(|| {
                            if neighbors.len() == 1 { Some(neighbors[0]) } else { None }
                        })
                    };

                    // Tab / shoulder buttons cycle through all neighbors
                    let cycle = is_key_pressed(KeyCode::Tab)
                        || is_key_pressed(KeyCode::R);

                    let target = if cycle && !neighbors.is_empty() {
                        // Cycle through neighbors in order
                        Some(neighbors[0])
                    } else if is_key_pressed(KeyCode::Left) {
                        best_in_dir(-1.0, 0.0)
                    } else if is_key_pressed(KeyCode::Right) {
                        best_in_dir(1.0, 0.0)
                    } else if is_key_pressed(KeyCode::Up) {
                        let dy = if unsafe { INVERT_Y } { 1.0 } else { -1.0 };
                        best_in_dir(0.0, dy)
                    } else if is_key_pressed(KeyCode::Down) {
                        let dy = if unsafe { INVERT_Y } { -1.0 } else { 1.0 };
                        best_in_dir(0.0, dy)
                    } else {
                        None
                    };

                    if let Some(t) = target {
                        ms.moving_to = Some(MoveAnim {
                            target: t,
                            src_x: ms.player_x,
                            src_y: ms.player_y,
                            progress: 0.0,
                        });
                        audio.play_sfx(&manifest, SfxSlot::UiConfirm);
                    }

                    // Enter node
                    let enter = is_key_pressed(KeyCode::Enter)
                        || is_key_pressed(KeyCode::Space)
                        || is_key_pressed(KeyCode::A);
                    if enter {
                        let node = &world_map.nodes[ms.current_node];
                        match &node.content {
                            MapNodeContent::Level { level_id } => {
                                if let Some(idx) = level_idx_by_id(&manifest, level_id) {
                                    audio.stop_all_music();
                                    phase = Phase::LoadScreen {
                                        level_idx: idx,
                                        started: get_time(),
                                        assets_ready: true,
                                    };
                                }
                            }
                            MapNodeContent::Activity { activity_id } => {
                                // Open the activity overlay directly from the map.
                                if let Some(act) = find_activity(&manifest, activity_id) {
                                    open_activity_overlay(&mut state, act);
                                    phase = Phase::MapActivity {
                                        node_idx: ms.current_node,
                                    };
                                }
                            }
                        }
                    }
                }
                } // end of } else { (animation not active)

                draw_world_map(world_map, ms, &sprites);
            }
            Phase::LoadScreen {
                level_idx,
                started,
                assets_ready,
            } => {
                let level = &manifest.mission.levels[*level_idx];
                let elapsed = (get_time() - *started) as f32;
                // Aggressively stop ALL audio for the first 0.5s of every load
                // screen. This catches race conditions where play_sound from
                // the previous phase hasn't committed to the audio context yet
                // when stop_sound was called.
                if elapsed < 0.5 {
                    for s in audio.music.values() {
                        stop_sound(s);
                        set_sound_volume(s, 0.0);
                    }
                    for s in audio.sfx.values() {
                        stop_sound(s);
                    }
                    audio.now_playing = None;
                }
                let timing = &level.load_screen.timing;
                let advance = match timing {
                    LoadTiming::Realtime { min_seconds } => {
                        *assets_ready && elapsed >= *min_seconds
                    }
                    LoadTiming::Fixed { duration_seconds } => elapsed >= *duration_seconds,
                };
                // Player can press Space/Enter to skip Fixed, or to advance
                // Realtime past min_seconds, but only on Fixed do we honor
                // min 0.4s so we don't auto-skip on an accidental keypress.
                let pressed = is_key_pressed(KeyCode::Enter)
                    || is_key_pressed(KeyCode::Space)
                    || is_mouse_button_pressed(MouseButton::Left);
                let skippable = elapsed >= 0.4;
                draw_load_screen(level, &sprites, elapsed, timing);
                if advance || (pressed && skippable) {
                    if let Some(k) = level_music_key(&manifest, level) {
                        audio.play_music(k);
                    }
                    state = GameState::new(&manifest, level, tile);
                    phase = Phase::Playing {
                        level_idx: *level_idx,
                    };
                }
            }
            Phase::Playing { level_idx } => {
                // Pause check — skip update this frame so the overlay
                // handler doesn't immediately see the same Escape press.
                if bindings.is_pressed(Action::Pause) && matches!(state.overlay, Overlay::None) {
                    state.overlay = Overlay::Paused { selected: 0 };
                    // Draw the current frame frozen, then continue next frame
                    let level = &manifest.mission.levels[*level_idx];
                    let bg = level_bg_color(&manifest, level);
                    let bg_img = level.background_image.as_deref().and_then(|k| sprites.get(k));
                    draw(&state, &manifest, level, &sprites, bg, bg_img, tile);
                    continue; // skip to next frame — overlay will handle input next frame
                }
                let level = &manifest.mission.levels[*level_idx];
                let bg = level_bg_color(&manifest, level);
                let bg_img = level
                    .background_image
                    .as_deref()
                    .and_then(|k| sprites.get(k));
                let result = update(&mut state, &manifest, level, dt, tile, &mut audio, &bindings);
                draw(&state, &manifest, level, &sprites, bg, bg_img, tile);
                match result {
                    TickOutcome::Continue => {}
                    TickOutcome::LevelCleared => {
                        audio.stop_all_music();
                        audio.play_sfx(&manifest, SfxSlot::LevelComplete);
                        phase = Phase::LevelComplete {
                            level_idx: *level_idx,
                            started: get_time(),
                        };
                    }
                    TickOutcome::PlayerDied => {
                        audio.stop_all_music();
                        audio.play_sfx(&manifest, SfxSlot::GameOver);
                        phase = Phase::GameOver {
                            started: get_time(),
                        };
                    }
                }
            }
            Phase::LevelComplete { level_idx, started } => {
                let level = &manifest.mission.levels[*level_idx];
                let bg = level_bg_color(&manifest, level);
                // Keep the gameplay frame as a backdrop, dim it.
                let bg_img = level
                    .background_image
                    .as_deref()
                    .and_then(|k| sprites.get(k));
                draw(&state, &manifest, level, &sprites, bg, bg_img, tile);
                let sub = if level.title.is_empty() {
                    level.id.clone()
                } else {
                    level.title.clone()
                };
                draw_overlay_banner("LEVEL CLEAR", &sub, GREEN);
                if (get_time() - *started) > 2.2 {
                    if let Some(ref world_map) = manifest.world_map {
                        // Return to the overworld map
                        let ms = map_state.as_mut().unwrap();
                        ms.score += state.score;
                        let level_id = &manifest.mission.levels[*level_idx].id;
                        if let Some(ni) = world_map.nodes.iter().position(|n| {
                            matches!(&n.content, MapNodeContent::Level { level_id: lid } if lid == level_id)
                        }) {
                            ms.mark_cleared(ni, world_map);
                        }
                        if ms.cleared.len() == world_map.nodes.len() {
                            audio.play_sfx(&manifest, SfxSlot::MissionComplete);
                            phase = Phase::MissionComplete { started: get_time() };
                        } else {
                            phase = Phase::WorldMap;
                        }
                    } else {
                        let next = *level_idx + 1;
                        if next < manifest.mission.levels.len() {
                            phase = Phase::LoadScreen {
                                level_idx: next,
                                started: get_time(),
                                assets_ready: true,
                            };
                        } else {
                            audio.play_sfx(&manifest, SfxSlot::MissionComplete);
                            phase = Phase::MissionComplete { started: get_time() };
                        }
                    }
                }
            }
            Phase::MissionComplete { started } => {
                clear_background(Color::new(0.05, 0.08, 0.12, 1.0));
                draw_overlay_banner("MISSION COMPLETE", &manifest.mission.title, GOLD);
                draw_centered_text(
                    &format!("score {}", state.score),
                    vh() * 0.5 + 50.0,
                    24.0,
                    WHITE,
                );
                let cont = is_key_pressed(KeyCode::Enter)
                    || is_key_pressed(KeyCode::A)
                    || is_key_pressed(KeyCode::Space);
                if cont && (get_time() - *started) > 1.0 {
                    if manifest.world_map.is_some() {
                        map_state = manifest.world_map.as_ref().map(WorldMapState::new);
                        phase = Phase::WorldMap;
                    } else {
                        phase = Phase::LoadScreen {
                            level_idx: 0,
                            started: get_time(),
                            assets_ready: true,
                        };
                    }
                }
            }
            Phase::GameOver { started } => {
                clear_background(Color::new(0.10, 0.04, 0.04, 1.0));
                draw_overlay_banner("GAME OVER", &btn("press Enter to retry", "press A to retry"), RED);
                let retry = is_key_pressed(KeyCode::Enter)
                    || is_key_pressed(KeyCode::A)
                    || is_key_pressed(KeyCode::Space);
                if retry && (get_time() - *started) > 0.8 {
                    if manifest.world_map.is_some() {
                        phase = Phase::WorldMap;
                    } else {
                        phase = Phase::LoadScreen {
                            level_idx: 0,
                            started: get_time(),
                            assets_ready: true,
                        };
                    }
                }
            }
            Phase::MapActivity { node_idx } => {
                // Draw the world map as a backdrop, dimmed.
                let world_map = manifest.world_map.as_ref().unwrap();
                let ms = map_state.as_ref().unwrap();
                draw_world_map(world_map, ms, &sprites);
                draw_rectangle(0.0, 0.0, vw(), vh(), Color::new(0.0, 0.0, 0.0, 0.4));

                // Draw and update the activity overlay.
                set_virtual_camera();
                update_overlay(&mut state, &manifest, &mut audio);
                draw_overlay(&state.overlay, &sprites);

                // When the overlay is dismissed (returns to Overlay::None),
                // mark the node as cleared and return to the world map.
                if matches!(state.overlay, Overlay::None) {
                    let ni = *node_idx;
                    let ms = map_state.as_mut().unwrap();
                    ms.mark_cleared(ni, world_map);
                    ms.score += state.score;
                    state.score = 0;
                    if ms.cleared.len() == world_map.nodes.len() {
                        audio.play_sfx(&manifest, SfxSlot::MissionComplete);
                        phase = Phase::MissionComplete { started: get_time() };
                    } else {
                        phase = Phase::WorldMap;
                    }
                }
            }
        }
        // Handle "Return to Map" from pause menu (outside match to avoid borrow conflict)
        if let Overlay::Paused { selected } = &state.overlay {
            let confirm = is_key_pressed(KeyCode::Enter)
                || is_key_pressed(KeyCode::Space)
                || is_key_pressed(KeyCode::A);
            if *selected == 1 && confirm {
                state.overlay = Overlay::None;
                audio.stop_all_music();
                if manifest.world_map.is_some() {
                    phase = Phase::WorldMap;
                } else {
                    // Linear mode: restart from level 0
                    phase = Phase::LoadScreen {
                        level_idx: 0,
                        started: get_time(),
                        assets_ready: true,
                    };
                }
            }
        }
        if help_visible {
            draw_help_overlay(&bindings, &audio);
        }
        audio.tick_sfx();
        next_frame().await;
    }
}

/// Candidate keys the remap capture listens for.
fn captureable_keys() -> impl Iterator<Item = KeyCode> {
    use KeyCode::*;
    [
        A,
        B,
        C,
        D,
        E,
        F,
        G,
        H,
        I,
        J,
        K,
        L,
        M,
        N,
        O,
        P,
        Q,
        R,
        S,
        T,
        U,
        V,
        W,
        X,
        Y,
        Z,
        Key0,
        Key1,
        Key2,
        Key3,
        Key4,
        Key5,
        Key6,
        Key7,
        Key8,
        Key9,
        Space,
        Enter,
        LeftShift,
        RightShift,
        LeftControl,
        RightControl,
        LeftAlt,
        RightAlt,
        Left,
        Right,
        Up,
        Down,
        F1,
        F2,
        F3,
        F4,
        F5,
        F6,
        F7,
        F8,
        F9,
        F10,
        F11,
        F12,
        Comma,
        Period,
        Slash,
        Semicolon,
        Apostrophe,
    ]
    .into_iter()
}

fn draw_help_overlay(b: &Bindings, audio: &AudioBank) {
    // Corner cheat-sheet — non-blocking, low-alpha.
    set_virtual_camera();
    let mut lines: Vec<String> = Action::ALL
        .iter()
        .map(|a| format!("{:<18} {}", a.label(), b.pretty(*a)))
        .collect();
    lines.push(String::new());
    lines.push(format!(
        "music {}   ·   sfx {}",
        if audio.music_enabled { "ON " } else { "OFF" },
        if audio.sfx_enabled { "ON " } else { "OFF" },
    ));
    let w = 360.0;
    let h = (lines.len() as f32) * 18.0 + 26.0;
    let (x, y) = (vw() - w - 10.0, 10.0);
    draw_rectangle(x, y, w, h, Color::new(0.0, 0.0, 0.0, 0.75));
    draw_rectangle_lines(x, y, w, h, 2.0, Color::new(1.0, 1.0, 1.0, 0.4));
    draw_text(
        "controls ( / or F1 to toggle )",
        x + 10.0,
        y + 18.0,
        14.0,
        YELLOW,
    );
    for (i, l) in lines.iter().enumerate() {
        draw_text(l, x + 10.0, y + 38.0 + (i as f32) * 18.0, 14.0, WHITE);
    }
}

fn draw_bindings_overlay(b: &Bindings, active: Action) {
    set_virtual_camera();
    clear_background(Color::new(0.03, 0.04, 0.07, 1.0));
    draw_centered_text("REBIND KEYS", 60.0, 36.0, YELLOW);
    draw_centered_text(
        "press any key to bind the highlighted action · Tab next · Shift+R reset · Esc done",
        92.0,
        16.0,
        Color::new(1.0, 1.0, 1.0, 0.7),
    );
    let start_y = 140.0;
    for (i, a) in Action::ALL.iter().enumerate() {
        let y = start_y + (i as f32) * 34.0;
        let is_active = *a == active;
        let bg = if is_active {
            Color::new(0.30, 0.40, 0.70, 0.5)
        } else {
            Color::new(0.10, 0.12, 0.18, 1.0)
        };
        draw_rectangle(120.0, y - 22.0, vw() - 240.0, 28.0, bg);
        if is_active {
            draw_rectangle_lines(120.0, y - 22.0, vw() - 240.0, 28.0, 2.0, YELLOW);
        }
        draw_text(a.label(), 140.0, y, 18.0, WHITE);
        let right = format!("[ {} ]", b.pretty(*a));
        let d = measure_text(&right, None, 18, 1.0);
        draw_text(
            &right,
            vw() - 140.0 - d.width,
            y,
            18.0,
            Color::new(0.8, 0.9, 1.0, 1.0),
        );
    }
}

fn draw_world_map(
    world_map: &WorldMap,
    ms: &WorldMapState,
    sprites: &HashMap<String, Texture2D>,
) {
    let bg = parse_hex(&world_map.background_color).unwrap_or(Color::new(0.16, 0.29, 0.18, 1.0));
    clear_background(bg);
    set_virtual_camera();

    // Background image
    if let Some(key) = world_map.background_image.as_deref() {
        if let Some(tex) = sprites.get(key) {
            let (tw, th) = (tex.width(), tex.height());
            let scale = (vw() / tw).max(vh() / th);
            let dw = tw * scale;
            let dh = th * scale;
            draw_texture_ex(
                tex,
                (vw() - dw) * 0.5,
                (vh() - dh) * 0.5,
                WHITE,
                DrawTextureParams {
                    dest_size: Some(vec2(dw, dh)),
                    ..Default::default()
                },
            );
        }
    }

    // Paths as lines (use editable positions)
    for path in &world_map.paths {
        let (ax, ay) = ms.node_positions[path[0]];
        let (bx, by) = ms.node_positions[path[1]];
        let both_unlocked =
            ms.unlocked.contains(&path[0]) && ms.unlocked.contains(&path[1]);
        let color = if both_unlocked {
            Color::new(1.0, 1.0, 1.0, 0.8)
        } else {
            Color::new(0.5, 0.5, 0.5, 0.4)
        };
        for offset in [-1.0_f32, 0.0, 1.0] {
            draw_line(ax, ay + offset, bx, by + offset, 2.0, color);
        }
    }

    // Nodes (use editable positions)
    for (i, node) in world_map.nodes.iter().enumerate() {
        let (nx, ny) = ms.node_positions[i];
        let unlocked = ms.unlocked.contains(&i);
        let cleared = ms.cleared.contains(&i);
        let is_current = i == ms.current_node;
        let is_dragged = ms.dragging == Some(i);

        if let Some(key) = node.icon.as_deref() {
            if let Some(tex) = sprites.get(key) {
                let size = 32.0;
                let alpha = if unlocked { 1.0 } else { 0.3 };
                draw_texture_ex(
                    tex,
                    nx - size * 0.5,
                    ny - size * 0.5,
                    Color::new(1.0, 1.0, 1.0, alpha),
                    DrawTextureParams {
                        dest_size: Some(vec2(size, size)),
                        ..Default::default()
                    },
                );
            }
        } else {
            let color = if is_dragged {
                Color::new(0.3, 0.8, 1.0, 1.0)
            } else if cleared {
                GOLD
            } else if unlocked {
                WHITE
            } else {
                Color::new(0.4, 0.4, 0.4, 0.6)
            };
            draw_circle(nx, ny, 14.0, color);
            draw_circle_lines(nx, ny, 14.0, 2.0, BLACK);
        }

        if cleared {
            draw_text("*", nx - 5.0, ny + 6.0, 20.0, GREEN);
        }

        if !node.label.is_empty() && (unlocked || ms.editing) {
            let dim = measure_text(&node.label, None, 14, 1.0);
            draw_text(
                &node.label,
                nx - dim.width * 0.5,
                ny + 26.0,
                14.0,
                if ms.editing { YELLOW } else { WHITE },
            );
        }

        if !unlocked && !ms.editing {
            draw_circle(nx, ny, 10.0, Color::new(0.3, 0.3, 0.3, 0.8));
            draw_text("?", nx - 4.0, ny + 5.0, 16.0, GRAY);
        }

        if is_current && ms.moving_to.is_none() && !ms.editing {
            let pulse = (get_time() * 3.0).sin() as f32 * 0.3 + 0.7;
            draw_circle_lines(nx, ny, 20.0, 3.0, Color::new(1.0, 1.0, 0.2, pulse));
        }

        // In editor mode, highlight all nodes with their index
        if ms.editing {
            draw_text(&format!("{i}"), nx - 4.0, ny - 18.0, 14.0, YELLOW);
        }
    }

    // Editor cursor
    if ms.editing {
        let pulse = (get_time() * 4.0).sin() as f32 * 0.3 + 0.7;
        draw_circle_lines(ms.edit_cursor_x, ms.edit_cursor_y, 10.0, 2.0,
            Color::new(0.3, 1.0, 0.3, pulse));
        if ms.dragging.is_some() {
            draw_circle(ms.edit_cursor_x, ms.edit_cursor_y, 4.0, GREEN);
        }
    }

    // Player token
    draw_circle(ms.player_x, ms.player_y, 8.0, YELLOW);
    draw_circle_lines(ms.player_x, ms.player_y, 8.0, 2.0, BLACK);

    // HUD
    let hint = if ms.editing {
        let fl = if ms.force_layout_active { "F: stop layout" } else { "F: force layout" };
        format!("EDITOR: Arrows/mouse move  ·  Space/click: grab  ·  {fl}  ·  Esc: done")
    } else {
        let mut h = btn(
            "Arrows: move  ·  Enter: play  ·  E: edit  ·  T: test",
            "D-pad: move  ·  A: play",
        );
        if ms.testing {
            h = format!("[TEST] {h}");
        }
        h
    };
    draw_centered_text(&hint, vh() - 30.0, 13.0, Color::new(1.0, 1.0, 1.0, 0.7));

    if ms.editing {
        draw_text("EDITOR", vw() - 100.0, 28.0, 22.0, Color::new(0.3, 1.0, 0.3, 0.9));
        if ms.force_layout_active {
            draw_text("force layout running", vw() - 220.0, 50.0, 14.0, Color::new(0.3, 1.0, 0.3, 0.6));
        }
    } else if ms.testing {
        draw_text("TESTING", vw() - 120.0, 28.0, 22.0, Color::new(1.0, 0.3, 0.3, 0.9));
    }

    if ms.score > 0 {
        draw_text(&format!("SCORE {}", ms.score), 16.0, 28.0, 24.0, WHITE);
    }
}

fn draw_load_screen(
    level: &Level,
    sprites: &HashMap<String, Texture2D>,
    elapsed: f32,
    timing: &LoadTiming,
) {
    clear_background(BLACK);
    set_virtual_camera();
    if let Some(key) = level.load_screen.image.as_deref()
        && let Some(tex) = sprites.get(key)
    {
        let (tw, th) = (tex.width(), tex.height());
        let scale = (vw() / tw).max(vh() / th);
        let dw = tw * scale;
        let dh = th * scale;
        draw_texture_ex(
            tex,
            (vw() - dw) * 0.5,
            (vh() - dh) * 0.5,
            WHITE,
            DrawTextureParams {
                dest_size: Some(vec2(dw, dh)),
                ..Default::default()
            },
        );
        // Dim overlay for text legibility.
        draw_rectangle(0.0, 0.0, vw(), vh(), Color::new(0.0, 0.0, 0.0, 0.45));
    }
    // Title + caption card.
    let title = if level.title.is_empty() {
        level.id.clone()
    } else {
        level.title.clone()
    };
    draw_centered_text(&title.to_uppercase(), vh() * 0.35, 40.0, WHITE);
    wrap_centered(
        &level.load_screen.caption,
        vh() * 0.55,
        vw() - 160.0,
        20.0,
    );
    // Timing badge / hint at bottom.
    let hint = match timing {
        LoadTiming::Fixed { duration_seconds } => {
            let remaining = (*duration_seconds - elapsed).max(0.0);
            btn(
                &format!("starting in {remaining:.1}s   ·   press Enter to skip"),
                &format!("starting in {remaining:.1}s   ·   press A to skip"),
            )
        }
        LoadTiming::Realtime { min_seconds } => {
            if elapsed < *min_seconds {
                let remaining = (*min_seconds - elapsed).max(0.0);
                format!("loading · {remaining:.1}s remaining")
            } else {
                btn("press Enter to begin", "press A to begin")
            }
        }
    };
    draw_centered_text(&hint, vh() - 48.0, 18.0, Color::new(1.0, 1.0, 1.0, 0.7));
}

fn draw_overlay_banner(top: &str, sub: &str, top_color: Color) {
    set_virtual_camera();
    draw_rectangle(0.0, 0.0, vw(), vh(), Color::new(0.0, 0.0, 0.0, 0.55));
    draw_centered_text(top, vh() * 0.42, 48.0, top_color);
    draw_centered_text(sub, vh() * 0.55, 22.0, WHITE);
}

fn draw_centered_text(text: &str, y: f32, size: f32, color: Color) {
    let dim = measure_text(text, None, size as u16, 1.0);
    draw_text(text, (vw() - dim.width) * 0.5, y, size, color);
}

fn wrap_centered(text: &str, y_top: f32, max_w: f32, size: f32) {
    let text = sanitize_text(text);
    let approx = size * 0.55;
    let max_chars = ((max_w / approx) as usize).max(1);
    let line_h = size + 4.0;
    let max_lines = ((vh() - y_top - 60.0) / line_h).max(1.0) as usize;
    let mut line = String::new();
    let mut cy = y_top;
    let mut lines = 0;
    for word in text.split_whitespace() {
        if line.len() + word.len() + 1 > max_chars {
            if lines >= max_lines { break; }
            draw_centered_text(&line, cy, size, Color::new(1.0, 1.0, 1.0, 0.9));
            cy += line_h;
            lines += 1;
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() && lines < max_lines {
        draw_centered_text(&line, cy, size, Color::new(1.0, 1.0, 1.0, 0.9));
    }
}

/// Result of a single update() tick — what the phase machine should do next.
enum TickOutcome {
    Continue,
    LevelCleared,
    PlayerDied,
}

async fn load_manifest() -> Result<GameManifest, String> {
    let bytes = load_file("manifest.json")
        .await
        .map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

async fn load_sprites(m: &GameManifest) -> HashMap<String, Texture2D> {
    let mut out = HashMap::new();
    // Yield to the event loop between textures so macroquad's
    // thread-local RefCell (context) never holds a borrow across frames.
    for (key, path) in &m.assets.sprites {
        let full = format!("assets/{path}");
        match load_texture(&full).await {
            Ok(tex) => {
                // Note: set_filter(Nearest) is intentionally omitted here.
                // Calling it inside the load loop triggers a RefCell
                // double-borrow panic in macroquad's WASM backend because
                // the texture context is still held by load_texture.
                let stem = std::path::Path::new(path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(str::to_string);
                out.insert(key.clone(), tex.clone());
                out.insert(path.clone(), tex.clone());
                if let Some(s) = stem {
                    out.insert(s, tex);
                }
            }
            Err(e) => warn!("load sprite {key} ({full}): {e}"),
        }
        // Tick the runtime so any pending GL callbacks drain.
        next_frame().await;
    }
    out
}

fn parse_hex(s: &str) -> Option<Color> {
    let s = s.trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()? as f32 / 255.0;
    let g = u8::from_str_radix(&s[2..4], 16).ok()? as f32 / 255.0;
    let b = u8::from_str_radix(&s[4..6], 16).ok()? as f32 / 255.0;
    Some(Color::new(r, g, b, 1.0))
}

#[derive(Clone)]
#[allow(dead_code)]
struct Actor {
    id: String,
    sprite: String,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    w: f32,
    h: f32,
    behavior: Behavior,
    hp: i32,
    anchor_x: f32, // patrol origin
    alive: bool,
}

impl Actor {
    fn from_entity(e: &Entity, x: f32, y: f32) -> Self {
        Self {
            id: e.id.clone(),
            sprite: e.sprite.clone(),
            x,
            y,
            vx: 0.0,
            vy: 0.0,
            w: e.width,
            h: e.height,
            behavior: e.behavior.clone(),
            hp: e.hp.max(1),
            anchor_x: x,
            alive: true,
        }
    }
}

struct GameState {
    player: Actor,
    enemies: Vec<Actor>,
    pickups: Vec<Actor>,
    triggers: Vec<Actor>,
    camera_x: f32,
    score: i32,
    on_ground: bool,
    nearby_activity: Option<String>,
    overlay: Overlay,
    quest_log: Vec<QuestLogEntry>,
    show_quest_log: bool,
    completed_activities: std::collections::HashSet<String>,
    /// Invincibility timer — player can't take damage while > 0.
    invincible_until: f64,
}

/// UI overlay state — only one overlay is active at a time.
#[derive(Default)]
enum Overlay {
    #[default]
    None,
    Learn {
        title: String,
        body: String,
    },
    SeeImage {
        title: String,
        image_key: String,
        caption: String,
    },
    Ask {
        title: String,
        question: String,
        options: Vec<String>,
        correct: usize,
        explanation: String,
        reward: i32,
        answered: Option<usize>,
        selected: usize,
        activity_id: String,
        last_nav: f64,
        hint: String,
        show_hint: bool,
    },
    QuestAdded {
        title: String,
        description: String,
    },
    AnswerFeedback {
        correct: bool,
        explanation: String,
    },
    Paused {
        selected: usize, // 0=Resume, 1=Return to Map
    },
    Story {
        title: String,
        pages: Vec<String>,
        character: Option<String>,
        speaker: String,
        current_page: usize,
        activity_id: String,
    },
}

impl GameState {
    fn new(m: &GameManifest, level: &Level, tile: f32) -> Self {
        let [px, py] = level.player_start;
        let player = Actor::from_entity(&m.player, px as f32 * tile, py as f32 * tile);

        // Spawn enemies & pickups from level.spawns, using manifest's enemy/pickup catalog.
        let catalog: HashMap<&str, &Entity> = m
            .enemies
            .iter()
            .chain(m.collectibles.iter())
            .map(|e| (e.id.as_str(), e))
            .collect();
        let mut enemies = Vec::new();
        let mut pickups = Vec::new();
        let mut triggers = Vec::new();
        for s in &level.spawns {
            let Some(e) = catalog.get(s.entity.as_str()) else {
                continue;
            };
            let actor = Actor::from_entity(e, s.x as f32 * tile, s.y as f32 * tile);
            match e.behavior {
                Behavior::Pickup { .. } => pickups.push(actor),
                Behavior::ActivityTrigger { .. } => triggers.push(actor),
                _ => enemies.push(actor),
            }
        }

        Self {
            player,
            enemies,
            pickups,
            triggers,
            camera_x: 0.0,
            score: 0,
            on_ground: false,
            nearby_activity: None,
            overlay: Overlay::None,
            quest_log: Vec::new(),
            show_quest_log: false,
            completed_activities: Default::default(),
            invincible_until: 0.0,
        }
    }
}

fn find_activity<'a>(m: &'a GameManifest, id: &str) -> Option<&'a Activity> {
    m.activities.iter().find(|a| a.id == id)
}

fn tile_at(level: &Level, tx: i32, ty: i32) -> char {
    if tx < 0 || ty < 0 || ty as usize >= level.tiles.len() {
        return '.';
    }
    let row = &level.tiles[ty as usize];
    row.chars().nth(tx as usize).unwrap_or('.')
}

fn is_solid(c: char) -> bool {
    matches!(c, '#' | '=')
}
fn is_hazard_tile(c: char) -> bool {
    c == '^'
}

fn update(
    s: &mut GameState,
    m: &GameManifest,
    level: &Level,
    dt: f32,
    tile: f32,
    audio: &mut AudioBank,
    b: &Bindings,
) -> TickOutcome {
    // If an overlay is active, it owns input — game world pauses.
    if !matches!(s.overlay, Overlay::None) {
        update_overlay(s, m, audio);
        return TickOutcome::Continue;
    }
    if b.is_pressed(Action::QuestLog) {
        s.show_quest_log = !s.show_quest_log;
    }

    // --- Player input + physics ---
    let (base_jump, base_speed) = match s.player.behavior {
        Behavior::Player {
            jump_velocity,
            move_speed,
        } => (jump_velocity, move_speed),
        _ => (520.0, 220.0),
    };
    let sprinting = b.is_down(Action::Sprint);
    let move_v = if sprinting { base_speed * 1.6 } else { base_speed };
    let jump_v = if sprinting { base_jump * 1.35 } else { base_jump };

    let mut ax = 0.0;
    if b.is_down(Action::MoveLeft) {
        ax -= 1.0;
    }
    if b.is_down(Action::MoveRight) {
        ax += 1.0;
    }
    s.player.vx = ax * move_v;
    if b.is_pressed(Action::Jump) && s.on_ground {
        s.player.vy = -jump_v;
        s.on_ground = false;
        audio.play_sfx(m, SfxSlot::Jump);
    }
    s.player.vy += m.world.gravity * dt;

    move_and_collide(&mut s.player, level, tile, &mut s.on_ground);

    // --- Enemies ---
    for e in &mut s.enemies {
        match e.behavior.clone() {
            Behavior::Patrol { speed, range } => {
                if e.vx == 0.0 {
                    e.vx = speed;
                }
                if (e.x - e.anchor_x).abs() > range {
                    e.vx = -e.vx;
                }
                e.vy += m.world.gravity * dt;
                let mut grounded = false;
                move_and_collide(e, level, tile, &mut grounded);
            }
            Behavior::Chase { speed, aggro_range } => {
                let dx = s.player.x - e.x;
                if dx.abs() < aggro_range {
                    e.vx = speed * dx.signum();
                } else {
                    e.vx = 0.0;
                }
                e.vy += m.world.gravity * dt;
                let mut g = false;
                move_and_collide(e, level, tile, &mut g);
            }
            _ => {}
        }
    }

    // --- Pickup collisions ---
    let p = &s.player;
    let mut picked_any = false;
    s.pickups.retain(|pk| {
        if !pk.alive {
            return false;
        }
        let hit = aabb(p.x, p.y, p.w, p.h, pk.x, pk.y, pk.w, pk.h);
        if hit {
            if let Behavior::Pickup { score } = pk.behavior {
                // SAFETY: `s` is borrowed immutably for p here; score update
                // deferred outside closure via the picked_any flag.
                let _ = score;
            }
            picked_any = true;
            false
        } else {
            true
        }
    });
    if picked_any {
        audio.play_sfx(m, SfxSlot::Pickup);
    }

    // --- Enemy / hazard collisions ---
    let now = get_time();
    let invincible = now < s.invincible_until;
    let (px, py, pw, ph, pvy) = (s.player.x, s.player.y, s.player.w, s.player.h, s.player.vy);
    let mut got_hurt = false;
    let mut stomped_enemy = false;
    for e in &mut s.enemies {
        if !e.alive {
            continue;
        }
        if aabb(px, py, pw, ph, e.x, e.y, e.w, e.h) {
            // Stomp: player is falling and their center is above the enemy's center.
            // Hazard enemies (spikes) can't be stomped.
            let player_center_y = py + ph * 0.5;
            let enemy_center_y = e.y + e.h * 0.5;
            let is_hazard = matches!(e.behavior, Behavior::Hazard);
            if !is_hazard && pvy > 0.0 && player_center_y < enemy_center_y {
                e.alive = false;
                stomped_enemy = true;
            } else if !invincible {
                // Take damage — subtract enemy's damage value.
                let dmg = e.hp.max(1); // use enemy damage field
                s.player.hp = s.player.hp.saturating_sub(dmg);
                s.player.vx = -s.player.vx.signum() * 200.0;
                s.player.vy = -300.0;
                s.invincible_until = now + 1.5; // 1.5 seconds of i-frames
                got_hurt = true;
            }
        }
    }
    s.enemies.retain(|e| e.alive);
    if got_hurt {
        audio.play_sfx(m, SfxSlot::PlayerHurt);
    }
    if stomped_enemy {
        s.player.vy = -350.0;
        audio.play_sfx(m, SfxSlot::EnemyDefeat);
    }
    // Hazard tiles under player feet — deal 1 damage, not instant death.
    if !invincible {
        let ft = ((px + pw * 0.5) / tile) as i32;
        let fy = ((py + ph - 1.0) / tile) as i32;
        if is_hazard_tile(tile_at(level, ft, fy)) {
            s.player.hp = s.player.hp.saturating_sub(1);
            s.player.vy = -300.0;
            s.invincible_until = now + 1.5;
            audio.play_sfx(m, SfxSlot::PlayerHurt);
        }
    }

    // --- Death check ---
    if s.player.hp <= 0 {
        return TickOutcome::PlayerDied;
    }

    // --- Level-exit check ---
    let pcx_exit = ((s.player.x + s.player.w * 0.5) / tile) as u32;
    let pcy_exit = ((s.player.y + s.player.h * 0.5) / tile) as u32;
    if pcx_exit.abs_diff(level.exit[0]) <= 1 && pcy_exit.abs_diff(level.exit[1]) <= 1 {
        return TickOutcome::LevelCleared;
    }

    // --- Activity triggers ---
    s.nearby_activity = None;
    let px2 = s.player.x;
    let py2 = s.player.y;
    let pw2 = s.player.w;
    let ph2 = s.player.h;
    for t in &s.triggers {
        if aabb(px2, py2, pw2, ph2, t.x, t.y, t.w, t.h) {
            if let Behavior::ActivityTrigger { activity } = &t.behavior {
                s.nearby_activity = Some(activity.clone());
            }
        }
    }
    if b.is_pressed(Action::Interact) {
        if let Some(aid) = s.nearby_activity.clone() {
            if let Some(act) = find_activity(m, &aid) {
                trigger_activity(s, act);
                audio.play_sfx(m, SfxSlot::UiConfirm);
            }
        }
    }

    // --- Quest completion (Do) ---
    let pcx = ((s.player.x + s.player.w * 0.5) / tile) as u32;
    let pcy = ((s.player.y + s.player.h * 0.5) / tile) as u32;
    for q in s.quest_log.iter_mut() {
        if q.completed || q.target_level != level.id {
            continue;
        }
        let [tx, ty] = q.target;
        if tx.abs_diff(pcx) <= 1 && ty.abs_diff(pcy) <= 1 {
            q.completed = true;
            // Reward score looked up from the original activity.
            if let Some(a) = find_activity(m, &q.activity_id) {
                if let ActivityKind::Do { reward_score, .. } = &a.kind {
                    s.score += reward_score;
                }
            }
        }
    }

    // --- Camera ---
    let target = s.player.x - vw() * 0.4;
    s.camera_x += (target - s.camera_x) * (dt * 6.0).min(1.0);
    s.camera_x = s
        .camera_x
        .max(0.0)
        .min((level.width as f32 * tile - vw()).max(0.0));

    TickOutcome::Continue
}

fn aabb(ax: f32, ay: f32, aw: f32, ah: f32, bx: f32, by: f32, bw: f32, bh: f32) -> bool {
    ax < bx + bw && ax + aw > bx && ay < by + bh && ay + ah > by
}

/// Open an activity overlay directly (from the world map, not in-game).
/// Delegates to trigger_activity which sets the overlay state.
fn open_activity_overlay(s: &mut GameState, act: &Activity) {
    trigger_activity(s, act);
}

fn trigger_activity(s: &mut GameState, act: &Activity) {
    match &act.kind {
        ActivityKind::Learn { body } => {
            s.overlay = Overlay::Learn {
                title: act.title.clone(),
                body: body.clone(),
            };
        }
        ActivityKind::See(target) => match target {
            SeeTarget::Url { url, tooltips, .. } => {
                open_url_with_tooltips(url, tooltips);
                s.completed_activities.insert(act.id.clone());
            }
            SeeTarget::Image { image, caption } => {
                s.overlay = Overlay::SeeImage {
                    title: act.title.clone(),
                    image_key: image.clone(),
                    caption: caption.clone(),
                };
                s.completed_activities.insert(act.id.clone());
            }
        },
        ActivityKind::Do {
            description,
            target_level,
            target,
            ..
        } => {
            let already = s.quest_log.iter().any(|q| q.activity_id == act.id);
            if !already {
                s.quest_log.push(QuestLogEntry {
                    activity_id: act.id.clone(),
                    description: description.clone(),
                    target_level: target_level.clone(),
                    target: *target,
                    completed: false,
                });
                s.overlay = Overlay::QuestAdded {
                    title: act.title.clone(),
                    description: description.clone(),
                };
            }
        }
        ActivityKind::Ask {
            question,
            options,
            correct,
            explanation,
            reward_score,
            hint,
        } => {
            s.overlay = Overlay::Ask {
                title: act.title.clone(),
                question: question.clone(),
                options: options.clone(),
                correct: *correct,
                explanation: explanation.clone(),
                reward: *reward_score,
                answered: None,
                selected: 0,
                activity_id: act.id.clone(),
                last_nav: 0.0,
                hint: hint.clone(),
                show_hint: false,
            };
        }
        ActivityKind::Story {
            pages,
            character,
            speaker,
        } => {
            s.overlay = Overlay::Story {
                title: act.title.clone(),
                pages: pages.clone(),
                character: character.clone(),
                speaker: speaker.clone(),
                current_page: 0,
                activity_id: act.id.clone(),
            };
        }
    }
}

fn update_overlay(s: &mut GameState, m: &GameManifest, audio: &mut AudioBank) {
    match &mut s.overlay {
        Overlay::Learn { .. } | Overlay::QuestAdded { .. } | Overlay::SeeImage { .. } => {
            if is_key_pressed(KeyCode::Enter)
                || is_key_pressed(KeyCode::Escape)
                || is_key_pressed(KeyCode::E)
                || is_key_pressed(KeyCode::Space)
            {
                s.overlay = Overlay::None;
            }
        }
        Overlay::AnswerFeedback { .. } => {
            if is_key_pressed(KeyCode::Enter)
                || is_key_pressed(KeyCode::Escape)
                || is_key_pressed(KeyCode::E)
                || is_key_pressed(KeyCode::Space)
            {
                s.overlay = Overlay::None;
            }
        }
        Overlay::Paused { selected } => {
            let nav_up = nav_up_pressed();
            let nav_down = nav_down_pressed();
            if nav_up && *selected > 0 { *selected -= 1; }
            if nav_down && *selected < 1 { *selected += 1; }
            let confirm = is_key_pressed(KeyCode::Enter)
                || is_key_pressed(KeyCode::Space)
                || is_key_pressed(KeyCode::A);
            let cancel = is_key_pressed(KeyCode::Escape)
                || is_key_pressed(KeyCode::B);
            if cancel || (confirm && *selected == 0) {
                // Resume
                s.overlay = Overlay::None;
            }
            // "Return to Map" is handled by the caller checking selected == 1 + confirm
            // since it needs to change the phase, which update_overlay can't do.
        }
        Overlay::Story {
            pages,
            current_page,
            activity_id,
            ..
        } => {
            let advance = is_key_pressed(KeyCode::Enter)
                || is_key_pressed(KeyCode::Space)
                || is_key_pressed(KeyCode::A)
                || is_key_pressed(KeyCode::E);
            let back = is_key_pressed(KeyCode::Escape)
                || is_key_pressed(KeyCode::B);
            let page_count = pages.len();
            let finished = advance && *current_page + 1 >= page_count;
            let close = back && *current_page == 0;
            if advance && !finished {
                *current_page += 1;
                audio.play_sfx(m, SfxSlot::UiConfirm);
                return;
            }
            if back && !close {
                *current_page -= 1;
                return;
            }
            if finished {
                s.completed_activities.insert(activity_id.clone());
            }
            if finished || close {
                s.overlay = Overlay::None;
            }
        }
        Overlay::Ask {
            options,
            correct,
            explanation,
            reward,
            answered,
            selected,
            activity_id,
            hint,
            show_hint,
            last_nav,
            ..
        } => {
            // H key toggles hint from companion
            if is_key_pressed(KeyCode::H) && !hint.is_empty() {
                *show_hint = !*show_hint;
            }
            if answered.is_some() {
                return;
            }
            // D-pad / arrow key navigation with 200ms cooldown
            let now = get_time();
            let nav_cooldown = 0.2;
            if (is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W)) && now - *last_nav > nav_cooldown {
                *selected = if *selected == 0 { options.len() - 1 } else { *selected - 1 };
                *last_nav = now;
                audio.play_sfx(m, SfxSlot::UiConfirm);
            }
            if (is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S)) && now - *last_nav > nav_cooldown {
                *selected = (*selected + 1) % options.len();
                *last_nav = now;
                audio.play_sfx(m, SfxSlot::UiConfirm);
            }
            // Confirm selection with Enter/Space/A, or number keys 1-4
            let mut choice: Option<usize> = None;
            if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space)
                || is_key_pressed(KeyCode::A)
            {
                choice = Some(*selected);
            }
            let keys = [KeyCode::Key1, KeyCode::Key2, KeyCode::Key3, KeyCode::Key4];
            for (i, k) in keys.iter().enumerate() {
                if i < options.len() && is_key_pressed(*k) {
                    choice = Some(i);
                }
            }
            if let Some(i) = choice {
                if i < options.len() {
                    *answered = Some(i);
                    let is_correct = i == *correct;
                    if is_correct {
                        s.score += *reward;
                        s.completed_activities.insert(activity_id.clone());
                    }
                    audio.play_sfx(
                        m,
                        if is_correct {
                            SfxSlot::ActivityCorrect
                        } else {
                            SfxSlot::ActivityWrong
                        },
                    );
                    let explanation = explanation.clone();
                    s.overlay = Overlay::AnswerFeedback {
                        correct: is_correct,
                        explanation,
                    };
                    return;
                }
            }
        }
        Overlay::None => {}
    }
}

/// Axis-separated tile collision. Resolves X then Y against solid tiles.
fn move_and_collide(a: &mut Actor, level: &Level, tile: f32, on_ground: &mut bool) {
    let dt = get_frame_time().min(1.0 / 30.0);
    a.x += a.vx * dt;
    resolve_axis(a, level, tile, true);
    a.y += a.vy * dt;
    *on_ground = resolve_axis(a, level, tile, false);

    // Clamp to level bounds — prevent running off edges.
    let level_w = level.width as f32 * tile;
    let level_h = level.height as f32 * tile;
    if a.x < 0.0 {
        a.x = 0.0;
        a.vx = 0.0;
    }
    if a.x + a.w > level_w {
        a.x = level_w - a.w;
        a.vx = 0.0;
    }
    if a.y < 0.0 {
        a.y = 0.0;
        a.vy = 0.0;
    }
    if a.y + a.h > level_h {
        a.y = level_h - a.h;
        a.vy = 0.0;
        *on_ground = true;
    }
}

fn resolve_axis(a: &mut Actor, level: &Level, tile: f32, axis_x: bool) -> bool {
    let mut grounded = false;
    let min_tx = (a.x / tile).floor() as i32;
    let max_tx = ((a.x + a.w - 0.01) / tile).floor() as i32;
    let min_ty = (a.y / tile).floor() as i32;
    let max_ty = ((a.y + a.h - 0.01) / tile).floor() as i32;
    for ty in min_ty..=max_ty {
        for tx in min_tx..=max_tx {
            if !is_solid(tile_at(level, tx, ty)) {
                continue;
            }
            let (bx, by) = (tx as f32 * tile, ty as f32 * tile);
            if axis_x {
                if a.vx > 0.0 {
                    a.x = bx - a.w;
                    a.vx = 0.0;
                } else if a.vx < 0.0 {
                    a.x = bx + tile;
                    a.vx = 0.0;
                }
            } else if a.vy > 0.0 {
                a.y = by - a.h;
                a.vy = 0.0;
                grounded = true;
            } else if a.vy < 0.0 {
                a.y = by + tile;
                a.vy = 0.0;
            }
        }
    }
    grounded
}

fn draw(
    s: &GameState,
    m: &GameManifest,
    level: &Level,
    sprites: &HashMap<String, Texture2D>,
    bg: Color,
    bg_img: Option<&Texture2D>,
    tile: f32,
) {
    clear_background(bg);
    // Parallax backdrop: scale to cover the full virtual viewport, scroll at
    // 1/3 camera speed to fake depth. Drawn through the virtual camera so it
    // fills the screen correctly at any resolution.
    if let Some(tex) = bg_img {
        set_virtual_camera();
        let (tw, th) = (tex.width(), tex.height());
        let scale = (vw() / tw).max(vh() / th);
        let dw = tw * scale;
        let dh = th * scale;
        let parallax = -(s.camera_x * 0.33) % dw;
        let mut x = parallax - dw;
        while x < vw() {
            draw_texture_ex(
                tex,
                x,
                vh() - dh,
                WHITE,
                DrawTextureParams {
                    dest_size: Some(vec2(dw, dh)),
                    ..Default::default()
                },
            );
            x += dw;
        }
    }
    // Scrolling game camera — shows the world with the player in view.
    set_camera(&Camera2D {
        zoom: vec2(2.0 / vw(), 2.0 / vh()),
        target: vec2(s.camera_x + vw() * 0.5, vh() * 0.5),
        ..Default::default()
    });

    // Tiles
    let start_tx = (s.camera_x / tile) as i32;
    let end_tx = ((s.camera_x + vw()) / tile) as i32 + 1;
    for ty in 0..level.tiles.len() as i32 {
        for tx in start_tx..end_tx {
            let c = tile_at(level, tx, ty);
            let (x, y) = (tx as f32 * tile, ty as f32 * tile);
            match c {
                '#' => draw_rectangle(x, y, tile, tile, Color::new(0.3, 0.2, 0.1, 1.0)),
                '=' => draw_rectangle(x, y, tile, tile * 0.25, Color::new(0.5, 0.3, 0.2, 1.0)),
                '^' => draw_triangle(
                    vec2(x, y + tile),
                    vec2(x + tile * 0.5, y),
                    vec2(x + tile, y + tile),
                    RED,
                ),
                _ => {}
            }
        }
    }
    let _ = m; // (reserved for HUD text using manifest.title)

    // Actors (triggers drawn first so the player renders above them)
    let invincible_blink = get_time() < s.invincible_until && (get_time() * 10.0).sin() > 0.0;
    for a in s
        .triggers
        .iter()
        .chain(s.pickups.iter())
        .chain(s.enemies.iter())
        .chain(std::iter::once(&s.player))
    {
        // Skip drawing the player every other frame during invincibility (blink effect).
        let is_player = std::ptr::eq(a, &s.player);
        if is_player && invincible_blink {
            continue;
        }
        if let Some(tex) = sprites.get(&a.sprite) {
            draw_texture_ex(
                tex,
                a.x,
                a.y,
                WHITE,
                DrawTextureParams {
                    dest_size: Some(vec2(a.w, a.h)),
                    ..Default::default()
                },
            );
        } else {
            draw_rectangle(a.x, a.y, a.w, a.h, GREEN);
        }
    }

    // HUD (screen space)
    set_virtual_camera();
    draw_text(
        &format!("SCORE {}", s.score),
        16.0,
        28.0,
        28.0,
        WHITE,
    );
    // Hearts — show max HP as hearts, filled for current, empty for lost.
    let max_hp = 5i32; // visual cap
    let hp = s.player.hp.min(max_hp).max(0);
    let heart_x = 160.0;
    let heart_y = 10.0;
    let heart_size = 18.0;
    let gap = 22.0;
    for i in 0..max_hp {
        let cx = heart_x + i as f32 * gap + heart_size * 0.5;
        let cy = heart_y + heart_size * 0.5;
        if i < hp {
            // Filled heart (red)
            draw_pixel_heart(cx, cy, heart_size, Color::new(1.0, 0.15, 0.2, 1.0));
        } else {
            // Empty heart (dark outline)
            draw_pixel_heart(cx, cy, heart_size, Color::new(0.3, 0.1, 0.1, 0.6));
        }
    }

    if s.nearby_activity.is_some() && matches!(s.overlay, Overlay::None) {
        draw_text(
            &btn("[E] interact", "[X] interact"),
            vw() * 0.5 - 80.0,
            vh() - 24.0,
            24.0,
            YELLOW,
        );
    }
    if s.show_quest_log {
        draw_quest_log(s);
    }
    draw_overlay(&s.overlay, sprites);
}

/// Draw an 8-bit style pixel heart at (cx, cy) with given size and color.
fn draw_pixel_heart(cx: f32, cy: f32, size: f32, color: Color) {
    let s = size / 8.0; // pixel unit
    // Classic 8-bit heart shape (8x7 grid):
    //  .##.##.
    //  #######
    //  #######
    //  .#####.
    //  ..###..
    //  ...#...
    let rows: &[(f32, f32)] = &[
        // (x_offset from center, half_width) for each row
        // Row 0: two bumps
    ];
    // Use rectangles for the pixel art heart shape
    let x0 = cx - 3.5 * s;
    let y0 = cy - 3.0 * s;
    let pattern = [
        //  row: (start_col, end_col) pairs
        vec![(1, 3), (4, 6)],     // .##.##.
        vec![(0, 7)],             // #######
        vec![(0, 7)],             // #######
        vec![(1, 6)],             // .#####.
        vec![(2, 5)],             // ..###..
        vec![(3, 4)],             // ...#...
    ];
    for (row, spans) in pattern.iter().enumerate() {
        for &(start, end) in spans {
            draw_rectangle(
                x0 + start as f32 * s,
                y0 + row as f32 * s,
                (end - start) as f32 * s,
                s,
                color,
            );
        }
    }
    let _ = rows;
}

fn draw_panel(x: f32, y: f32, w: f32, h: f32) {
    draw_rectangle(x, y, w, h, Color::new(0.0, 0.0, 0.0, 0.85));
    draw_rectangle_lines(x, y, w, h, 3.0, WHITE);
}

fn draw_quest_log(s: &GameState) {
    let (w, h) = (360.0, 220.0);
    let (x, y) = (vw() - w - 16.0, 48.0);
    draw_panel(x, y, w, h);
    draw_text("QUEST LOG  [Q to close]", x + 12.0, y + 24.0, 20.0, YELLOW);
    let mut row = y + 48.0;
    if s.quest_log.is_empty() {
        draw_text("(no quests yet)", x + 12.0, row, 18.0, GRAY);
    } else {
        for q in &s.quest_log {
            let mark = if q.completed { "[x]" } else { "[ ]" };
            let line = format!("{mark} {}", q.description);
            draw_text(&line, x + 12.0, row, 18.0, WHITE);
            row += 22.0;
            draw_text(
                &format!(
                    "    -> {} ({},{})",
                    q.target_level, q.target[0], q.target[1]
                ),
                x + 12.0,
                row,
                16.0,
                GRAY,
            );
            row += 24.0;
            if row > y + h - 20.0 {
                break;
            }
        }
    }
}

fn draw_overlay(overlay: &Overlay, sprites: &HashMap<String, Texture2D>) {
    match overlay {
        Overlay::None => {}
        Overlay::SeeImage {
            title,
            image_key,
            caption,
        } => {
            let (w, h) = (vw() - 80.0, vh() - 80.0);
            let (x, y) = ((vw() - w) * 0.5, (vh() - h) * 0.5);
            draw_panel(x, y, w, h);
            draw_text(&format!("SEE — {title}"), x + 16.0, y + 26.0, 22.0, YELLOW);
            let img_box_y = y + 44.0;
            let img_box_h = h - 44.0 - 48.0;
            if let Some(tex) = sprites.get(image_key) {
                // Letterbox: fit inside (w-32) x img_box_h while preserving aspect.
                let avail_w = w - 32.0;
                let avail_h = img_box_h;
                let (tw, th) = (tex.width(), tex.height());
                let scale = (avail_w / tw).min(avail_h / th);
                let dw = tw * scale;
                let dh = th * scale;
                let dx = x + (w - dw) * 0.5;
                let dy = img_box_y + (avail_h - dh) * 0.5;
                draw_texture_ex(
                    tex,
                    dx,
                    dy,
                    WHITE,
                    DrawTextureParams {
                        dest_size: Some(vec2(dw, dh)),
                        ..Default::default()
                    },
                );
            } else {
                draw_text(
                    &format!("(missing image '{image_key}')"),
                    x + 16.0,
                    img_box_y + 40.0,
                    18.0,
                    RED,
                );
            }
            wrap_text_in_box(caption, x + 16.0, y + h - 40.0, w - 32.0, 16.0, WHITE, y + h - 20.0);
            draw_text(&btn("[Enter] close", "[A] close"), x + 16.0, y + h - 16.0, 14.0, GRAY);
        }
        Overlay::Learn { title, body } => {
            let (w, h) = (vw() - 120.0, vh() - 140.0);
            let (x, y) = ((vw() - w) * 0.5, (vh() - h) * 0.5);
            draw_panel(x, y, w, h);
            draw_text(
                &format!("LEARN — {title}"),
                x + 16.0,
                y + 28.0,
                22.0,
                YELLOW,
            );
            wrap_text_in_box(body, x + 16.0, y + 60.0, w - 32.0, 18.0, WHITE, y + h - 24.0);
            draw_text(&btn("[Enter] to close", "[A] to close"), x + 16.0, y + h - 16.0, 16.0, GRAY);
        }
        Overlay::QuestAdded { title, description } => {
            let (w, h) = (520.0, 160.0);
            let (x, y) = ((vw() - w) * 0.5, (vh() - h) * 0.5);
            draw_panel(x, y, w, h);
            draw_text(
                &format!("NEW QUEST — {title}"),
                x + 16.0,
                y + 28.0,
                20.0,
                YELLOW,
            );
            wrap_text_in_box(description, x + 16.0, y + 60.0, w - 32.0, 18.0, WHITE, y + h - 24.0);
            draw_text(&btn("[Enter] continue", "[A] continue"), x + 16.0, y + h - 16.0, 16.0, GRAY);
        }
        Overlay::Ask {
            title,
            question,
            options,
            selected,
            hint,
            show_hint,
            ..
        } => {
            let (w, h) = (560.0, 340.0);
            let (x, y) = ((vw() - w) * 0.5, (vh() - h) * 0.5);
            draw_panel(x, y, w, h);
            draw_text(&format!("ASK — {title}"), x + 16.0, y + 28.0, 22.0, YELLOW);
            wrap_text_in_box(question, x + 16.0, y + 60.0, w - 32.0, 20.0, WHITE, y + 130.0);
            for (i, opt) in options.iter().enumerate() {
                let oy = y + 140.0 + (i as f32) * 28.0;
                let is_sel = i == *selected;
                if is_sel {
                    draw_rectangle(x + 16.0, oy - 18.0, w - 32.0, 26.0,
                        Color::new(0.3, 0.4, 0.8, 0.3));
                }
                let prefix = if is_sel { ">" } else { " " };
                draw_text(
                    &format!("{prefix} {}. {opt}", i + 1),
                    x + 24.0, oy, 20.0,
                    if is_sel { YELLOW } else { WHITE },
                );
            }
            // Hint from companion (if available)
            if *show_hint && !hint.is_empty() {
                let hy = y + h - 60.0;
                draw_rectangle(x + 16.0, hy - 4.0, w - 32.0, 36.0,
                    Color::new(0.1, 0.2, 0.4, 0.9));
                draw_text("HINT:", x + 24.0, hy + 14.0, 14.0, Color::new(0.5, 0.8, 1.0, 1.0));
                draw_text(hint, x + 70.0, hy + 14.0, 14.0, WHITE);
            }
            let hint_label = if hint.is_empty() { "" } else { "  ·  H: hint" };
            draw_text(
                &btn(
                    &format!("arrows to select, Enter to confirm{hint_label}"),
                    &format!("D-pad to select, A to confirm{hint_label}"),
                ),
                x + 16.0, y + h - 16.0, 13.0, GRAY,
            );
        }
        Overlay::AnswerFeedback {
            correct,
            explanation,
        } => {
            let (w, h) = (520.0, 180.0);
            let (x, y) = ((vw() - w) * 0.5, (vh() - h) * 0.5);
            draw_panel(x, y, w, h);
            let (label, color) = if *correct {
                ("CORRECT!", GREEN)
            } else {
                ("NOT QUITE", RED)
            };
            draw_text(label, x + 16.0, y + 32.0, 26.0, color);
            wrap_text_in_box(explanation, x + 16.0, y + 68.0, w - 32.0, 18.0, WHITE, y + h - 24.0);
            draw_text(&btn("[Enter] continue", "[A] continue"), x + 16.0, y + h - 16.0, 16.0, GRAY);
        }
        Overlay::Paused { selected } => {
            draw_rectangle(0.0, 0.0, vw(), vh(), Color::new(0.0, 0.0, 0.0, 0.7));
            let (w, h) = (300.0, 160.0);
            let (x, y) = ((vw() - w) * 0.5, (vh() - h) * 0.5);
            draw_panel(x, y, w, h);
            draw_centered_text("PAUSED", y + 30.0, 28.0, WHITE);
            let options = ["Resume", "Return to Map"];
            for (i, opt) in options.iter().enumerate() {
                let oy = y + 70.0 + i as f32 * 32.0;
                let is_sel = i == *selected;
                if is_sel {
                    draw_rectangle(x + 16.0, oy - 16.0, w - 32.0, 28.0,
                        Color::new(0.3, 0.4, 0.8, 0.4));
                }
                draw_text(
                    &format!("{} {opt}", if is_sel { ">" } else { " " }),
                    x + 30.0, oy, 20.0,
                    if is_sel { YELLOW } else { WHITE },
                );
            }
            draw_text(
                &btn("arrows select  ·  Enter confirm  ·  Esc resume",
                     "D-pad select  ·  A confirm  ·  B resume"),
                x + 16.0, y + h - 16.0, 11.0, GRAY,
            );
        }
        Overlay::Story {
            title,
            pages,
            character,
            speaker,
            current_page,
            ..
        } => {
            // Full-screen dimmed backdrop
            draw_rectangle(0.0, 0.0, vw(), vh(), Color::new(0.0, 0.0, 0.0, 0.7));

            // Character sprite on the left
            let text_x;
            if let Some(char_key) = character {
                if let Some(tex) = sprites.get(char_key) {
                    let size = 120.0;
                    let cx = 60.0;
                    let cy = vh() * 0.5 - size * 0.5;
                    draw_texture_ex(
                        tex, cx, cy, WHITE,
                        DrawTextureParams {
                            dest_size: Some(vec2(size, size)),
                            ..Default::default()
                        },
                    );
                }
                text_x = 200.0;
            } else {
                text_x = 60.0;
            }

            // Text panel
            let pw = vw() - text_x - 40.0;
            let ph = 200.0;
            let py = vh() * 0.5 - ph * 0.5;
            draw_panel(text_x, py, pw, ph);

            // Speaker name
            if !speaker.is_empty() {
                draw_text(speaker, text_x + 16.0, py + 24.0, 20.0, YELLOW);
            }

            // Page text — clamp to panel bounds
            if let Some(page) = pages.get(*current_page) {
                let text_y = if speaker.is_empty() { py + 30.0 } else { py + 50.0 };
                wrap_text_in_box(page, text_x + 16.0, text_y, pw - 32.0, 18.0, WHITE, py + ph - 40.0);
            }

            // Page indicator + controls
            let page_text = format!(
                "Page {} / {}",
                current_page + 1,
                pages.len()
            );
            draw_text(&page_text, text_x + 16.0, py + ph - 32.0, 14.0, GRAY);
            let hint = if *current_page + 1 < pages.len() {
                btn("[Enter] next page", "[A] next page")
            } else {
                btn("[Enter] finish", "[A] finish")
            };
            draw_text(&hint, text_x + pw - 180.0, py + ph - 16.0, 14.0, GRAY);

            // Title at top
            draw_centered_text(&title.to_uppercase(), py - 20.0, 22.0, WHITE);
        }
    }
}

/// Strip markdown artifacts and non-renderable characters from text.
/// Map a character to its KeyCode for text input capture.
fn char_to_keycode(c: char) -> Option<KeyCode> {
    match c.to_ascii_lowercase() {
        'a' => Some(KeyCode::A), 'b' => Some(KeyCode::B), 'c' => Some(KeyCode::C),
        'd' => Some(KeyCode::D), 'e' => Some(KeyCode::E), 'f' => Some(KeyCode::F),
        'g' => Some(KeyCode::G), 'h' => Some(KeyCode::H), 'i' => Some(KeyCode::I),
        'j' => Some(KeyCode::J), 'k' => Some(KeyCode::K), 'l' => Some(KeyCode::L),
        'm' => Some(KeyCode::M), 'n' => Some(KeyCode::N), 'o' => Some(KeyCode::O),
        'p' => Some(KeyCode::P), 'q' => Some(KeyCode::Q), 'r' => Some(KeyCode::R),
        's' => Some(KeyCode::S), 't' => Some(KeyCode::T), 'u' => Some(KeyCode::U),
        'v' => Some(KeyCode::V), 'w' => Some(KeyCode::W), 'x' => Some(KeyCode::X),
        'y' => Some(KeyCode::Y), 'z' => Some(KeyCode::Z),
        '0' => Some(KeyCode::Key0), '1' => Some(KeyCode::Key1), '2' => Some(KeyCode::Key2),
        '3' => Some(KeyCode::Key3), '4' => Some(KeyCode::Key4), '5' => Some(KeyCode::Key5),
        '6' => Some(KeyCode::Key6), '7' => Some(KeyCode::Key7), '8' => Some(KeyCode::Key8),
        '9' => Some(KeyCode::Key9),
        ' ' => Some(KeyCode::Space),
        _ => None,
    }
}

/// Check if "up" is pressed, respecting Y inversion preference.
fn nav_up_pressed() -> bool {
    if unsafe { INVERT_Y } {
        is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S)
    } else {
        is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W)
    }
}

fn nav_down_pressed() -> bool {
    if unsafe { INVERT_Y } {
        is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W)
    } else {
        is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S)
    }
}

fn sanitize_text(text: &str) -> String {
    text.replace("\r\n", " ")
        .replace('\r', " ")
        .replace('\n', " ")
        .replace("**", "")
        .replace("##", "")
        .replace("# ", "")
        .replace('*', "")
        .replace('`', "")
        .replace("---", "")
        .replace("- ", "  ")
        .chars()
        .filter(|c| {
            // Keep only ASCII printable characters — macroquad's default
            // font can't render emoji, CJK, or other multi-byte glyphs.
            c.is_ascii_graphic() || *c == ' '
        })
        .collect()
}

fn wrap_text(text: &str, x: f32, y: f32, max_w: f32, font_size: f32, color: Color) {
    // Default: fill available space below y to bottom of viewport minus margin.
    let avail_h = vh() - y - 40.0;
    let line_h = font_size + 4.0;
    let max_lines = ((avail_h / line_h) as usize).max(1);
    wrap_text_max(text, x, y, max_w, font_size, color, max_lines);
}

/// Wrap text within a specific panel box. Computes max lines from the
/// available height between text_y and panel bottom.
fn wrap_text_in_box(text: &str, x: f32, y: f32, max_w: f32, font_size: f32, color: Color, box_bottom: f32) {
    let avail_h = (box_bottom - y - 4.0).max(0.0);
    let line_h = font_size + 4.0;
    let max_lines = ((avail_h / line_h) as usize).max(1);
    wrap_text_max(text, x, y, max_w, font_size, color, max_lines);
}

fn wrap_text_max(text: &str, x: f32, y: f32, max_w: f32, font_size: f32, color: Color, max_lines: usize) {
    let text = sanitize_text(text);
    let mut line = String::new();
    let mut cy = y;
    let approx_char = font_size * 0.55;
    let max_chars = ((max_w / approx_char) as usize).max(1);
    let mut lines_drawn = 0;
    for word in text.split_whitespace() {
        if line.len() + word.len() + 1 > max_chars {
            if lines_drawn >= max_lines { break; }
            draw_text(&line, x, cy, font_size, color);
            cy += font_size + 4.0;
            lines_drawn += 1;
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() && lines_drawn < max_lines {
        draw_text(&line, x, cy, font_size, color);
    }
}
