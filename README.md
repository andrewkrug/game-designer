# Game Designer

An AI-driven design studio and runtime for 2D educational side-scrollers.
Chat with Claude to co-design a game — characters, missions, levels, music,
SFX, and activities — and ship it as a playable WASM build you can embed
anywhere.

## What's in the box

- **`game-designer`** — a Rust/axum server + Vue 3 chat UI. Talks to Claude
  Sonnet 4.6, orchestrates two MCP servers (sprite generation via Nano Banana
  Pro, 8-bit music via Lyria 3), and assembles a `GameManifest`.
- **`game-runtime`** — macroquad-based 2D engine. Reads a `manifest.json` at
  runtime and plays the game in-browser (WASM) or on Apple Silicon.
- **`game-manifest`** — the shared schema: missions, levels with load screens,
  characters, activities (Learn / See / Do / Ask), and game-wide SFX slots.

## Screenshots

### Game Library

Every saved game gets a card with thumbnail (auto-generated box art), version
pin, level/sprite/audio counts, and last-modified time. Click to open, hover
to delete, type a slug to start fresh.

![Library landing page](docs/screenshots/game-library.png)

### Designer chat

The iterative design surface: chat with the agent, watch it generate assets
one at a time, refine any component with a ✦ chip, edit metadata inline.
Sidebar shows memory (ICM), manifest state, level maps, and a live preview.

![Designer chat UI](docs/screenshots/chat-ui.png)

### Sample game — *Battle Sandwich*

Co-designed in one session: **BLT the Brave**, a sentient club sandwich, vs
**Grand Pickle Napoléon** across a 1950s Parisian patisserie. Two levels,
distinct music per level, Learn/See/Do/Ask activities, full SFX set.

![Battle Sandwich — Paris rooftop level](docs/screenshots/gameplay.png)

### Rebind keys

Press **K** in-game to remap every action. **Tab** cycles, **Shift+R** resets
to defaults, **Esc** closes. Bindings persist via localStorage (web) or
`~/.config/game-designer/bindings.json` (native).

![Rebind keys overlay](docs/screenshots/rebind-menu.png)

## Quick start

```bash
# One-time setup
make mcp-build                 # builds sprite-generator + music-generator
cd web && npm install && cd ..
rustup target add wasm32-unknown-unknown

# Build everything
make build                     # designer (native) + runtime (wasm)
make web                       # Vue frontend

# Launch
./target/release/game-designer serve
# → opens Chrome in --app=http://127.0.0.1:4321
```

### Environment

Put keys at `~/.config/game-designer.toml`, `~/.config/sprite-generator.toml`,
`~/.config/music-generator.toml` — or set `ANTHROPIC_API_KEY` / `GEMINI_API_KEY`.

## Controls

| Action | Keyboard | JOWUA / standard gamepad |
|---|---|---|
| Move | A / D or ← / → | D-pad ← / → · left stick X |
| Jump | Space / W / ↑ | A (Cross) |
| Interact | E / Enter | B (Circle) |
| Quest log | Q / L | — |
| Pause / close overlay | Esc / P | Start |
| Show / hide help | / or F1 | Select / Back |
| Rebind keys menu | K | Y (Triangle) |
| Mute music | M | — |
| Mute sound effects | N | — |

All keyboard bindings are editable in the **K** menu — whatever you map
becomes what the controller also sends.

## Design flow

1. **Library landing** → `+ New Game <slug>` or open a saved card
2. **Chat** — the agent asks for name, version, title, pitch one at a time
3. Describe characters, setting, vibe, objects → agent generates assets
   one-by-one with thumbnails inline in chat
4. `✦ refine` chips on any sprite / character / level / activity send a
   targeted prompt back to the agent
5. **Build dist/** assembles `manifest.json` + `runtime.wasm` + assets
6. **Preview** pops the playable game in a modal
7. **Save** snapshots everything (+ `messages.jsonl`) to `~/.config/game-designer/library/<slug>/`

## Testing

```bash
make test-web          # 7 Playwright smoke tests, ~5s
npm test               # alias for above (inside web/)
make test-battle       # live end-to-end: designs + builds "battle-sandwich"
                       # (~18 min, real Anthropic + Gemini spend)
```

## The manifest

```jsonc
{
  "name": "battle-sandwich",
  "version": "0.2.0",
  "title": "Battle Sandwich",
  "description": "A bread-slicing brawler in Paris...",
  "player":       { "id": "blt", "sprite": "blt.png", "behavior": { "kind": "player", ... } },
  "enemies":      [...],
  "collectibles": [...],
  "mission": {
    "id": "escape-the-pickle",
    "levels": [
      {
        "id": "bistro-roof",
        "tiles": ["..", "..", ... , "########"],   // row-major, '#' solid, '=' platform, '^' hazard
        "background_image": "bistro_roof_bg.png",
        "music": "bistro_theme",
        "load_screen": { "timing": { "mode": "realtime", "min_seconds": 1.5 }, ... }
      },
      { "id": "cellar-fight", ..., "load_screen": { "timing": { "mode": "fixed", "duration_seconds": 4 }, ... } }
    ]
  },
  "activities": [
    { "id": "learn_bread", "kind": { "type": "learn", "body": "..." } },
    { "id": "see_wiki",    "kind": { "type": "see", "mode": "url", "url": "...", "caption": "..." } },
    { "id": "see_map",     "kind": { "type": "see", "mode": "image", "image": "...", "caption": "..." } },
    { "id": "do_cellar",   "kind": { "type": "do", "description": "...", "target_level": "cellar-fight", "target": [20, 13] } },
    { "id": "ask_paris",   "kind": { "type": "ask", "question": "...", "options": [...], "correct": 2 } }
  ],
  "assets": { "sprites": { ... }, "audio": { ... } },
  "sfx":    { "mission_complete": "...", "level_complete": "...", ... }
}
```

## Architecture notes

- **ICM (Integrated Character Memory)** — `~/.config/game-designer/icm/<game>.json`
  caches every generated asset by `(kind, save_as)`. Re-design a game and
  sprites/music hit the cache instead of re-calling Gemini.
- **Per-game library** — manifest, assets, `messages.jsonl`, `box_art.png`,
  `runtime.wasm`, and `index.html` all live together in
  `~/.config/game-designer/library/<slug>/`.
- **Pluggable packaging** — `game-designer package --dir dist --archive X.tar.gz`
  produces a shareable 30-50MB archive; `unpackage` restores it to a live
  `dist/` folder.

## License

Apache 2.0.
